use std::collections::BTreeSet;

use chrono::DateTime;
use git_graph::{
    domain::{Boundary, BoundaryReason, Commit, Head, History, ObjectFormat, ObjectId, Scope},
    error::Error,
    graph::{Cell, RowKind, layout, model::Endpoint, route},
};

fn id(index: usize) -> ObjectId {
    ObjectId::parse(&format!("{index:064x}"), ObjectFormat::Sha256).unwrap()
}

fn history(parents: &[&[usize]], boundaries: Vec<Boundary>) -> History {
    let commits: Vec<_> = parents
        .iter()
        .enumerate()
        .map(|(i, parents)| {
            let year = 2030 - (i % 20);
            let date =
                DateTime::parse_from_rfc3339(&format!("{year}-01-01T07:00:00+07:00")).unwrap();
            Commit {
                id: id(i),
                parents: parents.iter().copied().map(id).collect(),
                author: "Fixture".into(),
                email: "fixture@example.invalid".into(),
                authored_at: date,
                committed_at: date,
                subject: format!("Commit {i}"),
            }
        })
        .collect();
    let index = commits
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), i))
        .collect();
    History {
        scope: Scope::Head,
        head: if commits.is_empty() {
            Head::Unborn {
                branch: "refs/heads/main".into(),
            }
        } else {
            Head::Detached(id(0))
        },
        refs: Vec::new(),
        commits,
        index,
        boundaries,
        truncated: false,
    }
}

#[test]
fn deterministic_two_parent_merge_reuses_first_parent_and_joins_second() {
    // M -> A, B; A -> R; B -> R.
    let history = history(&[&[1, 2], &[3], &[3], &[]], Vec::new());
    let graph = layout(&history).unwrap();
    assert_eq!(graph, layout(&history).unwrap());
    assert_eq!(graph.width, 2);
    assert_eq!(
        graph.nodes.iter().map(|n| n.lane).collect::<Vec<_>>(),
        [0, 0, 1, 0]
    );
    assert_eq!(graph.nodes[1].continuing, [1]);
    assert_eq!(graph.nodes[2].continuing, [0]);
    assert!(graph.nodes[2].routes[0].joins);
    assert_eq!(
        graph
            .edges
            .iter()
            .map(|edge| (edge.child, edge.endpoint))
            .collect::<Vec<_>>(),
        [
            (0, Endpoint::Commit(1)),
            (0, Endpoint::Commit(2)),
            (1, Endpoint::Commit(3)),
            (2, Endpoint::Commit(3))
        ]
    );
}

#[test]
fn parent_order_is_independent_of_commit_row_order() {
    // M lists A then B, but B appears first in the row order.
    let history = history(&[&[2, 1], &[3], &[3], &[]], Vec::new());
    let graph = layout(&history).unwrap();
    assert_eq!(
        graph.nodes.iter().map(|n| n.lane).collect::<Vec<_>>(),
        [0, 1, 0, 1]
    );
    assert_eq!(graph.nodes[0].routes[0].endpoint, Endpoint::Commit(2));
    assert_eq!(graph.nodes[0].routes[1].endpoint, Endpoint::Commit(1));
}

#[test]
fn octopus_duplicate_parents_and_disconnected_root_do_not_create_extra_edges() {
    let history = history(&[&[2, 3, 4, 2], &[], &[], &[], &[]], Vec::new());
    let graph = layout(&history).unwrap();
    assert_eq!(graph.width, 4);
    assert_eq!(graph.edges.len(), 3);
    assert!(!graph.nodes[1].incoming);
    assert!(graph.nodes[1].routes.is_empty());
    assert_eq!(graph.nodes[1].continuing, [0, 1, 2]);
    assert_eq!(graph.nodes[1].lane, 3);
}

#[test]
fn limit_and_shallow_endpoints_are_not_nodes_and_do_not_invent_parents() {
    let history = history(
        &[&[1, 4], &[]],
        vec![
            Boundary {
                child: id(0),
                target: Some(id(4)),
                reason: BoundaryReason::Limit,
            },
            Boundary {
                child: id(1),
                target: None,
                reason: BoundaryReason::Shallow,
            },
        ],
    );
    let graph = layout(&history).unwrap();
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(graph.ends.len(), 2);
    assert_eq!(graph.ends[0].target, Some(id(4)));
    assert_eq!(graph.ends[1].target, None);
    assert_eq!(graph.ends[1].reason, BoundaryReason::Shallow);
    assert_eq!(graph.edges[2].endpoint, Endpoint::Boundary(1));
}

#[test]
fn missing_boundary_or_backwards_parent_is_an_error() {
    assert!(matches!(
        layout(&history(&[&[1]], Vec::new())),
        Err(Error::CorruptData(_))
    ));
    assert!(matches!(
        layout(&history(&[&[], &[0]], Vec::new())),
        Err(Error::CorruptData(_))
    ));
}

#[test]
fn lane_limit_fails_instead_of_omitting_routes() {
    for count in [256, 257] {
        let parents: Vec<_> = (1..=count).collect();
        let mut rows = vec![parents.as_slice()];
        rows.extend(std::iter::repeat_n([].as_slice(), count));
        let history = history(&rows, Vec::new());
        if count == 256 {
            let graph = layout(&history).unwrap();
            assert_eq!(graph.width, 256);
            assert_eq!(graph.edges.len(), 256);
        } else {
            assert!(matches!(layout(&history), Err(Error::ResourceLimit(_))));
        }
    }
}

/// Decode each row independently of Layout's routes/edges. Direction of
/// a horizontal path follows the last commit column, away from that node.
fn check_routing(history: &History) {
    let layout = layout(history).unwrap();
    let rows = route(&layout).unwrap();
    assert_eq!(rows, route(&layout).unwrap());
    let mut live = vec![BTreeSet::<usize>::new(); layout.width];
    let mut expected = vec![BTreeSet::new(); history.commits.len()];
    for (child, commit) in history.commits.iter().enumerate() {
        for parent in &commit.parents {
            if let Some(&index) = history.index.get(parent) {
                expected[index].insert(child);
            }
        }
    }
    let mut next_commit = 0;
    let mut source = 0;
    let mut seen_boundaries = BTreeSet::new();
    let mut unknown: BTreeSet<_> = history
        .boundaries
        .iter()
        .filter(|b| b.target.is_none())
        .map(|b| history.index[&b.child])
        .collect();
    for row in rows {
        let cells = row.cells;
        for (col, incoming) in live.iter().enumerate() {
            let cell = cells.get(col).copied().unwrap_or(Cell::Empty);
            assert_eq!(cell.up(), !incoming.is_empty(), "{:?} at {col}", row.kind);
            assert_eq!(
                cell.left(),
                col > 0 && cells.get(col - 1).is_some_and(|c| c.right())
            );
        }
        match row.kind {
            RowKind::Commit(index) => {
                assert_eq!(index, next_commit);
                next_commit += 1;
                source = cells
                    .iter()
                    .position(|c| matches!(c, Cell::Node { .. }))
                    .unwrap();
                assert_eq!(live[source], expected[index]);
                live[source].clear();
                if cells[source].down() {
                    live[source].insert(index);
                }
            }
            RowKind::Connector => {
                let right = cells[source].right();
                assert!(right ^ cells[source].left());
                let mut dest = source;
                loop {
                    dest = if right { dest + 1 } else { dest - 1 };
                    let cell = cells[dest];
                    if !(if right { cell.right() } else { cell.left() }) {
                        assert!(cell.down());
                        assert_ne!(cell, Cell::Crossing);
                        break;
                    }
                    assert!(matches!(cell, Cell::Horizontal | Cell::Crossing));
                }
                let routed = live[source].clone();
                if !cells[source].down() {
                    live[source].clear();
                }
                live[dest].extend(routed);
            }
            RowKind::Boundary => {
                for (col, cell) in cells.iter().enumerate() {
                    if let Cell::Boundary(index) = cell {
                        let end = &layout.ends[*index];
                        if end.target.is_some() {
                            let children = history
                                .boundaries
                                .iter()
                                .filter(|b| b.target == end.target && b.reason == end.reason)
                                .map(|b| history.index[&b.child])
                                .collect();
                            assert_eq!(live[col], children);
                        } else {
                            assert_eq!(live[col].len(), 1);
                            let child = *live[col].first().unwrap();
                            assert!(unknown.remove(&child));
                            assert!(history.boundaries.iter().any(|b| b.target.is_none()
                                && b.reason == end.reason
                                && history.index[&b.child] == child));
                        }
                        live[col].clear();
                        assert!(seen_boundaries.insert(*index));
                    }
                }
            }
        }
    }
    assert_eq!(next_commit, history.commits.len());
    assert_eq!(seen_boundaries.len(), layout.ends.len());
    assert!(unknown.is_empty());
    assert!(live.iter().all(BTreeSet::is_empty));
}

#[test]
fn routing_crosses_but_never_joins_intermediate_lanes() {
    let fixture = history(&[&[1, 2, 3], &[4, 3], &[4], &[4], &[], &[]], Vec::new());
    let rows = route(&layout(&fixture).unwrap()).unwrap();
    assert!(rows.iter().any(|r| r.cells.contains(&Cell::Crossing)));
    assert_eq!(Cell::Crossing.glyph(true), 'x');
    assert_eq!(Cell::Crossing.glyph(false), '╳');
    check_routing(&fixture);
}

#[test]
fn routing_preserves_known_and_unknown_boundaries() {
    let fixture = history(
        &[&[1, 3], &[3], &[]],
        vec![
            Boundary {
                child: id(0),
                target: Some(id(3)),
                reason: BoundaryReason::Limit,
            },
            Boundary {
                child: id(1),
                target: Some(id(3)),
                reason: BoundaryReason::Limit,
            },
            Boundary {
                child: id(2),
                target: None,
                reason: BoundaryReason::Shallow,
            },
        ],
    );
    check_routing(&fixture);
}

#[test]
fn routing_oracle_checks_120_seeded_dags() {
    for seed in 1u64..=120 {
        let mut state = seed;
        let n = (seed as usize * 37) % 100 + 1;
        let mut parents = vec![Vec::new(); n];
        for (child, row) in parents.iter_mut().enumerate() {
            for _ in 0..4 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                if child + 1 < n && state >> 61 > 2 {
                    row.push(child + 1 + ((state >> 32) as usize) % (n - child - 1));
                }
            }
        }
        let topology: Vec<_> = parents.iter().map(Vec::as_slice).collect();
        let fixture = history(&topology, Vec::new());
        if std::panic::catch_unwind(|| check_routing(&fixture)).is_err() {
            panic!("routing failed at seed {seed}: {parents:?}");
        }
    }
}

#[test]
fn routing_budget_rejects_sparse_rows_when_high_lane_stays_live() {
    let mut parents = vec![Vec::new(); 9_000];
    parents[0] = (1..=256).collect();
    for (i, row) in parents.iter_mut().enumerate().skip(256).take(9_000 - 257) {
        row.push(i + 1);
    }
    let topology: Vec<_> = parents.iter().map(Vec::as_slice).collect();
    let graph = layout(&history(&topology, Vec::new())).unwrap();
    assert_eq!(graph.width, 256);
    assert!(matches!(route(&graph), Err(Error::ResourceLimit(_))));
}
