use std::path::Path;

use crate::{domain::ObjectId, error::Error};

use super::{
    process::{Cancellation, GitRunner, Operation},
    repository::discover,
};

const MESSAGE_LIMIT: usize = 1024 * 1024;

/// Read the full message for a validated object ID, never a mutable ref.
pub fn message(
    runner: &GitRunner,
    repository: &Path,
    id: &ObjectId,
    cancellation: &Cancellation,
) -> Result<String, Error> {
    let repo = discover(runner, repository, cancellation)?;
    let cwd = repo.worktree.as_deref().unwrap_or(&repo.git_dir);
    let bytes = runner
        .run(
            cwd,
            Operation::Show,
            [
                "-s",
                "-z",
                "--no-show-signature",
                "--no-color",
                "--no-notes",
                "--encoding=UTF-8",
                "--format=tformat:%B",
                id.as_str(),
                "--",
            ],
            b"",
            MESSAGE_LIMIT,
            cancellation,
        )?
        .require_success(Operation::Show)?
        .stdout;
    let body = bytes
        .strip_suffix(b"\0")
        .ok_or(Error::CorruptData("unterminated commit message"))?;
    Ok(String::from_utf8_lossy(body).into_owned())
}
