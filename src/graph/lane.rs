use std::collections::{HashMap, HashSet};

use crate::{
    domain::{BoundaryReason, History, HistoryLimit, ObjectId},
    error::Error,
    graph::model::{Edge, End, Endpoint, Layout, Node, Route},
};

const MAX_LANES: usize = 256;
const MAX_PRIMITIVES: usize = 2_000_000;
const LANE_LIMIT: &str = "more than 256 Git graph lanes; try a smaller --limit";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BoundaryKey<'a> {
    Known(&'a ObjectId, BoundaryReason),
    Unknown(usize, BoundaryReason),
}

#[derive(Default)]
struct Lanes {
    slots: Vec<Option<Endpoint>>,
    active: HashMap<Endpoint, usize>,
    width: usize,
}

impl Lanes {
    fn take(&mut self, endpoint: Endpoint) -> Result<usize, Error> {
        let lane = self
            .active
            .remove(&endpoint)
            .ok_or(Error::CorruptData("graph target was not allocated"))?;
        self.slots[lane] = None;
        Ok(lane)
    }

    fn allocate(&mut self, endpoint: Endpoint, preferred: Option<usize>) -> Result<usize, Error> {
        let lane = preferred
            .filter(|i| self.slots.get(*i).is_some_and(Option::is_none))
            .or_else(|| self.slots.iter().position(Option::is_none))
            .unwrap_or(self.slots.len());
        if lane >= MAX_LANES {
            return Err(Error::ResourceLimit(LANE_LIMIT));
        }
        if lane == self.slots.len() {
            self.slots.push(None);
        }
        self.slots[lane] = Some(endpoint);
        self.active.insert(endpoint, lane);
        self.width = self.width.max(lane + 1);
        Ok(lane)
    }

    fn trim(&mut self) {
        while self.slots.last() == Some(&None) {
            self.slots.pop();
        }
    }
}

/// Allocate stable lane positions without choosing rendering glyphs. Commit
/// indices are those from `history.commits`; no presentation or Git calls.
pub fn layout(history: &History) -> Result<Layout, Error> {
    if history.commits.len() > HistoryLimit::MAX as usize
        || history.boundaries.len() > MAX_PRIMITIVES
    {
        return Err(Error::ResourceLimit(
            "Git graph model exceeds its input budget",
        ));
    }
    if history.index.len() != history.commits.len() {
        return Err(Error::CorruptData("invalid graph commit index"));
    }

    let mut boundaries = HashMap::new();
    for boundary in &history.boundaries {
        let child = *history
            .index
            .get(&boundary.child)
            .ok_or(Error::CorruptData("boundary child missing from graph"))?;
        if boundaries
            .insert((child, boundary.target.as_ref()), boundary.reason)
            .is_some()
        {
            return Err(Error::CorruptData("duplicate graph boundary"));
        }
    }

    let mut lanes = Lanes::default();
    let mut nodes = Vec::with_capacity(history.commits.len());
    let mut ends = Vec::new();
    let mut end_ids = HashMap::new();
    let mut edges = Vec::new();
    let mut used = 0;

    for (index, commit) in history.commits.iter().enumerate() {
        if history.index.get(&commit.id) != Some(&index) {
            return Err(Error::CorruptData("mismatched graph commit index"));
        }
        let current = Endpoint::Commit(index);
        let incoming = lanes.active.contains_key(&current);
        if !incoming {
            lanes.allocate(current, None)?;
        }
        let column = lanes.take(current)?;
        let continuing: Vec<_> = lanes
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, item)| item.is_some().then_some(i))
            .collect();
        used += continuing.len() + 1;
        let mut routes = Vec::new();

        let mut unique = HashSet::new();
        for parent in commit
            .parents
            .iter()
            .map(Some)
            .chain(boundaries.contains_key(&(index, None)).then_some(None))
        {
            if !unique.insert(parent) {
                continue;
            }
            used += 1;
            if used > MAX_PRIMITIVES {
                return Err(Error::ResourceLimit(
                    "Git graph model exceeds its primitive budget",
                ));
            }
            let endpoint = if let Some(target) = parent.and_then(|p| history.index.get(p)) {
                if *target <= index || *target >= history.commits.len() {
                    return Err(Error::CorruptData("non-topological graph parent"));
                }
                Endpoint::Commit(*target)
            } else {
                let reason = boundaries
                    .remove(&(index, parent))
                    .ok_or(Error::CorruptData("graph parent has no boundary"))?;
                let key = match parent {
                    Some(id) => BoundaryKey::Known(id, reason),
                    None => BoundaryKey::Unknown(index, reason),
                };
                let end = *end_ids.entry(key).or_insert_with(|| {
                    let pos = ends.len();
                    ends.push(End {
                        lane: 0,
                        target: parent.cloned(),
                        reason,
                    });
                    pos
                });
                Endpoint::Boundary(end)
            };

            let (lane, joins) = match lanes.active.get(&endpoint) {
                Some(lane) => (*lane, true),
                None => (
                    lanes.allocate(endpoint, routes.is_empty().then_some(column))?,
                    false,
                ),
            };
            if let Endpoint::Boundary(id) = endpoint {
                ends[id].lane = lane;
            }
            routes.push(Route {
                endpoint,
                lane,
                joins,
            });
            edges.push(Edge {
                child: index,
                endpoint,
            });
        }
        if used > MAX_PRIMITIVES {
            return Err(Error::ResourceLimit(
                "Git graph model exceeds its primitive budget",
            ));
        }
        nodes.push(Node {
            lane: column,
            incoming,
            continuing,
            routes,
        });
        lanes.trim();
    }

    if !boundaries.is_empty()
        || lanes
            .active
            .keys()
            .any(|end| matches!(end, Endpoint::Commit(_)))
    {
        return Err(Error::CorruptData(
            "graph ended with unresolved commit targets",
        ));
    }
    Ok(Layout {
        nodes,
        edges,
        ends,
        width: lanes.width,
    })
}
