//! Updates GStream from inside of the app: finds a release, loads it, checks it and swaps the
//! files. Why it works like this: docs/decisions/0007-updates.md.
//!
//! Everything happens in `.update` next to the program, so moving files never crosses a drive:
//!
//! ```text
//! .update/new       the unpacked release. Its GStream.exe does the swap, see `helper`
//! .update/old       the files it replaces, complete before the first one is touched
//! .update/swapping  there while the files may be mixed
//! .update/works     written by the new version once it shows its window
//! .update/helping   held by the helper
//! .update/loading   held by the window that loads the release
//! ```

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ed25519_dalek::{Signature, VerifyingKey};
use gstream_api::update::{self as net, SIGNATURE, SUMS, is_newer};
use gstream_api::{Error, Release, Source};
use sha2::{Digest, Sha256};

use crate::local::Copy;
use crate::task::{Load, Rt};

const REPO: &str = "StrongeGurke/GStream";
/// What this build is called. Android has versions of its own, see `android/version.properties`.
pub const VERSION: &str = if cfg!(target_os = "android") {
    env!("GSTREAM_ANDROID_VERSION")
} else {
    env!("CARGO_PKG_VERSION")
};
/// Releases are signed with the other half, see `scripts/update-key.ps1`. Without a key nothing
/// can be checked, so nothing is installed.
const KEY: &str = include_str!("../../../assets/update.pub");
/// Largest file and largest content we would ever publish.
const MAX_ZIP: u64 = 400 << 20;
const MAX_UNPACKED: u64 = 1 << 30;
const DIR: &str = ".update";
const HELPING: &str = "helping";
const LOADING: &str = "loading";
const EXE: &str = "GStream.exe";
/// What a release has to contain.
const NEEDED: [&str; 3] = [EXE, "libmpv-2.dll", "THIRD_PARTY.md"];

pub const HELPER: &str = "--swap";
pub const UPDATED: &str = "--updated";
pub const FAILED: &str = "--update-failed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Network,
    /// The way through the network was changed or closed.
    Interrupted,
    /// Signature or checksum are missing or wrong.
    Untrusted,
    /// The folder of the program can't be written.
    Folder,
    /// Another window of GStream is at it already.
    Busy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Step {
    #[default]
    Idle,
    /// Bytes so far and in total.
    Loading(u64, u64),
    Checking,
    /// Only the restart is missing.
    Ready,
    Failed(Problem),
}

/// Why this copy can't update itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    Development,
    NoKey,
    ReadOnly,
}

#[derive(Default)]
pub struct Updater {
    list: Load<Vec<Release>>,
    /// All versions, newest first. Survives a failed check.
    pub releases: Vec<Release>,
    pub error: Option<Error>,
    pub checked: bool,
    /// Somebody pressed the button and waits for an answer.
    pub asked: bool,
    /// The notification was sent away.
    pub later: bool,
    step: Arc<Mutex<Step>>,
    /// Keeps other windows away from the files until this one ends.
    task: Load<fs::File>,
    /// Restart by itself once everything is there, because somebody asked for it.
    pub restart: bool,
    obstacle: std::cell::OnceCell<Option<Obstacle>>,
}

fn lock(step: &Mutex<Step>) -> MutexGuard<'_, Step> {
    step.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Debug builds can be pointed at a test server with its own key.
fn test(name: &str) -> Option<String> {
    cfg!(debug_assertions).then(|| std::env::var(name).ok())?
}

fn source() -> Source {
    match test("GSTREAM_UPDATES") {
        Some(base) => Source {
            api: format!("{base}/api"),
            web: base,
        },
        None => Source::github(REPO),
    }
}

fn key() -> Option<VerifyingKey> {
    parse_key(&test("GSTREAM_UPDATE_KEY").unwrap_or_else(|| KEY.into()))
}

fn parse_key(hex: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = unhex(hex.trim())?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// The folder of this copy, if it came from a release.
fn home() -> Option<PathBuf> {
    match Copy::detect() {
        Copy::Installed(uninstaller) => Some(uninstaller.parent()?.to_owned()),
        Copy::Portable(dir) => Some(dir),
        Copy::Unknown => None,
    }
}

fn find_obstacle() -> Option<Obstacle> {
    let Some(home) = home() else {
        return Some(Obstacle::Development);
    };
    if key().is_none() {
        return Some(Obstacle::NoKey);
    }
    // Only an attempt tells what Windows allows.
    let probe = home.join(".update-test");
    let writable = fs::write(&probe, "").is_ok();
    let _ = fs::remove_file(&probe);
    (!writable).then_some(Obstacle::ReadOnly)
}

impl Updater {
    pub fn check(&mut self, rt: &Rt, asked: bool) {
        // On Android the store that installed the app updates it, F-Droid asks for that.
        if cfg!(target_os = "android") {
            return;
        }
        self.asked |= asked;
        self.later &= !asked;
        if !self.list.is_pending() {
            self.list = rt.fetch(async { gstream_api::releases(&source()).await });
        }
    }

    pub fn is_checking(&self) -> bool {
        self.list.is_pending()
    }

    /// The newest version, if it is newer than this one.
    pub fn available(&self) -> Option<&Release> {
        self.releases
            .first()
            .filter(|r| is_newer(&r.version, VERSION))
    }

    /// Call once per frame. True when the answer of a check has arrived.
    pub fn poll(&mut self) -> bool {
        self.task.poll();
        match self.list.take() {
            Some(Ok(list)) => {
                (self.releases, self.error, self.checked) = (list, None, true);
                true
            }
            Some(Err(e)) => {
                self.error = Some(e);
                true
            }
            None => false,
        }
    }

    /// Looked up once.
    pub fn obstacle(&self) -> Option<Obstacle> {
        *self.obstacle.get_or_init(find_obstacle)
    }

    pub fn step(&self) -> Step {
        *lock(&self.step)
    }

    /// Loads and checks the new version. Nothing is replaced yet.
    pub fn prepare(&mut self, rt: &Rt) {
        let (Some(version), Some(home)) = (self.available().map(|r| r.version.clone()), home())
        else {
            return;
        };
        if self.task.is_pending() || self.step() == Step::Ready {
            return;
        }
        let step = Arc::new(Mutex::new(Step::Loading(0, 0)));
        self.step = step.clone();
        let ctx = rt.ctx.clone();
        self.task = rt.fetch(async move {
            let set = |s| {
                *lock(&step) = s;
                ctx.request_repaint();
            };
            match load(&source(), &version, &home, &set).await {
                Ok(guard) => {
                    set(Step::Ready);
                    Ok(guard)
                }
                Err(p) => {
                    log::warn!("update to {version}: {p:?}");
                    if p != Problem::Busy {
                        let _ = fs::remove_dir_all(home.join(DIR));
                    }
                    set(Step::Failed(p));
                    Err(Error::Interrupted)
                }
            }
        });
    }

    pub fn cancel(&mut self) {
        self.task = Load::Idle;
        self.step = Arc::default();
        self.restart = false;
    }

    /// Hands over to the new version, which waits until this process has ended.
    pub fn hand_over(&mut self) -> bool {
        let started = home().is_some_and(|home| start_helper(&home).is_ok());
        if !started {
            log::warn!("the update could not be started");
            *lock(&self.step) = Step::Failed(Problem::Folder);
        }
        self.restart = false;
        started
    }
}

// --- Getting it ---

async fn load(
    source: &Source,
    version: &str,
    home: &Path,
    set: &impl Fn(Step),
) -> Result<fs::File, Problem> {
    let offline = |e: Error| match e {
        Error::Blocked | Error::Interrupted => Problem::Interrupted,
        Error::Playback(_) => Problem::Folder,
        _ => Problem::Network,
    };
    let key = key().ok_or(Problem::Untrusted)?;
    let sums = net::small(&source.file(version, SUMS))
        .await
        .map_err(offline)?;
    let signature = match net::small(&source.file(version, SIGNATURE)).await {
        // Older releases have none.
        Err(Error::Server(404)) => return Err(Problem::Untrusted),
        r => r.map_err(offline)?,
    };
    // Before anything big is loaded.
    let name = format!("GStream-{version}-portable-x64.zip");
    let expected = checksum(&key, &sums, &signature, &name).ok_or(Problem::Untrusted)?;

    let dir = home.join(DIR);
    fs::create_dir_all(&dir).map_err(|_| Problem::Folder)?;
    hide(&dir);
    let guard = hold(&dir, LOADING).ok_or(Problem::Busy)?;
    for old in ["new", "old"] {
        let _ = fs::remove_dir_all(dir.join(old));
    }
    let zip = dir.join("release.zip");
    let mut hash = Sha256::new();
    let mut shown = 0;
    net::download(
        &source.file(version, &name),
        &zip,
        MAX_ZIP,
        |part, done, total| {
            hash.update(part);
            // Often enough for a smooth bar.
            if done - shown > 256 << 10 {
                shown = done;
                set(Step::Loading(done, total.unwrap_or(0)));
            }
        },
    )
    .await
    .map_err(offline)?;
    set(Step::Checking);
    if hash.finalize()[..] != expected[..] {
        return Err(Problem::Untrusted);
    }
    let unpacked = tokio::task::spawn_blocking(move || {
        unpack(&zip, &dir.join("new"))?;
        fs::remove_file(zip)
    });
    match unpacked.await {
        Ok(Ok(())) => Ok(guard),
        Ok(Err(e)) if e.kind() == io::ErrorKind::InvalidData => Err(Problem::Untrusted),
        _ => Err(Problem::Folder),
    }
}

/// What the signed list says about a file. The name contains the version, so an old release can't
/// pose as a new one.
fn checksum(key: &VerifyingKey, sums: &[u8], signature: &[u8], name: &str) -> Option<Vec<u8>> {
    let signature = Signature::from_slice(signature).ok()?;
    key.verify_strict(sums, &signature).ok()?;
    let line = std::str::from_utf8(sums).ok()?.lines().find_map(|l| {
        let (sum, file) = l.split_once("  ")?;
        (file == name).then_some(sum)
    })?;
    unhex(line).filter(|s| s.len() == 32)
}

/// Unpacks the folder `GStream` of the archive. Nothing may end up outside of `to`.
fn unpack(zip: &Path, to: &Path) -> io::Result<()> {
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let mut archive = zip::ZipArchive::new(fs::File::open(zip)?).map_err(|_| bad())?;
    let mut left = MAX_UNPACKED;
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|_| bad())?;
        // PowerShell writes backslashes.
        let name = file.name().map_err(|_| bad())?.replace('\\', "/");
        let Some(name) = name.strip_prefix("GStream/") else {
            return Err(bad());
        };
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        let path = Path::new(name);
        let plain = |c| matches!(c, Component::Normal(_));
        if name.contains(':') || !path.components().all(plain) {
            return Err(bad());
        }
        let path = to.join(path);
        fs::create_dir_all(path.parent().ok_or_else(bad)?)?;
        let mut out = fs::File::create(path)?;
        let n = io::copy(&mut file.take(left + 1), &mut out)?;
        left = left.checked_sub(n).ok_or_else(bad)?;
        out.sync_all()?;
    }
    if NEEDED.iter().any(|f| !to.join(f).is_file()) {
        return Err(bad());
    }
    Ok(())
}

#[cfg(not(windows))]
fn hide(_dir: &Path) {}

#[cfg(windows)]
fn hide(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, SetFileAttributesW};
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated string.
    unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN) };
}

// --- Swapping ---

/// All files below `dir`, relative to it. The program itself comes last: as long as it is the old
/// one, it can finish an interrupted swap.
fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(dir: &Path, below: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        for f in fs::read_dir(dir)? {
            let f = f?;
            let name = below.join(f.file_name());
            if f.file_type()?.is_dir() {
                walk(&f.path(), &name, out)?;
            } else {
                out.push(name);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, Path::new(""), &mut out)?;
    out.sort_by_key(|f| (f == Path::new(EXE), f.clone()));
    Ok(out)
}

/// Puts a copy of `from` in the place of `to` in one step. Virus scanners like to hold on to new
/// programs for a moment.
fn put(from: &Path, to: &Path) -> io::Result<()> {
    let mut name = to.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let part = to.with_file_name(name);
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::copy(from, &part)?;
    let mut tries = 0;
    loop {
        match fs::rename(&part, to) {
            Err(_) if tries < 20 => tries += 1,
            Err(e) => {
                let _ = fs::remove_file(&part);
                return Err(e);
            }
            Ok(()) => return Ok(()),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Replaces the files in `home` with those in `.update/new`. If anything goes wrong, everything is
/// as before. Can be repeated after a power failure.
fn swap(home: &Path) -> io::Result<()> {
    let dir = home.join(DIR);
    let (new, old, mark) = (dir.join("new"), dir.join("old"), dir.join("swapping"));
    let list = files(&new)?;
    if !mark.exists() {
        let _ = fs::remove_dir_all(&old);
        fs::create_dir_all(&old)?;
        for f in &list {
            if home.join(f).is_file() {
                put(&home.join(f), &old.join(f))?;
            }
        }
        fs::File::create(&mark)?.sync_all()?;
    }
    for f in &list {
        if let Err(e) = put(&new.join(f), &home.join(f)) {
            restore(home)?;
            return Err(e);
        }
    }
    fs::remove_file(mark)
}

/// Brings back the files from before `swap`.
fn restore(home: &Path) -> io::Result<()> {
    let dir = home.join(DIR);
    let old = dir.join("old");
    let mut result = Ok(());
    for f in files(&dir.join("new"))? {
        let (saved, place) = (old.join(&f), home.join(&f));
        let done = if saved.is_file() {
            put(&saved, &place)
        } else if place.is_file() {
            fs::remove_file(place)
        } else {
            Ok(())
        };
        result = result.and(done);
    }
    // Otherwise the next start tries again.
    if result.is_ok() {
        let _ = fs::remove_file(dir.join("swapping"));
    }
    result
}

fn start_helper(home: &Path) -> io::Result<Child> {
    Command::new(home.join(DIR).join("new").join(EXE))
        .args([HELPER, &std::process::id().to_string()])
        .current_dir(home)
        .spawn()
}

/// Only one at a time, and nobody deletes the files meanwhile. Windows releases it after a crash.
#[cfg(not(windows))]
fn hold(dir: &Path, name: &str) -> Option<fs::File> {
    let mut o = fs::OpenOptions::new();
    let o = o.write(true).create(true).truncate(false);
    let file = o.open(dir.join(name)).ok()?;
    file.try_lock().is_ok().then_some(file)
}

#[cfg(windows)]
fn hold(dir: &Path, name: &str) -> Option<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut o = fs::OpenOptions::new();
    let o = o.write(true).create(true).truncate(false).share_mode(0);
    o.open(dir.join(name)).ok()
}

/// What `.update/new/GStream.exe --swap PID` does: waits for the old version to end, swaps the
/// files and starts the new one. If that doesn't get as far as showing its window, the old
/// version comes back.
pub fn helper(pid: u32) {
    let Some(home) = std::env::current_exe().ok().and_then(|e| {
        let dir = e.parent()?.parent()?;
        (dir.file_name()? == DIR).then(|| dir.parent().map(Path::to_owned))?
    }) else {
        return;
    };
    let Some(_lock) = hold(&home.join(DIR), HELPING) else {
        return;
    };
    // Still running after half a minute: leave everything as it is.
    if !crate::system::wait_for_exit(pid) {
        return;
    }
    let works = home.join(DIR).join("works");
    let _ = fs::remove_file(&works);
    let start = |arg: &str| {
        Command::new(home.join(EXE))
            .arg(arg)
            .current_dir(&home)
            .spawn()
    };
    let ok = swap(&home).is_ok() && {
        let app = start(UPDATED);
        let ok = app.is_ok_and(|mut app| shows_up(&mut app, &works));
        if ok {
            register(&home);
        } else {
            let _ = restore(&home);
        }
        ok
    };
    if !ok {
        let _ = start(FAILED);
    }
}

/// Waits for the sign of life. As long as the new version runs, it gets the time it needs.
fn shows_up(app: &mut Child, works: &Path) -> bool {
    loop {
        if works.exists() {
            return true;
        }
        if !matches!(app.try_wait(), Ok(None)) {
            return works.exists();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Windows lists installed programs with their version.
fn register(home: &Path) {
    if home.join("unins000.exe").is_file() {
        crate::system::set_installed_version(home, VERSION);
    }
}

/// Call at the start, before anything else, unless the helper started this process. Returns false
/// if it must end, because an update is still at work and starts GStream itself.
pub fn settle() -> bool {
    let Some(home) = home() else { return true };
    let dir = home.join(DIR);
    if !dir.is_dir() {
        return true;
    }
    if hold(&dir, HELPING).is_none() {
        return false;
    }
    if hold(&dir, LOADING).is_none() {
        return true;
    }
    // The PC went off in the middle of it.
    if dir.join("swapping").exists() && start_helper(&home).is_ok() {
        return false;
    }
    let _ = fs::remove_dir_all(&dir);
    true
}

/// Writes the marker only after a successful update; otherwise the rollback backup must survive.
fn signal_working(dir: &Path, succeeded: bool) -> bool {
    if !succeeded || !dir.is_dir() {
        return false;
    }
    fs::File::create(dir.join("works"))
        .and_then(|mut f| f.write_all(b"1"))
        .is_ok()
}

/// Call once the window shows something after an update. Only success permits cleanup.
pub fn works(succeeded: bool) {
    let Some(dir) = home().map(|h| h.join(DIR)).filter(|d| d.is_dir()) else {
        return;
    };
    if !signal_working(&dir, succeeded) {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(500));
            if hold(&dir, HELPING).is_some() && fs::remove_dir_all(&dir).is_ok() {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// F-Droid and Android compare the code, which has to follow from the name.
    #[test]
    fn the_android_version_code_follows_its_name() {
        let file = include_str!("../../../android/version.properties");
        let value = |key: &str| {
            file.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(str::trim)
        };
        let name = env!("GSTREAM_ANDROID_VERSION");
        let part: Vec<u32> = name.split('.').filter_map(|p| p.parse().ok()).collect();
        let code = part[0] * 10_000 + part[1] * 100 + part[2];
        assert_eq!(value("versionName"), Some(name));
        assert_eq!(value("versionCode"), Some(code.to_string().as_str()));
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gstream-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let f = dir.join(name);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, text).unwrap();
        }
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap_or_else(|_| "-".into())
    }

    #[test]
    fn only_signed_lists_count() {
        let secret = SigningKey::from_bytes(&[7; 32]);
        let key = secret.verifying_key();
        let hex = "ab".repeat(32);
        let sums = format!("{}  other.zip\n{hex}  GStream-1.2.3.zip\n", "cd".repeat(32));
        let good = secret.sign(sums.as_bytes()).to_bytes();
        let get = |sums: &str, sig: &[u8], name| checksum(&key, sums.as_bytes(), sig, name);
        assert_eq!(get(&sums, &good, "GStream-1.2.3.zip"), Some(vec![0xab; 32]));
        // Another version, a changed list, no signature, somebody else's.
        assert_eq!(get(&sums, &good, "GStream-1.2.4.zip"), None);
        let changed = sums.replace("ab", "ac");
        assert_eq!(get(&changed, &good, "GStream-1.2.3.zip"), None);
        assert_eq!(get(&sums, &[], "GStream-1.2.3.zip"), None);
        let other = SigningKey::from_bytes(&[8; 32]).sign(sums.as_bytes());
        assert_eq!(get(&sums, &other.to_bytes(), "GStream-1.2.3.zip"), None);
        // No key in the program, no updates.
        assert!(parse_key("").is_none() && parse_key("zz").is_none());
        // The one in the repository is either missing or usable.
        assert!(KEY.trim().is_empty() || parse_key(KEY).is_some());
    }

    #[test]
    fn archives_stay_in_their_folder() {
        let dir = folder("unpack");
        let pack = |names: &[&str]| {
            let mut z = zip::ZipWriter::new(fs::File::create(dir.join("a.zip")).unwrap());
            for n in names {
                let o = zip::write::SimpleFileOptions::default();
                z.start_file(*n, o).unwrap();
                z.write_all(n.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            let _ = fs::remove_dir_all(dir.join("new"));
            unpack(&dir.join("a.zip"), &dir.join("new"))
        };
        let whole = [
            "GStream\\GStream.exe",
            "GStream/libmpv-2.dll",
            "GStream\\THIRD_PARTY.md",
            "GStream\\licenses\\a.txt",
        ];
        pack(&whole).unwrap();
        assert!(dir.join("new/licenses/a.txt").is_file());
        assert!(pack(&whole[1..]).is_err(), "without the program");
        for evil in [
            "GStream/../../x",
            "GStream\\..\\x",
            "x.exe",
            "GStream//C:/x",
            "GStream/C:x",
            "GStream/a:stream",
        ] {
            let mut names = whole.to_vec();
            names.push(evil);
            assert!(pack(&names).is_err(), "{evil}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn swaps_everything_or_nothing() {
        let home = folder("swap");
        let old = [
            ("GStream.exe", "1"),
            ("libmpv-2.dll", "1"),
            ("mine.txt", "x"),
        ];
        let new = [
            (".update/new/GStream.exe", "2"),
            (".update/new/libmpv-2.dll", "2"),
            (".update/new/licenses/new.txt", "2"),
        ];
        write(&home, &old);
        write(&home, &new);
        let state = || {
            [
                "GStream.exe",
                "libmpv-2.dll",
                "licenses/new.txt",
                "mine.txt",
            ]
            .map(|f| read(&home, f))
        };
        swap(&home).unwrap();
        assert_eq!(state(), ["2", "2", "2", "x"]);
        restore(&home).unwrap();
        assert_eq!(state(), ["1", "1", "-", "x"]);

        // The power fails after the first file. The backup is complete, and mustn't be replaced
        // by what is half new now.
        write(&home, &[(".update/swapping", ""), ("libmpv-2.dll", "2")]);
        swap(&home).unwrap();
        assert_eq!(state(), ["2", "2", "2", "x"]);
        restore(&home).unwrap();
        assert_eq!(state(), ["1", "1", "-", "x"]);

        // A file that can't be replaced: a folder is in its place.
        fs::remove_file(home.join("libmpv-2.dll")).unwrap();
        write(&home, &[("libmpv-2.dll/in the way", "")]);
        assert!(swap(&home).is_err());
        assert_eq!(read(&home, "GStream.exe"), "1");
        assert!(!home.join(".update/swapping").exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn failed_update_keeps_rollback_backup() {
        let home = folder("failed-update");
        let dir = home.join(DIR);
        write(
            &home,
            &[
                (".update/old/GStream.exe", "old"),
                (".update/new/GStream.exe", "new"),
                (".update/swapping", ""),
            ],
        );

        assert!(!signal_working(&dir, false));
        assert!(!dir.join("works").exists());
        assert_eq!(read(&dir, "old/GStream.exe"), "old");
        assert!(dir.join("swapping").is_file());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_one_helper_at_a_time() {
        let dir = folder("lock");
        let first = hold(&dir, HELPING);
        assert!(first.is_some() && hold(&dir, HELPING).is_none());
        assert!(hold(&dir, LOADING).is_some());
        drop(first);
        assert!(hold(&dir, HELPING).is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
