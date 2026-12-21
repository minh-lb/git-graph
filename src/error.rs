use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Git was not found. Install Git 2.43 or newer.")]
    GitMissing,
    #[error("Found Git {major}.{minor}. Git Graph needs Git 2.43 or newer on its PATH.")]
    UnsupportedGit { major: u32, minor: u32 },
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
    #[error("History changed since opening this graph; reload before loading older commits")]
    HistoryChanged,
    #[error("The selected branches have no common ancestor")]
    NoMergeBase,
    #[error(
        "The selected branches have multiple merge bases; a single reliable comparison base is unavailable"
    )]
    MultipleMergeBases,
    #[error("Git operation timed out")]
    Timeout,
    #[error("operation cancelled")]
    Cancelled,
    #[error("resource limit exceeded: {0}")]
    ResourceLimit(&'static str),
    #[error("{0}")]
    EditorUnavailable(&'static str),
    #[error(transparent)]
    Io(#[from] io::Error),
}
