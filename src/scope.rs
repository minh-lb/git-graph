use crate::{
    domain::{RefKind, Reference, Scope},
    plain::safe_line,
};

struct Entry {
    scope: Scope,
    label: String,
    normalized: String,
    active: bool,
}

pub(crate) struct Picker {
    entries: Vec<Entry>,
    matches: Vec<usize>,
    selected: usize,
    pub(crate) query: String,
}

impl Picker {
    pub(crate) fn new(refs: &[Reference], current: &Scope) -> Self {
        let entry = |scope: Scope, label: String, active| Entry {
            normalized: label.to_lowercase(),
            scope,
            label,
            active,
        };
        let mut entries = vec![
            entry(Scope::Head, "HEAD".into(), *current == Scope::Head),
            entry(Scope::All, "All refs".into(), *current == Scope::All),
        ];
        for reference in refs {
            let (prefix, kind): (&[u8], &str) = match reference.kind {
                RefKind::Local => (b"refs/heads/", "local"),
                RefKind::Remote => (b"refs/remotes/", "remote"),
                RefKind::Tag => continue,
            };
            let short = reference
                .name
                .strip_prefix(prefix)
                .unwrap_or(&reference.name);
            let name = match std::str::from_utf8(short) {
                Ok(name) => safe_line(name, 180),
                Err(_) => short.escape_ascii().take(180).map(char::from).collect(),
            };
            let active = matches!(current, Scope::Branch(chosen) if *chosen == reference.name || chosen == short);
            entries.push(entry(
                Scope::Branch(reference.name.clone()),
                format!("[{kind}] {name}"),
                active,
            ));
        }
        let selected = entries.iter().position(|entry| entry.active).unwrap_or(0);
        let matches = (0..entries.len()).collect();
        Self {
            entries,
            matches,
            selected,
            query: String::new(),
        }
    }

    pub(crate) fn selected(&self) -> Option<Scope> {
        self.matches
            .get(self.selected)
            .map(|&i| self.entries[i].scope.clone())
    }

    pub(crate) fn move_by(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.matches.len().saturating_sub(1));
    }

    pub(crate) fn push(&mut self, c: char) {
        if !c.is_control() && self.query.len() < 240 {
            self.query.push(c);
            self.filter();
        }
    }

    pub(crate) fn pop(&mut self) {
        self.query.pop();
        self.filter();
    }

    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        self.matches = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| entry.normalized.contains(&query).then_some(i))
            .collect();
        self.selected = 0;
    }

    pub(crate) fn visible(&self, height: usize) -> impl Iterator<Item = (bool, bool, &str)> {
        let start = (self.selected + 1).saturating_sub(height);
        self.matches
            .iter()
            .enumerate()
            .skip(start)
            .take(height)
            .map(|(row, &index)| {
                let entry = &self.entries[index];
                (row == self.selected, entry.active, entry.label.as_str())
            })
    }
}
