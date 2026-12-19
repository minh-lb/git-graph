//! Explicit branch mutations. History and diff commands never enable transport.

use std::{
    fs::{self, DirBuilder},
    io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::Deserialize;

use crate::{
    domain::{ObjectFormat, ObjectId, RepoInfo},
    error::Error,
    git::{
        process::{BranchCommand, Cancellation, GitRunner, Operation, Output, diagnostic},
        repository::discover,
    },
};

const REPLY_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchAction {
    Create,
    Rename,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchTarget {
    Local,
    Origin,
}

/// Change only the named branch. Creation always uses an exact commit ID;
/// the current worktree is never checked out, reset or switched.
pub fn apply(
    runner: &GitRunner,
    repository: &Path,
    target: BranchTarget,
    action: BranchAction,
    name: &str,
    new_name: Option<&str>,
    commit: Option<&str>,
) -> Result<(), Error> {
    apply_intent(
        runner,
        repository,
        BranchIntent {
            target,
            action,
            name,
            new_name,
            commit,
            expected: None,
        },
    )
}

pub(crate) fn apply_reviewed(
    runner: &GitRunner,
    repository: &Path,
    target: BranchTarget,
    action: BranchAction,
    name: &str,
    new_name: Option<&str>,
    expected: &ObjectId,
) -> Result<(), Error> {
    apply_intent(
        runner,
        repository,
        BranchIntent {
            target,
            action,
            name,
            new_name,
            commit: None,
            expected: Some(expected),
        },
    )
}

struct BranchIntent<'a> {
    target: BranchTarget,
    action: BranchAction,
    name: &'a str,
    new_name: Option<&'a str>,
    commit: Option<&'a str>,
    expected: Option<&'a ObjectId>,
}

fn apply_intent(
    runner: &GitRunner,
    repository: &Path,
    intent: BranchIntent<'_>,
) -> Result<(), Error> {
    let BranchIntent {
        target,
        action,
        name,
        new_name,
        commit,
        expected,
    } = intent;
    let repo = discover(runner, repository, &Cancellation::default())?;
    let reference = validate(runner, repository, name)?;
    let change = match (action, new_name, commit) {
        (BranchAction::Create, None, Some(id)) => {
            let id = ObjectId::parse(id, repo.object_format)?;
            verify_commit(runner, repository, &id)?;
            Change::Create(id)
        }
        (BranchAction::Rename, Some(new), None) if new != name => {
            Change::Rename(new, validate(runner, repository, new)?)
        }
        (BranchAction::Delete, None, None) => Change::Delete,
        _ => return Err(Error::CorruptData("invalid branch action arguments")),
    };

    match target {
        BranchTarget::Local => {
            if let Some(expected) = expected {
                let actual = runner.run(
                    repository,
                    Operation::RevParse,
                    ["--verify", "--end-of-options", &reference],
                    b"",
                    REPLY_LIMIT,
                    &Cancellation::default(),
                )?;
                if !actual.status.success()
                    || actual.stdout.strip_suffix(b"\n") != Some(expected.as_str().as_bytes())
                {
                    return Err(branch_changed());
                }
            }
            let args = match &change {
                Change::Create(id) => vec!["--", name, id.as_str()],
                Change::Rename(new, _) => vec!["-m", "--", name, new],
                Change::Delete => vec!["-d", "--", name],
            };
            let out = runner.run_branch(repository, BranchCommand::Local, &args, &[], false)?;
            if out.status.success() {
                Ok(())
            } else {
                Err(Error::GitFailure {
                    operation: "branch",
                    status: out.status.code(),
                    diagnostic: diagnostic(&out.stderr),
                })
            }
        }
        BranchTarget::Origin => origin(
            runner, repository, &repo, name, &reference, change, expected,
        ),
    }
}

enum Change<'a> {
    Create(ObjectId),
    Rename(&'a str, String),
    Delete,
}

pub(super) fn validate(runner: &GitRunner, repository: &Path, name: &str) -> Result<String, Error> {
    let invalid = || Error::InvalidRef("enter a valid short branch name".into());
    if name.is_empty()
        || name.len() > 1024
        || name.starts_with('-')
        || name.starts_with("refs/")
        || name == "HEAD"
        || name.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let reference = format!("refs/heads/{name}");
    let out = runner.run_branch(
        repository,
        BranchCommand::Validate,
        &[&reference],
        &[],
        false,
    )?;
    if out.status.success() {
        Ok(reference)
    } else {
        Err(invalid())
    }
}

pub(super) fn verify_commit(runner: &GitRunner, path: &Path, id: &ObjectId) -> Result<(), Error> {
    let query = format!("{id}^{{commit}}");
    let result = runner.run(
        path,
        Operation::RevParse,
        ["--verify", "--end-of-options", &query],
        b"",
        REPLY_LIMIT,
        &Cancellation::default(),
    )?;
    if result.status.success() && result.stdout.strip_suffix(b"\n") == Some(id.as_str().as_bytes())
    {
        Ok(())
    } else {
        Err(Error::CorruptData(
            "branch target is not an available commit",
        ))
    }
}

pub(super) fn config_values(
    runner: &GitRunner,
    path: &Path,
    scope: Option<&str>,
    key: &str,
) -> Result<Vec<String>, Error> {
    let mut args = vec!["--null"];
    args.extend(scope);
    args.extend(["--get-all", key]);
    let out = runner.run(
        path,
        Operation::Config,
        args,
        b"",
        REPLY_LIMIT,
        &Cancellation::default(),
    )?;
    if out.status.code() == Some(1) && out.stdout.is_empty() && out.stderr.is_empty() {
        return Ok(Vec::new());
    }
    let values = out.require_success(Operation::Config)?.stdout;
    let values = values
        .strip_suffix(b"\0")
        .ok_or(Error::CorruptData("unterminated Git configuration value"))?;
    values
        .split(|&byte| byte == 0)
        .map(|value| {
            String::from_utf8(value.to_owned())
                .map_err(|_| Error::UnsupportedRepository("origin configuration is not UTF-8"))
        })
        .collect()
}

pub(super) struct Origin {
    pub(super) endpoint: String,
    pub(super) file: bool,
    pub(super) https: bool,
}

fn endpoint(runner: &GitRunner, path: &Path) -> Result<Origin, Error> {
    endpoint_for(runner, path, true)
}

pub(super) fn endpoint_for(runner: &GitRunner, path: &Path, push: bool) -> Result<Origin, Error> {
    let mut values = if push {
        config_values(runner, path, None, "remote.origin.pushurl")?
    } else {
        Vec::new()
    };
    if values.is_empty() {
        values = config_values(runner, path, None, "remote.origin.url")?;
    }
    let [value] = values.as_slice() else {
        return Err(Error::UnsupportedRepository(
            "configure exactly one push destination for origin",
        ));
    };
    let invalid =
        || Error::UnsupportedRepository("origin must use direct SSH, HTTPS, or a local path");
    if value.is_empty() || value.starts_with('-') || value.chars().any(char::is_control) {
        return Err(invalid());
    }
    if let Some((scheme, rest)) = value.split_once("://") {
        if !matches!(scheme, "ssh" | "https") {
            return Err(invalid());
        }
        let (host, repo) = rest.split_once('/').ok_or_else(invalid)?;
        if !safe_host(host, scheme == "ssh")
            || repo.is_empty()
            || value.chars().any(char::is_whitespace)
            || value.contains(['?', '#'])
        {
            return Err(invalid());
        }
        return Ok(Origin {
            endpoint: value.clone(),
            file: false,
            https: scheme == "https",
        });
    }
    if !Path::new(value).is_absolute() {
        if let Some((host, repo)) = value.split_once(':') {
            if !safe_host(host, true) || repo.is_empty() || repo.starts_with([':', '-']) {
                return Err(invalid());
            }
            return Ok(Origin {
                endpoint: value.clone(),
                file: false,
                https: false,
            });
        }
    }
    let local = path
        .join(value)
        .canonicalize()
        .map_err(|_| Error::UnsupportedRepository("the local origin does not exist"))?;
    let local = local
        .to_str()
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or_else(invalid)?;
    Ok(Origin {
        endpoint: local.into(),
        file: true,
        https: false,
    })
}

fn safe_host(authority: &str, ssh: bool) -> bool {
    let hostname = if let Some((user, host)) = authority.rsplit_once('@') {
        // No embedded HTTPS credentials or SSH passwords. Restrict the SSH
        // user separately so neither authority field can become an option.
        if !ssh
            || user.is_empty()
            || user.starts_with('-')
            || !user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return false;
        }
        host
    } else {
        authority
    };
    !hostname.is_empty()
        && !hostname.starts_with('-')
        && hostname
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:[]".contains(&b))
}

fn branch_changed() -> Error {
    Error::InvalidRef("branch moved since it was reviewed; refresh the history first".into())
}

fn origin(
    runner: &GitRunner,
    repository: &Path,
    repo: &RepoInfo,
    name: &str,
    reference: &str,
    change: Change<'_>,
    expected: Option<&ObjectId>,
) -> Result<(), Error> {
    let origin = endpoint(runner, repository)?;
    let scratch = Scratch::create()?;
    let path = &scratch.0;
    let format = match repo.object_format {
        ObjectFormat::Sha1 => "--object-format=sha1",
        ObjectFormat::Sha256 => "--object-format=sha256",
    };
    transport(
        runner,
        path,
        &origin,
        &[],
        BranchCommand::Init,
        &["--bare", "--quiet", "--template=", format],
    )?;

    if repo.shallow && matches!(&change, Change::Create(_)) {
        // Source objects are shared strictly as read-only alternates; a shallow
        // source lacks ancestors which could be required by the remote.
        return Err(Error::UnsupportedRepository(
            "deepen the local Git history before creating a branch on origin",
        ));
    }
    if !repo.shallow && !matches!(&change, Change::Delete) {
        let objects = repo.common_dir.join("objects").canonicalize()?;
        let mut line = objects.as_os_str().as_encoded_bytes().to_vec();
        if line.contains(&b'\n') {
            return Err(Error::UnsupportedRepository(
                "object directory contains a newline",
            ));
        }
        line.push(b'\n');
        fs::write(path.join("objects/info/alternates"), line)?;
    }

    // Ignore all repo-local transport/credential settings. Explicitly import
    // only trusted user-global credential helpers, never repository helpers.
    let helpers = if origin.https {
        config_values(runner, path, Some("--global"), "credential.helper")?
    } else {
        Vec::new()
    };
    let probe = |reference| {
        remote_tip(
            runner,
            path,
            &origin,
            &helpers,
            reference,
            repo.object_format,
        )
    };
    let push = |arguments: &[&str]| {
        transport(
            runner,
            path,
            &origin,
            &helpers,
            BranchCommand::Push,
            arguments,
        )
    };
    let url = origin.endpoint.as_str();
    let old = probe(reference)?;
    if expected.is_some_and(|expected| old.as_ref() != Some(expected)) {
        return Err(branch_changed());
    }

    match change {
        Change::Create(id) => {
            if old.is_some() {
                return Err(Error::InvalidRef("branch already exists on origin".into()));
            }
            push(&[
                "--no-verify",
                &format!("--force-with-lease={reference}:"),
                "--",
                url,
                &format!("{id}:{reference}"),
            ])?;
            track_create(runner, repository, name, &id);
        }
        Change::Rename(new, destination) => {
            let tip =
                old.ok_or_else(|| Error::InvalidRef("branch no longer exists on origin".into()))?;
            if probe(&destination)?.is_some() {
                return Err(Error::InvalidRef(
                    "destination branch already exists on origin".into(),
                ));
            }
            if verify_commit(runner, path, &tip).is_err() {
                // Fetch only the requested immutable tip into the temporary repo;
                // the user's local refs, working tree, and fetch state are untouched.
                transport(
                    runner,
                    path,
                    &origin,
                    &helpers,
                    BranchCommand::Fetch,
                    &[
                        "--no-tags",
                        "--no-auto-maintenance",
                        "--no-write-fetch-head",
                        "--",
                        url,
                        tip.as_str(),
                    ],
                )?;
                verify_commit(runner, path, &tip)?;
            }
            push(&[
                "--no-verify",
                "--atomic",
                &format!("--force-with-lease={reference}:{tip}"),
                &format!("--force-with-lease={destination}:"),
                "--",
                url,
                &format!("{tip}:{destination}"),
                &format!(":{reference}"),
            ])?;
            track_create(runner, repository, new, &tip);
            track_delete(runner, repository, name, &tip);
        }
        Change::Delete => {
            let tip =
                old.ok_or_else(|| Error::InvalidRef("branch no longer exists on origin".into()))?;
            push(&[
                "--no-verify",
                &format!("--force-with-lease={reference}:{tip}"),
                "--",
                url,
                &format!(":{reference}"),
            ])?;
            track_delete(runner, repository, name, &tip);
        }
    }
    Ok(())
}

pub(super) fn transport(
    runner: &GitRunner,
    path: &Path,
    origin: &Origin,
    helpers: &[String],
    command: BranchCommand,
    args: &[&str],
) -> Result<Output, Error> {
    let out = match runner.run_branch(path, command, args, helpers, origin.file) {
        Ok(out) => out,
        Err(Error::Timeout) if matches!(command, BranchCommand::Push) => {
            return Err(Error::GitFailure {
                operation: "push",
                status: None,
                diagnostic: "origin did not confirm the update; refresh before retrying".into(),
            });
        }
        Err(error) => return Err(error),
    };
    if out.status.success() {
        return Ok(out);
    }
    let reason = String::from_utf8_lossy(&out.stderr);
    let safe = if reason.contains("current branch") || reason.contains("default branch") {
        "origin refused to delete its current or default branch"
    } else if reason.contains("does not support --atomic") || reason.contains("atomic push failed")
    {
        "origin could not apply the atomic rename; no fallback was attempted"
    } else if reason.contains("stale info") {
        "a branch on origin changed; refresh before trying again"
    } else if matches!(command, BranchCommand::Push) {
        "origin rejected the branch update; check credentials, branch protection, and other concurrent updates"
    } else {
        "could not access origin; check its address, network connection and non-interactive credentials"
    };
    Err(Error::GitFailure {
        operation: command.name(),
        status: out.status.code(),
        // Never expose remote transport or server-provided stderr (credentials,
        // remote URLs, SSH aliases and arbitrary server response text).
        diagnostic: safe.into(),
    })
}

pub(super) fn remote_tip(
    runner: &GitRunner,
    path: &Path,
    origin: &Origin,
    helpers: &[String],
    reference: &str,
    format: ObjectFormat,
) -> Result<Option<ObjectId>, Error> {
    let out = transport(
        runner,
        path,
        origin,
        helpers,
        BranchCommand::Probe,
        &["--refs", "--heads", "--", &origin.endpoint, reference],
    )?;
    if out.stdout.is_empty() {
        return Ok(None);
    }
    let value = std::str::from_utf8(&out.stdout)
        .map_err(|_| Error::CorruptData("invalid origin reference output"))?;
    let (id, reported) = value
        .strip_suffix('\n')
        .and_then(|line| line.split_once('\t'))
        .ok_or(Error::CorruptData("invalid origin reference output"))?;
    if reported != reference {
        return Err(Error::CorruptData(
            "origin returned an unexpected reference",
        ));
    }
    Ok(Some(ObjectId::parse(id, format)?))
}

fn track_create(runner: &GitRunner, repository: &Path, name: &str, id: &ObjectId) {
    let command = format!("option no-deref\ncreate refs/remotes/origin/{name} {id}\n");
    let _ = runner.update_tracking(repository, command.as_bytes());
}

fn track_delete(runner: &GitRunner, repository: &Path, name: &str, tip: &ObjectId) {
    let command = format!("option no-deref\ndelete refs/remotes/origin/{name} {tip}\n");
    let _ = runner.update_tracking(repository, command.as_bytes());
}

/// Create an owner-only sandbox without sharing mutable Git configuration.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn create() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        for _ in 0..128 {
            let path = base.join(format!(
                "git-graph-origin-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free origin scratch directory",
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
