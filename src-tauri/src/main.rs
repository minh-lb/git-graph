mod compare_commands;
mod recent;
mod sync_commands;
mod working_commands;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use git_graph::{
    explorer::{Detail, Explorer, Patch, View},
    git::{
        branches::{self, BranchAction, BranchTarget},
        process::{Cancellation, GitRunner},
    },
};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, State, Theme, WebviewEvent, WebviewWindow,
};
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
struct Session {
    revision: u64,
    explorer: Option<Explorer>,
    working: working_commands::WorkingState,
    comparison: compare_commands::ComparisonState,
    sync: sync_commands::SyncState,
    repo_id: Option<u32>,
}

type Shared = Arc<Mutex<Session>>;

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Selection {
    All,
    Head,
    Branch { index: usize },
    Origin { include: bool },
    Reload,
    Older,
}

#[derive(Serialize)]
struct Snapshot {
    revision: u64,
    selection: Selection,
    view: View,
    repo_id: Option<u32>,
    draft_key: Option<String>,
}

type Reply<T> = Result<T, String>;

impl Session {
    fn current(&self, revision: u64) -> Reply<&Explorer> {
        if self.revision != revision {
            return Err("The repository view changed. Select the commit again.".into());
        }
        self.explorer
            .as_ref()
            .ok_or_else(|| "Open a repository first.".into())
    }

    fn replace(&mut self, explorer: Explorer, selection: Selection) -> Reply<Snapshot> {
        let view = explorer.view().map_err(|error| error.to_string())?;
        let draft_key = explorer.draft_key().map(str::to_owned);
        self.revision += 1;
        self.explorer = Some(explorer);
        self.working.clear();
        self.comparison.clear();
        Ok(Snapshot {
            revision: self.revision,
            selection,
            view,
            repo_id: self.repo_id,
            draft_key,
        })
    }
}

async fn work<T: Send + 'static>(
    state: Shared,
    task: impl FnOnce(&mut Session, GitRunner) -> Reply<T> + Send + 'static,
) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let runner = GitRunner::resolve_desktop().map_err(|error| error.to_string())?;
        let mut session = state
            .lock()
            .map_err(|_| "Could not access the repository session.")?;
        task(&mut session, runner)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn open_repository(
    app: AppHandle,
    state: State<'_, Shared>,
    replace_recent: Option<u32>,
) -> Reply<Option<Snapshot>> {
    let picker = app.clone();
    if let Some(id) = replace_recent {
        let _ = recent::path(&app, id)?;
    }
    let folder = tauri::async_runtime::spawn_blocking(move || {
        picker
            .dialog()
            .file()
            .set_title("Open a Git repository")
            .blocking_pick_folder()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(folder) = folder else {
        return Ok(None);
    };
    let path = folder
        .into_path()
        .map_err(|_| "Select a local directory.")?;
    work(state.inner().clone(), move |session, runner| {
        let explorer = Explorer::open(&runner, &path, None).map_err(|error| error.to_string())?;
        let path = explorer.path().to_owned();
        let mut opened = session.replace(explorer, Selection::All)?;
        session.repo_id = recent::remember(&app, &path, replace_recent).ok();
        opened.repo_id = session.repo_id;
        Ok(Some(opened))
    })
    .await
}

#[derive(Default)]
struct PendingDrop(Mutex<Option<PathBuf>>);

#[tauri::command]
async fn open_dropped_repository(
    app: AppHandle,
    dropped: State<'_, PendingDrop>,
    state: State<'_, Shared>,
) -> Reply<Snapshot> {
    let path = dropped
        .0
        .lock()
        .map_err(|_| "The drop could not be read.")?
        .take()
        .ok_or("Drop one local repository folder.")?;
    if !path.is_dir() {
        return Err("Drop a repository folder, not a file.".into());
    }
    work(state.inner().clone(), move |session, runner| {
        let explorer = Explorer::open(&runner, &path, None).map_err(|error| error.to_string())?;
        let path = explorer.path().to_owned();
        let mut opened = session.replace(explorer, Selection::All)?;
        session.repo_id = recent::remember(&app, &path, None).ok();
        opened.repo_id = session.repo_id;
        Ok(opened)
    })
    .await
}

#[tauri::command]
async fn recent_repositories(app: AppHandle) -> Reply<Vec<serde_json::Value>> {
    tauri::async_runtime::spawn_blocking(move || recent::list(&app))
        .await
        .map_err(|_| "Recent repositories are unavailable.")?
}

#[tauri::command]
async fn edit_recent_repository(app: AppHandle, id: u32, pinned: Option<bool>) -> Reply<()> {
    tauri::async_runtime::spawn_blocking(move || recent::change(&app, id, pinned))
        .await
        .map_err(|_| "Recent repositories are unavailable.")?
}

#[tauri::command]
async fn open_recent_repository(
    app: AppHandle,
    state: State<'_, Shared>,
    id: u32,
) -> Reply<Snapshot> {
    work(state.inner().clone(), move |session, runner| {
        let path = recent::path(&app, id)?;
        if !path.is_dir() {
            return Err(
                "Repository folder not found. Use Locate to choose its new location.".into(),
            );
        }
        let explorer = Explorer::open(&runner, &path, None)
            .map_err(|_| "Cannot reopen this repository. Use Locate to select its folder again.")?;
        if explorer.path() != path {
            return Err(
                "This path now points to a different repository. Use Locate to confirm it.".into(),
            );
        }
        let mut opened = session.replace(explorer, Selection::All)?;
        session.repo_id = Some(id);
        opened.repo_id = Some(id);
        let _ = recent::remember(&app, &path, None);
        Ok(opened)
    })
    .await
}

#[tauri::command]
async fn load_history(
    state: State<'_, Shared>,
    revision: u64,
    selection: Selection,
) -> Reply<Snapshot> {
    work(state.inner().clone(), move |session, runner| {
        let current = session.current(revision)?;
        let explorer = match selection {
            Selection::All => current.rescope(&runner, None),
            Selection::Head => current.head(&runner),
            Selection::Branch { index } => current.rescope(&runner, Some(index)),
            Selection::Origin { include } => current.set_origin(&runner, include),
            Selection::Reload => current.reload(&runner),
            Selection::Older => current.load_older(&runner),
        }
        .map_err(|error| error.to_string())?;
        let active = active_selection(&explorer);
        session.replace(explorer, active)
    })
    .await
}

fn active_selection(explorer: &Explorer) -> Selection {
    explorer.scope_index().map_or_else(
        || {
            if explorer.is_head() {
                Selection::Head
            } else {
                Selection::All
            }
        },
        |index| Selection::Branch { index },
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BranchEdit {
    action: BranchAction,
    target: BranchTarget,
    name: String,
    new_name: Option<String>,
    commit: Option<String>,
    confirmed: bool,
}

#[derive(Serialize)]
struct BranchResult {
    snapshot: Option<Snapshot>,
    refresh_error: Option<String>,
}

#[tauri::command]
async fn mutate_branch(
    state: State<'_, Shared>,
    revision: u64,
    change: BranchEdit,
) -> Reply<BranchResult> {
    let destructive = change.action == BranchAction::Delete
        || (change.target == BranchTarget::Origin && change.action == BranchAction::Rename);
    if destructive && !change.confirmed {
        return Err("Confirm the branch change first.".into());
    }
    work(state.inner().clone(), move |session, runner| {
        let current = session.current(revision)?;
        if change.action == BranchAction::Create
            && !change
                .commit
                .as_deref()
                .is_some_and(|id| current.contains_commit(id))
        {
            return Err("Select a commit from the loaded history first.".into());
        }
        branches::apply(
            &runner,
            current.path(),
            change.target,
            change.action,
            &change.name,
            change.new_name.as_deref(),
            change.commit.as_deref(),
        )
        .map_err(|error| error.to_string())?;

        // Keep mutation success distinct from a refresh failure. A selected
        // branch may have been renamed or removed, so retry with all branches.
        let refresh = current
            .reload(&runner)
            .or_else(|_| current.rescope(&runner, None))
            .map_err(|error| error.to_string())
            .and_then(|explorer| {
                let active = active_selection(&explorer);
                session.replace(explorer, active)
            });
        match refresh {
            Ok(snapshot) => Ok(BranchResult {
                snapshot: Some(snapshot),
                refresh_error: None,
            }),
            Err(error) => Ok(BranchResult {
                snapshot: None,
                refresh_error: Some(error),
            }),
        }
    })
    .await
}

#[derive(Default)]
struct ReadGate(Mutex<Option<Cancellation>>);

impl ReadGate {
    fn next(&self) -> Reply<Cancellation> {
        let mut active = self
            .0
            .lock()
            .map_err(|_| "Could not prepare the Git read.")?;
        let next = Cancellation::default();
        if let Some(old) = active.replace(next.clone()) {
            old.cancel();
        }
        Ok(next)
    }
}

#[tauri::command]
async fn commit_detail(
    state: State<'_, Shared>,
    reads: State<'_, ReadGate>,
    revision: u64,
    id: String,
) -> Reply<Detail> {
    let cancellation = reads.next()?;
    work(state.inner().clone(), move |session, runner| {
        session
            .current(revision)?
            .detail_cancellable(&runner, &id, &cancellation)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn file_patch(
    state: State<'_, Shared>,
    reads: State<'_, ReadGate>,
    revision: u64,
    id: String,
    index: usize,
) -> Reply<Patch> {
    let cancellation = reads.next()?;
    work(state.inner().clone(), move |session, runner| {
        session
            .current(revision)?
            .patch_cancellable(&runner, &id, index, &cancellation)
            .map_err(|error| error.to_string())
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ColorTheme {
    Dark,
    Light,
}

#[tauri::command]
fn set_color_theme(window: WebviewWindow, theme: ColorTheme) -> Reply<()> {
    let theme = match theme {
        ColorTheme::Dark => Theme::Dark,
        ColorTheme::Light => Theme::Light,
    };
    window
        .set_theme(Some(theme))
        .map_err(|error| error.to_string())
}

fn main() {
    if let Err(error) = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Shared::default())
        .manage(recent::Store::default())
        .manage(PendingDrop::default())
        .manage(ReadGate::default())
        .on_webview_event(|webview, event| {
            if webview.label() != "main" {
                return;
            }
            let WebviewEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event else {
                return;
            };
            let dropped = webview.state::<PendingDrop>();
            if let Ok(mut pending) = dropped.0.lock() {
                *pending = (paths.len() == 1).then(|| paths[0].clone());
            }
            let _ = webview.emit("repository-dropped", ());
        })
        .invoke_handler(tauri::generate_handler![
            open_repository,
            recent_repositories,
            edit_recent_repository,
            open_recent_repository,
            open_dropped_repository,
            load_history,
            commit_detail,
            file_patch,
            set_color_theme,
            mutate_branch,
            working_commands::working_status,
            working_commands::working_diff,
            working_commands::open_conflict_editor,
            working_commands::working_stage,
            working_commands::working_commit,
            compare_commands::compare_branches,
            compare_commands::comparison_patch,
            sync_commands::sync_status,
            sync_commands::synchronize,
            sync_commands::preview_cleanup,
            sync_commands::delete_cleanup
        ])
        .run(tauri::generate_context!())
    {
        eprintln!("Git Graph could not start: {error}");
        std::process::exit(1);
    }
}
