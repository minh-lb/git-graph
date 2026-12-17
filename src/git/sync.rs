//! Explicit origin synchronization and conservative, previewed local cleanup.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;

use super::{
    branches::{Scratch, config_values, endpoint_for, remote_tip, transport, validate},
    process::{BranchCommand, Cancellation, GitRunner, Operation, SyncCommand, diagnostic},
    repository::discover,
};
use crate::{
    domain::{ObjectFormat, ObjectId, RepoInfo},
    error::Error,
};

const CAP: usize = 8 * 1024 * 1024;
const FETCH_MAPPING: &str = "+refs/heads/*:refs/remotes/origin/*";
const LOCAL_PREFIX: &str = "refs/heads/";
const ORIGIN_PREFIX: &str = "refs/remotes/origin/";

#[derive(Clone, Debug, Serialize)]
pub struct SyncStatus {
    pub branch: Option<String>,
    pub tip: Option<String>,
    pub upstream: Option<String>,
    pub upstream_gone: bool,
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
    pub dirty: bool,
}

#[derive(Clone)]
pub struct FetchReceipt {
    directory: PathBuf,
    endpoint: String,
    fetched_at: u64,
    gone: BTreeSet<String>,
    present: BTreeSet<String>,
}

impl FetchReceipt {
    /// Seconds since the Unix epoch; only after an explicit successful fetch.
    pub fn fetched_at(&self) -> u64 {
        self.fetched_at
    }

    /// Renew disappearance evidence only when the same origin was fetched
    /// again and the previously observed reference is still absent.
    pub fn retain_gone_from(&mut self, previous: &Self) {
        if self.directory == previous.directory
            && self.endpoint == previous.endpoint
            && self.fetched_at >= previous.fetched_at
            && self.fetched_at - previous.fetched_at <= 15 * 60
        {
            self.gone.extend(
                previous
                    .gone
                    .iter()
                    .filter(|name| !self.present.contains(*name))
                    .cloned(),
            );
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CleanupBranch {
    pub name: String,
    pub upstream: String,
    pub tip: String,
}

#[derive(Debug, Serialize)]
pub struct CleanupResult {
    pub name: String,
    pub deleted: bool,
    pub error: Option<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn git(
    runner: &GitRunner,
    path: &Path,
    operation: Operation,
    args: &[&str],
) -> Result<Vec<u8>, Error> {
    Ok(runner
        .run(path, operation, args, b"", CAP, &Cancellation::default())?
        .require_success(operation)?
        .stdout)
}

fn utf8(bytes: &[u8]) -> Result<&str, Error> {
    std::str::from_utf8(bytes).map_err(|_| Error::CorruptData("Git output is not UTF-8"))
}

fn local(
    runner: &GitRunner,
    path: &Path,
    operation: SyncCommand,
    args: &[&str],
) -> Result<Vec<u8>, Error> {
    let out = runner.run_sync_local(path, operation, args)?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(Error::GitFailure {
            operation: operation.name(),
            status: out.status.code(),
            diagnostic: diagnostic(&out.stderr),
        })
    }
}

fn head(runner: &GitRunner, path: &Path) -> Result<Option<String>, Error> {
    let out = runner.run(
        path,
        Operation::SymbolicRef,
        ["-q", "HEAD"],
        b"",
        CAP,
        &Cancellation::default(),
    )?;
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    let data = out.require_success(Operation::SymbolicRef)?.stdout;
    let full = utf8(&data)?
        .strip_suffix('\n')
        .ok_or(Error::CorruptData("unterminated HEAD"))?;
    Ok(full.strip_prefix(LOCAL_PREFIX).map(str::to_owned))
}

struct Tracking {
    remote: String,
    merge: String,
}

impl Tracking {
    fn short(&self) -> Result<&str, Error> {
        self.merge
            .strip_prefix(LOCAL_PREFIX)
            .ok_or(Error::UnsupportedRepository("upstream is not a branch"))
    }
    fn refname(&self) -> Result<String, Error> {
        if self.remote == "." {
            return Ok(self.merge.clone());
        }
        Ok(format!("refs/remotes/{}/{}", self.remote, self.short()?))
    }
    fn label(&self) -> Result<String, Error> {
        if self.remote == "." {
            return Ok(self.short()?.into());
        }
        Ok(format!("{}/{}", self.remote, self.short()?))
    }
}

fn tracking(runner: &GitRunner, path: &Path, branch: &str) -> Result<Option<Tracking>, Error> {
    let remotes = config_values(runner, path, None, &format!("branch.{branch}.remote"))?;
    let merges = config_values(runner, path, None, &format!("branch.{branch}.merge"))?;
    match (remotes.as_slice(), merges.as_slice()) {
        ([], []) => Ok(None),
        ([remote], [merge]) => {
            if remote != "." {
                validate(runner, path, remote)?;
            }
            let t = Tracking {
                remote: remote.clone(),
                merge: merge.clone(),
            };
            validate(runner, path, t.short()?)?;
            Ok(Some(t))
        }
        _ => Err(Error::UnsupportedRepository(
            "upstream configuration is incomplete or ambiguous",
        )),
    }
}

#[derive(Clone)]
struct RefValue {
    oid: ObjectId,
    symbolic: bool,
}

fn refs(
    runner: &GitRunner,
    path: &Path,
    prefix: &str,
    format: ObjectFormat,
) -> Result<BTreeMap<String, RefValue>, Error> {
    let result = git(
        runner,
        path,
        Operation::ForEachRef,
        &["--format=%(refname)%00%(objectname)%00%(symref)", prefix],
    )?;
    let mut map = BTreeMap::new();
    for line in result.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let fields: Vec<_> = line.split(|b| *b == 0).collect();
        let [name, id, sym] = fields.as_slice() else {
            return Err(Error::CorruptData("unexpected reference output"));
        };
        let name = utf8(name)?;
        let value = RefValue {
            oid: ObjectId::parse(utf8(id)?, format)?,
            symbolic: !sym.is_empty(),
        };
        if !name.starts_with(prefix) || map.insert(name.into(), value).is_some() {
            return Err(Error::CorruptData("unexpected or duplicate reference"));
        }
    }
    Ok(map)
}

fn check_filters(runner: &GitRunner, path: &Path) -> Result<(), Error> {
    let filters = runner.run(
        path,
        Operation::Config,
        ["--name-only", "--get-regexp", r"^filter\."],
        b"",
        CAP,
        &Cancellation::default(),
    )?;
    if filters.status.code() != Some(1) || !filters.stdout.is_empty() {
        return Err(Error::UnsupportedRepository(
            "use Git in the terminal for repositories with configured worktree filters",
        ));
    }
    Ok(())
}

fn refuse_hook(runner: &GitRunner, path: &Path, hook: &str) -> Result<(), Error> {
    let hook = format!("hooks/{hook}");
    let resolved = git(
        runner,
        path,
        Operation::RevParse,
        &["--path-format=absolute", "--git-path", &hook],
    )?;
    let absolute = resolved
        .strip_suffix(b"\n")
        .ok_or(Error::CorruptData("unterminated hook path"))?;
    let path = Path::new(std::ffi::OsStr::from_bytes(absolute));
    if !path.is_absolute() {
        return Err(Error::CorruptData("invalid hook path"));
    }
    match rustix::fs::access(path, rustix::fs::Access::EXEC_OK) {
        Ok(()) => Err(Error::UnsupportedRepository(match hook.as_str() {
            "hooks/pre-push" => "push in the terminal so your pre-push hook can run",
            "hooks/post-merge" => "pull in the terminal so your post-merge hook can run",
            _ => "use Git in the terminal so your reference-transaction hook can run",
        })),
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::ACCESS) => {
            Ok(())
        }
        Err(_) => Err(Error::UnsupportedRepository(
            "cannot verify the Git hook path",
        )),
    }
}

fn check_ref_hook(runner: &GitRunner, repo: &RepoInfo) -> Result<(), Error> {
    refuse_hook(
        runner,
        repo.worktree.as_deref().unwrap_or(&repo.git_dir),
        "reference-transaction",
    )
}

fn is_dirty(runner: &GitRunner, path: &Path) -> Result<bool, Error> {
    // Git status can call a clean/process filter to compare worktree files.
    check_filters(runner, path)?;
    Ok(!local(
        runner,
        path,
        SyncCommand::Status,
        &[
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?
    .is_empty())
}

fn tip(
    runner: &GitRunner,
    path: &Path,
    name: &str,
    format: ObjectFormat,
) -> Result<Option<ObjectId>, Error> {
    Ok(refs(runner, path, name, format)?
        .remove(name)
        .map(|value| value.oid))
}

pub fn status(runner: &GitRunner, repository: &Path) -> Result<SyncStatus, Error> {
    let repo = discover(runner, repository, &Cancellation::default())?;
    let branch = head(runner, repository)?;
    let tracking = branch
        .as_deref()
        .map(|b| tracking(runner, repository, b))
        .transpose()?
        .flatten();
    let dirty = if let Some(path) = repo.worktree.as_deref() {
        is_dirty(runner, path)?
    } else {
        false
    };
    let local_tip = branch
        .as_ref()
        .map(|name| {
            tip(
                runner,
                repository,
                &format!("{LOCAL_PREFIX}{name}"),
                repo.object_format,
            )
        })
        .transpose()?
        .flatten();
    let mut status = SyncStatus {
        branch,
        tip: local_tip.as_ref().map(ToString::to_string),
        upstream: None,
        upstream_gone: false,
        ahead: None,
        behind: None,
        dirty,
    };
    if let Some(upstream) = tracking {
        status.upstream = Some(upstream.label()?);
        let target = tip(runner, repository, &upstream.refname()?, repo.object_format)?;
        status.upstream_gone = target.is_none();
        if let (Some(l), Some(r)) = (local_tip, target) {
            let range = format!("{l}...{r}");
            let count = local(
                runner,
                repository,
                SyncCommand::RevList,
                &["--left-right", "--count", &range, "--"],
            )?;
            let values: Vec<_> = utf8(&count)?.split_whitespace().collect();
            if let [ahead, behind] = values.as_slice() {
                status.ahead = Some(
                    ahead
                        .parse()
                        .map_err(|_| Error::CorruptData("invalid ahead count"))?,
                );
                status.behind = Some(
                    behind
                        .parse()
                        .map_err(|_| Error::CorruptData("invalid behind count"))?,
                );
            } else {
                return Err(Error::CorruptData("invalid ahead/behind response"));
            }
        }
    }
    Ok(status)
}

fn standard_mapping(runner: &GitRunner, path: &Path) -> Result<(), Error> {
    let map = config_values(runner, path, None, "remote.origin.fetch")?;
    if map.len() != 1 || map[0] != FETCH_MAPPING {
        return Err(Error::UnsupportedRepository(
            "origin needs the standard branch tracking refspec",
        ));
    }
    Ok(())
}

fn init_scratch(
    runner: &GitRunner,
    repo: &RepoInfo,
    origin: &super::branches::Origin,
) -> Result<Scratch, Error> {
    let scratch = Scratch::create()?;
    let format = match repo.object_format {
        ObjectFormat::Sha1 => "--object-format=sha1",
        ObjectFormat::Sha256 => "--object-format=sha256",
    };
    transport(
        runner,
        &scratch.0,
        origin,
        &[],
        BranchCommand::Init,
        &["--bare", "--quiet", "--template=", format],
    )?;
    Ok(scratch)
}

fn share_objects(scratch: &Scratch, repo: &RepoInfo) -> Result<(), Error> {
    let mut line = repo
        .common_dir
        .join("objects")
        .canonicalize()?
        .as_os_str()
        .as_encoded_bytes()
        .to_vec();
    if line.contains(&b'\n') {
        return Err(Error::UnsupportedRepository(
            "object directory contains a newline",
        ));
    }
    line.push(b'\n');
    fs::write(scratch.0.join("objects/info/alternates"), line)?;
    Ok(())
}

pub fn fetch_origin(runner: &GitRunner, repository: &Path) -> Result<FetchReceipt, Error> {
    let repo = discover(runner, repository, &Cancellation::default())?;
    check_ref_hook(runner, &repo)?;
    if repo.shallow {
        return Err(Error::UnsupportedRepository(
            "deepen this shallow clone before fetching with Git Graph",
        ));
    }
    standard_mapping(runner, repository)?;
    let rewrites = runner.run(
        repository,
        Operation::Config,
        ["--name-only", "--get-regexp", r"^url\."],
        b"",
        CAP,
        &Cancellation::default(),
    )?;
    if rewrites.status.code() != Some(1) || !rewrites.stdout.is_empty() {
        return Err(Error::UnsupportedRepository(
            "fetch in the terminal for repositories with Git URL rewrite rules",
        ));
    }
    let origin = endpoint_for(runner, repository, false)?;
    let scratch = init_scratch(runner, &repo, &origin)?;
    let helpers = if origin.https {
        config_values(runner, &scratch.0, Some("--global"), "credential.helper")?
    } else {
        Vec::new()
    };
    let before = refs(runner, repository, ORIGIN_PREFIX, repo.object_format)?;
    share_objects(&scratch, &repo)?;
    transport(
        runner,
        &scratch.0,
        &origin,
        &helpers,
        BranchCommand::Fetch,
        &[
            "--no-tags",
            "--no-auto-maintenance",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--atomic",
            "--",
            &origin.endpoint,
            "+refs/heads/*:refs/git-graph/*",
        ],
    )?;
    let remote = refs(runner, &scratch.0, "refs/git-graph/", repo.object_format)?;
    if remote.len() > 512 {
        return Err(Error::ResourceLimit(
            "origin has too many branches for one synchronization",
        ));
    }
    let mut after = BTreeMap::new();
    for (name, reference) in remote {
        let short = name
            .strip_prefix("refs/git-graph/")
            .ok_or(Error::CorruptData("unexpected fetched reference"))?;
        if reference.symbolic || short == "HEAD" {
            return Err(Error::UnsupportedRepository(
                "origin exposes an unsupported branch name",
            ));
        }
        after.insert(format!("{ORIGIN_PREFIX}{short}"), reference.oid);
    }
    let ids: BTreeSet<&str> = after.values().map(ObjectId::as_str).collect();
    if !ids.is_empty() {
        // No destination refspec, no user FETCH_HEAD and no configured fetch
        // mapping: this transfer installs objects but does not update refs.
        let scratch_path = scratch
            .0
            .to_str()
            .ok_or(Error::UnsupportedRepository("temporary path is not UTF-8"))?;
        let mut args = vec![
            "--no-tags",
            "--no-auto-maintenance",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--refmap=",
            "--",
            scratch_path,
        ];
        args.extend(ids);
        transport(
            runner,
            repository,
            &super::branches::Origin {
                endpoint: scratch_path.into(),
                file: true,
                https: false,
            },
            &[],
            BranchCommand::Fetch,
            &args,
        )?;
    }

    let mut edits = String::from("start\n");
    let mut gone = BTreeSet::new();
    for (name, reference) in &before {
        if reference.symbolic {
            if after.contains_key(name) {
                return Err(Error::UnsupportedRepository(
                    "origin tracking ref is symbolic",
                ));
            }
            continue;
        }
        if !after.contains_key(name) {
            edits.push_str(&format!("delete {name} {}\n", reference.oid));
            gone.insert(name.clone());
        }
    }
    for (name, oid) in &after {
        if let Some(old) = before.get(name) {
            if old.oid != *oid {
                edits.push_str(&format!("update {name} {oid} {}\n", old.oid));
            }
        } else {
            edits.push_str(&format!("create {name} {oid}\n"));
        }
    }
    edits.push_str("prepare\ncommit\n");
    check_ref_hook(runner, &repo)?;
    runner.update_tracking(repository, edits.as_bytes())?;
    Ok(FetchReceipt {
        directory: repo.common_dir,
        endpoint: origin.endpoint,
        fetched_at: now(),
        gone,
        present: after.into_keys().collect(),
    })
}

fn checked_clean_branch(
    runner: &GitRunner,
    path: &Path,
    format: ObjectFormat,
) -> Result<(String, ObjectId, Tracking), Error> {
    if is_dirty(runner, path)? {
        return Err(Error::UnsupportedRepository(
            "commit or set aside working changes before pulling",
        ));
    }
    let name = head(runner, path)?.ok_or(Error::UnsupportedRepository(
        "check out a branch before pulling",
    ))?;
    let upstream = tracking(runner, path, &name)?
        .filter(|t| t.remote == "origin")
        .ok_or(Error::UnsupportedRepository(
            "current branch needs an upstream on origin",
        ))?;
    let oid = tip(runner, path, &format!("{LOCAL_PREFIX}{name}"), format)?.ok_or(
        Error::UnsupportedRepository("current branch has no commits"),
    )?;
    Ok((name, oid, upstream))
}

fn check_merge_policy(runner: &GitRunner, path: &Path, branch: &str) -> Result<(), Error> {
    let signatures = runner.run(
        path,
        Operation::Config,
        ["--type=bool", "--get", "merge.verifySignatures"],
        b"",
        CAP,
        &Cancellation::default(),
    )?;
    match (signatures.status.code(), signatures.stdout.as_slice()) {
        (Some(0), b"false\n") | (Some(1), b"") => {}
        _ => {
            return Err(Error::UnsupportedRepository(
                "pull in the terminal to honor Git merge signature verification",
            ));
        }
    }
    if config_values(runner, path, None, &format!("branch.{branch}.mergeOptions"))?
        .iter()
        .any(|value| !value.trim().is_empty())
    {
        return Err(Error::UnsupportedRepository(
            "pull in the terminal to honor configured Git merge options",
        ));
    }
    Ok(())
}

fn is_ancestor(runner: &GitRunner, path: &Path, a: &ObjectId, b: &ObjectId) -> Result<bool, Error> {
    let out = runner.run_sync_local(
        path,
        SyncCommand::MergeBase,
        &["--is-ancestor", a.as_str(), b.as_str()],
    )?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(Error::CorruptData(
            "Git could not determine branch ancestry",
        )),
    }
}

fn verify_intent(
    expected: Option<&SyncStatus>,
    branch: &str,
    oid: &ObjectId,
    upstream: Option<&Tracking>,
) -> Result<(), Error> {
    if let Some(expected) = expected {
        let upstream = upstream.map(Tracking::label).transpose()?;
        if expected.branch.as_deref() != Some(branch)
            || expected.tip.as_deref() != Some(oid.as_str())
            || expected.upstream != upstream
        {
            return Err(Error::UnsupportedRepository(
                "branch, tip, or upstream changed; refresh status before continuing",
            ));
        }
    }
    Ok(())
}

pub fn pull_ff_only(runner: &GitRunner, repository: &Path) -> Result<FetchReceipt, Error> {
    let (receipt, error) = pull_impl(runner, repository, None)?;
    error.map_or(Ok(receipt), Err)
}

pub fn pull_checked(
    runner: &GitRunner,
    repository: &Path,
    expected: &SyncStatus,
) -> Result<FetchReceipt, Error> {
    let (receipt, error) = pull_checked_report(runner, repository, expected)?;
    error.map_or(Ok(receipt), Err)
}

/// An error before/during fetch is returned directly. A checkout refusal or
/// merge failure after fetch retains the successful fetch receipt.
pub fn pull_checked_report(
    runner: &GitRunner,
    repository: &Path,
    expected: &SyncStatus,
) -> Result<(FetchReceipt, Option<Error>), Error> {
    pull_impl(runner, repository, Some(expected))
}

fn pull_impl(
    runner: &GitRunner,
    repository: &Path,
    expected: Option<&SyncStatus>,
) -> Result<(FetchReceipt, Option<Error>), Error> {
    let repo = discover(runner, repository, &Cancellation::default())?;
    let worktree = repo
        .worktree
        .as_deref()
        .ok_or(Error::UnsupportedRepository("pull needs a working tree"))?;
    refuse_hook(runner, worktree, "post-merge")?;
    let (branch, oid, upstream) = checked_clean_branch(runner, worktree, repo.object_format)?;
    verify_intent(expected, &branch, &oid, Some(&upstream))?;
    check_merge_policy(runner, worktree, &branch)?;
    let receipt = fetch_origin(runner, worktree)?;
    let result = (|| -> Result<(), Error> {
        let (current, current_oid, current_upstream) =
            checked_clean_branch(runner, worktree, repo.object_format)?;
        if current != branch || current_oid != oid || current_upstream.merge != upstream.merge {
            return Err(Error::CorruptData(
                "branch or upstream changed while fetching; retry after checking your work",
            ));
        }
        refuse_hook(runner, worktree, "post-merge")?;
        let target = tip(runner, worktree, &upstream.refname()?, repo.object_format)?.ok_or(
            Error::UnsupportedRepository("upstream is missing on origin"),
        )?;
        if is_ancestor(runner, worktree, &target, &oid)? {
            return Ok(());
        }
        if !is_ancestor(runner, worktree, &oid, &target)? {
            return Err(Error::UnsupportedRepository(
                "local branch and origin diverged; pull would not be a fast-forward",
            ));
        }
        // Git merge still has its independent dirty/fast-forward checks. Another
        // process manipulating this checkout concurrently is unsupported.
        let (final_branch, final_tip, final_upstream) =
            checked_clean_branch(runner, worktree, repo.object_format)?;
        if final_branch != branch || final_tip != oid || final_upstream.merge != upstream.merge {
            return Err(Error::UnsupportedRepository(
                "branch, tip, or upstream changed; refresh status before continuing",
            ));
        }
        check_merge_policy(runner, worktree, &branch)?;
        check_ref_hook(runner, &repo)?;
        local(
            runner,
            worktree,
            SyncCommand::Merge,
            &[
                "--ff-only",
                "--no-autostash",
                "--no-overwrite-ignore",
                "--no-edit",
                "--no-stat",
                "--",
                target.as_str(),
            ],
        )?;
        Ok(())
    })();
    Ok((receipt, result.err()))
}

pub fn push(
    runner: &GitRunner,
    repository: &Path,
    new_remote_branch: Option<&str>,
) -> Result<(), Error> {
    push_impl(runner, repository, new_remote_branch, None)
}

pub fn push_checked(
    runner: &GitRunner,
    repository: &Path,
    new_remote_branch: Option<&str>,
    expected: &SyncStatus,
) -> Result<(), Error> {
    push_impl(runner, repository, new_remote_branch, Some(expected))
}

fn push_impl(
    runner: &GitRunner,
    repository: &Path,
    new_remote_branch: Option<&str>,
    expected: Option<&SyncStatus>,
) -> Result<(), Error> {
    let repo = discover(runner, repository, &Cancellation::default())?;
    if repo.shallow {
        return Err(Error::UnsupportedRepository(
            "deepen this shallow clone before pushing with Git Graph",
        ));
    }
    standard_mapping(runner, repository)?;
    let hook_root = repo.worktree.as_deref().unwrap_or(&repo.git_dir);
    refuse_hook(runner, hook_root, "pre-push")?;
    check_ref_hook(runner, &repo)?;
    let origin = endpoint_for(runner, repository, true)?;
    if origin.endpoint != endpoint_for(runner, repository, false)?.endpoint {
        return Err(Error::UnsupportedRepository(
            "origin fetch and push destinations differ",
        ));
    }
    let name = head(runner, repository)?.ok_or(Error::UnsupportedRepository(
        "check out a branch before pushing",
    ))?;
    let oid = tip(
        runner,
        repository,
        &format!("{LOCAL_PREFIX}{name}"),
        repo.object_format,
    )?
    .ok_or(Error::UnsupportedRepository(
        "current branch has no commits",
    ))?;
    let configured = tracking(runner, repository, &name)?;
    verify_intent(expected, &name, &oid, configured.as_ref())?;
    let (destination, new) = match (configured, new_remote_branch) {
        (Some(t), None) if t.remote == "origin" => {
            (validate(runner, repository, t.short()?)?, false)
        }
        (None, Some(branch)) => (validate(runner, repository, branch)?, true),
        _ => {
            return Err(Error::UnsupportedRepository(
                "confirm the new branch name or use the existing upstream on origin",
            ));
        }
    };
    let scratch = init_scratch(runner, &repo, &origin)?;
    share_objects(&scratch, &repo)?;
    let helpers = if origin.https {
        config_values(runner, &scratch.0, Some("--global"), "credential.helper")?
    } else {
        Vec::new()
    };
    let tracked = format!(
        "{ORIGIN_PREFIX}{}",
        destination.strip_prefix(LOCAL_PREFIX).unwrap_or_default()
    );
    if refs(runner, repository, ORIGIN_PREFIX, repo.object_format)?
        .get(&tracked)
        .is_some_and(|val| val.symbolic)
    {
        return Err(Error::UnsupportedRepository(
            "origin tracking ref is symbolic",
        ));
    }
    let old = tip(runner, repository, &tracked, repo.object_format)?;
    let mut args = vec!["--no-verify"];
    let lease;
    if new {
        if remote_tip(
            runner,
            &scratch.0,
            &origin,
            &helpers,
            &destination,
            repo.object_format,
        )?
        .is_some()
        {
            return Err(Error::InvalidRef(
                "destination branch already exists on origin".into(),
            ));
        }
        // Expect the branch to still be absent; cannot overwrite a branch.
        lease = format!("--force-with-lease={destination}:");
        args.push(&lease);
    }
    let refspec = format!("{oid}:{destination}");
    args.extend(["--", &origin.endpoint, &refspec]);
    refuse_hook(runner, hook_root, "pre-push")?;
    check_ref_hook(runner, &repo)?;
    transport(
        runner,
        &scratch.0,
        &origin,
        &helpers,
        BranchCommand::Push,
        &args,
    )?;
    let edit = if let Some(old) = old {
        format!("update {tracked} {oid} {old}\n")
    } else {
        format!("create {tracked} {oid}\n")
    };
    if check_ref_hook(runner, &repo).is_err() {
        return Err(Error::UnsupportedRepository(
            "pushed successfully; use Git in the terminal to update tracking so your reference-transaction hook can run",
        ));
    }
    let updated = runner.update_tracking(repository, edit.as_bytes());
    if new {
        if updated.is_err() {
            return Err(Error::UnsupportedRepository(
                "pushed successfully; fetch and set upstream because tracking setup failed",
            ));
        }
        let setting = format!(
            "--set-upstream-to=origin/{}",
            destination.strip_prefix(LOCAL_PREFIX).unwrap_or_default()
        );
        let out = runner.run_branch(
            repository,
            BranchCommand::Local,
            &[&setting, "--", &name],
            &[],
            false,
        )?;
        if !out.status.success() {
            return Err(Error::UnsupportedRepository(
                "pushed successfully; set upstream in Git because tracking setup failed",
            ));
        }
    }
    Ok(())
}

fn checked_out(runner: &GitRunner, path: &Path) -> Result<BTreeSet<String>, Error> {
    let out = local(
        runner,
        path,
        SyncCommand::Worktree,
        &["list", "--porcelain", "-z"],
    )?;
    let mut names = BTreeSet::new();
    let mut directory = None;
    let mut branch = None;
    let mut bare = false;
    let mut unsafe_worktree = false;
    for field in out.split(|b| *b == 0) {
        if let Some(path) = field.strip_prefix(b"worktree ") {
            if directory.is_some() {
                return Err(Error::CorruptData("unterminated worktree record"));
            }
            directory = Some(Path::new(std::ffi::OsStr::from_bytes(path)));
        } else if let Some(name) = field.strip_prefix(b"branch ") {
            branch = Some(utf8(name)?.to_owned());
        } else if field == b"bare" {
            bare = true;
        } else if field == b"detached" || field.starts_with(b"prunable") {
            unsafe_worktree = true;
        } else if field.is_empty() {
            let Some(path) = directory.take() else {
                continue;
            };
            // Native branch deletion also protects the original branch of a
            // detached worktree mid-rebase/bisect. Refuse any detached or
            // uninspectable non-bare worktree rather than guessing its state.
            if !bare {
                if unsafe_worktree
                    || !path.is_absolute()
                    || !path.is_dir()
                    || rustix::fs::access(
                        path,
                        rustix::fs::Access::READ_OK | rustix::fs::Access::EXEC_OK,
                    )
                    .is_err()
                    || branch.is_none()
                {
                    return Err(Error::UnsupportedRepository(
                        "finish any rebase or bisect and check out a branch in each accessible worktree before cleanup",
                    ));
                }
                if let Some(name) = branch.take() {
                    names.insert(name);
                }
            }
            bare = false;
            branch = None;
            unsafe_worktree = false;
        }
    }
    if directory.is_some() || names.is_empty() && out.is_empty() {
        return Err(Error::CorruptData(
            "missing or unterminated worktree record",
        ));
    }
    Ok(names)
}

pub fn cleanup_preview(
    runner: &GitRunner,
    repository: &Path,
    base: &str,
    receipt: &FetchReceipt,
) -> Result<Vec<CleanupBranch>, Error> {
    let repo = discover(runner, repository, &Cancellation::default())?;
    if repo.common_dir != receipt.directory
        || endpoint_for(runner, repository, false)?.endpoint != receipt.endpoint
        || now().saturating_sub(receipt.fetched_at) > 15 * 60
    {
        return Err(Error::UnsupportedRepository(
            "fetch origin again before cleaning up this repository",
        ));
    }
    let base_ref = validate(runner, repository, base)?;
    let base_tip = tip(runner, repository, &base_ref, repo.object_format)?.ok_or(
        Error::InvalidRef("cleanup base branch does not exist locally".into()),
    )?;
    let occupied = checked_out(runner, repository)?;
    let local_refs = refs(runner, repository, LOCAL_PREFIX, repo.object_format)?;
    let remote_refs = refs(runner, repository, ORIGIN_PREFIX, repo.object_format)?;
    let mut result = Vec::new();
    for (full, value) in local_refs {
        if full == base_ref || occupied.contains(&full) || value.symbolic {
            continue;
        }
        let name = full.strip_prefix(LOCAL_PREFIX).unwrap_or_default();
        let Some(track) = tracking(runner, repository, name)
            .ok()
            .flatten()
            .filter(|t| t.remote == "origin")
        else {
            continue;
        };
        let reference = track.refname()?;
        if !receipt.gone.contains(&reference) || remote_refs.contains_key(&reference) {
            continue;
        }
        if is_ancestor(runner, repository, &value.oid, &base_tip)? {
            result.push(CleanupBranch {
                name: name.into(),
                upstream: track.label()?,
                tip: value.oid.to_string(),
            });
        }
    }
    Ok(result)
}

pub fn cleanup_delete(
    runner: &GitRunner,
    repository: &Path,
    base: &str,
    receipt: &FetchReceipt,
    selected: &[(String, String)],
) -> Result<Vec<CleanupResult>, Error> {
    let mut unique = BTreeSet::new();
    if selected.len() > 128 || !selected.iter().all(|(name, _)| unique.insert(name)) {
        return Err(Error::CorruptData("invalid or duplicate cleanup selection"));
    }
    let repo = discover(runner, repository, &Cancellation::default())?;
    check_ref_hook(runner, &repo)?;
    let base_ref = validate(runner, repository, base)?;
    let missing = match repo.object_format {
        ObjectFormat::Sha1 => "0".repeat(40),
        ObjectFormat::Sha256 => "0".repeat(64),
    };
    // Refuse invalid base, receipt, or hook configuration before any delete.
    cleanup_preview(runner, repository, base, receipt)?;
    let mut result = Vec::new();
    for (name, expected) in selected {
        let outcome = (|| -> Result<(), Error> {
            let name_ref = validate(runner, repository, name)?;
            let expected = ObjectId::parse(expected, repo.object_format)?;
            let base_tip = tip(runner, repository, &base_ref, repo.object_format)?;
            let preview = cleanup_preview(runner, repository, base, receipt)?;
            let upstream = tracking(runner, repository, name)?
                .filter(|t| t.remote == "origin")
                .map(|t| t.refname())
                .transpose()?;
            let (Some(base_tip), Some(upstream)) = (base_tip, upstream) else {
                return Err(Error::InvalidRef(
                    "branch or base is missing; refresh the preview".into(),
                ));
            };
            if preview.iter().any(|branch| {
                branch.name == *name
                    && branch.tip == expected.as_str()
                    && upstream.strip_prefix("refs/remotes/") == Some(branch.upstream.as_str())
            }) && is_ancestor(runner, repository, &expected, &base_tip)?
                && !checked_out(runner, repository)?.contains(&name_ref)
            {
                // No force: compare-and-delete exactly the previewed tip, and
                // verify the base and disappeared upstream in the same ref
                // transaction. Don't touch branch config: a concurrent Git
                // process might already have recreated the branch.
                let transaction = format!(
                    "start\nverify {base_ref} {base_tip}\nverify {upstream} {missing}\ndelete {name_ref} {expected}\nprepare\ncommit\n"
                );
                check_ref_hook(runner, &repo)?;
                runner
                    .update_tracking(repository, transaction.as_bytes())
                    .map_err(|_| Error::CorruptData("branch or base changed; refresh the preview"))
            } else {
                Err(Error::InvalidRef(
                    "branch is no longer eligible or its tip changed; refresh the preview".into(),
                ))
            }
        })();
        result.push(CleanupResult {
            name: name.clone(),
            deleted: outcome.is_ok(),
            error: outcome.err().map(|error| error.to_string()),
        });
    }
    Ok(result)
}
