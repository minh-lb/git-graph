mod app_state;
mod branches;
mod diff_panel;
mod diff_rows;
mod drafts;
mod history_layout;
mod launch;
mod recents;
mod ref_search;
mod search;
mod search_panel;
mod sidebar_resize;
mod sync;
mod workspace;

use git_graph::{
    desktop::{
        CleanupOutcome, CleanupPreview, CommitOutcome, RepositoryView, SyncOutcome, SyncSnapshot,
    },
    explorer::{Comparison, Detail, Patch},
    git::{
        process::GitRunner,
        working::{Side, WorkingDiff, WorkingTree},
    },
};
use gpui::{
    App, Bounds, Context, Div, Entity, PathPromptOptions, Window, WindowBounds, WindowOptions,
    canvas, div, fill, point, prelude::*, px, rgb, size,
};
use gpui_kit::component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::{InputEvent, Textarea, TextareaState},
    switch::Switch,
    tag::Tag,
    theme::{Theme as KitTheme, ThemeMode},
};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use workspace::{Locale, RefGroup, Theme};

enum Loaded {
    Repository(Arc<RepositoryView>),
    OpenedRepository(
        Arc<RepositoryView>,
        workspace::HistoryPosition,
        Option<(String, Detail)>,
    ),
    Commit(String, Detail),
    Patch(String, Patch),
    Working(Arc<WorkingTree>),
    WorkingApplied(Result<WorkingTree, git_graph::error::Error>),
    WorkingPatch(WorkingPreview),
    ConflictEditorOpened,
    Compared(Arc<BranchComparison>),
    Committed(Box<CommitOutcome>),
    SyncStatus(Arc<SyncSnapshot>),
    Synchronized(Box<SyncOutcome>, &'static str),
    CleanupPreview(CleanupPreview),
    CleanupApplied(Box<CleanupOutcome>),
    BranchChanged(Box<Result<RepositoryView, git_graph::error::Error>>),
}

struct WorkingPreview {
    id: usize,
    side: Side,
    path: String,
    diff: WorkingDiff,
    rows: diff_rows::DiffRows,
    selectable: BTreeSet<usize>,
    selected: BTreeSet<usize>,
}

#[derive(Default)]
enum CompareMode {
    #[default]
    Off,
    PickBase,
    PickTarget(usize),
    Results(Arc<BranchComparison>),
}

struct BranchComparison {
    base: String,
    target: String,
    data: Comparison,
}

#[derive(Default)]
struct Desktop {
    repository: Option<Arc<RepositoryView>>,
    sync: sync::SyncPanel,
    selected: Option<(String, Detail)>,
    patch: Option<(String, Patch, diff_rows::DiffRows)>,
    diff_focus: Option<gpui::FocusHandle>,
    root_focus: Option<gpui::FocusHandle>,
    splitter_focus: Option<gpui::FocusHandle>,
    sidebar_drag: Option<sidebar_resize::SidebarDrag>,
    history_scroll: Option<gpui::ListState>,
    history_focus: Option<gpui::FocusHandle>,
    pending_position: Option<workspace::HistoryPosition>,
    _save_on_quit: Option<gpui::Subscription>,
    history_horizontal: gpui::ScrollHandle,
    history_detail_row: Option<usize>,
    reveal_selection: bool,
    search: Option<search_panel::SearchPanel>,
    ref_search: Option<branches::RefSearch>,
    working: Option<Arc<WorkingTree>>,
    working_patch: Option<WorkingPreview>,
    comparison: CompareMode,
    branch_form: Option<branches::BranchForm>,
    commit_message: Option<Entity<TextareaState>>,
    notice: Option<String>,
    commit_observer: Option<gpui::Subscription>,
    draft_warning: Option<String>,
    ignore_saved_message: bool,
    busy: bool,
    error: Option<String>,
    window_title: String,
    workspace: workspace::Workspace,
    workspace_file: Option<std::path::PathBuf>,
    workspace_notice: Option<String>,
    showing_recents: bool,
    language_menu: bool,
}

impl Desktop {
    fn apply_input_theme(&self, cx: &mut App) {
        let mode = match self.workspace.theme {
            Theme::Dark => ThemeMode::Dark,
            Theme::Light => ThemeMode::Light,
        };
        KitTheme::change(mode, None, cx);
    }

    fn finish(&mut self, result: Result<Loaded, String>, cx: &mut Context<Self>) {
        self.busy = false;
        let previous_repository = self.repository.clone();
        let (result, restored) = match result {
            Ok(Loaded::OpenedRepository(repo, position, detail)) => {
                (Ok(Loaded::Repository(repo)), Some((position, detail)))
            }
            result => (result, None),
        };
        match result {
            Ok(Loaded::Repository(repository)) => {
                let changed_repository = self.repository.as_ref().is_none_or(|previous| {
                    previous.path() != repository.path()
                        || previous.draft_key() != repository.draft_key()
                });
                self.sync.invalidate(changed_repository);
                if changed_repository {
                    self.sidebar_drag = None;
                    self.workspace
                        .restore_sidebar(repository.path(), repository.draft_key());
                }
                if changed_repository || restored.is_some() {
                    self.history_scroll = None;
                    self.history_horizontal = gpui::ScrollHandle::new();
                    self.history_detail_row = None;
                    self.reveal_selection = false;
                    self.pending_position = None;
                    self.search = None;
                    self.ref_search = None;
                    self.commit_message = None;
                    self.commit_observer = None;
                    self.draft_warning = None;
                    self.ignore_saved_message = false;
                }
                self.branch_form = None;
                self.showing_recents = false;
                self.repository = Some(repository);
                self.comparison = CompareMode::Off;
                self.working = None;
                self.working_patch = None;
                if let Some((position, detail)) = restored {
                    self.pending_position = Some(position);
                    self.selected = detail;
                } else {
                    self.selected = None;
                }
                self.patch = None;
            }
            Ok(Loaded::OpenedRepository(..)) => unreachable!("opening normalized above"),
            Ok(Loaded::Commit(id, detail)) => {
                self.reveal_selection = true;
                self.selected = Some((id, detail));
                self.patch = None;
            }
            Ok(Loaded::Patch(path, patch)) => {
                let rows = diff_rows::DiffRows::new(&patch.text);
                self.patch = Some((path, patch, rows));
            }
            Ok(Loaded::Working(tree)) => {
                self.working = Some(tree);
                self.working_patch = None;
            }
            Ok(Loaded::WorkingApplied(result)) => match result {
                Ok(tree) => self.working = Some(Arc::new(tree)),
                Err(error) => {
                    self.error = Some(format!("Index updated. Could not refresh: {error}"))
                }
            },
            Ok(Loaded::WorkingPatch(preview)) => self.working_patch = Some(preview),
            Ok(Loaded::ConflictEditorOpened) => {
                self.notice =
                    Some("Editor requested. Save and stage the resolution in Git, then refresh Working Changes.".into());
            }

            Ok(Loaded::Compared(comparison)) => {
                self.comparison = CompareMode::Results(comparison);
                self.patch = None;
            }
            Ok(Loaded::SyncStatus(status)) => self.set_sync_status(status),
            Ok(Loaded::Synchronized(outcome, success)) => self.sync_finished(*outcome, success),
            Ok(Loaded::CleanupPreview(preview)) => self.set_cleanup(preview),
            Ok(Loaded::CleanupApplied(outcome)) => self.cleanup_finished(*outcome),
            Ok(Loaded::BranchChanged(history)) => {
                self.ref_search = None;
                self.notice = Some("Branch updated.".into());
                match *history {
                    Ok(repo) => self.repository = Some(Arc::new(repo)),
                    Err(error) => {
                        self.error = Some(format!(
                            "Branch updated, but history could not refresh: {error}"
                        ))
                    }
                }
            }
            Ok(Loaded::Committed(outcome)) => {
                self.sync.invalidate(false);
                self.commit_message = None;
                self.commit_observer = None;
                self.draft_warning = None;
                if let (Some(store), Some(key)) = (
                    drafts::Drafts::open(),
                    self.repository.as_ref().and_then(|repo| repo.draft_key()),
                ) && let Err(error) = store.save(key, "")
                {
                    self.draft_warning = Some(format!(
                        "Commit succeeded; could not clear the saved message: {error}"
                    ));
                    self.ignore_saved_message = true;
                }
                self.selected = None;
                self.patch = None;
                self.comparison = CompareMode::Off;
                self.notice = Some(format!("Committed {}.", outcome.id));
                let mut refresh_errors = Vec::new();
                match outcome.history {
                    Ok(repo) => self.repository = Some(Arc::new(repo)),
                    Err(error) => refresh_errors.push(format!("History: {error}")),
                };
                match outcome.working {
                    Ok(tree) => self.working = Some(Arc::new(tree)),
                    Err(error) => refresh_errors.push(format!("Working Changes: {error}")),
                };
                if !refresh_errors.is_empty() {
                    self.error = Some(format!(
                        "Commit succeeded; refresh needed. {}",
                        refresh_errors.join(" · ")
                    ));
                }
            }
            Err(error) => self.error = Some(error),
        }
        if let Some(repo) = self.repository.clone()
            && !previous_repository
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old, &repo))
        {
            self.remember_repository(&repo);
            self.refresh_search(cx);
        }
        cx.notify();
    }

    fn work(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&GitRunner) -> Result<Loaded, git_graph::error::Error> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.branch_form = None;
        self.error = None;
        self.notice = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            GitRunner::resolve_desktop()
                .and_then(|runner| f(&runner))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| view.finish(result, cx));
        })
        .detach();
    }

    fn select_branch(&mut self, repo: Arc<RepositoryView>, index: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.comparison {
            CompareMode::Off => self.work(cx, move |runner| {
                repo.branch(runner, Some(index))
                    .map(|repo| Loaded::Repository(Arc::new(repo)))
            }),
            CompareMode::PickTarget(base) if base != index => self.work(cx, move |runner| {
                let data = repo.compare(runner, base, index)?;
                Ok(Loaded::Compared(Arc::new(BranchComparison {
                    base: repo.view.refs[base].name.clone(),
                    target: repo.view.refs[index].name.clone(),
                    data,
                })))
            }),
            CompareMode::PickTarget(_) => {}
            CompareMode::PickBase | CompareMode::Results(_) => {
                self.comparison = CompareMode::PickTarget(index);
                self.patch = None;
                cx.notify();
            }
        }
    }

    fn comparison_panel(
        &self,
        repo: Arc<RepositoryView>,
        comparison: Arc<BranchComparison>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = self.workspace.theme.palette();
        let data = &comparison.data;
        let mut summary = div()
            .id("comparison-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .child(
                div()
                    .text_color(rgb(palette.accent))
                    .child(format!("{} → {}", comparison.base, comparison.target)),
            )
            .child(format!("Merge base · {}", data.merge_base));
        for (name, commits, more) in [
            (&comparison.base, &data.base_only, data.base_truncated),
            (
                &comparison.target,
                &data.compare_only,
                data.compare_truncated,
            ),
        ] {
            summary = summary
                .child(div().mt_2().child(format!(
                    "{} {name} ({})",
                    self.workspace.locale.text("Only in"),
                    commits.len()
                )))
                .when(commits.is_empty(), |pane| {
                    pane.child(self.workspace.locale.text("No unique commits"))
                })
                .children(
                    commits
                        .iter()
                        .map(|commit| div().px_2().truncate().child(commit.subject.clone())),
                )
                .when(more, |pane| {
                    pane.child(self.workspace.locale.text("Commit list truncated"))
                });
        }
        summary = summary
            .child(
                div()
                    .mt_2()
                    .child(self.workspace.locale.text("Changed files since merge base")),
            )
            .when(data.files.is_empty(), |pane| {
                pane.child(self.workspace.locale.text("No changed files"))
            });
        for (index, file) in data.files.iter().enumerate() {
            let (comparison, repo, path) = (comparison.clone(), repo.clone(), file.path.clone());
            summary = summary.child(
                button(("compare-file", index), format!("{}  {path}", file.status)).on_click(
                    cx.listener(move |view, _, _, cx| {
                        let (comparison, repo, path) =
                            (comparison.clone(), repo.clone(), path.clone());
                        view.work(cx, move |runner| {
                            repo.compare_patch(runner, &comparison.data, index)
                                .map(|patch| Loaded::Patch(path, patch))
                        });
                    }),
                ),
            );
        }
        summary.when(data.files_truncated, |pane| {
            pane.child(self.workspace.locale.text("File list truncated"))
        })
    }

    fn load_working(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(repo) = self.repository.clone() {
            self.working = None;
            self.working_patch = None;
            self.work(cx, move |runner| {
                repo.working(runner)
                    .map(|tree| Loaded::Working(Arc::new(tree)))
            });
        }
    }

    fn open_conflict_editor(&mut self, cx: &mut Context<Self>) {
        let (Some(tree), Some(preview)) = (self.working.clone(), &self.working_patch) else {
            return;
        };
        if preview.side == Side::Conflict {
            let entry = preview.id;
            self.work(cx, move |runner| {
                tree.open_conflict_editor(runner, entry)?;
                Ok(Loaded::ConflictEditorOpened)
            });
        }
    }

    fn apply_working(&mut self, partial: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(repo), Some(tree), Some(preview)) = (
            self.repository.clone(),
            self.working.clone(),
            self.working_patch.take(),
        ) else {
            return;
        };
        self.working = None;
        self.work(cx, move |runner| {
            let selected = partial.then(|| preview.selected.into_iter().collect::<Vec<_>>());
            match preview.side {
                Side::Staged => {
                    tree.unstage(
                        runner,
                        preview.id,
                        &preview.diff.version,
                        selected.as_deref(),
                    )?;
                }
                Side::Unstaged | Side::Untracked => {
                    tree.stage(
                        runner,
                        preview.id,
                        &preview.diff.version,
                        selected.as_deref(),
                    )?;
                }
                Side::Conflict => {
                    return Err(git_graph::error::Error::CorruptData(
                        "Resolve the conflict before staging.",
                    ));
                }
            };
            Ok(Loaded::WorkingApplied(repo.working(runner)))
        });
    }

    fn commit_staged(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(repo), Some(tree), Some(input)) = (
            self.repository.clone(),
            self.working.clone(),
            self.commit_message.as_ref(),
        ) else {
            return;
        };
        let message = input.read(cx).value().to_string();
        if !tree.view().can_commit || message.trim().is_empty() || message.len() > 64 * 1024 {
            return;
        }
        self.working = None;
        self.working_patch = None;
        self.work(cx, move |runner| {
            repo.commit_staged(runner, &tree, &message)
                .map(|outcome| Loaded::Committed(Box::new(outcome)))
        });
    }

    fn working_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.workspace.theme.palette();
        let status = div().flex().items_center().gap_2().child(
            button("working", self.workspace.locale.text("Working Changes"))
                .on_click(cx.listener(|view, _, _, cx| view.load_working(cx))),
        );
        let Some(tree) = self.working.clone() else {
            return status;
        };
        let mut entries = div()
            .id("working-files")
            .max_h(px(150.0))
            .overflow_y_scroll()
            .when(tree.view().entries.is_empty(), |list| {
                list.child(self.workspace.locale.text("No working changes"))
            });
        for entry in &tree.view().entries {
            let (id, path, side, tree) = (entry.id, entry.path.clone(), entry.side, tree.clone());
            let group = match side {
                Side::Staged => "Staged",
                Side::Unstaged => "Unstaged",
                Side::Untracked => "Untracked",
                Side::Conflict => "Conflict",
            };
            entries = entries.child(
                button(
                    ("work-file", id),
                    format!(
                        "{} · {}  {path}",
                        self.workspace.locale.text(group),
                        entry.status
                    ),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.busy {
                        return;
                    }
                    view.working_patch = None;
                    let (tree, path) = (tree.clone(), path.clone());
                    view.work(cx, move |runner| {
                        tree.diff(runner, id).map(|diff| {
                            Loaded::WorkingPatch(WorkingPreview {
                                id,
                                side,
                                path,
                                rows: diff_rows::DiffRows::new(&diff.text),
                                selectable: diff.selectable_lines().collect(),
                                selected: BTreeSet::new(),
                                diff,
                            })
                        })
                    });
                })),
            );
        }
        let mut panel = div()
            .flex()
            .flex_col()
            .bg(rgb(palette.panel))
            .p_2()
            .child(status.child(
                button("working-close", self.workspace.locale.text("Close")).on_click(cx.listener(
                    |view, _, _, cx| {
                        if !view.busy {
                            view.working = None;
                            view.working_patch = None;
                            cx.notify();
                        }
                    },
                )),
            ))
            .child(entries);
        let conflicts = tree
            .view()
            .entries
            .iter()
            .filter(|entry| entry.side == Side::Conflict)
            .count();
        if conflicts > 0 {
            let count = if conflicts == 1 {
                "1 unresolved conflict".to_owned()
            } else {
                format!("{conflicts} unresolved conflicts")
            };
            panel = panel.child(div().text_color(rgb(palette.danger)).child(count));
        } else if let Some(operation) = tree.view().operation {
            panel = panel.child(div().text_color(rgb(palette.muted)).child(format!(
                "Git {operation} is in progress. Continue it using Git."
            )));
        }
        if self.commit_message.is_none() {
            let storage = drafts::Drafts::open().zip(
                self.repository
                    .as_ref()
                    .and_then(|repo| repo.draft_key())
                    .map(str::to_owned),
            );
            let mut saved = String::new();
            if !self.ignore_saved_message {
                match &storage {
                    Some((store, key)) => match store.load(key) {
                        Ok(draft) => saved = draft,
                        Err(error) => {
                            self.draft_warning =
                                Some(format!("Could not load the saved message: {error}"))
                        }
                    },
                    None => {
                        self.draft_warning =
                            Some("This checkout cannot save commit messages on this device.".into())
                    }
                }
            }
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(self.workspace.locale.text("Commit message"))
                    .default_value(saved)
            });
            self.commit_observer = Some(cx.subscribe(&input, move |view, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some((store, key)) = &storage {
                        let text = input.read(cx).value();
                        view.draft_warning = store
                            .save(key, &text)
                            .err()
                            .map(|error| format!("Could not save the current message: {error}"));
                        if view.draft_warning.is_none() {
                            view.ignore_saved_message = false;
                        }
                    }
                    cx.notify();
                }
            }));
            self.commit_message = Some(input);
        }
        let input = self
            .commit_message
            .as_ref()
            .expect("commit message input initialized");
        let message = input.read(cx).value();
        let enabled = tree.view().can_commit
            && !message.trim().is_empty()
            && message.len() <= 64 * 1024
            && !self.busy;
        panel = panel
            .child(
                div()
                    .mt_2()
                    .h(px(62.0))
                    .w_full()
                    .bg(rgb(palette.background))
                    .p_1()
                    .child(Textarea::new(input)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(if enabled {
                        button(
                            "commit-staged",
                            self.workspace.locale.text("Commit staged changes"),
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.commit_staged(cx)))
                    } else {
                        div()
                            .id("commit-disabled")
                            .text_color(rgb(palette.muted))
                            .px_2()
                            .py_1()
                            .child(self.workspace.locale.text("Commit staged changes"))
                    })
                    .when(message.len() > 64 * 1024, |row| {
                        row.child(
                            self.workspace
                                .locale
                                .text("Commit message must be at most 64 KiB."),
                        )
                    }),
            );
        if let Some(warning) = &self.draft_warning {
            panel = panel.child(div().text_color(rgb(palette.muted)).child(warning.clone()));
        }
        panel
    }

    fn load_repository_path(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.open_repo_with_preferences(path, cx);
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let locale = self.workspace.locale;
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(locale.text("Open a Git repository").into()),
        });
        cx.spawn(async move |this, cx| {
            let chosen = response.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match chosen {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            view.load_repository_path(path, cx);
                        }
                    }
                    Ok(Ok(None)) => (),
                    Ok(Err(error)) => view.error = Some(error.to_string()),
                    Err(_) => view.error = Some("Could not open the repository picker.".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn toolbar_button(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>) -> Button {
    Button::new(id).ghost().small().compact().label(label)
}

fn button(
    id: impl Into<gpui::ElementId>,
    text: impl Into<gpui::SharedString>,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.opacity(0.8))
        .child(text.into())
}

struct TooltipLabel(&'static str, workspace::Palette);

impl Render for TooltipLabel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(self.1.panel))
            .text_color(rgb(self.1.foreground))
            .child(self.0)
    }
}

fn graph(cells: Vec<u8>, width: f32, lanes: [u32; 6]) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let middle = bounds.origin.y + bounds.size.height / 2.0;
            for (lane, bits) in cells.into_iter().enumerate() {
                if bits == 0 {
                    continue;
                }
                let x = bounds.origin.x + px(8.0 + lane as f32 * 14.0);
                let color = rgb(lanes[lane % lanes.len()]);
                if let Some((dx, dy)) = history_layout::rounded_turn(bits) {
                    // Align with the center of the neighboring 2 px stroke.
                    let center = point(x + px(1.), middle + px(1.));
                    let radius = px(4.);
                    let horizontal = f32::from(dx);
                    let vertical = f32::from(dy);
                    let mut path = gpui::PathBuilder::stroke(px(2.));
                    path.move_to(point(
                        center.x,
                        if dy < 0 {
                            bounds.origin.y
                        } else {
                            bounds.origin.y + bounds.size.height
                        },
                    ));
                    path.line_to(point(center.x, center.y + radius * vertical));
                    path.curve_to(point(center.x + radius * horizontal, center.y), center);
                    path.line_to(point(center.x + px(7.) * horizontal, center.y));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                    continue;
                }
                let mut line = |x, y, w, h| {
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(x, y),
                            size: size(w, h),
                        },
                        color,
                    ));
                };
                let half = bounds.size.height / 2.0;
                if bits & 1 != 0 {
                    line(x, bounds.origin.y, px(2.0), half);
                }
                if bits & 2 != 0 {
                    line(x, middle, px(2.0), half);
                }
                let crossing = bits & 64 != 0;
                if bits & 4 != 0 {
                    line(
                        x - px(7.0),
                        middle,
                        px(if crossing { 4.0 } else { 7.0 }),
                        px(2.0),
                    );
                }
                if bits & 8 != 0 {
                    line(
                        x + px(if crossing { 4.0 } else { 0.0 }),
                        middle,
                        px(if crossing { 3.0 } else { 7.0 }),
                        px(2.0),
                    );
                }
                if bits & 48 != 0 {
                    line(x - px(2.0), middle - px(2.0), px(6.0), px(6.0));
                }
            }
        },
    )
    .w(px(width))
    .h(px(28.0))
    .flex_none()
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.workspace.theme.palette();
        let light = self.workspace.theme == Theme::Light;
        let theme_hint = self.workspace.locale.text(if light {
            "Switch to dark mode"
        } else {
            "Switch to light mode"
        });
        let sidebar_hint = self
            .workspace
            .locale
            .text(if self.workspace.sidebar.visible {
                "Hide branch sidebar"
            } else {
                "Show branch sidebar"
            });
        let title = launch::title(self.repository.as_ref().map(|repo| repo.path()));
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
        if self.patch.is_some() || self.working_patch.is_some() {
            return self.diff_panel(window, cx);
        }
        let restore_root_focus = self.diff_focus.take().is_some();
        let root_focus = self.root_focus.get_or_insert_with(|| {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            handle
        });
        if restore_root_focus {
            root_focus.focus(window, cx);
        }
        let mut layout = div()
            .track_focus(root_focus)
            .on_mouse_move(cx.listener(Desktop::drag_sidebar))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Desktop::finish_sidebar_drag),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(Desktop::finish_sidebar_drag),
            )
            .size_full()
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "f"
                    && !key.modifiers.alt
                    && (key.modifiers.control
                        || (cfg!(target_os = "macos") && key.modifiers.platform))
                {
                    view.open_search(window, cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .bg(rgb(palette.background))
            .text_color(rgb(palette.foreground))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .bg(rgb(palette.panel))
                    .child(div().text_color(rgb(palette.accent)).child("Git Graph"))
                    .child(
                        button("theme-switch", if light { "☾" } else { "☀" })
                            .role(gpui::Role::Switch)
                            .aria_label(self.workspace.locale.text("Light mode"))
                            .aria_toggled(if light {
                                gpui::Toggled::True
                            } else {
                                gpui::Toggled::False
                            })
                            .tooltip(move |_, cx| {
                                cx.new(|_| TooltipLabel(theme_hint, palette)).into()
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.workspace.theme = view.workspace.theme.toggle();
                                view.apply_input_theme(cx);
                                view.save_workspace();
                                cx.notify();
                            })),
                    )
                    .child(
                        button("language", self.workspace.locale.flag())
                            .aria_label(self.workspace.locale.text("Language"))
                            .aria_expanded(self.language_menu)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.language_menu = !view.language_menu;
                                cx.notify();
                            })),
                    )
                    .when(self.repository.is_some() && !self.showing_recents, |bar| {
                        bar.child(
                            button(
                                "toggle-sidebar",
                                if self.workspace.sidebar.visible {
                                    "◧"
                                } else {
                                    "▣"
                                },
                            )
                            .aria_label(sidebar_hint)
                            .tooltip(move |_, cx| {
                                cx.new(|_| TooltipLabel(sidebar_hint, palette)).into()
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.sidebar_drag = None;
                                view.workspace.sidebar.visible = !view.workspace.sidebar.visible;
                                view.save_workspace();
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        toolbar_button("open", self.workspace.locale.text("Open Repository…"))
                            .on_click(cx.listener(|view, _, _, cx| view.open(cx))),
                    )
                    .when(self.repository.is_some(), |bar| {
                        bar.child(
                            toolbar_button(
                                "recent-repositories-toggle",
                                self.workspace.locale.text(if self.showing_recents {
                                    "Back to history"
                                } else {
                                    "Recent"
                                }),
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                if !view.busy {
                                    view.showing_recents = !view.showing_recents;
                                    cx.notify();
                                }
                            })),
                        )
                    })
                    .when(
                        self.repository.is_some()
                            && !self.showing_recents
                            && !matches!(self.comparison, CompareMode::Results(_)),
                        |bar| {
                            bar.child(
                                toolbar_button(
                                    "find-commits",
                                    self.workspace.locale.text("Find commits"),
                                )
                                .on_click(
                                    cx.listener(|view, _, window, cx| view.open_search(window, cx)),
                                ),
                            )
                        },
                    )
                    .child(self.workspace.locale.text(if self.busy {
                        "Loading…"
                    } else {
                        "Ready"
                    })),
            );
        if self.language_menu {
            layout = layout.child(
                div().flex().p_1().bg(rgb(palette.panel)).child(
                    div()
                        .id("language-menu")
                        .role(gpui::Role::Menu)
                        .flex()
                        .gap_2()
                        .children(Locale::ALL.into_iter().enumerate().map(|(index, locale)| {
                            let selected = locale == self.workspace.locale;
                            button(
                                ("language-choice", index),
                                format!(
                                    "{} {}{}",
                                    locale.flag(),
                                    locale.name(),
                                    if selected { " ✓" } else { "" }
                                ),
                            )
                            .role(gpui::Role::MenuItem)
                            .aria_selected(selected)
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.workspace.locale = locale;
                                    view.language_menu = false;
                                    view.save_workspace();
                                    cx.notify();
                                },
                            ))
                        })),
                ),
            );
        }
        if let Some(notice) = &self.notice {
            layout = layout.child(
                div()
                    .p_2()
                    .text_color(rgb(palette.accent))
                    .child(notice.clone()),
            );
        }
        if let Some(error) = &self.error {
            layout = layout.child(
                div()
                    .p_2()
                    .text_color(rgb(palette.danger))
                    .child(error.clone()),
            );
        }
        if self.showing_recents || self.repository.is_none() {
            return layout.child(self.recents_panel(cx));
        }
        let repo = self.repository.clone().expect("repository exists");
        layout = layout
            .child(self.sync_panel(repo.clone(), cx))
            .children(self.branch_panel(cx));
        let sidebar_width = self.sidebar_width(window);
        let mut sidebar = div()
            .id("branches")
            .w(px(f32::from(sidebar_width)))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .bg(rgb(palette.panel))
            .p_2()
            .child(
                div()
                    .text_color(rgb(palette.accent))
                    .child(format!("HEAD · {}", repo.view.head)),
            )
            .child(
                button("all", self.workspace.locale.text("All branches")).on_click(cx.listener({
                    let repo = repo.clone();
                    move |view, _, _, cx| {
                        let repo = repo.clone();
                        view.work(cx, move |runner| {
                            repo.branch(runner, None)
                                .map(|repo| Loaded::Repository(Arc::new(repo)))
                        });
                    }
                })),
            )
            .child(
                Switch::new("origin")
                    .small()
                    .label(self.workspace.locale.text("Include origin"))
                    .checked(repo.view.include_origin)
                    .disabled(self.busy)
                    .on_change(cx.listener({
                        let repo = repo.clone();
                        move |view, checked: &bool, _, cx| {
                            let repo = repo.clone();
                            let checked = *checked;
                            view.work(cx, move |runner| {
                                repo.origin(runner, checked)
                                    .map(|repo| Loaded::Repository(Arc::new(repo)))
                            });
                        }
                    })),
            );
        sidebar = sidebar.child(self.ref_search_control(cx));
        let ref_query = self.ref_query(cx);
        let filtering_refs = !ref_query.is_empty();
        let comparing = !matches!(self.comparison, CompareMode::Off);
        sidebar = sidebar.child(
            button(
                "compare-mode",
                self.workspace.locale.text(if comparing {
                    "Close comparison"
                } else {
                    "Compare branches"
                }),
            )
            .on_click(cx.listener(|view, _, _, cx| {
                if !view.busy {
                    view.comparison = if matches!(view.comparison, CompareMode::Off) {
                        CompareMode::PickBase
                    } else {
                        CompareMode::Off
                    };
                    view.patch = None;
                    view.error = None;
                    cx.notify();
                }
            })),
        );
        match self.comparison {
            CompareMode::PickBase => {
                sidebar = sidebar.child(
                    div()
                        .text_color(rgb(palette.accent))
                        .child(self.workspace.locale.text("Select the base branch")),
                )
            }
            CompareMode::PickTarget(index) => {
                sidebar = sidebar.child(
                    div()
                        .flex()
                        .flex_col()
                        .text_color(rgb(palette.accent))
                        .child(format!(
                            "{}: {}",
                            self.workspace.locale.text("Base"),
                            repo.view.refs[index].name
                        ))
                        .child(self.workspace.locale.text("Choose target")),
                );
            }
            _ => {}
        }
        for group in RefGroup::ALL {
            let items = repo
                .view
                .refs
                .iter()
                .enumerate()
                .filter(|(_, item)| item.kind == group.kind())
                .filter(|(_, item)| ref_search::matches(&item.name, &ref_query));
            let count = items.clone().count();
            let expanded = self.workspace.sidebar.is_open(group);
            if filtering_refs {
                if count == 0 {
                    continue;
                }
                sidebar = sidebar.child(div().px_2().text_color(rgb(palette.muted)).child(
                    format!("{} ({count})", self.workspace.locale.text(group.title())),
                ));
            } else {
                sidebar = sidebar.child(
                    button(
                        ("ref-group", group as usize),
                        format!(
                            "{} {} ({count})",
                            if expanded { "▾" } else { "▸" },
                            self.workspace.locale.text(group.title())
                        ),
                    )
                    .aria_expanded(expanded)
                    .aria_label(self.workspace.locale.text(group.title()))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.workspace.sidebar.toggle(group);
                        view.save_workspace();
                        cx.notify();
                    })),
                );
                if !expanded {
                    continue;
                }
            }
            for (index, reference) in items {
                if reference.kind == "tag" {
                    sidebar = sidebar.child(
                        div()
                            .px_2()
                            .text_color(rgb(palette.muted))
                            .child(format!("◇ {}", reference.name)),
                    );
                    continue;
                }
                let repo = repo.clone();
                sidebar = sidebar.child(
                    button(("ref", index), reference.name.clone())
                        .when(
                            if comparing { matches!(self.comparison, CompareMode::PickTarget(base) if base == index) } else { repo.selected_branch() == Some(index) },
                            |row| row.text_color(rgb(palette.accent)),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.select_branch(repo.clone(), index, cx);
                        })),
                );
            }
        }
        if filtering_refs
            && !repo
                .view
                .refs
                .iter()
                .any(|item| ref_search::matches(&item.name, &ref_query))
        {
            sidebar = sidebar.child(
                div()
                    .px_2()
                    .text_color(rgb(palette.muted))
                    .child(self.workspace.locale.text("No matching refs")),
            );
        }
        if let Some(index) = repo.selected_branch().filter(|&index| {
            repo.view
                .refs
                .get(index)
                .is_some_and(|reference| reference.kind == "remote")
        }) {
            sidebar = sidebar.child(
                button(
                    "manage-branch",
                    self.workspace.locale.text("Manage branch…"),
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.manage_branch_form(index, window, cx)
                })),
            );
        }
        sidebar = sidebar.child(
            button("reload", self.workspace.locale.text("Refresh history")).on_click(cx.listener(
                {
                    let repo = repo.clone();
                    move |view, _, _, cx| {
                        let repo = repo.clone();
                        view.work(cx, move |runner| {
                            repo.reload(runner)
                                .map(|repo| Loaded::Repository(Arc::new(repo)))
                        });
                    }
                },
            )),
        );
        if repo.view.can_load_older {
            sidebar = sidebar.child(
                button("older", self.workspace.locale.text("Load older commits")).on_click(
                    cx.listener({
                        let repo = repo.clone();
                        move |view, _, _, cx| {
                            let repo = repo.clone();
                            view.work(cx, move |runner| {
                                repo.older(runner)
                                    .map(|repo| Loaded::Repository(Arc::new(repo)))
                            });
                        }
                    }),
                ),
            );
        }
        let width = repo.view.lanes.max(1) as f32 * 14.0 + 8.0;
        let count = repo.view.rows.len();
        let state = self.history_scroll.get_or_insert_with(|| {
            gpui::ListState::new(count, gpui::ListAlignment::Top, px(64.0))
                .with_uniform_item_height(px(28.0))
        });
        if state.item_count() != count {
            let offset = state.logical_scroll_top();
            state.reset_with_uniform_height(count, px(28.0));
            state.scroll_to(offset);
        }
        if let Some(position) = self.pending_position.take() {
            if let Some(index) = position.top_commit.and_then(|id| {
                repo.view.rows.iter().position(|row| {
                    row.commit
                        .and_then(|index| repo.view.commits.get(index))
                        .is_some_and(|commit| commit.id == id)
                })
            }) {
                state.scroll_to(gpui::ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
            }
            self.history_horizontal
                .set_offset(point(px(position.horizontal.min(0) as f32), px(0.)));
        }
        let detail_row = self.selected.as_ref().and_then(|(id, _)| {
            repo.view.rows.iter().position(|row| {
                row.commit
                    .and_then(|index| repo.view.commits.get(index))
                    .is_some_and(|commit| &commit.id == id)
            })
        });
        for index in history_layout::changed_rows(self.history_detail_row, detail_row, count) {
            state.remeasure_items(index..index + 1);
        }
        self.history_detail_row = detail_row;
        if std::mem::take(&mut self.reveal_selection)
            && let Some(index) = detail_row
        {
            // The selected item grows only after GPUI measures the expanded
            // details. Reveal it once that new height is known, not while
            // the list still uses the old 28 px row hint.
            let state = state.clone();
            let selected = self.selected.as_ref().map(|(id, _)| id.clone());
            let repository = repo.clone();
            cx.on_next_frame(window, move |view, _, cx| {
                if view
                    .repository
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &repository))
                    && view.selected.as_ref().map(|(id, _)| id) == selected.as_ref()
                {
                    state.scroll_to_reveal_item(index);
                    cx.notify();
                }
            });
        }
        let history_width = (window.viewport_size().width
            - if self.workspace.sidebar.visible {
                px(f32::from(sidebar_width) + 6.)
            } else {
                px(0.)
            })
        .max(px(history_layout::history_min_width(width)));
        let history_focus = self
            .history_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let row_focus_handle = history_focus.clone();
        let mut labels = HashMap::<String, Vec<(String, &'static str)>>::new();
        for reference in &repo.view.refs {
            labels
                .entry(reference.target.clone())
                .or_default()
                .push((reference.name.clone(), reference.kind));
        }
        let graph_list = gpui::list(
            state.clone(),
            cx.processor(move |view, index: usize, _, cx| {
                let row = &repo.view.rows[index];
                let mut item = div()
                    .id(("row", index))
                    .w(history_width)
                    .h(px(28.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(graph(row.cells.clone(), width, palette.lanes));
                if let Some(commit) = row.commit.and_then(|i| repo.view.commits.get(i)) {
                    let active = detail_row == Some(index);
                    let id = commit.id.clone();
                    let load_from = repo.clone();
                    let refs = labels.get(&id);
                    let tags = refs.into_iter().flatten().take(3).map(|(name, kind)| {
                        let tag = match *kind {
                            "branch" => Tag::primary(),
                            "remote" => Tag::info(),
                            _ => Tag::secondary(),
                        };
                        tag.small()
                            .max_w(px(105.))
                            .child(div().truncate().child(name.clone()))
                    });
                    let subject = if commit.subject.is_empty() {
                        view.workspace.locale.text("(no subject)").to_owned()
                    } else {
                        commit.subject.clone()
                    };
                    let row_focus = row_focus_handle.clone();
                    item = item
                        .cursor_pointer()
                        .hover(|row| row.bg(rgb(palette.panel)))
                        .aria_expanded(active)
                        .when(active, |row| row.bg(rgb(palette.selection)))
                        .when(
                            !active
                                && view
                                    .search
                                    .as_ref()
                                    .is_some_and(|panel| panel.hits.binary_search(&index).is_ok()),
                            |row| row.text_color(rgb(palette.accent)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_1()
                                .overflow_hidden()
                                .when(refs.is_some_and(|refs| !refs.is_empty()), |message| {
                                    message.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .overflow_hidden()
                                            .max_w(gpui::relative(0.45))
                                            .children(tags)
                                            .when(
                                                refs.is_some_and(|refs| refs.len() > 3),
                                                |badges| {
                                                    badges.child(Tag::secondary().small().child(
                                                        format!("+{}", refs.unwrap().len() - 3),
                                                    ))
                                                },
                                            ),
                                    )
                                })
                                .child(div().flex_1().min_w_0().truncate().child(subject)),
                        )
                        .child(
                            div()
                                .w(px(110.0))
                                .flex_none()
                                .truncate()
                                .text_color(rgb(palette.muted))
                                .child(commit.author.clone()),
                        )
                        .child(
                            div()
                                .w(px(110.0))
                                .flex_none()
                                .whitespace_nowrap()
                                .truncate()
                                .text_color(rgb(palette.muted))
                                .child(commit.date.clone()),
                        )
                        .child(
                            div()
                                .w(px(92.))
                                .flex_none()
                                .text_sm()
                                .whitespace_nowrap()
                                .truncate()
                                .text_color(rgb(palette.muted))
                                .child(commit.id.chars().take(8).collect::<String>()),
                        )
                        .on_click(cx.listener(move |view, _, window, cx| {
                            row_focus.focus(window, cx);
                            if view.busy {
                                return;
                            }
                            if view
                                .selected
                                .as_ref()
                                .is_some_and(|(selected, _)| selected == &id)
                            {
                                view.selected = None;
                                view.patch = None;
                                cx.notify();
                            } else {
                                view.load_commit(load_from.clone(), id.clone(), cx);
                            }
                        }));
                    if let Some((id, detail)) = view.selected.as_ref().filter(|_| active) {
                        return div()
                            .w(history_width)
                            .flex()
                            .flex_col()
                            .child(item)
                            .child(view.commit_details_row(index, id, detail, &repo, cx))
                            .into_any_element();
                    }
                } else {
                    item = item.child(
                        div()
                            .text_color(rgb(palette.muted))
                            .child(row.limits.join(" · ")),
                    );
                }
                item.into_any_element()
            }),
        )
        .w(history_width)
        .flex_none()
        .h_full();
        let mut history = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .children(self.search_panel(cx))
            .child(self.working_panel(window, cx))
            .child(
                div()
                    .id("history-horizontal")
                    .track_focus(&history_focus)
                    .tab_index(0)
                    .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                        if view.keyboard_history(event.keystroke.key.as_str(), cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.history_horizontal)
                    .child(graph_list),
            );
        if let (CompareMode::Results(comparison), Some(repo)) = (&self.comparison, &self.repository)
        {
            history = div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(self.comparison_panel(repo.clone(), comparison.clone(), cx));
        }
        layout.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(self.workspace.sidebar.visible, |layout| {
                    layout
                        .child(sidebar)
                        .child(self.sidebar_splitter(sidebar_width, window, cx))
                })
                .child(history),
        )
    }
}

impl Desktop {
    fn keyboard_history(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.busy || !matches!(key, "up" | "down" | "home" | "end" | "enter" | "space") {
            return false;
        }
        let Some(repo) = self.repository.clone() else {
            return false;
        };
        if matches!(key, "enter" | "space") && self.selected.is_some() {
            self.selected = None;
            self.patch = None;
            cx.notify();
            return true;
        }
        let current = self.selected.as_ref().and_then(|(id, _)| {
            repo.view.rows.iter().position(|row| {
                row.commit.is_some_and(|i| {
                    repo.view
                        .commits
                        .get(i)
                        .is_some_and(|commit| &commit.id == id)
                })
            })
        });
        let rows: Vec<_> = repo
            .view
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| row.commit.map(|_| index))
            .collect();
        let key = if matches!(key, "enter" | "space") {
            "home"
        } else {
            key
        };
        if let Some(index) = history_layout::keyboard_row(&rows, current, key) {
            let id = repo.view.commits[repo.view.rows[index].commit.expect("commit row")]
                .id
                .clone();
            if let Some(state) = &self.history_scroll {
                state.scroll_to(gpui::ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
            }
            self.load_commit(repo, id, cx);
        }
        true
    }

    fn commit_details_row(
        &self,
        index: usize,
        id: &str,
        detail: &Detail,
        repo: &Arc<RepositoryView>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = self.workspace.theme.palette();
        let mut body = div()
            .id(("details", index))
            .w_full()
            .max_h(px(240.0))
            .overflow_y_scroll()
            .p_2()
            .bg(rgb(palette.panel));
        let commit = repo.view.commits.iter().find(|commit| commit.id == id);
        if let Some(commit) = commit {
            let copied_id = commit.id.clone();
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_color(rgb(palette.accent))
                                .child(commit.id.clone()),
                        )
                        .child(
                            toolbar_button(
                                "copy-commit",
                                self.workspace.locale.text("Copy commit hash"),
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copied_id.clone(),
                                    ))
                                },
                            )),
                        ),
                )
                .child(format!(
                    "{} · {} · {}",
                    commit.author, commit.email, commit.authored
                ));
        }
        // Keep the changed files and branch actions near the top of the
        // inline panel. Long messages, merge-parent lists and ref labels
        // remain available below, without burying the primary diff action.
        body = body.child(
            div().flex().gap_2().children(
                [
                    (
                        "new-local-branch",
                        "New local branch…",
                        git_graph::git::branches::BranchTarget::Local,
                    ),
                    (
                        "new-origin-branch",
                        "New origin branch…",
                        git_graph::git::branches::BranchTarget::Origin,
                    ),
                ]
                .into_iter()
                .map(|(element, label, target)| {
                    let id = id.to_owned();
                    button(element, self.workspace.locale.text(label)).on_click(cx.listener(
                        move |view, _, window, cx| {
                            view.create_branch_form(id.clone(), target, window, cx);
                        },
                    ))
                }),
            ),
        );
        if let Some(error) = &detail.files_error {
            body = body.child(error.clone());
        }
        if detail.files.is_empty() && detail.files_error.is_none() {
            body = body.child(self.workspace.locale.text("No changed files."));
        }
        for (index, file) in detail.files.iter().enumerate() {
            let display = file
                .old
                .as_ref()
                .map_or_else(|| file.path.clone(), |old| format!("{old} → {}", file.path));
            let (repo, id, path) = (repo.clone(), id.to_owned(), file.path.clone());
            body = body.child(
                button(("file", index), format!("{}  {}", file.status, display)).on_click(
                    cx.listener(move |view, _, _, cx| {
                        let (repo, id, path) = (repo.clone(), id.clone(), path.clone());
                        view.work(cx, move |runner| {
                            repo.patch(runner, &id, index)
                                .map(|patch| Loaded::Patch(path, patch))
                        });
                    }),
                ),
            );
        }
        if let Some(commit) = commit {
            let mut ancestry = if commit.parents.is_empty() {
                self.workspace.locale.text("Root commit").to_owned()
            } else {
                format!(
                    "{}: {}",
                    self.workspace.locale.text("Parents"),
                    commit
                        .parents
                        .iter()
                        .map(|id| id.chars().take(8).collect::<String>())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            if let Some(base) = &detail.base {
                ancestry.push_str(&format!(
                    " · {}: {}",
                    self.workspace.locale.text("Compared with parent"),
                    base.chars().take(8).collect::<String>()
                ));
            }
            body = body.child(
                div()
                    .text_sm()
                    .text_color(rgb(palette.muted))
                    .child(ancestry),
            );
            if commit.authored != commit.committed {
                body = body.child(div().text_sm().child(format!(
                    "{}: {}",
                    self.workspace.locale.text("Committed"),
                    commit.committed
                )));
            }
            let refs = repo
                .view
                .refs
                .iter()
                .filter(|reference| reference.target == id)
                .map(|reference| reference.name.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            if !refs.is_empty() {
                body = body.child(div().text_sm().text_color(rgb(palette.muted)).child(refs));
            }
        }
        if !detail.message.trim().is_empty()
            && commit.is_none_or(|commit| detail.message.trim() != commit.subject.trim())
        {
            body = body.child(detail.message.clone());
        }
        body
    }
}

fn main() {
    let path = launch::repository_arg(std::env::args_os().skip(1));
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(1200.), px(760.)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx: &mut Context<Desktop>| {
                        let mut desktop = Desktop::default();
                        desktop.load_workspace();
                        desktop._save_on_quit = Some(cx.on_app_quit(|view, _| {
                            view.save_history_position();
                            async {}
                        }));
                        let entity = cx.weak_entity();
                        window.on_window_should_close(cx, move |_, cx| {
                            let _ = entity.update(cx, |view, _| view.save_history_position());
                            true
                        });
                        desktop.apply_input_theme(cx);
                        if let Some(path) = path {
                            desktop.load_repository_path(path, cx);
                        }
                        desktop
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
