use git_graph::explorer::{Comparison, Patch};
use serde::Serialize;
use tauri::State;

use super::{Reply, Shared, work};

#[derive(Default)]
pub(super) struct ComparisonState {
    generation: u64,
    selected: Option<Comparison>,
}

impl ComparisonState {
    pub(super) fn clear(&mut self) {
        self.selected = None;
    }
}

#[derive(Serialize)]
pub(super) struct ComparisonView {
    generation: u64,
    comparison: Comparison,
}

#[tauri::command]
pub(super) async fn compare_branches(
    state: State<'_, Shared>,
    revision: u64,
    base_index: usize,
    compare_index: usize,
) -> Reply<ComparisonView> {
    work(state.inner().clone(), move |session, runner| {
        let comparison = session
            .current(revision)?
            .compare(&runner, base_index, compare_index)
            .map_err(|error| error.to_string())?;
        session.comparison.generation += 1;
        session.comparison.selected = Some(comparison.clone());
        Ok(ComparisonView {
            generation: session.comparison.generation,
            comparison,
        })
    })
    .await
}

#[tauri::command]
pub(super) async fn comparison_patch(
    state: State<'_, Shared>,
    revision: u64,
    generation: u64,
    file_index: usize,
) -> Reply<Patch> {
    work(state.inner().clone(), move |session, runner| {
        let explorer = session.current(revision)?;
        let comparison = session
            .comparison
            .selected
            .as_ref()
            .filter(|_| generation == session.comparison.generation)
            .ok_or_else(|| "This comparison changed. Compare the branches again.".to_owned())?;
        explorer
            .compare_patch(&runner, comparison, file_index)
            .map_err(|error| error.to_string())
    })
    .await
}
