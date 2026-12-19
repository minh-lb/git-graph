//! Working-tree operations scoped to explicitly selected paths and snapshots.
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use rustix::fs::{Mode, OFlags, open};
use serde::Serialize;

use crate::{
    display::safe_line,
    domain::{Head, ObjectFormat, ObjectId},
    error::Error,
    git::{
        process::{Cancellation, GitRunner, Operation, Output, WorkingCommand, diagnostic},
        repository::discover,
    },
};

mod commit;
mod partial;

const INDEX_LIMIT: usize = 64 * 1024 * 1024;
const PREVIEW_LIMIT: usize = 512 * 1024;
const CHANGED: Error =
    Error::CorruptData("Working changes have changed; reload before continuing.");

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Staged,
    Unstaged,
    Untracked,
    Conflict,
}

#[derive(Clone, Serialize)]
pub struct StatusEntry {
    pub id: usize,
    pub path: String,
    pub side: Side,
    pub status: String,
    #[serde(skip)]
    raw_path: Vec<u8>,
}

#[derive(Clone, Serialize)]
pub struct StatusView {
    pub entries: Vec<StatusEntry>,
    pub can_commit: bool,
    pub operation: Option<&'static str>,
}

#[derive(Serialize)]
pub struct WorkingDiff {
    pub text: String,
    pub binary: bool,
    pub truncated: bool,
    pub partial: bool,
    pub version: String,
}

impl WorkingDiff {
    /// Raw patch row indices for interactive partial staging. A supported
    /// patch has exactly four file header rows before the first hunk.
    pub fn selectable_lines(&self) -> impl Iterator<Item = usize> + '_ {
        self.text
            .split_terminator('\n')
            .enumerate()
            .skip(4)
            .filter(|(_, line)| self.partial && line.starts_with(['+', '-']))
            .map(|(index, _)| index)
    }
}

pub struct WorkingTree {
    root: PathBuf,
    git_dir: PathBuf,
    head: Head,
    object_format: ObjectFormat,
    index: Option<Vec<u8>>,
    view: StatusView,
}

pub fn read(runner: &GitRunner, path: &Path) -> Result<WorkingTree, Error> {
    let repo = discover(runner, path, &Cancellation::default())?;
    let root = repo.worktree.ok_or(Error::UnsupportedRepository(
        "bare repositories have no working changes",
    ))?;
    validate_filters(runner, &root)?;
    let index = read_index(&repo.git_dir.join("index"))?;
    let entries = parse_status(
        &git(
            runner,
            &root,
            WorkingCommand::Status,
            &[
                OsStr::new("--porcelain=v1"),
                OsStr::new("-z"),
                OsStr::new("--untracked-files=all"),
                OsStr::new("--no-renames"),
                OsStr::new("--ignore-submodules=all"),
            ],
            b"",
            None,
        )?
        .stdout,
    )?;
    if read_index(&repo.git_dir.join("index"))? != index
        || head_changed(runner, &root, &repo.git_dir, &repo.head)?
    {
        return Err(CHANGED);
    }
    let operation = operation(&repo.git_dir);
    let can_commit = entries.iter().any(|e| e.side == Side::Staged)
        && !entries.iter().any(|e| e.side == Side::Conflict)
        && operation.is_none();
    Ok(WorkingTree {
        root,
        git_dir: repo.git_dir,
        head: repo.head,
        object_format: repo.object_format,
        index,
        view: StatusView {
            entries,
            can_commit,
            operation,
        },
    })
}

impl WorkingTree {
    pub fn view(&self) -> &StatusView {
        &self.view
    }

    pub fn conflict_editor_target(&self, runner: &GitRunner, id: usize) -> Result<PathBuf, Error> {
        let entry = self.entry(id)?;
        if entry.side != Side::Conflict {
            return Err(Error::CorruptData("Select an unresolved conflict first."));
        }
        self.check(runner)?;
        let relative = OsStr::from_bytes(&entry.raw_path);
        validate_file(&self.root, relative)?;
        let joined = self.root.join(relative);
        let unavailable = || {
            Error::CorruptData("Only existing UTF-8 conflicted files up to 8 MiB can be opened.")
        };
        let fd = open(
            &joined,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| unavailable())?;
        let file = File::from(fd);
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(unavailable());
        }
        let mut bytes = Vec::new();
        file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 8 * 1024 * 1024
            || bytes.contains(&0)
            || std::str::from_utf8(&bytes).is_err()
        {
            return Err(unavailable());
        }
        if joined.canonicalize()? != self.root.canonicalize()?.join(relative) {
            return Err(unavailable());
        }
        self.check(runner)?;
        Ok(joined)
    }

    /// Recheck the selected conflict before opening its file. Launch only
    /// known system text editors, never a command supplied by the repository.
    pub fn open_conflict_editor(&self, runner: &GitRunner, id: usize) -> Result<(), Error> {
        let path = self.conflict_editor_target(runner, id)?;
        #[cfg(target_os = "macos")]
        {
            let unavailable = || Error::EditorUnavailable("Could not open the system text editor.");
            let status = std::process::Command::new("/usr/bin/open")
                .args(["-t", "--"])
                .arg(&path)
                .status()
                .map_err(|_| unavailable())?;
            if !status.success() {
                return Err(unavailable());
            }
        }
        #[cfg(target_os = "linux")]
        {
            let mut child = [
                "/usr/bin/gnome-text-editor",
                "/usr/bin/gedit",
                "/usr/bin/kate",
                "/usr/bin/mousepad",
            ]
            .into_iter()
            .find_map(|program| {
                std::process::Command::new(program)
                    .arg(&path)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .ok()
            })
            .ok_or(Error::EditorUnavailable(
                "No supported text editor found. Open the file in your own editor.",
            ))?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = path;
            return Err(Error::EditorUnavailable(
                "Open the file in your own editor.",
            ));
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Ok(())
    }

    pub fn diff(&self, runner: &GitRunner, entry: usize) -> Result<WorkingDiff, Error> {
        let entry = self.entry(entry)?;
        self.check(runner)?;
        let raw = self.patch(runner, entry)?;
        self.check(runner)?;
        let binary = raw
            .split(|&byte| byte == b'\n')
            .any(|line| line == b"GIT binary patch");
        let truncated = !binary && raw.len() > PREVIEW_LIMIT;
        let partial = !binary
            && !truncated
            && matches!(entry.side, Side::Staged | Side::Unstaged)
            && partial::inspect(&raw).is_some();
        let end = if truncated {
            raw[..PREVIEW_LIMIT]
                .iter()
                .rposition(|b| *b == b'\n')
                .map_or(0, |i| i + 1)
        } else {
            raw.len()
        };
        let text = if binary {
            "Binary file: no text diff.".to_owned()
        } else if entry.side == Side::Conflict && raw.is_empty() {
            "Conflicted file: resolve it externally before staging here.".to_owned()
        } else {
            // Preserve one display line per raw patch line; the frontend sends
            // indices, not copied text or a path supplied by the client.
            let display = String::from_utf8_lossy(&raw[..end]);
            let trailing = display.ends_with('\n');
            let mut text = display
                .split_terminator('\n')
                .map(|line| safe_line(line, line.len()))
                .collect::<Vec<_>>()
                .join("\n");
            if trailing {
                text.push('\n');
            }
            text
        };
        Ok(WorkingDiff {
            text,
            binary,
            truncated,
            partial,
            version: version(runner, &self.root, &raw)?,
        })
    }

    pub fn stage(
        &self,
        runner: &GitRunner,
        id: usize,
        version: &str,
        lines: Option<&[usize]>,
    ) -> Result<(), Error> {
        self.change(runner, id, version, lines, false)
    }

    pub fn unstage(
        &self,
        runner: &GitRunner,
        id: usize,
        version: &str,
        lines: Option<&[usize]>,
    ) -> Result<(), Error> {
        self.change(runner, id, version, lines, true)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.root
    }

    pub fn commit(&self, runner: &GitRunner, message: &str) -> Result<String, Error> {
        commit::run(self, runner, message)
    }

    fn entry(&self, id: usize) -> Result<&StatusEntry, Error> {
        self.view
            .entries
            .get(id)
            .ok_or(Error::CorruptData("unknown working change"))
    }

    fn check(&self, runner: &GitRunner) -> Result<(), Error> {
        if read_index(&self.git_dir.join("index"))? != self.index
            || head_changed(runner, &self.root, &self.git_dir, &self.head)?
        {
            return Err(CHANGED);
        }
        Ok(())
    }

    fn patch(&self, runner: &GitRunner, entry: &StatusEntry) -> Result<Vec<u8>, Error> {
        let file = OsStr::from_bytes(&entry.raw_path);
        validate_file(&self.root, file)?;
        validate_filters(runner, &self.root)?;
        let mut args = vec![
            OsStr::new("--no-ext-diff"),
            OsStr::new("--no-textconv"),
            OsStr::new("--no-color"),
            OsStr::new("--no-renames"),
            OsStr::new("--binary"),
            OsStr::new("--full-index"),
            OsStr::new("--ignore-submodules=all"),
            OsStr::new("--src-prefix=a/"),
            OsStr::new("--dst-prefix=b/"),
            OsStr::new("--unified=3"),
            OsStr::new("--output-indicator-new=+"),
            OsStr::new("--output-indicator-old=-"),
            OsStr::new("--output-indicator-context= "),
        ];
        match entry.side {
            Side::Staged => args.push(OsStr::new("--cached")),
            Side::Untracked => args.push(OsStr::new("--no-index")),
            Side::Conflict => args.push(OsStr::new("--cc")),
            Side::Unstaged => {}
        }
        args.push(OsStr::new("--"));
        if entry.side == Side::Untracked {
            args.push(OsStr::new("/dev/null"));
        }
        args.push(file);
        let out = runner.run_working(&self.root, WorkingCommand::Diff, &args, b"", None, [])?;
        if entry.side == Side::Untracked && out.status.code() == Some(1) && out.stderr.is_empty() {
            return Ok(out.stdout);
        }
        Ok(require(out, WorkingCommand::Diff)?.stdout)
    }

    fn change(
        &self,
        runner: &GitRunner,
        id: usize,
        expected: &str,
        selected: Option<&[usize]>,
        reverse: bool,
    ) -> Result<(), Error> {
        let entry = self.entry(id)?;
        if (reverse && entry.side != Side::Staged)
            || (!reverse && !matches!(entry.side, Side::Unstaged | Side::Untracked))
        {
            return Err(Error::CorruptData(
                "this action does not apply to the selected side",
            ));
        }
        let file = OsStr::from_bytes(&entry.raw_path);
        let lock = IndexLock::acquire(&self.git_dir)?;
        self.check(runner)?;
        let raw = self.patch(runner, entry)?;
        if version(runner, &self.root, &raw)? != expected {
            return Err(CHANGED);
        }
        let temporary = Scratch::new(&self.git_dir)?;
        let index = temporary.0.join("index");
        if let Some(bytes) = &self.index {
            fs::write(&index, bytes)?;
        }
        let (original, original_file) = index_entries(runner, &self.root, None, &entry.raw_path)?;
        let expected_stage = if !reverse && selected.is_none() {
            Some(expected_stage(
                &raw,
                original_file.as_deref(),
                self.object_format,
            )?)
        } else {
            None
        };
        if let Some(selected) = selected {
            if entry.side == Side::Untracked || raw.len() > PREVIEW_LIMIT {
                return Err(Error::CorruptData(
                    "this file requires a full-file operation",
                ));
            }
            let patch = partial::select(&raw, selected, reverse)?;
            git(
                runner,
                &self.root,
                WorkingCommand::Apply,
                &[
                    OsStr::new("--cached"),
                    OsStr::new("--whitespace=nowarn"),
                    OsStr::new("--unidiff-zero"),
                ],
                &patch,
                Some(&index),
            )?;
        } else {
            let action = if reverse {
                WorkingCommand::Reset
            } else {
                WorkingCommand::Add
            };
            git(
                runner,
                &self.root,
                action,
                &[OsStr::new("--"), file],
                b"",
                Some(&index),
            )?;
        }
        // In particular a replaced directory must never cause 'add -- path'
        // or 'reset -- path' to update files underneath the selected path.
        let (alternate, chosen_file) =
            index_entries(runner, &self.root, Some(&index), &entry.raw_path)?;
        if expected_stage.is_some_and(|expected| expected != chosen_file) {
            return Err(Error::CorruptData(
                "Git staged content different from the preview; no file was staged",
            ));
        }
        if alternate != original || self.patch(runner, entry)? != raw {
            return Err(CHANGED);
        }
        self.check(runner)?;
        let bytes = read_index(&index)?.ok_or(Error::CorruptData("Git produced no index"))?;
        lock.publish(&bytes)
    }
}

fn parse_status(input: &[u8]) -> Result<Vec<StatusEntry>, Error> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let bad = || Error::CorruptData("malformed Git status record");
    let mut result = Vec::new();
    for record in input.strip_suffix(&[0]).ok_or_else(bad)?.split(|b| *b == 0) {
        if record.len() < 4 || record[2] != b' ' {
            return Err(bad());
        }
        let (x, y) = (record[0], record[1]);
        let raw_path = &record[3..];
        validate_path(raw_path)?;
        let mut add = |side, status: String| {
            result.push(StatusEntry {
                id: result.len(),
                path: safe_line(&String::from_utf8_lossy(raw_path), 4096),
                raw_path: raw_path.to_vec(),
                side,
                status,
            })
        };
        match (x, y) {
            (b'?', b'?') => add(Side::Untracked, "??".into()),
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => {
                add(
                    Side::Conflict,
                    String::from_utf8_lossy(&record[..2]).into_owned(),
                );
            }
            _ if matches!(x, b' ' | b'M' | b'T' | b'A' | b'D')
                && matches!(y, b' ' | b'M' | b'T' | b'A' | b'D') =>
            {
                if x != b' ' {
                    add(Side::Staged, char::from(x).to_string());
                }
                if y != b' ' {
                    add(Side::Unstaged, char::from(y).to_string());
                }
            }
            _ => return Err(bad()),
        }
    }
    Ok(result)
}

// Reading live status/diff can invoke clean filters even with --no-ext-diff.
// Allow explicitly user-installed drivers, but not executables from local Git config.
pub(super) fn validate_filters(runner: &GitRunner, root: &Path) -> Result<(), Error> {
    let result = runner.run(
        root,
        Operation::Config,
        [
            "--null",
            "--show-scope",
            "--name-only",
            "--get-regexp",
            r"^filter\..*\.(clean|smudge|process)$",
        ],
        b"",
        128 * 1024,
        &Cancellation::default(),
    )?;
    if result.status.code() == Some(1) && result.stderr.is_empty() && result.stdout.is_empty() {
        return Ok(());
    }
    let result = result.require_success(Operation::Config)?;
    let mut fields = result
        .stdout
        .strip_suffix(&[0])
        .unwrap_or_default()
        .split(|b| *b == 0);
    while let Some(scope) = fields.next() {
        if fields.next().is_none() || !matches!(scope, b"system" | b"global") {
            return Err(Error::UnsupportedRepository(
                "the app cannot execute repository-local worktree filters",
            ));
        }
    }
    Ok(())
}

fn validate_path(path: &[u8]) -> Result<(), Error> {
    if path.split(|b| *b == b'/').any(|part| {
        part.is_empty() || part == b"." || part == b".." || part.eq_ignore_ascii_case(b".git")
    }) {
        return Err(Error::CorruptData("invalid Git worktree path"));
    }
    Ok(())
}

fn validate_file(root: &Path, path: &OsStr) -> Result<(), Error> {
    validate_path(path.as_bytes())?;
    let joined = root.join(path);
    // Refuse symlink ancestors (including symlinks pointing into this repo)
    // before asking Git to read or stage a path. The final component may
    // itself be a symlink: Git handles the link itself, not its target.
    let mut ancestor = joined.parent();
    while let Some(parent) = ancestor {
        if parent == root {
            break;
        }
        match fs::symlink_metadata(parent) {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err(Error::CorruptData(
                    "a working-change parent is not a directory",
                ));
            }
        }
        ancestor = parent.parent();
    }
    match fs::symlink_metadata(joined) {
        Ok(meta) if meta.is_file() || meta.file_type().is_symlink() => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(Error::CorruptData(
            "the working change is not a regular file or symlink",
        )),
    }
}

fn index_entries(
    runner: &GitRunner,
    root: &Path,
    index: Option<&Path>,
    except: &[u8],
) -> Result<(Vec<u8>, Option<Vec<u8>>), Error> {
    let bytes = git(
        runner,
        root,
        WorkingCommand::Files,
        &[OsStr::new("--stage"), OsStr::new("-z")],
        b"",
        index,
    )?
    .stdout;
    let mut out = Vec::new();
    let mut chosen = None;
    for record in bytes.split(|b| *b == 0).filter(|line| !line.is_empty()) {
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .ok_or(Error::CorruptData("malformed Git index record"))?;
        let path = &record[tab + 1..];
        if path != except {
            out.extend_from_slice(record);
            out.push(0);
        } else if chosen.replace(record[..tab].to_vec()).is_some() {
            return Err(Error::CorruptData(
                "selected path has unresolved index entries",
            ));
        }
    }
    Ok((out, chosen))
}

// Derive the exact blob and mode shown by Git's full-index preview before
// asking Git to reread the working path. An A→B→A edit can otherwise let
// git add capture B even though both preview checks observe A.
fn expected_stage(
    raw: &[u8],
    previous: Option<&[u8]>,
    format: ObjectFormat,
) -> Result<Option<Vec<u8>>, Error> {
    let unsupported = || Error::CorruptData("cannot verify the exact staged content for this file");
    let mut rows = raw.split(|b| *b == b'\n');
    if !rows
        .next()
        .is_some_and(|line| line.starts_with(b"diff --git "))
    {
        return Err(unsupported());
    }
    let mut prior = previous.unwrap_or_default().split(|b| *b == b' ');
    let mut mode = prior.next().filter(|mode| !mode.is_empty());
    let mut oid = prior.next();
    let mut deleted = false;
    for line in rows {
        if let Some(next) = line
            .strip_prefix(b"new file mode ")
            .or_else(|| line.strip_prefix(b"new mode "))
        {
            mode = Some(next);
        } else if line.starts_with(b"deleted file mode ") {
            deleted = true;
        } else if let Some(index) = line.strip_prefix(b"index ") {
            let mut parts = index.split(|b| *b == b' ');
            let range = parts.next().ok_or_else(unsupported)?;
            let tail = range.get(format.hex_len()..).ok_or_else(unsupported)?;
            oid = Some(tail.strip_prefix(b"..").ok_or_else(unsupported)?);
            if let Some(next) = parts.next() {
                mode = Some(next);
            }
        } else if !line.starts_with(b"old mode ") {
            break;
        }
    }
    let oid = oid.ok_or_else(unsupported)?;
    if oid.len() != format.hex_len()
        || !oid
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(unsupported());
    }
    if deleted {
        return if oid.iter().all(|b| *b == b'0') {
            Ok(None)
        } else {
            Err(unsupported())
        };
    }
    let mode = mode
        .filter(|mode| matches!(*mode, b"100644" | b"100755" | b"120000"))
        .ok_or_else(unsupported)?;
    if oid.iter().all(|b| *b == b'0') {
        return Err(unsupported());
    }
    Ok(Some([mode, b" ", oid, b" 0"].concat()))
}

fn require(out: Output, command: WorkingCommand) -> Result<Output, Error> {
    if out.status.success() {
        Ok(out)
    } else {
        Err(Error::GitFailure {
            operation: command.name(),
            status: out.status.code(),
            diagnostic: diagnostic(&out.stderr),
        })
    }
}

fn git(
    runner: &GitRunner,
    root: &Path,
    command: WorkingCommand,
    args: &[&OsStr],
    input: &[u8],
    index: Option<&Path>,
) -> Result<Output, Error> {
    require(
        runner.run_working(root, command, args, input, index, [])?,
        command,
    )
}

fn version(runner: &GitRunner, path: &Path, raw: &[u8]) -> Result<String, Error> {
    let out = git(
        runner,
        path,
        WorkingCommand::Hash,
        &[OsStr::new("--stdin")],
        raw,
        None,
    )?;
    Ok(String::from_utf8(out.stdout)
        .map_err(|_| Error::CorruptData("malformed patch fingerprint"))?
        .trim_end()
        .to_owned())
}

fn head_changed(
    runner: &GitRunner,
    path: &Path,
    git_dir: &Path,
    previous: &Head,
) -> Result<bool, Error> {
    let head = fs::read(git_dir.join("HEAD"))?;
    let symbolic = head
        .strip_prefix(b"ref: ")
        .and_then(|b| b.strip_suffix(b"\n"));
    if symbolic
        != (match previous {
            Head::Symbolic { branch, .. } | Head::Unborn { branch } => Some(branch.as_bytes()),
            Head::Detached(_) => None,
        })
    {
        return Ok(true);
    }
    let tip = runner.run(
        path,
        Operation::RevParse,
        ["--verify", "--quiet", "HEAD^{commit}"],
        b"",
        1024,
        &Cancellation::default(),
    )?;
    Ok(match previous {
        Head::Symbolic { tip: original, .. } | Head::Detached(original) => {
            !tip.status.success()
                || tip.stdout.strip_suffix(b"\n") != Some(original.as_str().as_bytes())
        }
        Head::Unborn { .. } => tip.status.success() || tip.status.code() != Some(1),
    })
}

fn operation(git_dir: &Path) -> Option<&'static str> {
    [
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase or patch application"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("sequencer", "sequenced operation"),
    ]
    .into_iter()
    .find_map(|(marker, name)| git_dir.join(marker).exists().then_some(name))
}

fn in_operation(git_dir: &Path) -> bool {
    operation(git_dir).is_some()
}

fn read_index(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    let fd = match open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(error) => return Err(std::io::Error::from(error).into()),
    };
    let file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(Error::CorruptData("Git index is not a regular file"));
    }
    let mut bytes = Vec::new();
    file.take((INDEX_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > INDEX_LIMIT {
        return Err(Error::ResourceLimit("Git index"));
    }
    Ok(Some(bytes))
}

struct IndexLock {
    path: PathBuf,
    file: File,
    published: bool,
}

impl IndexLock {
    fn acquire(git_dir: &Path) -> Result<Self, Error> {
        let path = git_dir.join("index.lock");
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Error::CorruptData("Git index is locked by another operation")
                } else {
                    e.into()
                }
            })?;
        Ok(Self {
            path,
            file,
            published: false,
        })
    }

    fn publish(mut self, bytes: &[u8]) -> Result<(), Error> {
        self.file.write_all(bytes)?;
        self.file.sync_all()?;
        fs::rename(&self.path, self.path.with_file_name("index"))?;
        self.published = true;
        Ok(())
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(git_dir: &Path) -> Result<Self, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..128 {
            let path = git_dir.join(format!(
                ".git-graph-working-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(Error::ResourceLimit("temporary Git indexes"))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
