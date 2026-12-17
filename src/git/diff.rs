use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    path::Path,
};

use crate::{
    display::safe_line,
    domain::{BoundaryReason, Commit, History, ObjectId},
    error::Error,
};

use super::{
    process::{Cancellation, GitRunner, Operation},
    repository::discover,
};

const STATUS_LIMIT: usize = 8 * 1024 * 1024;
const PATCH_BYTES: usize = 2 * 1024 * 1024;
const PATCH_LINES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base {
    Root,
    Parent(ObjectId),
    Unavailable,
}

impl Base {
    pub fn for_commit(history: &History, commit: &Commit) -> Self {
        if history.boundaries.iter().any(|boundary| {
            boundary.child == commit.id && boundary.reason == BoundaryReason::Shallow
        }) {
            Self::Unavailable
        } else if let Some(first) = commit.parents.first() {
            Self::Parent(first.clone())
        } else {
            Self::Root
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub status: String,
    pub old: Option<Vec<u8>>,
    pub path: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub text: String,
    pub binary: bool,
    pub truncated: bool,
}

fn args(base: &Base, id: &ObjectId, format: &[&str]) -> Result<(Operation, Vec<OsString>), Error> {
    let (op, mut args): (_, Vec<OsString>) = match base {
        Base::Root => (
            Operation::DiffTree,
            vec!["--root".into(), "--no-commit-id".into(), "-r".into()],
        ),
        Base::Parent(_) => (Operation::Diff, Vec::new()),
        Base::Unavailable => {
            return Err(Error::UnsupportedRepository(
                "first parent is unavailable in shallow history",
            ));
        }
    };
    args.extend(["--no-ext-diff", "--no-textconv", "--no-color", "-M"].map(OsString::from));
    args.extend(format.iter().map(OsString::from));
    if let Base::Parent(parent) = base {
        args.push(parent.as_str().into());
    }
    args.extend([id.as_str().into(), "--".into()]);
    Ok((op, args))
}

pub fn changes(
    runner: &GitRunner,
    repository: &Path,
    id: &ObjectId,
    base: &Base,
    cancellation: &Cancellation,
) -> Result<Vec<ChangedFile>, Error> {
    let (op, args) = args(base, id, &["--name-status", "-z"])?;
    let repo = discover(runner, repository, cancellation)?;
    let cwd = repo.worktree.as_deref().unwrap_or(&repo.git_dir);
    let output = runner
        .run(cwd, op, args, b"", STATUS_LIMIT, cancellation)?
        .require_success(op)?;
    parse_status(&output.stdout)
}

pub fn patch(
    runner: &GitRunner,
    repository: &Path,
    id: &ObjectId,
    base: &Base,
    file: &ChangedFile,
    cancellation: &Cancellation,
) -> Result<Patch, Error> {
    let (op, mut args) = args(base, id, &["-p"])?;
    if let Some(old) = &file.old {
        args.push(OsStr::from_bytes(old).to_owned());
    }
    args.push(OsStr::from_bytes(&file.path).to_owned());
    let repo = discover(runner, repository, cancellation)?;
    let cwd = repo.worktree.as_deref().unwrap_or(&repo.git_dir);
    let (bytes, truncated) =
        runner.run_patch(cwd, op, args, PATCH_BYTES, PATCH_LINES, cancellation)?;
    let raw = String::from_utf8_lossy(&bytes);
    let binary = raw
        .lines()
        .any(|line| line.starts_with("Binary files ") && line.ends_with(" differ"));
    let text = raw
        .split_inclusive('\n')
        .fold(String::with_capacity(raw.len()), |mut out, line| {
            let (line, suffix) = line
                .strip_suffix('\n')
                .map_or((line, ""), |line| (line, "\n"));
            out.push_str(&safe_line(line, line.len()));
            out.push_str(suffix);
            out
        });
    Ok(Patch {
        text,
        binary,
        truncated,
    })
}

fn parse_status(bytes: &[u8]) -> Result<Vec<ChangedFile>, Error> {
    let invalid = || Error::CorruptData("invalid Git name-status record");
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut fields = bytes
        .strip_suffix(b"\0")
        .ok_or_else(invalid)?
        .split(|&b| b == 0);
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let Some((&code, score)) = status.split_first() else {
            return Err(invalid());
        };
        if !code.is_ascii_uppercase() || !score.iter().all(u8::is_ascii_digit) {
            return Err(invalid());
        }
        let first = fields
            .next()
            .filter(|p| !p.is_empty())
            .ok_or_else(invalid)?
            .to_vec();
        let (old, path) = if matches!(code, b'R' | b'C') {
            let second = fields
                .next()
                .filter(|p| !p.is_empty())
                .ok_or_else(invalid)?
                .to_vec();
            (Some(first), second)
        } else {
            (None, first)
        };
        files.push(ChangedFile {
            status: String::from_utf8_lossy(status).into_owned(),
            old,
            path,
        });
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_retains_native_paths_and_unrecognized_uppercase_status() {
        let parsed = parse_status(b"C075\0old\xff\0-new\n\t\0T\0type\0Z\0future\0").unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].old.as_deref(), Some(b"old\xff".as_slice()));
        assert_eq!(parsed[0].path, b"-new\n\t");
        assert_eq!(parsed[1].status, "T");
        assert_eq!(parsed[2].status, "Z");
        for malformed in [
            b"R100\0old\0".as_slice(),
            b"A\0\0",
            b"A\0name",
            b"!\0name\0",
        ] {
            assert!(matches!(
                parse_status(malformed),
                Err(Error::CorruptData(_))
            ));
        }
    }
}
