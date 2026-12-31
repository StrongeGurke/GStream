//! Access tokens are encrypted with a key of the Android Keystore that never leaves it, and kept
//! in the private storage of the app. See `Secrets.java`. Same interface as on Windows.

use super::android::bridge;

pub fn store(account: &str, secret: &str) -> bool {
    bridge::call("secret.store", account, secret.as_bytes()).is_some()
}

pub fn load(account: &str) -> Option<String> {
    bridge::text("secret.load", account).filter(|s| !s.is_empty())
}

pub fn delete(account: &str) {
    bridge::tell("secret.delete", account);
}

/// Deletes all of GStream's entries, also ones no account refers to anymore.
pub fn delete_all() {
    bridge::tell("secret.delete_all", "");
}
