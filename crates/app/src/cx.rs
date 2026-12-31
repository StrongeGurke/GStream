//! What pages get to work with: read-only services plus a list of requested actions.

use std::collections::HashMap;

use eframe::egui::Rect;
use gstream_api::Client;
use gstream_api::discover::Title;
use gstream_api::models::{Item, User, UserData};
use gstream_api::taste::{Ident, Index, Opinion};

use crate::asking::Asked;
use crate::config::Config;
use crate::discover::{Held, Missing, Reach};
use crate::images::Images;
use crate::local::Erase;
use crate::task::Rt;
use crate::update::Updater;

#[derive(Clone, Debug)]
pub enum Route {
    Home,
    Library(Item),
    Detail(Item),
    /// Everything with a genre, tag line shown as title.
    Genre {
        name: String,
        parent: String,
        music: bool,
    },
    Studio(String, String),
    Search,
    /// Everything there is to find, with filters.
    Explore,
    Favorites,
    History,
    Stats,
    LiveTv,
    Settings,
    /// Settings, with the server check running.
    Analyzer,
    /// Settings, at Tor mode.
    Tor,
    /// Settings, at what Discord shows.
    Discord,
    /// Settings, at the versions of GStream.
    Updates,
    /// Settings, at the pet and its assistant.
    Companion,
    NowPlaying,
    /// Looks for a title on the server, or offers to ask for it if `missing` says that this is
    /// all that is left.
    Find {
        title: Title,
        missing: Option<Missing>,
    },
    /// Settings, at Seerr.
    Requests,
    /// Settings, at discovery.
    Discovery,
}

#[derive(Clone, Debug)]
pub enum Dialog {
    Password,
    AddToPlaylist(Vec<Item>),
    AddToCollection(Item),
    /// Name, visibility and deletion.
    EditPlaylist(Item),
    /// Name, description, order, picture and deletion.
    EditCollection(Item),
    /// Search for titles to put into it.
    FillCollection(Item),
    /// Remote control; with an item it can be sent to a device.
    Devices(Option<Item>),
    SyncPlay,
    /// What Stupid Mode sounds like.
    Stupid,
    Equalizer,
    QuickConnect,
    Subtitles(Item),
    /// Rate on trakt.tv, through the plugin of the server.
    TraktRating(Item),
    Overview(String, String),
    /// Asks before deleting local data or the app.
    Erase(Erase),
    /// Diagnostics, shown before they are shared.
    Report(String),
    Shortcuts,
    ReportProblem,
    Tor,
    Discord,
}

#[derive(Clone, Debug)]
pub enum Action {
    Go(Route),
    /// Open the search with this text.
    Search(String),
    Back,
    /// This page takes the place of the open one.
    Instead(Route),
    /// Signs in to the Seerr at this address. The place is that of the button.
    ConnectSeerr(String, crate::services::SignIn, Rect),
    /// Asks Seerr for a title. The place is that of the button.
    Request(Box<Title>, Rect),
    Play {
        item: Item,
        from_start: bool,
        shuffle: bool,
    },
    PlayQueue {
        items: Vec<Item>,
        index: usize,
    },
    Enqueue {
        item: Item,
        next: bool,
    },
    Mix(Item),
    /// Every song this query finds, in random order and without an end.
    ShuffleAll(Box<gstream_api::ItemQuery>),
    Favorite(Item, bool),
    Played(Item, bool),
    Toast(String),
    /// A photo, or everything in a folder.
    Photos {
        from: Item,
        slideshow: bool,
    },
    Read(Item),
    Dialog(Dialog),
    OpenUrl(String),
    /// Lists were edited; the id is of one that was deleted.
    Changed(Option<String>),
    /// What the user thinks of a title, for suggestions.
    Say {
        about: Ident,
        genres: Vec<String>,
        opinion: Option<Opinion>,
        /// The title in the library, whose thumb the server keeps.
        item: Option<Box<Item>>,
    },
    /// The server refused a thumb: nothing was noted, so there is nothing to take back.
    NotSaid,
    HideGenre(String, bool),
    /// Take the last change of these back.
    Undo,
    ApplyPlayer,
    SwitchAccount(usize),
    AddAccount,
    /// Open the first-run setup again.
    Setup,
    SignOut,
    /// Asks for the PIN again.
    Lock,
    /// Save the user's preferences on the server.
    Configure(serde_json::Map<String, serde_json::Value>),
    /// Fresh account data from the server.
    Me(Box<User>),
    CheckUpdates,
    /// Shows a notification of Windows, to see whether that works.
    TryNotification,
    /// Look for Gelato and Seerr again.
    CheckServices,
    /// Close and come back as the new version.
    Restart,
    Erase(Erase),
    ToggleFullscreen,
    ToggleStats,
}

pub struct Cx<'a> {
    pub client: &'a Client,
    pub rt: &'a Rt,
    pub images: &'a mut Images,
    pub pets: &'a mut crate::ui::sprite::Shelf,
    pub cfg: &'a mut Config,
    pub me: &'a User,
    pub views: &'a [Item],
    /// Newer than what is embedded in items: local changes and server events.
    pub data: &'a HashMap<String, UserData>,
    /// Id of the item being played.
    pub playing: Option<&'a str>,
    pub gpus: &'a [Gpu],
    /// Increases whenever watch progress changed, so pages know to refresh.
    pub epoch: u64,
    pub updates: &'a mut Updater,
    pub services: &'a crate::services::Services,
    pub link: &'a crate::services::Link,
    /// What was asked for in Seerr since the start.
    pub asked: &'a Asked,
    /// What the server has, for titles from elsewhere. See `Cx::held`.
    pub catalogue: &'a crate::discover::Catalogue,
    /// The other accounts, for their pictures.
    pub people: &'a crate::people::People,
    /// Set while a row is drawn whose titles can be taken off.
    pub unlisting: bool,
    pub actions: &'a mut Vec<Action>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vendor: u32,
    pub discrete: bool,
    pub active: bool,
}

impl Cx<'_> {
    pub fn act(&mut self, a: Action) {
        self.actions.push(a);
    }

    pub fn go(&mut self, r: Route) {
        self.act(Action::Go(r));
    }

    /// What the server has of a title from elsewhere.
    pub fn held(&self, ident: &Ident) -> Option<&Held> {
        self.catalogue.index()?.get(ident)
    }

    pub fn reach(&self, t: &Title) -> Reach {
        let index: Option<&Index<Held>> = self.catalogue.index();
        let reach = crate::discover::reach(t, index, self.services.status());
        match self.asked.about(t) {
            Some(stage) if !matches!(reach, Reach::Library | Reach::Streamed) => {
                stage.reach().unwrap_or(reach)
            }
            _ => reach,
        }
    }

    pub fn data_of(&self, item: &Item) -> UserData {
        self.data.get(&item.id).unwrap_or(&item.user_data).clone()
    }
}

/// Graphics cards, without software renderers and duplicates.
#[cfg(windows)]
pub fn gpus(rs: &eframe::egui_wgpu::RenderState) -> Vec<Gpu> {
    let active = rs.adapter.get_info();
    let mut out: Vec<Gpu> = Vec::new();
    for a in std::iter::once(&rs.adapter).chain(&rs.available_adapters) {
        let i = a.get_info();
        let kind = format!("{:?}", i.device_type);
        if kind == "Cpu" || out.iter().any(|g| g.name == i.name) {
            continue;
        }
        out.push(Gpu {
            active: i.name == active.name,
            vendor: i.vendor,
            discrete: kind == "DiscreteGpu",
            name: i.name,
        });
    }
    out
}
