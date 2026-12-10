//! Canonical encoding of the F-22 state, commands and events.

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

use std::collections::BTreeMap;

use crate::state::{cost, valid_period};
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
        if self.next_node == 0 || self.next_edge == 0 {
            return Err("network ID allocator");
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
            // Same rules as AddNode/SetUtility (#242).
            if n.name.trim().is_empty()
                || n.name.chars().count() > MAX_NAME_CHARS
                || (n.power_supply > 0 && n.kind.supplies() != Some(Network::Power))
                || (n.water_supply > 0 && n.kind.supplies() != Some(Network::Water))
            {
                return Err("network node");
            }
            // Realism: nothing exists before its technology year (#242).
            if !self.node_available(n.kind) {
                return Err("network node technology");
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
            if let Some(required) = e.kind.endpoint()
                && (self.nodes[&e.from].kind != required || self.nodes[&e.to].kind != required)
            {
                return Err("network edge endpoint");
            }
            if !self.edge_available(e.kind) {
                return Err("network edge technology");
            }
        }
        if self
            .spending
            .iter()
            .any(|(polity, amount)| *polity == 0 || *amount < 0)
        {
            return Err("network spending");
        }
        // Build and expansion cost capacity × unit cost, charged to the start
        // node's state: spending never falls below that (#253).
        let mut built: BTreeMap<PolityRef, Money> = BTreeMap::new();
        for e in self.edges.values() {
            let total = built.entry(self.nodes[&e.from].polity).or_insert(0);
            *total = total.saturating_add(cost(e.capacity, e.kind));
        }
        if built
            .iter()
            .any(|(polity, min)| self.spending.get(polity).copied().unwrap_or(0) < *min)
        {
            return Err("network spending below construction cost");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn decodes(s: &NetworkState) -> bool {
        let bytes = s.to_canonical_bytes();
        NetworkState::decode(&mut Decoder::new(&bytes)).is_ok()
    }

    /// Mutates the seed, keeps the derived report consistent and decodes.
    fn rejects(mutate: impl FnOnce(&mut NetworkState)) -> bool {
        let mut s = seed_fixture();
        mutate(&mut s);
        s.recompute();
        !decodes(&s)
    }

    #[test]
    fn seed_decodes() {
        assert!(decodes(&seed_fixture()));
    }

    #[test]
    fn realism_save_before_technology_year_is_rejected() {
        // The seed (1936) holds a power plant and power lines (1882).
        assert!(rejects(|s| s.period = (1850, 1)));
        let mut sandbox = seed_fixture();
        sandbox.mode = Mode::Sandbox;
        sandbox.period = (1850, 1);
        sandbox.recompute();
        assert!(decodes(&sandbox));
    }

    #[test]
    fn invalid_allocator_spending_and_kinds_are_rejected() {
        assert!(rejects(|s| s.next_node = 0));
        assert!(rejects(|s| s.next_edge = 0));
        assert!(rejects(|s| {
            s.spending.insert(1, -1);
        }));
        assert!(rejects(|s| {
            s.spending.insert(0, 5);
        }));
        // Spending below the construction cost of the state's edges (#253).
        assert!(rejects(|s| {
            s.spending.insert(1, 0);
        }));
        assert!(rejects(|s| {
            s.spending.clear();
        }));
        // Node names up to 120 characters, like F-21 settlements (#254).
        let mut long = seed_fixture();
        long.nodes.values_mut().next().unwrap().name = "N".repeat(MAX_NAME_CHARS);
        long.recompute();
        assert!(decodes(&long));
        assert!(rejects(|s| {
            s.nodes.values_mut().next().unwrap().name = "N".repeat(MAX_NAME_CHARS + 1);
        }));
        assert!(rejects(|s| {
            let n = s
                .nodes
                .values_mut()
                .find(|n| n.kind == NodeKind::Settlement)
                .unwrap();
            n.power_supply = 10;
        }));
        assert!(rejects(|s| {
            let n = s.nodes.values_mut().next().unwrap();
            n.name = "  ".into();
        }));
        assert!(rejects(|s| {
            let e = s
                .edges
                .values_mut()
                .find(|e| e.kind == EdgeKind::Road)
                .unwrap();
            e.kind = EdgeKind::SeaLane;
        }));
    }
}
