use std::{path::PathBuf, sync::Arc};

use git_graph::desktop::RepositoryView;
use gpui::{Context, IntoElement, div, prelude::*, px, rgb};

use super::{
    Desktop, Loaded, button,
    workspace::{HistoryPosition, Workspace},
};

impl Desktop {
    pub(super) fn load_workspace(&mut self) {
        let Some(path) = crate::app_state::directory().map(|dir| dir.join("workspace.json")) else {
            self.workspace_notice =
                Some("This device cannot persist the recent repository list.".into());
            return;
        };
        match Workspace::load(&path) {
            Ok(workspace) => {
                self.workspace = workspace;
                self.workspace_file = Some(path);
                if let Some(legacy) = crate::app_state::legacy_catalog() {
                    match self.workspace.import_legacy_catalog(&legacy) {
                        Ok(true) => self.save_workspace(),
                        Ok(false) => {}
                        Err(error) => {
                            self.workspace_notice = Some(format!(
                                "Could not import the old recent repository list: {error}"
                            ))
                        }
                    }
                }
            }
            Err(error) => {
                self.workspace_notice = Some(format!(
                    "Could not read the recent repository list: {error}"
                ))
            }
        }
    }

    pub(super) fn remember_repository(&mut self, repo: &RepositoryView) {
        let branch = repo
            .selected_branch()
            .and_then(|index| repo.view.refs.get(index))
            .map(|item| (item.kind.to_owned(), item.name.clone()));
        if self.workspace.remember(
            repo.path().to_owned(),
            repo.draft_key().map(str::to_owned),
            repo.view.include_origin,
            branch,
        ) {
            self.save_workspace();
        }
    }

    pub(super) fn save_workspace(&mut self) {
        if let Some(repo) = &self.repository {
            self.workspace.save_sidebar(repo.path(), repo.draft_key());
        }
        if let Some(path) = &self.workspace_file {
            self.workspace_notice = self
                .workspace
                .save(path)
                .err()
                .map(|error| format!("Could not save recent repositories: {error}"));
        }
    }

    pub(super) fn open_repo_with_preferences(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.save_history_position();
        let recents = self.workspace.entries().to_vec();
        self.work(cx, move |runner| {
            runner.require_supported_version(&path)?;
            let mut repo = RepositoryView::open(runner, &path)?;
            // Saved entries use Git's resolved worktree root, not the selected alias.
            let saved = recents
                .iter()
                .find(|entry| entry.path.as_path() == repo.path());
            if let Some((include_origin, branch)) =
                saved.and_then(|saved| saved.scope(repo.draft_key()))
            {
                if include_origin && let Ok(updated) = repo.origin(runner, true) {
                    repo = updated;
                }
                if let Some((kind, name)) = branch
                    && let Some(index) = repo
                        .view
                        .refs
                        .iter()
                        .position(|item| item.kind == kind && item.name == name)
                    && let Ok(scoped) = repo.branch(runner, Some(index))
                {
                    repo = scoped;
                }
            }
            let branch = repo
                .selected_branch()
                .and_then(|index| repo.view.refs.get(index));
            let scope = (
                repo.view.include_origin,
                branch.map(|item| (item.kind, item.name.as_str())),
            );
            let history = saved
                .and_then(|saved| saved.history(repo.draft_key(), scope))
                .cloned()
                .unwrap_or_default();
            let detail = history.selected.as_ref().and_then(|id| {
                repo.view
                    .commits
                    .iter()
                    .any(|commit| &commit.id == id)
                    .then(|| repo.detail(runner, id).ok())
                    .flatten()
                    .map(|detail| (id.clone(), detail))
            });
            Ok(Loaded::OpenedRepository(Arc::new(repo), history, detail))
        });
    }

    pub(super) fn save_history_position(&mut self) {
        let (Some(repo), Some(list)) = (&self.repository, &self.history_scroll) else {
            return;
        };
        let top_commit = (|| {
            let row = list.logical_scroll_top().item_ix;
            repo.view.rows.get(row..)?.iter().find_map(|row| {
                row.commit
                    .and_then(|index| repo.view.commits.get(index))
                    .map(|commit| commit.id.clone())
            })
        })();
        let history = HistoryPosition {
            selected: self.selected.as_ref().map(|(id, _)| id.clone()),
            top_commit,
            horizontal: f32::from(self.history_horizontal.offset().x) as i32,
        };
        if self
            .workspace
            .save_history(repo.path(), repo.draft_key(), history)
        {
            self.save_workspace();
        }
    }

    pub(super) fn recents_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.workspace.theme.palette();
        let mut list = div()
            .id("recent-repositories")
            .p_4()
            .bg(rgb(palette.panel))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(self.workspace.locale.text("Recent repositories"));
        if let Some(warning) = &self.workspace_notice {
            list = list.child(div().text_color(rgb(palette.muted)).child(warning.clone()));
        }
        if self.workspace.entries().is_empty() {
            list = list.child(
                div().text_color(rgb(palette.muted)).child(
                    self.workspace
                        .locale
                        .text("Choose a local Git repository to view its history."),
                ),
            );
        }
        for (index, recent) in self.workspace.entries().iter().enumerate() {
            let path = recent.path.clone();
            let pin_path = path.clone();
            let forget_path = path.clone();
            let label = recent
                .path
                .file_name()
                .unwrap_or(recent.path.as_os_str())
                .to_string_lossy()
                .into_owned();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(button(("recent-open", index), label).on_click(cx.listener(
                        move |view, _, _, cx| {
                            view.open_repo_with_preferences(path.clone(), cx);
                        },
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_color(rgb(palette.muted))
                            .child(recent.path.to_string_lossy().into_owned()),
                    )
                    .child(
                        button(
                            ("recent-pin", index),
                            self.workspace
                                .locale
                                .text(if recent.pinned { "Unpin" } else { "Pin" }),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if !view.busy && view.workspace.toggle_pin(&pin_path) {
                                view.save_workspace();
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        button(
                            ("recent-forget", index),
                            self.workspace.locale.text("Forget"),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if !view.busy {
                                view.workspace.forget(&forget_path);
                                view.save_workspace();
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        list
    }
}
