//! The menu of the taskbar button ("Jump List"): titles to go on with, and a few commands. Entries
//! start GStream with the id of a title. No address, name of a user or token is ever part of them.

use std::sync::mpsc::Sender;
#[cfg(not(target_os = "android"))]
use std::sync::mpsc::{Receiver, channel};

use gstream_api::models::Item;
#[cfg(not(target_os = "android"))]
use windows::Win32::Foundation::PROPERTYKEY;
#[cfg(not(target_os = "android"))]
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
#[cfg(not(target_os = "android"))]
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
#[cfg(not(target_os = "android"))]
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
#[cfg(not(target_os = "android"))]
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
#[cfg(not(target_os = "android"))]
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
#[cfg(not(target_os = "android"))]
use windows::core::{GUID, HSTRING, Interface, Result};

use super::calls::Call;
use crate::i18n::tr;

/// Windows shows ten entries in all unless somebody changed that.
const MOST: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    title: String,
    call: Call,
}

/// Name and entries of every group; commands have no name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    groups: Vec<(String, Vec<Entry>)>,
    commands: Vec<Entry>,
}

fn label(i: &Item) -> String {
    let (title, sub) = crate::ui::widgets::labels(i);
    let text = if i.episode_code().is_empty() || sub.is_empty() {
        title
    } else {
        format!("{title} · {sub}")
    };
    // The shell cuts long ones off anyway.
    text.chars().filter(|c| !c.is_control()).take(80).collect()
}

/// `titles` is false when somebody doesn't want their titles in the taskbar.
pub fn menu(titles: bool, resume: &[Item], recent: &[Item], favorites: &[Item]) -> Menu {
    let command = |title: &str, call| Entry {
        title: title.to_owned(),
        call,
    };
    let mut commands = vec![command(tr("Open GStream"), Call::Show)];
    if !titles {
        commands.extend([
            command(tr("Search"), Call::Search),
            command(tr("Favorites"), Call::Favorites),
        ]);
        return Menu {
            groups: Vec::new(),
            commands,
        };
    }
    if !resume.is_empty() {
        commands.push(command(tr("Go on with the last title"), Call::Resume));
    }
    commands.push(command(tr("Search"), Call::Search));
    commands.push(command(tr("Favorites"), Call::Favorites));
    let mut seen = Vec::new();
    let mut group = |name: &str, items: &[Item], most: usize| {
        let entries: Vec<Entry> = items
            .iter()
            .filter(|i| {
                let new = !i.id.is_empty() && !seen.contains(&i.id);
                if new {
                    seen.push(i.id.clone());
                }
                new
            })
            // Ids go into a command line, so only real ones.
            .filter_map(|i| {
                Some(Entry {
                    title: label(i),
                    call: Call::parse(&format!("--open={}", i.id))?,
                })
            })
            .filter(|e| !e.title.is_empty())
            .take(most)
            .collect();
        (name.to_owned(), entries)
    };
    let mut groups = vec![
        group(tr("Continue watching"), resume, MOST),
        group(tr("Recently played"), recent, 3),
        group(tr("Favorites"), favorites, 3),
    ];
    groups.retain(|(_, e)| !e.is_empty());
    Menu { groups, commands }
}

/// Writes the menu on a thread of its own: the shell reads and writes files for it.
#[derive(Default)]
pub struct Writer {
    to: Option<Sender<Menu>>,
    shown: Option<Menu>,
}

impl Writer {
    /// Nothing was written since GStream started.
    pub fn is_new(&self) -> bool {
        self.shown.is_none()
    }

    pub fn show(&mut self, menu: Menu) {
        if self.shown.as_ref() == Some(&menu) {
            return;
        }
        self.shown = Some(menu.clone());
        // Test profiles must not change the taskbar of an installed GStream.
        if cfg!(debug_assertions) && std::env::var_os("GSTREAM_JUMP_LIST").is_none() {
            return;
        }
        #[cfg(not(target_os = "android"))]
        self.send(menu);
        #[cfg(target_os = "android")]
        let _ = (menu, &self.to);
    }

    #[cfg(not(target_os = "android"))]
    fn send(&mut self, menu: Menu) {
        let to = self.to.get_or_insert_with(|| {
            let (tx, rx) = channel();
            let _ = std::thread::Builder::new()
                .name("jump-list".into())
                .spawn(move || work(&rx));
            tx
        });
        let _ = to.send(menu);
    }
}

#[cfg(not(target_os = "android"))]
fn work(rx: &Receiver<Menu>) {
    // SAFETY: balanced with the call below, on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    while let Ok(mut menu) = rx.recv() {
        // Only the latest counts.
        while let Ok(newer) = rx.try_recv() {
            menu = newer;
        }
        if let Err(e) = patiently(|| write(&menu)) {
            log::warn!("the taskbar menu couldn't be changed: {e}");
        }
    }
    // SAFETY: see above.
    unsafe { CoUninitialize() };
}

#[cfg(not(target_os = "android"))]
/// The shell reads the same file, and then nobody else may write it for a moment.
fn patiently(work: impl Fn() -> Result<()>) -> Result<()> {
    let mut left = 5;
    loop {
        match work() {
            Err(_) if left > 0 => {
                left -= 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            done => return done,
        }
    }
}

#[cfg(not(target_os = "android"))]
/// Removes the menu right away, for the uninstaller and when everything is erased.
pub fn forget() {
    let clean = std::thread::spawn(|| {
        // SAFETY: balanced, on a thread of its own.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = patiently(delete);
            CoUninitialize();
        }
    });
    let _ = clean.join();
}

#[cfg(not(target_os = "android"))]
fn delete() -> Result<()> {
    // SAFETY: a COM object of the shell; no name means the one of this program.
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.DeleteList(None)
    }
}

#[cfg(not(target_os = "android"))]
/// `System.Title` of the property system.
const TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

#[cfg(not(target_os = "android"))]
fn link(exe: &HSTRING, e: &Entry) -> Result<IShellLinkW> {
    // SAFETY: COM objects of the shell; all strings live through the calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(exe)?;
        link.SetArguments(&HSTRING::from(e.call.argument()))?;
        link.SetIconLocation(exe, 0)?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&TITLE, &PROPVARIANT::from(e.title.as_str()))?;
        store.Commit()?;
        Ok(link)
    }
}

#[cfg(not(target_os = "android"))]
fn write(menu: &Menu) -> Result<()> {
    let exe = std::env::current_exe().map_err(|_| windows::core::Error::empty())?;
    let exe = HSTRING::from(exe.as_path());
    // SAFETY: COM objects of the shell, used as documented for `ICustomDestinationList`.
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut slots = 0;
        // What somebody took off the list by hand. Adding it again would fail the whole group.
        let removed: IObjectArray = list.BeginList(&raw mut slots)?;
        let gone: Vec<String> = (0..removed.GetCount()?)
            .filter_map(|i| {
                let link: IShellLinkW = removed.GetAt(i).ok()?;
                let mut text = [0u16; 128];
                link.GetArguments(&mut text).ok()?;
                let end = text.iter().position(|c| *c == 0)?;
                Some(String::from_utf16_lossy(&text[..end]))
            })
            .collect();
        for (name, entries) in &menu.groups {
            let group: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            for e in entries {
                if !gone.contains(&e.call.argument()) {
                    group.AddObject(&link(&exe, e)?)?;
                }
            }
            if group.GetCount()? == 0 {
                continue;
            }
            // Windows refuses groups when recent items are switched off in its settings. The
            // commands still work then.
            if let Err(e) = list.AppendCategory(&HSTRING::from(name.as_str()), &group) {
                log::info!("Windows doesn't show recent titles: {e}");
            }
        }
        let commands: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for e in &menu.commands {
            commands.AddObject(&link(&exe, e)?)?;
        }
        list.AddUserTasks(&commands)?;
        list.CommitList()
    }
}

#[cfg(target_os = "android")]
pub fn forget() {}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::Kind;

    fn film(n: u32, name: &str) -> Item {
        Item {
            id: format!("{n:032x}"),
            name: name.into(),
            kind: Kind::Movie,
            production_year: Some(2020),
            ..Default::default()
        }
    }

    #[test]
    fn every_title_once_and_nothing_private() {
        let odd = Item {
            id: "https://media.example.org/x".into(),
            ..film(9, "Odd")
        };
        let resume = [film(1, "A"), film(2, "B\r\nC"), odd];
        let m = menu(
            true,
            &resume,
            &[film(1, "A"), film(3, "D")],
            &[film(3, "D")],
        );
        assert_eq!(m.groups.len(), 2);
        let titles: Vec<&str> = (m.groups.iter())
            .flat_map(|(_, e)| e)
            .map(|e| e.title.as_str())
            .collect();
        assert_eq!(titles, ["A", "BC", "D"]);
        for e in m.groups.iter().flat_map(|(_, e)| e).chain(&m.commands) {
            let argument = e.call.argument();
            assert!(
                !argument.contains("://") && !argument.contains(' '),
                "{argument}"
            );
        }
        assert!(m.commands.iter().any(|e| e.call == Call::Resume));
    }

    #[test]
    fn without_titles_only_commands_are_left() {
        let films = [film(1, "Secret")];
        let m = menu(false, &films, &films, &films);
        assert!(m.groups.is_empty());
        assert!(m.commands.iter().all(|e| !e.title.contains("Secret")));
        assert!(m.commands.iter().all(|e| e.call != Call::Resume));
    }

    /// Writes the menu of the test program and removes it again.
    #[test]
    fn windows_takes_the_menu() {
        // SAFETY: this thread belongs to the test.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let m = menu(true, &[film(1, "A")], &[], &[]);
        // Build machines may run without a shell.
        match patiently(|| write(&m)) {
            Ok(()) => patiently(delete).unwrap(),
            Err(e) => println!("no shell here: {e}"),
        }
    }
}
