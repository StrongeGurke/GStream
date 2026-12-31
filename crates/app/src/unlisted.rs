//! Titles the user took off "Continue watching" or "Next up". Nothing changes on the server: what
//! was watched stays as it is, and a title is back once its position does, so watching on, here or
//! anywhere else, brings it back.

use serde::{Deserialize, Serialize};

/// More than anybody takes off by hand; the oldest go first.
const MOST: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Unlisted {
    /// Which account, see `Account::key`.
    pub account: String,
    pub item: String,
    /// Where playback stood when it was taken off, in Jellyfin's ticks.
    pub position: i64,
}

pub fn add(list: &mut Vec<Unlisted>, account: &str, item: &str, position: i64) {
    list.retain(|u| u.account != account || u.item != item);
    list.push(Unlisted {
        account: account.into(),
        item: item.into(),
        position,
    });
    let over = list.len().saturating_sub(MOST);
    list.drain(..over);
}

/// Whether the row leaves it out while playback stands at `position`.
pub fn hides(list: &[Unlisted], account: &str, item: &str, position: i64) -> bool {
    list.iter()
        .any(|u| u.account == account && u.item == item && u.position == position)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_comes_back_once_it_is_watched_on() {
        let mut list = Vec::new();
        add(&mut list, "a", "film", 100);
        assert!(hides(&list, "a", "film", 100));
        assert!(!hides(&list, "a", "film", 250), "watched on");
        assert!(!hides(&list, "b", "film", 100), "another account");
        add(&mut list, "a", "film", 250);
        assert_eq!(list.len(), 1);
        assert!(hides(&list, "a", "film", 250));
    }

    #[test]
    fn the_list_does_not_grow_without_end() {
        let mut list = Vec::new();
        for n in 0..MOST + 3 {
            add(&mut list, "a", &n.to_string(), 0);
        }
        assert_eq!(list.len(), MOST);
        assert!(!hides(&list, "a", "0", 0));
        assert!(hides(&list, "a", "3", 0));
    }
}
