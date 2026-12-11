//! F-35 autonomous AI and decision system (#45).
//!
//! An [`AiWorld`] holds the authoritative public finances (F-15,
//! [`kod_budget`]) and diplomacy (F-27, [`kod_diplomacy`]) of a set of
//! polities. Each polity has an [`Agent`]: either controlled by a player or
//! by the AI. Both act only through [`AiCommand::Act`], which carries the very
//! same budget and diplomacy commands and checks them with the same rules;
//! the AI has no other way to change the world.
//!
//! Each AI agent decides with a reproducible utility scoring:
//! - **Knowledge** ([`Knowledge`]): what the agent may know: its own
//!   treasury, the relations with the polities it has contact with, and the
//!   offers sent to it or by it. Other polities' treasuries and relations
//!   between third parties stay hidden (no omniscient actions). An offer from
//!   an unknown polity creates the contact.
//! - **Goals** ([`Goal`]): solvency, trade growth, development, recognition
//!   and security, each with a priority 0..=100 derived from the knowledge
//!   and the agent's traits ([`Traits`]).
//! - **Decisions** ([`Decision`]): candidate actions get a
//!   [`UtilityScore`] (goal priority × fit − cost). The agent carries out the
//!   best ones up to its decision budget per turn; ties break by action and
//!   target, so the same state always yields the same decisions.
//! - **Plan** ([`Plan`]): the annual budget the agent released.
//!
//! Turns: every month close ([`AiCommand::AdvanceMonth`], system only) gives
//! each AI agent a diplomatic turn (answer offers, offer relations or trade
//! agreements, recognise partners). On 1 January each AI agent takes its
//! fiscal turn (collect last year's taxes, service debt, plan, release and
//! spend the budget, borrow for development, reform the consumption tax).
//! The host economy ([`Economy`]) sets each year's tax bases from the output,
//! which grows with infrastructure and education spending and with trade.
//!
//! Every decision, also a rejected one, goes to the simulation log with its
//! reason (goal, priority, fit, cost).

use std::collections::{BTreeMap, BTreeSet};

use kod_budget::{BudgetCommand, BudgetEvent, BudgetState, Currency, Money};
use kod_core::{ActorId, CommandError, Decode, DecodeError, Domain, TickContext};
use kod_diplomacy::{DiplomacyCommand, DiplomacyEvent, DiplomacyState};

pub use kod_diplomacy::Mode;

mod codec;
mod world;

pub use world::{seed_fixture, seed_world};

/// Polity reference.
pub type PolityRef = u32;
/// Month as (year, month 1..=12).
pub type Period = (i32, u8);

/// Most agents of a world.
pub const MAX_AGENTS: usize = 64;
/// Largest decision budget per turn.
pub const MAX_DECISIONS: u8 = 8;
/// Decisions kept in the simulation log (oldest dropped first).
pub const LOG_CAPACITY: usize = 256;
/// Months an agent waits before repeating an offer to the same polity.
pub const REOFFER_MONTHS: i64 = 12;
/// Currency of every treasury of an AI world.
pub const CURRENCY: Currency = Currency(*b"TLR");
/// Tax enforcement used when an agent collects taxes (F-12 not linked yet).
pub const ENFORCEMENT: u8 = 80;
/// Highest consumption tax an agent sets by reform (basis points).
pub const MAX_CONSUMPTION_BP: u16 = 2_500;
/// Lowest consumption tax an agent sets by reform (basis points).
pub const MIN_CONSUMPTION_BP: u16 = 300;

/// Who controls a polity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Control {
    /// The AI decides.
    Ai,
    /// A player decides; the AI does nothing for this polity.
    Player,
}

/// Character of an agent (each 0..=100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Traits {
    /// Saves money, avoids debt.
    pub thrift: u8,
    /// Seeks relations, recognition and trade.
    pub openness: u8,
    /// Invests, keeps claims, arms.
    pub ambition: u8,
}

impl Traits {
    /// Whether every trait is at most 100.
    pub fn is_valid(&self) -> bool {
        self.thrift <= 100 && self.openness <= 100 && self.ambition <= 100
    }
}

/// Goal of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Goal {
    /// Keep the treasury solvent: cash, no arrears, little debt.
    Solvency,
    /// More trade agreements and better trade factors.
    TradeGrowth,
    /// Grow the economy through infrastructure and education.
    Development,
    /// Relations with and recognition by the known polities.
    Recognition,
    /// Readiness against tensions.
    Security,
}

impl Goal {
    /// All goals in order.
    pub const ALL: [Goal; 5] = [
        Goal::Solvency,
        Goal::TradeGrowth,
        Goal::Development,
        Goal::Recognition,
        Goal::Security,
    ];

    /// Stable index.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// What a decision does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ActionKind {
    /// Fiscal turn: collect, service debt, plan, release and spend.
    Budget,
    /// Change the consumption tax.
    Reform,
    /// Pay arrears.
    PayArrears,
    /// Answer an offer (accept or reject).
    Respond,
    /// Offer relations and mutual recognition.
    OfferRelations,
    /// Offer a trade agreement.
    OfferTrade,
    /// Recognise a polity that recognises us.
    Recognize,
}

/// Utility of a candidate action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtilityScore {
    /// Goal served.
    pub goal: Goal,
    /// Priority of that goal (0..=100).
    pub priority: u8,
    /// How well the action serves it (0..=100).
    pub fit: u8,
    /// Cost or risk (0..=100).
    pub cost: u8,
}

impl UtilityScore {
    /// Total: priority × fit / 100 − cost.
    pub fn total(&self) -> i32 {
        i32::from(self.priority) * i32::from(self.fit) / 100 - i32::from(self.cost)
    }
}

/// Result of a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// All commands were accepted.
    Executed,
    /// A command was rejected (code in [`Decision::error`]).
    Rejected,
}

/// One decision of an agent, with its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// Month of the decision.
    pub period: Period,
    /// Deciding polity.
    pub polity: PolityRef,
    /// Action.
    pub action: ActionKind,
    /// Other polity (0 if none).
    pub target: PolityRef,
    /// Answer (for [`ActionKind::Respond`]) or raise (for [`ActionKind::Reform`]).
    pub flag: bool,
    /// Why.
    pub score: UtilityScore,
    /// Result.
    pub outcome: Outcome,
    /// Command error code of the first rejected command (0 if none).
    pub error: u32,
    /// Commands submitted.
    pub commands: u8,
}

/// What an agent knows about another polity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observation {
    /// Our opinion of them.
    pub opinion: i16,
    /// Trust 0..=100.
    pub trust: u8,
    /// Diplomatic relations.
    pub relations: bool,
    /// We recognise them.
    pub recognizes: bool,
    /// They recognise us.
    pub recognized_by: bool,
    /// Trade agreement in force.
    pub trade_agreement: bool,
    /// Trade factor in permille.
    pub trade_factor: u16,
    /// Whether a treaty is possible now.
    pub treaty_possible: bool,
    /// Border tension 0..=100.
    pub tension: u8,
}

/// What an agent knows about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FiscalView {
    /// Cash now.
    pub cash: Money,
    /// Outstanding bond principal.
    pub debt: Money,
    /// Arrears.
    pub arrears: Money,
    /// Economic output of the current year.
    pub output: Money,
    /// Tax revenue of the last closed year.
    pub revenue: Money,
    /// Spending of the last closed year.
    pub spending: Money,
}

/// Knowledge state of an agent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Knowledge {
    /// Observed polities (the contacts).
    pub observed: BTreeMap<PolityRef, Observation>,
    /// Month of the agent's last own offer per polity.
    pub last_offer: BTreeMap<PolityRef, Period>,
    /// Own finances.
    pub fiscal: FiscalView,
    /// Goal priorities in [`Goal::ALL`] order.
    pub priorities: [u8; 5],
}

/// A polity and the way it is decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// Control.
    pub control: Control,
    /// Character.
    pub traits: Traits,
    /// Decision budget per turn (1..=[`MAX_DECISIONS`]).
    pub decisions: u8,
    /// Polities known to the agent.
    pub contacts: BTreeSet<PolityRef>,
}

/// Host economy of a polity (input for the tax bases until F-16 markets feed it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Economy {
    /// Output of the current year.
    pub output: Money,
    /// Growth of the last year in basis points.
    pub growth_bp: i32,
}

/// Annual plan of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Year.
    pub year: i32,
    /// Spending per category.
    pub spending: BTreeMap<kod_budget::Category, Money>,
    /// Borrowing.
    pub borrowing: Money,
}

/// Command of a polity: the same commands a player uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolityCommand {
    /// Public finance (F-15).
    Budget(BudgetCommand),
    /// Diplomacy (F-27).
    Diplomacy(DiplomacyCommand),
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiCommand {
    /// A polity acts. Players may act only for player-controlled polities.
    Act {
        /// Acting polity.
        polity: PolityRef,
        /// Command.
        command: PolityCommand,
    },
    /// Hand a polity to the AI or to a player.
    SetControl {
        /// Polity.
        polity: PolityRef,
        /// Control.
        control: Control,
    },
    /// Sandbox only: change an agent's character.
    SetTraits {
        /// Polity.
        polity: PolityRef,
        /// Traits.
        traits: Traits,
    },
    /// Sandbox only: change an agent's decision budget.
    SetDecisionBudget {
        /// Polity.
        polity: PolityRef,
        /// Decisions per turn.
        decisions: u8,
    },
    /// System: close the open month (AI turns, diplomacy, fiscal year).
    AdvanceMonth {
        /// Open month.
        period: Period,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiEvent {
    /// Public finance event of an action.
    Budget(BudgetEvent),
    /// Diplomacy event of an action or month close.
    Diplomacy(DiplomacyEvent),
    /// An agent decided (index into the log is not stable; the record is).
    Decided(Decision),
    /// Control changed.
    ControlChanged {
        /// Polity.
        polity: PolityRef,
        /// Control.
        control: Control,
    },
    /// Traits or decision budget changed (sandbox).
    AgentChanged {
        /// Polity.
        polity: PolityRef,
    },
    /// A month was closed.
    MonthClosed {
        /// The closed month.
        period: Period,
    },
    /// A month close arrived outside the month start and was skipped.
    MonthSkipped {
        /// Requested month.
        period: Period,
    },
}

/// Read-only queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiQuery {
    /// Goals, plan and knowledge of an agent.
    Agent {
        /// Polity.
        polity: PolityRef,
    },
}

/// Answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiAnswer {
    /// Agent, knowledge and plan (None if unknown).
    Agent(Option<(Agent, Knowledge, Option<Plan>)>),
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiWorld {
    pub(crate) mode: Mode,
    pub(crate) period: Period,
    pub(crate) budget: BudgetState,
    pub(crate) diplomacy: DiplomacyState,
    pub(crate) agents: BTreeMap<PolityRef, Agent>,
    pub(crate) knowledge: BTreeMap<PolityRef, Knowledge>,
    pub(crate) economy: BTreeMap<PolityRef, Economy>,
    pub(crate) plans: BTreeMap<PolityRef, Plan>,
    pub(crate) log: Vec<Decision>,
    pub(crate) months: u32,
}

/// Kernel domain.
pub struct AiDomain;

impl Domain for AiDomain {
    const SCHEMA_ID: &'static str = "kod.ai";
    /// Schema 2 (v0.19.9): same layout as 1; schema-1 saves are refreshed
    /// on load (plan = budget of the open year, knowledge re-observed;
    /// #308, #320, #323, #325).
    const SCHEMA_VERSION: u32 = 2;
    type State = AiWorld;
    type Command = AiCommand;
    type Event = AiEvent;
    type Query = AiQuery;
    type Answer = AiAnswer;

    fn migrate(from_version: u32, payload: &[u8]) -> Result<AiWorld, DecodeError> {
        if from_version != 1 {
            return Err(DecodeError::Invalid("no migration path for schema version"));
        }
        let mut world = AiWorld::from_canonical_bytes(payload)?;
        world.refresh();
        Ok(world)
    }

    fn validate(state: &AiWorld, actor: ActorId, c: &AiCommand) -> Result<(), CommandError> {
        if actor != ActorId::SYSTEM && matches!(c, AiCommand::AdvanceMonth { .. }) {
            return Err(CommandError::Unauthorized);
        }
        state.validate(c)
    }

    fn apply(
        state: &mut AiWorld,
        ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &AiCommand,
        events: &mut Vec<AiEvent>,
    ) {
        if let AiCommand::AdvanceMonth { period } = c
            && (!ctx.cadence.month_start
                || world::next_period(*period) != Some((ctx.date.year(), ctx.date.month())))
        {
            events.push(AiEvent::MonthSkipped { period: *period });
            return;
        }
        state.apply(c, events);
    }

    fn query(state: &AiWorld, q: &AiQuery) -> AiAnswer {
        match q {
            AiQuery::Agent { polity } => AiAnswer::Agent(state.agents.get(polity).map(|a| {
                (
                    a.clone(),
                    state.knowledge.get(polity).cloned().unwrap_or_default(),
                    state.plans.get(polity).cloned(),
                )
            })),
        }
    }
}
