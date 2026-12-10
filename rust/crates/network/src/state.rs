//! Network state, validation, application and flow computation.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use kod_core::CommandError;

use crate::flow::FlowGraph;
use crate::*;

/// Authoritative F-22 state. Only ordered collections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkState {
    pub(crate) mode: Mode,
    pub(crate) period: Period,
    pub(crate) next_node: NodeId,
    pub(crate) next_edge: EdgeId,
    pub(crate) nodes: BTreeMap<NodeId, Node>,
    pub(crate) edges: BTreeMap<EdgeId, Edge>,
    pub(crate) demands: BTreeMap<(NodeId, NodeId), u64>,
    pub(crate) spending: BTreeMap<PolityRef, Money>,
    pub(crate) report: FlowReport,
}

fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.into())
}

fn conflict(what: &str) -> CommandError {
    CommandError::Conflict(what.into())
}

fn unknown(what: &str) -> CommandError {
    CommandError::UnknownTarget(what.into())
}

fn check_amount(amount: u64) -> Result<(), CommandError> {
    if amount > MAX_CAPACITY {
        return Err(invalid("amount exceeds maximum"));
    }
    Ok(())
}

pub(crate) fn valid_period((year, month): Period) -> bool {
    (1..=12).contains(&month) && (-10_000..=10_000).contains(&year)
}

pub(crate) fn next_period((year, month): Period) -> Option<Period> {
    let next = if month == 12 {
        (year.checked_add(1)?, 1)
    } else {
        (year, month.checked_add(1)?)
    };
    valid_period(next).then_some(next)
}

pub(crate) fn cost(capacity: u64, kind: EdgeKind) -> Money {
    // capacity ≤ 2 × 10^12, unit cost ≤ 8: no overflow.
    Money::try_from(capacity).unwrap_or(Money::MAX) * kind.unit_cost()
}

impl NetworkState {
    /// Empty network in `mode`, starting at `period`.
    pub fn new(mode: Mode, period: Period) -> Result<Self, CommandError> {
        if !valid_period(period) {
            return Err(invalid("period"));
        }
        Ok(Self {
            mode,
            period,
            next_node: 1,
            next_edge: 1,
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
            demands: BTreeMap::new(),
            spending: BTreeMap::new(),
            report: FlowReport::default(),
        })
    }

    /// Game mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Current (open) month.
    pub fn period(&self) -> Period {
        self.period
    }

    /// Nodes by ID.
    pub fn nodes(&self) -> &BTreeMap<NodeId, Node> {
        &self.nodes
    }

    /// Edges by ID.
    pub fn edges(&self) -> &BTreeMap<EdgeId, Edge> {
        &self.edges
    }

    /// Transport demands by `(from, to)`.
    pub fn demands(&self) -> &BTreeMap<(NodeId, NodeId), u64> {
        &self.demands
    }

    /// Accumulated construction and maintenance spending per polity.
    pub fn spending(&self) -> &BTreeMap<PolityRef, Money> {
        &self.spending
    }

    /// Latest flow report.
    pub fn flows(&self) -> &FlowReport {
        &self.report
    }

    /// Whether a kind first available in year `from` is unlocked under the
    /// current mode and period.
    fn unlocked(&self, from: i32) -> bool {
        self.mode == Mode::Sandbox || self.period.0 >= from
    }

    /// Whether an edge kind may be built now.
    pub fn edge_available(&self, kind: EdgeKind) -> bool {
        self.unlocked(kind.available_from())
    }

    /// Whether a node kind may be placed now.
    pub fn node_available(&self, kind: NodeKind) -> bool {
        self.unlocked(kind.available_from())
    }

    fn node(&self, id: NodeId) -> Result<&Node, CommandError> {
        self.nodes.get(&id).ok_or_else(|| unknown("node"))
    }

    fn edge(&self, id: EdgeId) -> Result<&Edge, CommandError> {
        self.edges.get(&id).ok_or_else(|| unknown("edge"))
    }

    /// Side-effect-free validation.
    pub fn validate(&self, c: &NetworkCommand) -> Result<(), CommandError> {
        use NetworkCommand as C;
        match c {
            C::AddNode { node } => {
                if node.polity == 0 {
                    return Err(invalid("polity must be > 0"));
                }
                if node.name.trim().is_empty() || node.name.chars().count() > MAX_NAME_CHARS {
                    return Err(invalid("name"));
                }
                for amount in [
                    node.power_supply,
                    node.power_demand,
                    node.water_supply,
                    node.water_demand,
                ] {
                    check_amount(amount)?;
                }
                if (node.power_supply > 0 && node.kind.supplies() != Some(Network::Power))
                    || (node.water_supply > 0 && node.kind.supplies() != Some(Network::Water))
                {
                    return Err(invalid("node kind cannot supply this network"));
                }
                if !self.node_available(node.kind) {
                    return Err(conflict("technology not yet available"));
                }
                if self.next_node == NodeId::MAX {
                    return Err(conflict("node IDs exhausted"));
                }
            }
            C::Build {
                kind,
                from,
                to,
                capacity,
            } => {
                if from == to {
                    return Err(invalid("edge needs two different nodes"));
                }
                let (a, b) = (self.node(*from)?, self.node(*to)?);
                if *capacity == 0 {
                    return Err(invalid("capacity must be > 0"));
                }
                check_amount(*capacity)?;
                if let Some(required) = kind.endpoint()
                    && (a.kind != required || b.kind != required)
                {
                    return Err(invalid("endpoint kind does not match edge kind"));
                }
                if !self.edge_available(*kind) {
                    return Err(conflict("technology not yet available"));
                }
                if self.next_edge == EdgeId::MAX {
                    return Err(conflict("edge IDs exhausted"));
                }
            }
            C::Expand { edge, capacity } => {
                let e = self.edge(*edge)?;
                if *capacity == 0 {
                    return Err(invalid("capacity must be > 0"));
                }
                check_amount(e.capacity.saturating_add(*capacity))?;
                if !self.edge_available(e.kind) {
                    return Err(conflict("technology not yet available"));
                }
            }
            C::SetOpen { edge, .. } | C::SetMaintenance { edge, .. } => {
                self.edge(*edge)?;
            }
            C::SetDemand { from, to, amount } => {
                if from == to {
                    return Err(invalid("demand needs two different nodes"));
                }
                self.node(*from)?;
                self.node(*to)?;
                check_amount(*amount)?;
            }
            C::SetUtility {
                node,
                network,
                supply,
                demand,
            } => {
                let n = self.node(*node)?;
                if *network == Network::Transport {
                    return Err(invalid("utility network must be power or water"));
                }
                check_amount(*supply)?;
                check_amount(*demand)?;
                if *supply > 0 && n.kind.supplies() != Some(*network) {
                    return Err(invalid("node kind cannot supply this network"));
                }
            }
            C::AdvanceMonth { period } => {
                if *period != self.period {
                    return Err(conflict("period is not the open month"));
                }
                next_period(*period).ok_or_else(|| invalid("period"))?;
            }
        }
        Ok(())
    }

    fn charge(&mut self, polity: PolityRef, amount: Money) {
        let total = self.spending.entry(polity).or_insert(0);
        *total = total.saturating_add(amount);
    }

    /// Validates and applies a command outside the kernel (no clock: the
    /// month close checks the open period only). Returns the events.
    pub fn execute(&mut self, c: &NetworkCommand) -> Result<Vec<NetworkEvent>, CommandError> {
        self.validate(c)?;
        let mut events = Vec::new();
        self.apply(c, &mut events);
        Ok(events)
    }

    /// Applies a validated command and recomputes flows.
    pub(crate) fn apply(&mut self, c: &NetworkCommand, events: &mut Vec<NetworkEvent>) {
        use NetworkCommand as C;
        match c {
            C::AddNode { node } => {
                let id = self.next_node;
                self.next_node += 1;
                self.nodes.insert(id, node.clone());
                events.push(NetworkEvent::NodeAdded { node: id });
            }
            C::Build {
                kind,
                from,
                to,
                capacity,
            } => {
                let id = self.next_edge;
                self.next_edge += 1;
                let polity = self.nodes[from].polity;
                let cost = cost(*capacity, *kind);
                self.edges.insert(
                    id,
                    Edge {
                        kind: *kind,
                        from: *from,
                        to: *to,
                        capacity: *capacity,
                        condition: FULL_CONDITION,
                        open: true,
                        maintained: true,
                    },
                );
                self.charge(polity, cost);
                events.push(NetworkEvent::Built {
                    edge: id,
                    polity,
                    cost,
                });
            }
            C::Expand { edge, capacity } => {
                let e = self.edges.get_mut(edge).expect("validated");
                e.capacity += *capacity;
                let (kind, total, polity) = (e.kind, e.capacity, self.nodes[&e.from].polity);
                let cost = cost(*capacity, kind);
                self.charge(polity, cost);
                events.push(NetworkEvent::Expanded {
                    edge: *edge,
                    capacity: total,
                    cost,
                });
            }
            C::SetOpen { edge, open } => {
                self.edges.get_mut(edge).expect("validated").open = *open;
                events.push(NetworkEvent::OpenChanged {
                    edge: *edge,
                    open: *open,
                });
            }
            C::SetMaintenance { edge, maintained } => {
                self.edges.get_mut(edge).expect("validated").maintained = *maintained;
                events.push(NetworkEvent::MaintenanceChanged {
                    edge: *edge,
                    maintained: *maintained,
                });
            }
            C::SetDemand { from, to, amount } => {
                if *amount == 0 {
                    self.demands.remove(&(*from, *to));
                } else {
                    self.demands.insert((*from, *to), *amount);
                }
                events.push(NetworkEvent::DemandChanged {
                    from: *from,
                    to: *to,
                    amount: *amount,
                });
            }
            C::SetUtility {
                node,
                network,
                supply,
                demand,
            } => {
                let n = self.nodes.get_mut(node).expect("validated");
                if *network == Network::Power {
                    (n.power_supply, n.power_demand) = (*supply, *demand);
                } else {
                    (n.water_supply, n.water_demand) = (*supply, *demand);
                }
                events.push(NetworkEvent::UtilityChanged {
                    node: *node,
                    network: *network,
                });
            }
            C::AdvanceMonth { period } => {
                let mut total: Money = 0;
                let mut charges: Vec<(PolityRef, Money)> = Vec::new();
                for e in self.edges.values_mut() {
                    if e.maintained {
                        e.condition = (e.condition + REPAIR_PER_MONTH).min(FULL_CONDITION);
                        let c = e.maintenance_cost();
                        total = total.saturating_add(c);
                        charges.push((self.nodes[&e.from].polity, c));
                    } else {
                        e.condition = e.condition.saturating_sub(DECAY_PER_MONTH);
                    }
                }
                for (polity, c) in charges {
                    self.charge(polity, c);
                }
                self.period = next_period(*period).expect("validated");
                events.push(NetworkEvent::MonthClosed {
                    period: *period,
                    maintenance: total,
                });
            }
        }
        let before = std::mem::take(&mut self.report.bottlenecks);
        self.recompute();
        for edge in self.report.bottlenecks.difference(&before) {
            events.push(NetworkEvent::Bottleneck { edge: *edge });
        }
    }

    /// Nodes reachable from `start` over edges of `network` with usable capacity.
    pub fn reachable(&self, start: NodeId, network: Network) -> BTreeSet<NodeId> {
        let mut seen = BTreeSet::new();
        if !self.nodes.contains_key(&start) {
            return seen;
        }
        let mut adj: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for e in self.edges.values() {
            if e.kind.network() == network && e.effective_capacity() > 0 {
                adj.entry(e.from).or_default().push(e.to);
                adj.entry(e.to).or_default().push(e.from);
            }
        }
        seen.insert(start);
        let mut queue = VecDeque::from([start]);
        while let Some(u) = queue.pop_front() {
            for v in adj.get(&u).into_iter().flatten() {
                if seen.insert(*v) {
                    queue.push_back(*v);
                }
            }
        }
        seen
    }

    /// Recomputes all flows from the current state.
    pub(crate) fn recompute(&mut self) {
        let index: BTreeMap<NodeId, usize> = self
            .nodes
            .keys()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        let mut report = FlowReport::default();

        // Transport: one demand after another over the remaining capacity.
        let transport: Vec<(EdgeId, &Edge)> = self
            .edges
            .iter()
            .filter(|(_, e)| e.kind.network() == Network::Transport)
            .map(|(id, e)| (*id, e))
            .collect();
        let mut used: BTreeMap<EdgeId, u64> = BTreeMap::new();
        for (&(from, to), &amount) in &self.demands {
            let mut g = FlowGraph::new(index.len());
            let arcs: Vec<(EdgeId, usize)> = transport
                .iter()
                .map(|(id, e)| {
                    let rest = e.effective_capacity() - used.get(id).copied().unwrap_or(0);
                    (*id, g.undirected(index[&e.from], index[&e.to], rest))
                })
                .collect();
            let s = g.supply(index[&from], amount);
            g.demand(index[&to], amount);
            g.solve();
            for (id, arc) in arcs {
                let f = g.edge_flow(arc);
                if f > 0 {
                    *used.entry(id).or_insert(0) += f;
                }
            }
            report.transport.insert((from, to), g.terminal_flow(s));
        }
        report.edge_flow.extend(used);

        // Utilities: one supply-to-demand flow per network.
        for network in [Network::Power, Network::Water] {
            let mut g = FlowGraph::new(index.len());
            let arcs: Vec<(EdgeId, usize)> = self
                .edges
                .iter()
                .filter(|(_, e)| e.kind.network() == network)
                .map(|(id, e)| {
                    (
                        *id,
                        g.undirected(index[&e.from], index[&e.to], e.effective_capacity()),
                    )
                })
                .collect();
            let mut sinks = Vec::new();
            for (id, n) in &self.nodes {
                let (supply, demand) = if network == Network::Power {
                    (n.power_supply, n.power_demand)
                } else {
                    (n.water_supply, n.water_demand)
                };
                if supply > 0 {
                    g.supply(index[id], supply);
                }
                if demand > 0 {
                    sinks.push((*id, g.demand(index[id], demand)));
                }
            }
            g.solve();
            for (id, arc) in arcs {
                let f = g.edge_flow(arc);
                if f > 0 {
                    report.edge_flow.insert(id, f);
                }
            }
            let served = if network == Network::Power {
                &mut report.power
            } else {
                &mut report.water
            };
            for (id, t) in sinks {
                served.insert(id, g.terminal_flow(t));
            }
        }

        for (id, flow) in &report.edge_flow {
            let cap = self.edges[id].effective_capacity();
            if cap > 0
                && u128::from(*flow) * 100 >= u128::from(cap) * u128::from(BOTTLENECK_PERCENT)
            {
                report.bottlenecks.insert(*id);
            }
        }
        self.report = report;
    }
}

/// Seed fixture: two cities joined by road and rail, two ports, a power
/// plant and a waterworks in 1936 (Realism), with transport, power and water
/// demand. The rail link is a bottleneck.
pub fn seed_fixture() -> NetworkState {
    use NetworkCommand as C;
    let mut s = NetworkState::new(Mode::Realism, (1936, 1)).expect("valid period");
    let node = |kind, name: &str| Node {
        kind,
        polity: 1,
        settlement: 0,
        name: name.into(),
        power_supply: 0,
        power_demand: 0,
        water_supply: 0,
        water_demand: 0,
    };
    let commands = [
        C::AddNode {
            node: node(NodeKind::Settlement, "Hauptstadt"),
        },
        C::AddNode {
            node: node(NodeKind::Settlement, "Industriestadt"),
        },
        C::AddNode {
            node: node(NodeKind::Port, "Westhafen"),
        },
        C::AddNode {
            node: node(NodeKind::Port, "Osthafen"),
        },
        C::AddNode {
            node: node(NodeKind::PowerPlant, "Kraftwerk"),
        },
        C::AddNode {
            node: node(NodeKind::Waterworks, "Wasserwerk"),
        },
        C::Build {
            kind: EdgeKind::Road,
            from: 1,
            to: 2,
            capacity: 400,
        },
        C::Build {
            kind: EdgeKind::Rail,
            from: 1,
            to: 2,
            capacity: 1200,
        },
        C::Build {
            kind: EdgeKind::Road,
            from: 2,
            to: 3,
            capacity: 800,
        },
        C::Build {
            kind: EdgeKind::SeaLane,
            from: 3,
            to: 4,
            capacity: 5000,
        },
        C::Build {
            kind: EdgeKind::PowerLine,
            from: 5,
            to: 1,
            capacity: 300,
        },
        C::Build {
            kind: EdgeKind::PowerLine,
            from: 5,
            to: 2,
            capacity: 200,
        },
        C::Build {
            kind: EdgeKind::WaterMain,
            from: 6,
            to: 1,
            capacity: 250,
        },
        C::SetUtility {
            node: 5,
            network: Network::Power,
            supply: 450,
            demand: 0,
        },
        C::SetUtility {
            node: 1,
            network: Network::Power,
            supply: 0,
            demand: 250,
        },
        C::SetUtility {
            node: 2,
            network: Network::Power,
            supply: 0,
            demand: 220,
        },
        C::SetUtility {
            node: 6,
            network: Network::Water,
            supply: 300,
            demand: 0,
        },
        C::SetUtility {
            node: 1,
            network: Network::Water,
            supply: 0,
            demand: 200,
        },
        C::SetDemand {
            from: 1,
            to: 2,
            amount: 1500,
        },
        C::SetDemand {
            from: 2,
            to: 4,
            amount: 600,
        },
    ];
    let mut events = Vec::new();
    for c in &commands {
        s.validate(c).expect("fixture command is valid");
        s.apply(c, &mut events);
    }
    s
}
