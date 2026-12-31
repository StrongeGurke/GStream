//! Who the other accounts of the server are, to show their pictures: in a group that watches
//! together and beside what somebody asked for. Loaded only once something wants to show one,
//! and not again for a while.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gstream_api::Client;
use gstream_api::models::{User, same_id};

use crate::task::{Load, Rt};

const FRESH: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct People {
    list: Load<Vec<User>>,
    known: Vec<User>,
    asked: Option<Instant>,
    wanted: Cell<bool>,
}

/// Where the server has the picture of this account, `None` if it has none.
pub fn picture(user: &User) -> Option<String> {
    let tag = user.primary_image_tag.as_ref()?;
    Some(format!("/UserImage?userId={}&tag={tag}", user.id))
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

    pub fn picture_named(&self, name: &str) -> Option<String> {
        self.named(name).and_then(picture)
    }

    /// For somebody known by id: an account that isn't in the list is asked for all the same.
    pub fn picture_of(&self, id: &str) -> Option<String> {
        match self.with_id(id) {
            Some(user) => picture(user),
            None => (!id.is_empty()).then(|| format!("/UserImage?userId={id}")),
        }
    }

    /// The account of this name. Names are unique on a server, whatever their case. Asked for in
    /// every frame, so nothing is copied to compare.
    fn named(&self, name: &str) -> Option<&User> {
        self.wanted.set(true);
        let wanted = name.chars().flat_map(char::to_lowercase);
        self.known.iter().find(|a| {
            let theirs = a.name.chars().flat_map(char::to_lowercase);
            theirs.eq(wanted.clone())
        })
    }

    fn with_id(&self, id: &str) -> Option<&User> {
        self.wanted.set(true);
        self.known.iter().find(|a| same_id(&a.id, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_somebody_by_name_or_by_either_way_of_writing_an_id() {
        let max = User {
            id: "0a1b2c3d0a1b2c3d0a1b2c3d0a1b2c3d".into(),
            name: "Max Müller".into(),
            primary_image_tag: Some("tag".into()),
            ..Default::default()
        };
        let none = User {
            id: "ff".into(),
            name: "Eve".into(),
            ..Default::default()
        };
        let people = People {
            known: vec![max.clone(), none],
            ..Default::default()
        };
        let path = picture(&max);
        assert_eq!(people.picture_named("max MÜLLER"), path);
        assert_eq!(people.picture_named("Max"), None);
        let dashed = "0A1B2C3D-0A1B-2C3D-0A1B-2C3D0A1B2C3D";
        assert_eq!(people.picture_of(dashed), path);
        // An account without a picture isn't asked for one, an unknown one is.
        assert_eq!(people.picture_of("ff"), None);
        assert_eq!(people.picture_of("ab"), Some("/UserImage?userId=ab".into()));
        assert_eq!(people.picture_of(""), None);
        assert!(people.wanted.get());
    }
}
