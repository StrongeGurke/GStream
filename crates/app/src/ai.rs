//! The optional assistant: where questions go, and nothing else. Off unless somebody turns it on.
//! Keys live in the Windows Credential Manager, bound to the address they were entered for, so
//! changing the address never sends a key somewhere else. A program is started directly, without a
//! shell, with the arguments from the settings and nothing from the question or an answer in them.
// Android starts no programs, so the limits for them stay unused there.
#![cfg_attr(target_os = "android", allow(dead_code))]

#[cfg(not(target_os = "android"))]
use std::io::{Read, Write};
use std::path::{Component, Path, Prefix};
#[cfg(not(target_os = "android"))]
use std::process::{Command, Stdio};
use std::time::Duration;
#[cfg(not(target_os = "android"))]
use std::time::Instant;

use gstream_api::Error;
use serde::{Deserialize, Serialize};

use crate::i18n::{mark, tr, tr_with};
use crate::secrets;

const LONGEST: Duration = Duration::from_secs(180);
const MOST: u64 = 64 << 10;

/// What `gstream_api::ai::endpoint` may say, translated where it is shown.
#[allow(dead_code)] // Read by the test of the translations.
const ADDRESS_PROBLEMS: [&str; 3] = [
    mark("That isn't a web address."),
    mark("The address must not contain credentials or a question mark."),
    mark("Outside of your own network the address has to start with https://."),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A server that speaks the OpenAI chat protocol, at home or elsewhere.
    #[default]
    Server,
    /// A program on this PC that reads the question and writes the answer.
    Program,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    pub kind: Kind,
    pub url: String,
    pub model: String,
    pub program: String,
    /// One argument per line.
    pub arguments: String,
    /// Also say which page is open and what is playing.
    pub share_context: bool,
}

/// Addresses to start from.
pub const PRESETS: [(&str, &str); 3] = [
    ("Ollama", "http://127.0.0.1:11434/v1"),
    ("LM Studio", "http://127.0.0.1:1234/v1"),
    ("llama.cpp", "http://127.0.0.1:8080/v1"),
];

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            kind: Kind::Server,
            url: PRESETS[0].1.into(),
            model: String::new(),
            program: String::new(),
            arguments: String::new(),
            share_context: false,
        }
    }
}

impl AiConfig {
    fn key_name(&self) -> String {
        format!("assistant@{}", self.url.trim().trim_end_matches('/'))
    }

    pub fn has_key(&self) -> bool {
        secrets::load(&self.key_name()).is_some()
    }

    /// An empty key removes it.
    pub fn set_key(&self, key: &str) -> bool {
        if key.is_empty() {
            secrets::delete(&self.key_name());
            true
        } else {
            secrets::store(&self.key_name(), key)
        }
    }

    /// Who receives a question, to show before one is sent.
    pub fn destination(&self) -> String {
        match self.kind {
            Kind::Program => tr_with(
                "The program {program} on this PC. It may use the internet on its own.",
                &[("program", &file_name(&self.program))],
            ),
            Kind::Server => match gstream_api::ai::endpoint(&self.url) {
                Ok(url) if gstream_api::net::is_local(url.as_str()) => tr_with(
                    "{host}, on this PC or in your network.",
                    &[("host", &url.host_str().unwrap_or_default())],
                ),
                Ok(url) => tr_with(
                    "{host}, on the internet. It sees your question.",
                    &[("host", &url.host_str().unwrap_or_default())],
                ),
                Err(e) => tr(e).to_owned(),
            },
        }
    }

    /// What is wrong with the settings, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Server => match gstream_api::ai::endpoint(&self.url) {
                Err(e) => Some(tr(e)),
                Ok(_) if self.model.trim().is_empty() => Some(tr("Choose a model first.")),
                Ok(_) => None,
            },
            Kind::Program => program_problem(&self.program),
        }
    }
}

fn file_name(path: &str) -> String {
    Path::new(path.trim())
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Only a real program, named with its whole path. Scripts would run through a shell.
fn program_problem(path: &str) -> Option<&'static str> {
    let path = Path::new(path.trim());
    let exe = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    // `\\server\share`, also with forward slashes, would run a program from the network.
    let network = matches!(
        path.components().next(),
        Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..) | Prefix::DeviceNS(_))
    );
    if !path.is_absolute() || !exe || network {
        Some(tr(
            "Enter the full path of a program that ends in .exe, on this PC.",
        ))
    } else if !path.is_file() {
        Some(tr("There is no program at this path."))
    } else {
        None
    }
}

/// Sends one question. Runs off the UI thread.
pub async fn ask(cfg: AiConfig, system: String, question: String) -> gstream_api::Result<String> {
    if !cfg.enabled {
        return Err(Error::Playback(tr("The assistant is off.").into()));
    }
    if let Some(problem) = cfg.problem() {
        return Err(Error::Playback(problem.into()));
    }
    match cfg.kind {
        Kind::Server => {
            let key = secrets::load(&cfg.key_name());
            gstream_api::ai::ask(
                &cfg.url,
                cfg.model.trim(),
                key.as_deref(),
                &system,
                &question,
            )
            .await
        }
        Kind::Program => {
            // It would go online past Tor.
            if gstream_api::net::route() != gstream_api::net::Route::Direct {
                return Err(Error::Playback(
                    tr("Programs can't be used in Tor mode, they would go around it.").into(),
                ));
            }
            let input = format!("{system}\n\n{question}\n");
            tokio::task::spawn_blocking(move || run(&cfg, input))
                .await
                .map_err(|_| Error::Playback(tr("That didn't work.").into()))?
        }
    }
}

#[cfg(not(target_os = "android"))]
fn run(cfg: &AiConfig, input: String) -> gstream_api::Result<String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let failed = || Error::Playback(tr("The program couldn't be run.").into());
    let mut child = Command::new(cfg.program.trim())
        .args(cfg.arguments.lines().filter(|a| !a.is_empty()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|_| failed())?;
    let (mut stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let writer = std::thread::spawn(move || {
        if let Some(mut pipe) = stdin.take() {
            // A program that doesn't read its input is fine too.
            let _ = pipe.write_all(input.as_bytes());
        }
    });
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(pipe) = stdout {
            let _ = pipe.take(MOST).read_to_end(&mut out);
        }
        out
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|_| failed())? {
            Some(status) => break status,
            // Also ends a program that writes more than is read.
            None if started.elapsed() > LONGEST || reader.is_finished() => {
                std::thread::sleep(Duration::from_millis(200));
                if let Some(status) = child.try_wait().map_err(|_| failed())? {
                    break status;
                }
                let _ = child.kill();
                break child.wait().map_err(|_| failed())?;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let _ = writer.join();
    // A program it started may keep the pipe open, so only what is finished is taken.
    let waited = Instant::now();
    while !reader.is_finished() && waited.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !reader.is_finished() {
        return Err(failed());
    }
    let out = reader.join().map_err(|_| failed())?;
    let text = String::from_utf8_lossy(&out).trim().to_owned();
    if text.is_empty() || (!status.success() && out.len() < MOST as usize) {
        return Err(failed());
    }
    Ok(text)
}

/// Android lets no app start programs of its own choice.
#[cfg(target_os = "android")]
fn run(_cfg: &AiConfig, _input: String) -> gstream_api::Result<String> {
    Err(Error::Playback(tr("The program couldn't be run.").into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(name: &str) -> String {
        format!(
            r"{}\System32\{name}",
            std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
        )
    }

    #[test]
    fn only_real_local_programs_are_accepted() {
        for bad in [
            "cmd",
            "cmd.exe",
            r"C:\x\run.bat",
            r"C:\x\run.cmd",
            r"\\server\share\a.exe",
            "//server/share/a.exe",
            r"C:\does\not\exist.exe",
        ] {
            assert!(program_problem(bad).is_some(), "{bad}");
        }
        assert_eq!(program_problem(&system("findstr.exe")), None);
    }

    #[test]
    fn the_question_is_input_and_never_an_argument() {
        let cfg = AiConfig {
            kind: Kind::Program,
            program: system("findstr.exe"),
            // Repeats every line of its input.
            arguments: "^".into(),
            ..Default::default()
        };
        let out = run(&cfg, "hello & calc.exe\n".into()).unwrap();
        assert_eq!(out, "hello & calc.exe");
    }

    #[test]
    fn every_address_problem_can_be_translated() {
        for bad in ["", "https://a@example.com", "http://example.com"] {
            let problem = gstream_api::ai::endpoint(bad).unwrap_err();
            assert!(ADDRESS_PROBLEMS.contains(&problem), "{problem}");
        }
    }

    #[test]
    fn off_means_nothing_happens() {
        let cfg = AiConfig::default();
        assert!(!cfg.enabled && !cfg.share_context);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert!(rt.block_on(ask(cfg, String::new(), "q".into())).is_err());
    }
}
