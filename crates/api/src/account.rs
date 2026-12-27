//! The signed-in user's own profile, sessions and small per-item state.

use reqwest::{Method, header};
use serde_json::json;

use crate::client::{Client, check};
use crate::error::{Error, Result};

impl Client {
    /// Changes the own password. The server checks the current one.
    pub async fn set_password(&self, current: &str, new: &str) -> Result<()> {
        self.send(
            Method::POST,
            "/Users/Password",
            &self.user_query(),
            Some(json!({ "CurrentPw": current, "NewPw": new })),
        )
        .await
    }

    /// Replaces the profile picture. `kind` is the MIME type.
    pub async fn set_picture(&self, bytes: &[u8], kind: &str) -> Result<()> {
        self.upload("/UserImage", &self.user_query(), bytes, kind)
            .await
    }

    pub(crate) async fn upload(
        &self,
        path: &str,
        query: &[(&str, String)],
        bytes: &[u8],
        kind: &str,
    ) -> Result<()> {
        // Jellyfin expects the image as Base64 text with the type of the image.
        let req = self
            .request(Method::POST, path)
            .query(query)
            .header(header::CONTENT_TYPE, kind)
            .body(base64(bytes));
        check(req.send().await?).map(drop)
    }

    pub async fn remove_picture(&self) -> Result<()> {
        self.send(Method::DELETE, "/UserImage", &self.user_query(), None)
            .await
    }

    /// Shows a message on another device.
    pub async fn send_message(&self, session: &str, text: &str) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/Sessions/{session}/Message"),
            &[],
            Some(json!({ "Header": "GStream", "Text": text, "TimeoutMs": 8000 })),
        )
        .await
    }

    /// Commands like `VolumeUp`, or with an argument like `SetVolume` with `("Volume", "50")`.
    pub async fn general_command(
        &self,
        session: &str,
        name: &str,
        argument: Option<(&str, &str)>,
    ) -> Result<()> {
        let arguments: serde_json::Map<_, _> = argument
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.into()))
            .collect();
        self.send(
            Method::POST,
            &format!("/Sessions/{session}/Command"),
            &[],
            Some(json!({ "Name": name, "Arguments": arguments })),
        )
        .await
    }

    /// Remembers a position in something that isn't played, like a book.
    pub async fn set_position(&self, item: &str, ticks: i64, finished: bool) -> Result<()> {
        let body = if finished {
            json!({ "PlaybackPositionTicks": 0, "Played": true })
        } else {
            json!({ "PlaybackPositionTicks": ticks })
        };
        let path = format!("/UserItems/{item}/UserData");
        self.send(Method::POST, &path, &self.user_query(), Some(body))
            .await
    }

    /// The whole file, for books. Needs the permission to download.
    pub async fn download(&self, item: &str, limit: u64) -> Result<Vec<u8>> {
        let mut res = check(
            self.request(Method::GET, &format!("/Items/{item}/Download"))
                .timeout(std::time::Duration::from_secs(600))
                .send()
                .await?,
        )?;
        if res.content_length().is_some_and(|l| l > limit) {
            return Err(Error::TooLarge);
        }
        let mut out = Vec::with_capacity(res.content_length().unwrap_or(0) as usize);
        while let Some(part) = res.chunk().await? {
            if (out.len() + part.len()) as u64 > limit {
                return Err(Error::TooLarge);
            }
            out.extend_from_slice(&part);
        }
        Ok(out)
    }
}

fn base64(bytes: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() {
                char::from(CHARS[(n >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        for (a, b) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(a.as_bytes()), b);
        }
    }
}
