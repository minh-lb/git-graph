use chrono::DateTime;
use git_graph::{
    domain::{Boundary, BoundaryReason, Commit, Head, History, ObjectFormat, ObjectId, Scope},
    error::Error,
    graph::{layout, model::Endpoint},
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
