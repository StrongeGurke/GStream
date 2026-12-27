//! Read-only questions about the server and what it lets the user do.

use std::time::Instant;

use reqwest::{Method, header};
use serde_json::Value;

use crate::client::{Client, decode};
use crate::error::Result;
use crate::models::*;

/// Global settings, which the server only shows to administrators.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerSettings {
    pub remote_bitrate_limit: i64,
    /// `none`, `nvenc`, `qsv`, …
    pub hardware_acceleration: String,
}

impl Client {
    pub async fn server_info(&self) -> Result<ServerInfo> {
        self.get("/System/Info/Public", &[]).await
    }

    /// Newest films, episodes, music videos and songs with everything known about their files.
    /// Reads the library only, no file is touched.
    pub async fn media_sample(&self, kinds: &str, limit: usize) -> Result<ItemList> {
        let mut q = self.user_query();
        q.extend([
            ("recursive", "true".to_owned()),
            ("includeItemTypes", kinds.to_owned()),
            ("sortBy", "DateCreated".to_owned()),
            ("sortOrder", "Descending".to_owned()),
            ("fields", "MediaSources,MediaStreams".to_owned()),
            ("enableImages", "false".to_owned()),
            ("limit", limit.to_string()),
        ]);
        self.get("/Items", &q).await
    }

    /// Megabits per second, measured with test data the server makes up.
    pub async fn measure_speed(&self, bytes: usize) -> Result<f64> {
        let start = Instant::now();
        let got = self
            .bytes(&format!("/Playback/BitrateTest?size={bytes}"))
            .await?
            .len();
        Ok(got as f64 * 8.0 / 1e6 / start.elapsed().as_secs_f64().max(0.001))
    }

    /// Fetches a byte from the middle of an original file. Returns whether seeking will work.
    /// Repackaged streams depend on this as well, because the server reads the same source.
    pub async fn reach_original(&self, item: &str, source: &str, audio: bool) -> Result<bool> {
        let kind = if audio { "Audio" } else { "Videos" };
        let res = self
            .request(
                Method::GET,
                &format!("/{kind}/{item}/stream?static=true&mediaSourceId={source}"),
            )
            .header(header::RANGE, "bytes=1-1")
            .send()
            .await?;
        // Dropping the response closes the connection, so a server that ignores the range
        // doesn't send the whole file.
        let res = crate::client::check(res)?;
        // Some servers answer 206 but start at the beginning anyway.
        let range = res.headers().get(header::CONTENT_RANGE);
        Ok(res.status().as_u16() == 206
            && range
                .and_then(|r| r.to_str().ok())
                .is_some_and(|r| r.trim().starts_with("bytes 1-")))
    }

    /// Only administrators get an answer; everyone else `Error::Forbidden`.
    pub async fn server_settings(&self) -> Result<ServerSettings> {
        let read = async |path: &str| -> Result<Value> { decode(&self.bytes(path).await?) };
        let (general, encoding) = tokio::join!(
            read("/System/Configuration"),
            read("/System/Configuration/encoding")
        );
        Ok(ServerSettings {
            remote_bitrate_limit: general?["RemoteClientBitrateLimit"].as_i64().unwrap_or(0),
            hardware_acceleration: encoding?["HardwareAccelerationType"]
                .as_str()
                .unwrap_or("none")
                .to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::client::Client;
    use crate::client::tests::{device, serve_raw};

    /// Asks for one byte and returns the verdict with the request.
    async fn reach(answer: &'static str) -> (crate::Result<bool>, String) {
        let (base, mut seen) = serve_raw(answer).await;
        let client = Client::new(&base, device()).unwrap();
        let verdict = client.reach_original("i", "s", false).await;
        (verdict, seen.recv().await.unwrap())
    }

    #[tokio::test]
    async fn only_a_real_range_counts_as_seekable() {
        let (yes, request) = reach(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-1/500\r\nContent-Length: 1\r\n\r\nx",
        )
        .await;
        assert!(yes.unwrap());
        assert!(request.to_lowercase().contains("range: bytes=1-1"));

        for answer in [
            // Ignores the range and sends everything.
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc",
            // Claims to honor it, but starts over.
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-2/3\r\nContent-Length: 3\r\n\r\nabc",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 1\r\n\r\nx",
        ] {
            assert!(!reach(answer).await.0.unwrap(), "{answer}");
        }
        assert!(
            reach("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await
                .0
                .is_err()
        );
    }
}
