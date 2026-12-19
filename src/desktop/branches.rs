use crate::{
    error::Error,
    git::{
        branches::{self, BranchAction, BranchTarget},
        process::GitRunner,
    },
};

use super::RepositoryView;

pub enum BranchEdit<'a> {
    Create {
        target: BranchTarget,
        name: &'a str,
        commit: &'a str,
    },
    Rename {
        index: usize,
        name: &'a str,
        confirmed: bool,
    },
    Delete {
        index: usize,
        confirmed: bool,
    },
}

impl RepositoryView {
    pub fn edit_branch(
        &self,
        runner: &GitRunner,
        edit: BranchEdit<'_>,
    ) -> Result<Result<Self, Error>, Error> {
        let apply = |index, action, new_name, confirmed: bool| {
            let (target, source, tip) = self.explorer.branch_for_edit(index)?;
            let destructive = action == BranchAction::Delete
                || target == BranchTarget::Origin && action == BranchAction::Rename;
            if destructive && !confirmed {
                return Err(Error::CorruptData("confirm the branch change first"));
            }
            branches::apply_reviewed(runner, self.path(), target, action, source, new_name, tip)
        };
        match edit {
            BranchEdit::Create {
                target,
                name,
                commit,
            } => {
                if !self.explorer.contains_commit(commit) {
                    return Err(Error::CorruptData(
                        "select a commit from the loaded history first",
                    ));
                }
                branches::apply(
                    runner,
                    self.path(),
                    target,
                    BranchAction::Create,
                    name,
                    None,
                    Some(commit),
                )?;
            }
            BranchEdit::Rename {
                index,
                name,
                confirmed,
            } => apply(index, BranchAction::Rename, Some(name), confirmed)?,
            BranchEdit::Delete { index, confirmed } => {
                apply(index, BranchAction::Delete, None, confirmed)?
            }
        }
        Ok(self.reload(runner).or_else(|_| self.branch(runner, None)))
    }
}
