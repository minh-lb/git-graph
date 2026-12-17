use crate::domain::{BoundaryReason, ObjectId};

/// A selectable commit row index or a terminal boundary in `Layout::ends`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    Commit(usize),
    Boundary(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub endpoint: Endpoint,
    /// Destination lane on the far side of this transition.
    pub lane: usize,
    /// True if this route joins a target that already has a running lane.
    pub joins: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub lane: usize,
    pub incoming: bool,
    /// Lanes active before and after this node, excluding its own lane.
    pub continuing: Vec<usize>,
    /// Distinct parent or boundary routes in input order.
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub lane: usize,
    pub target: Option<ObjectId>,
    pub reason: BoundaryReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub child: usize,
    pub endpoint: Endpoint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub ends: Vec<End>,
    pub width: usize,
}
