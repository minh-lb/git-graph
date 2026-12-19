//! Frontend-independent history snapshot and its matching validated Explorer.
use std::path::Path;
mod branches;
mod sync;
pub use branches::BranchEdit;
pub use sync::{CleanupOutcome, CleanupPreview, SyncAction, SyncOutcome, SyncSnapshot};

use crate::{
    error::Error,
    explorer::{Comparison, Detail, Explorer, Patch, View},
    git::{
        process::GitRunner,
        working::{self, WorkingTree},
    },
};

pub struct RepositoryView {
    explorer: Explorer,
    pub view: View,
}

pub struct CommitOutcome {
    pub id: String,
    pub history: Result<RepositoryView, Error>,
    pub working: Result<WorkingTree, Error>,
}

impl RepositoryView {
    fn snapshot(explorer: Explorer) -> Result<Self, Error> {
        let view = explorer.view()?;
        Ok(Self { explorer, view })
    }

    pub fn open(runner: &GitRunner, path: &Path) -> Result<Self, Error> {
        Self::snapshot(Explorer::open(runner, path, None)?)
    }

    pub fn reload(&self, runner: &GitRunner) -> Result<Self, Error> {
        Self::snapshot(self.explorer.reload(runner)?)
    }

    pub fn older(&self, runner: &GitRunner) -> Result<Self, Error> {
        Self::snapshot(self.explorer.load_older(runner)?)
    }

    pub fn branch(&self, runner: &GitRunner, index: Option<usize>) -> Result<Self, Error> {
        Self::snapshot(self.explorer.rescope(runner, index)?)
    }

    pub fn origin(&self, runner: &GitRunner, include: bool) -> Result<Self, Error> {
        Self::snapshot(self.explorer.set_origin(runner, include)?)
    }

    pub fn detail(&self, runner: &GitRunner, commit: &str) -> Result<Detail, Error> {
        self.explorer.detail(runner, commit)
    }

    pub fn patch(&self, runner: &GitRunner, commit: &str, file: usize) -> Result<Patch, Error> {
        self.explorer.patch(runner, commit, file)
    }

    pub fn compare(
        &self,
        runner: &GitRunner,
        base: usize,
        target: usize,
    ) -> Result<Comparison, Error> {
        self.explorer.compare(runner, base, target)
    }

    pub fn compare_patch(
        &self,
        runner: &GitRunner,
        comparison: &Comparison,
        file: usize,
    ) -> Result<Patch, Error> {
        self.explorer.compare_patch(runner, comparison, file)
    }

    pub fn working(&self, runner: &GitRunner) -> Result<WorkingTree, Error> {
        working::read(runner, self.explorer.path())
    }

    pub fn draft_key(&self) -> Option<&str> {
        self.explorer.draft_key()
    }

    pub fn path(&self) -> &Path {
        self.explorer.path()
    }

    pub fn commit_staged(
        &self,
        runner: &GitRunner,
        snapshot: &WorkingTree,
        message: &str,
    ) -> Result<CommitOutcome, Error> {
        if snapshot.path() != self.path() {
            return Err(Error::InvalidRepository);
        }
        let id = snapshot.commit(runner, message)?;
        Ok(CommitOutcome {
            id,
            history: self.reload(runner),
            working: self.working(runner),
        })
    }

    pub fn selected_branch(&self) -> Option<usize> {
        self.explorer.scope_index()
    }
}
