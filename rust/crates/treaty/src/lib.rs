//! F-28 treaties, alliances and international organizations (#38).
//!
//! - **Treaty** ([`Treaty`]): a title, two or more parties, individual
//!   clauses, a term in years (0 = indefinite) and a status. The own country
//!   drafts a treaty, adds clauses and invites parties; a proposal asks every
//!   party for its **Ratification** ([`Ratification`]). Foreign parties answer
//!   at once from their relations to the other parties and the burden of the
//!   clauses; the own country answers with a command. A treaty is in force only
//!   when every party has ratified; one refusal rejects it. A proposal that is
//!   still open after [`PROPOSAL_YEARS`] years lapses.
//! - **TreatyClause** ([`TreatyClause`]): trade (tariff reduction in per
//!   cent), alliance, non-aggression, a right (transit, military access, a
//!   trading post), a yearly membership fee, a common currency or arbitration.
//!   A clause may run shorter than the treaty; an expired clause ends and the
//!   treaty expires when its term is over or every clause has ended.
//! - **Withdrawal** (Kündigung, Austritt): a party leaves after
//!   [`NOTICE_YEARS`] year of notice; a treaty with fewer than two parties
//!   left is terminated.
//! - **Breach** ([`Breach`]): every breach is recorded. Without arbitration
//!   the treaty is void, the other parties lose opinion of and trust in the
//!   breaker and every other state loses some trust in it. With an
//!   arbitration clause a tribunal awards compensation instead; the treaty
//!   stays in force and the damage to relations is smaller.
//! - **Alliance** ([`Alliance`]): formed when a treaty with an alliance clause
//!   enters into force, ended with that clause or treaty.
//! - **Organization** and **Membership** ([`Organization`], [`Membership`]):
//!   founded by one state; a state joins through an accession treaty that the
//!   applicant and a majority of the members (per mille of the organization)
//!   must ratify. Members pay the yearly fee; leaving is immediate.
//!
//! Relations ([`Relation`]) are kept per pair of parties: opinion −100..=100
//! and trust 0..=100. A treaty in force builds trust every year; opinion
//! drifts back towards zero.
//!
//! Epoch rules (realism, game thresholds, not historical data): international
//! organizations from [`ORGANIZATION_SINCE`], common currencies from
//! [`CURRENCY_SINCE`], arbitration from [`ARBITRATION_SINCE`]. The sandbox
//! has no epoch limits and may set relations directly.
//!
//! Stable tags (C ABI and saves): modes 0..=1, clause kinds 0..=6, rights
//! 0..=2, statuses 0..=6, purposes 0..=4.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Party (state) identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartyId(pub u32);

/// Treaty identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreatyId(pub u32);

/// Organization identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrganizationId(pub u32);

/// Alliance identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AllianceId(pub u32);

/// Calendar year (negative before Christ).
pub type Year = i32;

/// Longest name or title in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Most parties (states).
pub const MAX_PARTIES: usize = 50;
/// Most parties of one treaty.
pub const MAX_TREATY_PARTIES: usize = 12;
/// Most clauses of one treaty.
pub const MAX_CLAUSES: usize = 8;
/// Most treaties (all states, ended ones included).
pub const MAX_TREATIES: usize = 500;
/// Most organizations.
pub const MAX_ORGANIZATIONS: usize = 50;
/// Longest term of a treaty or clause, years.
pub const MAX_TERM: u16 = 99;
/// Highest yearly membership fee, thousand.
pub const MAX_FEE: u32 = 1_000_000;
/// Highest tariff reduction, per cent.
pub const MAX_TARIFF: u32 = 100;
/// Years of notice before a withdrawal takes effect.
pub const NOTICE_YEARS: Year = 1;
/// Years an unanswered proposal stays open.
pub const PROPOSAL_YEARS: Year = 2;
/// Realism: international organizations from this year (game threshold).
pub const ORGANIZATION_SINCE: Year = 1865;
/// Realism: common currencies from this year (game threshold).
pub const CURRENCY_SINCE: Year = 1865;
/// Realism: arbitration clauses from this year (game threshold).
pub const ARBITRATION_SINCE: Year = 1794;
/// A foreign party ratifies when its standing minus the burden reaches this.
pub const ACCEPT_THRESHOLD: i32 = 40;
/// Opinion and trust the other parties lose after a breach.
pub const BREACH_OPINION: i16 = 40;
/// Trust the other parties lose after a breach.
pub const BREACH_TRUST: i16 = 30;
/// Opinion lost after an arbitrated breach.
pub const ARBITRATED_OPINION: i16 = 15;
/// Trust lost after an arbitrated breach.
pub const ARBITRATED_TRUST: i16 = 10;
/// Trust every other state loses in a breaker (reputation).
pub const REPUTATION_TRUST: i16 = 10;
/// Compensation per other party after an arbitrated breach, thousand.
pub const COMPENSATION: u64 = 1_000;
/// Opinion and trust gained between the parties when a treaty enters into force.
pub const CONCLUSION_BONUS: i16 = 5;
/// Trust gained per year between the parties of a treaty in force.
pub const TREATY_TRUST_PER_YEAR: i16 = 2;
/// Kept log entries.
pub const MAX_LOG: usize = 500;
/// Kept breach records.
pub const MAX_BREACHES: usize = 500;
/// Right of transit (value of a rights clause).
pub const RIGHT_TRANSIT: u32 = 0;
/// Right of military access.
pub const RIGHT_MILITARY_ACCESS: u32 = 1;
/// Right to a trading post.
pub const RIGHT_TRADING_POST: u32 = 2;

macro_rules! tagged_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($(#[$vm])* $v = $n),+ }
        impl $name {
            /// All values in tag order.
            pub const ALL: &'static [Self] = &[$(Self::$v),+];
            /// Value from its stable tag.
            pub fn from_tag(tag: u8) -> Option<Self> {
                match tag { $($n => Some(Self::$v),)+ _ => None }
            }
            /// Stable tag.
            pub fn tag(self) -> u8 { self as u8 }
        }
        impl Encode for $name {
            fn encode(&self, enc: &mut Encoder) { enc.put(&(*self as u8)); }
        }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                let tag: u8 = dec.get()?;
                Self::from_tag(tag).ok_or(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(tag) })
            }
        }
    };
}

macro_rules! struct_codec {
    ($name:ident { $($f:ident),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, enc: &mut Encoder) { $(enc.put(&self.$f);)+ }
        }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Ok(Self { $($f: dec.get()?,)+ })
            }
        }
    };
}

/// Codec for enums whose variants all have named fields (or none).
macro_rules! variant_codec {
    ($name:ident { $($n:literal => $v:ident { $($f:ident),* }),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, enc: &mut Encoder) {
                match self {
                    $(Self::$v { $($f),* } => {
                        enc.put(&($n as u8));
                        $(enc.put($f);)*
                    })+
                }
            }
        }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                let tag: u8 = dec.get()?;
                Ok(match tag {
                    $($n => Self::$v { $($f: dec.get()?),* },)+
                    t => return Err(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(t) }),
                })
            }
        }
    };
}

macro_rules! id_codec {
    ($($t:ident),+) => {$(
        impl Encode for $t {
            fn encode(&self, enc: &mut Encoder) { enc.put(&self.0); }
        }
        impl Decode for $t {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Self(dec.get()?)) }
        }
    )+};
}
id_codec!(PartyId, TreatyId, OrganizationId, AllianceId);

tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch rules apply.
        Realism = 0,
        /// No epoch limits; relations can be set.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Kind of a treaty clause.
    ClauseKind {
        /// Trade: tariff reduction in per cent (1..=100).
        Trade = 0,
        /// Defensive alliance.
        Alliance = 1,
        /// Non-aggression.
        NonAggression = 2,
        /// A right: 0 transit, 1 military access, 2 trading post.
        Rights = 3,
        /// Yearly membership fee of every party, thousand.
        MembershipFee = 4,
        /// Common currency.
        CommonCurrency = 5,
        /// Disputes go to arbitration.
        Arbitration = 6,
    }
);

impl ClauseKind {
    /// First year in realism (game threshold), `None`: always.
    pub fn since(self) -> Option<Year> {
        match self {
            Self::CommonCurrency => Some(CURRENCY_SINCE),
            Self::Arbitration => Some(ARBITRATION_SINCE),
            _ => None,
        }
    }

    /// Valid values.
    pub fn values(self) -> std::ops::RangeInclusive<u32> {
        match self {
            Self::Trade => 1..=MAX_TARIFF,
            Self::Rights => RIGHT_TRANSIT..=RIGHT_TRADING_POST,
            Self::MembershipFee => 1..=MAX_FEE,
            _ => 0..=0,
        }
    }

    /// What a party gives up under this clause, in standing points (game value).
    pub fn burden(self, value: u32) -> i32 {
        match self {
            Self::Trade => (value / 2) as i32,
            Self::Alliance => 25,
            Self::NonAggression => 0,
            Self::Rights => match value {
                RIGHT_MILITARY_ACCESS => 20,
                _ => 5,
            },
            Self::MembershipFee => (value / 200).min(30) as i32,
            Self::CommonCurrency => 35,
            Self::Arbitration => 5,
        }
    }
}

tagged_enum!(
    /// State of a treaty.
    TreatyStatus {
        /// Being drafted; binds nobody.
        Draft = 0,
        /// Proposed, waiting for ratifications.
        Ratifying = 1,
        /// Ratified by all; in force.
        InForce = 2,
        /// Term over or every clause ended.
        Expired = 3,
        /// Fewer than two parties left after withdrawals.
        Terminated = 4,
        /// Void after a breach.
        Broken = 5,
        /// Refused or lapsed.
        Rejected = 6,
    }
);

tagged_enum!(
    /// Purpose of an organization.
    Purpose {
        /// General (a league of states).
        General = 0,
        /// Trade or customs union.
        Trade = 1,
        /// Common defence.
        Defence = 2,
        /// Currency union.
        Currency = 3,
        /// Court of arbitration.
        Arbitration = 4,
    }
);

/// A state that can be party to treaties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    /// Id.
    pub id: PartyId,
    /// Name.
    pub name: String,
}

/// Relation of a pair of parties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    /// Opinion, −100..=100.
    pub opinion: i16,
    /// Trust, 0..=100.
    pub trust: u8,
}

impl Default for Relation {
    fn default() -> Self {
        Self {
            opinion: 0,
            trust: 50,
        }
    }
}

/// A clause of a treaty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreatyClause {
    /// Kind.
    pub kind: ClauseKind,
    /// Value (see [`ClauseKind`]).
    pub value: u32,
    /// Years it runs, 0: the whole treaty.
    pub years: u16,
    /// Year it ends, set when the treaty enters into force.
    pub ends: Option<Year>,
    /// Ended (expired, or the treaty ended).
    pub ended: bool,
}

/// Answer of a party to a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratification {
    /// Ratified (true) or refused.
    pub approved: bool,
    /// Year of the answer.
    pub year: Year,
}

/// A treaty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Treaty {
    /// Id.
    pub id: TreatyId,
    /// Title.
    pub title: String,
    /// Party that proposes it.
    pub proposer: PartyId,
    /// Parties in order (an accession treaty: the applicant first).
    pub parties: Vec<PartyId>,
    /// Clauses.
    pub clauses: Vec<TreatyClause>,
    /// Term in years, 0: indefinite.
    pub years: u16,
    /// State.
    pub status: TreatyStatus,
    /// Year drafted.
    pub created: Year,
    /// Year proposed.
    pub proposed: Option<Year>,
    /// Year it entered into force.
    pub since: Option<Year>,
    /// Year its term ends.
    pub until: Option<Year>,
    /// Year it ended (expired, terminated, broken, rejected).
    pub ended: Option<Year>,
    /// Answers of the parties.
    pub ratifications: BTreeMap<PartyId, Ratification>,
    /// Parties leaving, with the year their notice ends.
    pub leaving: BTreeMap<PartyId, Year>,
    /// Organization this treaty is an accession to.
    pub organization: Option<OrganizationId>,
}

impl Treaty {
    /// Whether a clause of this kind is in effect.
    pub fn has_active(&self, kind: ClauseKind) -> bool {
        self.status == TreatyStatus::InForce
            && self.clauses.iter().any(|c| c.kind == kind && !c.ended)
    }

    /// Whether `party` takes part.
    pub fn includes(&self, party: PartyId) -> bool {
        self.parties.contains(&party)
    }
}

/// Membership of a state in an organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Membership {
    /// Year of joining.
    pub joined: Year,
    /// Fees paid so far, thousand.
    pub paid: u64,
}

/// An international organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organization {
    /// Id.
    pub id: OrganizationId,
    /// Name.
    pub name: String,
    /// Purpose.
    pub purpose: Purpose,
    /// Yearly fee per member, thousand.
    pub fee: u32,
    /// Members that must ratify an accession, per mille (501..=1000).
    pub majority: u16,
    /// Year founded.
    pub founded: Year,
    /// Members.
    pub members: BTreeMap<PartyId, Membership>,
}

impl Organization {
    /// Members that must ratify an accession now.
    pub fn needed(&self) -> usize {
        (self.members.len() * usize::from(self.majority)).div_ceil(1000)
    }
}

/// An alliance formed by a treaty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alliance {
    /// Id.
    pub id: AllianceId,
    /// Name (the treaty title).
    pub name: String,
    /// Treaty with the alliance clause.
    pub treaty: TreatyId,
    /// Members.
    pub members: Vec<PartyId>,
    /// Year formed.
    pub since: Year,
    /// Year ended.
    pub ended: Option<Year>,
}

/// A recorded breach of a treaty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breach {
    /// Treaty.
    pub treaty: TreatyId,
    /// Breaker.
    pub party: PartyId,
    /// Main clause in effect when it was broken.
    pub kind: ClauseKind,
    /// Year.
    pub year: Year,
    /// Settled by arbitration (the treaty stays in force).
    pub arbitrated: bool,
    /// Compensation the breaker pays, thousand.
    pub compensation: u64,
}

/// A chronicle entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Year.
    pub year: Year,
    /// Text.
    pub text: String,
}

/// Treaties, alliances and organizations of a world seen by the own country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreatyState {
    /// Current year.
    pub year: Year,
    /// Rules.
    pub mode: Mode,
    /// The own country.
    pub own: PartyId,
    /// States.
    pub parties: BTreeMap<PartyId, Party>,
    /// Relations per pair (lower id first).
    pub relations: BTreeMap<(PartyId, PartyId), Relation>,
    /// Treaties.
    pub treaties: BTreeMap<TreatyId, Treaty>,
    /// Organizations.
    pub organizations: BTreeMap<OrganizationId, Organization>,
    /// Alliances (ended ones stay for the record).
    pub alliances: BTreeMap<AllianceId, Alliance>,
    /// Breaches.
    pub breaches: Vec<Breach>,
    /// Fees the own country paid, thousand.
    pub fees_paid: u64,
    /// Compensation the own country paid, thousand.
    pub compensation_paid: u64,
    /// Compensation the own country received, thousand.
    pub compensation_received: u64,
    /// Chronicle.
    pub log: Vec<LogEntry>,
    /// Next party id.
    pub next_party: u32,
    /// Next treaty id.
    pub next_treaty: u32,
    /// Next organization id.
    pub next_organization: u32,
    /// Next alliance id.
    pub next_alliance: u32,
}

/// Commands. Drafts belong to the own country; ratification, withdrawal and
/// breach name the acting party.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreatyCommand {
    /// Switch rules.
    SetMode {
        /// Mode.
        mode: Mode,
    },
    /// Add a state.
    AddParty {
        /// Name.
        name: String,
    },
    /// Sandbox: set the relation of a pair.
    SetRelation {
        /// One party.
        a: PartyId,
        /// The other.
        b: PartyId,
        /// Opinion, −100..=100.
        opinion: i16,
        /// Trust, 0..=100.
        trust: u8,
    },
    /// Draft a treaty of the own country (which must be a party).
    DraftTreaty {
        /// Title.
        title: String,
        /// Parties.
        parties: Vec<PartyId>,
        /// Term in years, 0: indefinite.
        years: u16,
    },
    /// Rename a draft.
    SetTitle {
        /// Draft.
        treaty: TreatyId,
        /// Title.
        title: String,
    },
    /// Add a clause to a draft.
    AddClause {
        /// Draft.
        treaty: TreatyId,
        /// Kind.
        kind: ClauseKind,
        /// Value.
        value: u32,
        /// Years, 0: the whole treaty.
        years: u16,
    },
    /// Change value and years of a clause of a draft.
    SetClause {
        /// Draft.
        treaty: TreatyId,
        /// Index.
        index: u8,
        /// Value.
        value: u32,
        /// Years, 0: the whole treaty.
        years: u16,
    },
    /// Remove a clause from a draft.
    RemoveClause {
        /// Draft.
        treaty: TreatyId,
        /// Index.
        index: u8,
    },
    /// Invite a party to a draft.
    InviteParty {
        /// Draft.
        treaty: TreatyId,
        /// Party.
        party: PartyId,
    },
    /// Set the term of a draft.
    SetTerm {
        /// Draft.
        treaty: TreatyId,
        /// Years, 0: indefinite.
        years: u16,
    },
    /// Propose a draft: foreign parties answer at once.
    Propose {
        /// Draft.
        treaty: TreatyId,
    },
    /// A party ratifies or refuses a proposal.
    Ratify {
        /// Treaty.
        treaty: TreatyId,
        /// Party.
        party: PartyId,
        /// Ratify (true) or refuse.
        approve: bool,
    },
    /// A party gives notice and leaves after [`NOTICE_YEARS`].
    Withdraw {
        /// Treaty.
        treaty: TreatyId,
        /// Party.
        party: PartyId,
    },
    /// A party breaks a treaty in force.
    Breach {
        /// Treaty.
        treaty: TreatyId,
        /// Breaker.
        party: PartyId,
    },
    /// Found an organization.
    FoundOrganization {
        /// Name.
        name: String,
        /// Purpose.
        purpose: Purpose,
        /// Yearly fee per member, thousand.
        fee: u32,
        /// Members that must ratify an accession, per mille.
        majority: u16,
        /// Founding member.
        founder: PartyId,
    },
    /// A state applies to join: an accession treaty is proposed.
    ApplyMembership {
        /// Organization.
        organization: OrganizationId,
        /// Applicant.
        party: PartyId,
    },
    /// A member leaves at once.
    LeaveOrganization {
        /// Organization.
        organization: OrganizationId,
        /// Member.
        party: PartyId,
    },
    /// Throw a draft away.
    DiscardDraft {
        /// Draft.
        treaty: TreatyId,
    },
    /// Simulate the next year.
    AdvanceYear {},
    /// Move to a later year without simulating.
    SyncYear {
        /// Year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreatyEvent {
    /// Rules switched.
    ModeChanged {
        /// Mode.
        mode: Mode,
    },
    /// A state was added.
    PartyAdded {
        /// Party.
        party: PartyId,
    },
    /// A relation changed in the sandbox.
    RelationSet {
        /// One party.
        a: PartyId,
        /// The other.
        b: PartyId,
    },
    /// A treaty was drafted.
    TreatyDrafted {
        /// Treaty.
        treaty: TreatyId,
    },
    /// A draft changed.
    DraftChanged {
        /// Treaty.
        treaty: TreatyId,
    },
    /// A draft was proposed.
    TreatyProposed {
        /// Treaty.
        treaty: TreatyId,
    },
    /// A party answered.
    Ratified {
        /// Treaty.
        treaty: TreatyId,
        /// Party.
        party: PartyId,
        /// Ratified or refused.
        approved: bool,
    },
    /// A treaty entered into force.
    TreatyInForce {
        /// Treaty.
        treaty: TreatyId,
    },
    /// A clause expired.
    ClauseExpired {
        /// Treaty.
        treaty: TreatyId,
        /// Clause index.
        index: u8,
    },
    /// A treaty ended (expired, terminated, broken or rejected).
    TreatyEnded {
        /// Treaty.
        treaty: TreatyId,
        /// New status.
        status: TreatyStatus,
    },
    /// A party gave notice.
    NoticeGiven {
        /// Treaty.
        treaty: TreatyId,
        /// Party.
        party: PartyId,
        /// Year it leaves.
        until: Year,
    },
    /// A party left a treaty.
    PartyLeft {
        /// Treaty.
        treaty: TreatyId,
        /// Party.
        party: PartyId,
    },
    /// A breach was recorded.
    TreatyBreached {
        /// Treaty.
        treaty: TreatyId,
        /// Breaker.
        party: PartyId,
        /// Settled by arbitration.
        arbitrated: bool,
    },
    /// An alliance was formed.
    AllianceFormed {
        /// Alliance.
        alliance: AllianceId,
    },
    /// An alliance ended.
    AllianceEnded {
        /// Alliance.
        alliance: AllianceId,
    },
    /// An organization was founded.
    OrganizationFounded {
        /// Organization.
        organization: OrganizationId,
    },
    /// A state joined an organization.
    MemberJoined {
        /// Organization.
        organization: OrganizationId,
        /// Party.
        party: PartyId,
    },
    /// A state left an organization.
    MemberLeft {
        /// Organization.
        organization: OrganizationId,
        /// Party.
        party: PartyId,
    },
    /// A draft was thrown away.
    DraftDiscarded {
        /// Treaty.
        treaty: TreatyId,
    },
    /// A year was simulated.
    YearSimulated {
        /// Year.
        year: Year,
    },
}

/// Key figures of the own country.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indicators {
    /// Own treaties in force.
    pub in_force: u32,
    /// Own proposals waiting for ratifications.
    pub pending: u32,
    /// Proposals waiting for the own answer.
    pub awaiting: u32,
    /// Own drafts.
    pub drafts: u32,
    /// Own alliances in force.
    pub alliances: u32,
    /// Own memberships.
    pub memberships: u32,
    /// Partners in treaties in force.
    pub partners: u32,
    /// Fees per year (clauses and organizations), thousand.
    pub fees: u64,
    /// Breaches recorded (all states).
    pub breaches: u32,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreatyQuery {
    /// Key figures.
    Indicators,
    /// Status of a treaty.
    Status {
        /// Treaty.
        treaty: TreatyId,
    },
    /// Invariants.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreatyAnswer {
    /// Key figures.
    Indicators(Indicators),
    /// Status; `None` for an unknown id.
    Status(Option<TreatyStatus>),
    /// Broken invariants; empty if consistent.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}
fn conflict(msg: &str) -> CommandError {
    CommandError::Conflict(msg.into())
}
fn unknown(msg: &str) -> CommandError {
    CommandError::UnknownTarget(msg.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.chars().any(char::is_control) {
        return Err(invalid(
            "text must be 1..=120 bytes without control characters",
        ));
    }
    Ok(())
}

/// Cuts `s` to at most [`MAX_TEXT_BYTES`] at a character boundary.
fn clip(s: String) -> String {
    if s.len() <= MAX_TEXT_BYTES {
        return s;
    }
    let mut end = MAX_TEXT_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim_end().to_string()
}

fn pair(a: PartyId, b: PartyId) -> (PartyId, PartyId) {
    if a <= b { (a, b) } else { (b, a) }
}

/// German name of a clause kind.
pub fn clause_name(kind: ClauseKind) -> &'static str {
    match kind {
        ClauseKind::Trade => "Handel",
        ClauseKind::Alliance => "Bündnis",
        ClauseKind::NonAggression => "Nichtangriff",
        ClauseKind::Rights => "Rechte",
        ClauseKind::MembershipFee => "Mitgliedsbeitrag",
        ClauseKind::CommonCurrency => "Gemeinsame Währung",
        ClauseKind::Arbitration => "Schlichtung",
    }
}

/// German name of a status.
pub fn status_name(status: TreatyStatus) -> &'static str {
    match status {
        TreatyStatus::Draft => "Entwurf",
        TreatyStatus::Ratifying => "Ratifikation",
        TreatyStatus::InForce => "In Kraft",
        TreatyStatus::Expired => "Ausgelaufen",
        TreatyStatus::Terminated => "Gekündigt",
        TreatyStatus::Broken => "Gebrochen",
        TreatyStatus::Rejected => "Abgelehnt",
    }
}

impl TreatyState {
    /// Empty world in `year` with only the own country.
    pub fn new(year: Year, own_name: &str) -> Self {
        let own = PartyId(1);
        let mut parties = BTreeMap::new();
        parties.insert(
            own,
            Party {
                id: own,
                name: own_name.to_string(),
            },
        );
        Self {
            year,
            mode: Mode::Realism,
            own,
            parties,
            relations: BTreeMap::new(),
            treaties: BTreeMap::new(),
            organizations: BTreeMap::new(),
            alliances: BTreeMap::new(),
            breaches: Vec::new(),
            fees_paid: 0,
            compensation_paid: 0,
            compensation_received: 0,
            log: Vec::new(),
            next_party: 2,
            next_treaty: 1,
            next_organization: 1,
            next_alliance: 1,
        }
    }

    fn note(&mut self, text: String) {
        self.log.push(LogEntry {
            year: self.year,
            text,
        });
        if self.log.len() > MAX_LOG {
            let drop = self.log.len() - MAX_LOG;
            self.log.drain(..drop);
        }
    }

    /// Name of a party.
    pub fn party_name(&self, party: PartyId) -> &str {
        self.parties.get(&party).map_or("?", |p| p.name.as_str())
    }

    /// Relation of a pair (the default for a pair without one).
    pub fn relation(&self, a: PartyId, b: PartyId) -> Relation {
        self.relations.get(&pair(a, b)).copied().unwrap_or_default()
    }

    fn adjust(&mut self, a: PartyId, b: PartyId, opinion: i16, trust: i16) {
        if a == b {
            return;
        }
        let r = self.relations.entry(pair(a, b)).or_default();
        r.opinion = (r.opinion + opinion).clamp(-100, 100);
        r.trust = (i16::from(r.trust) + trust).clamp(0, 100) as u8;
    }

    /// Whether a clause kind is allowed now.
    pub fn clause_allowed(&self, kind: ClauseKind) -> bool {
        self.mode == Mode::Sandbox || kind.since().is_none_or(|y| self.year >= y)
    }

    /// Whether organizations can be founded now.
    pub fn organizations_allowed(&self) -> bool {
        self.mode == Mode::Sandbox || self.year >= ORGANIZATION_SINCE
    }

    /// Standing of `party` towards the other parties of `treaty` minus the
    /// burden of its clauses; it ratifies at [`ACCEPT_THRESHOLD`] or more.
    pub fn standing(&self, party: PartyId, treaty: &Treaty) -> i32 {
        // Members judge an applicant, not each other.
        let others: Vec<PartyId> = match (treaty.organization, treaty.parties.first()) {
            (Some(_), Some(applicant)) if *applicant != party => vec![*applicant],
            _ => treaty
                .parties
                .iter()
                .copied()
                .filter(|p| *p != party)
                .collect(),
        };
        if others.is_empty() {
            return 0;
        }
        let sum: i32 = others
            .iter()
            .map(|o| {
                let r = self.relation(party, *o);
                i32::from(r.opinion) / 2 + i32::from(r.trust)
            })
            .sum();
        let burden: i32 = treaty.clauses.iter().map(|c| c.kind.burden(c.value)).sum();
        sum / others.len() as i32 - burden
    }

    /// Whether a foreign party would ratify.
    pub fn willing(&self, party: PartyId, treaty: &Treaty) -> bool {
        // The applicant of an accession asked for it.
        if treaty.organization.is_some() && treaty.parties.first() == Some(&party) {
            return true;
        }
        self.standing(party, treaty) >= ACCEPT_THRESHOLD
    }

    /// Parties whose answer is still open.
    pub fn open_answers(&self, treaty: &Treaty) -> Vec<PartyId> {
        if treaty.status != TreatyStatus::Ratifying {
            return Vec::new();
        }
        treaty
            .parties
            .iter()
            .copied()
            .filter(|p| !treaty.ratifications.contains_key(p))
            .collect()
    }

    /// Ratifications still needed (0 when it can enter into force).
    pub fn still_needed(&self, treaty: &Treaty) -> usize {
        let approved = |p: &PartyId| treaty.ratifications.get(p).is_some_and(|r| r.approved);
        match treaty.organization.and_then(|o| self.organizations.get(&o)) {
            None => treaty.parties.iter().filter(|p| !approved(p)).count(),
            Some(org) => {
                let applicant = usize::from(!treaty.parties.first().is_some_and(approved));
                let members = treaty
                    .parties
                    .iter()
                    .skip(1)
                    .filter(|p| approved(p))
                    .count();
                applicant + org.needed().saturating_sub(members)
            }
        }
    }

    /// Whether a refusal already decided against the treaty.
    fn refused(&self, treaty: &Treaty) -> bool {
        let refused = |p: &PartyId| treaty.ratifications.get(p).is_some_and(|r| !r.approved);
        match treaty.organization.and_then(|o| self.organizations.get(&o)) {
            None => treaty.parties.iter().any(refused),
            Some(org) => {
                let members = treaty.parties.len().saturating_sub(1);
                let refusals = treaty.parties.iter().skip(1).filter(|p| refused(p)).count();
                treaty.parties.first().is_some_and(refused)
                    || members - refusals.min(members) < org.needed()
            }
        }
    }

    /// Yearly fees of the own country, thousand.
    pub fn fees_per_year(&self) -> u64 {
        let clauses: u64 = self
            .treaties
            .values()
            .filter(|t| t.organization.is_none() && t.includes(self.own))
            .flat_map(|t| {
                t.clauses.iter().filter(move |c| {
                    c.kind == ClauseKind::MembershipFee && t.has_active(c.kind) && !c.ended
                })
            })
            .map(|c| u64::from(c.value))
            .sum();
        let orgs: u64 = self
            .organizations
            .values()
            .filter(|o| o.members.contains_key(&self.own))
            .map(|o| u64::from(o.fee))
            .sum();
        clauses + orgs
    }

    /// Key figures.
    pub fn indicators(&self) -> Indicators {
        let own = self.own;
        let mine = || self.treaties.values().filter(move |t| t.includes(own));
        // Accession treaties count as memberships, not as treaties.
        let treaties = || mine().filter(|t| t.organization.is_none());
        let count = |s: TreatyStatus| treaties().filter(|t| t.status == s).count() as u32;
        let partners: BTreeSet<PartyId> = treaties()
            .filter(|t| t.status == TreatyStatus::InForce)
            .flat_map(|t| t.parties.iter().copied())
            .filter(|p| *p != own)
            .collect();
        Indicators {
            in_force: count(TreatyStatus::InForce),
            pending: mine()
                .filter(|t| {
                    t.status == TreatyStatus::Ratifying && t.ratifications.contains_key(&own)
                })
                .count() as u32,
            awaiting: mine()
                .filter(|t| {
                    t.status == TreatyStatus::Ratifying && !t.ratifications.contains_key(&own)
                })
                .count() as u32,
            drafts: count(TreatyStatus::Draft),
            alliances: self
                .alliances
                .values()
                .filter(|a| a.ended.is_none() && a.members.contains(&own))
                .count() as u32,
            memberships: self
                .organizations
                .values()
                .filter(|o| o.members.contains_key(&own))
                .count() as u32,
            partners: partners.len() as u32,
            fees: self.fees_per_year(),
            breaches: self.breaches.len() as u32,
        }
    }

    fn draft(&self, treaty: TreatyId) -> Result<&Treaty, CommandError> {
        let t = self
            .treaties
            .get(&treaty)
            .ok_or_else(|| unknown("unknown treaty"))?;
        if t.status != TreatyStatus::Draft {
            return Err(conflict("only a draft can be changed"));
        }
        Ok(t)
    }

    fn in_force(&self, treaty: TreatyId, party: PartyId) -> Result<&Treaty, CommandError> {
        let t = self
            .treaties
            .get(&treaty)
            .ok_or_else(|| unknown("unknown treaty"))?;
        if !t.includes(party) {
            return Err(conflict("not a party to the treaty"));
        }
        if t.status != TreatyStatus::InForce {
            return Err(conflict("treaty is not in force"));
        }
        Ok(t)
    }

    fn known_party(&self, party: PartyId) -> Result<(), CommandError> {
        if self.parties.contains_key(&party) {
            Ok(())
        } else {
            Err(unknown("unknown party"))
        }
    }

    /// Validate a command.
    pub fn validate(&self, c: &TreatyCommand) -> Result<(), CommandError> {
        use TreatyCommand as C;
        match c {
            C::SetMode { mode } => {
                if *mode == self.mode {
                    return Err(conflict("mode unchanged"));
                }
                Ok(())
            }
            C::AddParty { name } => {
                check_text(name)?;
                if self.parties.len() >= MAX_PARTIES {
                    return Err(conflict("too many parties"));
                }
                if self.parties.values().any(|p| p.name == *name) {
                    return Err(conflict("name already used"));
                }
                Ok(())
            }
            C::SetRelation {
                a,
                b,
                opinion,
                trust,
            } => {
                if self.mode != Mode::Sandbox {
                    return Err(conflict("only in the sandbox"));
                }
                self.known_party(*a)?;
                self.known_party(*b)?;
                if a == b {
                    return Err(invalid("a relation needs two parties"));
                }
                if !(-100..=100).contains(opinion) || *trust > 100 {
                    return Err(invalid("opinion must be -100..=100 and trust 0..=100"));
                }
                Ok(())
            }
            C::DraftTreaty {
                title,
                parties,
                years,
            } => {
                check_text(title)?;
                if self.treaties.len() >= MAX_TREATIES {
                    return Err(conflict("too many treaties"));
                }
                if *years > MAX_TERM {
                    return Err(invalid("term must be 0..=99 years"));
                }
                if parties.len() < 2 || parties.len() > MAX_TREATY_PARTIES {
                    return Err(invalid("a treaty needs 2..=12 parties"));
                }
                let distinct: BTreeSet<_> = parties.iter().collect();
                if distinct.len() != parties.len() {
                    return Err(invalid("parties must be distinct"));
                }
                for p in parties {
                    self.known_party(*p)?;
                }
                if !parties.contains(&self.own) {
                    return Err(conflict("the own country must be a party"));
                }
                Ok(())
            }
            C::SetTitle { treaty, title } => {
                self.draft(*treaty)?;
                check_text(title)
            }
            C::AddClause {
                treaty,
                kind,
                value,
                years,
            } => {
                let t = self.draft(*treaty)?;
                if t.organization.is_some() {
                    return Err(conflict("an accession treaty cannot be changed"));
                }
                if t.clauses.len() >= MAX_CLAUSES {
                    return Err(conflict("too many clauses"));
                }
                if !kind.values().contains(value) {
                    return Err(invalid("clause value out of range"));
                }
                if *years > MAX_TERM || (t.years > 0 && *years > t.years) {
                    return Err(invalid("a clause cannot run longer than the treaty"));
                }
                if t.clauses
                    .iter()
                    .any(|x| x.kind == *kind && (*kind != ClauseKind::Rights || x.value == *value))
                {
                    return Err(conflict("clause already in the treaty"));
                }
                if !self.clause_allowed(*kind) {
                    return Err(conflict("not yet in this epoch"));
                }
                Ok(())
            }
            C::SetClause {
                treaty,
                index,
                value,
                years,
            } => {
                let t = self.draft(*treaty)?;
                let c = t
                    .clauses
                    .get(usize::from(*index))
                    .ok_or_else(|| unknown("unknown clause"))?;
                if !c.kind.values().contains(value) {
                    return Err(invalid("clause value out of range"));
                }
                if *years > MAX_TERM || (t.years > 0 && *years > t.years) {
                    return Err(invalid("a clause cannot run longer than the treaty"));
                }
                if c.kind == ClauseKind::Rights
                    && t.clauses.iter().enumerate().any(|(i, x)| {
                        i != usize::from(*index)
                            && x.kind == ClauseKind::Rights
                            && x.value == *value
                    })
                {
                    return Err(conflict("clause already in the treaty"));
                }
                Ok(())
            }
            C::RemoveClause { treaty, index } => {
                let t = self.draft(*treaty)?;
                if usize::from(*index) >= t.clauses.len() {
                    return Err(unknown("unknown clause"));
                }
                Ok(())
            }
            C::InviteParty { treaty, party } => {
                let t = self.draft(*treaty)?;
                self.known_party(*party)?;
                if t.includes(*party) {
                    return Err(conflict("already a party"));
                }
                if t.parties.len() >= MAX_TREATY_PARTIES {
                    return Err(conflict("too many parties"));
                }
                Ok(())
            }
            C::SetTerm { treaty, years } => {
                let t = self.draft(*treaty)?;
                if *years > MAX_TERM {
                    return Err(invalid("term must be 0..=99 years"));
                }
                if *years > 0 && t.clauses.iter().any(|c| c.years > *years) {
                    return Err(invalid("a clause cannot run longer than the treaty"));
                }
                Ok(())
            }
            C::Propose { treaty } => {
                let t = self.draft(*treaty)?;
                if t.clauses.is_empty() {
                    return Err(conflict("a treaty needs at least one clause"));
                }
                for c in &t.clauses {
                    if !self.clause_allowed(c.kind) {
                        return Err(conflict("not yet in this epoch"));
                    }
                }
                Ok(())
            }
            C::Ratify { treaty, party, .. } => {
                let t = self
                    .treaties
                    .get(treaty)
                    .ok_or_else(|| unknown("unknown treaty"))?;
                if t.status != TreatyStatus::Ratifying {
                    return Err(conflict("treaty is not waiting for ratification"));
                }
                if !t.includes(*party) {
                    return Err(conflict("not a party to the treaty"));
                }
                if t.ratifications.contains_key(party) {
                    return Err(conflict("already answered"));
                }
                Ok(())
            }
            C::Withdraw { treaty, party } => {
                let t = self.in_force(*treaty, *party)?;
                if t.organization.is_some() {
                    return Err(conflict("leave the organization instead"));
                }
                if t.leaving.contains_key(party) {
                    return Err(conflict("notice already given"));
                }
                Ok(())
            }
            C::Breach { treaty, party } => {
                let t = self.in_force(*treaty, *party)?;
                if t.organization.is_some() {
                    return Err(conflict("leave the organization instead"));
                }
                Ok(())
            }
            C::FoundOrganization {
                name,
                fee,
                majority,
                founder,
                ..
            } => {
                check_text(name)?;
                self.known_party(*founder)?;
                if self.organizations.len() >= MAX_ORGANIZATIONS {
                    return Err(conflict("too many organizations"));
                }
                if self.organizations.values().any(|o| o.name == *name) {
                    return Err(conflict("name already used"));
                }
                if *fee > MAX_FEE {
                    return Err(invalid("fee out of range"));
                }
                if !(501..=1000).contains(majority) {
                    return Err(invalid("majority must be 501..=1000 per mille"));
                }
                if !self.organizations_allowed() {
                    return Err(conflict("not yet in this epoch"));
                }
                Ok(())
            }
            C::ApplyMembership {
                organization,
                party,
            } => {
                let org = self
                    .organizations
                    .get(organization)
                    .ok_or_else(|| unknown("unknown organization"))?;
                self.known_party(*party)?;
                if org.members.contains_key(party) {
                    return Err(conflict("already a member"));
                }
                if org.members.is_empty() {
                    return Err(conflict("organization has no members"));
                }
                if org.members.len() + 1 > MAX_TREATY_PARTIES {
                    return Err(conflict("organization is full"));
                }
                if self.treaties.values().any(|t| {
                    t.organization == Some(*organization)
                        && t.status == TreatyStatus::Ratifying
                        && t.parties.first() == Some(party)
                }) {
                    return Err(conflict("application already pending"));
                }
                if self.treaties.len() >= MAX_TREATIES {
                    return Err(conflict("too many treaties"));
                }
                Ok(())
            }
            C::LeaveOrganization {
                organization,
                party,
            } => {
                let org = self
                    .organizations
                    .get(organization)
                    .ok_or_else(|| unknown("unknown organization"))?;
                if !org.members.contains_key(party) {
                    return Err(conflict("not a member"));
                }
                Ok(())
            }
            C::DiscardDraft { treaty } => self.draft(*treaty).map(|_| ()),
            C::AdvanceYear {} => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("year out of range"));
                }
                Ok(())
            }
            C::SyncYear { year } => {
                if !YEAR_RANGE.contains(year) || *year <= self.year {
                    return Err(invalid("year must be later and in range"));
                }
                Ok(())
            }
        }
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &TreatyCommand) -> Vec<TreatyEvent> {
        use TreatyCommand as C;
        let mut ev = Vec::new();
        match c {
            C::SetMode { mode } => {
                self.mode = *mode;
                self.note(format!(
                    "Modus: {}",
                    if *mode == Mode::Sandbox {
                        "Sandbox"
                    } else {
                        "Realismus"
                    }
                ));
                ev.push(TreatyEvent::ModeChanged { mode: *mode });
            }
            C::AddParty { name } => {
                let id = PartyId(self.next_party);
                self.next_party += 1;
                self.parties.insert(
                    id,
                    Party {
                        id,
                        name: name.clone(),
                    },
                );
                ev.push(TreatyEvent::PartyAdded { party: id });
            }
            C::SetRelation {
                a,
                b,
                opinion,
                trust,
            } => {
                self.relations.insert(
                    pair(*a, *b),
                    Relation {
                        opinion: *opinion,
                        trust: *trust,
                    },
                );
                ev.push(TreatyEvent::RelationSet { a: *a, b: *b });
            }
            C::DraftTreaty {
                title,
                parties,
                years,
            } => {
                let id = TreatyId(self.next_treaty);
                self.next_treaty += 1;
                self.treaties.insert(
                    id,
                    Treaty {
                        id,
                        title: title.clone(),
                        proposer: self.own,
                        parties: parties.clone(),
                        clauses: Vec::new(),
                        years: *years,
                        status: TreatyStatus::Draft,
                        created: self.year,
                        proposed: None,
                        since: None,
                        until: None,
                        ended: None,
                        ratifications: BTreeMap::new(),
                        leaving: BTreeMap::new(),
                        organization: None,
                    },
                );
                ev.push(TreatyEvent::TreatyDrafted { treaty: id });
            }
            C::SetTitle { treaty, title } => {
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.title = title.clone();
                }
                ev.push(TreatyEvent::DraftChanged { treaty: *treaty });
            }
            C::AddClause {
                treaty,
                kind,
                value,
                years,
            } => {
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.clauses.push(TreatyClause {
                        kind: *kind,
                        value: *value,
                        years: *years,
                        ends: None,
                        ended: false,
                    });
                }
                ev.push(TreatyEvent::DraftChanged { treaty: *treaty });
            }
            C::SetClause {
                treaty,
                index,
                value,
                years,
            } => {
                if let Some(c) = self
                    .treaties
                    .get_mut(treaty)
                    .and_then(|t| t.clauses.get_mut(usize::from(*index)))
                {
                    c.value = *value;
                    c.years = *years;
                }
                ev.push(TreatyEvent::DraftChanged { treaty: *treaty });
            }
            C::RemoveClause { treaty, index } => {
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.clauses.remove(usize::from(*index));
                }
                ev.push(TreatyEvent::DraftChanged { treaty: *treaty });
            }
            C::InviteParty { treaty, party } => {
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.parties.push(*party);
                }
                ev.push(TreatyEvent::DraftChanged { treaty: *treaty });
            }
            C::SetTerm { treaty, years } => {
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.years = *years;
                }
                ev.push(TreatyEvent::DraftChanged { treaty: *treaty });
            }
            C::Propose { treaty } => {
                let year = self.year;
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.status = TreatyStatus::Ratifying;
                    t.proposed = Some(year);
                }
                let title = self.treaties[treaty].title.clone();
                self.note(format!("Vorgeschlagen: {title}"));
                ev.push(TreatyEvent::TreatyProposed { treaty: *treaty });
                self.foreign_answers(*treaty, &mut ev);
            }
            C::Ratify {
                treaty,
                party,
                approve,
            } => {
                self.answer_for(*treaty, *party, *approve, &mut ev);
                self.decide(*treaty, &mut ev);
            }
            C::Withdraw { treaty, party } => {
                let until = self.year + NOTICE_YEARS;
                if let Some(t) = self.treaties.get_mut(treaty) {
                    t.leaving.insert(*party, until);
                }
                let text = format!(
                    "{} kündigt {} zum Jahr {until}",
                    self.party_name(*party),
                    self.treaties[treaty].title
                );
                self.note(text);
                ev.push(TreatyEvent::NoticeGiven {
                    treaty: *treaty,
                    party: *party,
                    until,
                });
            }
            C::Breach { treaty, party } => self.breach(*treaty, *party, &mut ev),
            C::FoundOrganization {
                name,
                purpose,
                fee,
                majority,
                founder,
            } => {
                let id = OrganizationId(self.next_organization);
                self.next_organization += 1;
                let mut members = BTreeMap::new();
                members.insert(
                    *founder,
                    Membership {
                        joined: self.year,
                        paid: 0,
                    },
                );
                self.organizations.insert(
                    id,
                    Organization {
                        id,
                        name: name.clone(),
                        purpose: *purpose,
                        fee: *fee,
                        majority: *majority,
                        founded: self.year,
                        members,
                    },
                );
                let text = format!("Gegründet: {name} von {}", self.party_name(*founder));
                self.note(text);
                ev.push(TreatyEvent::OrganizationFounded { organization: id });
                ev.push(TreatyEvent::MemberJoined {
                    organization: id,
                    party: *founder,
                });
            }
            C::ApplyMembership {
                organization,
                party,
            } => {
                let org = &self.organizations[organization];
                let mut parties = vec![*party];
                parties.extend(org.members.keys().copied());
                let title = clip(format!(
                    "Beitritt {} zu {}",
                    self.party_name(*party),
                    org.name
                ));
                let clauses = if org.fee > 0 {
                    vec![TreatyClause {
                        kind: ClauseKind::MembershipFee,
                        value: org.fee,
                        years: 0,
                        ends: None,
                        ended: false,
                    }]
                } else {
                    Vec::new()
                };
                let id = TreatyId(self.next_treaty);
                self.next_treaty += 1;
                self.treaties.insert(
                    id,
                    Treaty {
                        id,
                        title: title.clone(),
                        proposer: *party,
                        parties,
                        clauses,
                        years: 0,
                        status: TreatyStatus::Ratifying,
                        created: self.year,
                        proposed: Some(self.year),
                        since: None,
                        until: None,
                        ended: None,
                        ratifications: BTreeMap::new(),
                        leaving: BTreeMap::new(),
                        organization: Some(*organization),
                    },
                );
                self.note(format!("Beantragt: {title}"));
                ev.push(TreatyEvent::TreatyDrafted { treaty: id });
                ev.push(TreatyEvent::TreatyProposed { treaty: id });
                self.foreign_answers(id, &mut ev);
            }
            C::LeaveOrganization {
                organization,
                party,
            } => {
                if let Some(org) = self.organizations.get_mut(organization) {
                    org.members.remove(party);
                }
                let year = self.year;
                let accessions: Vec<TreatyId> = self
                    .treaties
                    .values()
                    .filter(|t| {
                        t.organization == Some(*organization)
                            && t.status == TreatyStatus::InForce
                            && t.parties.first() == Some(party)
                    })
                    .map(|t| t.id)
                    .collect();
                for id in accessions {
                    self.end_treaty(id, TreatyStatus::Terminated, year, &mut ev);
                }
                let text = format!(
                    "{} tritt aus {} aus",
                    self.party_name(*party),
                    self.organizations[organization].name
                );
                self.note(text);
                ev.push(TreatyEvent::MemberLeft {
                    organization: *organization,
                    party: *party,
                });
            }
            C::DiscardDraft { treaty } => {
                self.treaties.remove(treaty);
                ev.push(TreatyEvent::DraftDiscarded { treaty: *treaty });
            }
            C::AdvanceYear {} => self.advance_year(&mut ev),
            C::SyncYear { year } => {
                self.year = *year;
                ev.push(TreatyEvent::YearSimulated { year: *year });
            }
        }
        ev
    }

    /// Records an answer (no decision).
    fn answer_for(
        &mut self,
        treaty: TreatyId,
        party: PartyId,
        approved: bool,
        ev: &mut Vec<TreatyEvent>,
    ) {
        let year = self.year;
        if let Some(t) = self.treaties.get_mut(&treaty) {
            t.ratifications
                .insert(party, Ratification { approved, year });
        }
        ev.push(TreatyEvent::Ratified {
            treaty,
            party,
            approved,
        });
    }

    /// Foreign parties answer a fresh proposal; then the treaty is decided if it can be.
    fn foreign_answers(&mut self, treaty: TreatyId, ev: &mut Vec<TreatyEvent>) {
        let t = self.treaties[&treaty].clone();
        let own = self.own;
        for p in t.parties.iter().copied().filter(|p| *p != own) {
            let yes = self.willing(p, &t);
            self.answer_for(treaty, p, yes, ev);
        }
        self.decide(treaty, ev);
    }

    /// Enters into force or rejects a treaty once that is decided.
    fn decide(&mut self, treaty: TreatyId, ev: &mut Vec<TreatyEvent>) {
        let t = &self.treaties[&treaty];
        if t.status != TreatyStatus::Ratifying {
            return;
        }
        if self.refused(t) {
            let year = self.year;
            self.end_treaty(treaty, TreatyStatus::Rejected, year, ev);
        } else if self.still_needed(t) == 0 {
            self.enter_force(treaty, ev);
        }
    }

    fn enter_force(&mut self, treaty: TreatyId, ev: &mut Vec<TreatyEvent>) {
        let year = self.year;
        let t = self.treaties.get_mut(&treaty).expect("treaty exists");
        t.status = TreatyStatus::InForce;
        t.since = Some(year);
        t.until = (t.years > 0).then(|| year + Year::from(t.years));
        let until = t.until;
        for c in &mut t.clauses {
            c.ends = if c.years > 0 {
                Some(year + Year::from(c.years))
            } else {
                until
            };
        }
        let t = t.clone();
        for (i, a) in t.parties.iter().enumerate() {
            for b in &t.parties[i + 1..] {
                self.adjust(*a, *b, CONCLUSION_BONUS, CONCLUSION_BONUS);
            }
        }
        if let Some(org) = t.organization {
            let applicant = t.parties[0];
            if let Some(o) = self.organizations.get_mut(&org) {
                o.members.insert(
                    applicant,
                    Membership {
                        joined: year,
                        paid: 0,
                    },
                );
            }
            ev.push(TreatyEvent::MemberJoined {
                organization: org,
                party: applicant,
            });
        }
        if t.has_active(ClauseKind::Alliance) {
            let id = AllianceId(self.next_alliance);
            self.next_alliance += 1;
            self.alliances.insert(
                id,
                Alliance {
                    id,
                    name: t.title.clone(),
                    treaty,
                    members: t.parties.clone(),
                    since: year,
                    ended: None,
                },
            );
            ev.push(TreatyEvent::AllianceFormed { alliance: id });
        }
        self.note(format!("In Kraft: {}", t.title));
        ev.push(TreatyEvent::TreatyInForce { treaty });
    }

    fn end_alliances(&mut self, treaty: TreatyId, year: Year, ev: &mut Vec<TreatyEvent>) {
        for a in self.alliances.values_mut() {
            if a.treaty == treaty && a.ended.is_none() {
                a.ended = Some(year);
                ev.push(TreatyEvent::AllianceEnded { alliance: a.id });
            }
        }
    }

    fn end_treaty(
        &mut self,
        treaty: TreatyId,
        status: TreatyStatus,
        year: Year,
        ev: &mut Vec<TreatyEvent>,
    ) {
        let Some(t) = self.treaties.get_mut(&treaty) else {
            return;
        };
        t.status = status;
        t.ended = Some(year);
        t.leaving.clear();
        for c in &mut t.clauses {
            c.ended = true;
        }
        let title = t.title.clone();
        self.end_alliances(treaty, year, ev);
        self.note(format!("{}: {title}", status_name(status)));
        ev.push(TreatyEvent::TreatyEnded { treaty, status });
    }

    fn breach(&mut self, treaty: TreatyId, party: PartyId, ev: &mut Vec<TreatyEvent>) {
        let t = self.treaties[&treaty].clone();
        let arbitrated = t.has_active(ClauseKind::Arbitration);
        let kind = t
            .clauses
            .iter()
            .filter(|c| !c.ended)
            .max_by_key(|c| (c.kind.burden(c.value), std::cmp::Reverse(c.kind)))
            .map_or(ClauseKind::Arbitration, |c| c.kind);
        let others: Vec<PartyId> = t.parties.iter().copied().filter(|p| *p != party).collect();
        let compensation = if arbitrated {
            COMPENSATION * others.len() as u64
        } else {
            0
        };
        let (opinion, trust) = if arbitrated {
            (ARBITRATED_OPINION, ARBITRATED_TRUST)
        } else {
            (BREACH_OPINION, BREACH_TRUST)
        };
        for o in &others {
            self.adjust(party, *o, -opinion, -trust);
        }
        let third: Vec<PartyId> = self
            .parties
            .keys()
            .copied()
            .filter(|p| *p != party && !t.includes(*p))
            .collect();
        for o in third {
            self.adjust(party, o, 0, -REPUTATION_TRUST);
        }
        if arbitrated {
            if party == self.own {
                self.compensation_paid += compensation;
            } else if others.contains(&self.own) {
                self.compensation_received += COMPENSATION;
            }
        }
        self.breaches.push(Breach {
            treaty,
            party,
            kind,
            year: self.year,
            arbitrated,
            compensation,
        });
        if self.breaches.len() > MAX_BREACHES {
            let drop = self.breaches.len() - MAX_BREACHES;
            self.breaches.drain(..drop);
        }
        self.note(format!(
            "Vertragsbruch: {} bricht {}{}",
            self.party_name(party),
            t.title,
            if arbitrated { " (Schiedsspruch)" } else { "" }
        ));
        ev.push(TreatyEvent::TreatyBreached {
            treaty,
            party,
            arbitrated,
        });
        if !arbitrated {
            let year = self.year;
            self.end_treaty(treaty, TreatyStatus::Broken, year, ev);
        }
    }

    fn advance_year(&mut self, ev: &mut Vec<TreatyEvent>) {
        self.year += 1;
        let year = self.year;
        let ids: Vec<TreatyId> = self.treaties.keys().copied().collect();
        for id in ids {
            let t = self.treaties[&id].clone();
            match t.status {
                TreatyStatus::Ratifying => {
                    if t.proposed.is_some_and(|p| year >= p + PROPOSAL_YEARS) {
                        self.end_treaty(id, TreatyStatus::Rejected, year, ev);
                    }
                }
                TreatyStatus::InForce => self.advance_treaty(id, year, ev),
                _ => {}
            }
        }
        // Fees of clauses and organizations.
        let own = self.own;
        let fees: u64 = self
            .treaties
            .values()
            .filter(|t| {
                t.organization.is_none() && t.includes(own) && t.status == TreatyStatus::InForce
            })
            .flat_map(|t| t.clauses.iter())
            .filter(|c| c.kind == ClauseKind::MembershipFee && !c.ended)
            .map(|c| u64::from(c.value))
            .sum();
        self.fees_paid += fees;
        for org in self.organizations.values_mut() {
            for (p, m) in &mut org.members {
                m.paid += u64::from(org.fee);
                if *p == own {
                    self.fees_paid += u64::from(org.fee);
                }
            }
        }
        // Treaties build trust; opinion drifts towards zero.
        let in_force: Vec<Vec<PartyId>> = self
            .treaties
            .values()
            .filter(|t| t.status == TreatyStatus::InForce)
            .map(|t| t.parties.clone())
            .collect();
        for r in self.relations.values_mut() {
            r.opinion -= r.opinion.signum();
        }
        for parties in in_force {
            for (i, a) in parties.iter().enumerate() {
                for b in &parties[i + 1..] {
                    self.adjust(*a, *b, 0, TREATY_TRUST_PER_YEAR);
                }
            }
        }
        ev.push(TreatyEvent::YearSimulated { year });
    }

    fn advance_treaty(&mut self, id: TreatyId, year: Year, ev: &mut Vec<TreatyEvent>) {
        // Notices that ran out.
        let leaving: Vec<PartyId> = self.treaties[&id]
            .leaving
            .iter()
            .filter(|(_, until)| **until <= year)
            .map(|(p, _)| *p)
            .collect();
        for p in leaving {
            let t = self.treaties.get_mut(&id).expect("treaty exists");
            t.leaving.remove(&p);
            t.parties.retain(|x| *x != p);
            let title = t.title.clone();
            for a in self.alliances.values_mut() {
                if a.treaty == id && a.ended.is_none() {
                    a.members.retain(|x| *x != p);
                }
            }
            let name = self.party_name(p).to_string();
            self.note(format!("{name} verlässt {title}"));
            ev.push(TreatyEvent::PartyLeft {
                treaty: id,
                party: p,
            });
        }
        if self.treaties[&id].parties.len() < 2 {
            self.end_treaty(id, TreatyStatus::Terminated, year, ev);
            return;
        }
        if self.treaties[&id].until.is_some_and(|u| year >= u) {
            self.end_treaty(id, TreatyStatus::Expired, year, ev);
            return;
        }
        let mut alliance_over = false;
        let t = self.treaties.get_mut(&id).expect("treaty exists");
        let mut expired = Vec::new();
        for (i, c) in t.clauses.iter_mut().enumerate() {
            if !c.ended && c.ends.is_some_and(|e| year >= e) {
                c.ended = true;
                alliance_over |= c.kind == ClauseKind::Alliance;
                expired.push(i as u8);
            }
        }
        let all_ended = !t.clauses.is_empty() && t.clauses.iter().all(|c| c.ended);
        let title = t.title.clone();
        for index in expired {
            let kind = self.treaties[&id].clauses[usize::from(index)].kind;
            self.note(format!(
                "Klausel ausgelaufen: {} in {title}",
                clause_name(kind)
            ));
            ev.push(TreatyEvent::ClauseExpired { treaty: id, index });
        }
        if all_ended {
            self.end_treaty(id, TreatyStatus::Expired, year, ev);
        } else if alliance_over {
            self.end_alliances(id, year, ev);
        }
    }

    /// Answer a query.
    pub fn answer(&self, q: &TreatyQuery) -> TreatyAnswer {
        match q {
            TreatyQuery::Indicators => TreatyAnswer::Indicators(self.indicators()),
            TreatyQuery::Status { treaty } => {
                TreatyAnswer::Status(self.treaties.get(treaty).map(|t| t.status))
            }
            TreatyQuery::Check => TreatyAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        if !self.parties.contains_key(&self.own) {
            e.push("own country missing".into());
        }
        let mut names = BTreeSet::new();
        for (id, p) in &self.parties {
            if *id != p.id || id.0 == 0 || id.0 >= self.next_party {
                e.push(format!("party id {}", id.0));
            }
            if check_text(&p.name).is_err() || !names.insert(&p.name) {
                e.push(format!("party {} name", id.0));
            }
        }
        if self.parties.len() > MAX_PARTIES {
            e.push("too many parties".into());
        }
        for ((a, b), r) in &self.relations {
            if a >= b || !self.parties.contains_key(a) || !self.parties.contains_key(b) {
                e.push(format!("relation {}-{}", a.0, b.0));
            }
            if !(-100..=100).contains(&r.opinion) || r.trust > 100 {
                e.push(format!("relation {}-{} values", a.0, b.0));
            }
        }
        for (id, t) in &self.treaties {
            if *id != t.id || id.0 == 0 || id.0 >= self.next_treaty {
                e.push(format!("treaty id {}", id.0));
            }
            if check_text(&t.title).is_err() {
                e.push(format!("treaty {} title", id.0));
            }
            let distinct: BTreeSet<_> = t.parties.iter().collect();
            if distinct.len() != t.parties.len()
                || t.parties.iter().any(|p| !self.parties.contains_key(p))
                || t.parties.len() > MAX_TREATY_PARTIES
            {
                e.push(format!("treaty {} parties", id.0));
            }
            let open = matches!(
                t.status,
                TreatyStatus::Draft | TreatyStatus::Ratifying | TreatyStatus::InForce
            );
            if open && t.parties.len() < 2 {
                e.push(format!("treaty {} has fewer than two parties", id.0));
            }
            if matches!(t.status, TreatyStatus::Draft | TreatyStatus::Ratifying)
                && !t.includes(t.proposer)
            {
                e.push(format!("treaty {} proposer", id.0));
            }
            if t.clauses.len() > MAX_CLAUSES || t.years > MAX_TERM {
                e.push(format!("treaty {} clauses or term", id.0));
            }
            for c in &t.clauses {
                if !c.kind.values().contains(&c.value) || c.years > MAX_TERM {
                    e.push(format!("treaty {} clause value", id.0));
                }
            }
            match t.status {
                TreatyStatus::Draft => {
                    if !t.ratifications.is_empty() || t.since.is_some() || t.proposed.is_some() {
                        e.push(format!("draft {} answered", id.0));
                    }
                }
                TreatyStatus::Ratifying => {
                    if t.proposed.is_none() || t.since.is_some() {
                        e.push(format!("treaty {} proposal", id.0));
                    }
                    if t.ratifications.keys().any(|p| !t.includes(*p)) {
                        e.push(format!("treaty {} answer of a non-party", id.0));
                    }
                }
                TreatyStatus::InForce => {
                    if t.since.is_none() || t.ended.is_some() {
                        e.push(format!("treaty {} in force without a start", id.0));
                    }
                    if t.until
                        != t.since
                            .map(|s| s + Year::from(t.years))
                            .filter(|_| t.years > 0)
                    {
                        e.push(format!("treaty {} term", id.0));
                    }
                }
                _ => {
                    if t.ended.is_none() || t.clauses.iter().any(|c| !c.ended) {
                        e.push(format!("treaty {} ended without an end", id.0));
                    }
                }
            }
            if t.leaving.keys().any(|p| !t.includes(*p)) {
                e.push(format!("treaty {} notice of a non-party", id.0));
            }
            if t.organization
                .is_some_and(|o| !self.organizations.contains_key(&o))
            {
                e.push(format!("treaty {} organization", id.0));
            }
        }
        if self.treaties.len() > MAX_TREATIES {
            e.push("too many treaties".into());
        }
        for (id, o) in &self.organizations {
            if *id != o.id || id.0 == 0 || id.0 >= self.next_organization {
                e.push(format!("organization id {}", id.0));
            }
            if check_text(&o.name).is_err()
                || o.fee > MAX_FEE
                || !(501..=1000).contains(&o.majority)
            {
                e.push(format!("organization {} settings", id.0));
            }
            if o.members.keys().any(|p| !self.parties.contains_key(p)) {
                e.push(format!("organization {} members", id.0));
            }
        }
        for (id, a) in &self.alliances {
            if *id != a.id || id.0 == 0 || id.0 >= self.next_alliance {
                e.push(format!("alliance id {}", id.0));
            }
            match self.treaties.get(&a.treaty) {
                None => e.push(format!("alliance {} treaty", id.0)),
                Some(t) if a.ended.is_none() && !t.has_active(ClauseKind::Alliance) => {
                    e.push(format!("alliance {} without an alliance clause", id.0));
                }
                Some(_) => {}
            }
            if a.members.iter().any(|p| !self.parties.contains_key(p)) {
                e.push(format!("alliance {} members", id.0));
            }
        }
        for b in &self.breaches {
            if !self.treaties.contains_key(&b.treaty) || !self.parties.contains_key(&b.party) {
                e.push(format!("breach of treaty {}", b.treaty.0));
            }
        }
        e
    }
}

/// Domain glue.
pub struct TreatyDomain;

impl Domain for TreatyDomain {
    const SCHEMA_ID: &'static str = "kod.treaty";
    const SCHEMA_VERSION: u32 = 1;
    type State = TreatyState;
    type Command = TreatyCommand;
    type Event = TreatyEvent;
    type Query = TreatyQuery;
    type Answer = TreatyAnswer;

    fn validate(
        state: &TreatyState,
        _actor: ActorId,
        c: &TreatyCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut TreatyState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &TreatyCommand,
        events: &mut Vec<TreatyEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &TreatyState, q: &TreatyQuery) -> TreatyAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Party { id, name });
struct_codec!(Relation { opinion, trust });
struct_codec!(TreatyClause {
    kind,
    value,
    years,
    ends,
    ended
});
struct_codec!(Ratification { approved, year });
struct_codec!(Treaty {
    id,
    title,
    proposer,
    parties,
    clauses,
    years,
    status,
    created,
    proposed,
    since,
    until,
    ended,
    ratifications,
    leaving,
    organization
});
struct_codec!(Membership { joined, paid });
struct_codec!(Organization {
    id,
    name,
    purpose,
    fee,
    majority,
    founded,
    members
});
struct_codec!(Alliance {
    id,
    name,
    treaty,
    members,
    since,
    ended
});
struct_codec!(Breach {
    treaty,
    party,
    kind,
    year,
    arbitrated,
    compensation
});
struct_codec!(LogEntry { year, text });
struct_codec!(TreatyState {
    year,
    mode,
    own,
    parties,
    relations,
    treaties,
    organizations,
    alliances,
    breaches,
    fees_paid,
    compensation_paid,
    compensation_received,
    log,
    next_party,
    next_treaty,
    next_organization,
    next_alliance
});
variant_codec!(TreatyCommand {
    0 => SetMode { mode },
    1 => AddParty { name },
    2 => SetRelation { a, b, opinion, trust },
    3 => DraftTreaty { title, parties, years },
    4 => SetTitle { treaty, title },
    5 => AddClause { treaty, kind, value, years },
    6 => RemoveClause { treaty, index },
    7 => InviteParty { treaty, party },
    8 => SetTerm { treaty, years },
    9 => Propose { treaty },
    10 => Ratify { treaty, party, approve },
    11 => Withdraw { treaty, party },
    12 => Breach { treaty, party },
    13 => FoundOrganization { name, purpose, fee, majority, founder },
    14 => ApplyMembership { organization, party },
    15 => LeaveOrganization { organization, party },
    16 => DiscardDraft { treaty },
    17 => AdvanceYear {},
    18 => SyncYear { year },
    19 => SetClause { treaty, index, value, years },
});
variant_codec!(TreatyEvent {
    0 => ModeChanged { mode },
    1 => PartyAdded { party },
    2 => RelationSet { a, b },
    3 => TreatyDrafted { treaty },
    4 => DraftChanged { treaty },
    5 => TreatyProposed { treaty },
    6 => Ratified { treaty, party, approved },
    7 => TreatyInForce { treaty },
    8 => ClauseExpired { treaty, index },
    9 => TreatyEnded { treaty, status },
    10 => NoticeGiven { treaty, party, until },
    11 => PartyLeft { treaty, party },
    12 => TreatyBreached { treaty, party, arbitrated },
    13 => AllianceFormed { alliance },
    14 => AllianceEnded { alliance },
    15 => OrganizationFounded { organization },
    16 => MemberJoined { organization, party },
    17 => MemberLeft { organization, party },
    18 => DraftDiscarded { treaty },
    19 => YearSimulated { year },
});

// --- seed fixture -------------------------------------------------------------------

/// Name of the own country of the fixture.
pub const FIXTURE_OWN: &str = "Beispielland";
/// Foreign states of the fixture.
pub const FIXTURE_FOREIGN: [&str; 4] = ["Nordreich", "Westbund", "Südliga", "Ostmark"];

/// Fictional world in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> TreatyState {
    seed_fixture_at(1936)
}

/// Fictional world in `year` (names and numbers are invented, not
/// historical): the own country and four neighbours. Six years of history are
/// played through the commands: a trade agreement with the Westbund (10 %,
/// five years), a non-aggression pact with the Nordreich (ten years, with
/// arbitration where the epoch allows it), the alliance of the south with
/// Südliga and Ostmark whose transit right has expired, a fishing agreement
/// the Nordreich broke, an arbitration (or non-aggression) offer of the
/// Westbund waiting for the own answer, the draft of a trade agreement with
/// the Ostmark (8 %, five years) and, from [`ORGANIZATION_SINCE`], two
/// organizations: the league of states (own country, Westbund, Nordreich) and
/// the northern customs union the own country is not part of.
pub fn seed_fixture_at(year: Year) -> TreatyState {
    let start = year
        .saturating_sub(6)
        .clamp(*YEAR_RANGE.start(), *YEAR_RANGE.end() - 6);
    let mut s = TreatyState::new(start, FIXTURE_OWN);
    let run = |s: &mut TreatyState, c: TreatyCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    for name in FIXTURE_FOREIGN {
        run(&mut s, TreatyCommand::AddParty { name: name.into() });
    }
    let own = s.own;
    let [north, west, south, east] = [2, 3, 4, 5].map(PartyId);
    for (a, b, opinion, trust) in [
        (own, west, 40, 60),
        (own, north, 10, 50),
        (own, south, 50, 70),
        (own, east, 30, 55),
        (south, east, 40, 60),
        (north, east, 30, 50),
        (north, west, 20, 50),
        (west, south, 0, 50),
        (north, south, -20, 40),
        (west, east, 10, 50),
    ] {
        s.relations.insert(pair(a, b), Relation { opinion, trust });
    }
    // Concludes a treaty of the own country through draft, proposal and ratification.
    let conclude = |s: &mut TreatyState,
                    title: &str,
                    parties: Vec<PartyId>,
                    years: u16,
                    clauses: &[(ClauseKind, u32, u16)]| {
        let id = TreatyId(s.next_treaty);
        run(
            s,
            TreatyCommand::DraftTreaty {
                title: title.into(),
                parties,
                years,
            },
        );
        for (kind, value, years) in clauses {
            if s.clause_allowed(*kind) {
                run(
                    s,
                    TreatyCommand::AddClause {
                        treaty: id,
                        kind: *kind,
                        value: *value,
                        years: *years,
                    },
                );
            }
        }
        run(s, TreatyCommand::Propose { treaty: id });
        run(
            s,
            TreatyCommand::Ratify {
                treaty: id,
                party: s.own,
                approve: true,
            },
        );
        id
    };
    // Year 1: the fishing agreement and the league of states.
    let fishing = conclude(
        &mut s,
        "Fischereiabkommen mit dem Nordreich",
        vec![own, north],
        10,
        &[(ClauseKind::Rights, RIGHT_TRADING_POST, 0)],
    );
    if s.organizations_allowed() {
        let league = OrganizationId(s.next_organization);
        run(
            &mut s,
            TreatyCommand::FoundOrganization {
                name: "Liga der Staaten".into(),
                purpose: Purpose::General,
                fee: 1200,
                majority: 666,
                founder: own,
            },
        );
        for p in [west, north] {
            let accession = TreatyId(s.next_treaty);
            run(
                &mut s,
                TreatyCommand::ApplyMembership {
                    organization: league,
                    party: p,
                },
            );
            if s.treaties[&accession].status == TreatyStatus::Ratifying {
                run(
                    &mut s,
                    TreatyCommand::Ratify {
                        treaty: accession,
                        party: own,
                        approve: true,
                    },
                );
            }
        }
    }
    run(&mut s, TreatyCommand::AdvanceYear {});
    // Year 2: non-aggression pact.
    conclude(
        &mut s,
        "Nichtangriffspakt mit dem Nordreich",
        vec![own, north],
        10,
        &[
            (ClauseKind::NonAggression, 0, 0),
            (ClauseKind::Arbitration, 0, 0),
        ],
    );
    run(&mut s, TreatyCommand::AdvanceYear {});
    // Year 3: the alliance of the south with a transit right for three years.
    conclude(
        &mut s,
        "Bündnis des Südens",
        vec![own, south, east],
        0,
        &[
            (ClauseKind::Alliance, 0, 0),
            (ClauseKind::Rights, RIGHT_TRANSIT, 3),
        ],
    );
    run(&mut s, TreatyCommand::AdvanceYear {});
    // Year 4: trade agreement and the customs union of the north.
    conclude(
        &mut s,
        "Handelsabkommen mit dem Westbund",
        vec![own, west],
        5,
        &[(ClauseKind::Trade, 10, 0)],
    );
    if s.organizations_allowed() {
        let union = OrganizationId(s.next_organization);
        run(
            &mut s,
            TreatyCommand::FoundOrganization {
                name: "Zollunion des Nordens".into(),
                purpose: Purpose::Trade,
                fee: 800,
                majority: 1000,
                founder: north,
            },
        );
        run(
            &mut s,
            TreatyCommand::ApplyMembership {
                organization: union,
                party: east,
            },
        );
    }
    run(&mut s, TreatyCommand::AdvanceYear {});
    // Year 5: the Nordreich breaks the fishing agreement.
    run(
        &mut s,
        TreatyCommand::Breach {
            treaty: fishing,
            party: north,
        },
    );
    run(&mut s, TreatyCommand::AdvanceYear {});
    // Year 6: an offer of the Westbund waits for the own answer.
    let offer = TreatyId(s.next_treaty);
    let kind = if s.clause_allowed(ClauseKind::Arbitration) {
        ClauseKind::Arbitration
    } else {
        ClauseKind::NonAggression
    };
    run(
        &mut s,
        TreatyCommand::DraftTreaty {
            title: if kind == ClauseKind::Arbitration {
                "Schiedsabkommen mit dem Westbund".into()
            } else {
                "Friedensabkommen mit dem Westbund".into()
            },
            parties: vec![west, own],
            years: 10,
        },
    );
    run(
        &mut s,
        TreatyCommand::AddClause {
            treaty: offer,
            kind,
            value: 0,
            years: 0,
        },
    );
    s.treaties.get_mut(&offer).expect("drafted").proposer = west;
    run(&mut s, TreatyCommand::Propose { treaty: offer });
    run(&mut s, TreatyCommand::AdvanceYear {});
    // The year itself: a draft as in the mockup.
    let draft = TreatyId(s.next_treaty);
    run(
        &mut s,
        TreatyCommand::DraftTreaty {
            title: "Handelsabkommen mit der Ostmark".into(),
            parties: vec![own, east],
            years: 5,
        },
    );
    run(
        &mut s,
        TreatyCommand::AddClause {
            treaty: draft,
            kind: ClauseKind::Trade,
            value: 8,
            years: 0,
        },
    );
    s
}
