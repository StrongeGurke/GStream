//! Update check against GitHub releases. Sends nothing but the request itself.

use serde::Deserialize;

use crate::client::decode;
use crate::error::Result;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
}

/// Returns version and page of the latest release if it is newer than `current`.
pub async fn newer_release(repo: &str, current: &str) -> Result<Option<(String, String)>> {
    let http = reqwest::Client::builder()
        .user_agent("GStream")
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let res = http
        .get(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(crate::Error::Server(res.status().as_u16()));
    }
    let r: Release = decode(&res.bytes().await?)?;
    let version = r.tag_name.trim_start_matches('v').to_owned();
    Ok(is_newer(&version, current).then_some((version, r.html_url)))
}

fn is_newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| {
        v.split(['.', '-'])
            .take(3)
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    parse(a) > parse(b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn compares_versions() {
        use super::is_newer;
        assert!(is_newer("0.10.0", "0.9.3") && is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0") && !is_newer("0.1.0", "0.2.0"));
    }
}
