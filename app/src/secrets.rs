//! The Kilo key lives in the system's credential store (Credential Manager on Windows), not in the
//! settings file. Wraps the settings store, so everything that loads or saves settings is covered.

use std::sync::atomic::{AtomicBool, Ordering};

use core_domain::{AppSettings, ConfigStore, CredentialStore, DomainError};

/// The key's name in the credential store, under the program's own.
const KILO_KEY: &str = "kilo-api-key";

pub struct SecretsApart<S, C> {
    settings: S,
    credentials: C,
    /// A read of the key failed, so an empty key in the window may only mean that it was not
    /// read: it must not delete the stored one. Ends when a key is saved.
    unread: AtomicBool,
}

impl<S: ConfigStore, C: CredentialStore> SecretsApart<S, C> {
    pub fn new(settings: S, credentials: C) -> Self {
        Self { settings, credentials, unread: AtomicBool::new(false) }
    }

    /// The stored key, or none; a read that failed is remembered in `unread`.
    fn stored_key(&self) -> Option<String> {
        match self.credentials.get_token(KILO_KEY) {
            Ok(key) => Some(key),
            Err(DomainError::AuthenticationFailed) => None,
            Err(_) => {
                self.unread.store(true, Ordering::Relaxed);
                None
            }
        }
    }

    /// Makes `key` the stored one, or stores none when it is empty. False when it could not be
    /// stored, so it has to be kept elsewhere.
    fn keep_key(&self, key: &str) -> bool {
        let stored = self.stored_key();
        if key.is_empty() {
            if stored.is_some() && !self.unread.load(Ordering::Relaxed) {
                let _ = self.credentials.delete_token(KILO_KEY);
            }
            return true;
        }
        let kept = stored.as_deref() == Some(key) || self.credentials.save_token(KILO_KEY, key).is_ok();
        if kept {
            self.unread.store(false, Ordering::Relaxed);
        }
        kept
    }
}

impl<S: ConfigStore, C: CredentialStore> ConfigStore for SecretsApart<S, C> {
    fn load_settings(&self) -> Result<AppSettings, DomainError> {
        let mut settings = self.settings.load_settings()?;
        if settings.agent_token.is_empty() {
            settings.agent_token = self.stored_key().unwrap_or_default();
        } else {
            // Written by a version that kept the key in the file: move it out now. When that
            // fails the key stays where it is, and the next load tries again.
            let _ = self.save_settings(&settings);
        }
        Ok(settings)
    }

    fn save_settings(&self, settings: &AppSettings) -> Result<(), DomainError> {
        let mut written = settings.clone();
        // Without a working credential store the key goes to the file, as before, or it would
        // be lost at the end of the run.
        if self.keep_key(&settings.agent_token) {
            written.agent_token.clear();
        }
        self.settings.save_settings(&written)
    }

    /// Reports the file's own settings, so without the key.
    fn watch_settings<F>(&self, callback: F) -> Result<(), DomainError>
    where
        F: Fn(AppSettings) + Send + 'static,
    {
        self.settings.watch_settings(callback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct File(Arc<Mutex<AppSettings>>);

    impl File {
        fn with_key(key: &str) -> Self {
            Self(Arc::new(Mutex::new(AppSettings { agent_token: key.into(), ..AppSettings::default() })))
        }
        fn key(&self) -> String {
            self.0.lock().unwrap().agent_token.clone()
        }
    }

    impl ConfigStore for File {
        fn load_settings(&self) -> Result<AppSettings, DomainError> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save_settings(&self, settings: &AppSettings) -> Result<(), DomainError> {
            *self.0.lock().unwrap() = settings.clone();
            Ok(())
        }
        fn watch_settings<F>(&self, _: F) -> Result<(), DomainError>
        where
            F: Fn(AppSettings) + Send + 'static,
        {
            Ok(())
        }
    }

    #[derive(Default)]
    struct VaultState {
        key: Option<String>,
        broken: bool,
        writes: u32,
    }

    #[derive(Clone, Default)]
    struct Vault(Arc<Mutex<VaultState>>);

    impl Vault {
        fn holding(key: &str) -> Self {
            let vault = Self::default();
            vault.0.lock().unwrap().key = Some(key.into());
            vault
        }
        fn break_down(&self, broken: bool) {
            self.0.lock().unwrap().broken = broken;
        }
        fn key(&self) -> Option<String> {
            self.0.lock().unwrap().key.clone()
        }
    }

    impl CredentialStore for Vault {
        fn save_token(&self, _: &str, token: &str) -> Result<(), DomainError> {
            let mut state = self.0.lock().unwrap();
            if state.broken {
                return Err(DomainError::Unknown("locked".into()));
            }
            state.writes += 1;
            state.key = Some(token.into());
            Ok(())
        }
        fn get_token(&self, _: &str) -> Result<String, DomainError> {
            let state = self.0.lock().unwrap();
            if state.broken {
                return Err(DomainError::Unknown("locked".into()));
            }
            state.key.clone().ok_or(DomainError::AuthenticationFailed)
        }
        fn delete_token(&self, _: &str) -> Result<(), DomainError> {
            self.0.lock().unwrap().key = None;
            Ok(())
        }
    }

    fn save_key(store: &impl ConfigStore, key: &str) {
        let mut settings = store.load_settings().expect("load");
        settings.agent_token = key.into();
        store.save_settings(&settings).expect("save");
    }

    #[test]
    fn a_saved_key_goes_to_the_credential_store_and_not_to_the_file() {
        let (file, vault) = (File::default(), Vault::default());
        let store = SecretsApart::new(file.clone(), vault.clone());
        save_key(&store, "secret");
        assert_eq!(file.key(), "");
        assert_eq!(vault.key().as_deref(), Some("secret"));
        assert_eq!(store.load_settings().expect("load").agent_token, "secret");
    }

    #[test]
    fn a_key_in_an_older_settings_file_moves_out_at_the_first_load() {
        let (file, vault) = (File::with_key("old"), Vault::default());
        let store = SecretsApart::new(file.clone(), vault.clone());
        assert_eq!(store.load_settings().expect("load").agent_token, "old");
        assert_eq!(file.key(), "", "the file no longer holds it");
        assert_eq!(vault.key().as_deref(), Some("old"));
    }

    #[test]
    fn without_a_working_credential_store_the_key_stays_in_the_file() {
        let (file, vault) = (File::with_key("old"), Vault::default());
        vault.break_down(true);
        let store = SecretsApart::new(file.clone(), vault);
        assert_eq!(store.load_settings().expect("load").agent_token, "old");
        assert_eq!(file.key(), "old", "nothing is lost");
        save_key(&store, "new");
        assert_eq!(file.key(), "new");
    }

    #[test]
    fn clearing_the_key_deletes_it() {
        let (file, vault) = (File::default(), Vault::holding("secret"));
        let store = SecretsApart::new(file, vault.clone());
        save_key(&store, "");
        assert_eq!(vault.key(), None);
    }

    /// The window starts with no key when it could not be read; its next save, of a font say,
    /// must not take that for a cleared key.
    #[test]
    fn a_key_that_could_not_be_read_is_not_deleted_by_the_next_save() {
        let vault = Vault::holding("secret");
        vault.break_down(true);
        let store = SecretsApart::new(File::default(), vault.clone());
        let unread = store.load_settings().expect("the rest still loads");
        assert_eq!(unread.agent_token, "");
        vault.break_down(false);
        store.save_settings(&unread).expect("save");
        assert_eq!(vault.key().as_deref(), Some("secret"));
        save_key(&store, "newer");
        save_key(&store, "");
        assert_eq!(vault.key(), None, "a key typed since can be cleared again");
    }

    #[test]
    fn an_unchanged_key_is_not_written_again() {
        let vault = Vault::holding("secret");
        let store = SecretsApart::new(File::default(), vault.clone());
        save_key(&store, "secret");
        assert_eq!(vault.0.lock().unwrap().writes, 0);
    }
}
