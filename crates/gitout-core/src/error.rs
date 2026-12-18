use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Git2(#[from] git2::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// A git CLI invocation exited unsuccessfully.
    #[error("git {command} failed: {message}")]
    Command { command: String, message: String },
    #[error("git executable not found; please install git and make sure it is on PATH")]
    GitMissing,
    #[error("{0}")]
    Other(String),
}

impl Error {
    pub fn other(msg: impl Into<String>) -> Self {
        Error::Other(msg.into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
