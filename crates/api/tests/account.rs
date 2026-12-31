//! Needs `scripts/test_server.py`.

use gstream_api::models::{Item, Kind};
use gstream_api::{Client, DeviceInfo, ItemQuery, SortBy};

const SERVER: &str = "http://127.0.0.1:8098";

/// Connections are shared by the whole program, so what drives them has to outlive a single test.
static RT: std::sync::LazyLock<tokio::runtime::Runtime> =
    std::sync::LazyLock::new(|| tokio::runtime::Runtime::new().unwrap());

async fn login(name: &str, password: &str, n: u32) -> Result<Client, gstream_api::Error> {
    let device = DeviceInfo {
        name: "Test".into(),
        id: format!("gstream-test-{}-{n}", std::process::id()),
        version: "0",
    };
    let c = Client::new(SERVER, device)?;
    let auth = c.login(name, password).await?;
    Ok(c.with_session(&auth.access_token, &auth.user.id))
}

async fn list(c: &Client, kinds: &'static str) -> Vec<Item> {
    let q = ItemQuery {
        kinds,
        sort: SortBy::Name,
        limit: 20,
        ..Default::default()
    };
    c.items(&q).await.unwrap().items
}

#[test]
#[ignore = "needs scripts/test_server.py"]
fn profile_of_a_normal_user() {
    RT.block_on(async {
        let c = login("limited", "test", 1).await.unwrap();
        // Password: refused with the wrong current one, changed and changed back.
        assert!(c.set_password("wrong", "other").await.is_err());
        c.set_password("test", "other").await.unwrap();
        let again = login("limited", "other", 2).await;
        c.set_password("other", "test").await.unwrap();
        assert!(again.is_ok());

        // The smallest valid PNG.
        let png = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49,
            0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0xF8, 0xCF, 0x50, 0x0F, 0, 0x03, 0x86, 0x01,
            0x80, 0x5A, 0x34, 0x7D, 0x6B, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60,
            0x82,
        ];
        c.set_picture(&png, "image/png").await.unwrap();
        assert!(c.me().await.unwrap().primary_image_tag.is_some());
        c.remove_picture().await.unwrap();
        assert!(c.me().await.unwrap().primary_image_tag.is_none());
    });
}

#[test]
#[ignore = "needs scripts/test_server.py"]
fn playlists_and_reading() {
    RT.block_on(async {
        let c = login("direct", "test", 3).await.unwrap();
        let films = list(&c, "Movie").await;
        let ids: Vec<String> = films.iter().take(3).map(|i| i.id.clone()).collect();
        let name = format!("Test list {}", std::process::id());
        c.create_playlist(&name, &ids).await.unwrap();
        let find = |all: Vec<Item>, name: &str| all.into_iter().find(|p| p.name == name);
        let p = find(list(&c, "Playlist").await, &name).unwrap();
        assert!(!c.playlist_public(&p.id).await.unwrap());

        let entries = c.playlist_items(&p.id).await.unwrap();
        c.move_in_playlist(&p.id, &entries[0].playlist_item_id, 2)
            .await
            .unwrap();
        c.remove_from_playlist(&p.id, &entries[1].playlist_item_id)
            .await
            .unwrap();
        let after = c.playlist_items(&p.id).await.unwrap();
        let left: Vec<&str> = after.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(left, [ids[2].as_str(), ids[0].as_str()]);

        let renamed = format!("{name} renamed");
        c.update_playlist(&p.id, &renamed, true).await.unwrap();
        assert!(c.playlist_public(&p.id).await.unwrap());
        let full = c.item(&p.id).await.unwrap();
        assert!(full.can_delete, "the owner may delete the list");
        // Media files must never go through this.
        assert!(c.delete_list(&films[0]).await.is_err());
        c.delete_list(&full).await.unwrap();
        assert!(find(list(&c, "Playlist").await, &renamed).is_none());

        // Reading position of a book, without the whole playback machinery.
        let book = list(&c, "Book").await.remove(0);
        assert_eq!(book.kind, Kind::Book);
        assert!(c.download(&book.id, 1 << 20).await.unwrap().len() > 100);
        assert!(c.download(&book.id, 10).await.is_err());
        c.set_position(&book.id, 30_000, false).await.unwrap();
        let data = c.item(&book.id).await.unwrap().user_data;
        assert_eq!((data.playback_position_ticks, data.played), (30_000, false));
        assert!(
            c.resume_reading(10)
                .await
                .unwrap()
                .iter()
                .any(|i| i.id == book.id)
        );
        c.set_position(&book.id, 0, true).await.unwrap();
        assert!(c.item(&book.id).await.unwrap().user_data.played);
        c.set_played(&book.id, false).await.unwrap();
    });
}

#[test]
#[ignore = "needs scripts/test_server.py"]
fn filters_narrow_the_list() {
    RT.block_on(async {
        let c = login("direct", "test", 4).await.unwrap();
        let count = |q: ItemQuery| {
            let c = c.clone();
            async move { c.items(&q).await.unwrap().total_record_count }
        };
        let base = ItemQuery {
            kinds: "Movie",
            limit: 1,
            ..Default::default()
        };
        let all = count(base.clone()).await;
        let subtitles = count(ItemQuery {
            subtitles: true,
            ..base.clone()
        })
        .await;
        assert!(subtitles > 0 && subtitles < all, "{subtitles} of {all}");
        for (sort, _) in SortBy::MENU {
            let q = ItemQuery {
                sort,
                ..base.clone()
            };
            assert_eq!(count(q).await, all, "{sort:?}");
        }
        let f = c.filters("", "Movie").await.unwrap();
        println!("languages: {:?}", f.audio_languages);
    });
}

#[test]
#[ignore = "needs scripts/test_server.py"]
fn another_device_gets_messages_and_commands() {
    RT.block_on(async {
        use gstream_api::ServerEvent;
        let device = login("direct", "test", 5).await.unwrap();
        let remote = login("direct", "test", 6).await.unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let listening = device.clone();
        tokio::spawn(async move {
            gstream_api::listen(listening, move |e| tx.send(e).is_ok()).await;
        });
        let wait = std::time::Duration::from_secs(10);
        let connected = tokio::time::timeout(wait, rx.recv()).await.unwrap();
        assert!(matches!(connected, Some(ServerEvent::Connected)));
        device.announce().await.unwrap();

        let all = remote.remote_targets().await.unwrap();
        let suffix = format!("-{}-5", std::process::id());
        let target = all.iter().find(|s| s.device_id.ends_with(&suffix)).unwrap();
        remote.send_message(&target.id, "Dinner!").await.unwrap();
        remote
            .general_command(&target.id, "VolumeUp", None)
            .await
            .unwrap();
        let (mut message, mut volume) = (false, false);
        while !(message && volume) {
            let e = tokio::time::timeout(wait, rx.recv()).await.unwrap();
            if let Some(ServerEvent::General { name, args }) = e {
                message |= args.values().any(|v| v == "Dinner!");
                volume |= name == "VolumeUp";
            }
        }
    });
}

#[test]
#[ignore = "needs scripts/test_server.py"]
fn a_thumb_stays_and_touches_nothing_else() {
    RT.block_on(async {
        let c = login("full", "test", 7).await.unwrap();
        let film = list(&c, "Movie").await.remove(0);
        let before = c.item(&film.id).await.unwrap().user_data;
        for likes in [Some(true), Some(false), None, before.likes] {
            c.set_likes(&film.id, likes).await.unwrap();
            let now = c.item(&film.id).await.unwrap().user_data;
            assert_eq!(now.likes, likes);
            assert_eq!(
                (now.is_favorite, now.played, now.playback_position_ticks),
                (
                    before.is_favorite,
                    before.played,
                    before.playback_position_ticks
                )
            );
        }
    });
}
