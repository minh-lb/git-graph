use crate::{error::Error, graph::model::Layout};

const MAX_CELLS: usize = 2_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Commit(usize),
    Connector,
    Boundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Node {
        up: bool,
        down: bool,
    },
    Boundary(usize),
    Vertical,
    Horizontal,
    Turn {
        up: bool,
        down: bool,
        right: bool,
    },
    /// Two independent paths, one vertical and one horizontal.
    Crossing,
}

impl Cell {
    pub fn up(self) -> bool {
        match self {
            Self::Node { up, .. } | Self::Turn { up, .. } => up,
            Self::Boundary(_) | Self::Vertical | Self::Crossing => true,
            _ => false,
        }
    }

    pub fn down(self) -> bool {
        match self {
            Self::Node { down, .. } | Self::Turn { down, .. } => down,
            Self::Vertical | Self::Crossing => true,
            _ => false,
        }
    }

    pub fn left(self) -> bool {
        matches!(
            self,
            Self::Horizontal | Self::Crossing | Self::Turn { right: false, .. }
        )
    }

    pub fn right(self) -> bool {
        matches!(
            self,
            Self::Horizontal | Self::Crossing | Self::Turn { right: true, .. }
        )
    }

    pub fn glyph(self, ascii: bool) -> char {
        match self {
            Self::Empty => ' ',
            Self::Node { .. } => {
                if ascii {
                    '*'
                } else {
                    '●'
                }
            }
            Self::Boundary(_) => {
                if ascii {
                    ':'
                } else {
                    '┆'
                }
            }
            Self::Vertical => {
                if ascii {
                    '|'
                } else {
                    '│'
                }
            }
            Self::Horizontal => {
                if ascii {
                    '-'
                } else {
                    '─'
                }
            }
            Self::Crossing => {
                if ascii {
                    'x'
                } else {
                    '╳'
                }
            }
            Self::Turn { .. } if ascii => '+',
            Self::Turn { up, down, right } => match (up, down, right) {
                (true, true, true) => '├',
                (true, true, false) => '┤',
                (true, false, true) => '└',
                (true, false, false) => '┘',
                (_, true, true) => '┌',
                (_, true, false) => '┐',
                _ => '─',
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub cells: Vec<Cell>,
}

/// Emit one horizontal route per connector row. The commit lane fans out
/// until the last horizontal route; earlier destinations remain connected
/// vertically without joining subsequent routes crossing their columns.
pub fn route(layout: &Layout) -> Result<Vec<Row>, Error> {
    let mut rows = Vec::new();
    let mut remaining = MAX_CELLS;
    let mut push = |kind, mut cells: Vec<Cell>| -> Result<(), Error> {
        while cells.last() == Some(&Cell::Empty) {
            cells.pop();
        }
        remaining = remaining
            .checked_sub(cells.len().max(1))
            .ok_or(Error::ResourceLimit(
                "Git graph exceeds its routing budget; try a smaller --limit",
            ))?;
        cells.shrink_to_fit();
        rows.push(Row { kind, cells });
        Ok(())
    };

    for (index, node) in layout.nodes.iter().enumerate() {
        let mut lanes = vec![Cell::Empty; layout.width];
        for &col in &node.continuing {
            lanes[col] = Cell::Vertical;
        }
        let mut cells = lanes.clone();
        cells[node.lane] = Cell::Node {
            up: node.incoming,
            down: !node.routes.is_empty(),
        };
        push(RowKind::Commit(index), cells)?;

        let straight = node.routes.iter().any(|r| r.lane == node.lane);
        let mut horizontal = node
            .routes
            .iter()
            .filter(|r| r.lane != node.lane)
            .peekable();
        while let Some(target) = horizontal.next() {
            let mut cells = lanes.clone();
            let right = target.lane > node.lane;
            cells[node.lane] = Cell::Turn {
                up: true,
                down: straight || horizontal.peek().is_some(),
                right,
            };
            cells[target.lane] = Cell::Turn {
                up: target.joins,
                down: true,
                right: !right,
            };
            let first = node.lane.min(target.lane);
            let last = node.lane.max(target.lane);
            for cell in &mut cells[first + 1..last] {
                *cell = if *cell == Cell::Vertical {
                    Cell::Crossing
                } else {
                    Cell::Horizontal
                };
            }
            push(RowKind::Connector, cells)?;
            lanes[target.lane] = Cell::Vertical;
        }
    }
    if !layout.ends.is_empty() {
        let mut cells = vec![Cell::Empty; layout.width];
        for (index, end) in layout.ends.iter().enumerate() {
            cells[end.lane] = Cell::Boundary(index);
        }
        push(RowKind::Boundary, cells)?;
    }

    Ok(rows)
}
