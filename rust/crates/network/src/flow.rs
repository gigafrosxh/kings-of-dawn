//! Deterministic Edmonds–Karp maximum flow on undirected capacity graphs.
//!
//! Each undirected edge of capacity `c` becomes a pair of arcs that are each
//! other's residual, so the net flow over the edge stays within `[-c, c]`.
//! Search order follows insertion order, which callers derive from ordered
//! maps; equal inputs therefore always yield equal flows.

use std::collections::VecDeque;

#[derive(Debug, Clone, Copy)]
struct Arc {
    to: usize,
    rev: usize,
    cap: u64,
}

/// Flow network over `n` vertices plus a super source and super sink.
#[derive(Debug, Clone)]
pub(crate) struct FlowGraph {
    adj: Vec<Vec<Arc>>,
    /// `(vertex, arc index)` of the forward arc of each undirected edge.
    edges: Vec<(usize, usize, u64)>,
    /// `(vertex, arc index, capacity)` of each source and sink arc.
    terminals: Vec<(usize, usize, u64)>,
    source: usize,
    sink: usize,
}

impl FlowGraph {
    /// Graph with `n` ordinary vertices.
    pub(crate) fn new(n: usize) -> Self {
        Self {
            adj: vec![Vec::new(); n + 2],
            edges: Vec::new(),
            terminals: Vec::new(),
            source: n,
            sink: n + 1,
        }
    }

    fn arc(&mut self, from: usize, to: usize, cap: u64, back: u64) -> usize {
        let i = self.adj[from].len();
        let j = self.adj[to].len();
        self.adj[from].push(Arc { to, rev: j, cap });
        self.adj[to].push(Arc {
            to: from,
            rev: i,
            cap: back,
        });
        i
    }

    /// Adds an undirected edge; returns its index for [`edge_flow`](Self::edge_flow).
    pub(crate) fn undirected(&mut self, a: usize, b: usize, cap: u64) -> usize {
        let i = self.arc(a, b, cap, cap);
        self.edges.push((a, i, cap));
        self.edges.len() - 1
    }

    /// Connects the super source to `v`; returns the terminal index.
    pub(crate) fn supply(&mut self, v: usize, cap: u64) -> usize {
        let s = self.source;
        let i = self.arc(s, v, cap, 0);
        self.terminals.push((s, i, cap));
        self.terminals.len() - 1
    }

    /// Connects `v` to the super sink; returns the terminal index.
    pub(crate) fn demand(&mut self, v: usize, cap: u64) -> usize {
        let t = self.sink;
        let i = self.arc(v, t, cap, 0);
        self.terminals.push((v, i, cap));
        self.terminals.len() - 1
    }

    /// Runs the maximum flow and returns its value.
    pub(crate) fn solve(&mut self) -> u64 {
        let mut total = 0u64;
        let n = self.adj.len();
        loop {
            let mut parent: Vec<Option<(usize, usize)>> = vec![None; n];
            let mut queue = VecDeque::from([self.source]);
            let mut seen = vec![false; n];
            seen[self.source] = true;
            while let Some(u) = queue.pop_front() {
                if u == self.sink {
                    break;
                }
                for (k, a) in self.adj[u].iter().enumerate() {
                    if a.cap > 0 && !seen[a.to] {
                        seen[a.to] = true;
                        parent[a.to] = Some((u, k));
                        queue.push_back(a.to);
                    }
                }
            }
            if !seen[self.sink] {
                return total;
            }
            let mut push = u64::MAX;
            let mut v = self.sink;
            while let Some((u, k)) = parent[v] {
                push = push.min(self.adj[u][k].cap);
                v = u;
            }
            let mut v = self.sink;
            while let Some((u, k)) = parent[v] {
                let Arc { to, rev, .. } = self.adj[u][k];
                self.adj[u][k].cap -= push;
                self.adj[to][rev].cap += push;
                v = u;
            }
            total = total.saturating_add(push);
        }
    }

    /// Absolute net flow over an undirected edge (at most its capacity).
    pub(crate) fn edge_flow(&self, edge: usize) -> u64 {
        let (v, i, cap) = self.edges[edge];
        cap.abs_diff(self.adj[v][i].cap)
    }

    /// Flow through a source or sink arc.
    pub(crate) fn terminal_flow(&self, terminal: usize) -> u64 {
        let (v, i, cap) = self.terminals[terminal];
        cap - self.adj[v][i].cap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottleneck_limits_flow_and_edges_stay_within_capacity() {
        // 0 —10— 1 —3— 2, plus 0 —2— 2.
        let mut g = FlowGraph::new(3);
        let a = g.undirected(0, 1, 10);
        let b = g.undirected(1, 2, 3);
        let c = g.undirected(0, 2, 2);
        let s = g.supply(0, 100);
        let t = g.demand(2, 100);
        assert_eq!(g.solve(), 5);
        assert_eq!(g.terminal_flow(s), 5);
        assert_eq!(g.terminal_flow(t), 5);
        assert_eq!((g.edge_flow(a), g.edge_flow(b), g.edge_flow(c)), (3, 3, 2));
    }

    #[test]
    fn undirected_edge_carries_reverse_direction() {
        let mut g = FlowGraph::new(2);
        let e = g.undirected(0, 1, 4);
        g.supply(1, 9);
        g.demand(0, 9);
        assert_eq!(g.solve(), 4);
        assert_eq!(g.edge_flow(e), 4);
    }
}
