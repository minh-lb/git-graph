use git_graph::{desktop::BranchEdit, git::branches::BranchTarget};
use gpui::{Context, Entity, IntoElement, Window, div, prelude::*, rgb};
use gpui_base::input::{Input, InputState};

use super::{Desktop, Loaded, button};

pub(super) enum BranchForm {
    Create {
        commit: String,
        target: BranchTarget,
        input: Entity<InputState>,
    },
    Manage {
        index: usize,
        input: Entity<InputState>,
        confirm: Option<Change>,
    },
}

#[derive(Clone)]
pub(super) enum Change {
    Rename(String),
    Delete,
}

impl Desktop {
    pub(super) fn create_branch_form(
        &mut self,
        commit: String,
        target: BranchTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(self.workspace.locale.text("New branch name"))
            });
            self.branch_form = Some(BranchForm::Create {
                commit,
                target,
                input,
            });
            cx.notify();
        }
    }

    pub(super) fn manage_branch_form(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(self.workspace.locale.text("New branch name"))
            });
            self.branch_form = Some(BranchForm::Manage {
                index,
                input,
                confirm: None,
            });
            cx.notify();
        }
    }

    fn change_branch(&mut self, requested: Option<Change>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(repo) = self.repository.clone() else {
            return;
        };
        let Some(form) = self.branch_form.take() else {
            return;
        };
        self.sync.invalidate(false);
        self.working = None;
        self.working_patch = None;
        self.selected = None;
        self.patch = None;
        self.comparison = Default::default();
        let choice = match form {
            BranchForm::Create {
                commit,
                target,
                input,
            } => {
                let name = input.read(cx).value().to_string();
                self.work(cx, move |runner| {
                    repo.edit_branch(
                        runner,
                        BranchEdit::Create {
                            target,
                            name: &name,
                            commit: &commit,
                        },
                    )
                    .map(|history| Loaded::BranchChanged(Box::new(history)))
                });
                return;
            }
            BranchForm::Manage { index, confirm, .. } => (index, confirm.or(requested)),
        };
        let (index, Some(change)) = choice else {
            return;
        };
        self.work(cx, move |runner| {
            let request = match &change {
                Change::Rename(name) => BranchEdit::Rename {
                    index,
                    name,
                    confirmed: true,
                },
                Change::Delete => BranchEdit::Delete {
                    index,
                    confirmed: true,
                },
            };
            repo.edit_branch(runner, request)
                .map(|history| Loaded::BranchChanged(Box::new(history)))
        });
    }

    pub(super) fn branch_panel(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let palette = self.workspace.theme.palette();
        let form = self.branch_form.as_ref()?;
        let panel = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .bg(rgb(palette.panel))
            .child(
                button("branch-form-cancel", self.workspace.locale.text("Cancel")).on_click(
                    cx.listener(|view, _, _, cx| {
                        if !view.busy {
                            view.branch_form = None;
                            cx.notify();
                        }
                    }),
                ),
            );
        Some(match form {
            BranchForm::Create {
                commit,
                target,
                input,
            } => panel
                .child(div().text_color(rgb(palette.accent)).child(format!(
                    "Create {} branch at {}",
                    if *target == BranchTarget::Origin {
                        "origin"
                    } else {
                        "local"
                    },
                    commit.get(..8).unwrap_or(commit),
                )))
                .child(div().w(gpui::px(220.0)).child(Input::new(input)))
                .child(
                    button(
                        "create-branch-confirm",
                        self.workspace.locale.text("Create branch"),
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.change_branch(None, cx))),
                ),
            BranchForm::Manage {
                index,
                input,
                confirm,
            } => {
                let repo = self.repository.as_ref()?;
                let branch = repo.view.refs.get(*index)?;
                let origin = branch.kind == "remote";
                let scope = if origin { "origin" } else { "local" };
                let name = &branch.name;
                if let Some(action) = confirm {
                    let label = match action {
                        Change::Rename(next) => format!("Rename {name} to origin/{next}?"),
                        Change::Delete => format!("Delete {scope} branch {name}?"),
                    };
                    panel
                        .child(div().text_color(rgb(palette.accent)).child(label))
                        .child(
                            button(
                                "branch-change-confirm",
                                self.workspace.locale.text("Confirm branch change"),
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.change_branch(None, cx))),
                        )
                } else {
                    panel
                        .child(format!("Manage {scope} branch · {name}"))
                        .child(div().w(gpui::px(220.0)).child(Input::new(input)))
                        .child(
                            button("branch-rename", self.workspace.locale.text("Rename")).on_click(
                                cx.listener(move |view, _, _, cx| {
                                    if view.busy {
                                        return;
                                    }
                                    if let Some(BranchForm::Manage { input, confirm, .. }) =
                                        &mut view.branch_form
                                    {
                                        let name = input.read(cx).value().to_string();
                                        if origin {
                                            *confirm = Some(Change::Rename(name));
                                            cx.notify();
                                        } else {
                                            view.change_branch(Some(Change::Rename(name)), cx);
                                        }
                                    }
                                }),
                            ),
                        )
                        .child(
                            button("branch-delete", self.workspace.locale.text("Delete…"))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    if !view.busy
                                        && let Some(BranchForm::Manage { confirm, .. }) =
                                            &mut view.branch_form
                                    {
                                        *confirm = Some(Change::Delete);
                                        cx.notify();
                                    }
                                })),
                        )
                }
            }
        })
    }
}
