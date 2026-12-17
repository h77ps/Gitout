//! Core git logic for Oxigit: reads via libgit2, writes via the git CLI.

pub mod cli;
pub mod error;
pub mod graph;
pub mod helper;
pub mod model;
pub mod ops;
pub mod patch;
mod read;
mod repo;

pub use git2;
pub use cli::{CommandRecord, GitCli, Logger, git_version};
pub use error::{Error, Result};
pub use ops::Op;
pub use repo::Repo;
