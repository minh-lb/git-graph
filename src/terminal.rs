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
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph, Wrap},
};

use crate::{
    cli::DisplayOptions,
    criteria::{Filter, Search, Text},
    detail::{self, DetailCache},
    diff_view::{self, Cache as DiffCache, Data as DiffData, View as DiffView},
    domain::{BoundaryReason, Head, History, ObjectId, Scope},
    error::Error,
    git::{
        detail::message,
        diff::{self, Base, ChangedFile},
        process::{Cancellation, GitRunner},
    },
    graph::RowKind,
    history_table::{self, Columns},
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
    Search,
    Filter,
    Help,
    Diff,
    Focus,
    Match(bool),
    Vertical(isize),
    Horizontal(i16),
    Page(isize),
    Click(u16, u16),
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
            KeyCode::Char('/') => Some(Action::Search),
            KeyCode::Char('?') => Some(Action::Help),
            KeyCode::Char('f') if key.modifiers.is_empty() => Some(Action::Filter),
            KeyCode::Char('d') if key.modifiers.is_empty() => Some(Action::Diff),
            KeyCode::Tab | KeyCode::BackTab => Some(Action::Focus),
            KeyCode::Char('n') if key.modifiers.is_empty() => Some(Action::Match(false)),
            KeyCode::Char('N')
                if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT =>
            {
                Some(Action::Match(true))
            }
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
            MouseEventKind::Down(MouseButton::Left) => Some(Action::Click(mouse.row, mouse.column)),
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
    Files(PathBuf, ObjectId, Base),
    Patch(PathBuf, ObjectId, Base, usize, ChangedFile),
}

enum Loaded {
    History(Box<Snapshot>),
    Detail(ObjectId, String),
    Diff(ObjectId, Option<usize>, DiffData),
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
        Query::Files(path, id, base) => {
            let runner = GitRunner::resolve()?;
            diff::changes(&runner, &path, &id, &base, cancel)
                .map(|files| Loaded::Diff(id, None, DiffData::Files(files)))
        }
        Query::Patch(path, id, base, index, file) => {
            let runner = GitRunner::resolve()?;
            diff::patch(&runner, &path, &id, &base, &file, cancel)
                .map(|patch| Loaded::Diff(id, Some(index), DiffData::Patch(patch)))
        }
    })?;
    let mut generation = worker.request(Query::History(scope.clone()));
    let mut loading_history = true;
    let mut screen = Screen {
        snapshot: None,
        detail: None,
        diff: None,
        diff_cache: DiffCache::default(),
        diff_split: None,
        branches: None,
        editor: None,
        help: false,
        filter: Filter::default(),
        query: String::new(),
        hits: Search::default(),
        eligibility: Vec::new(),
        prefilter_selection: None,
        cache: DetailCache::default(),
        labels: None,
        header: String::new(),
        status: "Loading history…".into(),
        display,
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
                    Ok(Loaded::Diff(id, index, data)) => {
                        if screen.diff.as_ref().is_some_and(|view| {
                            view.id == id && index.is_none_or(|i| i == view.selected)
                        }) {
                            screen.diff_cache.insert(id, index, data.clone());
                            screen.apply_diff(index, data);
                        }
                    }
                    Err(error) if screen.diff.is_some() => {
                        if let Some(view) = &mut screen.diff {
                            view.pending = false;
                            view.error = Some(safe_line(&error.to_string(), 240));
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
            if screen.editor.is_some() {
                if let Event::Key(key) = input {
                    if key.kind != KeyEventKind::Release {
                        if key.code == KeyCode::Char('c')
                            && key.modifiers.contains(KeyModifiers::CONTROL)
                        {
                            return Err(Error::Cancelled);
                        }
                        screen.edit(key);
                    }
                }
                redraw = true;
                continue;
            }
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
            if screen.help {
                match action {
                    Some(Action::Interrupt) => return Err(Error::Cancelled),
                    Some(Action::Back | Action::Help | Action::Quit) => screen.help = false,
                    _ => {}
                }
                redraw |= action.is_some();
                continue;
            }
            if screen.diff.is_some() {
                match action {
                    Some(Action::Back | Action::Quit) => {
                        generation = worker.cancel();
                        screen.diff = None;
                    }
                    Some(Action::Interrupt) => return Err(Error::Cancelled),
                    Some(action) if screen.body_height > 0 => {
                        let (cancel, query) = screen.diff_action(action);
                        if cancel {
                            generation = worker.cancel();
                        }
                        if let Some(query) = query {
                            generation = worker.request(query);
                        }
                    }
                    _ => {}
                }
                redraw |= action.is_some();
                continue;
            }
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
                    Some(Action::Diff)
                        if screen.detail.as_ref().is_some_and(|detail| {
                            detail.message.is_some() || detail.error.is_some()
                        }) =>
                    {
                        if let Some(query) = screen.open_diff() {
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
                Some(Action::Help) => {
                    screen.help = true;
                    redraw = true;
                }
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
                Some(Action::Search | Action::Filter)
                    if !loading_history && screen.snapshot.is_some() && screen.body_height > 0 =>
                {
                    screen.editor = if action == Some(Action::Search) {
                        Some(Editor::Search(Text::new(&screen.query)))
                    } else {
                        let from = screen
                            .filter
                            .from
                            .map(|date| date.to_string())
                            .unwrap_or_default();
                        let to = screen
                            .filter
                            .to
                            .map(|date| date.to_string())
                            .unwrap_or_default();
                        Some(Editor::Filter {
                            fields: [
                                Text::new(&screen.filter.author),
                                Text::new(&from),
                                Text::new(&to),
                            ],
                            focus: 0,
                            error: None,
                        })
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
                Some(Action::Diff) if !loading_history && screen.body_height > 0 => {
                    if let Some(query) = screen.open_diff() {
                        generation = worker.request(query);
                    }
                    redraw = true;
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

enum Editor {
    Search(Text),
    Filter {
        fields: [Text; 3],
        focus: usize,
        error: Option<&'static str>,
    },
}

struct Screen {
    snapshot: Option<Snapshot>,
    detail: Option<DetailView>,
    diff: Option<DiffView>,
    diff_cache: DiffCache,
    diff_split: Option<u16>,
    branches: Option<Picker>,
    editor: Option<Editor>,
    help: bool,
    filter: Filter,
    query: String,
    hits: Search,
    eligibility: Vec<bool>,
    prefilter_selection: Option<ObjectId>,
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
    fn selected_id(&self) -> Option<ObjectId> {
        let snapshot = self.snapshot.as_ref()?;
        self.view
            .selected()
            .map(|index| snapshot.history.commits[index].id.clone())
    }

    fn set(&mut self, snapshot: Snapshot) {
        let same_scope = self
            .snapshot
            .as_ref()
            .is_some_and(|old| old.history.scope == snapshot.history.scope);
        let selected = if same_scope { self.selected_id() } else { None };
        if !same_scope {
            self.horizontal = 0;
            self.filter = Filter::default();
            self.query.clear();
            self.prefilter_selection = None;
        }
        self.cache = DetailCache::default();
        self.diff_cache = DiffCache::default();
        self.header = header(&snapshot.history, &snapshot.repository);
        self.labels = Some(Labels::new(&snapshot.history));
        self.snapshot = Some(snapshot);
        self.rebuild_matches(selected.as_ref());
    }

    fn rebuild_matches(&mut self, selected: Option<&ObjectId>) {
        if let Some(snapshot) = &self.snapshot {
            self.eligibility = self.filter.eligibility(&snapshot.history);
            self.hits = Search::build(&snapshot.history, &self.eligibility, &self.query);
            let kinds = snapshot.rows.iter().map(|row| row.kind).collect::<Vec<_>>();
            self.view = Viewport::filtered(&kinds, &self.eligibility);
            if let Some(index) = selected.and_then(|id| snapshot.history.index.get(id)) {
                self.view.select_commit(*index);
            }
        }
    }

    fn apply_filter(&mut self, filter: Filter) {
        let current = self.selected_id();
        if !self.filter.active() && filter.active() {
            self.prefilter_selection = current.clone();
        }
        let desired = if filter.active() {
            current
        } else {
            self.prefilter_selection.take().or(current)
        };
        self.filter = filter;
        self.rebuild_matches(desired.as_ref());
    }

    fn apply_search(&mut self, query: &str) {
        self.query = query.to_owned();
        if let Some(snapshot) = &self.snapshot {
            self.hits = Search::build(&snapshot.history, &self.eligibility, query);
            let selected = self.view.selected();
            if selected.is_none_or(|index| self.hits.rank(index).is_none()) {
                if let Some(index) = self.hits.step(selected, false) {
                    self.view.select_commit(index);
                }
            }
        }
    }

    fn edit(&mut self, key: crossterm::event::KeyEvent) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        if key.code == KeyCode::Esc {
            return;
        }
        match &mut editor {
            Editor::Search(text) => {
                if key.code == KeyCode::Enter {
                    self.apply_search(text.value());
                    return;
                }
                text.edit(key);
            }
            Editor::Filter {
                fields,
                focus,
                error,
            } => match key.code {
                KeyCode::Tab => *focus = (*focus + 1) % 5,
                KeyCode::BackTab => *focus = (*focus + 4) % 5,
                KeyCode::Enter if *focus == 3 => {
                    match Filter::parse(fields[0].value(), fields[1].value(), fields[2].value()) {
                        Ok(filter) => {
                            self.apply_filter(filter);
                            return;
                        }
                        Err(problem) => *error = Some(problem),
                    }
                }
                KeyCode::Enter if *focus == 4 => {
                    self.apply_filter(Filter::default());
                    return;
                }
                KeyCode::Enter => *focus += 1,
                _ if *focus < 3 => {
                    fields[*focus].edit(key);
                    *error = None;
                }
                _ => {}
            },
        }
        self.editor = Some(editor);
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

    fn open_diff(&mut self) -> Option<Query> {
        let snapshot = self.snapshot.as_ref()?;
        let commit = &snapshot.history.commits[self.view.selected()?];
        let id = commit.id.clone();
        let base = Base::for_commit(&snapshot.history, commit);
        let path = snapshot.repository.clone();
        self.diff = Some(DiffView::new(id.clone(), base.clone()));
        if base == Base::Unavailable {
            if let Some(view) = &mut self.diff {
                view.pending = false;
            }
            return None;
        }
        if let Some(files) = self.diff_cache.get(&id, None) {
            self.apply_diff(None, files);
            return None;
        }
        Some(Query::Files(path, id, base))
    }

    fn apply_diff(&mut self, index: Option<usize>, data: DiffData) {
        let Some(view) = &mut self.diff else {
            return;
        };
        match (index, data) {
            (None, DiffData::Files(files)) => {
                view.files = Some(files);
                view.pending = false;
            }
            (Some(index), DiffData::Patch(patch)) => {
                view.accept_patch(index, patch);
            }
            _ => {}
        }
    }

    fn diff_action(&mut self, action: Action) -> (bool, Option<Query>) {
        let Some(view) = &mut self.diff else {
            return (false, None);
        };
        let Some(snapshot) = &self.snapshot else {
            return (false, None);
        };
        match action {
            Action::Focus => view.focused_patch = !view.focused_patch,
            Action::Vertical(amount) | Action::Page(amount) => {
                let delta = if matches!(action, Action::Page(_)) {
                    amount * self.body_height as isize
                } else {
                    amount
                };
                if view.focused_patch {
                    view.scroll = view.scroll.saturating_add_signed(delta);
                } else if view.move_file(delta, usize::from(self.body_height)) {
                    return (true, None);
                }
            }
            Action::Click(row, col) => {
                if self.diff_split.is_some_and(|split| col >= split) {
                    view.focused_patch = true;
                } else if row > 0
                    && row <= self.body_height
                    && (!view.focused_patch || self.diff_split.is_some())
                {
                    view.focused_patch = false;
                    let height = usize::from(self.body_height);
                    let top = (view.selected + 1).saturating_sub(height);
                    let chosen = top + usize::from(row - 1);
                    if view
                        .files
                        .as_ref()
                        .is_some_and(|files| chosen < files.len())
                        && view.move_file(chosen as isize - view.selected as isize, height)
                    {
                        return (true, None);
                    }
                }
            }
            Action::Open | Action::Reload if view.base != Base::Unavailable => {
                if view.files.is_none() {
                    if view.error.take().is_some() {
                        view.pending = true;
                        return (
                            false,
                            Some(Query::Files(
                                snapshot.repository.clone(),
                                view.id.clone(),
                                view.base.clone(),
                            )),
                        );
                    }
                } else if let Some(file) = view
                    .files
                    .as_ref()
                    .and_then(|files| files.get(view.selected))
                    .cloned()
                {
                    view.focused_patch = true;
                    view.error = None;
                    if let Some(DiffData::Patch(patch)) =
                        self.diff_cache.get(&view.id, Some(view.selected))
                    {
                        view.accept_patch(view.selected, patch);
                    } else {
                        view.patch = None;
                        view.pending = true;
                        return (
                            false,
                            Some(Query::Patch(
                                snapshot.repository.clone(),
                                view.id.clone(),
                                view.base.clone(),
                                view.selected,
                                file,
                            )),
                        );
                    }
                }
            }
            _ => {}
        }
        (false, None)
    }

    fn scroll_detail(&mut self, delta: isize) {
        if let Some(detail) = &mut self.detail {
            detail.scroll = u16::try_from((detail.scroll as usize).saturating_add_signed(delta))
                .unwrap_or(u16::MAX);
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Match(back) => {
                if let Some(index) = self.hits.step(self.view.selected(), back) {
                    self.view.select_commit(index);
                }
            }
            Action::Vertical(delta) => self.view.offset_selection(delta),
            Action::Page(direction) => self
                .view
                .offset_selection(direction * self.body_height as isize),
            Action::Horizontal(delta) => {
                self.horizontal = self.horizontal.saturating_add_signed(delta)
            }
            Action::Click(row, _) if row > 0 => self.view.click(usize::from(row - 1)),
            _ => {}
        }
    }

    fn draw(&mut self, terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> io::Result<()> {
        let mut render_error = None;
        terminal.draw(|frame| {
            let area = frame.area();
            self.body_height = 0;
            if area.width < 60 || area.height < 15 {
                frame.render_widget(
                    Paragraph::new("Terminal too small (minimum 60x15). q: quit"),
                    area,
                );
                return;
            }
            let [header, body, status, footer] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .areas(area);
            self.body_height = body.height;
            if self.help {
                frame.render_widget(Paragraph::new("git-graph help"), header);
                frame.render_widget(Paragraph::new(
                    "Arrow keys / j k: select commits\nHome / End / Page Up / Page Down: navigate\nLeft / Right: pan graph\nEnter: commit detail · d: file diffs\nb: change scope · r: reload\n/: search · n/N: next/previous match · f: filter\nCtrl-C: interrupt · q: quit from graph"
                ), body);
                frame.render_widget(Paragraph::new("Esc/q: back"), footer);
                return;
            }
            self.diff_split = None;
            if let Some(view) = &mut self.diff {
                frame.render_widget(Paragraph::new(view.base_label()), header);
                frame.render_widget(
                    Paragraph::new("Esc/q: back · Tab: files/patch · Enter: open · ↑↓: move"),
                    footer,
                );
                if view.base == Base::Unavailable {
                    frame.render_widget(
                        Paragraph::new("Cannot diff without an available parent."),
                        body,
                    );
                    return;
                }
                if let Some(error) = &view.error {
                    frame.render_widget(
                        Paragraph::new(format!("Diff failed: {error} · r: retry")),
                        status,
                    );
                } else if view.pending {
                    frame.render_widget(Paragraph::new("Loading diff…"), status);
                } else if view.patch.as_ref().is_some_and(|patch| patch.truncated) {
                    frame.render_widget(
                        Paragraph::new("Patch truncated at the byte or line limit."),
                        status,
                    );
                }
                let (left, right) = if area.width >= 100 {
                    let [left, right] =
                        Layout::horizontal([Constraint::Length(34), Constraint::Fill(1)])
                            .areas(body);
                    self.diff_split = Some(right.x);
                    (Some(left), Some(right))
                } else if view.focused_patch {
                    (None, Some(body))
                } else {
                    (Some(body), None)
                };
                if let Some(left) = left {
                    let height = usize::from(left.height);
                    let top = (view.selected + 1).saturating_sub(height);
                    let lines = view
                        .files
                        .as_ref()
                        .map(|files| {
                            files
                                .iter()
                                .enumerate()
                                .skip(top)
                                .take(height)
                                .map(|(index, file)| {
                                    let marker = if index == view.selected { '>' } else { ' ' };
                                    Line::from(format!("{marker} {}", diff_view::file_label(file)))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let text = if lines.is_empty() {
                        Paragraph::new(if view.files.is_some() {
                            "No changed files."
                        } else {
                            "Changed files"
                        })
                    } else {
                        Paragraph::new(lines)
                    };
                    frame.render_widget(text, left);
                }
                if let Some(right) = right {
                    let text = match &view.patch {
                        Some(patch) if patch.binary => "Binary file changed.
"
                        .into(),
                        Some(patch) if patch.text.is_empty() => "No textual changes.
"
                        .into(),
                        Some(patch) => patch.text.as_str().into(),
                        None => std::borrow::Cow::Borrowed(
                            "Choose a file and press Enter to load its patch.",
                        ),
                    };
                    let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });
                    let max = paragraph
                        .line_count(right.width)
                        .saturating_sub(usize::from(right.height));
                    view.scroll = view.scroll.min(max).min(u16::MAX as usize);
                    frame.render_widget(paragraph.scroll((view.scroll as u16, 0)), right);
                }
                return;
            }
            if let Some(editor) = &self.editor {
                let lines = match editor {
                    Editor::Search(text) => {
                        frame.render_widget(Paragraph::new("Search loaded history"), header);
                        frame.render_widget(
                            Paragraph::new("Enter: apply · Esc: cancel · n/N: next/previous"),
                            footer,
                        );
                        vec![Line::from(format!("Query: {}", text.display(true)))]
                    }
                    Editor::Filter {
                        fields,
                        focus,
                        error,
                    } => {
                        frame.render_widget(Paragraph::new("Filter commits"), header);
                        frame.render_widget(
                            Paragraph::new(
                                "Tab/Shift-Tab: focus · Enter: apply/clear · Esc: cancel",
                            ),
                            footer,
                        );
                        let names = ["Author name/email", "From (YYYY-MM-DD)", "To (YYYY-MM-DD)"];
                        let mut lines = fields
                            .iter()
                            .enumerate()
                            .map(|(index, value)| {
                                let selected = index == *focus;
                                let marker = if selected { '>' } else { ' ' };
                                Line::from(format!(
                                    "{marker} {}: {}",
                                    names[index],
                                    value.display(selected)
                                ))
                            })
                            .collect::<Vec<_>>();
                        lines.push(Line::from(if *focus == 3 { "> Apply" } else { "  Apply" }));
                        lines.push(Line::from(if *focus == 4 { "> Clear" } else { "  Clear" }));
                        if let Some(error) = error {
                            lines.push(Line::from(*error));
                        }
                        lines
                    }
                };
                frame.render_widget(Paragraph::new(lines), body);
                return;
            }
            if let Some(picker) = &self.branches {
                frame.render_widget(
                    Paragraph::new(format!(
                        "Branches · Filter: {}",
                        safe_line(&picker.query, 120)
                    )),
                    header,
                );
                let lines = picker
                    .visible(usize::from(body.height))
                    .map(|(selected, active, label)| {
                        let cursor = if selected { '>' } else { ' ' };
                        let current = if active { '*' } else { ' ' };
                        Line::from(format!("{cursor} {current} {label}"))
                    })
                    .collect::<Vec<_>>();
                let content = if lines.is_empty() {
                    Paragraph::new("No matching scopes.")
                } else {
                    Paragraph::new(lines)
                };
                frame.render_widget(content, body);
                frame.render_widget(
                    Paragraph::new("Enter: apply · ↑↓: move · Esc: cancel · *: current"),
                    footer,
                );
                return;
            }
            if let (Some(detail), Some(snapshot)) = (&mut self.detail, &self.snapshot) {
                frame.render_widget(Paragraph::new("Commit details"), header);
                frame.render_widget(
                    Paragraph::new("Esc/q: graph · d: diff · ↑↓: scroll · r: retry"),
                    footer,
                );
                let text = detail::text(&snapshot.history, detail.index, detail.message.as_deref());
                let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });
                let max_scroll = paragraph
                    .line_count(body.width)
                    .saturating_sub(usize::from(body.height));
                detail.scroll = detail
                    .scroll
                    .min(u16::try_from(max_scroll).unwrap_or(u16::MAX));
                frame.render_widget(paragraph.scroll((detail.scroll, 0)), body);
                if let Some(error) = &detail.error {
                    frame.render_widget(Paragraph::new(format!("Detail failed: {error}")), status);
                } else if detail.message.is_none() {
                    frame.render_widget(Paragraph::new("Loading message…"), status);
                }
                return;
            }
            let [body, context] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(body);
            let wide = area.width >= 112 && area.height >= 24;
            let (body, preview) = if wide {
                let [history, preview] =
                    Layout::horizontal([Constraint::Fill(1), Constraint::Length(30)]).areas(body);
                (history, preview)
            } else {
                let [history, preview] =
                    Layout::vertical([Constraint::Fill(1), Constraint::Length(3)]).areas(body);
                (history, preview)
            };
            self.body_height = body.height;
            self.view.resize(usize::from(body.height));
            let muted = if self.display.color { Style::new().fg(Color::Gray) } else { Style::new() };
            frame.render_widget(Paragraph::new(self.header.as_str()).style(muted), context);
            frame.render_widget(
                Paragraph::new(
                    "q: quit · d diff · r reload · b branches · / search · f filter · Enter: detail",
                ),
                footer,
            );
            if self.snapshot.is_some() {
                let criteria = if self.filter.active() && self.view.selected().is_none() {
                    "No filter matches in loaded history".into()
                } else if !self.query.is_empty() {
                    format!(
                        "Search {}/{} in loaded history",
                        self.view
                            .selected()
                            .and_then(|index| self.hits.rank(index))
                            .unwrap_or(0),
                        self.hits.len()
                    )
                } else if self.filter.active() {
                    format!(
                        "Filter active: {}/{} commits",
                        self.eligibility.iter().filter(|&&allows| allows).count(),
                        self.eligibility.len()
                    )
                } else {
                    String::new()
                };
                let summary = if self.status.is_empty() {
                    criteria.as_str()
                } else {
                    &self.status
                };
                frame.render_widget(Paragraph::new(summary), status);
            }
            let (Some(snapshot), Some(labels)) = (&self.snapshot, &self.labels) else {
                frame.render_widget(Paragraph::new(self.status.as_str()), body);
                return;
            };
            if snapshot.rows.is_empty() {
                frame.render_widget(Paragraph::new("No commits in this scope."), body);
            }
            let inspector = if wide {
                Block::new().borders(Borders::LEFT).title(" Selected commit ")
            } else {
                Block::new().title(" Selected commit ")
            };
            let inner = if self.display.ascii {
                Rect { y: preview.y + 1, height: preview.height.saturating_sub(1), ..preview }
            } else {
                inspector.inner(preview)
            };
            if self.display.ascii {
                frame.render_widget(Paragraph::new("Selected commit").block(Block::new()), Rect { height: 1, ..preview });
            } else {
                frame.render_widget(inspector, preview);
            }
            if let Some(index) = self.view.selected() {
                let commit = &snapshot.history.commits[index];
                let subject = safe_line(&commit.subject, 200);
                let author = safe_line(&commit.author, 100);
                let date = commit.authored_at.format("%Y-%m-%d");
                let metadata = if wide {
                    format!("
{subject}

Author: {author}
Date: {date}

{}", commit.id.as_str())
                } else {
                    format!("{subject}
{author} · {date}")
                };
                frame.render_widget(Paragraph::new(metadata).wrap(Wrap { trim: false }), inner);
            }
            let rows = snapshot.rows.iter().skip(self.view.top()).take(usize::from(body.height));
            let graph_width = rows.clone().map(|row| row.cells.len()).max().unwrap_or(0);
            let hash_width = rows.clone().filter_map(|row| match row.kind {
                RowKind::Commit(i) => Some(labels.hash(i, &snapshot.history.commits[i].id).len()),
                _ => None,
            }).max().unwrap_or(7);
            let line_width = body.width - 2;
            let columns = Columns::new(line_width, graph_width, hash_width);
            let mut lines = Vec::new();
            for row in rows {
                let (selected, matched, excluded) = match row.kind {
                    RowKind::Commit(index) => (
                        self.view.selected() == Some(index),
                        self.hits.rank(index).is_some(),
                        !self.eligibility.get(index).copied().unwrap_or(true),
                    ),
                    _ => (false, false, false),
                };
                let line = match row.kind {
                    RowKind::Commit(index) => columns.commit(snapshot, row, index, labels, self.display),
                    RowKind::Connector => Line::from(history_table::glyphs(row, self.display)),
                    RowKind::Boundary => {
                        let mut bytes = Vec::new();
                        if let Err(error) = write_row(
                            &mut bytes, &snapshot.history, &snapshot.layout, row,
                            DisplayOptions { color: false, ..self.display }, labels,
                        ) {
                            render_error = Some(error);
                            break;
                        }
                        Line::from(String::from_utf8_lossy(&bytes).into_owned())
                    }
                };
                lines.push((selected, matched, excluded, line));
            }
            let max_width = lines
                .iter()
                .map(|(_, _, _, line)| line.width())
                .max()
                .unwrap_or(0);
            let max_scroll = max_width.saturating_sub(usize::from(line_width));
            self.horizontal = self
                .horizontal
                .min(u16::try_from(max_scroll).unwrap_or(u16::MAX));
            let heading_style = if self.display.color {
                Style::new().fg(Color::White).bg(Color::Indexed(236)).add_modifier(Modifier::BOLD)
            } else {
                Style::new().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            };
            frame.render_widget(
                Paragraph::new(columns.heading()).style(heading_style).scroll((0, self.horizontal)),
                Rect::new(header.x + 2, header.y, line_width, 1),
            );
            for (y, (selected, matched, excluded, line)) in lines.into_iter().enumerate() {
                let y = body.y + y as u16;
                let marker = match (selected, matched, excluded) {
                    (true, true, _) => ">*",
                    (true, false, _) => ">",
                    (_, true, _) => "*",
                    (_, _, true) => ".",
                    _ => " ",
                };
                frame.render_widget(Paragraph::new(marker), Rect::new(body.x, y, 2, 1));
                let mut paragraph = Paragraph::new(line).scroll((0, self.horizontal));
                if selected {
                    paragraph = paragraph.style(Style::new().add_modifier(Modifier::REVERSED));
                } else if excluded {
                    paragraph = paragraph.style(Style::new().add_modifier(Modifier::DIM));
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
