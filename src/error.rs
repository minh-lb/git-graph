use std::{io, process::ExitCode};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Git was not found on PATH")]
    GitMissing,
    #[error("not a Git repository")]
    InvalidRepository,
    #[error("unsupported Git repository: {0}")]
    UnsupportedRepository(&'static str),
    #[error("branch not found or ambiguous: {0}")]
    InvalidRef(String),
    #[error("Git {operation} failed (exit {status:?}): {diagnostic}")]
    GitFailure {
        operation: &'static str,
        status: Option<i32>,
        /// Display-safe, bounded diagnostic, not raw command arguments.
        diagnostic: String,
    },
    #[error("invalid Git data: {0}")]
    CorruptData(&'static str),
    #[error("Git operation timed out")]
    Timeout,
    #[error("operation cancelled")]
    Cancelled,
    #[error("resource limit exceeded: {0}")]
    ResourceLimit(&'static str),
    #[error("terminal I/O failed: {0}")]
    Terminal(#[source] io::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    Success = 0,
    RuntimeError = 1,
    UsageError = 2,
    Interrupted = 130,
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> Self {
        Self::from(exit as u8)
    }
}
