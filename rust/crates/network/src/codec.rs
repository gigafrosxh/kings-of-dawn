//! Canonical encoding of the F-22 state, commands and events.

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

use crate::state::valid_period;
use crate::*;

macro_rules! struct_codec {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                $(out.put(&self.$field);)+
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Ok(Self { $($field: input.get()?,)+ })
            }
        }
    };
}

macro_rules! tagged {
    ($name:ident { $($tag:literal => $variant:ident $({ $($field:ident),+ })?),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                match self {
                    $(Self::$variant $({ $($field),+ })? => {
                        out.put(&($tag as u8));
                        $($(out.put($field);)+)?
                    })+
                }
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                match input.get::<u8>()? {
                    $($tag => Ok(Self::$variant $({ $($field: input.get()?),+ })?),)+
                    tag => Err(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(tag) }),
                }
            }
        }
    };
}

tagged!(Mode { 0 => Realism, 1 => Sandbox });
tagged!(Network { 0 => Transport, 1 => Power, 2 => Water });
tagged!(EdgeKind {
    0 => Road,
    1 => Rail,
    2 => Canal,
    3 => SeaLane,
    4 => AirRoute,
    5 => PowerLine,
    6 => WaterMain,
});
tagged!(NodeKind {
    0 => Junction,
    1 => Settlement,
    2 => Port,
    3 => Airport,
    4 => PowerPlant,
    5 => Waterworks,
});

struct_codec!(Node {
    kind,
    polity,
    settlement,
    name,
    power_supply,
    power_demand,
    water_supply,
    water_demand,
});
struct_codec!(Edge {
    kind,
    from,
    to,
    capacity,
    condition,
    open,
    maintained,
});
struct_codec!(FlowReport {
    edge_flow,
    transport,
    power,
    water,
    bottlenecks,
});

tagged!(NetworkCommand {
    0 => AddNode { node },
    1 => Build { kind, from, to, capacity },
    2 => Expand { edge, capacity },
    3 => SetOpen { edge, open },
    4 => SetMaintenance { edge, maintained },
    5 => SetDemand { from, to, amount },
    6 => SetUtility { node, network, supply, demand },
    7 => AdvanceMonth { period },
});

tagged!(NetworkEvent {
    0 => NodeAdded { node },
    1 => Built { edge, polity, cost },
    2 => Expanded { edge, capacity, cost },
    3 => OpenChanged { edge, open },
    4 => MaintenanceChanged { edge, maintained },
    5 => DemandChanged { from, to, amount },
    6 => UtilityChanged { node, network },
    7 => Bottleneck { edge },
    8 => MonthClosed { period, maintenance },
    9 => MonthSkipped { period },
});

impl Encode for NetworkState {
    fn encode(&self, out: &mut Encoder) {
        out.put(&self.mode);
        out.put(&self.period);
        out.put(&self.next_node);
        out.put(&self.next_edge);
        out.put(&self.nodes);
        out.put(&self.edges);
        out.put(&self.demands);
        out.put(&self.spending);
        out.put(&self.report);
    }
}

impl Decode for NetworkState {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let state = Self {
            mode: input.get()?,
            period: input.get()?,
            next_node: input.get()?,
            next_edge: input.get()?,
            nodes: input.get()?,
            edges: input.get()?,
            demands: input.get()?,
            spending: input.get()?,
            report: input.get()?,
        };
        state.check().map_err(DecodeError::Invalid)?;
        Ok(state)
    }
}

impl NetworkState {
    /// Structural invariants of a decoded state.
    fn check(&self) -> Result<(), &'static str> {
        if !valid_period(self.period) {
            return Err("network period");
        }
        if self
            .nodes
            .keys()
            .any(|id| *id == 0 || *id >= self.next_node)
            || self
                .edges
                .keys()
                .any(|id| *id == 0 || *id >= self.next_edge)
        {
            return Err("network ID beyond allocator");
        }
        for n in self.nodes.values() {
            if n.polity == 0
                || [
                    n.power_supply,
                    n.power_demand,
                    n.water_supply,
                    n.water_demand,
                ]
                .iter()
                .any(|x| *x > MAX_CAPACITY)
            {
                return Err("network node");
            }
        }
        for e in self.edges.values() {
            if e.from == e.to
                || !self.nodes.contains_key(&e.from)
                || !self.nodes.contains_key(&e.to)
                || e.capacity == 0
                || e.capacity > MAX_CAPACITY
                || e.condition > FULL_CONDITION
            {
                return Err("network edge");
            }
        }
        if self.demands.iter().any(|((a, b), amount)| {
            a == b
                || *amount == 0
                || *amount > MAX_CAPACITY
                || !self.nodes.contains_key(a)
                || !self.nodes.contains_key(b)
        }) {
            return Err("network demand");
        }
        // The report is derived; it must match a fresh computation.
        let mut fresh = self.clone();
        fresh.recompute();
        if fresh.report != self.report {
            return Err("network flow report");
        }
        Ok(())
    }
}
