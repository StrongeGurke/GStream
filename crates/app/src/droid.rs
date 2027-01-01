//! What GStream asks of Android, through `android.rs`. Elsewhere, which is only in tests and the
//! preview on Linux, the answers are made up here.

/// Facts about the device, asked for once.
#[derive(Clone, Debug)]
pub struct Device {
    pub language: String,
    pub processor: String,
    pub memory_bytes: u64,
    pub on_battery: bool,
    pub system: String,
    pub model: String,
    pub font_scale: f32,
    pub animations: bool,
}

/// What to tell Android about its keyboard after a frame: show it, hide it or nothing. `shown`
/// is what it was last told, `typing` whether a field waits for text, `tapped` whether that field
/// was just tapped.
///
/// A finger on another field takes the focus from the first one as it comes down and gives it to
/// the second as it lifts. Hiding in between would lose the keyboard, and the field would move
/// away from under the finger, so nothing is hidden while a finger is down.
pub fn keyboard(shown: bool, typing: bool, finger_down: bool, tapped: bool) -> Option<bool> {
    match typing {
        // Back closes the keyboard without telling anybody: a tap into the field brings it again.
        true => (!shown || tapped).then_some(true),
        false => (shown && !finger_down).then_some(false),
    }
}

#[cfg(target_os = "android")]
pub use crate::android::{
    PdfDocument, codecs, device, dir, files_of_user, keep_screen_on, leave, media_art, media_item,
    media_show, media_state, media_stop, held_back, pick_file, secret_clear, secret_delete,
    secret_load, secret_store, set_fullscreen, set_secure,
};

#[cfg(not(target_os = "android"))]
pub use elsewhere::*;

#[cfg(test)]
mod tests {
    use super::keyboard;

    #[test]
    fn the_keyboard_stays_while_the_finger_moves_from_one_field_to_the_next() {
        // The first field is tapped, the keyboard comes.
        assert_eq!(keyboard(false, true, false, true), Some(true));
        // The finger comes down on the second: the first loses the focus, nothing happens.
        assert_eq!(keyboard(true, false, true, false), None);
        // It lifts, the second has the focus and brings the keyboard to it.
        assert_eq!(keyboard(true, true, false, true), Some(true));
        // A tap beside all fields closes it once the finger is up.
        assert_eq!(keyboard(true, false, true, false), None);
        assert_eq!(keyboard(true, false, false, false), Some(false));
        // Typing on changes nothing.
        assert_eq!(keyboard(true, true, false, false), None);
        assert_eq!(keyboard(false, false, false, false), None);
    }
}

#[cfg(not(target_os = "android"))]
mod elsewhere {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::Device;

    pub fn device() -> Device {
        Device {
            language: std::env::var("LANG")
                .ok()
                .and_then(|l| l.split('.').next().map(|l| l.replace('_', "-")))
                .unwrap_or_else(|| "en-US".into()),
            processor: "Unknown processor".into(),
            memory_bytes: 0,
            on_battery: false,
            system: std::env::consts::OS.into(),
            model: std::env::consts::OS.into(),
            font_scale: 1.0,
            animations: true,
        }
    }

    /// Where the app keeps what `%APPDATA%` and `%LOCALAPPDATA%` hold on Windows.
    pub fn dir(_variable: &str) -> Option<PathBuf> {
        None
    }

    /// A folder for files the user may want to take along.
    pub fn files_of_user(_kind: &str) -> Option<PathBuf> {
        None
    }

    /// "saver", "warm" or empty: whether Android asks to hold back.
    pub fn held_back() -> String {
        String::new()
    }

    /// Only in memory: without Android there is no safe place.
    static SECRETS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

    fn secrets<T>(f: impl FnOnce(&mut HashMap<String, String>) -> T) -> T {
        let mut all = SECRETS.lock().unwrap_or_else(|e| e.into_inner());
        // The debug preview with a profile of its own stays signed in there over restarts. Test
        // accounts only: this file is not a safe place.
        let file = std::env::var_os("GSTREAM_PROFILE")
            .filter(|_| cfg!(debug_assertions))
            .map(|p| PathBuf::from(p).join("preview-secrets.json"));
        let all = all.get_or_insert_with(|| {
            let read = file.as_ref().and_then(|f| std::fs::read(f).ok());
            read.and_then(|r| serde_json::from_slice(&r).ok())
                .unwrap_or_default()
        });
        let before = all.clone();
        let result = f(all);
        if let Some(file) = file
            && *all != before
            && let Ok(json) = serde_json::to_vec(all)
        {
            let _ = std::fs::write(file, json);
        }
        result
    }

    pub fn secret_store(account: &str, secret: &str) -> bool {
        secrets(|s| s.insert(account.into(), secret.into()));
        true
    }

    pub fn secret_load(account: &str) -> Option<String> {
        secrets(|s| s.get(account).cloned())
    }

    pub fn secret_delete(account: &str) {
        secrets(|s| s.remove(account));
    }

    pub fn secret_clear() {
        secrets(HashMap::clear);
    }

    pub fn set_secure(_on: bool) -> bool {
        false
    }

    pub fn keep_screen_on(_on: bool) {}

    pub fn pick_file(_mime: &str) -> Option<PathBuf> {
        None
    }

    /// Video formats the hardware decodes, with whether 4K too.
    pub fn codecs() -> Vec<(&'static str, bool)> {
        Vec::new()
    }

    #[derive(Clone)]
    pub struct PdfDocument;

    impl PdfDocument {
        /// The document, its number of pages and the shape of the first one.
        pub fn open(_data: &[u8]) -> Option<(Self, usize, f32)> {
            None
        }

        pub fn draw(&self, _page: u32, _width: u32) -> Option<Vec<u8>> {
            None
        }
    }
}
