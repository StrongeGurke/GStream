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

    /// Fetches the first bytes of an original file. Returns whether seeking will work.
    pub async fn reach_original(&self, item: &str, source: &str, audio: bool) -> Result<bool> {
        let kind = if audio { "Audio" } else { "Videos" };
        let res = self
            .request(
                Method::GET,
                &format!("/{kind}/{item}/stream?static=true&mediaSourceId={source}"),
            )
            .header(header::RANGE, "bytes=0-1")
            .send()
            .await?;
        // Dropping the response closes the connection, so a server that ignores the range
        // doesn't send the whole file.
        crate::client::check(res).map(|r| r.status().as_u16() == 206)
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
