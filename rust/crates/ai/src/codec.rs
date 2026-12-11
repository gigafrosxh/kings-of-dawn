//! Canonical encoding of the F-35 world, commands and events.

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

use crate::world::{next_period, valid_period};

/// Upper bound of the month counter: the whole supported calendar.
const MAX_MONTHS: u32 = 10_001 * 12;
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

macro_rules! unit_enum {
    ($name:ident { $($tag:literal => $variant:ident),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                let tag: u8 = match self { $(Self::$variant => $tag,)+ };
                out.put(&tag);
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                match input.get::<u8>()? {
                    $($tag => Ok(Self::$variant),)+
                    tag => Err(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(tag) }),
                }
            }
        }
    };
}

unit_enum!(Control { 0 => Ai, 1 => Player });
unit_enum!(Goal { 0 => Solvency, 1 => TradeGrowth, 2 => Development, 3 => Recognition, 4 => Security });
unit_enum!(ActionKind {
    0 => Budget,
    1 => Reform,
    2 => PayArrears,
    3 => Respond,
    4 => OfferRelations,
    5 => OfferTrade,
    6 => Recognize,
});
unit_enum!(Outcome { 0 => Executed, 1 => Rejected });

struct_codec!(Traits {
    thrift,
    openness,
    ambition
});
struct_codec!(UtilityScore {
    goal,
    priority,
    fit,
    cost
});
struct_codec!(Decision {
    period,
    polity,
    action,
    target,
    flag,
    score,
    outcome,
    error,
    commands,
});
struct_codec!(Observation {
    opinion,
    trust,
    relations,
    recognizes,
    recognized_by,
    trade_agreement,
    trade_factor,
    treaty_possible,
    tension,
});
struct_codec!(FiscalView {
    cash,
    debt,
    arrears,
    output,
    revenue,
    spending,
});
struct_codec!(Agent {
    control,
    traits,
    decisions,
    contacts,
});
struct_codec!(Economy { output, growth_bp });
struct_codec!(Plan {
    year,
    spending,
    borrowing,
});

impl Encode for Knowledge {
    fn encode(&self, out: &mut Encoder) {
        out.put(&self.observed);
        out.put(&self.last_offer);
        out.put(&self.fiscal);
        for p in self.priorities {
            out.put(&p);
        }
    }
}

impl Decode for Knowledge {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let observed = input.get()?;
        let last_offer = input.get()?;
        let fiscal = input.get()?;
        let mut priorities = [0u8; 5];
        for p in &mut priorities {
            *p = input.get()?;
        }
        Ok(Self {
            observed,
            last_offer,
            fiscal,
            priorities,
        })
    }
}

impl Encode for PolityCommand {
    fn encode(&self, out: &mut Encoder) {
        match self {
            Self::Budget(c) => {
                out.put(&0u8);
                out.put(c);
            }
            Self::Diplomacy(c) => {
                out.put(&1u8);
                out.put(c);
            }
        }
    }
}

impl Decode for PolityCommand {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        match input.get::<u8>()? {
            0 => Ok(Self::Budget(input.get()?)),
            1 => Ok(Self::Diplomacy(input.get()?)),
            tag => Err(DecodeError::InvalidTag {
                ty: "PolityCommand",
                tag: u32::from(tag),
            }),
        }
    }
}

impl Encode for AiCommand {
    fn encode(&self, out: &mut Encoder) {
        match self {
            Self::Act { polity, command } => {
                out.put(&0u8);
                out.put(polity);
                out.put(command);
            }
            Self::SetControl { polity, control } => {
                out.put(&1u8);
                out.put(polity);
                out.put(control);
            }
            Self::SetTraits { polity, traits } => {
                out.put(&2u8);
                out.put(polity);
                out.put(traits);
            }
            Self::SetDecisionBudget { polity, decisions } => {
                out.put(&3u8);
                out.put(polity);
                out.put(decisions);
            }
            Self::AdvanceMonth { period } => {
                out.put(&4u8);
                out.put(period);
            }
        }
    }
}

impl Decode for AiCommand {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        match input.get::<u8>()? {
            0 => Ok(Self::Act {
                polity: input.get()?,
                command: input.get()?,
            }),
            1 => Ok(Self::SetControl {
                polity: input.get()?,
                control: input.get()?,
            }),
            2 => Ok(Self::SetTraits {
                polity: input.get()?,
                traits: input.get()?,
            }),
            3 => Ok(Self::SetDecisionBudget {
                polity: input.get()?,
                decisions: input.get()?,
            }),
            4 => Ok(Self::AdvanceMonth {
                period: input.get()?,
            }),
            tag => Err(DecodeError::InvalidTag {
                ty: "AiCommand",
                tag: u32::from(tag),
            }),
        }
    }
}

impl Encode for AiEvent {
    fn encode(&self, out: &mut Encoder) {
        match self {
            Self::Budget(e) => {
                out.put(&0u8);
                out.put(e);
            }
            Self::Diplomacy(e) => {
                out.put(&1u8);
                out.put(e);
            }
            Self::Decided(d) => {
                out.put(&2u8);
                out.put(d);
            }
            Self::ControlChanged { polity, control } => {
                out.put(&3u8);
                out.put(polity);
                out.put(control);
            }
            Self::AgentChanged { polity } => {
                out.put(&4u8);
                out.put(polity);
            }
            Self::MonthClosed { period } => {
                out.put(&5u8);
                out.put(period);
            }
            Self::MonthSkipped { period } => {
                out.put(&6u8);
                out.put(period);
            }
        }
    }
}

impl Decode for AiEvent {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        match input.get::<u8>()? {
            0 => Ok(Self::Budget(input.get()?)),
            1 => Ok(Self::Diplomacy(input.get()?)),
            2 => Ok(Self::Decided(input.get()?)),
            3 => Ok(Self::ControlChanged {
                polity: input.get()?,
                control: input.get()?,
            }),
            4 => Ok(Self::AgentChanged {
                polity: input.get()?,
            }),
            5 => Ok(Self::MonthClosed {
                period: input.get()?,
            }),
            6 => Ok(Self::MonthSkipped {
                period: input.get()?,
            }),
            tag => Err(DecodeError::InvalidTag {
                ty: "AiEvent",
                tag: u32::from(tag),
            }),
        }
    }
}

impl Encode for AiWorld {
    fn encode(&self, out: &mut Encoder) {
        out.put(&self.mode);
        out.put(&self.period);
        out.put(&self.budget);
        out.put(&self.diplomacy);
        out.put(&self.agents);
        out.put(&self.knowledge);
        out.put(&self.economy);
        out.put(&self.plans);
        out.put(&self.log);
        out.put(&self.months);
    }
}

impl Decode for AiWorld {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let mut world = Self {
            mode: input.get()?,
            period: input.get()?,
            budget: input.get()?,
            diplomacy: input.get()?,
            agents: input.get()?,
            knowledge: input.get()?,
            economy: input.get()?,
            plans: input.get()?,
            log: input.get()?,
            months: input.get()?,
        };
        world.check().map_err(DecodeError::Invalid)?;
        // Saves from before #301 may hold last year's plan: the plan is
        // always the budget of the open year (no-op for newer saves, #308).
        let polities: Vec<PolityRef> = world.agents.keys().copied().collect();
        for p in polities {
            world.sync_plan(p);
            // Saves from before #316/#319 may hold knowledge older than the
            // last diplomacy command (no-op for newer saves, #320).
            world.observe(p);
        }
        Ok(world)
    }
}

impl AiWorld {
    /// Invariants of a decoded world: the rules the commands keep.
    fn check(&self) -> Result<(), &'static str> {
        if !valid_period(self.period) || next_period(self.period).is_none() {
            return Err("ai period");
        }
        // A world never runs longer than its calendar (#314): the month
        // counter stays far from overflow.
        if self.months > MAX_MONTHS {
            return Err("ai months");
        }
        // Diplomacy only refers to states of this world (#312).
        let known = |p: &PolityRef| self.agents.contains_key(p);
        let d = &self.diplomacy;
        if !d.relations().keys().all(|(a, b)| known(a) && known(b))
            || !d.recognitions().iter().all(|(a, b)| known(a) && known(b))
            || !d.accreditations().iter().all(|(a, b)| known(a) && known(b))
            || !d.embassies().keys().all(|(a, b)| known(a) && known(b))
            || !d.disputes().keys().all(|(a, b)| known(a) && known(b))
            || !d
                .proposals()
                .values()
                .all(|p| known(&p.from) && known(&p.to))
        {
            return Err("ai diplomacy polity");
        }
        if self.diplomacy.mode() != self.mode
            || self.diplomacy.period() != self.period
            || self.budget.mode
                != match self.mode {
                    Mode::Realism => kod_budget::Mode::Realism,
                    Mode::Sandbox => kod_budget::Mode::Sandbox,
                }
        {
            return Err("ai mode or month differs from its domains");
        }
        if !self.budget.check().is_empty() {
            return Err("ai budget");
        }
        if self.agents.is_empty() && !self.knowledge.is_empty() {
            return Err("ai knowledge without agents");
        }
        if self.agents.len() > MAX_AGENTS {
            return Err("ai agent count");
        }
        for (&id, a) in &self.agents {
            if id == 0
                || !a.traits.is_valid()
                || !(1..=MAX_DECISIONS).contains(&a.decisions)
                || a.contacts.contains(&id)
                || a.contacts.iter().any(|c| !self.agents.contains_key(c))
                || !self.budget.treasuries.contains(&(id, CURRENCY))
                || !self.economy.contains_key(&id)
                || !self.knowledge.contains_key(&id)
            {
                return Err("ai agent");
            }
        }
        if self.knowledge.keys().any(|k| !self.agents.contains_key(k))
            || self.economy.keys().any(|k| !self.agents.contains_key(k))
            || self.plans.keys().any(|k| !self.agents.contains_key(k))
        {
            return Err("ai entry without agent");
        }
        for (&id, k) in &self.knowledge {
            let contacts = &self.agents[&id].contacts;
            if k.observed.keys().any(|q| !contacts.contains(q))
                || k.priorities.iter().any(|p| *p > 100)
                || k.last_offer.iter().any(|(q, at)| {
                    !self.agents.contains_key(q) || !valid_period(*at) || *at > self.period
                })
            {
                return Err("ai knowledge");
            }
        }
        if self
            .economy
            .values()
            .any(|e| e.output < 1 || e.output > kod_budget::MAX_AMOUNT / 1_000)
        {
            return Err("ai economy");
        }
        if self.plans.iter().any(|(_, p)| {
            p.year > self.period.0 || p.borrowing < 0 || p.spending.values().any(|v| *v < 0)
        }) {
            return Err("ai plan");
        }
        if self.log.len() > LOG_CAPACITY
            || self.log.iter().any(|d| {
                !self.agents.contains_key(&d.polity)
                    || d.period > self.period
                    || !valid_period(d.period)
                    || d.error > 4
                    || (d.outcome == Outcome::Executed) != (d.error == 0)
            })
            || self.log.windows(2).any(|w| w[0].period > w[1].period)
        {
            return Err("ai log");
        }
        Ok(())
    }
}
