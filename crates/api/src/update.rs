//! Looks for new versions of GStream among its releases on GitHub and gets their files. Goes
//! through `net` like everything else, so Tor mode and its kill switch apply.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use reqwest::Method;
use serde::Deserialize;

use crate::client::decode;
use crate::error::{Error, Result};
use crate::net::{self, Answer};

/// The file that names the others and their checksums.
pub const SUMS: &str = "SHA256SUMS.txt";
/// Its signature.
pub const SIGNATURE: &str = "SHA256SUMS.txt.sig";
/// Texts are short. Whatever is longer isn't one of ours.
const MAX_TEXT: usize = 2 << 20;
/// How long GitHub may be silent in the middle of a file.
const PATIENCE: Duration = Duration::from_secs(60);

/// Where releases come from.
#[derive(Clone, Debug)]
pub struct Source {
    pub api: String,
    pub web: String,
}

impl Source {
    pub fn github(repo: &str) -> Self {
        Self {
            api: format!("https://api.github.com/repos/{repo}/releases"),
            web: format!("https://github.com/{repo}/releases"),
        }
    }

    pub fn file(&self, version: &str, name: &str) -> String {
        format!("{}/download/v{version}/{name}", self.web)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Like `2026-12-27`, empty if unknown.
    pub date: String,
    /// Markdown, empty if unknown.
    pub notes: String,
}

#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// The latest versions, newest first.
pub async fn releases(source: &Source) -> Result<Vec<Release>> {
    let url = format!("{}?per_page=20", source.api);
    let res = net::request(Method::GET, &url).send().await?;
    if matches!(res.status().as_u16(), 403 | 429) {
        // GitHub counts requests per address, and through Tor many people share one. The files
        // themselves aren't counted, and they name their version.
        return latest(source).await.map(|r| vec![r]);
    }
    let entries: Vec<Entry> = decode(&text(res).await?)?;
    let mut out: Vec<Release> = entries
        .into_iter()
        .filter(|e| !e.draft && !e.prerelease)
        .filter_map(|e| {
            Some(Release {
                version: number(e.tag_name.strip_prefix('v')?)?,
                date: e
                    .published_at
                    .unwrap_or_default()
                    .chars()
                    .take(10)
                    .collect(),
                notes: e.body.unwrap_or_default().replace('\r', ""),
            })
        })
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse(parts(&r.version)));
    Ok(out)
}

async fn latest(source: &Source) -> Result<Release> {
    let sums = small(&format!("{}/latest/download/{SUMS}", source.web)).await?;
    let sums = String::from_utf8_lossy(&sums);
    let version = sums
        .split_whitespace()
        .find_map(|w| number(w.strip_prefix("GStream-")?.split('-').next()?));
    Ok(Release {
        version: version.ok_or(Error::NotFound)?,
        ..Default::default()
    })
}

/// A short file as a whole.
pub async fn small(url: &str) -> Result<Vec<u8>> {
    text(net::request(Method::GET, url).send().await?).await
}

async fn text(mut res: Answer) -> Result<Vec<u8>> {
    if !res.status().is_success() {
        return Err(Error::Server(res.status().as_u16()));
    }
    let mut out = Vec::new();
    while let Some(part) = res.chunk().await? {
        out.extend(part);
        if out.len() > MAX_TEXT {
            return Err(Error::TooLarge);
        }
    }
    Ok(out)
}

/// Writes `url` to a file. `each` sees every part together with how much there is so far and in
/// total, if that is known.
pub async fn download(
    url: &str,
    to: &Path,
    limit: u64,
    mut each: impl FnMut(&[u8], u64, Option<u64>),
) -> Result<()> {
    let failed = |_| Error::Playback("The file couldn't be saved.".into());
    let request = net::request(Method::GET, url)
        // Slow lines are fine, `PATIENCE` notices the dead ones.
        .timeout(Duration::from_secs(6 * 3600));
    let mut res = request.send().await?;
    if !res.status().is_success() {
        return Err(Error::Server(res.status().as_u16()));
    }
    let total = res.content_length();
    if total.is_some_and(|t| t > limit) {
        return Err(Error::TooLarge);
    }
    let mut file = std::fs::File::create(to).map_err(failed)?;
    let mut done = 0;
    loop {
        let part = tokio::time::timeout(PATIENCE, res.chunk()).await;
        let Some(part) = part.map_err(|_| Error::Timeout)?? else {
            break;
        };
        done += part.len() as u64;
        if done > limit {
            return Err(Error::TooLarge);
        }
        file.write_all(&part).map_err(failed)?;
        each(&part, done, total);
    }
    if total.is_some_and(|t| t != done) {
        return Err(Error::Unreachable);
    }
    file.sync_all().map_err(failed)
}

/// Only plain versions like `1.2.3`, because they end up in addresses and names of files.
fn number(v: &str) -> Option<String> {
    let plain = v.split('.').count() == 3
        && v.split('.')
            .all(|p| (1..=6).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    plain.then(|| v.to_owned())
}

fn parts(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer(a: &str, b: &str) -> bool {
    parts(a) > parts(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::serve;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.10.0", "0.9.3") && is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0") && !is_newer("0.1.0", "0.2.0"));
        for odd in ["1.2", "1.2.3-beta", "1.2.3/../x", "", "1..3", "1.2.3.4"] {
            assert_eq!(number(odd), None, "{odd}");
        }
    }

    #[tokio::test]
    async fn lists_only_real_releases() {
        let body = r##"[
            {"tag_name":"deps","prerelease":true,"body":"x"},
            {"tag_name":"v0.9.0","published_at":"2026-01-02T03:04:05Z","body":"- a\r\n- b"},
            {"tag_name":"v0.10.0","body":null},
            {"tag_name":"v0.11.0","draft":true},
            {"tag_name":"v9.9.9-evil/../.."}
        ]"##;
        let (base, _rx) = serve("200 OK", body).await;
        let source = Source {
            api: base.clone(),
            web: base,
        };
        let list = releases(&source).await.unwrap();
        let versions: Vec<_> = list.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["0.10.0", "0.9.0"]);
        assert_eq!(
            (list[1].date.as_str(), list[1].notes.as_str()),
            ("2026-01-02", "- a\n- b")
        );
    }

    #[tokio::test]
    async fn downloads_have_a_limit() {
        let (base, _rx) = serve("200 OK", "0123456789").await;
        let to = std::env::temp_dir().join(format!("gstream-download-{}", std::process::id()));
        let r = download(&base, &to, 5, |_, _, _| {}).await;
        assert_eq!(r, Err(Error::TooLarge));
        let _ = std::fs::remove_file(to);
    }
}
