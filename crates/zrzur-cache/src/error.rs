use std::fmt;

/// Anything that went wrong in the cache.
///
/// The cache is only ever a copy of what the server has: a caller can log
/// an error and go on without it (start online, keep the draft in memory).
#[derive(Debug)]
pub enum Error {
    /// The account id is not usable as a file name
    BadAccountId,
    /// SQLite refused (disk full, locked, damaged file …)
    Sqlite(rusqlite::Error),
    /// A value could not be turned into JSON
    Encode(serde_json::Error),
    /// The cipher could not seal or open a value
    Cipher(String),
    /// Files could not be created or removed
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadAccountId => write!(f, "account id must be 1-64 of [A-Za-z0-9_-]"),
            Error::Sqlite(e) => write!(f, "cache database: {e}"),
            Error::Encode(e) => write!(f, "cache encoding: {e}"),
            Error::Cipher(e) => write!(f, "cache cipher: {e}"),
            Error::Io(e) => write!(f, "cache files: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sqlite(e) => Some(e),
            Error::Encode(e) => Some(e),
            Error::Io(e) => Some(e),
            Error::BadAccountId | Error::Cipher(_) => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sqlite(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Encode(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
