//! Keeps secrets (the Twitch session) unreadable for other users of the
//! computer: on Windows they are locked to the Windows account with DPAPI, the
//! same protection browsers use for saved passwords.

/// Locks `data` to the current Windows account.
#[cfg(windows)]
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN};
    transform(data, |input, output| {
        // SAFETY: both blobs are valid for the call; nothing optional is passed.
        unsafe {
            CryptProtectData(
                input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                output,
            )
        }
    })
}

/// Opens what [`protect`] locked. `None` if it belongs to another account or
/// is damaged.
#[cfg(windows)]
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN};
    transform(data, |input, output| {
        // SAFETY: both blobs are valid for the call; nothing optional is passed.
        unsafe {
            CryptUnprotectData(
                input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                output,
            )
        }
    })
}

#[cfg(windows)]
fn transform(
    data: &[u8],
    call: impl FnOnce(
        *const windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
        *mut windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
    ) -> windows_sys::core::BOOL,
) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB;

    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    if call(&input, &mut output) == 0 || output.pbData.is_null() {
        return None;
    }
    // SAFETY: Windows filled `output` with `cbData` bytes it allocated, freed
    // right after copying them.
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe { LocalFree(output.pbData as _) };
    Some(result)
}

// Elsewhere (only the tests run there) nothing is locked.
#[cfg(not(windows))]
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    Some(data.to_vec())
}

#[cfg(not(windows))]
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    Some(data.to_vec())
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_protected_comes_back() {
        let locked = super::protect(b"secreto").expect("protegido");
        assert_eq!(super::unprotect(&locked).as_deref(), Some(&b"secreto"[..]));
    }
}
