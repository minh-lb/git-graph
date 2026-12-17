use std::{collections::HashMap, path::PathBuf};

use git_graph::git::sync::{self, CleanupBranch, CleanupResult, FetchReceipt, SyncStatus};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{Reply, Shared, work};

#[derive(Default)]
pub(super) struct SyncState {
    receipts: HashMap<PathBuf, FetchReceipt>,
    selected_cleanup: Option<CleanupSelection>,
    generation: u64,
    issued: Option<(u64, u64, SyncStatus)>,
}

impl SyncState {
    fn bind(&mut self, revision: u64, summary: SyncStatus, fetched_at: Option<u64>) -> SyncView {
        self.generation += 1;
        self.issued = Some((revision, self.generation, summary.clone()));
        SyncView {
            generation: self.generation,
            summary,
            fetched_at,
        }
    }
}

struct CleanupSelection {
    revision: u64,
    base: String,
    tips: HashMap<String, String>,
}

#[derive(Serialize)]
pub(super) struct SyncView {
    generation: u64,
    summary: SyncStatus,
    fetched_at: Option<u64>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(super) enum SyncAction {
    Fetch,
    Pull,
    Push { new_branch: Option<String> },
}

#[derive(Serialize)]
pub(super) struct SyncResult {
    view: Option<SyncView>,
    refresh_error: Option<String>,
    operation_error: Option<String>,
}

#[tauri::command]
pub(super) async fn sync_status(state: State<'_, Shared>, revision: u64) -> Reply<SyncView> {
    work(state.inner().clone(), move |session, runner| {
        let path = session.current(revision)?.path();
        let summary = sync::status(&runner, path).map_err(|error| error.to_string())?;
        let fetched_at = session
            .sync
            .receipts
            .get(path)
            .map(FetchReceipt::fetched_at);
        Ok(session.sync.bind(revision, summary, fetched_at))
    })
    .await
}

#[tauri::command]
pub(super) async fn synchronize(
    state: State<'_, Shared>,
    revision: u64,
    request: SyncAction,
    generation: Option<u64>,
) -> Reply<SyncResult> {
    work(state.inner().clone(), move |session, runner| {
        let path = session.current(revision)?.path().to_owned();
        session.sync.selected_cleanup = None;
        let expected = session
            .sync
            .issued
            .take()
            .filter(|(bound_revision, issued, _)| {
                *bound_revision == revision && Some(*issued) == generation
            });
        let confirmed = || {
            expected
                .as_ref()
                .map(|(_, _, summary)| summary)
                .ok_or("Refresh Sync status to confirm the current branch before Pull or Push.")
        };
        let (receipt, operation_error) = match request {
            SyncAction::Fetch => {
                sync::fetch_origin(&runner, &path).map(|receipt| (Some(receipt), None))
            }
            SyncAction::Pull => sync::pull_checked_report(&runner, &path, confirmed()?)
                .map(|(receipt, refused)| (Some(receipt), refused.map(|error| error.to_string()))),
            SyncAction::Push { new_branch } => {
                sync::push_checked(&runner, &path, new_branch.as_deref(), confirmed()?)
                    .map(|()| (None, None))
            }
        }
        .map_err(|error| error.to_string())?;
        if let Some(mut receipt) = receipt {
            if let Some(previous) = session.sync.receipts.get(&path) {
                receipt.retain_gone_from(previous);
            }
            // This is a session cache, not a persistent list of repositories.
            if session.sync.receipts.len() >= 32 {
                session
                    .sync
                    .receipts
                    .retain(|repository, _| repository == &path);
            }
            session.sync.receipts.insert(path.clone(), receipt);
        }
        session.working.clear();
        session.comparison.clear();
        let fetched_at = session
            .sync
            .receipts
            .get(&path)
            .map(FetchReceipt::fetched_at);
        Ok(match sync::status(&runner, &path) {
            Ok(summary) => SyncResult {
                view: Some(session.sync.bind(revision, summary, fetched_at)),
                refresh_error: None,
                operation_error,
            },
            Err(error) => SyncResult {
                view: None,
                refresh_error: Some(error.to_string()),
                operation_error,
            },
        })
    })
    .await
}

#[tauri::command]
pub(super) async fn preview_cleanup(
    state: State<'_, Shared>,
    revision: u64,
    base: String,
) -> Reply<Vec<CleanupBranch>> {
    work(state.inner().clone(), move |session, runner| {
        let path = session.current(revision)?.path().to_owned();
        session.sync.selected_cleanup = None;
        let receipt = session
            .sync
            .receipts
            .get(&path)
            .ok_or("Fetch origin before previewing cleanup.")?;
        let candidates = sync::cleanup_preview(&runner, &path, &base, receipt)
            .map_err(|error| error.to_string())?;
        session.sync.selected_cleanup = Some(CleanupSelection {
            revision,
            base,
            tips: candidates
                .iter()
                .map(|c| (c.name.clone(), c.tip.clone()))
                .collect(),
        });
        Ok(candidates)
    })
    .await
}

#[tauri::command]
pub(super) async fn delete_cleanup(
    state: State<'_, Shared>,
    revision: u64,
    selected: Vec<String>,
    confirmed: bool,
) -> Reply<Vec<CleanupResult>> {
    if !confirmed || selected.is_empty() || selected.len() > 128 {
        return Err("Select up to 128 branches and confirm deletion.".into());
    }
    work(state.inner().clone(), move |session, runner| {
        let path = session.current(revision)?.path().to_owned();
        let preview = session
            .sync
            .selected_cleanup
            .take()
            .filter(|p| p.revision == revision)
            .ok_or("Preview cleanup again before deleting branches.")?;
        let receipt = session
            .sync
            .receipts
            .get(&path)
            .ok_or("Fetch origin again before cleanup.")?;
        let current = sync::cleanup_preview(&runner, &path, &preview.base, receipt)
            .map_err(|error| error.to_string())?;
        if selected.iter().any(|name| {
            !current
                .iter()
                .any(|c| &c.name == name && preview.tips.get(name) == Some(&c.tip))
        }) {
            return Err(
                "A selected branch changed since preview. Nothing was deleted; preview again."
                    .into(),
            );
        }
        let wanted: Vec<_> = selected
            .into_iter()
            .map(|name| {
                let tip = preview
                    .tips
                    .get(&name)
                    .cloned()
                    .ok_or("This branch wasn't in the preview.")?;
                Ok::<_, String>((name, tip))
            })
            .collect::<Reply<_>>()?;
        let result = sync::cleanup_delete(&runner, &path, &preview.base, receipt, &wanted)
            .map_err(|error| error.to_string())?;
        session.comparison.clear();
        Ok(result)
    })
    .await
}
