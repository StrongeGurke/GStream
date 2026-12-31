//! Commands for GStream from outside: the menu of the taskbar button starts it with an argument.
//! If it runs already, the new process hands the command over and ends.
//!
//! The way between them is a named pipe that only the same user can write to. It takes a few fixed
//! words and the id of a title, nothing else, and gives nothing back.
// Nothing reaches the app from outside on Android.
#![cfg_attr(target_os = "android", allow(dead_code))]

#[cfg(not(target_os = "android"))]
use std::hash::{DefaultHasher, Hash, Hasher};
#[cfg(not(target_os = "android"))]
use std::io::Write;
#[cfg(not(target_os = "android"))]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{Receiver, channel};

#[cfg(not(target_os = "android"))]
use tokio::io::AsyncReadExt;
#[cfg(not(target_os = "android"))]
use tokio::net::windows::named_pipe::ServerOptions;

use crate::task::Rt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// Come to the front.
    Show,
    /// Go on with what was watched last.
    Resume,
    Favorites,
    Search,
    /// The page of a title, by its id on the server.
    Open(String),
}

/// Longer than any command.
const LONGEST: usize = 64;

impl Call {
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word.trim() {
            "--show" => Self::Show,
            "--resume" => Self::Resume,
            "--favorites" => Self::Favorites,
            "--search" => Self::Search,
            other => {
                let id = other.strip_prefix("--open=")?;
                let hex = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
                hex.then(|| Self::Open(id.to_owned()))?
            }
        })
    }

    /// The argument for the command line, which is also what goes through the pipe.
    pub fn argument(&self) -> String {
        match self {
            Self::Show => "--show".into(),
            Self::Resume => "--resume".into(),
            Self::Favorites => "--favorites".into(),
            Self::Search => "--search".into(),
            Self::Open(id) => format!("--open={id}"),
        }
    }
}

#[cfg(not(target_os = "android"))]
/// One pipe per profile, so that test profiles and other users of this PC have their own.
fn pipe() -> String {
    let mut h = DefaultHasher::new();
    crate::config::Config::path().hash(&mut h);
    std::env::var_os("USERNAME").hash(&mut h);
    format!(r"\\.\pipe\gstream-{:016x}", h.finish())
}

#[cfg(not(target_os = "android"))]
/// Gives the command to a GStream that runs already. False if there is none.
pub fn hand_over(call: &Call) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    let Ok(mut to) = std::fs::OpenOptions::new().write(true).open(pipe()) else {
        return false;
    };
    // This process was started by a click and may come to the front, the other one may not.
    // SAFETY: no preconditions.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    to.write_all(call.argument().as_bytes()).is_ok()
}

#[cfg(not(target_os = "android"))]
/// Takes commands of processes started later, for as long as GStream runs.
pub fn listen(rt: &Rt) -> Receiver<Call> {
    let (tx, rx) = channel();
    let ctx = rt.ctx.clone();
    rt.spawn(async move {
        if let Err(e) = serve(pipe(), tx, move || ctx.request_repaint()).await {
            // A second window of the same profile: the first one takes the commands.
            log::info!("no commands from the taskbar here: {e}");
        }
    });
    rx
}

#[cfg(not(target_os = "android"))]
async fn serve(name: String, tx: Sender<Call>, wake: impl Fn()) -> std::io::Result<()> {
    let options = |first| {
        let mut o = ServerOptions::new();
        // Inbound only and never from another PC; by default only the same user may write.
        o.access_outbound(false)
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .in_buffer_size(LONGEST as u32);
        o
    };
    let mut server = options(true).create(&name)?;
    loop {
        server.connect().await?;
        let next = options(false).create(&name)?;
        let mut client = std::mem::replace(&mut server, next);
        let mut buf = [0; LONGEST + 1];
        let mut len = 0;
        // Whoever connects and says nothing must not block the others for long.
        let read = async {
            while len < buf.len() {
                match client.read(&mut buf[len..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => len += n,
                }
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), read).await;
        let word = std::str::from_utf8(&buf[..len]).unwrap_or_default();
        if let Some(call) = Call::parse(word).filter(|_| len <= LONGEST) {
            if tx.send(call).is_err() {
                return Ok(());
            }
            wake();
        }
    }
}

/// There is only ever one activity, so there is nobody to hand anything to.
#[cfg(target_os = "android")]
pub fn hand_over(_call: &Call) -> bool {
    false
}

#[cfg(target_os = "android")]
pub fn listen(_rt: &Rt) -> Receiver<Call> {
    channel().1
}

#[cfg(not(target_os = "android"))]
#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789ABCDEF";

    #[test]
    fn only_known_words_are_commands() {
        for call in [
            Call::Show,
            Call::Resume,
            Call::Favorites,
            Call::Search,
            Call::Open(ID.into()),
        ] {
            assert_eq!(Call::parse(&call.argument()), Some(call));
        }
        for odd in [
            "",
            "--open=",
            "--open=../../x",
            "--open=0123",
            "--reset",
            "--open=0123456789abcdef0123456789abcdeg",
            "--open=https://example.org/0123456789",
        ] {
            assert_eq!(Call::parse(odd), None, "{odd}");
        }
    }

    #[test]
    fn commands_reach_the_running_one_and_noise_doesnt() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let name = format!(r"\\.\pipe\gstream-test-{}", std::process::id());
        let (tx, rx) = channel();
        rt.spawn({
            let name = name.clone();
            async move { drop(serve(name, tx, || {}).await) }
        });
        let say = |bytes: &[u8]| {
            // The next instance may take a moment.
            for _ in 0..200 {
                if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&name) {
                    let _ = f.write_all(bytes);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("nobody listens");
        };
        say(b"\xff\xfe\x00nonsense");
        say(&[b'-'; 5000]);
        say(b"--favorites");
        say(Call::Open(ID.into()).argument().as_bytes());
        let get = || rx.recv_timeout(std::time::Duration::from_secs(5));
        assert_eq!(get(), Ok(Call::Favorites));
        assert_eq!(get(), Ok(Call::Open(ID.into())));
        assert!(rx.try_recv().is_err());
    }
}
