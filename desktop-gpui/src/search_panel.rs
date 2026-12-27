use super::{CompareMode, Desktop, Loaded, button, search};
use gpui::{Context, Div, Entity, Subscription, Window, div, prelude::*, px, rgb};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use std::{collections::HashMap, sync::Arc};

pub struct SearchPanel {
    input: Entity<InputState>,
    _observer: Subscription,
    pub hits: Vec<usize>,
    empty: bool,
}

impl Desktop {
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.repository.is_none()
            || self.showing_recents
            || self.branch_form.is_some()
            || matches!(self.comparison, CompareMode::Results(_))
        {
            return;
        }
        let locale = self.workspace.locale;
        let panel = self.search.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(locale.text("Subject, hash, author or ref"))
            });
            let observer = cx.subscribe(&input, |view, _, event, cx| match event {
                InputEvent::Change => {
                    view.refresh_search(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { shift, .. } => view.seek_search(*shift, cx),
                _ => (),
            });
            SearchPanel {
                input,
                _observer: observer,
                hits: Vec::new(),
                empty: true,
            }
        });
        panel.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub fn refresh_search(&mut self, cx: &Context<Self>) {
        let (Some(panel), Some(repo)) = (&mut self.search, &self.repository) else {
            return;
        };
        panel.hits.clear();
        let query = search::normalize(panel.input.read(cx).value().as_ref());
        panel.empty = query.is_empty();
        if panel.empty {
            return;
        }
        let mut labels: HashMap<&str, Vec<&str>> = HashMap::new();
        for reference in &repo.view.refs {
            labels
                .entry(&reference.target)
                .or_default()
                .push(&reference.name);
        }
        panel.hits.extend(
            repo.view
                .rows
                .iter()
                .enumerate()
                .filter_map(|(row, entry)| {
                    let commit = entry.commit.and_then(|i| repo.view.commits.get(i))?;
                    let fields = [
                        commit.id.as_str(),
                        commit.subject.as_str(),
                        commit.author.as_str(),
                        commit.email.as_str(),
                    ];
                    let refs = labels
                        .get(commit.id.as_str())
                        .into_iter()
                        .flatten()
                        .copied();
                    search::contains(fields.into_iter().chain(refs), &query).then_some(row)
                }),
        );
    }

    fn seek_search(&mut self, reverse: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(panel), Some(repo)) = (&self.search, self.repository.clone()) else {
            return;
        };
        let current = self.selected.as_ref().and_then(|(id, _)| {
            repo.view.rows.iter().position(|row| {
                row.commit
                    .and_then(|index| repo.view.commits.get(index))
                    .is_some_and(|commit| &commit.id == id)
            })
        });
        if let Some(index) = search::next_match(&panel.hits, current, reverse) {
            let commit = &repo.view.commits[repo.view.rows[index].commit.expect("commit hit")];
            let id = commit.id.clone();
            if let Some(state) = &self.history_scroll {
                // GPUI drops offscreen height hints on initial layout and width changes.
                // Anchor by row so distant hits and their expanded details can be laid out.
                state.scroll_to(gpui::ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
            }
            self.load_commit(repo, id, cx);
        }
    }

    pub fn load_commit(
        &mut self,
        repo: Arc<git_graph::desktop::RepositoryView>,
        id: String,
        cx: &mut Context<Self>,
    ) {
        self.work(cx, move |runner| {
            repo.detail(runner, &id)
                .map(|detail| Loaded::Commit(id, detail))
        });
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        if let Some(focus) = &self.root_focus {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    pub fn search_panel(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let panel = self.search.as_ref()?;
        let palette = self.workspace.theme.palette();
        let allow_seek = !panel.hits.is_empty() && !self.busy;
        Some(
            div()
                .id("commit-search")
                .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        view.close_search(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .flex()
                .items_center()
                .gap_2()
                .p_2()
                .bg(rgb(palette.panel))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(340.0))
                        .child(Input::new(&panel.input)),
                )
                .child(div().text_color(rgb(palette.muted)).child(if panel.empty {
                    self.workspace.locale.text("Loaded commits").to_string()
                } else {
                    match panel.hits.len() {
                        0 => self
                            .workspace
                            .locale
                            .text("No matches in loaded commits")
                            .to_string(),
                        1 => self.workspace.locale.text("1 match").to_string(),
                        count if self.workspace.locale == super::Locale::Vietnamese => {
                            format!("{count} kết quả")
                        }
                        count => format!("{count} matches"),
                    }
                }))
                .child(
                    button("previous-hit", "↑")
                        .aria_label(self.workspace.locale.text("Previous match"))
                        .when(!allow_seek, |button| button.opacity(0.45))
                        .on_click(cx.listener(|view, _, _, cx| view.seek_search(true, cx))),
                )
                .child(
                    button("next-hit", "↓")
                        .aria_label(self.workspace.locale.text("Next match"))
                        .when(!allow_seek, |button| button.opacity(0.45))
                        .on_click(cx.listener(|view, _, _, cx| view.seek_search(false, cx))),
                )
                .child(
                    button("close-search", "×")
                        .aria_label(self.workspace.locale.text("Close commit search"))
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.close_search(window, cx);
                        })),
                ),
        )
    }
}
