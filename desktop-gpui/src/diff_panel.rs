use super::{Desktop, Side, button, diff_rows::Row, workspace::Palette};
use gpui::{
    Context, Div, ListHorizontalSizingBehavior, Pixels, Window, div, prelude::*, px, rgb,
    uniform_list,
};

impl Desktop {
    pub(super) fn diff_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let palette = self.workspace.theme.palette();
        let focus = self.diff_focus.get_or_insert_with(|| {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            handle
        });
        let (path, binary, truncated, rows) = if let Some(preview) = &self.working_patch {
            (
                &preview.path,
                preview.diff.binary,
                preview.diff.truncated,
                &preview.rows,
            )
        } else {
            let (path, patch, rows) = self.patch.as_ref().expect("an open diff");
            (path, patch.binary, patch.truncated, rows)
        };
        let split = self.workspace.split_diff && !binary;
        let close = |view: &mut Self, cx: &mut Context<Self>| {
            view.patch = None;
            view.working_patch = None;
            cx.notify();
        };
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .bg(rgb(palette.panel))
            .child(div().flex_1().min_w_0().truncate().child(path.clone()))
            .when(!binary, |header| {
                header
                    .child(
                        button("diff-unified", self.workspace.locale.text("Unified"))
                            .aria_toggled(if split {
                                gpui::Toggled::False
                            } else {
                                gpui::Toggled::True
                            })
                            .when(!split, |button| button.bg(rgb(palette.selection)))
                            .on_click(cx.listener(|view, _, _, cx| {
                                if view.workspace.split_diff {
                                    view.workspace.split_diff = false;
                                    view.save_workspace();
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        button("diff-split", self.workspace.locale.text("Side by side"))
                            .aria_toggled(if split {
                                gpui::Toggled::True
                            } else {
                                gpui::Toggled::False
                            })
                            .when(split, |button| button.bg(rgb(palette.selection)))
                            .on_click(cx.listener(|view, _, _, cx| {
                                if !view.workspace.split_diff {
                                    view.workspace.split_diff = true;
                                    view.save_workspace();
                                    cx.notify();
                                }
                            })),
                    )
            })
            .child(
                button("diff-close", "×")
                    .aria_label(self.workspace.locale.text("Close diff"))
                    .on_click(cx.listener(move |view, _, _, cx| close(view, cx))),
            );
        if let Some(preview) = &self.working_patch
            && preview.side != Side::Conflict
        {
            let staged = preview.side == Side::Staged;
            let locale = self.workspace.locale;
            header = header.child(
                button(
                    "diff-file",
                    locale.text(if staged { "Unstage file" } else { "Stage file" }),
                )
                .on_click(cx.listener(|view, _, _, cx| view.apply_working(false, cx))),
            );
            if !preview.selected.is_empty() {
                header = header.child(
                    button(
                        "diff-selected",
                        format!(
                            "{} ({})",
                            locale.text(if staged {
                                "Unstage selected"
                            } else {
                                "Stage selected"
                            }),
                            preview.selected.len()
                        ),
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.apply_working(true, cx))),
                );
            }
        }
        let conflict = self
            .working_patch
            .as_ref()
            .is_some_and(|preview| preview.side == Side::Conflict);
        if conflict {
            header = header
                .child(
                    button(
                        "open-conflict-editor",
                        self.workspace.locale.text("Open text editor"),
                    )
                    .when(self.busy, |button| button.opacity(0.5))
                    .on_click(cx.listener(|view, _, _, cx| view.open_conflict_editor(cx))),
                )
                .child(
                    button(
                        "refresh-conflict",
                        self.workspace.locale.text("Refresh Working Changes"),
                    )
                    .when(self.busy, |button| button.opacity(0.5))
                    .on_click(cx.listener(|view, _, _, cx| view.load_working(cx))),
                );
        }
        // Stable column widths keep separately virtualized rows aligned. Byte
        // length is a conservative bound for ordinary monospaced code.
        let pane_width = px((rows.columns as f32 * 9.0 + 16.0).min(65_536.0))
            .max((window.viewport_size().width - px(26.0)) / 2.0);
        let count = if split {
            rows.split.len()
        } else {
            rows.lines.len()
        };
        let list = uniform_list(
            if split { "split-diff" } else { "unified-diff" },
            count,
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                let rows = if let Some(preview) = &view.working_patch {
                    &preview.rows
                } else if let Some((_, _, rows)) = &view.patch {
                    rows
                } else {
                    return Vec::new();
                };
                range
                    .map(|index| {
                        let row = div().flex().h(px(22.0));
                        match if split {
                            rows.split[index]
                        } else {
                            Row::Full(index)
                        } {
                            Row::Full(raw) => row.child(view.diff_cell(
                                Some(raw),
                                &rows.lines,
                                None,
                                0,
                                palette,
                                cx,
                            )),
                            Row::Pair(before, after) => row
                                .child(view.diff_cell(
                                    before,
                                    &rows.lines,
                                    Some(pane_width),
                                    0,
                                    palette,
                                    cx,
                                ))
                                .child(view.diff_cell(
                                    after,
                                    &rows.lines,
                                    Some(pane_width),
                                    1,
                                    palette,
                                    cx,
                                )),
                        }
                    })
                    .collect()
            }),
        )
        .with_width_from_item(if split {
            rows.split_measure_index()
        } else {
            rows.widest
        })
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .font_family(if cfg!(target_os = "macos") {
            "Menlo"
        } else {
            "monospace"
        })
        .w_full()
        .flex_1()
        .min_h_0();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(palette.background))
            .text_color(rgb(palette.foreground))
            .child(
                div()
                    .id("file-diff")
                    .track_focus(focus)
                    .role(gpui::Role::Dialog)
                    .aria_label(self.workspace.locale.text("File diff"))
                    .on_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            close(view, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .when(conflict, |pane| pane.child(div().px_2().py_1().text_color(rgb(palette.muted))
                        .child(self.workspace.locale.text("Resolve and save the file in your editor. Stage it using Git, then refresh here. Use Git or another tool for deleted or non-text files."))))
                    .children(self.notice.as_ref().map(|text| div().px_2().py_1().text_color(rgb(palette.accent)).child(text.clone())))
                    .children(self.error.as_ref().map(|text| div().px_2().py_1().text_color(rgb(palette.danger)).child(text.clone())))
                    .when(binary, |pane| pane.child(div().px_2().child(self.workspace.locale.text("Binary file"))))
                    .when(truncated, |pane| {
                        pane.child(div().px_2().child(self.workspace.locale.text("Diff truncated")))
                    })
                    .when(split, |pane| {
                        pane.child(
                            div()
                                .flex()
                                .px_2()
                                .text_color(rgb(palette.muted))
                                .child(div().w_1_2().child(self.workspace.locale.text("Before")))
                                .child(div().w_1_2().child(self.workspace.locale.text("After"))),
                        )
                    })
                    .when(count == 0, |pane| {
                        pane.child(div().px_2().child(self.workspace.locale.text("No text diff")))
                    })
                    .child(list),
            )
    }

    fn diff_cell(
        &self,
        raw: Option<usize>,
        lines: &[String],
        width: Option<Pixels>,
        column: usize,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut cell = div().h_full().px_1().whitespace_nowrap();
        if let Some(width) = width {
            cell = cell.w(width).flex_none();
        }
        if column == 1 {
            cell = cell.border_l_1().border_color(rgb(palette.panel));
        }
        let Some(raw) = raw else {
            return cell.bg(rgb(palette.panel));
        };
        let line = &lines[raw];
        let color = if line.starts_with('+') && !line.starts_with("+++ ") {
            palette.accent
        } else if line.starts_with('-') && !line.starts_with("--- ") {
            palette.danger
        } else {
            palette.foreground
        };
        let text = div().text_color(rgb(color)).child(line.clone());
        if let Some(preview) = &self.working_patch {
            let changes = preview.rows.hunk_changes(raw, &preview.selectable);
            if !changes.is_empty() {
                let selected = changes.iter().all(|index| preview.selected.contains(index));
                let preview_id = preview.id;
                return cell
                    .when(selected, |cell| cell.bg(rgb(palette.selection)))
                    .child(
                        div()
                            .id(("stage-diff-hunk", raw))
                            .role(gpui::Role::Button)
                            .aria_label(self.workspace.locale.text("Select hunk"))
                            .aria_toggled(if selected {
                                gpui::Toggled::True
                            } else {
                                gpui::Toggled::False
                            })
                            .cursor_pointer()
                            .hover(|row| row.opacity(0.8))
                            .child(format!(
                                "{} · {line}",
                                self.workspace.locale.text("Select hunk")
                            ))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(preview) = &mut view.working_patch
                                    && preview.id == preview_id
                                    && preview.rows.toggle_hunk(
                                        raw,
                                        &preview.selectable,
                                        &mut preview.selected,
                                    )
                                {
                                    cx.notify();
                                }
                            })),
                    );
            }
        }
        if let Some(preview) = &self.working_patch
            && preview.selectable.contains(&raw)
        {
            let selected = preview.selected.contains(&raw);
            let preview_id = preview.id;
            return cell
                .when(selected, |cell| cell.bg(rgb(palette.selection)))
                .child(
                    text.id(("stage-diff-line", raw))
                        .role(gpui::Role::Button)
                        .aria_toggled(if selected {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .cursor_pointer()
                        .hover(|row| row.opacity(0.8))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(preview) = &mut view.working_patch
                                && preview.id == preview_id
                                && preview.selectable.contains(&raw)
                            {
                                if !preview.selected.remove(&raw) {
                                    preview.selected.insert(raw);
                                }
                                cx.notify();
                            }
                        })),
                );
        }
        cell.child(text)
    }
}
