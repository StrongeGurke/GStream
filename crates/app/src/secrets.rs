//! Access tokens live in the Windows Credential Manager, encrypted per Windows user.

use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

fn target(account: &str) -> Vec<u16> {
    format!("GStream/{account}\0").encode_utf16().collect()
}

pub fn store(account: &str, secret: &str) -> bool {
    let mut name = target(account);
    let mut blob = secret.as_bytes().to_vec();
    let mut user: Vec<u16> = "GStream\0".encode_utf16().collect();
    // SAFETY: zero is a valid value for all fields; the pointers outlive the call.
    unsafe {
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            ..std::mem::zeroed()
        };
        CredWriteW(&cred, 0) != 0
    }
}

pub fn load(account: &str) -> Option<String> {
    let mut out: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: on success `out` points to a credential that we copy from and then free.
    unsafe {
        if CredReadW(target(account).as_ptr(), CRED_TYPE_GENERIC, 0, &mut out) == 0 {
            return None;
        }
        let c = &*out;
        let secret = (!c.CredentialBlob.is_null()).then(|| {
            std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        });
        CredFree(out.cast());
        String::from_utf8(secret?).ok().filter(|s| !s.is_empty())
    }
}

pub fn delete(account: &str) {
    // SAFETY: valid NUL-terminated name.
    unsafe { CredDeleteW(target(account).as_ptr(), CRED_TYPE_GENERIC, 0) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let name = format!("test-{}", std::process::id());
        assert!(super::store(&name, "tökén"));
        assert_eq!(super::load(&name).as_deref(), Some("tökén"));
        super::delete(&name);
        assert_eq!(super::load(&name), None);
    }
}
