use super::{Desktop, workspace::Sidebar};
use gpui::{
    Context, MouseButton, MouseMoveEvent, MouseUpEvent, Orientation, Role, Window, div, prelude::*,
    px, rgb,
};

#[derive(Clone, Copy)]
pub struct SidebarDrag {
    start_x: f32,
    start_width: u16,
    preview: u16,
}

fn viewport_width(window: &Window) -> u16 {
    f32::from(window.viewport_size().width) as u16
}

impl Desktop {
    pub fn sidebar_width(&self, window: &Window) -> u16 {
        let width = viewport_width(window);
        self.sidebar_drag.map_or_else(
            || self.workspace.sidebar.width(width),
            |drag| Sidebar::bounded_width(drag.preview.into(), width),
        )
    }

    pub fn drag_sidebar(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.sidebar_drag.as_mut() else {
            return;
        };
        if !event.dragging() {
            self.sidebar_drag = None;
            cx.notify();
            return;
        }
        let delta = (f32::from(event.position.x) - drag.start_x).round() as i32;
        let width =
            Sidebar::bounded_width(i32::from(drag.start_width) + delta, viewport_width(window));
        if drag.preview != width {
            drag.preview = width;
            cx.notify();
        }
    }

    pub fn finish_sidebar_drag(
        &mut self,
        _: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(drag) = self.sidebar_drag.take() {
            if drag.preview != drag.start_width
                && self
                    .workspace
                    .sidebar
                    .set_width(drag.preview.into(), viewport_width(window))
            {
                self.save_workspace();
            }
            cx.notify();
        }
    }

    pub fn sidebar_splitter(
        &mut self,
        width: u16,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus = self
            .splitter_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let (minimum, maximum) = Sidebar::width_bounds(viewport_width(window));
        let palette = self.workspace.theme.palette();
        div()
            .id("sidebar-splitter")
            .track_focus(&focus)
            .tab_index(0)
            .role(Role::Splitter)
            .aria_label(self.workspace.locale.text("Resize branch sidebar"))
            .aria_orientation(Orientation::Vertical)
            .aria_numeric_value(f64::from(width))
            .aria_min_numeric_value(f64::from(minimum))
            .aria_max_numeric_value(f64::from(maximum))
            .aria_numeric_value_step(16.0)
            .cursor_col_resize()
            .flex_none()
            .h_full()
            .w(px(6.0))
            .border_l_1()
            .border_color(rgb(palette.muted))
            .hover(|splitter| splitter.bg(rgb(palette.selection)))
            .when(self.sidebar_drag.is_some(), |splitter| {
                splitter.bg(rgb(palette.selection))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    focus.focus(window, cx);
                    if event.click_count == 2 {
                        view.sidebar_drag = None;
                        view.workspace.sidebar.reset_width();
                        view.save_workspace();
                    } else {
                        view.sidebar_drag = Some(SidebarDrag {
                            start_x: f32::from(event.position.x),
                            start_width: width,
                            preview: width,
                        });
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" => i32::from(view.sidebar_width(window)) - 16,
                    "right" => i32::from(view.sidebar_width(window)) + 16,
                    "home" => {
                        view.workspace.sidebar.reset_width();
                        view.save_workspace();
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    "escape" if view.sidebar_drag.take().is_some() => {
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    _ => return,
                };
                if view
                    .workspace
                    .sidebar
                    .set_width(next, viewport_width(window))
                {
                    view.save_workspace();
                    cx.notify();
                }
                cx.stop_propagation();
            }))
    }
}
