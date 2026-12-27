use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Errors are phrased for users and never contain URLs, headers or response bodies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Unreachable,
    Timeout,
    Unauthorized,
    Forbidden,
    NotFound,
    Server(u16),
    Decode(String),
    NotJellyfin,
    TooLarge,
    Playback(String),
    Refused(crate::Refusal),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable => {
                f.write_str("Can't reach the server. Check the address and your connection.")
            }
            Self::Timeout => f.write_str("The server took too long to respond."),
            Self::Unauthorized => {
                f.write_str("Your session has expired or the credentials are wrong.")
            }
            Self::Forbidden => f.write_str("Your account isn't allowed to do this."),
            Self::NotFound => f.write_str("This item no longer exists on the server."),
            Self::Server(code) => write!(f, "The server reported an error ({code})."),
            Self::Decode(what) => write!(f, "The server sent an unexpected response ({what})."),
            Self::NotJellyfin => f.write_str("No Jellyfin server found at this address."),
            Self::TooLarge => f.write_str("This file is too large to open here."),
            Self::Playback(why) => f.write_str(why),
            Self::Refused(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else if e.is_decode() {
            Self::Decode("invalid data".into())
        } else {
            Self::Unreachable
        }
    }
}
