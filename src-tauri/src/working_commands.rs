//! IPC for the working tree. File ids only have meaning in one native snapshot.
use git_graph::git::{
    process::GitRunner,
    working::{self, StatusView, WorkingDiff, WorkingTree},
};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{Reply, Session, Shared, work};

#[derive(Default)]
pub(super) struct WorkingState {
    generation: u64,
    tree: Option<WorkingTree>,
}

impl WorkingState {
    pub(super) fn clear(&mut self) {
        self.tree = None;
    }

    fn tree(&self, generation: u64) -> Reply<&WorkingTree> {
        if self.generation != generation {
            return Err("The working changes view is stale. Refresh it before retrying.".into());
        }
        self.tree
            .as_ref()
            .ok_or_else(|| "Open Working Changes first.".into())
    }
}

#[derive(Serialize)]
pub(super) struct WorkingStatus {
    generation: u64,
    view: StatusView,
}

fn load(session: &mut Session, runner: &GitRunner, revision: u64) -> Reply<WorkingStatus> {
    let path = session.current(revision)?.path().to_owned();
    // A failed refresh must not leave a stale snapshot usable for a write.
    session.working.clear();
    let tree = working::read(runner, &path).map_err(|e| e.to_string())?;
    session.working.generation += 1;
    let view = tree.view().clone();
    session.working.tree = Some(tree);
    Ok(WorkingStatus {
        generation: session.working.generation,
        view,
    })
}

#[tauri::command]
pub(super) async fn working_status(
    state: State<'_, Shared>,
    revision: u64,
) -> Reply<WorkingStatus> {
    work(state.inner().clone(), move |session, runner| {
        load(session, &runner, revision)
    })
    .await
}

#[tauri::command]
pub(super) async fn working_diff(
    state: State<'_, Shared>,
    revision: u64,
    generation: u64,
    entry: usize,
) -> Reply<WorkingDiff> {
    work(state.inner().clone(), move |session, runner| {
        session.current(revision)?;
        session
            .working
            .tree(generation)?
            .diff(&runner, entry)
            .map_err(|e| e.to_string())
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StageAction {
    Stage,
    Unstage,
}

#[derive(Deserialize)]
pub(super) struct StageRequest {
    entry: usize,
    version: String,
    lines: Option<Vec<usize>>,
    action: StageAction,
}

#[derive(Serialize)]
pub(super) struct WorkingWrite {
    next: Option<WorkingStatus>,
    commit: Option<String>,
    refresh_error: Option<String>,
}

fn refreshed(
    session: &mut Session,
    runner: &GitRunner,
    revision: u64,
    commit: Option<String>,
) -> WorkingWrite {
    match load(session, runner, revision) {
        Ok(next) => WorkingWrite {
            next: Some(next),
            commit,
            refresh_error: None,
        },
        Err(error) => WorkingWrite {
            next: None,
            commit,
            refresh_error: Some(error),
        },
    }
}

#[tauri::command]
pub(super) async fn working_stage(
    state: State<'_, Shared>,
    revision: u64,
    generation: u64,
    request: StageRequest,
) -> Reply<WorkingWrite> {
    if request
        .lines
        .as_ref()
        .is_some_and(|lines| lines.is_empty() || lines.len() > 20_000)
    {
        return Err("Select at least one changed line within the display limit.".into());
    }
    work(state.inner().clone(), move |session, runner| {
        session.current(revision)?;
        let tree = session.working.tree(generation)?;
        let lines = request.lines.as_deref();
        let applied = match request.action {
            StageAction::Stage => tree.stage(&runner, request.entry, &request.version, lines),
            StageAction::Unstage => tree.unstage(&runner, request.entry, &request.version, lines),
        };
        if let Err(error) = applied {
            session.working.clear();
            return Err(error.to_string());
        }
        Ok(refreshed(session, &runner, revision, None))
    })
    .await
}

#[tauri::command]
pub(super) async fn working_commit(
    state: State<'_, Shared>,
    revision: u64,
    generation: u64,
    message: String,
) -> Reply<WorkingWrite> {
    if message.trim().is_empty() || message.as_bytes().contains(&0) || message.len() > 64 * 1024 {
        return Err("Enter a commit message shorter than 64 KiB.".into());
    }
    work(state.inner().clone(), move |session, runner| {
        session.current(revision)?;
        let result = session.working.tree(generation)?.commit(&runner, &message);
        match result {
            Ok(id) => Ok(refreshed(session, &runner, revision, Some(id))),
            Err(error) => {
                session.working.clear();
                Err(error.to_string())
            }
        }
    })
    .await
}

#[tauri::command]
pub(super) async fn open_conflict_editor(
    state: State<'_, Shared>,
    revision: u64,
    generation: u64,
    entry: usize,
) -> Reply<()> {
    work(state.inner().clone(), move |session, runner| {
        session.current(revision)?;
        let path = session
            .working
            .tree(generation)?
            .conflict_editor_target(&runner, entry)
            .map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("/usr/bin/open")
                .args(["-t", "--"])
                .arg(&path)
                .status()
                .map_err(|_| "Could not open the system text editor.")?;
            if !status.success() {
                return Err("Could not open the system text editor.".into());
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
            .ok_or("No supported text editor found. Open the file in your own editor.")?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Ok(())
    })
    .await
}
