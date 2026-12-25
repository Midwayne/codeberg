//! The resolved graph of one snapshot, built once on first use and shared by
//! every graph query on that snapshot.
//!
//! Nodes are small handles into the snapshot's sources, and each node keeps
//! its incoming and outgoing edges, so a query visits only the edges next to
//! the nodes it reaches instead of every edge in the project.

use super::{Builder, Edge};
use crate::index::{Chunk, Source};
use std::collections::HashMap;
use std::sync::Arc;

pub(super) const EDGE_KINDS: [&str; 6] = [
    "contains",
    "defines",
    "calls",
    "imports",
    "inherits",
    "references",
];

/// Where a node lives in its source.
#[derive(Clone, Copy)]
enum Slot {
    Chunk(u32),
    File,
    Module(u32),
}

#[derive(Clone, Copy)]
struct Node {
    source: u32,
    slot: Slot,
}

/// An edge between node indexes. `confidence` is NaN when unset.
struct Link {
    src: u32,
    dst: u32,
    line: u32,
    kind: u8,
    confidence: f64,
}

/// Edge indexes per node, ascending, stored contiguously.
#[derive(Default)]
struct Adjacency {
    offsets: Vec<u32>,
    edges: Vec<u32>,
}

impl Adjacency {
    fn new(nodes: usize, ends: impl Iterator<Item = u32> + Clone) -> Self {
        let mut offsets = vec![0u32; nodes + 1];

        for node in ends.clone() {
            offsets[node as usize + 1] += 1;
        }

        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }

        let mut next = offsets.clone();
        let mut edges = vec![0u32; ends.clone().count()];

        for (edge, node) in ends.enumerate() {
            edges[next[node as usize] as usize] = edge as u32;
            next[node as usize] += 1;
        }

        Self { offsets, edges }
    }

    fn of(&self, node: u32) -> &[u32] {
        let start = self.offsets[node as usize] as usize;
        let end = self.offsets[node as usize + 1] as usize;

        &self.edges[start..end]
    }
}

#[derive(Default)]
pub(in crate::index) struct Graph {
    sources: Vec<Arc<Source>>,
    nodes: Vec<Node>,
    // The first `listed` nodes are the graph's nodes; the rest are only
    // edge endpoints, such as a document chunk an import resolved to.
    listed: usize,
    links: Vec<Link>,
    incoming: Adjacency,
    outgoing: Adjacency,
    named: HashMap<String, Vec<u32>>,
}

/// Every chunk, file and module node by ID, as a handle into `sources`.
fn handles(sources: &[Arc<Source>]) -> HashMap<u64, Node> {
    let mut handles = HashMap::new();

    for (index, source) in sources.iter().enumerate() {
        let source_index = index as u32;
        let node = |slot| Node {
            source: source_index,
            slot,
        };

        for (position, chunk) in source.chunks.iter().enumerate() {
            handles.insert(chunk.id, node(Slot::Chunk(position as u32)));
        }
        for (position, module) in source.modules.iter().enumerate() {
            handles.insert(module.id, node(Slot::Module(position as u32)));
        }
        if let Some(file) = &source.file {
            handles.insert(file.id, node(Slot::File));
        }
    }

    handles
}

impl Graph {
    /// Freeze `builder`, whose chunks all belong to `sources`.
    pub(super) fn freeze(builder: Builder<'_>, sources: Vec<Arc<Source>>) -> Self {
        let handles = handles(&sources);
        let mut graph = Self {
            sources,
            ..Self::default()
        };
        let mut positions = HashMap::new();

        for node in &builder.nodes {
            graph.intern(node, &handles, &mut positions);
        }
        graph.listed = graph.nodes.len();

        for edge in &builder.edges {
            let link = Link {
                src: graph.intern(edge.src, &handles, &mut positions),
                dst: graph.intern(edge.dst, &handles, &mut positions),
                line: edge.line as u32,
                kind: EDGE_KINDS
                    .iter()
                    .position(|kind| *kind == edge.kind)
                    .unwrap_or(0) as u8,
                confidence: edge.confidence.unwrap_or(f64::NAN),
            };
            graph.links.push(link);
        }

        let count = graph.nodes.len();
        graph.incoming = Adjacency::new(count, graph.links.iter().map(|link| link.dst));
        graph.outgoing = Adjacency::new(count, graph.links.iter().map(|link| link.src));

        graph
    }

    /// The node index of `chunk`, adding it on first sight.
    fn intern(
        &mut self,
        chunk: &Chunk,
        handles: &HashMap<u64, Node>,
        positions: &mut HashMap<u64, u32>,
    ) -> u32 {
        if let Some(&position) = positions.get(&chunk.id) {
            return position;
        }

        let position = self.nodes.len() as u32;
        self.nodes.push(handles[&chunk.id]);
        self.named
            .entry(chunk.symbol.clone())
            .or_default()
            .push(position);
        positions.insert(chunk.id, position);

        position
    }

    pub(super) fn node(&self, index: u32) -> &Chunk {
        let node = self.nodes[index as usize];
        let source = &self.sources[node.source as usize];

        match node.slot {
            Slot::Chunk(position) => &source.chunks[position as usize],
            Slot::Module(position) => &source.modules[position as usize],
            Slot::File => source.file.as_ref().expect("file nodes have a file chunk"),
        }
    }

    /// Indexes of the graph's nodes, in build order.
    pub(super) fn listed(&self) -> impl Iterator<Item = u32> {
        0..self.listed as u32
    }

    /// The graph's nodes, in build order.
    pub(super) fn nodes(&self) -> impl Iterator<Item = &Chunk> {
        self.listed().map(|index| self.node(index))
    }

    pub(super) fn edge(&self, index: u32) -> Edge<'_> {
        let link = &self.links[index as usize];

        Edge {
            kind: EDGE_KINDS[link.kind as usize],
            src: self.node(link.src),
            dst: self.node(link.dst),
            line: link.line as usize,
            confidence: (!link.confidence.is_nan()).then_some(link.confidence),
        }
    }

    /// Every edge, in build order.
    pub(super) fn edges(&self) -> impl Iterator<Item = Edge<'_>> {
        (0..self.links.len() as u32).map(|index| self.edge(index))
    }

    /// Indexes of graph nodes and edge endpoints named `symbol`.
    pub(super) fn named(&self, symbol: &str) -> &[u32] {
        self.named.get(symbol).map_or(&[], Vec::as_slice)
    }

    pub(super) fn is_listed(&self, node: u32) -> bool {
        (node as usize) < self.listed
    }

    /// The `(src, dst)` node indexes of an edge.
    pub(super) fn ends(&self, edge: u32) -> (u32, u32) {
        let link = &self.links[edge as usize];

        (link.src, link.dst)
    }

    pub(super) fn kind(&self, edge: u32) -> &'static str {
        EDGE_KINDS[self.links[edge as usize].kind as usize]
    }

    /// Ascending indexes of edges ending at (`incoming`) or leaving
    /// (`outgoing`) any of `nodes`, without duplicates.
    pub(super) fn adjacent(
        &self,
        nodes: impl IntoIterator<Item = u32>,
        incoming: bool,
        outgoing: bool,
    ) -> Vec<u32> {
        let mut edges = Vec::new();

        for node in nodes {
            if incoming {
                edges.extend_from_slice(self.incoming.of(node));
            }
            if outgoing {
                edges.extend_from_slice(self.outgoing.of(node));
            }
        }

        edges.sort_unstable();
        edges.dedup();
        edges
    }
}
