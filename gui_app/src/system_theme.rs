//! Whether the system wants apps light or dark, for the theme "As Windows".

/// What Windows says for apps under Personalisation, Colours. Dark where it says nothing, and
/// on other systems.
#[cfg(windows)]
pub(crate) fn light() -> bool {
    use windows_sys::core::w;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: the key and name are constant, zero-ended strings; `value` and `size` are live and
    // writable for the call, and `size` says how much `value` holds.
    let failed = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    failed == 0 && value != 0
}

#[cfg(not(windows))]
pub(crate) fn light() -> bool {
    false
}
