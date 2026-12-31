//! Who the other accounts of the server are, to show their pictures: in a group that watches
//! together and beside what somebody asked for. Loaded only once something wants to show one,
//! and not again for a while.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gstream_api::Client;
use gstream_api::models::Account;

use crate::task::{Load, Rt};

const FRESH: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct People {
    list: Load<Vec<Account>>,
    known: Vec<Account>,
    asked: Option<Instant>,
    wanted: Cell<bool>,
}

/// Jellyfin and Seerr write the same id with and without dashes.
fn plain(id: &str) -> String {
    id.chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

impl People {
    /// Call once per frame.
    pub fn tick(&mut self, client: &Client, rt: &Rt) {
        if let Some(done) = self.list.take() {
            match done {
                Ok(list) => self.known = list,
                // A server may keep this from ordinary accounts: initials do then.
                Err(e) => log::debug!("no list of accounts: {e}"),
            }
        }
        let due = self.asked.is_none_or(|t| t.elapsed() > FRESH);
        if self.wanted.take() && due && !self.list.is_pending() {
            self.asked = Some(Instant::now());
            let client = client.clone();
            self.list = rt.fetch(async move { client.people().await });
        }
    }

    /// The account of this name. Names are unique on a server, whatever their case.
    pub fn named(&self, name: &str) -> Option<&Account> {
        self.wanted.set(true);
        let name = name.to_lowercase();
        self.known.iter().find(|a| a.name.to_lowercase() == name)
    }

    pub fn with_id(&self, id: &str) -> Option<&Account> {
        self.wanted.set(true);
        let id = plain(id);
        if id.is_empty() {
            return None;
        }
        self.known.iter().find(|a| plain(&a.id) == id)
    }

    #[cfg(test)]
    pub fn of(known: Vec<Account>) -> Self {
        Self {
            known,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_somebody_by_name_or_by_either_way_of_writing_an_id() {
        let max = Account {
            id: "0A1B2C3D0A1B2C3D0A1B2C3D0A1B2C3D".into(),
            name: "Max".into(),
            primary_image_tag: Some("tag".into()),
        };
        let people = People::of(vec![max.clone()]);
        assert_eq!(people.named("max"), Some(&max));
        assert_eq!(people.named("Maxi"), None);
        let dashed = "0a1b2c3d-0a1b-2c3d-0a1b-2c3d0a1b2c3d";
        assert_eq!(people.with_id(dashed), Some(&max));
        assert_eq!(people.with_id(""), None);
        assert!(people.wanted.get());
    }
}
