//! What GStream keeps on this PC: measuring, clearing, reporting and removing it.

use std::io::{self, Write};
#[cfg(not(target_os = "android"))]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "android"))]
use std::process::Command;

use crate::config::{self, Config};

/// The ways to get rid of GStream or its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erase {
    /// The app stays and starts from scratch.
    Data,
    /// Settings and accounts stay for a later installation.
    App,
    Everything,
}

/// How this copy got here, which decides how it can be removed.
#[derive(Clone, Debug, PartialEq)]
pub enum Copy {
    /// Installed; the path is the uninstaller that Windows also uses.
    Installed(PathBuf),
    /// Unpacked from the zip file into this folder.
    Portable(PathBuf),
    /// A development build. Removing files next to it would be wrong.
    Unknown,
}

#[cfg(not(target_os = "android"))]
/// Everything the zip file contains. Nothing else is ever deleted from its folder.
const FILES: &str = r#""%GS_DIR%\GStream.exe" "%GS_DIR%\libmpv-2.dll" "%GS_DIR%\LICENSE" "%GS_DIR%\THIRD_PARTY.md" "%GS_DIR%\licenses\*.txt""#;

#[cfg(not(target_os = "android"))]
const NO_WINDOW: u32 = 0x0800_0000;

impl Copy {
    pub fn detect() -> Self {
        std::env::current_exe()
            .ok()
            .and_then(|e| Some(Self::in_folder(e.parent()?)))
            .unwrap_or(Self::Unknown)
    }

    fn in_folder(dir: &Path) -> Self {
        let has = |name: &str| dir.join(name).is_file();
        if has("unins000.exe") && has("unins000.dat") {
            Self::Installed(dir.join("unins000.exe"))
        } else if has("GStream.exe") && has("libmpv-2.dll") && has("THIRD_PARTY.md") {
            Self::Portable(dir.to_owned())
        } else {
            Self::Unknown
        }
    }

    #[cfg(not(target_os = "android"))]
    /// Starts the removal, which waits until this process has ended. With `purge`, settings,
    /// accounts and caches go too. If this fails, nothing has been touched.
    pub fn remove(&self, purge: bool) -> io::Result<()> {
        let pid = std::process::id();
        match self {
            Self::Installed(uninstaller) => {
                let mut c = Command::new(uninstaller);
                c.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
                    .arg(format!("/WAITPID={pid}"));
                if purge {
                    c.arg("/PURGE=1");
                }
                c.current_dir(std::env::temp_dir()).spawn().map(drop)
            }
            Self::Portable(dir) => {
                // A running program can't delete itself, so the command prompt does it. The
                // folder travels as a variable, which keeps special characters harmless.
                let reset = if purge { " --reset" } else { "" };
                let script = format!(
                    r#"/d /c "start "" /wait "%GS_DIR%\GStream.exe" --wait {pid}{reset} && del /q {FILES} & rd "%GS_DIR%\licenses" & rd /s /q "%GS_DIR%\.update" & rd "%GS_DIR%""#
                );
                Command::new("cmd.exe")
                    .raw_arg(script)
                    .env("GS_DIR", dir)
                    .current_dir(std::env::temp_dir())
                    .creation_flags(NO_WINDOW)
                    .spawn()
                    .map(drop)
            }
            Self::Unknown => Err(io::Error::other(
                "This copy was neither installed nor unpacked from a release.",
            )),
        }
    }
}

#[cfg(target_os = "android")]
impl Copy {
    /// Android removes apps itself; see the system's settings.
    pub fn remove(&self, _purge: bool) -> io::Result<()> {
        Err(io::Error::other("Android removes apps itself."))
    }
}

/// Space used on this PC, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub artwork: u64,
    pub log: u64,
    pub settings: u64,
    pub tor: u64,
}

pub fn usage() -> Usage {
    let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    Usage {
        artwork: size_of_folder(&config::cache_dir()),
        log: size(&config::log_path()),
        settings: size(&Config::path()),
        tor: size_of_folder(&config::tor_dir()),
    }
}

fn size_of_folder(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let m = f.metadata().ok()?;
            Some(if m.is_dir() {
                size_of_folder(&f.path())
            } else {
                m.len()
            })
        })
        .sum()
}

pub fn bytes(n: u64) -> String {
    match n {
        0 => crate::i18n::tr("empty").into(),
        1..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.0} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1_048_576.0),
    }
}

/// The log stays open while the app runs, so it is emptied instead of deleted.
pub fn clear_log() {
    if let Ok(f) = std::fs::OpenOptions::new()
        .write(true)
        .open(config::log_path())
    {
        let _ = f.set_len(0);
    }
}

// --- Diagnostics ---

/// Takes out of the settings what identifies somebody or may hold a secret: accounts, ids, the
/// assistant's address, program and arguments, and the own Discord texts.
fn scrub(settings: &mut serde_json::Value) {
    let Some(s) = settings.as_object_mut() else {
        return;
    };
    for private in ["device_id", "accounts", "active", "sorting"] {
        s.remove(private);
    }
    if let Some(ai) = s.get_mut("ai").and_then(|a| a.as_object_mut()) {
        ai.retain(|k, _| matches!(k.as_str(), "enabled" | "kind" | "share_context"));
    }
    if let Some(d) = s.get_mut("desktop").and_then(|d| d.as_object_mut()) {
        d.remove("waiting");
    }
    // What somebody likes and hides is theirs, and its keys name the account.
    if let Some(d) = s.get_mut("discovery").and_then(|d| d.as_object_mut()) {
        d.remove("feedback");
    }
    if let Some(discord) = s.get_mut("discord").and_then(|d| d.as_object_mut()) {
        for private in ["app", "template", "templates"] {
            discord.remove(private);
        }
        if let Some(privacy) = discord.get_mut("privacy").and_then(|p| p.as_object_mut()) {
            privacy.remove("libraries");
        }
    }
}

/// A report for bug reports. Contains no names, addresses, ids or tokens.
pub fn report(cfg: &Config, decoder: Option<&str>) -> String {
    let hw = crate::hardware::detect();
    let mut settings = serde_json::to_value(cfg).unwrap_or_default();
    scrub(&mut settings);
    if let Some(pet) = settings.get_mut("pet").and_then(|p| p.as_object_mut()) {
        pet.remove("name");
    }
    let mut out = format!(
        "GStream {}\nWindows: {}\nCopy: {}\nAccounts: {}\nLast decoder: {}\n\nHardware\n{hw:#?}\n\nSettings\n{settings:#}\n\nLog\n",
        env!("CARGO_PKG_VERSION"),
        crate::system::windows_version(),
        match Copy::detect() {
            Copy::Installed(_) => "installed",
            Copy::Portable(_) => "portable",
            Copy::Unknown => "development",
        },
        cfg.accounts.len(),
        decoder.unwrap_or("none yet"),
    );
    let log = std::fs::read(config::log_path()).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let lines: Vec<&str> = log.lines().collect();
    let private = private_words(cfg);
    for l in &lines[lines.len().saturating_sub(300)..] {
        out += &redact(l, &private);
        out.push('\n');
    }
    out
}

/// Names that identify the user, their server or their PC.
fn private_words(cfg: &Config) -> Vec<String> {
    let mut out: Vec<String> = ["USERNAME", "COMPUTERNAME", "USERDOMAIN"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .collect();
    for a in &cfg.accounts {
        let host = a.server.split("://").last().unwrap_or_default();
        let host = host.split(['/', ':']).next().unwrap_or_default();
        out.extend([
            host.to_owned(),
            a.server_name.clone(),
            a.user_name.clone(),
            a.user_id.clone(),
        ]);
    }
    out.retain(|w| w.len() >= 3);
    out.sort_by_key(|w| std::cmp::Reverse(w.len()));
    out.dedup();
    out
}

/// Must not contain anything that separates words, or the rest of an address would survive.
const HIDDEN: &str = "***";

/// Removes addresses, long ids and the given words from a line.
fn redact(line: &str, private: &[String]) -> String {
    let mut text = line.to_owned();
    for w in private {
        // Lowercasing ASCII keeps byte positions valid.
        let needle = w.to_ascii_lowercase();
        let mut from = 0;
        while let Some(i) = text[from..].to_ascii_lowercase().find(&needle) {
            text.replace_range(from + i..from + i + needle.len(), HIDDEN);
            from += i + HIDDEN.len();
        }
    }
    let end = |c: char| c.is_whitespace() || "\"'()<>,".contains(c);
    text.split_inclusive(end)
        .map(|part| {
            let word = part.trim_end_matches(end);
            let rest = &part[word.len()..];
            format!("{}{rest}", redact_word(word))
        })
        .collect()
}

fn redact_word(word: &str) -> String {
    let address = word.contains("://")
        || word.split([':', '/']).next().is_some_and(|w| {
            w.split('.').count() == 4 && w.split('.').all(|p| p.parse::<u8>().is_ok())
        });
    if address {
        return HIDDEN.into();
    }
    let secret =
        |p: &str| p.len() >= 20 && p.contains(|c: char| c.is_ascii_digit()) && !p.contains(':');
    word.split_inclusive(['=', '/', '\\', '&', '?', ';'])
        .map(|p| {
            let value = p.trim_end_matches(['=', '/', '\\', '&', '?', ';']);
            if secret(value) {
                format!("{HIDDEN}{}", &p[value.len()..])
            } else {
                p.to_owned()
            }
        })
        .collect()
}

/// The user's choices as a file of their own. No accounts, no device id; keys and tokens are
/// never part of the settings.
pub fn exported_settings(cfg: &Config) -> String {
    let mut out = serde_json::to_value(cfg).unwrap_or_default();
    scrub(&mut out);
    format!("{out:#}\n")
}

pub fn save_settings(cfg: &Config) -> io::Result<PathBuf> {
    save("settings", "json", &exported_settings(cfg))
}

/// Writes the report to the user's download folder and shows it in Explorer.
pub fn save_report(text: &str) -> io::Result<PathBuf> {
    save("report", "txt", text)
}

fn save(what: &str, extension: &str, text: &str) -> io::Result<PathBuf> {
    let dir = crate::system::downloads().ok_or_else(|| io::Error::other("no download folder"))?;
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
    let path = dir.join(format!("GStream-{what}-{stamp}.{extension}"));
    std::fs::File::create_new(&path)?.write_all(text.as_bytes())?;
    #[cfg(not(target_os = "android"))]
    let _ = Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
    #[cfg(target_os = "android")]
    crate::android::bridge::tell("share", &path.display().to_string());
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Account;

    #[test]
    fn exported_settings_leave_accounts_out() {
        let mut cfg = Config::default();
        cfg.accounts.push(Account {
            server: "https://media.example.org".into(),
            user_name: "Mia".into(),
            ..Default::default()
        });
        cfg.ai.arguments = "--api-key=sk-secret".into();
        cfg.ai.program = r"C:\Users\Mia\ask.exe".into();
        cfg.discord.app = "123456789012345678".into();
        cfg.discord
            .privacy
            .libraries
            .insert("hidden-library".into());
        cfg.discovery.change("Mia@media.example.org", |f| {
            f.hidden_genres.insert("Hidden genre".into());
        });
        let text = exported_settings(&cfg);
        for private in [
            "Hidden genre",
            "sk-secret",
            "ask.exe",
            "1234567890",
            "hidden-library",
        ] {
            assert!(!text.contains(private), "{private}");
        }
        assert!(text.contains("\"theme\""));
        assert!(!text.contains("example") && !text.contains("Mia"));
        assert!(!text.contains("device_id") && !text.contains("accounts"));
    }

    #[test]
    fn reports_hide_everything_personal() {
        let mut cfg = Config::default();
        cfg.accounts.push(Account {
            server: "https://media.example.org:8920/jf".into(),
            server_name: "Family TV".into(),
            user_id: "0123456789abcdef0123456789abcdef".into(),
            user_name: "Mia".into(),
            image_tag: None,
            ..Default::default()
        });
        let private = private_words(&cfg);
        for line in [
            "GET https://media.example.org:8920/jf/Items?api_key=abc failed",
            "connected to MEDIA.example.org",
            "hello mia on Family TV",
            "peer 192.168.1.20:8096 closed",
            "user 0123456789abcdef0123456789abcdef",
            "token=9f8e7d6c5b4a39281706f5e4d3c2b1a0;",
        ] {
            let clean = redact(line, &private).to_lowercase();
            for secret in [
                "example", "mia", "family", "192.168", "0123", "9f8e", "api_key",
            ] {
                assert!(!clean.contains(secret), "{clean}");
            }
        }
        let harmless = "[2026-01-01T10:00:00Z WARN gstream_player] mpv rejected x=1: bad";
        assert_eq!(redact(harmless, &private), harmless);
        assert_eq!(
            redact("driver 32.0.16.2147", &private),
            "driver 32.0.16.2147"
        );
    }

    #[test]
    fn copies_are_told_apart() {
        let dir = std::env::temp_dir().join(format!("gstream-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Copy::in_folder(&dir), Copy::Unknown);
        for f in ["GStream.exe", "libmpv-2.dll", "THIRD_PARTY.md"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        assert_eq!(Copy::in_folder(&dir), Copy::Portable(dir.clone()));
        for f in ["unins000.exe", "unins000.dat"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        assert!(matches!(Copy::in_folder(&dir), Copy::Installed(_)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(bytes(0), "empty");
        assert_eq!(bytes(2048), "2 KB");
        assert_eq!(bytes(5 << 20), "5.0 MB");
    }
}
