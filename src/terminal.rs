use std::{
    io::{self, Stdout},
    path::PathBuf,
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
    widgets::{Paragraph, Wrap},
};

use crate::{
    cli::DisplayOptions,
    detail::{self, DetailCache},
    domain::{BoundaryReason, Head, History, ObjectId, Scope},
    error::Error,
    git::{
        detail::message,
        process::{Cancellation, GitRunner},
    },
    graph::RowKind,
    plain::{Labels, safe_line, write_row},
    scope::Picker,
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
    Open,
    Back,
    Branches,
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
            KeyCode::Char('b') if key.modifiers.is_empty() => Some(Action::Branches),
            KeyCode::Enter => Some(Action::Open),
            KeyCode::Esc => Some(Action::Back),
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

enum Query {
    History(Scope),
    Detail(PathBuf, ObjectId),
}

enum Loaded {
    History(Box<Snapshot>),
    Detail(ObjectId, String),
}

struct DetailView {
    index: usize,
    message: Option<String>,
    error: Option<String>,
    scroll: u16,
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
    let mut worker = Worker::new(move |query, cancel| match query {
        Query::History(scope) => {
            load(scope, cancel).map(|snapshot| Loaded::History(Box::new(snapshot)))
        }
        Query::Detail(path, id) => {
            let runner = GitRunner::resolve()?;
            message(&runner, &path, &id, cancel).map(|text| Loaded::Detail(id, text))
        }
    })?;
    let mut generation = worker.request(Query::History(scope.clone()));
    let mut loading_history = true;
    let mut screen = Screen {
        snapshot: None,
        detail: None,
        branches: None,
        cache: DetailCache::default(),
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
                    Ok(Loaded::History(snapshot)) => {
                        screen.set(*snapshot);
                        screen.status.clear();
                        last_error = None;
                        loading_history = false;
                    }
                    Ok(Loaded::Detail(id, body)) => {
                        if let Some(detail) = &mut screen.detail {
                            let history = &screen
                                .snapshot
                                .as_ref()
                                .expect("detail requires history")
                                .history;
                            if history.commits[detail.index].id == id {
                                screen.cache.insert(id, body.clone());
                                detail.message = Some(body);
                            }
                        }
                    }
                    Err(error) if screen.detail.is_some() => {
                        if let Some(detail) = &mut screen.detail {
                            detail.error = Some(safe_line(&error.to_string(), 240));
                        }
                    }
                    Err(error) => {
                        loading_history = false;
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
            let input = event::read().map_err(Error::Terminal)?;
            if let Some(picker) = &mut screen.branches {
                match input {
                    Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            return Err(Error::Cancelled);
                        }
                        KeyCode::Esc => screen.branches = None,
                        KeyCode::Up => picker.move_by(-1),
                        KeyCode::Down => picker.move_by(1),
                        KeyCode::PageUp => picker.move_by(-(screen.body_height as isize)),
                        KeyCode::PageDown => picker.move_by(screen.body_height as isize),
                        KeyCode::Home => picker.move_by(isize::MIN),
                        KeyCode::End => picker.move_by(isize::MAX),
                        KeyCode::Backspace => picker.pop(),
                        KeyCode::Enter => {
                            if let Some(selected) = picker.selected() {
                                screen.branches = None;
                                generation = worker.request(Query::History(selected));
                                loading_history = true;
                                screen.status = "Changing scope… showing previous history".into();
                            }
                        }
                        KeyCode::Char(c)
                            if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT =>
                        {
                            picker.push(c)
                        }
                        _ => {}
                    },
                    _ => {}
                }
                redraw = true;
                continue;
            }
            let action = translate(input);
            if screen.detail.is_some() {
                match action {
                    Some(Action::Quit | Action::Back) => {
                        generation = worker.cancel();
                        screen.detail = None;
                    }
                    Some(Action::Interrupt) => return Err(Error::Cancelled),
                    Some(Action::Reload)
                        if screen.detail.as_ref().is_some_and(|d| d.error.is_some()) =>
                    {
                        if let Some(query) = screen.open_detail() {
                            generation = worker.request(query);
                        }
                    }
                    Some(Action::Vertical(delta)) => screen.scroll_detail(delta),
                    Some(Action::Page(direction)) => {
                        screen.scroll_detail(direction * screen.body_height as isize)
                    }
                    _ => {}
                }
                redraw |= action.is_some();
                continue;
            }
            match action {
                Some(Action::Quit) if screen.snapshot.is_none() => {
                    return last_error.map_or(Ok(()), Err);
                }
                Some(Action::Quit) => return Ok(()),
                Some(Action::Interrupt) => return Err(Error::Cancelled),
                Some(Action::Redraw) => redraw = true,
                Some(Action::Reload) => {
                    let target = screen
                        .snapshot
                        .as_ref()
                        .map_or(&scope, |snapshot| &snapshot.history.scope);
                    generation = worker.request(Query::History(target.clone()));
                    loading_history = true;
                    screen.status = if screen.snapshot.is_some() {
                        "Refreshing… showing previous history".into()
                    } else {
                        "Loading history…".into()
                    };
                    redraw = true;
                }
                Some(Action::Branches) if !loading_history && screen.body_height > 0 => {
                    if let Some(snapshot) = &screen.snapshot {
                        screen.branches =
                            Some(Picker::new(&snapshot.history.refs, &snapshot.history.scope));
                        redraw = true;
                    }
                }
                Some(Action::Open) if !loading_history && screen.body_height > 0 => {
                    if let Some(query) = screen.open_detail() {
                        generation = worker.request(query);
                    }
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
        Scope::Branch(name) => safe_line(&String::from_utf8_lossy(name), 60),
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
    detail: Option<DetailView>,
    branches: Option<Picker>,
    cache: DetailCache,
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
        let same_scope = self
            .snapshot
            .as_ref()
            .is_some_and(|old| old.history.scope == snapshot.history.scope);
        let selected = self
            .snapshot
            .as_ref()
            .filter(|_| same_scope)
            .and_then(|old| {
                self.view
                    .selected()
                    .map(|index| &old.history.commits[index].id)
            });
        let mut view = Viewport::new(&snapshot.rows.iter().map(|row| row.kind).collect::<Vec<_>>());
        if let Some(index) = selected.and_then(|id| snapshot.history.index.get(id)) {
            view.select_commit(*index);
        }
        self.view = view;
        if !same_scope {
            self.horizontal = 0;
        }
        self.cache = DetailCache::default();
        self.header = header(&snapshot.history, &snapshot.repository);
        self.labels = Some(Labels::new(&snapshot.history));
        self.snapshot = Some(snapshot);
    }

    fn open_detail(&mut self) -> Option<Query> {
        let snapshot = self.snapshot.as_ref()?;
        let index = self.view.selected()?;
        let id = &snapshot.history.commits[index].id;
        let message = self.cache.get(id);
        let pending = message.is_none();
        self.detail = Some(DetailView {
            index,
            message,
            error: None,
            scroll: 0,
        });
        pending.then(|| Query::Detail(snapshot.repository.clone(), id.clone()))
    }

    fn scroll_detail(&mut self, delta: isize) {
        if let Some(detail) = &mut self.detail {
            detail.scroll = u16::try_from((detail.scroll as usize).saturating_add_signed(delta))
                .unwrap_or(u16::MAX);
        }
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
            if let Some(picker) = &self.branches {
                frame.render_widget(Paragraph::new(format!("Branches · Filter: {}", safe_line(&picker.query, 120))), header);
                let lines = picker.visible(usize::from(body.height)).map(|(selected, active, label)| {
                    let cursor = if selected { '>' } else { ' ' };
                    let current = if active { '*' } else { ' ' };
                    Line::from(format!("{cursor} {current} {label}"))
                }).collect::<Vec<_>>();
                let content = if lines.is_empty() { Paragraph::new("No matching scopes.") } else { Paragraph::new(lines) };
                frame.render_widget(content, body);
                frame.render_widget(Paragraph::new("Enter: apply · ↑↓: move · Esc: cancel · *: current"), footer);
                return;
            }
            if let (Some(detail), Some(snapshot)) = (&mut self.detail, &self.snapshot) {
                frame.render_widget(Paragraph::new("Commit details"), header);
                frame.render_widget(Paragraph::new("Esc/q: graph · ↑↓: scroll · r: retry"), footer);
                let text = detail::text(&snapshot.history, detail.index, detail.message.as_deref());
                let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });
                let max_scroll = paragraph.line_count(body.width).saturating_sub(usize::from(body.height));
                detail.scroll = detail.scroll.min(u16::try_from(max_scroll).unwrap_or(u16::MAX));
                frame.render_widget(paragraph.scroll((detail.scroll, 0)), body);
                if let Some(error) = &detail.error {
                    frame.render_widget(Paragraph::new(format!("Detail failed: {error}")), status);
                } else if detail.message.is_none() {
                    frame.render_widget(Paragraph::new("Loading message…"), status);
                }
                return;
            }
            let (body, preview) = if area.width >= 100 && area.height >= 24 {
                let [graph, preview] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(30)]).areas(body);
                (graph, preview)
            } else {
                let [graph, preview] = Layout::vertical([Constraint::Fill(1), Constraint::Length(3)]).areas(body);
                (graph, preview)
            };
            self.body_height = body.height;
            self.view.resize(usize::from(body.height));
            frame.render_widget(Paragraph::new(self.header.as_str()), header);
            frame.render_widget(Paragraph::new("q: quit · r: reload · b: branches · ↑↓: select · Enter: detail"), footer);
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
            if let Some(index) = self.view.selected() {
                let commit = &snapshot.history.commits[index];
                let summary = format!("{}
{} · {}",
                    safe_line(&commit.subject, 200),
                    safe_line(&commit.author, 100),
                    commit.authored_at.format("%Y-%m-%d"),
                );
                frame.render_widget(Paragraph::new(summary).wrap(Wrap { trim: false }), preview);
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
