//! Read-only snapshot used by the desktop adapter. Only loaded refs and commits
//! can be selected; raw filenames never make a round trip through the WebView.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

use chrono::Local;

const MAX_DESKTOP_HISTORY: u32 = 5_000;
const MAX_COMPARISON_FILES: usize = 1_000;

use serde::Serialize;

use crate::{
    display::safe_line,
    domain::{BoundaryReason, Commit, Head, History, HistoryLimit, ObjectId, RefKind, Scope},
    error::Error,
    git::{
        detail::message,
        diff::{self, Base, ChangedFile},
        history::{load_history, unique_commits},
        process::{Cancellation, GitRunner, Operation},
        repository::discover,
    },
    graph::{self, Cell, RowKind},
};

struct FileCache {
    commit: ObjectId,
    base: Base,
    files: Vec<ChangedFile>,
}

// Birth time protects against reuse of the directory inode. A filesystem
// that cannot supply it does not get a persistent checkout identity.
fn directory_identity(path: &Path) -> Option<String> {
    let info = fs::metadata(path).ok()?;
    if !info.is_dir() {
        return None;
    }
    let born = info.created().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!(
        "{:x}.{:x}.{:x}.{:x}",
        info.dev(),
        info.ino(),
        born.as_secs(),
        born.subsec_nanos(),
    ))
}

pub struct Explorer {
    path: PathBuf,
    draft_key: Option<String>,
    history: History,
    include_origin: bool,
    history_limit: HistoryLimit,
    file_cache: Mutex<Option<FileCache>>,
}

#[derive(Serialize)]
pub struct View {
    pub repository: String,
    pub directory: String,
    pub head: String,
    pub include_origin: bool,
    pub refs: Vec<RefView>,
    pub commits: Vec<CommitView>,
    pub rows: Vec<GraphRow>,
    pub lanes: usize,
    pub truncated: bool,
    pub history_limit: u32,
    pub can_load_older: bool,
}

#[derive(Serialize)]
pub struct RefView {
    pub name: String,
    pub kind: &'static str,
    pub target: String,
}

#[derive(Serialize)]
pub struct CommitView {
    pub id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub authored: String,
    pub committed: String,
}

#[derive(Serialize)]
pub struct GraphRow {
    pub commit: Option<usize>,
    /// Bits: top, bottom, left, right, commit node, boundary, crossing.
    pub cells: Vec<u8>,
    pub limits: Vec<&'static str>,
}

#[derive(Clone, Serialize)]
pub struct Comparison {
    pub base: String,
    pub compare: String,
    pub merge_base: String,
    pub base_only: Vec<ComparisonCommit>,
    pub compare_only: Vec<ComparisonCommit>,
    pub base_truncated: bool,
    pub compare_truncated: bool,
    pub files: Vec<FileView>,
    pub files_truncated: bool,
    #[serde(skip)]
    repository: PathBuf,
    #[serde(skip)]
    compare_tip: ObjectId,
    #[serde(skip)]
    merge_base_id: ObjectId,
    #[serde(skip)]
    changed_files: Vec<ChangedFile>,
}

#[derive(Clone, Serialize)]
pub struct ComparisonCommit {
    pub id: String,
    pub subject: String,
}

#[derive(Serialize)]
pub struct Detail {
    pub message: String,
    pub base: Option<String>,
    pub files: Vec<FileView>,
    pub files_error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct FileView {
    pub status: String,
    pub old: Option<String>,
    pub path: String,
}

#[derive(Serialize)]
pub struct Patch {
    pub text: String,
    pub binary: bool,
    pub truncated: bool,
}

impl Explorer {
    pub fn open(runner: &GitRunner, path: &Path, scope: Option<Scope>) -> Result<Self, Error> {
        let include_origin = matches!(
            scope,
            Some(Scope::Branches {
                include_origin: true
            })
        );
        Self::read(
            runner,
            path,
            scope.unwrap_or(Scope::Branches { include_origin }),
            include_origin,
        )
    }

    fn read(
        runner: &GitRunner,
        path: &Path,
        scope: Scope,
        include_origin: bool,
    ) -> Result<Self, Error> {
        Self::read_limited(runner, path, scope, include_origin, HistoryLimit::DEFAULT)
    }

    fn read_limited(
        runner: &GitRunner,
        path: &Path,
        scope: Scope,
        include_origin: bool,
        history_limit: HistoryLimit,
    ) -> Result<Self, Error> {
        let cancellation = Cancellation::default();
        let repo = discover(runner, path, &cancellation)?;
        let mut history = load_history(runner, &repo, scope, history_limit, &cancellation)?;
        history.refs.retain(|reference| {
            reference.kind != RefKind::Remote || (include_origin && reference.is_origin())
        });
        let draft_key = repo.worktree.as_deref().and_then(|worktree| {
            Some(format!(
                "v2-{}-{}",
                directory_identity(worktree)?,
                directory_identity(&repo.git_dir)?,
            ))
        });
        let path = repo.worktree.unwrap_or(repo.git_dir);
        Ok(Self {
            path,
            draft_key,
            history,
            include_origin,
            history_limit,
            file_cache: Mutex::default(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn draft_key(&self) -> Option<&str> {
        self.draft_key.as_deref()
    }

    pub(crate) fn branch_for_edit(
        &self,
        index: usize,
    ) -> Result<(crate::git::branches::BranchTarget, &str, &ObjectId), Error> {
        use crate::git::branches::BranchTarget;
        let invalid = || Error::InvalidRef("select a loaded local or origin branch".into());
        let reference = self.history.refs.get(index).ok_or_else(invalid)?;
        let (target, prefix): (_, &[u8]) = match reference.kind {
            RefKind::Local => (BranchTarget::Local, b"refs/heads/"),
            RefKind::Remote => (BranchTarget::Origin, b"refs/remotes/origin/"),
            RefKind::Tag => return Err(invalid()),
        };
        let name = reference
            .name
            .strip_prefix(prefix)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .ok_or_else(invalid)?;
        let display_name = safe_line(name, 4096);
        if display_name != name {
            return Err(invalid());
        }
        Ok((target, name, &reference.target))
    }

    pub fn contains_commit(&self, id: &str) -> bool {
        self.commit(id).is_ok()
    }

    pub fn reload(&self, runner: &GitRunner) -> Result<Self, Error> {
        Self::read_limited(
            runner,
            &self.path,
            self.history.scope.clone(),
            self.include_origin,
            self.history_limit,
        )
    }

    pub fn load_older(&self, runner: &GitRunner) -> Result<Self, Error> {
        if !self.history.truncated || self.history_limit.get() >= MAX_DESKTOP_HISTORY {
            return Err(Error::ResourceLimit(
                "no more commits within the history limit",
            ));
        }
        let count =
            (self.history_limit.get() + HistoryLimit::DEFAULT.get()).min(MAX_DESKTOP_HISTORY);
        let limit = HistoryLimit::new(count).expect("desktop limit is within the Git limit");
        let next = Self::read_limited(
            runner,
            &self.path,
            self.history.scope.clone(),
            self.include_origin,
            limit,
        )?;
        // Reject changes to the snapshot instead of replacing its existing prefix.
        if self.history.head != next.history.head
            || self.history.refs != next.history.refs
            || !next.history.commits.starts_with(&self.history.commits)
        {
            return Err(Error::HistoryChanged);
        }
        Ok(next)
    }

    pub fn head(&self, runner: &GitRunner) -> Result<Self, Error> {
        Self::read(runner, &self.path, Scope::Head, self.include_origin)
    }

    pub fn rescope(&self, runner: &GitRunner, branch: Option<usize>) -> Result<Self, Error> {
        let scope = branch
            .map(|id| {
                self.history
                    .refs
                    .get(id)
                    .filter(|reference| reference.kind != RefKind::Tag)
                    .map(|reference| Scope::Branch(reference.name.clone()))
                    .ok_or_else(|| Error::InvalidRef("select a loaded branch".into()))
            })
            .transpose()?
            .unwrap_or(Scope::Branches {
                include_origin: self.include_origin,
            });
        Self::read(runner, &self.path, scope, self.include_origin)
    }

    pub fn set_origin(&self, runner: &GitRunner, include_origin: bool) -> Result<Self, Error> {
        let scope = match &self.history.scope {
            Scope::Head => Scope::Head,
            Scope::Branch(name) if include_origin || !name.starts_with(b"refs/remotes/") => {
                self.history.scope.clone()
            }
            _ => Scope::Branches { include_origin },
        };
        Self::read(runner, &self.path, scope, include_origin)
    }

    pub fn is_head(&self) -> bool {
        self.history.scope == Scope::Head
    }

    pub fn scope_index(&self) -> Option<usize> {
        match &self.history.scope {
            Scope::Branch(name) => self
                .history
                .refs
                .iter()
                .position(|reference| &reference.name == name),
            _ => None,
        }
    }

    pub fn view(&self) -> Result<View, Error> {
        let layout = graph::layout(&self.history)?;
        let rows = graph::route(&layout)?;
        let text = |value: &[u8]| safe_line(&String::from_utf8_lossy(value), 4096);
        let refs = self
            .history
            .refs
            .iter()
            .map(|reference| {
                let (kind, prefix): (_, &[u8]) = match reference.kind {
                    RefKind::Local => ("branch", b"refs/heads/"),
                    RefKind::Remote => ("remote", b"refs/remotes/"),
                    RefKind::Tag => ("tag", b"refs/tags/"),
                };
                RefView {
                    name: text(
                        reference
                            .name
                            .strip_prefix(prefix)
                            .unwrap_or(&reference.name),
                    ),
                    kind,
                    target: reference.target.to_string(),
                }
            })
            .collect();
        let head = match &self.history.head {
            Head::Symbolic { branch, .. } | Head::Unborn { branch } => {
                safe_line(branch.strip_prefix("refs/heads/").unwrap_or(branch), 4096)
            }
            Head::Detached(id) => format!("Detached at {}", &id.as_str()[..12]),
        };
        Ok(View {
            repository: self.path.file_name().map_or_else(
                || "/".into(),
                |name| safe_line(&name.to_string_lossy(), 4096),
            ),
            directory: safe_line(&self.path.to_string_lossy(), 4096),
            head,
            include_origin: self.include_origin,
            refs,
            commits: self
                .history
                .commits
                .iter()
                .map(|commit| CommitView {
                    id: commit.id.to_string(),
                    parents: commit.parents.iter().map(ToString::to_string).collect(),
                    subject: commit.subject.clone(),
                    author: commit.author.clone(),
                    email: commit.email.clone(),
                    date: commit
                        .authored_at
                        .with_timezone(&Local)
                        .format("%Y-%m-%d")
                        .to_string(),
                    authored: commit.authored_at.to_rfc3339(),
                    committed: commit.committed_at.to_rfc3339(),
                })
                .collect(),
            rows: rows
                .into_iter()
                .map(|row| {
                    let mut limits = Vec::new();
                    let cells = row
                        .cells
                        .into_iter()
                        .map(|cell| {
                            u8::from(cell.up())
                                | u8::from(cell.down()) << 1
                                | u8::from(cell.left()) << 2
                                | u8::from(cell.right()) << 3
                                | match cell {
                                    Cell::Node { .. } => 16,
                                    Cell::Boundary(index) => {
                                        limits.push(match layout.ends[index].reason {
                                            BoundaryReason::Limit => "History limit",
                                            BoundaryReason::Shallow => "Shallow history",
                                            BoundaryReason::Unavailable => "Parent unavailable",
                                        });
                                        32
                                    }
                                    Cell::Crossing => 64,
                                    _ => 0,
                                }
                        })
                        .collect();
                    GraphRow {
                        commit: match row.kind {
                            RowKind::Commit(index) => Some(index),
                            _ => None,
                        },
                        cells,
                        limits,
                    }
                })
                .collect(),
            lanes: layout.width,
            truncated: self.history.truncated,
            history_limit: self.history_limit.get(),
            can_load_older: self.history.truncated
                && self.history_limit.get() < MAX_DESKTOP_HISTORY,
        })
    }

    pub fn compare(
        &self,
        runner: &GitRunner,
        base_index: usize,
        compare_index: usize,
    ) -> Result<Comparison, Error> {
        let branch_tip = |index: usize| {
            self.history
                .refs
                .get(index)
                .filter(|reference| reference.kind != RefKind::Tag)
                .map(|reference| reference.target.clone())
                .ok_or_else(|| Error::InvalidRef("select a loaded branch".into()))
        };
        let base = branch_tip(base_index)?;
        let compare = branch_tip(compare_index)?;
        let cancellation = Cancellation::default();
        let repo = discover(runner, &self.path, &cancellation)?;
        if repo.shallow {
            return Err(Error::UnsupportedRepository(
                "branch comparison requires full history; open a non-shallow clone",
            ));
        }
        let cwd = repo.worktree.as_deref().unwrap_or(&repo.git_dir);
        let output = runner.run(
            cwd,
            Operation::MergeBase,
            ["--all", base.as_str(), compare.as_str()],
            b"",
            64 * 1024,
            &cancellation,
        )?;
        if output.status.code() == Some(1) && output.stdout.is_empty() {
            return Err(Error::NoMergeBase);
        }
        let output = output.require_success(Operation::MergeBase)?;
        let bases = std::str::from_utf8(&output.stdout)
            .map_err(|_| Error::CorruptData("invalid merge-base output"))?;
        let mut bases = bases.lines();
        let first = bases
            .next()
            .ok_or(Error::CorruptData("missing merge base"))?;
        if bases.next().is_some() {
            return Err(Error::MultipleMergeBases);
        }
        let merge_base_id = ObjectId::parse(first, repo.object_format)?;
        let (base_only, base_truncated) =
            unique_commits(runner, &repo, &base, &merge_base_id, &cancellation)?;
        let (compare_only, compare_truncated) =
            unique_commits(runner, &repo, &compare, &merge_base_id, &cancellation)?;
        let summaries = |commits: Vec<Commit>| {
            commits
                .into_iter()
                .map(|commit| ComparisonCommit {
                    id: commit.id.to_string(),
                    subject: commit.subject,
                })
                .collect()
        };
        let mut changed_files = diff::changes(
            runner,
            cwd,
            &compare,
            &Base::Parent(merge_base_id.clone()),
            &cancellation,
        )?;
        let files_truncated = changed_files.len() > MAX_COMPARISON_FILES;
        changed_files.truncate(MAX_COMPARISON_FILES);
        Ok(Comparison {
            base: base.to_string(),
            compare: compare.to_string(),
            merge_base: merge_base_id.to_string(),
            base_only: summaries(base_only),
            compare_only: summaries(compare_only),
            base_truncated,
            compare_truncated,
            files: changed_files.iter().map(file_view).collect(),
            files_truncated,
            repository: self.path.clone(),
            compare_tip: compare,
            merge_base_id,
            changed_files,
        })
    }

    pub fn compare_patch(
        &self,
        runner: &GitRunner,
        comparison: &Comparison,
        file_index: usize,
    ) -> Result<Patch, Error> {
        if self.path != comparison.repository {
            return Err(Error::InvalidRepository);
        }
        let file = comparison
            .changed_files
            .get(file_index)
            .ok_or(Error::CorruptData(
                "selected file is outside the comparison",
            ))?;
        let patch = diff::patch(
            runner,
            &self.path,
            &comparison.compare_tip,
            &Base::Parent(comparison.merge_base_id.clone()),
            file,
            &Cancellation::default(),
        )?;
        Ok(Patch {
            text: patch.text,
            binary: patch.binary,
            truncated: patch.truncated,
        })
    }

    pub fn detail(&self, runner: &GitRunner, id: &str) -> Result<Detail, Error> {
        self.detail_cancellable(runner, id, &Cancellation::default())
    }

    pub fn detail_cancellable(
        &self,
        runner: &GitRunner,
        id: &str,
        cancellation: &Cancellation,
    ) -> Result<Detail, Error> {
        let commit = self.commit(id)?;
        let base = Base::for_commit(&self.history, commit);
        let message = message(runner, &self.path, &commit.id, cancellation)?;
        let (files, files_error) = match self.files(runner, commit, &base, cancellation) {
            Ok(files) => (files.iter().map(file_view).collect(), None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        Ok(Detail {
            message,
            base: match base {
                Base::Parent(id) => Some(id.to_string()),
                _ => None,
            },
            files,
            files_error,
        })
    }

    pub fn patch(&self, runner: &GitRunner, id: &str, index: usize) -> Result<Patch, Error> {
        self.patch_cancellable(runner, id, index, &Cancellation::default())
    }

    pub fn patch_cancellable(
        &self,
        runner: &GitRunner,
        id: &str,
        index: usize,
        cancellation: &Cancellation,
    ) -> Result<Patch, Error> {
        let commit = self.commit(id)?;
        let base = Base::for_commit(&self.history, commit);
        let files = self.files(runner, commit, &base, cancellation)?;
        let file = files
            .get(index)
            .ok_or(Error::CorruptData("file is not in the selected commit"))?;
        let patch = diff::patch(runner, &self.path, &commit.id, &base, file, cancellation)?;
        Ok(Patch {
            text: patch.text,
            binary: patch.binary,
            truncated: patch.truncated,
        })
    }

    fn commit(&self, id: &str) -> Result<&Commit, Error> {
        self.history
            .commits
            .iter()
            .find(|commit| commit.id.as_str() == id)
            .ok_or(Error::CorruptData("commit is not in the loaded history"))
    }

    fn files(
        &self,
        runner: &GitRunner,
        commit: &Commit,
        base: &Base,
        cancellation: &Cancellation,
    ) -> Result<Vec<ChangedFile>, Error> {
        if cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let cached = self.file_cache.lock().ok().and_then(|cache| {
            cache
                .as_ref()
                .filter(|record| record.commit == commit.id && record.base == *base)
                .map(|record| record.files.clone())
        });
        if let Some(files) = cached {
            return Ok(files);
        }
        let files = diff::changes(runner, &self.path, &commit.id, base, cancellation)?;
        if let Some(mut cache) = (files.len() <= 4_096)
            .then(|| self.file_cache.lock().ok())
            .flatten()
        {
            *cache = Some(FileCache {
                commit: commit.id.clone(),
                base: base.clone(),
                files: files.clone(),
            });
        }
        Ok(files)
    }
}

fn file_view(file: &ChangedFile) -> FileView {
    FileView {
        status: file.status.clone(),
        path: safe_line(&String::from_utf8_lossy(&file.path), 4096),
        old: file
            .old
            .as_ref()
            .map(|old| safe_line(&String::from_utf8_lossy(old), 4096)),
    }
}
