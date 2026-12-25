//! keyring_adapter
//! Implements the `CredentialStore` port using native OS secure enclaves.

use core_domain::{CredentialStore, DomainError};
use keyring::Entry;

pub struct NativeKeyring {
    service_name: String,
}

impl NativeKeyring {
    pub fn new(service_name: &str) -> Self {
        Self {
            service_name: service_name.to_string(),
        }
    }

    fn get_entry(&self, user: &str) -> Result<Entry, DomainError> {
        Entry::new(&self.service_name, user)
            .map_err(|e| DomainError::Unknown(format!("Keyring error: {}", e)))
    }
}

impl CredentialStore for NativeKeyring {
    fn save_token(&self, user: &str, token: &str) -> Result<(), DomainError> {
        let entry = self.get_entry(user)?;
        entry
            .set_password(token)
            .map_err(|e| DomainError::Unknown(format!("Failed to save token: {}", e)))
    }

    fn get_token(&self, user: &str) -> Result<String, DomainError> {
        let entry = self.get_entry(user)?;
        entry
            .get_password()
            .map_err(|e| match e {
                keyring::Error::NoEntry => DomainError::AuthenticationFailed,
                e => DomainError::Unknown(format!("Failed to read token: {}", e)),
            })
    }

    fn delete_token(&self, user: &str) -> Result<(), DomainError> {
        let entry = self.get_entry(user)?;
        entry
            .delete_password()
            .map_err(|e| DomainError::Unknown(format!("Failed to delete token: {}", e)))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Credential Manager itself, under a name of this run's own that is removed again.
    #[test]
    fn a_token_is_kept_replaced_and_deleted() {
        let store = NativeKeyring::new(&format!("git_cthulhu_test_{}", std::process::id()));
        assert_eq!(store.get_token("key"), Err(DomainError::AuthenticationFailed), "none yet");
        store.save_token("key", "one").expect("save");
        store.save_token("key", "two").expect("replace");
        let read = NativeKeyring::new(&store.service_name).get_token("key");
        store.delete_token("key").expect("delete");
        assert_eq!(read, Ok("two".to_string()));
        assert_eq!(store.get_token("key"), Err(DomainError::AuthenticationFailed), "gone");
    }
}
