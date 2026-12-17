use crate::graph::RowKind;

pub(crate) struct Viewport {
    positions: Vec<(usize, usize)>,
    rows: usize,
    selected: usize,
    top: usize,
    height: usize,
}

impl Viewport {
    pub(crate) fn new(kinds: &[RowKind]) -> Self {
        Self::filtered(kinds, &[])
    }

    pub(crate) fn filtered(kinds: &[RowKind], allowed: &[bool]) -> Self {
        Self {
            positions: kinds
                .iter()
                .enumerate()
                .filter_map(|(row, kind)| match kind {
                    RowKind::Commit(commit) if allowed.get(*commit).copied().unwrap_or(true) => {
                        Some((row, *commit))
                    }
                    _ => None,
                })
                .collect(),
            rows: kinds.len(),
            selected: 0,
            top: 0,
            height: 0,
        }
    }

    pub(crate) fn selected(&self) -> Option<usize> {
        self.positions.get(self.selected).map(|&(_, commit)| commit)
    }

    pub(crate) fn select_commit(&mut self, commit: usize) {
        if let Ok(index) = self
            .positions
            .binary_search_by_key(&commit, |&(_, item)| item)
        {
            self.selected = index;
            self.reveal();
        }
    }

    pub(crate) fn top(&self) -> usize {
        self.top
    }

    pub(crate) fn resize(&mut self, height: usize) {
        self.height = height;
        self.reveal();
    }

    pub(crate) fn offset_selection(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.positions.len().saturating_sub(1));
        self.reveal();
    }

    pub(crate) fn click(&mut self, screen_row: usize) {
        if screen_row < self.height {
            if let Ok(index) = self
                .positions
                .binary_search_by_key(&(self.top + screen_row), |&(row, _)| row)
            {
                self.selected = index;
                self.reveal();
            }
        }
    }

    fn reveal(&mut self) {
        if self.height == 0 {
            return;
        }
        if let Some(&(row, _)) = self.positions.get(self.selected) {
            self.top = self.top.min(row).max((row + 1).saturating_sub(self.height));
        }
        self.top = self.top.min(self.rows.saturating_sub(self.height));
    }
}
