//! Jellyfin's Trakt plugin, as of version 33. The server talks to trakt.tv, GStream only to the server.
//!
//! The plugin has one configuration for everybody, tokens for trakt.tv included, which only
//! administrators may read. It stays inside of this file: nothing here returns, logs or stores a token,
//! and changing something sends back everything else exactly as it came.

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::client::Client;
use crate::error::{Error, Result};

const PLUGIN: &str = "4fe3201ed6ae4f2e8917e12bda571281";
/// 03:30, in the ticks of .NET.
const AT_NIGHT: i64 = (3 * 60 + 30) * 60 * 10_000_000;

/// The switches of an account, named like in the plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Scrobble,
    PostSetWatched,
    PostSetUnwatched,
    PostWatchedHistory,
    PostUnwatchedHistory,
    SkipWatchedImportFromTrakt,
    SkipUnwatchedImportFromTrakt,
    SkipPlaybackProgressImportFromTrakt,
    SynchronizeCollections,
    DontRemoveItemFromTrakt,
    ExportMediaInfo,
    ExtraLogging,
}

impl Switch {
    fn name(self) -> String {
        format!("{self:?}")
    }

    /// What the plugin assumes.
    fn default(self) -> bool {
        !matches!(
            self,
            Self::PostSetUnwatched
                | Self::PostUnwatchedHistory
                | Self::SkipWatchedImportFromTrakt
                | Self::SkipPlaybackProgressImportFromTrakt
                | Self::ExtraLogging
        )
    }
}

/// The part of the configuration that belongs to one account, without its tokens.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Account {
    pub linked: bool,
    /// When the plugin last got something from trakt.tv.
    pub last_import: Option<String>,
    pub excluded: Vec<String>,
    values: Vec<(String, bool)>,
}

impl Account {
    pub fn is_on(&self, s: Switch) -> bool {
        let name = s.name();
        let known = self.values.iter().find(|(n, _)| *n == name);
        known.map_or(s.default(), |(_, on)| *on)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Managed {
    pub version: String,
    /// Otherwise it is installed, but switched off or waiting for a restart of the server.
    pub active: bool,
    pub account: Account,
    pub tasks: Vec<Task>,
    pub libraries: Vec<Library>,
}

/// A library with its folders on the server.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Library {
    pub name: String,
    pub locations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Task {
    id: String,
    key: String,
    category: String,
    state: String,
    #[serde(rename = "CurrentProgressPercentage")]
    pub progress: Option<f64>,
    #[serde(rename = "LastExecutionResult")]
    pub last: Option<Run>,
    triggers: Vec<Trigger>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Run {
    #[serde(rename = "EndTimeUtc")]
    pub ended: String,
    status: String,
}

impl Run {
    pub fn worked(&self) -> bool {
        self.status == "Completed"
    }
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Trigger {
    r#type: String,
    time_of_day_ticks: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schedule {
    /// Only when somebody starts it.
    Never,
    /// What `trakt_schedule` sets.
    Nightly,
    /// Something else, set on the server.
    Other,
}

impl Task {
    pub fn is_import(&self) -> bool {
        self.key == "TraktSyncFromTraktTask"
    }

    pub fn is_running(&self) -> bool {
        self.state != "Idle"
    }

    pub fn schedule(&self) -> Schedule {
        match &self.triggers[..] {
            [] => Schedule::Never,
            [t] if t.r#type == "DailyTrigger" && t.time_of_day_ticks == Some(AT_NIGHT) => {
                Schedule::Nightly
            }
            _ => Schedule::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Recommendation {
    pub title: String,
    pub year: Option<i32>,
}

impl Client {
    /// Whether the server has the plugin. Works for every account.
    pub async fn trakt_installed(&self) -> Result<bool> {
        match self.bytes("/web/ConfigurationPage?name=trakt").await {
            Ok(_) => Ok(true),
            Err(Error::NotFound | Error::Server(404)) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Everything an administrator can see. `None` without the plugin.
    pub async fn trakt(&self) -> Result<Option<Managed>> {
        #[derive(Deserialize, Default)]
        #[serde(rename_all = "PascalCase", default)]
        struct Plugin {
            id: String,
            version: String,
            status: String,
        }
        let plugins: Vec<Plugin> = self.get("/Plugins", &[]).await?;
        // After an update, the old version stays in the list until the server starts again.
        let mut ours: Vec<_> = plugins
            .into_iter()
            .filter(|p| plain(&p.id) == PLUGIN)
            .collect();
        ours.sort_by_key(|p| p.status != "Active");
        let Some(plugin) = ours.into_iter().next() else {
            return Ok(None);
        };
        let mut managed = Managed {
            version: plugin.version,
            active: plugin.status == "Active",
            ..Default::default()
        };
        if managed.active {
            (managed.account, managed.tasks, managed.libraries) = tokio::try_join!(
                self.trakt_account(),
                self.trakt_tasks(),
                self.get("/Library/VirtualFolders", &[]),
            )?;
        }
        Ok(Some(managed))
    }

    pub async fn trakt_account(&self) -> Result<Account> {
        let mut config = self.trakt_config().await?;
        let own = own(&mut config, self.user_id())?;
        Ok(own.map(|o| account(o)).unwrap_or_default())
    }

    pub async fn trakt_tasks(&self) -> Result<Vec<Task>> {
        let mut all: Vec<Task> = self.get("/ScheduledTasks", &[]).await?;
        all.retain(|t| t.category == "Trakt" && t.key.starts_with("TraktSync"));
        all.sort_by_key(|t| !t.is_import());
        Ok(all)
    }

    /// Asks trakt.tv for a code that connects this account once it is entered there.
    pub async fn trakt_connect(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct Code {
            #[serde(alias = "UserCode", rename = "userCode")]
            code: String,
        }
        let path = format!("/Trakt/Users/{}/Authorize", self.user_id());
        let answer: Code = self.json(self.request(Method::POST, &path)).await?;
        Ok(answer.code)
    }

    /// Withdraws the access. The plugin forgets the settings of this account too.
    pub async fn trakt_disconnect(&self) -> Result<()> {
        let path = format!("/Trakt/Users/{}/Deauthorize", self.user_id());
        self.send(Method::POST, &path, &[], None).await
    }

    pub async fn trakt_switch(&self, s: Switch, on: bool) -> Result<Account> {
        self.trakt_change(|own| {
            own.insert(s.name(), on.into());
        })
        .await
    }

    /// Leaves out the folders of a library, or takes them back in.
    pub async fn trakt_exclude(&self, folders: &[String], out: bool) -> Result<Account> {
        self.trakt_change(|own| {
            let mut list = strings(own.get("LocationsExcluded"));
            list.retain(|l| !folders.iter().any(|f| f.eq_ignore_ascii_case(l)));
            if out {
                list.extend_from_slice(folders);
            }
            own.insert("LocationsExcluded".into(), list.into());
        })
        .await
    }

    pub async fn trakt_run(&self, task: &Task, on: bool) -> Result<()> {
        let path = format!("/ScheduledTasks/Running/{}", task.id);
        let method = if on { Method::POST } else { Method::DELETE };
        self.send(method, &path, &[], None).await
    }

    /// Runs a task every night, or only by hand.
    pub async fn trakt_schedule(&self, task: &Task, nightly: bool) -> Result<()> {
        let triggers = if nightly {
            json!([{ "Type": "DailyTrigger", "TimeOfDayTicks": AT_NIGHT }])
        } else {
            json!([])
        };
        let path = format!("/ScheduledTasks/{}/Triggers", task.id);
        self.send(Method::POST, &path, &[], Some(triggers)).await
    }

    /// Movies, then shows. Works for every connected account, and fails for others.
    pub async fn trakt_recommended(&self) -> Result<[Vec<Recommendation>; 2]> {
        let ask = async |what: &str| {
            let path = format!("/Trakt/Users/{}/Recommended{what}", self.user_id());
            self.json::<Vec<Recommendation>>(self.request(Method::POST, &path))
                .await
        };
        let (movies, shows) = tokio::try_join!(ask("Movies"), ask("Shows"))?;
        Ok([movies, shows])
    }

    /// Rates a movie, a series or an episode from 1 to 10. Zero takes the rating back.
    pub async fn trakt_rate(&self, item: &str, rating: u8) -> Result<()> {
        let path = format!("/Trakt/Users/{}/Items/{item}/Rate", self.user_id());
        let query = [("rating", rating.min(10).to_string())];
        let request = self.request(Method::POST, &path).query(&query);
        let bytes = crate::client::check(request.send().await?)?.bytes().await?;
        let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let unknown = answer["not_found"].as_object().is_some_and(|kinds| {
            kinds
                .values()
                .any(|k| k.as_array().is_some_and(|l| !l.is_empty()))
        });
        // Without an answer, trakt.tv didn't take it.
        if unknown || !answer.is_object() {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Holds the tokens of everybody. Read as plain JSON, whose errors never quote contents.
    async fn trakt_config(&self) -> Result<Value> {
        let path = format!("/Plugins/{PLUGIN}/Configuration");
        self.get(&path, &[]).await
    }

    /// Always on top of the newest state, because the plugin writes to it as well.
    async fn trakt_change(&self, change: impl FnOnce(&mut Map<String, Value>)) -> Result<Account> {
        let mut config = self.trakt_config().await?;
        let own = own(&mut config, self.user_id())?.ok_or(Error::NotFound)?;
        change(own);
        let account = account(own);
        let path = format!("/Plugins/{PLUGIN}/Configuration");
        self.send(Method::POST, &path, &[], Some(config)).await?;
        Ok(account)
    }
}

/// IDs come with and without dashes.
fn plain(id: &str) -> String {
    id.replace('-', "").to_lowercase()
}

fn own<'a>(config: &'a mut Value, user: &str) -> Result<Option<&'a mut Map<String, Value>>> {
    let users = config
        .get_mut("TraktUsers")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| Error::Decode("Trakt".into()))?;
    let user = plain(user);
    Ok(users.iter_mut().filter_map(Value::as_object_mut).find(|u| {
        u.get("LinkedMbUserId")
            .and_then(Value::as_str)
            .is_some_and(|id| plain(id) == user)
    }))
}

fn account(own: &Map<String, Value>) -> Account {
    let has = |key: &str| {
        own.get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    Account {
        linked: has("AccessToken") && has("RefreshToken"),
        last_import: own
            .get("LastSyncFromTraktAt")
            .and_then(Value::as_str)
            .filter(|t| !t.starts_with("0001-"))
            .map(str::to_owned),
        excluded: strings(own.get("LocationsExcluded")),
        values: own
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_bool()?)))
            .collect(),
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    let list = v.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::{device, serve};

    const CONFIG: &str = r#"{"Future":1,"TraktUsers":[
        {"AccessToken":"secret-other","RefreshToken":"secret-other","LinkedMbUserId":"bb","Scrobble":true},
        {"AccessToken":"secret-own","RefreshToken":"secret-own","LinkedMbUserId":"A-A","Scrobble":true,
         "New":{"x":1},"LocationsExcluded":["D:\\Old","D:\\Films"],"LastSyncFromTraktAt":"0001-01-01T00:00:00Z"}]}"#;

    async fn client(body: &'static str) -> (Client, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let (base, seen) = serve("200 OK", body).await;
        let c = Client::new(&base, device()).unwrap();
        (c.with_session("t", "aa"), seen)
    }

    #[tokio::test]
    async fn accounts_never_carry_tokens() {
        let (c, _) = client(CONFIG).await;
        let a = c.trakt_account().await.unwrap();
        assert!(a.linked && a.is_on(Switch::Scrobble) && a.last_import.is_none());
        assert!(!a.is_on(Switch::PostSetUnwatched) && a.is_on(Switch::PostSetWatched));
        assert_eq!(a.excluded, ["D:\\Old", "D:\\Films"]);
        assert!(!format!("{a:?}").contains("secret"));
    }

    #[tokio::test]
    async fn a_broken_configuration_is_not_quoted() {
        let (c, _) = client(r#"{"TraktUsers":"secret-own"}"#).await;
        let e = c.trakt_account().await.unwrap_err();
        assert!(!format!("{e:?} {e}").contains("secret"));
        let (c, _) = client(r#"{"TraktUsers":["secret-own"#).await;
        let e = c.trakt_account().await.unwrap_err();
        assert!(!format!("{e:?} {e}").contains("secret"));
    }

    #[tokio::test]
    async fn changes_touch_nothing_else() {
        let (c, mut seen) = client(CONFIG).await;
        let a = c.trakt_switch(Switch::Scrobble, false).await.unwrap();
        assert!(!a.is_on(Switch::Scrobble));
        assert!(seen.recv().await.unwrap().starts_with("GET "));
        let sent = seen.recv().await.unwrap();
        let body: Value = serde_json::from_str(sent.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        let mut expected: Value = serde_json::from_str(CONFIG).unwrap();
        expected["TraktUsers"][1]["Scrobble"] = false.into();
        assert_eq!(body, expected);

        let folder = ["d:\\films".to_owned()];
        let a = c.trakt_exclude(&folder, false).await.unwrap();
        assert_eq!(a.excluded, ["D:\\Old"]);
    }

    #[tokio::test]
    async fn accounts_without_an_entry_stay_out() {
        let (c, mut seen) = client(r#"{"TraktUsers":[]}"#).await;
        assert_eq!(c.trakt_account().await.unwrap(), Account::default());
        let refused = c.trakt_switch(Switch::Scrobble, true).await;
        assert_eq!(refused.unwrap_err(), Error::NotFound);
        seen.close();
        while let Some(r) = seen.recv().await {
            assert!(r.starts_with("GET "));
        }
    }

    #[test]
    fn schedules_are_recognized() {
        let task = |t: &str| {
            let json =
                format!(r#"{{"Key":"TraktSyncFromTraktTask","State":"Idle","Triggers":{t}}}"#);
            serde_json::from_str::<Task>(&json).unwrap()
        };
        let nightly = r#"[{"Type":"DailyTrigger","TimeOfDayTicks":126000000000}]"#;
        assert_eq!(task("[]").schedule(), Schedule::Never);
        assert_eq!(task(nightly).schedule(), Schedule::Nightly);
        let hourly = r#"[{"Type":"IntervalTrigger","IntervalTicks":36000000000}]"#;
        assert_eq!(task(hourly).schedule(), Schedule::Other);
        assert!(task("[]").is_import() && !task("[]").is_running());
    }

    #[tokio::test]
    async fn ratings_that_trakt_does_not_know_fail() {
        let (c, mut seen) = client(r#"{"added":{"movies":1},"not_found":{"movies":[]}}"#).await;
        c.trakt_rate("x", 8).await.unwrap();
        assert!(
            seen.recv()
                .await
                .unwrap()
                .starts_with("POST /Trakt/Users/aa/Items/x/Rate?rating=8 ")
        );
        let (c, _) = client(r#"{"not_found":{"movies":[{"title":"X"}]}}"#).await;
        assert_eq!(c.trakt_rate("x", 8).await, Err(Error::NotFound));
        let (c, _) = client("").await;
        assert_eq!(c.trakt_rate("x", 8).await, Err(Error::NotFound));
    }
}
