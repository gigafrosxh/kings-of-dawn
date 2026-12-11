//! F-27 relations, recognition and negotiations (#37), schema 1.
//!
//! Every pair of polities has one [`Relation`]: an opinion from −100 to +100,
//! trust from 0 to 100 %, whether diplomatic relations are established and
//! whether a trade agreement is in force. The [`DiplomaticStatus`] follows from
//! these values and from an open crisis.
//!
//! Recognition is a unilateral act of one polity towards another. Severing
//! relations, closing or expelling an embassy and raising a border dispute are
//! unilateral, too. Everything that needs both sides goes through a structured
//! [`Proposal`]: a list of [`Term`]s from one polity to another; one that
//! only asks something of the addressee is a demand ([`Proposal::is_demand`]).
//! A proposal
//! binds nobody until the addressee accepts it; only the addressee may accept,
//! reject or counter it, only the proposer may withdraw it. Acceptance applies
//! all terms as one transaction in a fixed order (relations, recognition,
//! claim waivers, accreditation, treaties): if one term is not valid, nothing
//! changes. A counter-offer closes the original proposal and continues the
//! same negotiation.
//!
//! The status sets the trade factor (embargo while relations are severed or
//! hostile) and whether treaties may be concluded (relations, mutual
//! recognition, no crisis, not hostile). Trade agreements are such treaties;
//! F-28 treaties will use [`DiplomacyState::treaty_check`].
//!
//! The month end lets the opinion drift one point towards zero, eases crisis
//! tension by 5 points, raises trust by one point between polities with
//! embassies in both capitals and expires proposals that stayed open for
//! [`PROPOSAL_MONTHS`] months.
//!
//! Current scope: polity, person (envoy) and region references are not checked
//! against F-05, F-08 and F-04. Trade factors are not yet read by the F-16
//! markets. In Realism, permanent embassies are available from the provisional
//! year [`EMBASSY_YEAR`]; Sandbox has no epoch limit.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod codec;
mod state;

pub use state::{DiplomacyState, seed_fixture};

use std::collections::BTreeMap;

use kod_core::{ActorId, CommandError, Domain, TickContext};

/// F-05 polity identifier (> 0).
pub type PolityRef = u32;
/// F-08 person identifier (0 = none).
pub type PersonRef = u32;
/// F-04 region identifier (> 0).
pub type RegionRef = u32;
/// Proposal identifier.
pub type ProposalId = u32;
/// Calendar year and month (1–12).
pub type Period = (i32, u8);

/// Most contested regions per dispute.
pub const MAX_REGIONS: usize = 32;
/// Opinion bounds.
pub const MAX_OPINION: i16 = 100;
/// Trust bound in percent.
pub const MAX_TRUST: u8 = 100;
/// Crisis tension bound.
pub const MAX_TENSION: u8 = 100;
/// Tension from which a dispute is a diplomatic crisis.
pub const CRISIS_TENSION: u8 = 50;
/// Most terms in one proposal.
pub const MAX_TERMS: usize = 8;
/// Months an unanswered proposal stays open.
pub const PROPOSAL_MONTHS: u8 = 6;
/// Provisional first year of permanent embassies in Realism.
pub const EMBASSY_YEAR: i32 = 1500;

/// Game mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// Epoch rules apply.
    Realism,
    /// No epoch limits.
    Sandbox,
}

/// Relation of one pair of polities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    /// Opinion, −100 to +100.
    pub opinion: i16,
    /// Trust in percent, 0 to 100.
    pub trust: u8,
    /// Whether diplomatic relations are established.
    pub relations: bool,
    /// Whether a trade agreement is in force.
    pub trade_agreement: bool,
}

impl Default for Relation {
    fn default() -> Self {
        Self {
            opinion: 0,
            trust: 50,
            relations: false,
            trade_agreement: false,
        }
    }
}

/// Status that follows from a relation and an open crisis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiplomaticStatus {
    /// No diplomatic relations.
    NoRelations,
    /// Opinion below −50.
    Hostile,
    /// Crisis tension at or above [`CRISIS_TENSION`].
    Crisis,
    /// Opinion −50 to −11.
    Tense,
    /// Opinion −10 to +10.
    Neutral,
    /// Opinion +11 to +50.
    Cordial,
    /// Opinion above +50.
    Friendly,
}

impl DiplomaticStatus {
    /// Status for a relation and the tension of an open crisis.
    pub fn of(r: &Relation, tension: u8) -> Self {
        if !r.relations {
            Self::NoRelations
        } else if r.opinion < -50 {
            Self::Hostile
        } else if tension >= CRISIS_TENSION {
            Self::Crisis
        } else if r.opinion < -10 {
            Self::Tense
        } else if r.opinion <= 10 {
            Self::Neutral
        } else if r.opinion <= 50 {
            Self::Cordial
        } else {
            Self::Friendly
        }
    }

    /// Trade factor in permille before a trade agreement: embargo without
    /// relations or when hostile, reduced in a crisis or tense relations.
    pub const fn trade_factor(self) -> u16 {
        match self {
            Self::NoRelations | Self::Hostile => 0,
            Self::Crisis => 300,
            Self::Tense => 600,
            Self::Neutral => 1000,
            Self::Cordial => 1100,
            Self::Friendly => 1200,
        }
    }
}

/// Extra trade factor of a trade agreement, in permille.
pub const TRADE_AGREEMENT_BONUS: u16 = 200;

/// Trade interest shown to the player, from the trade factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TradeInterest {
    /// Embargo.
    None,
    /// Below 800 ‰.
    Low,
    /// 800 to 1199 ‰.
    Medium,
    /// 1200 ‰ and more.
    High,
}

impl TradeInterest {
    /// Interest for a trade factor in permille.
    pub const fn of(factor: u16) -> Self {
        if factor == 0 {
            Self::None
        } else if factor < 800 {
            Self::Low
        } else if factor < 1200 {
            Self::Medium
        } else {
            Self::High
        }
    }
}

/// Permanent embassy of `sender` in `host`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Embassy {
    /// Envoy (F-08 person, 0 = none).
    pub envoy: PersonRef,
    /// Month of opening.
    pub since: Period,
}

/// Border dispute raised by one polity (the claimant) against another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispute {
    /// Contested regions, ascending and unique.
    pub regions: Vec<RegionRef>,
    /// Tension, 0 to 100; a crisis from [`CRISIS_TENSION`].
    pub tension: u8,
}

/// Side of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// The proposing polity.
    Proposer,
    /// The addressed polity.
    Addressee,
}

/// One term of a structured proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Term {
    /// `side` recognizes the other polity.
    Recognize {
        /// Recognizing side.
        side: Side,
    },
    /// Both establish diplomatic relations.
    EstablishRelations,
    /// `side` may open an embassy in the other capital (accreditation).
    Embassy {
        /// Sending side.
        side: Side,
    },
    /// Trade agreement (a treaty: needs [`DiplomacyState::treaty_check`]).
    TradeAgreement,
    /// `side` drops its claim on a contested region.
    DropClaim {
        /// Side giving up the claim.
        side: Side,
        /// Region.
        region: RegionRef,
    },
}

impl Term {
    /// Application rank on acceptance: relations, recognition, claim waivers,
    /// accreditation, treaties (#259).
    pub const fn rank(&self) -> u8 {
        match self {
            Self::EstablishRelations => 0,
            Self::Recognize { .. } => 1,
            Self::DropClaim { .. } => 2,
            Self::Embassy { .. } => 3,
            Self::TradeAgreement => 4,
        }
    }

    /// Whether only the addressee gives something under this term. An
    /// accreditation is given by the host, i.e. the side that does not send
    /// the embassy (#278).
    pub const fn addressee_only(&self) -> bool {
        matches!(
            self,
            Self::Recognize {
                side: Side::Addressee
            } | Self::Embassy {
                side: Side::Proposer
            } | Self::DropClaim {
                side: Side::Addressee,
                ..
            }
        )
    }
}

/// Proposal state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProposalStatus {
    /// Waiting for the addressee.
    Open,
    /// Accepted; all terms applied.
    Accepted,
    /// Rejected by the addressee.
    Rejected,
    /// Withdrawn by the proposer.
    Withdrawn,
    /// Answered with a counter-offer.
    Countered,
    /// Unanswered for [`PROPOSAL_MONTHS`] months.
    Expired,
}

/// Structured proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Proposing polity.
    pub from: PolityRef,
    /// Addressed polity.
    pub to: PolityRef,
    /// Terms in order.
    pub terms: Vec<Term>,
    /// Root proposal of the negotiation (its own ID for a first offer).
    pub negotiation: ProposalId,
    /// Proposal this one counters, if any.
    pub counters: Option<ProposalId>,
    /// Month of submission.
    pub created: Period,
    /// State.
    pub status: ProposalStatus,
}

impl Proposal {
    /// A demand: every term asks something of the addressee only (#260).
    pub fn is_demand(&self) -> bool {
        !self.terms.is_empty() && self.terms.iter().all(Term::addressee_only)
    }
}

/// Commands. `by` is the acting polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiplomacyCommand {
    /// Grants or withdraws recognition of `target` (unilateral).
    SetRecognition {
        /// Acting polity.
        by: PolityRef,
        /// Recognized polity.
        target: PolityRef,
        /// New state.
        recognized: bool,
    },
    /// Severs diplomatic relations and closes both embassies (unilateral).
    SeverRelations {
        /// Acting polity.
        by: PolityRef,
        /// Partner.
        partner: PolityRef,
    },
    /// Opens an embassy of `by` in `host`, which needs relations, the host's
    /// recognition of `by` and an agreement (term `Embassy`).
    OpenEmbassy {
        /// Sending polity.
        by: PolityRef,
        /// Host polity.
        host: PolityRef,
        /// Envoy (F-08 person, 0 = none).
        envoy: PersonRef,
    },
    /// Closes the embassy of `sender` in `host`; `by` is either of them.
    CloseEmbassy {
        /// Acting polity (sender or host).
        by: PolityRef,
        /// Sending polity.
        sender: PolityRef,
        /// Host polity.
        host: PolityRef,
    },
    /// Raises a border dispute over `region` against `against`.
    RaiseDispute {
        /// Claimant.
        by: PolityRef,
        /// Other side.
        against: PolityRef,
        /// Contested region.
        region: RegionRef,
    },
    /// Submits a proposal; binds nobody until accepted.
    Propose {
        /// Proposing polity.
        by: PolityRef,
        /// Addressee.
        to: PolityRef,
        /// Terms in order.
        terms: Vec<Term>,
        /// Open proposal of `to` to `by` this counters.
        counters: Option<ProposalId>,
    },
    /// Accepts or rejects a proposal; only its addressee may answer.
    Respond {
        /// Answering polity.
        by: PolityRef,
        /// Proposal.
        proposal: ProposalId,
        /// Accept (true) or reject.
        accept: bool,
    },
    /// Withdraws an open proposal; only its proposer may.
    Withdraw {
        /// Proposing polity.
        by: PolityRef,
        /// Proposal.
        proposal: ProposalId,
    },
    /// Closes the month (system only).
    AdvanceMonth {
        /// Month being closed.
        period: Period,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiplomacyEvent {
    /// Recognition changed.
    RecognitionChanged {
        /// Recognizing polity.
        by: PolityRef,
        /// Recognized polity.
        target: PolityRef,
        /// New state.
        recognized: bool,
    },
    /// Relations were established or severed.
    RelationsChanged {
        /// Lower polity of the pair.
        a: PolityRef,
        /// Higher polity of the pair.
        b: PolityRef,
        /// Established.
        established: bool,
    },
    /// An embassy was opened or closed.
    EmbassyChanged {
        /// Sending polity.
        sender: PolityRef,
        /// Host polity.
        host: PolityRef,
        /// Open.
        open: bool,
    },
    /// The opinion of a pair changed.
    OpinionChanged {
        /// Lower polity of the pair.
        a: PolityRef,
        /// Higher polity of the pair.
        b: PolityRef,
        /// New opinion.
        opinion: i16,
    },
    /// A dispute's tension changed (0 = settled).
    DisputeChanged {
        /// Lower polity of the pair.
        a: PolityRef,
        /// Higher polity of the pair.
        b: PolityRef,
        /// New tension.
        tension: u8,
    },
    /// A trade agreement came into force or ended.
    TradeAgreementChanged {
        /// Lower polity of the pair.
        a: PolityRef,
        /// Higher polity of the pair.
        b: PolityRef,
        /// In force.
        active: bool,
    },
    /// A proposal was submitted.
    Proposed {
        /// Proposal.
        proposal: ProposalId,
    },
    /// A proposal changed its state.
    ProposalClosed {
        /// Proposal.
        proposal: ProposalId,
        /// New state.
        status: ProposalStatus,
    },
    /// A month was closed.
    MonthClosed {
        /// Closed month.
        period: Period,
    },
    /// The close arrived outside its month start and was ignored.
    MonthSkipped {
        /// Requested month.
        period: Period,
    },
}

/// Why two polities cannot conclude a treaty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreatyBlock {
    /// No diplomatic relations.
    NoRelations,
    /// One side does not recognize the other.
    NotRecognized,
    /// Open diplomatic crisis.
    Crisis,
    /// Hostile relations.
    Hostile,
}

/// Read-only queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiplomacyQuery {
    /// Relation, status and trade factor of a pair.
    Pair {
        /// One polity.
        a: PolityRef,
        /// The other polity.
        b: PolityRef,
    },
    /// Proposals of one negotiation in order.
    Negotiation {
        /// Any proposal of the negotiation.
        proposal: ProposalId,
    },
}

/// Summary of one pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairView {
    /// Relation (default if the pair has none).
    pub relation: Relation,
    /// Status.
    pub status: DiplomaticStatus,
    /// Trade factor in permille.
    pub trade_factor: u16,
    /// Whether a treaty may be concluded now.
    pub treaty: Result<(), TreatyBlock>,
}

/// Query answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiplomacyAnswer {
    /// Pair summary.
    Pair(PairView),
    /// Proposals by ID (empty for an unknown proposal).
    Negotiation(BTreeMap<ProposalId, Proposal>),
}

/// Domain marker for the kernel.
#[derive(Debug, Clone, Copy)]
pub struct DiplomacyDomain;

impl Domain for DiplomacyDomain {
    const SCHEMA_ID: &'static str = "kod.diplomacy";
    const SCHEMA_VERSION: u32 = 1;
    type State = DiplomacyState;
    type Command = DiplomacyCommand;
    type Event = DiplomacyEvent;
    type Query = DiplomacyQuery;
    type Answer = DiplomacyAnswer;

    fn validate(
        state: &DiplomacyState,
        actor: ActorId,
        c: &DiplomacyCommand,
    ) -> Result<(), CommandError> {
        if actor != ActorId::SYSTEM && matches!(c, DiplomacyCommand::AdvanceMonth { .. }) {
            return Err(CommandError::Unauthorized);
        }
        state.validate(c)
    }

    fn apply(
        state: &mut DiplomacyState,
        ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &DiplomacyCommand,
        events: &mut Vec<DiplomacyEvent>,
    ) {
        if let DiplomacyCommand::AdvanceMonth { period } = c
            && (!ctx.cadence.month_start
                || state::next_period(*period) != Some((ctx.date.year(), ctx.date.month())))
        {
            events.push(DiplomacyEvent::MonthSkipped { period: *period });
            return;
        }
        state.apply(c, events);
    }

    fn query(state: &DiplomacyState, q: &DiplomacyQuery) -> DiplomacyAnswer {
        match q {
            DiplomacyQuery::Pair { a, b } => DiplomacyAnswer::Pair(state.pair(*a, *b)),
            DiplomacyQuery::Negotiation { proposal } => {
                DiplomacyAnswer::Negotiation(state.negotiation(*proposal))
            }
        }
    }
}
