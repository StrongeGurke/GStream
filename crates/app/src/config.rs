//! Settings and known accounts, stored as JSON in `%APPDATA%\GStream`. Contains no secrets.

use crate::discover::Requests;
use crate::discovery::{Discovery, Home};
use crate::i18n::Language;
use crate::lock::Security;
use std::collections::BTreeMap;
use std::path::PathBuf;

use gstream_api::{Conversion, DeviceInfo, SortBy};
use gstream_player::{PlayerOptions, Quality};
use serde::{Deserialize, Serialize};

use crate::ai::AiConfig;
use crate::pet::PetConfig;
use crate::presence::Discord;
use crate::theme::Theme;
use crate::ui::equalizer::Preset;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub server: String,
    pub server_name: String,
    pub user_id: String,
    pub user_name: String,
    pub image_tag: Option<String>,
    /// Work this server may do for this user. Only counts where the user has the permission.
    pub conversion: Conversion,
    /// Result of the last server check.
    pub checked: Option<String>,
    /// Connected to trakt.tv when GStream last looked, for the entry in menus.
    pub trakt: bool,
}

impl Account {
    /// Key of the access token in the credential store.
    pub fn key(&self) -> String {
        format!("{}@{}", self.user_id, self.server)
    }
}

/// Leaves out what this version can't read, instead of refusing all settings because of it.
pub fn readable<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// Longer device names say nothing more.
pub const DEVICE_NAME_LEN: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    device_id: String,
    pub accounts: Vec<Account>,
    /// Index into `accounts` to sign in with on start.
    pub active: Option<usize>,
    pub tor: crate::tor::TorMode,
    pub discord: Discord,
    pub player: PlayerOptions,
    /// Equalizer presets of the user.
    pub presets: Vec<Preset>,
    /// `None` picks a quality that suits the GPU.
    pub quality: Option<Quality>,
    /// Bits per second, `None` streams the original.
    pub max_bitrate: Option<i64>,
    pub allow_hevc: bool,
    /// Which file plays when a title has several.
    pub choosing: crate::source::Choosing,
    pub volume: f64,
    pub autoplay_next: bool,
    /// After a few episodes without any input, the next one waits.
    pub ask_still_watching: bool,
    pub skip_intro: SkipMode,
    pub skip_outro: SkipMode,
    pub skip_back: u32,
    pub skip_forward: u32,
    pub language: Language,
    pub theme: Theme,
    /// Paws, hearts and ears in the themes with an animal.
    pub cat_effects: bool,
    pub pet: PetConfig,
    pub security: Security,
    pub ai: AiConfig,
    /// Explains things a second time, very simply.
    pub stupid: bool,
    pub ui_scale: f32,
    pub reduce_motion: bool,
    pub start_fullscreen: bool,
    pub taskbar_progress: bool,
    pub desktop: crate::desktop::Desktop,
    pub check_updates: bool,
    /// Load and check a new version without being asked. Installing always takes a click.
    pub prepare_updates: bool,
    /// Space for posters and backdrops on disk.
    pub artwork_mb: u32,
    /// Tell Windows what is playing.
    pub show_titles: bool,
    pub share_device_name: bool,
    /// What the server lists this device as, instead. Empty for none.
    pub device_name: String,
    /// Page of the first-run setup, `None` once it was finished or skipped.
    pub setup: Option<u8>,
    pub reader: Reader,
    pub home: Home,
    /// Filtered views on the home page, see `pins`.
    #[serde(deserialize_with = "readable")]
    pub pins: Vec<crate::pins::Pin>,
    /// Taken off "Continue watching" and "Next up", see `unlisted`.
    pub unlisted: Vec<crate::unlisted::Unlisted>,
    pub discovery: Discovery,
    pub requests: Requests,
    /// Hints about missing services that shouldn't come back.
    pub dismissed_hints: Vec<String>,
    /// Size of posters and cards in percent.
    pub card_size: u32,
    /// How fast lists scroll, in percent of egui's own pace.
    pub scroll_speed: u32,
    /// Similar songs follow when the queue ends.
    pub keep_playing: bool,
    /// The next song starts without a gap.
    pub gapless: bool,
    /// Seconds for which two songs sound at once, 0 for never.
    pub crossfade: u32,
    /// Seconds per photo.
    pub slide: u32,
    /// Chosen order per library and tab.
    pub sorting: BTreeMap<String, (SortBy, bool)>,
}

/// How books and comics are shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reader {
    pub size: f32,
    pub paper: Paper,
    /// Two comic pages next to each other.
    pub spread: bool,
    /// Manga: the next page is on the left.
    pub right_to_left: bool,
    /// Comic pages fill the width and scroll.
    pub fit_width: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    Black,
    Gray,
    Sepia,
    White,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            size: 19.0,
            paper: Paper::Black,
            spread: false,
            right_to_left: false,
            fit_width: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipMode {
    Off,
    Button,
    Auto,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            accounts: Vec::new(),
            active: None,
            tor: Default::default(),
            discord: Default::default(),
            player: PlayerOptions::default(),
            presets: Vec::new(),
            quality: None,
            max_bitrate: None,
            allow_hevc: true,
            choosing: Default::default(),
            volume: 100.0,
            autoplay_next: true,
            ask_still_watching: true,
            skip_intro: SkipMode::Button,
            skip_outro: SkipMode::Button,
            skip_back: 10,
            skip_forward: 30,
            language: Language::English,
            theme: Theme::Amoled,
            cat_effects: true,
            pet: PetConfig::default(),
            security: Security::default(),
            ai: AiConfig::default(),
            stupid: false,
            ui_scale: 1.0,
            reduce_motion: false,
            start_fullscreen: false,
            taskbar_progress: true,
            desktop: Default::default(),
            // On Android the store that installed the app updates it.
            check_updates: cfg!(not(target_os = "android")),
            prepare_updates: false,
            artwork_mb: 400,
            show_titles: true,
            share_device_name: false,
            device_name: String::new(),
            setup: None,
            reader: Reader::default(),
            home: Home::default(),
            pins: Vec::new(),
            unlisted: Vec::new(),
            discovery: Discovery::default(),
            requests: Requests::default(),
            dismissed_hints: Vec::new(),
            card_size: 100,
            scroll_speed: 150,
            keep_playing: false,
            gapless: true,
            crossfade: 0,
            slide: 6,
            sorting: BTreeMap::new(),
        }
    }
}

fn dir(var: &str) -> PathBuf {
    // Tests and development can use a separate profile.
    let own = std::env::var_os("GSTREAM_PROFILE").map(PathBuf::from);
    // Android has no variables for them, only the app's own folders.
    #[cfg(not(windows))]
    let own = own.or_else(|| crate::droid::dir(var));
    own.or_else(|| Some(PathBuf::from(std::env::var_os(var)?).join("GStream")))
        .unwrap_or_else(|| std::env::temp_dir().join("GStream"))
}

pub fn cache_dir() -> PathBuf {
    dir("LOCALAPPDATA").join("cache")
}

/// What Tor keeps: its list of relays and the ones it starts with. Nothing about the user.
pub fn tor_dir() -> PathBuf {
    dir("LOCALAPPDATA").join("tor")
}

/// Pet packs somebody added.
pub fn pets_dir() -> PathBuf {
    dir("APPDATA").join("pets")
}

pub fn log_path() -> PathBuf {
    dir("LOCALAPPDATA").join("gstream.log")
}

impl Config {
    pub fn path() -> PathBuf {
        dir("APPDATA").join("config.json")
    }

    pub fn load() -> Self {
        let file = std::fs::read(Self::path()).ok();
        let first_run = file.is_none();
        let mut cfg = file.map_or_else(Self::default, |b| Self::parse(&b));
        if first_run {
            cfg.setup = Some(0);
            cfg.reduce_motion = !crate::system::animations();
            // The closest size on offer that is large enough.
            let text = crate::system::text_scale();
            cfg.ui_scale = [1.0, 1.1, 1.25, 1.5]
                .into_iter()
                .find(|s| *s >= text)
                .unwrap_or(1.75);
        }
        cfg.ui_scale = cfg.ui_scale.clamp(0.7, 2.0);
        cfg.player.migrate();
        cfg.pet.repair();
        cfg.home.repair();
        cfg.volume = cfg.volume.clamp(0.0, 150.0);
        cfg.active = cfg.active.filter(|i| *i < cfg.accounts.len());
        if cfg.device_id.is_empty() {
            cfg.device_id = random_id();
            cfg.save();
        }
        cfg
    }

    fn parse(bytes: &[u8]) -> Self {
        serde_json::from_slice(bytes).unwrap_or_else(|e| {
            log::warn!("config is invalid, using defaults: {e}");
            let mut cfg = Self::default();
            // Whoever had Tor mode on must not go online without it because a file broke.
            let text = String::from_utf8_lossy(bytes);
            let tor = text.split_once("\"tor\"").map(|(_, t)| t);
            let tor = tor.map(|t| t.split('}').next().unwrap_or(t).replace(' ', ""));
            cfg.tor.enabled = tor.is_some_and(|t| t.contains("\"enabled\":true"));
            cfg
        })
    }

    pub fn save(&self) {
        let path = Self::path();
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
            // Write aside and rename, so a crash can't leave half a file.
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(&tmp, &path)
        };
        if let Err(e) = write() {
            log::warn!("could not save settings: {e}");
        }
    }

    /// The name the server shows for this device: the user's own, else this PC's if wanted, else
    /// one that says nothing.
    fn device_label(&self) -> String {
        let own = self.device_name.trim();
        if !own.is_empty() {
            return own.chars().take(DEVICE_NAME_LEN).collect();
        }
        #[cfg(windows)]
        let (name, plain) = (std::env::var("COMPUTERNAME").ok(), "Windows PC");
        #[cfg(not(windows))]
        let (name, plain) = (Some(crate::droid::device().model), "Android");
        name.filter(|_| self.share_device_name)
            .unwrap_or_else(|| plain.into())
    }

    pub fn device(&self) -> DeviceInfo {
        DeviceInfo {
            name: self.device_label(),
            id: self.device_id.clone(),
            version: crate::update::VERSION,
        }
    }

    /// Removes everything GStream has stored on this PC. Used by the uninstaller.
    pub fn reset() {
        // A development build must never wipe the data of an installed GStream.
        if cfg!(debug_assertions) && std::env::var_os("GSTREAM_PROFILE").is_none() {
            log::warn!("reset needs GSTREAM_PROFILE in development builds");
            return;
        }
        let path = Self::path();
        // Only read, `load` would create a new file.
        let cfg: Option<Self> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        for a in cfg.iter().flat_map(|c| &c.accounts) {
            crate::secrets::delete(&a.key());
        }
        // Other profiles share the credential store, so tests must not empty it.
        if std::env::var_os("GSTREAM_PROFILE").is_none() {
            crate::secrets::delete_all();
            crate::desktop::jump::forget();
            crate::desktop::toast::forget();
        }
        crate::lock::remove();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(cache_dir());
        let _ = std::fs::remove_dir_all(tor_dir());
        let _ = std::fs::remove_dir_all(pets_dir());
        let _ = std::fs::remove_file(log_path());
        // These only go when nothing else is in them.
        let _ = std::fs::remove_dir(dir("APPDATA"));
        let _ = std::fs::remove_dir(dir("LOCALAPPDATA"));
    }

    /// Everything but accounts, language and what the user made goes back to its default.
    pub fn reset_choices(&mut self) {
        *self = Self {
            device_id: std::mem::take(&mut self.device_id),
            accounts: std::mem::take(&mut self.accounts),
            active: self.active,
            presets: std::mem::take(&mut self.presets),
            language: self.language,
            theme: self.theme,
            // What was said about titles is no setting.
            discovery: std::mem::take(&mut self.discovery),
            // Must never go online directly just because of this.
            tor: self.tor.clone(),
            // A reset must not lower the protection.
            security: self.security.clone(),
            // Off like at the start, but with the own templates and everything that was private.
            discord: Discord {
                enabled: false,
                template: Discord::default().template,
                ..std::mem::take(&mut self.discord)
            },
            ..Self::default()
        };
    }

    /// Adds or refreshes an account and makes it the active one.
    pub fn remember(&mut self, a: Account) {
        let i = self
            .accounts
            .iter()
            .position(|x| x.key() == a.key())
            .unwrap_or_else(|| {
                self.accounts.push(Account::default());
                self.accounts.len() - 1
            });
        let known = std::mem::replace(&mut self.accounts[i], a);
        self.accounts[i].conversion = known.conversion;
        self.accounts[i].checked = known.checked;
        self.active = Some(i);
    }

    pub fn account(&self) -> Option<&Account> {
        self.accounts.get(self.active?)
    }

    /// Key of the signed-in account, empty without one.
    pub fn account_key(&self) -> String {
        self.account().map(Account::key).unwrap_or_default()
    }

    /// What this account said about titles.
    pub fn feedback(&self) -> gstream_api::taste::Feedback {
        self.discovery.of(&self.account_key())
    }

    pub fn account_mut(&mut self) -> Option<&mut Account> {
        self.accounts.get_mut(self.active?)
    }

    pub fn forget(&mut self, key: &str) {
        self.accounts.retain(|a| a.key() != key);
        self.discovery.forget(key);
        self.active = None;
    }
}

/// 128 random bits; the std hasher is seeded by the OS.
fn random_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|_| {
            format!(
                "{:016x}",
                std::collections::hash_map::RandomState::new()
                    .build_hasher()
                    .finish()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_installation_keeps_the_pc_name_to_itself() {
        let mut cfg = Config::default();
        let plain = if cfg!(windows) {
            "Windows PC"
        } else {
            "Android"
        };
        assert_eq!(cfg.device().name, plain);
        cfg.device_name = "  Living room  ".into();
        assert_eq!(cfg.device().name, "Living room");
        cfg.device_name = "x".repeat(100);
        assert_eq!(cfg.device().name.len(), DEVICE_NAME_LEN);
    }

    #[test]
    fn old_and_partial_files_keep_working() {
        let c: Config =
            serde_json::from_str(r#"{"volume":40,"player":{"hdr":false},"unknown":1}"#).unwrap();
        assert_eq!(
            (c.volume, c.player.hdr, c.autoplay_next),
            (40.0, false, true)
        );
    }

    #[test]
    fn english_until_somebody_chooses_otherwise() {
        assert_eq!(Config::default().language, Language::English);
        // Files from before the setting, and what was chosen or saved, stay as they are.
        let lang = |json: &str| Config::parse(json.as_bytes()).language;
        assert_eq!(lang("{}"), Language::English);
        assert_eq!(lang(r#"{"language":"German"}"#), Language::German);
        assert_eq!(lang(r#"{"language":"Auto"}"#), Language::Auto);
    }

    #[test]
    fn a_profile_without_a_scroll_speed_gets_the_new_one() {
        assert_eq!(Config::parse(b"{}").scroll_speed, 150);
        assert_eq!(Config::parse(br#"{"scroll_speed":300}"#).scroll_speed, 300);
    }

    #[test]
    fn a_broken_file_doesnt_turn_tor_off() {
        let mut c = Config::default();
        c.tor.enabled = true;
        let text = serde_json::to_string_pretty(&c).unwrap();
        assert!(
            Config::parse(&text.as_bytes()[..text.len() / 2])
                .tor
                .enabled
        );
        assert!(!Config::parse(b"{\"volume\": tr").tor.enabled);
        c.volume = 3.0;
        c.discord.enabled = true;
        c.discord.privacy.libraries.insert("private".into());
        c.reset_choices();
        assert!(c.tor.enabled && c.volume == 100.0);
        assert!(!c.discord.enabled && c.discord.privacy.libraries.len() == 1);
    }

    #[test]
    fn remember_updates_in_place() {
        let mut c = Config::default();
        let a = Account {
            server: "s".into(),
            user_id: "u".into(),
            ..Default::default()
        };
        c.remember(a.clone());
        c.remember(Account {
            user_name: "new".into(),
            ..a.clone()
        });
        assert_eq!(
            (c.accounts.len(), c.active, c.accounts[0].user_name.as_str()),
            (1, Some(0), "new")
        );
        c.forget(&a.key());
        assert!(c.accounts.is_empty() && c.active.is_none());
    }

    #[test]
    fn ids_are_unique() {
        assert_ne!(random_id(), random_id());
        assert_eq!(random_id().len(), 32);
    }
}
