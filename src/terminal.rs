use std::{
    io::{self, Stdout},
    time::Duration,
};

use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};

use crate::{error::Error, git::process::Cancellation};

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
}

fn translate(event: Event) -> Option<Action> {
    match event {
        Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                Some(Action::Interrupt)
            }
            KeyCode::Char('q') if key.modifiers.is_empty() => Some(Action::Quit),
            _ => None,
        },
        Event::Resize(_, _) => Some(Action::Redraw),
        _ => None,
    }
}

pub(crate) fn run(preview: &str, cancellation: &Cancellation) -> Result<(), Error> {
    let _guard = Guard::setup(apply).map_err(Error::Terminal)?;
    let mut terminal =
        Terminal::new(CrosstermBackend::new(io::stdout())).map_err(Error::Terminal)?;
    let mut redraw = true;
    loop {
        if cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if redraw {
            draw(&mut terminal, preview).map_err(Error::Terminal)?;
            redraw = false;
        }
        if event::poll(Duration::from_millis(100)).map_err(Error::Terminal)? {
            match translate(event::read().map_err(Error::Terminal)?) {
                Some(Action::Quit) => return Ok(()),
                Some(Action::Interrupt) => return Err(Error::Cancelled),
                Some(Action::Redraw) => redraw = true,
                None => {}
            }
        }
    }
}

fn draw(terminal: &mut Terminal<CrosstermBackend<Stdout>>, preview: &str) -> io::Result<()> {
    terminal.draw(|frame| {
        let [content, footer] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());
        frame.render_widget(Paragraph::new(preview), content);
        frame.render_widget(Paragraph::new("q: quit  ·  Ctrl-C: interrupt"), footer);
    })?;
    Ok(())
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
