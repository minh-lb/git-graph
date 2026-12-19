use git_graph::desktop::{
    CleanupOutcome, CleanupPreview, RepositoryView, SyncAction, SyncOutcome, SyncSnapshot,
};
use git_graph::git::sync::FetchReceipt;
use gpui::{Context, IntoElement, div, prelude::*, rgb};
use std::{collections::BTreeSet, sync::Arc};

use super::{Desktop, Loaded, button};

#[derive(Default)]
pub(super) struct SyncPanel {
    status: Option<Arc<SyncSnapshot>>,
    receipt: Option<FetchReceipt>,
    cleanup: Option<CleanupPreview>,
    selected: BTreeSet<usize>,
    confirming: bool,
}

#[derive(Clone, Copy)]
enum Action {
    Fetch,
    Pull,
    Push,
    Publish,
}

impl Action {
    fn success(self) -> &'static str {
        match self {
            Self::Fetch => "Fetched origin.",
            Self::Pull => "Pull complete (fast-forward only).",
            Self::Push | Self::Publish => "Pushed to origin.",
        }
    }
}

impl SyncPanel {
    pub(super) fn invalidate(&mut self, changed_repository: bool) {
        self.status = None;
        self.clear_cleanup();
        if changed_repository {
            self.receipt = None;
        }
    }
    fn clear_cleanup(&mut self) {
        self.cleanup = None;
        self.selected.clear();
        self.confirming = false;
    }
}

impl Desktop {
    pub(super) fn set_sync_status(&mut self, status: Arc<SyncSnapshot>) {
        self.sync.status = Some(status);
    }

    pub(super) fn sync_finished(&mut self, outcome: SyncOutcome, success: &'static str) {
        if let Some(mut receipt) = outcome.receipt {
            if let Some(previous) = &self.sync.receipt {
                receipt.retain_gone_from(previous);
            }
            self.sync.receipt = Some(receipt);
        }
        let mut refresh_errors = Vec::new();
        match outcome.history {
            Ok(repository) => self.repository = Some(Arc::new(repository)),
            Err(error) => refresh_errors.push(format!("History: {error}")),
        }
        match outcome.status {
            Ok(status) => self.sync.status = Some(Arc::new(status)),
            Err(error) => refresh_errors.push(format!("Sync status: {error}")),
        }
        if let Some(error) = outcome.refused {
            refresh_errors.insert(0, format!("Fetched origin; pull refused: {error}"));
        } else {
            self.notice = Some(success.into());
        }
        if !refresh_errors.is_empty() {
            self.error = Some(refresh_errors.join(" · "));
        }
    }

    fn run_sync(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(repo) = self.repository.clone() else {
            return;
        };
        let snapshot = self.sync.status.take();
        self.sync.clear_cleanup();
        self.working = None;
        self.working_patch = None;
        self.selected = None;
        self.patch = None;
        self.comparison = Default::default();
        self.work(cx, move |runner| {
            let reviewed = || {
                snapshot
                    .as_deref()
                    .ok_or(git_graph::error::Error::CorruptData(
                        "Refresh Sync status to review the current branch before Pull or Push.",
                    ))
            };
            let request = match action {
                Action::Fetch => SyncAction::Fetch,
                Action::Pull => SyncAction::Pull(reviewed()?),
                Action::Push => SyncAction::Push(reviewed()?, None),
                Action::Publish => {
                    let status = reviewed()?;
                    let name = status.summary().branch.as_deref().ok_or(
                        git_graph::error::Error::CorruptData(
                            "Check out a branch before publishing.",
                        ),
                    )?;
                    SyncAction::Push(status, Some(name))
                }
            };
            repo.synchronize(runner, request)
                .map(|outcome| Loaded::Synchronized(Box::new(outcome), action.success()))
        });
    }

    pub(super) fn set_cleanup(&mut self, preview: CleanupPreview) {
        self.sync.clear_cleanup();
        self.sync.cleanup = Some(preview);
    }

    pub(super) fn cleanup_finished(&mut self, outcome: CleanupOutcome) {
        let deleted = outcome
            .results
            .iter()
            .filter(|result| result.deleted)
            .count();
        let refused = outcome.results.len() - deleted;
        self.notice = Some(format!(
            "Deleted {deleted} local branches · {refused} not deleted."
        ));
        let mut errors: Vec<_> = outcome
            .results
            .into_iter()
            .filter_map(|result| {
                result
                    .error
                    .map(|error| format!("{}: {error}", result.name))
            })
            .collect();
        match outcome.history {
            Ok(repo) => self.repository = Some(Arc::new(repo)),
            Err(error) => errors.push(format!("Refresh history: {error}")),
        }
        if !errors.is_empty() {
            self.error = Some(errors.join(" · "));
        }
    }

    fn preview_cleanup(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(repo), Some(receipt), Some(status)) = (
            self.repository.clone(),
            self.sync.receipt.clone(),
            self.sync.status.as_ref(),
        ) else {
            return;
        };
        let Some(base) = status.summary().branch.clone() else {
            return;
        };
        self.sync.clear_cleanup();
        self.work(cx, move |runner| {
            repo.cleanup_preview(runner, &base, &receipt)
                .map(Loaded::CleanupPreview)
        });
    }

    fn apply_cleanup(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.sync.confirming || self.sync.selected.is_empty() {
            return;
        }
        let (Some(repo), Some(preview)) = (self.repository.clone(), self.sync.cleanup.take())
        else {
            return;
        };
        let chosen: Vec<_> = self.sync.selected.iter().copied().collect();
        self.sync.invalidate(false);
        self.comparison = Default::default();
        self.patch = None;
        self.selected = None;
        self.work(cx, move |runner| {
            repo.cleanup_apply(runner, &preview, &chosen)
                .map(|outcome| Loaded::CleanupApplied(Box::new(outcome)))
        });
    }

    fn cleanup_panel(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let palette = self.workspace.theme.palette();
        let preview = self.sync.cleanup.as_ref()?;
        let count = self.sync.selected.len();
        let mut list = div()
            .id("cleanup-candidates")
            .max_h(gpui::px(130.0))
            .overflow_y_scroll()
            .when(preview.branches().is_empty(), |list| {
                list.child(
                    self.workspace
                        .locale
                        .text("No merged local branches with a removed upstream."),
                )
            });
        for (index, branch) in preview.branches().iter().enumerate() {
            let selected = self.sync.selected.contains(&index);
            if self.sync.confirming && !selected {
                continue;
            }
            let label = format!(
                "{} {} · {}",
                if selected { "☑" } else { "☐" },
                branch.name,
                branch.upstream
            );
            list = list.child(
                button(("cleanup-branch", index), label).on_click(cx.listener(
                    move |view, _, _, cx| {
                        if !view.busy && !view.sync.confirming && view.sync.cleanup.is_some() {
                            if !view.sync.selected.remove(&index) && view.sync.selected.len() < 128
                            {
                                view.sync.selected.insert(index);
                            }
                            cx.notify();
                        }
                    },
                )),
            );
        }
        Some(
            div()
                .p_2()
                .bg(rgb(palette.panel))
                .child(format!(
                    "{} · {} {}",
                    self.workspace.locale.text("Local branch cleanup"),
                    self.workspace.locale.text("merged into"),
                    preview.base()
                ))
                .child(list)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            button("cleanup-close", self.workspace.locale.text("Cancel")).on_click(
                                cx.listener(|view, _, _, cx| {
                                    if !view.busy {
                                        view.sync.clear_cleanup();
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                        .when(count > 0, |row| {
                            if self.sync.confirming {
                                row.child(
                                    button(
                                        "cleanup-confirm",
                                        format!(
                                            "{} ({count})",
                                            self.workspace.locale.text("Confirm branch deletion")
                                        ),
                                    )
                                    .on_click(cx.listener(|view, _, _, cx| view.apply_cleanup(cx))),
                                )
                            } else {
                                row.child(
                                    button(
                                        "cleanup-review",
                                        format!(
                                            "{} ({count})",
                                            self.workspace.locale.text("Review selected branches")
                                        ),
                                    )
                                    .on_click(cx.listener(
                                        |view, _, _, cx| {
                                            if !view.busy {
                                                view.sync.confirming = true;
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                            }
                        }),
                ),
        )
    }
    pub(super) fn sync_panel(
        &self,
        repo: Arc<RepositoryView>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = self.workspace.theme.palette();
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .bg(rgb(palette.panel))
            .child(
                button("sync-status", self.workspace.locale.text("Sync status")).on_click(
                    cx.listener(move |view, _, _, cx| {
                        if !view.busy {
                            let repo = repo.clone();
                            view.sync.invalidate(false);
                            view.work(cx, move |runner| {
                                repo.sync_status(runner)
                                    .map(|status| Loaded::SyncStatus(Arc::new(status)))
                            });
                        }
                    }),
                ),
            )
            .child(
                button("sync-fetch", self.workspace.locale.text("Fetch origin"))
                    .on_click(cx.listener(|view, _, _, cx| view.run_sync(Action::Fetch, cx))),
            );
        if let Some(snapshot) = &self.sync.status {
            let status = snapshot.summary();
            let upstream = status
                .upstream
                .as_deref()
                .unwrap_or(self.workspace.locale.text("No upstream"));
            let branch = status
                .branch
                .as_deref()
                .unwrap_or(self.workspace.locale.text("Detached HEAD"));
            let ahead = status.ahead.map_or("—".into(), |n| n.to_string());
            let behind = status.behind.map_or("—".into(), |n| n.to_string());
            bar = bar.child(div().text_color(rgb(palette.muted)).child(format!(
                "{branch} · {upstream}  ↑{ahead} ↓{behind}{}",
                if status.dirty {
                    " · Local changes"
                } else if status.upstream_gone {
                    " · Upstream gone"
                } else {
                    ""
                },
            )));
            if let Some(upstream) = status
                .upstream
                .as_deref()
                .filter(|name| name.starts_with("origin/"))
            {
                if !status.dirty && !status.upstream_gone {
                    bar = bar.child(
                        button("sync-pull", self.workspace.locale.text("Pull (FF only)")).on_click(
                            cx.listener(|view, _, _, cx| view.run_sync(Action::Pull, cx)),
                        ),
                    );
                }
                if !status.upstream_gone {
                    bar = bar.child(
                        button(
                            "sync-push",
                            format!("{} {upstream}", self.workspace.locale.text("Push to")),
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.run_sync(Action::Push, cx))),
                    );
                }
            } else if let Some(branch) = status
                .branch
                .as_deref()
                .filter(|_| status.upstream.is_none() && status.tip.is_some())
            {
                bar = bar.child(
                    button(
                        "sync-publish",
                        format!("{} origin/{branch}", self.workspace.locale.text("Publish")),
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.run_sync(Action::Publish, cx))),
                );
            }
        }
        if self.sync.receipt.is_some()
            && self
                .sync
                .status
                .as_ref()
                .is_some_and(|status| status.summary().branch.is_some())
        {
            bar = bar.child(
                button(
                    "cleanup-preview",
                    self.workspace.locale.text("Preview local cleanup"),
                )
                .on_click(cx.listener(|view, _, _, cx| view.preview_cleanup(cx))),
            );
        }
        div()
            .child(bar.when(self.sync.receipt.is_some(), |bar| {
                bar.child(
                    div()
                        .text_color(rgb(palette.accent))
                        .child(self.workspace.locale.text("Origin fetched")),
                )
            }))
            .children(self.cleanup_panel(cx))
    }
}
