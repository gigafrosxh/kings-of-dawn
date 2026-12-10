//! F-22 transport, energy and water networks (#32), schema 1.
//!
//! Nodes are junctions, settlements, ports, airports, power plants and
//! waterworks. Edges are roads, railways, canals, sea lanes, air routes, power
//! lines and water mains. Each edge has a capacity per month and a condition in
//! permille; the effective capacity is `capacity × condition / 1000`, or zero
//! while the edge is interrupted.
//!
//! Flows are recomputed after every accepted command and at each month end.
//! Transport demands between two nodes are routed one after another in key
//! order by maximum flow over the remaining capacity. Power and water each solve
//! one supply-to-demand flow over their own lines. Flow over an edge never
//! exceeds its effective capacity. An edge is a bottleneck when its flow
//! reaches 90 % of its effective capacity.
//!
//! The month end charges maintenance to the polity of each maintained edge's
//! first node and restores 20 permille of condition. Unmaintained edges lose
//! 10 permille. Construction and expansion are charged immediately.
//!
//! Current scope: technology prerequisites are provisional epoch years per
//! edge and node kind, because no shared technology state exists yet. Realism
//! enforces them, Sandbox does not. Costs are recorded per polity, not yet
//! posted to F-15 budgets. Settlement references are not checked against F-21.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod codec;
mod flow;
mod state;

pub use state::{NetworkState, seed_fixture};

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{ActorId, CommandError, Domain, TickContext};

/// F-05 polity identifier.
pub type PolityRef = u32;
/// F-21 settlement identifier (0 = none).
pub type SettlementRef = u32;
/// Network node identifier.
pub type NodeId = u32;
/// Network edge identifier.
pub type EdgeId = u32;
/// Money in integer hundredths.
pub type Money = i64;
/// Calendar year and month (1–12).
pub type Period = (i32, u8);

/// Largest capacity, supply or demand per month.
pub const MAX_CAPACITY: u64 = 1_000_000_000_000;

/// Longest node name in characters; covers F-21 settlement names
/// (at most 120 bytes) so every settlement can become a node (#254).
pub const MAX_NAME_CHARS: usize = 120;
/// Full condition in permille.
pub const FULL_CONDITION: u16 = 1000;
/// Monthly condition loss of an unmaintained edge, in permille.
pub const DECAY_PER_MONTH: u16 = 10;
/// Monthly condition gain of a maintained edge, in permille.
pub const REPAIR_PER_MONTH: u16 = 20;
/// Utilisation (percent) from which an edge counts as a bottleneck.
pub const BOTTLENECK_PERCENT: u64 = 90;

/// Game mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// Technology prerequisites apply.
    Realism,
    /// Every network kind is available.
    Sandbox,
}

/// Network layer an edge belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Network {
    /// Goods and passenger transport.
    Transport,
    /// Electric power.
    Power,
    /// Water supply.
    Water,
}

/// Infrastructure edge kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKind {
    /// Road.
    Road,
    /// Railway.
    Rail,
    /// Canal.
    Canal,
    /// Sea lane between two ports.
    SeaLane,
    /// Air route between two airports.
    AirRoute,
    /// Power line.
    PowerLine,
    /// Water main.
    WaterMain,
}

impl Network {
    /// Stable tag (0 transport, 1 power, 2 water).
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// Kind for a stable tag.
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Transport),
            1 => Some(Self::Power),
            2 => Some(Self::Water),
            _ => None,
        }
    }
}

impl EdgeKind {
    /// Stable tag (index in [`ALL`](Self::ALL)).
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// Kind for a stable tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        Self::ALL.get(usize::from(tag)).copied()
    }

    /// All kinds in stable order.
    pub const ALL: [EdgeKind; 7] = [
        Self::Road,
        Self::Rail,
        Self::Canal,
        Self::SeaLane,
        Self::AirRoute,
        Self::PowerLine,
        Self::WaterMain,
    ];

    /// Network layer.
    pub const fn network(self) -> Network {
        match self {
            Self::PowerLine => Network::Power,
            Self::WaterMain => Network::Water,
            _ => Network::Transport,
        }
    }

    /// Provisional first year of the required technology.
    pub const fn available_from(self) -> i32 {
        match self {
            Self::Road | Self::SeaLane => -3000,
            Self::Canal => -600,
            Self::WaterMain => 1800,
            Self::Rail => 1825,
            Self::PowerLine => 1882,
            Self::AirRoute => 1919,
        }
    }

    /// Construction cost per capacity unit, in hundredths.
    pub const fn unit_cost(self) -> Money {
        match self {
            Self::SeaLane => 1,
            Self::Road => 2,
            Self::AirRoute => 3,
            Self::PowerLine => 4,
            Self::WaterMain => 5,
            Self::Rail => 6,
            Self::Canal => 8,
        }
    }

    /// Node kind both endpoints must have, if any.
    pub const fn endpoint(self) -> Option<NodeKind> {
        match self {
            Self::SeaLane => Some(NodeKind::Port),
            Self::AirRoute => Some(NodeKind::Airport),
            _ => None,
        }
    }
}

/// Infrastructure node kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeKind {
    /// Junction without facilities.
    Junction,
    /// Settlement.
    Settlement,
    /// Port.
    Port,
    /// Airport.
    Airport,
    /// Power plant (may supply power).
    PowerPlant,
    /// Waterworks (may supply water).
    Waterworks,
}

impl NodeKind {
    /// All kinds in stable order.
    pub const ALL: [NodeKind; 6] = [
        Self::Junction,
        Self::Settlement,
        Self::Port,
        Self::Airport,
        Self::PowerPlant,
        Self::Waterworks,
    ];

    /// Stable tag (index in [`ALL`](Self::ALL)).
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// Kind for a stable tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        Self::ALL.get(usize::from(tag)).copied()
    }

    /// Provisional first year of the required technology.
    pub const fn available_from(self) -> i32 {
        match self {
            Self::Junction | Self::Settlement | Self::Port => -3000,
            Self::Waterworks => 1800,
            Self::PowerPlant => 1882,
            Self::Airport => 1919,
        }
    }

    /// Network this kind may supply.
    pub const fn supplies(self) -> Option<Network> {
        match self {
            Self::PowerPlant => Some(Network::Power),
            Self::Waterworks => Some(Network::Water),
            _ => None,
        }
    }
}

/// Network node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Kind.
    pub kind: NodeKind,
    /// Owning polity (> 0).
    pub polity: PolityRef,
    /// Linked F-21 settlement (0 = none).
    pub settlement: SettlementRef,
    /// Display name.
    pub name: String,
    /// Power generation capacity per month.
    pub power_supply: u64,
    /// Power demand per month.
    pub power_demand: u64,
    /// Water supply capacity per month.
    pub water_supply: u64,
    /// Water demand per month.
    pub water_demand: u64,
}

/// Network edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// Kind.
    pub kind: EdgeKind,
    /// First endpoint (its polity pays maintenance).
    pub from: NodeId,
    /// Second endpoint.
    pub to: NodeId,
    /// Nominal capacity per month.
    pub capacity: u64,
    /// Condition in permille.
    pub condition: u16,
    /// Whether the edge is passable.
    pub open: bool,
    /// Whether maintenance is funded.
    pub maintained: bool,
}

impl Edge {
    /// Capacity usable this month.
    pub fn effective_capacity(&self) -> u64 {
        if self.open {
            // Exact: capacity ≤ 10^12, condition ≤ 1000.
            self.capacity * u64::from(self.condition) / u64::from(FULL_CONDITION)
        } else {
            0
        }
    }

    /// Monthly maintenance cost: 1 % of the construction cost.
    pub fn maintenance_cost(&self) -> Money {
        Money::try_from(self.capacity).unwrap_or(Money::MAX) * self.kind.unit_cost() / 100
    }
}

/// Result of the latest flow computation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowReport {
    /// Absolute flow per edge.
    pub edge_flow: BTreeMap<EdgeId, u64>,
    /// Delivered amount per transport demand `(from, to)`.
    pub transport: BTreeMap<(NodeId, NodeId), u64>,
    /// Power delivered per consuming node.
    pub power: BTreeMap<NodeId, u64>,
    /// Water delivered per consuming node.
    pub water: BTreeMap<NodeId, u64>,
    /// Edges at or above [`BOTTLENECK_PERCENT`] utilisation.
    pub bottlenecks: BTreeSet<EdgeId>,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkCommand {
    /// Adds a node.
    AddNode {
        /// Node (supply only for plants and waterworks).
        node: Node,
    },
    /// Builds an edge at full condition, open and maintained.
    Build {
        /// Kind.
        kind: EdgeKind,
        /// First endpoint.
        from: NodeId,
        /// Second endpoint.
        to: NodeId,
        /// Capacity per month.
        capacity: u64,
    },
    /// Expands an edge's capacity.
    Expand {
        /// Edge.
        edge: EdgeId,
        /// Added capacity.
        capacity: u64,
    },
    /// Interrupts or reopens an edge.
    SetOpen {
        /// Edge.
        edge: EdgeId,
        /// New state.
        open: bool,
    },
    /// Funds or stops maintenance.
    SetMaintenance {
        /// Edge.
        edge: EdgeId,
        /// Funded.
        maintained: bool,
    },
    /// Sets a transport demand (0 removes it).
    SetDemand {
        /// Origin.
        from: NodeId,
        /// Destination.
        to: NodeId,
        /// Amount per month.
        amount: u64,
    },
    /// Sets a node's supply and demand on a utility network.
    SetUtility {
        /// Node.
        node: NodeId,
        /// Power or Water.
        network: Network,
        /// Supply per month.
        supply: u64,
        /// Demand per month.
        demand: u64,
    },
    /// Closes the month (system only).
    AdvanceMonth {
        /// Month being closed.
        period: Period,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkEvent {
    /// A node was added.
    NodeAdded {
        /// Node.
        node: NodeId,
    },
    /// An edge was built.
    Built {
        /// Edge.
        edge: EdgeId,
        /// Paying polity.
        polity: PolityRef,
        /// Cost.
        cost: Money,
    },
    /// An edge was expanded.
    Expanded {
        /// Edge.
        edge: EdgeId,
        /// New capacity.
        capacity: u64,
        /// Cost.
        cost: Money,
    },
    /// An edge was interrupted or reopened.
    OpenChanged {
        /// Edge.
        edge: EdgeId,
        /// New state.
        open: bool,
    },
    /// Maintenance funding changed.
    MaintenanceChanged {
        /// Edge.
        edge: EdgeId,
        /// Funded.
        maintained: bool,
    },
    /// A transport demand changed.
    DemandChanged {
        /// Origin.
        from: NodeId,
        /// Destination.
        to: NodeId,
        /// Amount.
        amount: u64,
    },
    /// A node's utility supply or demand changed.
    UtilityChanged {
        /// Node.
        node: NodeId,
        /// Network.
        network: Network,
    },
    /// An edge became a bottleneck.
    Bottleneck {
        /// Edge.
        edge: EdgeId,
    },
    /// A month was closed.
    MonthClosed {
        /// Closed month.
        period: Period,
        /// Maintenance charged in total.
        maintenance: Money,
    },
    /// The close arrived outside its month start and was ignored.
    MonthSkipped {
        /// Requested month.
        period: Period,
    },
}

/// Read-only queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkQuery {
    /// Nodes reachable from `node` over passable edges of `network`.
    Reachable {
        /// Start.
        node: NodeId,
        /// Layer.
        network: Network,
    },
    /// Latest flow report.
    Flows,
    /// Accumulated spending per polity.
    Spending,
}

/// Query answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkAnswer {
    /// Reachable nodes (including the start); empty for an unknown start.
    Reachable(BTreeSet<NodeId>),
    /// Flow report.
    Flows(FlowReport),
    /// Spending per polity.
    Spending(BTreeMap<PolityRef, Money>),
}

/// Domain marker for the kernel.
#[derive(Debug, Clone, Copy)]
pub struct NetworkDomain;

impl Domain for NetworkDomain {
    const SCHEMA_ID: &'static str = "kod.network";
    const SCHEMA_VERSION: u32 = 1;
    type State = NetworkState;
    type Command = NetworkCommand;
    type Event = NetworkEvent;
    type Query = NetworkQuery;
    type Answer = NetworkAnswer;

    fn validate(
        state: &NetworkState,
        actor: ActorId,
        c: &NetworkCommand,
    ) -> Result<(), CommandError> {
        if actor != ActorId::SYSTEM && matches!(c, NetworkCommand::AdvanceMonth { .. }) {
            return Err(CommandError::Unauthorized);
        }
        state.validate(c)
    }

    fn apply(
        state: &mut NetworkState,
        ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &NetworkCommand,
        events: &mut Vec<NetworkEvent>,
    ) {
        if let NetworkCommand::AdvanceMonth { period } = c
            && (!ctx.cadence.month_start
                || state::next_period(*period) != Some((ctx.date.year(), ctx.date.month())))
        {
            events.push(NetworkEvent::MonthSkipped { period: *period });
            return;
        }
        state.apply(c, events);
    }

    fn query(state: &NetworkState, q: &NetworkQuery) -> NetworkAnswer {
        match q {
            NetworkQuery::Reachable { node, network } => {
                NetworkAnswer::Reachable(state.reachable(*node, *network))
            }
            NetworkQuery::Flows => NetworkAnswer::Flows(state.flows().clone()),
            NetworkQuery::Spending => NetworkAnswer::Spending(state.spending().clone()),
        }
    }
}
