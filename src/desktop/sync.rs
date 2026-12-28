use std::path::PathBuf;

use super::RepositoryView;
use crate::{
    error::Error,
    git::{process::GitRunner, sync},
};

pub struct SyncSnapshot {
    repository: PathBuf,
    summary: sync::SyncStatus,
}

impl SyncSnapshot {
    pub fn summary(&self) -> &sync::SyncStatus {
        &self.summary
    }

    fn for_path(&self, repo: &RepositoryView) -> Result<&sync::SyncStatus, Error> {
        if self.repository != repo.path() {
            return Err(Error::InvalidRepository);
        }
        Ok(&self.summary)
    }
}

pub enum SyncAction<'a> {
    Fetch,
    Pull(&'a SyncSnapshot),
    Push(&'a SyncSnapshot, Option<&'a str>),
}

pub struct SyncOutcome {
    pub receipt: Option<sync::FetchReceipt>,
    pub refused: Option<Error>,
    pub history: Result<RepositoryView, Error>,
    pub status: Result<SyncSnapshot, Error>,
}

impl RepositoryView {
    pub fn sync_status(&self, runner: &GitRunner) -> Result<SyncSnapshot, Error> {
        Ok(SyncSnapshot {
            repository: self.path().to_owned(),
            summary: sync::status(runner, self.path())?,
        })
    }

    pub fn synchronize(
        &self,
        runner: &GitRunner,
        action: SyncAction<'_>,
    ) -> Result<SyncOutcome, Error> {
        let path = self.path();
        let (receipt, refused) = match action {
            SyncAction::Fetch => (Some(sync::fetch_origin(runner, path)?), None),
            SyncAction::Pull(reviewed) => {
                let (receipt, refused) =
                    sync::pull_checked_report(runner, path, reviewed.for_path(self)?)?;
                (Some(receipt), refused)
            }
            SyncAction::Push(reviewed, new_branch) => {
                sync::push_checked(runner, path, new_branch, reviewed.for_path(self)?)?;
                (None, None)
            }
        };
        Ok(SyncOutcome {
            receipt,
            refused,
            history: self.reload(runner),
            status: self.sync_status(runner),
        })
    }
}

pub struct CleanupPreview {
    repository: PathBuf,
    base: String,
    receipt: sync::FetchReceipt,
    branches: Vec<sync::CleanupBranch>,
}

impl CleanupPreview {
    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn branches(&self) -> &[sync::CleanupBranch] {
        &self.branches
    }
}

pub struct CleanupOutcome {
    pub results: Vec<sync::CleanupResult>,
    pub history: Result<RepositoryView, Error>,
}

impl RepositoryView {
    pub fn cleanup_preview(
        &self,
        runner: &GitRunner,
        base: &str,
        receipt: &sync::FetchReceipt,
    ) -> Result<CleanupPreview, Error> {
        Ok(CleanupPreview {
            repository: self.path().to_owned(),
            base: base.to_owned(),
            receipt: receipt.clone(),
            branches: sync::cleanup_preview(runner, self.path(), base, receipt)?,
        })
    }

    pub fn cleanup_apply(
        &self,
        runner: &GitRunner,
        preview: &CleanupPreview,
        selected: &[usize],
    ) -> Result<CleanupOutcome, Error> {
        use std::collections::HashMap;
        if preview.repository != self.path() {
            return Err(Error::InvalidRepository);
        }
        if selected.is_empty() || selected.len() > 128 {
            return Err(Error::CorruptData(
                "select between 1 and 128 cleanup candidates",
            ));
        }
        let current = sync::cleanup_preview(runner, self.path(), &preview.base, &preview.receipt)?;
        let current: HashMap<_, _> = current.iter().map(|b| (&b.name, &b.tip)).collect();
        let wanted = selected
            .iter()
            .map(|&index| {
                let branch = preview
                    .branches
                    .get(index)
                    .ok_or(Error::CorruptData("unknown cleanup candidate"))?;
                if current.get(&branch.name).copied() != Some(&branch.tip) {
                    return Err(Error::InvalidRef(
                        "A selected branch changed; preview cleanup again.".into(),
                    ));
                }
                Ok((branch.name.clone(), branch.tip.clone()))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let results = sync::cleanup_delete(
            runner,
            self.path(),
            &preview.base,
            &preview.receipt,
            &wanted,
        )?;
        Ok(CleanupOutcome {
            results,
            history: self.reload(runner),
        })
    }
}
