use std::path::{Path, PathBuf};

use crate::{
    domain::{History, HistoryLimit, Scope},
    error::Error,
    git::{
        history::load_history,
        process::{Cancellation, GitRunner},
        repository::discover,
    },
    graph::{Row, layout, model::Layout, route},
};

pub(crate) struct Snapshot {
    pub repository: PathBuf,
    pub history: History,
    pub layout: Layout,
    pub rows: Vec<Row>,
}

pub(crate) fn load(
    runner: &GitRunner,
    path: &Path,
    scope: Scope,
    limit: HistoryLimit,
    cancellation: &Cancellation,
) -> Result<Snapshot, Error> {
    let repo = discover(runner, path, cancellation)?;
    let history = load_history(runner, &repo, scope, limit, cancellation)?;
    let layout = layout(&history)?;
    let rows = route(&layout)?;
    Ok(Snapshot {
        repository: repo.worktree.unwrap_or(repo.git_dir),
        history,
        layout,
        rows,
    })
}
