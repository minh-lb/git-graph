use chrono::{Local, NaiveDate};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{domain::History, plain::safe_line};

#[derive(Clone, Default)]
pub(crate) struct Filter {
    pub author: String,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

impl Filter {
    pub(crate) fn parse(author: &str, from: &str, to: &str) -> Result<Self, &'static str> {
        fn date(input: &str) -> Result<Option<NaiveDate>, &'static str> {
            let input = input.trim();
            if input.is_empty() {
                return Ok(None);
            }
            let bytes = input.as_bytes();
            if bytes.len() != 10
                || !bytes.iter().enumerate().all(|(i, &ch)| {
                    if i == 4 || i == 7 {
                        ch == b'-'
                    } else {
                        ch.is_ascii_digit()
                    }
                })
            {
                return Err("Enter dates as YYYY-MM-DD.");
            }
            NaiveDate::parse_from_str(input, "%Y-%m-%d")
                .map(Some)
                .map_err(|_| "Enter a valid calendar date as YYYY-MM-DD.")
        }
        let from = date(from)?;
        let to = date(to)?;
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err("From date is after To date.");
        }
        Ok(Self {
            author: author.trim().to_owned(),
            from,
            to,
        })
    }

    pub(crate) fn active(&self) -> bool {
        !self.author.is_empty() || self.from.is_some() || self.to.is_some()
    }

    pub(crate) fn matches(&self, name: &str, email: &str, local_date: NaiveDate) -> bool {
        let needle = self.author.to_lowercase();
        (needle.is_empty()
            || name.to_lowercase().contains(&needle)
            || email.to_lowercase().contains(&needle))
            && self.from.is_none_or(|from| from <= local_date)
            && self.to.is_none_or(|to| to >= local_date)
    }

    pub(crate) fn eligibility(&self, history: &History) -> Vec<bool> {
        if !self.active() {
            return vec![true; history.commits.len()];
        }
        history
            .commits
            .iter()
            .map(|commit| {
                self.matches(
                    &commit.author,
                    &commit.email,
                    commit.authored_at.with_timezone(&Local).date_naive(),
                )
            })
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Search {
    hits: Vec<usize>,
}

impl Search {
    pub(crate) fn from_hits(hits: Vec<usize>) -> Self {
        Self { hits }
    }

    pub(crate) fn build(history: &History, allowed: &[bool], query: &str) -> Self {
        if query.is_empty() {
            return Self::default();
        }
        let needle = query.to_lowercase();
        let mut ref_matches = vec![false; history.commits.len()];
        for reference in &history.refs {
            if String::from_utf8_lossy(&reference.name)
                .to_lowercase()
                .contains(&needle)
            {
                if let Some(&index) = history.index.get(&reference.target) {
                    ref_matches[index] = true;
                }
            }
        }
        let hits = history
            .commits
            .iter()
            .enumerate()
            .filter_map(|(index, commit)| {
                (allowed[index]
                    && (ref_matches[index]
                        || commit.id.as_str().contains(&needle)
                        || [&commit.author, &commit.email, &commit.subject]
                            .iter()
                            .any(|text| text.to_lowercase().contains(&needle))))
                .then_some(index)
            })
            .collect();
        Self::from_hits(hits)
    }

    pub(crate) fn rank(&self, index: usize) -> Option<usize> {
        self.hits.binary_search(&index).ok().map(|i| i + 1)
    }

    pub(crate) fn len(&self) -> usize {
        self.hits.len()
    }

    pub(crate) fn step(&self, selected: Option<usize>, back: bool) -> Option<usize> {
        if back {
            selected
                .and_then(|current| {
                    let i = self.hits.partition_point(|&hit| hit < current);
                    i.checked_sub(1).and_then(|i| self.hits.get(i))
                })
                .or(self.hits.last())
        } else {
            selected
                .and_then(|current| {
                    self.hits
                        .get(self.hits.partition_point(|&hit| hit <= current))
                })
                .or(self.hits.first())
        }
        .copied()
    }
}

pub(crate) struct Text {
    content: String,
    cursor: usize,
}

impl Text {
    pub(crate) fn new(initial: &str) -> Self {
        Self {
            content: initial.to_owned(),
            cursor: initial.len(),
        }
    }

    pub(crate) fn value(&self) -> &str {
        &self.content
    }

    pub(crate) fn display(&self, focused: bool) -> String {
        let mut rendered = self.content.clone();
        if focused {
            rendered.insert(self.cursor, '|');
        }
        safe_line(&rendered, 241)
    }

    pub(crate) fn edit(&mut self, key: KeyEvent) {
        let previous = self.content[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(self.cursor, |(i, _)| i);
        let next = self.cursor
            + self.content[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key.code {
            KeyCode::Left => self.cursor = previous,
            KeyCode::Right => self.cursor = next,
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.content.len(),
            KeyCode::Backspace => {
                self.content.drain(previous..self.cursor);
                self.cursor = previous;
            }
            KeyCode::Delete => {
                self.content.drain(self.cursor..next);
            }
            KeyCode::Char(c)
                if !c.is_control()
                    && self.content.len() < 240
                    && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT) =>
            {
                self.content.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => {}
        }
    }
}
