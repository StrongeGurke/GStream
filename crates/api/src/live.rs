//! Live TV: channels, guide, recordings and timers.

use reqwest::Method;
use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::models::*;

impl Client {
    pub async fn channels(&self) -> Result<Vec<Item>> {
        let mut q = self.user_query();
        q.extend([
            ("addCurrentProgram", "true".into()),
            ("enableFavoriteSorting", "true".into()),
            ("limit", "1000".into()),
        ]);
        Ok(self.get::<ItemList>("/LiveTv/Channels", &q).await?.items)
    }

    /// Programs overlapping the given ISO 8601 window.
    pub async fn guide(&self, from: &str, to: &str) -> Result<Vec<Item>> {
        let mut q = self.user_query();
        q.extend([
            ("minEndDate", from.to_owned()),
            ("maxStartDate", to.to_owned()),
            ("sortBy", "StartDate".into()),
            ("enableImages", "false".into()),
            ("enableTotalRecordCount", "false".into()),
            ("fields", "Overview".into()),
        ]);
        Ok(self.get::<ItemList>("/LiveTv/Programs", &q).await?.items)
    }

    pub async fn recordings(&self) -> Result<Vec<Item>> {
        Ok(self
            .get::<ItemList>("/LiveTv/Recordings", &self.user_query())
            .await?
            .items)
    }

    pub async fn timers(&self) -> Result<Vec<Timer>> {
        Ok(self.get::<TimerList>("/LiveTv/Timers", &[]).await?.items)
    }

    pub async fn series_timers(&self) -> Result<Vec<Timer>> {
        Ok(self
            .get::<TimerList>("/LiveTv/SeriesTimers", &[("sortBy", "SortName".into())])
            .await?
            .items)
    }

    /// Schedules a recording with the server's default padding.
    pub async fn record(&self, program: &str, series: bool) -> Result<()> {
        let defaults: Value = self
            .get(
                "/LiveTv/Timers/Defaults",
                &[("programId", program.to_owned())],
            )
            .await?;
        self.post(
            if series {
                "/LiveTv/SeriesTimers"
            } else {
                "/LiveTv/Timers"
            },
            defaults,
        )
        .await
    }

    pub async fn cancel_timer(&self, id: &str, series: bool) -> Result<()> {
        let kind = if series { "SeriesTimers" } else { "Timers" };
        self.send(Method::DELETE, &format!("/LiveTv/{kind}/{id}"), &[], None)
            .await
    }
}
