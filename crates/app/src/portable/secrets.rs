//! Access tokens, the counterpart of the Credential Manager: on Android they are encrypted with a
//! key that never leaves the Android Keystore, see `GStreamActivity.java`.

use crate::droid;

pub fn store(account: &str, secret: &str) -> bool {
    droid::secret_store(account, secret)
}

pub fn load(account: &str) -> Option<String> {
    droid::secret_load(account).filter(|s| !s.is_empty())
}

pub fn delete(account: &str) {
    droid::secret_delete(account);
}

pub fn delete_all() {
    droid::secret_clear();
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
