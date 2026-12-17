//! Read-only snapshot used by the desktop adapter. Only loaded refs and commits
//! can be selected; raw filenames never make a round trip through the WebView.

use std::path::{Path, PathBuf};

use chrono::Local;
use serde::Serialize;

use crate::{
    display::safe_line,
    domain::{BoundaryReason, Commit, Head, History, HistoryLimit, RefKind, Scope},
    error::Error,
    git::{
        detail::message,
        diff::{self, Base, ChangedFile},
        history::load_history,
        process::{Cancellation, GitRunner},
        repository::discover,
    },
    graph::{self, Cell, RowKind},
};

pub struct Explorer {
    path: PathBuf,
    history: History,
    include_origin: bool,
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

#[derive(Serialize)]
pub struct Detail {
    pub message: String,
    pub base: Option<String>,
    pub files: Vec<FileView>,
    pub files_error: Option<String>,
}

#[derive(Serialize)]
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
        let cancellation = Cancellation::default();
        let repo = discover(runner, path, &cancellation)?;
        let mut history = load_history(runner, &repo, scope, HistoryLimit::DEFAULT, &cancellation)?;
        history.refs.retain(|reference| {
            reference.kind != RefKind::Remote || (include_origin && reference.is_origin())
        });
        let path = repo.worktree.unwrap_or(repo.git_dir);
        Ok(Self {
            path,
            history,
            include_origin,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn contains_commit(&self, id: &str) -> bool {
        self.commit(id).is_ok()
    }

    pub fn reload(&self, runner: &GitRunner) -> Result<Self, Error> {
        Self::read(
            runner,
            &self.path,
            self.history.scope.clone(),
            self.include_origin,
        )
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
        })
    }

    pub fn detail(&self, runner: &GitRunner, id: &str) -> Result<Detail, Error> {
        let commit = self.commit(id)?;
        let cancellation = Cancellation::default();
        let base = Base::for_commit(&self.history, commit);
        let message = message(runner, &self.path, &commit.id, &cancellation)?;
        let (files, files_error) = match self.files(runner, commit, &base, &cancellation) {
            Ok(files) => (
                files
                    .iter()
                    .map(|file| FileView {
                        status: file.status.clone(),
                        path: safe_line(&String::from_utf8_lossy(&file.path), 4096),
                        old: file
                            .old
                            .as_ref()
                            .map(|old| safe_line(&String::from_utf8_lossy(old), 4096)),
                    })
                    .collect(),
                None,
            ),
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
        let commit = self.commit(id)?;
        let cancellation = Cancellation::default();
        let base = Base::for_commit(&self.history, commit);
        let files = self.files(runner, commit, &base, &cancellation)?;
        let file = files
            .get(index)
            .ok_or(Error::CorruptData("file is not in the selected commit"))?;
        let patch = diff::patch(runner, &self.path, &commit.id, &base, file, &cancellation)?;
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
        diff::changes(runner, &self.path, &commit.id, base, cancellation)
    }
}
