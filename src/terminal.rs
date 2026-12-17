use std::{
    io::{self, Stdout},
    time::Duration,
};

use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::Paragraph,
};

use crate::{
    cli::DisplayOptions,
    domain::{BoundaryReason, Head, History, Scope},
    error::Error,
    git::process::Cancellation,
    graph::RowKind,
    plain::{Labels, safe_line, write_row},
    snapshot::Snapshot,
    viewport::Viewport,
    worker::Worker,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Raw,
    Alternate,
    Cursor,
    Mouse,
}

const STEPS: [Step; 4] = [Step::Raw, Step::Alternate, Step::Cursor, Step::Mouse];

struct Guard<F: FnMut(Step, bool) -> io::Result<()>> {
    attempted: usize,
    apply: F,
}

impl<F: FnMut(Step, bool) -> io::Result<()>> Guard<F> {
    fn setup(apply: F) -> io::Result<Self> {
        let mut guard = Self {
            attempted: 0,
            apply,
        };
        for step in STEPS {
            // The sequence can reach the terminal before a flush reports an
            // error, so undo even the in-flight step on partial setup failure.
            guard.attempted += 1;
            (guard.apply)(step, true)?;
        }
        Ok(guard)
    }
}

impl<F: FnMut(Step, bool) -> io::Result<()>> Drop for Guard<F> {
    fn drop(&mut self) {
        for &step in STEPS[..self.attempted].iter().rev() {
            let _ = (self.apply)(step, false);
        }
    }
}

fn apply(step: Step, enable: bool) -> io::Result<()> {
    let mut out = io::stdout();
    match (step, enable) {
        (Step::Raw, true) => terminal::enable_raw_mode(),
        (Step::Raw, false) => terminal::disable_raw_mode(),
        (Step::Alternate, true) => execute!(out, EnterAlternateScreen),
        (Step::Alternate, false) => execute!(out, LeaveAlternateScreen),
        (Step::Cursor, true) => execute!(out, Hide),
        (Step::Cursor, false) => execute!(out, Show),
        (Step::Mouse, true) => execute!(out, EnableMouseCapture),
        (Step::Mouse, false) => execute!(out, DisableMouseCapture),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Quit,
    Interrupt,
    Redraw,
    Reload,
    Vertical(isize),
    Horizontal(i16),
    Page(isize),
    Click(u16),
}

fn translate(event: Event) -> Option<Action> {
    match event {
        Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                Some(Action::Interrupt)
            }
            KeyCode::Char('q') if key.modifiers.is_empty() => Some(Action::Quit),
            KeyCode::Char('r') if key.modifiers.is_empty() => Some(Action::Reload),
            KeyCode::Up | KeyCode::Char('k') => Some(Action::Vertical(-1)),
            KeyCode::Down | KeyCode::Char('j') => Some(Action::Vertical(1)),
            KeyCode::Home => Some(Action::Vertical(isize::MIN)),
            KeyCode::End => Some(Action::Vertical(isize::MAX)),
            KeyCode::PageUp => Some(Action::Page(-1)),
            KeyCode::PageDown => Some(Action::Page(1)),
            KeyCode::Left => Some(Action::Horizontal(-4)),
            KeyCode::Right => Some(Action::Horizontal(4)),
            _ => None,
        },
        Event::Resize(_, _) => Some(Action::Redraw),
        Event::Mouse(mouse) => match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => Some(Action::Click(mouse.row)),
            MouseEventKind::ScrollUp => Some(Action::Vertical(-3)),
            MouseEventKind::ScrollDown => Some(Action::Vertical(3)),
            MouseEventKind::ScrollLeft => Some(Action::Horizontal(-4)),
            MouseEventKind::ScrollRight => Some(Action::Horizontal(4)),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn run(
    scope: Scope,
    display: DisplayOptions,
    cancellation: &Cancellation,
    load: impl Fn(Scope, &Cancellation) -> Result<Snapshot, Error> + Send + 'static,
) -> Result<(), Error> {
    let _guard = Guard::setup(apply).map_err(Error::Terminal)?;
    let mut terminal =
        Terminal::new(CrosstermBackend::new(io::stdout())).map_err(Error::Terminal)?;
    let mut worker = Worker::new(load)?;
    let mut generation = worker.request(scope.clone());
    let mut screen = Screen {
        snapshot: None,
        labels: None,
        header: String::new(),
        status: "Loading history…".into(),
        display: DisplayOptions {
            color: false,
            ..display
        },
        view: Viewport::new(&[]),
        body_height: 0,
        horizontal: 0,
    };
    let mut last_error = None;
    let mut redraw = true;
    loop {
        if cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some((loaded_generation, result)) = worker.take() {
            if loaded_generation == generation {
                match result {
                    Ok(snapshot) => {
                        screen.set(snapshot);
                        screen.status.clear();
                        last_error = None;
                    }
                    Err(error) => {
                        let hint = if screen.snapshot.is_some() {
                            "Refresh failed; showing previous history"
                        } else {
                            "History load failed"
                        };
                        screen.status =
                            format!("{hint}: {} · r: retry", safe_line(&error.to_string(), 240));
                        last_error = Some(error);
                    }
                }
                redraw = true;
            }
        }
        if redraw {
            screen.draw(&mut terminal).map_err(Error::Terminal)?;
            redraw = false;
        }
        if event::poll(Duration::from_millis(50)).map_err(Error::Terminal)? {
            let action = translate(event::read().map_err(Error::Terminal)?);
            match action {
                Some(Action::Quit) if screen.snapshot.is_none() => {
                    return last_error.map_or(Ok(()), Err);
                }
                Some(Action::Quit) => return Ok(()),
                Some(Action::Interrupt) => return Err(Error::Cancelled),
                Some(Action::Redraw) => redraw = true,
                Some(Action::Reload) => {
                    generation = worker.request(scope.clone());
                    screen.status = if screen.snapshot.is_some() {
                        "Refreshing… showing previous history".into()
                    } else {
                        "Loading history…".into()
                    };
                    redraw = true;
                }
                Some(action) if screen.body_height > 0 => {
                    screen.apply(action);
                    redraw = true;
                }
                _ => {}
            }
        }
    }
}

fn header(history: &History, repository: &std::path::Path) -> String {
    let head = match &history.head {
        Head::Symbolic { branch, .. } => {
            safe_line(branch.strip_prefix("refs/heads/").unwrap_or(branch), 60)
        }
        Head::Detached(tip) => format!("detached {}", &tip.as_str()[..7]),
        Head::Unborn { .. } => "unborn HEAD".into(),
    };
    let scope = match &history.scope {
        Scope::Head => "HEAD".into(),
        Scope::All => "All refs".into(),
        Scope::Branch(name) => safe_line(name, 60),
    };
    let name = repository
        .file_name()
        .unwrap_or(repository.as_os_str())
        .to_string_lossy();
    let limit = if history.truncated { " · limited" } else { "" };
    let shallow = if history
        .boundaries
        .iter()
        .any(|b| b.reason == BoundaryReason::Shallow)
    {
        " · shallow"
    } else {
        ""
    };
    format!(
        "{} · {head} · {scope} · {} commits{limit}{shallow}",
        safe_line(&name, 50),
        history.commits.len()
    )
}

struct Screen {
    snapshot: Option<Snapshot>,
    labels: Option<Labels>,
    header: String,
    status: String,
    display: DisplayOptions,
    view: Viewport,
    body_height: u16,
    horizontal: u16,
}

impl Screen {
    fn set(&mut self, snapshot: Snapshot) {
        let selected = self.snapshot.as_ref().and_then(|old| {
            self.view
                .selected()
                .map(|index| &old.history.commits[index].id)
        });
        let mut view = Viewport::new(&snapshot.rows.iter().map(|row| row.kind).collect::<Vec<_>>());
        if let Some(index) = selected.and_then(|id| snapshot.history.index.get(id)) {
            view.select_commit(*index);
        }
        self.view = view;
        self.header = header(&snapshot.history, &snapshot.repository);
        self.labels = Some(Labels::new(&snapshot.history));
        self.snapshot = Some(snapshot);
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Vertical(delta) => self.view.offset_selection(delta),
            Action::Page(direction) => self
                .view
                .offset_selection(direction * self.body_height as isize),
            Action::Horizontal(delta) => {
                self.horizontal = self.horizontal.saturating_add_signed(delta)
            }
            Action::Click(row) if row > 0 => self.view.click(usize::from(row - 1)),
            _ => {}
        }
    }

    fn draw(&mut self, terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> io::Result<()> {
        let mut render_error = None;
        terminal.draw(|frame| {
            let area = frame.area();
            self.body_height = 0;
            if area.width < 60 || area.height < 15 {
                frame.render_widget(Paragraph::new("Terminal too small (minimum 60x15). q: quit"), area);
                return;
            }
            let [header, body, status, footer] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ]).areas(area);
            self.body_height = body.height;
            self.view.resize(usize::from(body.height));
            frame.render_widget(Paragraph::new(self.header.as_str()), header);
            frame.render_widget(Paragraph::new("q: quit · r: reload · ↑↓: select · PgUp/PgDn · ←→: scroll"), footer);
            if self.snapshot.is_some() {
                frame.render_widget(Paragraph::new(self.status.as_str()), status);
            }
            let (Some(snapshot), Some(labels)) = (&self.snapshot, &self.labels) else {
                frame.render_widget(Paragraph::new(self.status.as_str()), body);
                return;
            };
            if snapshot.rows.is_empty() {
                frame.render_widget(Paragraph::new("No commits in this scope."), body);
            }
            let mut lines = Vec::new();
            for row in snapshot.rows.iter().skip(self.view.top()).take(usize::from(body.height)) {
                let selected = matches!(row.kind, RowKind::Commit(index) if self.view.selected() == Some(index));
                let mut bytes = Vec::new();
                if let Err(error) = write_row(&mut bytes, &snapshot.history, &snapshot.layout, row, self.display, labels) {
                    render_error = Some(error);
                    break;
                }
                lines.push((selected, Line::from(String::from_utf8_lossy(&bytes).into_owned())));
            }
            let line_width = body.width - 2;
            let max_width = lines.iter().map(|(_, line)| line.width()).max().unwrap_or(0);
            let max_scroll = max_width.saturating_sub(usize::from(line_width));
            self.horizontal = self.horizontal.min(u16::try_from(max_scroll).unwrap_or(u16::MAX));
            for (y, (selected, line)) in lines.into_iter().enumerate() {
                let y = body.y + y as u16;
                if selected {
                    frame.render_widget(Paragraph::new(">"), Rect::new(body.x, y, 2, 1));
                }
                let mut paragraph = Paragraph::new(line).scroll((0, self.horizontal));
                if selected {
                    paragraph = paragraph.style(Style::new().add_modifier(Modifier::REVERSED));
                }
                frame.render_widget(paragraph, Rect::new(body.x + 2, y, line_width, 1));
            }
        })?;
        render_error.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_setup_failure_restores_attempted_steps_in_reverse() {
        for failed in STEPS {
            let mut seen = Vec::new();
            let result = Guard::setup(|step, enable| {
                seen.push((step, enable));
                if step == failed && enable {
                    Err(io::Error::other("injected setup failure"))
                } else {
                    Ok(())
                }
            });
            assert!(result.is_err());
            drop(result);
            let attempted = STEPS.iter().position(|&step| step == failed).unwrap() + 1;
            let steps = &STEPS[..attempted];
            let expected: Vec<_> = steps
                .iter()
                .map(|&step| (step, true))
                .chain(steps.iter().rev().map(|&step| (step, false)))
                .collect();
            assert_eq!(seen, expected);
        }
    }

    #[test]
    fn unwind_and_failed_cleanup_do_not_skip_remaining_steps() {
        let mut seen = Vec::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = Guard::setup(|step, enable| {
                seen.push((step, enable));
                if !enable && step == Step::Mouse {
                    Err(io::Error::other("injected cleanup failure"))
                } else {
                    Ok(())
                }
            })
            .unwrap();
            panic!("injected unwind");
        }));
        assert!(result.is_err());
        assert_eq!(
            seen[4..],
            [
                (Step::Mouse, false),
                (Step::Cursor, false),
                (Step::Alternate, false),
                (Step::Raw, false)
            ]
        );
    }
}
