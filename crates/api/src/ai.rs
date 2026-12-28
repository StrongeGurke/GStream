//! Asks an assistant that speaks the OpenAI chat protocol, on this PC or elsewhere. Goes through
//! `net` like everything else, so Tor mode and its kill switch apply. The answer is text and is
//! only ever shown.

use std::time::Duration;

use reqwest::{Method, Url, header};
use serde::Deserialize;

use crate::client::decode;
use crate::error::{Error, Result};
use crate::net::{self, is_local};

/// Answers are a few sentences. Whatever is longer isn't read.
const MAX_ANSWER: usize = 1 << 20;

/// The address requests go to, or why it can't be used.
pub fn endpoint(base: &str) -> std::result::Result<Url, &'static str> {
    let url = Url::parse(base.trim()).map_err(|_| "That isn't a web address.")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("That isn't a web address.");
    }
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() {
        return Err("The address must not contain credentials or a question mark.");
    }
    if url.scheme() == "http" && !is_local(url.as_str()) {
        return Err("Outside of your own network the address has to start with https://.");
    }
    Url::parse(&format!(
        "{}/chat/completions",
        url.as_str().trim_end_matches('/')
    ))
    .map_err(|_| "That isn't a web address.")
}

#[derive(Deserialize)]
struct Completion {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    content: Option<String>,
}

/// One question, one answer. Nothing of earlier questions is sent.
pub async fn ask(
    base: &str,
    model: &str,
    key: Option<&str>,
    system: &str,
    question: &str,
) -> Result<String> {
    let url = endpoint(base).map_err(|e| Error::Playback(e.into()))?;
    let body = serde_json::json!({
        "model": model,
        "stream": false,
        "max_tokens": 600,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": question},
        ],
    });
    let mut request = net::request(Method::POST, url.as_str())
        // Local models take their time.
        .timeout(Duration::from_secs(180))
        .json(&body);
    if let Some(key) = key.filter(|k| !k.is_empty()) {
        request = request.header(header::AUTHORIZATION, format!("Bearer {key}"));
    }
    let mut res = request.send().await?;
    if !res.status().is_success() {
        return Err(Error::Server(res.status().as_u16()));
    }
    let mut out = Vec::new();
    while let Some(part) = res.chunk().await? {
        out.extend(part);
        if out.len() > MAX_ANSWER {
            return Err(Error::TooLarge);
        }
    }
    let answer: Completion = decode(&out)?;
    answer
        .choices
        .into_iter()
        .find_map(|c| c.message.content)
        .filter(|t| !t.trim().is_empty())
        .ok_or(Error::Decode("no answer".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::serve;

    #[test]
    fn keeps_unencrypted_addresses_at_home() {
        assert_eq!(
            endpoint("http://127.0.0.1:11434/v1/").unwrap().as_str(),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        assert!(endpoint("https://api.example.com/v1").is_ok());
        for bad in [
            "http://api.example.com/v1",
            "file:///c:/x",
            "https://user:pw@example.com/v1",
            "https://example.com/v1?key=1",
            "",
        ] {
            assert!(endpoint(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn sends_the_key_and_reads_the_answer() {
        let (base, mut seen) = serve(
            "200 OK",
            r#"{"choices":[{"message":{"role":"assistant","content":"Meow"}}]}"#,
        )
        .await;
        let got = ask(&base, "m", Some("sk-test"), "s", "q").await;
        assert_eq!(got.as_deref(), Ok("Meow"));
        let request = seen.recv().await.unwrap().to_lowercase();
        assert!(request.contains("post /chat/completions"));
        assert!(request.contains("authorization: bearer sk-test"));
    }

    #[tokio::test]
    async fn a_missing_model_is_an_error() {
        let (base, _seen) = serve("404 Not Found", "{}").await;
        assert_eq!(
            ask(&base, "m", None, "s", "q").await,
            Err(Error::Server(404))
        );
    }
}
