//! F-24 public opinion, media and unrest (#34).
//!
//! - **Conditions** (Lebensbedingungen): six issues (wages, prices, work,
//!   welfare, rights, order), each a value per mille (higher is better from a
//!   neutral view). Events, concessions, repression and press freedom move
//!   them; each year they recover by 1/[`RECOVERY`] toward the middle.
//! - **InterestGroup** with an **OpinionVector**: every group kind weighs the
//!   issues and sees some of them with the opposite sign (entrepreneurs
//!   welcome low wages, farmers high prices). The opinion vector is the
//!   group's view of every issue; the weighted mean is the target of its
//!   satisfaction. Each simulated year satisfaction moves half way to the
//!   target plus the media effect plus a seeded swing within the group's
//!   volatility, so no group reacts identically twice. Every step is kept as
//!   an [`Explain`] record.
//! - **Unions** (Gewerkschaften): the organisation of a group (per mille).
//!   Organised groups that may strike protest by strikes.
//! - **MediaOutlet**: newspapers, radio and television with reach and slant
//!   (critical to friendly). Their effect is weighted by the trust in the
//!   media; **press freedom** caps critical slant, lowers trust and the rights
//!   condition.
//! - **Demands** (Forderungen): a group raises a demand on its worst issue
//!   once its view of the issue falls below [`DEMAND_BELOW`]. Granting improves
//!   the condition for the group (and worsens it for groups with the opposite
//!   view); rejecting radicalises.
//! - **Protest**: arises from modelled causes only. The pressure of a group is
//!   its discontent times its organisation and radicalism; above
//!   [`PROTEST_FROM`] a protest starts by seeded chance. Protests have levels
//!   1..=4 (rally or warning strike, mass protest or strike, uprising or
//!   general strike, revolution) and escalate or calm down every year by
//!   seeded chance from pressure, dialogue and repression. Repression lowers
//!   the level at once but radicalises and costs legitimacy; dialogue calms.
//! - **Legitimacy**: satisfaction, trust and calm, minus repression; a
//!   revolution or a legitimacy below [`CRISIS_BELOW`] starts a political
//!   crisis that ends when no protest reaches level 3 and legitimacy recovers.
//! - **Realism** follows epoch thresholds for media kinds; events, conditions
//!   and protests may be set by hand only in sandbox, where every such
//!   override is logged. In realism events happen by seeded chance.
//!
//! All constants are game constants, not historical data. Stable tags (C ABI
//! and saves): modes 0..=1, issues 0..=5, group kinds 0..=6, media kinds
//! 0..=2, press freedom 0..=2, event kinds 0..=5, protest kinds 0..=1,
//! demand states 0..=2, note kinds 0..=16.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Region identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(pub u32);

/// Interest group identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub u32);

/// Media outlet identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutletId(pub u32);

/// Demand identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DemandId(pub u32);

/// Protest identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProtestId(pub u32);

/// Year (astronomical numbering).
pub type Year = i32;

/// Maximum name and reason length in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Valid years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Maximum number of regions, groups, outlets, demands or protests.
pub const MAX_ENTITIES: usize = 1000;
/// Maximum inhabitants of a region.
pub const MAX_PEOPLE: u64 = 10_000_000_000;
/// Kept yearly records.
pub const MAX_HISTORY: usize = 500;
/// Kept notes.
pub const MAX_NOTES: usize = 500;
/// Conditions move 1/RECOVERY of the way to [`NEUTRAL`] each year.
pub const RECOVERY: i32 = 20;
/// Neutral condition.
pub const NEUTRAL: i32 = 500;
/// A group raises a demand when its view of an issue is below this (‰).
pub const DEMAND_BELOW: u16 = 450;
/// Open demands per group at most.
pub const MAX_OPEN_DEMANDS: usize = 3;
/// Pressure (‰) from which protests may start.
pub const PROTEST_FROM: u16 = 100;
/// Legitimacy (‰) below which a political crisis starts.
pub const CRISIS_BELOW: u16 = 300;
/// Legitimacy (‰) a crisis needs to end.
pub const CRISIS_ENDS: u16 = 400;
/// Change of a condition by a granted demand (‰).
pub const CONCESSION: i32 = 150;
/// Highest protest level (revolution).
pub const MAX_LEVEL: u8 = 4;
/// Strike days per striking person and level each year.
pub const STRIKE_DAYS: u64 = 5;
/// First year with unions and strikes in realism (game threshold).
pub const UNIONS_SINCE: Year = 1824;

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
id_codec!(RegionId, GroupId, OutletId, DemandId, ProtestId);

tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch thresholds; overrides refused; events by chance.
        Realism = 0,
        /// Free play; overrides logged.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Issue of the living conditions.
    Issue {
        /// Wages and incomes.
        Wages = 0,
        /// Prices and cost of living (higher is cheaper).
        Prices = 1,
        /// Work and employment.
        Work = 2,
        /// Welfare state and social security.
        Welfare = 3,
        /// Civil rights and freedoms.
        Rights = 4,
        /// Public order and security.
        Order = 5,
    }
);

tagged_enum!(
    /// Kind of interest group.
    GroupKind {
        /// Workers (may strike).
        Workers = 0,
        /// Farmers (may strike: delivery strikes).
        Farmers = 1,
        /// Entrepreneurs.
        Entrepreneurs = 2,
        /// Middle class.
        MiddleClass = 3,
        /// Clergy.
        Clergy = 4,
        /// Military.
        Military = 5,
        /// Intellectuals and students.
        Intellectuals = 6,
    }
);

impl GroupKind {
    /// Weight (‰) and view (+1 the condition as is, -1 the opposite) of every
    /// issue in tag order. Game constants.
    pub fn stance(self) -> [(u16, i8); 6] {
        match self {
            Self::Workers => [(300, 1), (250, 1), (250, 1), (150, 1), (50, 1), (0, 1)],
            Self::Farmers => [(50, -1), (300, -1), (100, 1), (100, 1), (100, 1), (350, 1)],
            Self::Entrepreneurs => [(350, -1), (100, 1), (150, 1), (150, -1), (50, 1), (200, 1)],
            Self::MiddleClass => [(50, 1), (300, 1), (150, 1), (100, 1), (250, 1), (150, 1)],
            Self::Clergy => [(0, 1), (100, 1), (100, 1), (300, 1), (100, -1), (400, 1)],
            Self::Military => [(100, 1), (100, 1), (0, 1), (100, 1), (100, -1), (600, 1)],
            Self::Intellectuals => [(50, 1), (100, 1), (0, 1), (150, 1), (600, 1), (100, -1)],
        }
    }
    /// Whether the group protests by strikes when organised.
    pub fn can_strike(self) -> bool {
        matches!(self, Self::Workers | Self::Farmers)
    }
    /// Base volatility (‰ swing of satisfaction per year).
    pub fn volatility(self) -> u16 {
        match self {
            Self::Workers => 40,
            Self::Farmers => 30,
            Self::Entrepreneurs => 25,
            Self::MiddleClass => 30,
            Self::Clergy => 15,
            Self::Military => 20,
            Self::Intellectuals => 60,
        }
    }
}

tagged_enum!(
    /// Kind of media outlet.
    MediaKind {
        /// Newspaper.
        Newspaper = 0,
        /// Radio.
        Radio = 1,
        /// Television.
        Television = 2,
    }
);

impl MediaKind {
    /// First year the kind may be founded in realism (game threshold).
    pub fn since(self) -> Year {
        match self {
            Self::Newspaper => 1605,
            Self::Radio => 1920,
            Self::Television => 1936,
        }
    }
}

tagged_enum!(
    /// Press freedom.
    PressFreedom {
        /// Free press.
        Free = 0,
        /// Restricted press: critical slant capped.
        Restricted = 1,
        /// Censorship: only friendly or neutral reporting; only state outlets
        /// may be founded.
        Censored = 2,
    }
);

impl PressFreedom {
    /// Trust in the media before scandals (‰).
    pub fn trust(self) -> u16 {
        match self {
            Self::Free => 800,
            Self::Restricted => 600,
            Self::Censored => 350,
        }
    }
    /// Lowest slant reporting may have.
    pub fn slant_floor(self) -> i16 {
        match self {
            Self::Free => -1000,
            Self::Restricted => -300,
            Self::Censored => 0,
        }
    }
    /// Change of the rights condition against a free press.
    pub fn rights(self) -> i32 {
        match self {
            Self::Free => 0,
            Self::Restricted => -120,
            Self::Censored => -300,
        }
    }
}

tagged_enum!(
    /// Kind of event.
    EventKind {
        /// Prices rise.
        PriceRise = 0,
        /// Recession: work and wages fall.
        Recession = 1,
        /// Wages rise.
        WageRise = 2,
        /// Social reform: welfare and rights improve.
        Reform = 3,
        /// Scandal: trust in the media and the government falls.
        Scandal = 4,
        /// Police violence: rights fall, workers and intellectuals radicalise.
        PoliceViolence = 5,
    }
);

impl EventKind {
    /// Changes of the conditions in issue order.
    pub fn effect(self) -> [i32; 6] {
        match self {
            Self::PriceRise => [0, -150, 0, 0, 0, 0],
            Self::Recession => [-80, 0, -200, 0, 0, 0],
            Self::WageRise => [120, -40, 0, 0, 0, 0],
            Self::Reform => [0, 0, 0, 120, 50, 0],
            Self::Scandal => [0, 0, 0, 0, 0, -30],
            Self::PoliceViolence => [0, 0, 0, 0, -120, 50],
        }
    }
}

tagged_enum!(
    /// Kind of protest.
    ProtestKind {
        /// Demonstrations, uprising, revolution.
        Demonstration = 0,
        /// Strike, general strike.
        Strike = 1,
    }
);

tagged_enum!(
    /// State of a demand.
    DemandState {
        /// Open.
        Open = 0,
        /// Granted.
        Granted = 1,
        /// Rejected.
        Rejected = 2,
    }
);

tagged_enum!(
    /// Kind of a note in the chronicle (the explanation of changes).
    NoteKind {
        /// Mode changed (subject: mode tag).
        Mode = 0,
        /// An event happened (subject: event tag).
        Event = 1,
        /// A condition was set by hand (issue, delta).
        Condition = 2,
        /// A protest started (subject: protest).
        ProtestStarted = 3,
        /// A protest escalated (subject: protest, delta: new level).
        Escalated = 4,
        /// A protest calmed down (subject: protest, delta: new level).
        Calmed = 5,
        /// A protest ended (subject: protest).
        ProtestEnded = 6,
        /// A group raised a demand (subject: demand).
        DemandRaised = 7,
        /// A demand was granted (subject: demand).
        Granted = 8,
        /// A demand was rejected (subject: demand).
        Rejected = 9,
        /// Dialogue with a protest (subject: protest).
        Dialogue = 10,
        /// A protest was repressed (subject: protest).
        Repression = 11,
        /// Press freedom changed (subject: freedom tag).
        Freedom = 12,
        /// An outlet was founded (subject: outlet).
        OutletFounded = 13,
        /// An outlet was closed (subject: outlet).
        OutletClosed = 14,
        /// A political crisis started.
        CrisisStarted = 15,
        /// The political crisis ended.
        CrisisEnded = 16,
    }
);

/// A region with its inhabitants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Id.
    pub id: RegionId,
    /// Name.
    pub name: String,
    /// Inhabitants.
    pub people: u64,
}

/// Why satisfaction moved in the last simulated year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Explain {
    /// Year of the step.
    pub year: Year,
    /// Satisfaction before (‰).
    pub before: u16,
    /// Target from the opinion vector (‰).
    pub target: u16,
    /// Media effect (‰ points).
    pub media: i16,
    /// Seeded swing (‰ points).
    pub swing: i16,
    /// Satisfaction after (‰).
    pub after: u16,
}

/// An interest group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Id.
    pub id: GroupId,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: GroupKind,
    /// Share of the people (‰).
    pub size: u16,
    /// Organisation, e.g. union density (‰).
    pub organisation: u16,
    /// Satisfaction (‰).
    pub satisfaction: u16,
    /// Radicalism (‰).
    pub radicalism: u16,
    /// Volatility (‰ swing per year).
    pub volatility: u16,
    /// Last step of satisfaction.
    pub explain: Explain,
}

/// A media outlet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outlet {
    /// Id.
    pub id: OutletId,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: MediaKind,
    /// Reach (‰ of the people).
    pub reach: u16,
    /// Slant: -1000 critical .. 1000 friendly to the government.
    pub slant: i16,
    /// Owned by the state.
    pub state_owned: bool,
    /// Year founded.
    pub since: Year,
}

/// A demand of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demand {
    /// Id.
    pub id: DemandId,
    /// Group.
    pub group: GroupId,
    /// Issue.
    pub issue: Issue,
    /// Year raised.
    pub since: Year,
    /// State.
    pub state: DemandState,
    /// Year decided (0 while open).
    pub decided: Year,
}

/// A protest or strike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Protest {
    /// Id.
    pub id: ProtestId,
    /// Group.
    pub group: GroupId,
    /// Region.
    pub region: RegionId,
    /// Kind.
    pub kind: ProtestKind,
    /// Main issue (the cause).
    pub issue: Issue,
    /// Level 1..=4; 0 once ended.
    pub level: u8,
    /// Highest level reached.
    pub peak: u8,
    /// Participants at level 1.
    pub base: u64,
    /// Year started.
    pub started: Year,
    /// Year ended (0 while active).
    pub ended: Year,
    /// Group satisfaction at the start (‰): the modelled cause.
    pub cause_satisfaction: u16,
    /// Group pressure at the start (‰).
    pub cause_pressure: u16,
    /// Dialogue opened this year.
    pub dialogue: bool,
    /// Repressed this year.
    pub repressed: bool,
    /// Strike days so far.
    pub strike_days: u64,
    /// Created by hand (sandbox).
    pub manual: bool,
}

impl Protest {
    /// Whether the protest is active.
    pub fn active(&self) -> bool {
        self.ended == 0 && self.level > 0
    }
    /// Participants at the current level.
    pub fn people(&self) -> u64 {
        self.base.saturating_mul(u64::from(self.level))
    }
}

/// A yearly record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Year.
    pub year: Year,
    /// Satisfaction (‰).
    pub satisfaction: u16,
    /// Legitimacy (‰).
    pub legitimacy: u16,
    /// Trust in the media (‰).
    pub trust: u16,
    /// Calm (‰).
    pub calm: u16,
    /// Active protests.
    pub protests: u32,
    /// Strike days of the year.
    pub strike_days: u64,
}

/// A note of the chronicle: what changed and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// Year.
    pub year: Year,
    /// Kind.
    pub kind: NoteKind,
    /// Subject id (protest, demand, outlet, group) or tag.
    pub subject: u32,
    /// Group concerned (0 if none).
    pub group: u32,
    /// Issue tag (255 if none).
    pub issue: u8,
    /// Change or new level.
    pub delta: i32,
    /// Reason (sandbox overrides), else empty.
    pub reason: String,
}

/// National indicators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indicators {
    /// Satisfaction weighted by group size (‰).
    pub satisfaction: u16,
    /// Legitimacy (‰).
    pub legitimacy: u16,
    /// Trust in the media (‰).
    pub trust: u16,
    /// Calm: 1000 minus unrest (‰).
    pub calm: u16,
    /// Union density: organisation of the groups that may strike (‰).
    pub unions: u16,
    /// Influence of the entrepreneurs: share of size times organisation (‰).
    pub business: u16,
    /// Strike risk: highest pressure of a group that may strike (‰).
    pub strike_risk: u16,
    /// Active protests.
    pub protests: u32,
    /// Political crisis.
    pub crisis: bool,
}

/// Whole state of the opinion domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpinionState {
    /// Current year.
    pub year: Year,
    /// Rule set.
    pub mode: Mode,
    /// Regions.
    pub regions: BTreeMap<RegionId, Region>,
    /// Interest groups.
    pub groups: BTreeMap<GroupId, Group>,
    /// Media outlets.
    pub outlets: BTreeMap<OutletId, Outlet>,
    /// Demands.
    pub demands: BTreeMap<DemandId, Demand>,
    /// Protests.
    pub protests: BTreeMap<ProtestId, Protest>,
    /// Conditions per issue (‰), in tag order.
    pub conditions: Vec<u16>,
    /// Press freedom.
    pub freedom: PressFreedom,
    /// Trust lost to scandals (‰), recovering 50 a year.
    pub scandal: u16,
    /// Legitimacy lost to repression (‰), recovering 50 a year.
    pub repression: u16,
    /// Legitimacy (‰).
    pub legitimacy: u16,
    /// Political crisis.
    pub crisis: bool,
    /// Strike days of the last year.
    pub strike_days: u64,
    /// Yearly records, oldest first.
    pub history: Vec<Record>,
    /// Chronicle, oldest first.
    pub notes: Vec<Note>,
    /// Next region id.
    pub next_region: u32,
    /// Next group id.
    pub next_group: u32,
    /// Next outlet id.
    pub next_outlet: u32,
    /// Next demand id.
    pub next_demand: u32,
    /// Next protest id.
    pub next_protest: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpinionCommand {
    /// Switch realism or sandbox (logged).
    SetMode {
        /// New mode.
        mode: Mode,
    },
    /// Add a region.
    AddRegion {
        /// Unique name.
        name: String,
        /// Inhabitants.
        people: u64,
    },
    /// Add an interest group; its satisfaction starts at its target.
    AddGroup {
        /// Unique name.
        name: String,
        /// Kind.
        kind: GroupKind,
        /// Share of the people (‰); all groups together at most 1000.
        size: u16,
        /// Organisation (‰).
        organisation: u16,
    },
    /// Found a media outlet.
    FoundOutlet {
        /// Unique name.
        name: String,
        /// Kind.
        kind: MediaKind,
        /// Reach (‰).
        reach: u16,
        /// Slant -1000..=1000.
        slant: i16,
        /// Owned by the state.
        state_owned: bool,
    },
    /// Close a media outlet.
    CloseOutlet {
        /// Outlet.
        outlet: OutletId,
    },
    /// Change press freedom.
    SetPressFreedom {
        /// New freedom.
        freedom: PressFreedom,
    },
    /// Grant an open demand.
    GrantDemand {
        /// Demand.
        demand: DemandId,
    },
    /// Reject an open demand.
    RejectDemand {
        /// Demand.
        demand: DemandId,
    },
    /// Open a dialogue with an active protest.
    OpenDialogue {
        /// Protest.
        protest: ProtestId,
    },
    /// Repress an active protest.
    Repress {
        /// Protest.
        protest: ProtestId,
    },
    /// Sandbox: an event happens now.
    TriggerEvent {
        /// Event.
        kind: EventKind,
    },
    /// Sandbox: set a condition.
    SetCondition {
        /// Issue.
        issue: Issue,
        /// Value (‰).
        value: u16,
        /// Reason (logged).
        reason: String,
    },
    /// Sandbox: start a protest.
    StartProtest {
        /// Group.
        group: GroupId,
        /// Region.
        region: RegionId,
        /// Kind.
        kind: ProtestKind,
    },
    /// Simulate one year with a seed.
    AdvanceYear {
        /// Seed of the year.
        seed: u64,
    },
    /// Move to a later year without simulating the years between.
    SyncYear {
        /// The later year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpinionEvent {
    /// Mode changed.
    ModeChanged {
        /// New mode.
        mode: Mode,
    },
    /// Regions, groups or outlets changed.
    StructureChanged,
    /// Conditions changed.
    ConditionsChanged,
    /// A demand was raised or decided.
    DemandChanged {
        /// Demand.
        demand: DemandId,
    },
    /// A protest started, changed level or ended.
    ProtestChanged {
        /// Protest.
        protest: ProtestId,
        /// New level (0: ended).
        level: u8,
    },
    /// The crisis started or ended.
    CrisisChanged {
        /// Crisis now.
        crisis: bool,
    },
    /// A year was simulated.
    YearSimulated {
        /// The new year.
        year: Year,
    },
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpinionQuery {
    /// National indicators.
    Indicators,
    /// Opinion vector of a group (view of every issue, ‰).
    Opinion {
        /// Group.
        group: GroupId,
    },
    /// Invariants.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpinionAnswer {
    /// Indicators.
    Indicators(Indicators),
    /// Opinion vector; empty for an unknown group.
    Opinion(Vec<u16>),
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

fn clamp_pm(x: i32) -> u16 {
    x.clamp(0, 1000) as u16
}

/// View of a condition by a group that sees it with `view` (+1 or -1).
pub fn perceived(condition: u16, view: i8) -> u16 {
    if view >= 0 {
        condition
    } else {
        1000 - condition.min(1000)
    }
}

/// Pressure (‰) of a group: discontent times the mean of organisation and
/// radicalism.
pub fn pressure(satisfaction: u16, organisation: u16, radicalism: u16) -> u16 {
    let discontent = 1000 - u32::from(satisfaction.min(1000));
    let push = (u32::from(organisation) + u32::from(radicalism)) / 2;
    (discontent * push / 1000) as u16
}

impl OpinionState {
    /// Empty state in `year`, realism, free press, neutral conditions.
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            regions: BTreeMap::new(),
            groups: BTreeMap::new(),
            outlets: BTreeMap::new(),
            demands: BTreeMap::new(),
            protests: BTreeMap::new(),
            conditions: vec![NEUTRAL as u16; Issue::ALL.len()],
            freedom: PressFreedom::Free,
            scandal: 0,
            repression: 0,
            legitimacy: 500,
            crisis: false,
            strike_days: 0,
            history: Vec::new(),
            notes: Vec::new(),
            next_region: 1,
            next_group: 1,
            next_outlet: 1,
            next_demand: 1,
            next_protest: 1,
        }
    }

    /// Condition of an issue.
    pub fn condition(&self, issue: Issue) -> u16 {
        self.conditions
            .get(issue as usize)
            .copied()
            .unwrap_or(NEUTRAL as u16)
    }

    /// Inhabitants.
    pub fn people(&self) -> u64 {
        self.regions.values().map(|r| r.people).sum()
    }

    /// Members of a group.
    pub fn members(&self, g: &Group) -> u64 {
        self.people() * u64::from(g.size) / 1000
    }

    /// Opinion vector of a group kind: its view of every issue (‰).
    pub fn opinion(&self, kind: GroupKind) -> Vec<u16> {
        kind.stance()
            .iter()
            .zip(Issue::ALL)
            .map(|((_, view), issue)| perceived(self.condition(*issue), *view))
            .collect()
    }

    /// Target satisfaction of a group kind from its opinion vector.
    pub fn target(&self, kind: GroupKind) -> u16 {
        let stance = kind.stance();
        let opinion = self.opinion(kind);
        let total: u32 = stance.iter().map(|(w, _)| u32::from(*w)).sum();
        if total == 0 {
            return NEUTRAL as u16;
        }
        let sum: u32 = stance
            .iter()
            .zip(&opinion)
            .map(|((w, _), o)| u32::from(*w) * u32::from(*o))
            .sum();
        (sum / total) as u16
    }

    /// Trust in the media (‰).
    pub fn trust(&self) -> u16 {
        self.freedom.trust().saturating_sub(self.scandal)
    }

    /// Effective slant of an outlet under the press freedom.
    pub fn slant(&self, o: &Outlet) -> i16 {
        o.slant.max(self.freedom.slant_floor())
    }

    /// Media effect on satisfaction (‰ points, ±100 at most).
    pub fn media_effect(&self) -> i16 {
        let raw: i64 = self
            .outlets
            .values()
            .map(|o| i64::from(o.reach) * i64::from(self.slant(o)) / 1000)
            .sum();
        (raw * i64::from(self.trust()) / 1000 / 4).clamp(-100, 100) as i16
    }

    /// Worst issue of a group (largest weighted discontent) and its view.
    pub fn worst(&self, kind: GroupKind) -> (Issue, u16) {
        let stance = kind.stance();
        let opinion = self.opinion(kind);
        let mut best = (Issue::Wages, 1000u16, 0u32);
        for (i, issue) in Issue::ALL.iter().enumerate() {
            let score = u32::from(stance[i].0) * (1000 - u32::from(opinion[i]));
            if score > best.2 {
                best = (*issue, opinion[i], score);
            }
        }
        (best.0, best.1)
    }

    /// Pressure of a group (‰).
    pub fn group_pressure(g: &Group) -> u16 {
        pressure(g.satisfaction, g.organisation, g.radicalism)
    }

    /// Satisfaction weighted by group size (‰).
    pub fn satisfaction(&self) -> u16 {
        let total: u64 = self.groups.values().map(|g| u64::from(g.size)).sum();
        if total == 0 {
            return NEUTRAL as u16;
        }
        let sum: u64 = self
            .groups
            .values()
            .map(|g| u64::from(g.size) * u64::from(g.satisfaction))
            .sum();
        (sum / total) as u16
    }

    /// Unrest (‰): participants of active protests times their level against
    /// the people.
    pub fn unrest(&self) -> u16 {
        let people = self.people();
        if people == 0 {
            return 0;
        }
        let weight: u128 = self
            .protests
            .values()
            .filter(|p| p.active())
            .map(|p| u128::from(p.people()) * u128::from(p.level))
            .sum();
        (weight * 10_000 / u128::from(people)).min(1000) as u16
    }

    /// Legitimacy (‰) from satisfaction, trust and calm minus repression.
    pub fn compute_legitimacy(&self) -> u16 {
        let calm = 1000 - i32::from(self.unrest());
        let base =
            (i32::from(self.satisfaction()) * 5 + i32::from(self.trust()) * 2 + calm * 3) / 10;
        clamp_pm(base - i32::from(self.repression) - if self.crisis { 100 } else { 0 })
    }

    /// Whether a group may organise in unions and strike now: always in the
    /// sandbox, in realism only from [`UNIONS_SINCE`].
    pub fn may_strike(&self, kind: GroupKind) -> bool {
        kind.can_strike() && (self.mode == Mode::Sandbox || self.year >= UNIONS_SINCE)
    }

    /// Indicators.
    pub fn indicators(&self) -> Indicators {
        let strikers: Vec<&Group> = self
            .groups
            .values()
            .filter(|g| self.may_strike(g.kind))
            .collect();
        let striker_size: u64 = strikers.iter().map(|g| u64::from(g.size)).sum();
        let unions = strikers
            .iter()
            .map(|g| u64::from(g.size) * u64::from(g.organisation))
            .sum::<u64>()
            .checked_div(striker_size)
            .unwrap_or(0) as u16;
        let influence: u64 = self
            .groups
            .values()
            .map(|g| u64::from(g.size) * u64::from(g.organisation))
            .sum();
        let business = (self
            .groups
            .values()
            .filter(|g| g.kind == GroupKind::Entrepreneurs)
            .map(|g| u64::from(g.size) * u64::from(g.organisation))
            .sum::<u64>()
            * 1000)
            .checked_div(influence)
            .unwrap_or(0) as u16;
        Indicators {
            satisfaction: self.satisfaction(),
            legitimacy: self.legitimacy,
            trust: self.trust(),
            calm: 1000 - self.unrest(),
            unions,
            business,
            strike_risk: strikers
                .iter()
                .map(|g| Self::group_pressure(g))
                .max()
                .unwrap_or(0),
            protests: self.protests.values().filter(|p| p.active()).count() as u32,
            crisis: self.crisis,
        }
    }

    fn sandbox(&self) -> Result<(), CommandError> {
        if self.mode != Mode::Sandbox {
            return Err(conflict("only in sandbox"));
        }
        Ok(())
    }

    fn active_protest(&self, id: ProtestId) -> Result<&Protest, CommandError> {
        let p = self
            .protests
            .get(&id)
            .ok_or_else(|| unknown("unknown protest"))?;
        if !p.active() {
            return Err(conflict("protest has ended"));
        }
        Ok(p)
    }

    fn open_demand(&self, id: DemandId) -> Result<&Demand, CommandError> {
        let d = self
            .demands
            .get(&id)
            .ok_or_else(|| unknown("unknown demand"))?;
        if d.state != DemandState::Open {
            return Err(conflict("demand already decided"));
        }
        Ok(d)
    }

    /// Validate a command against the state.
    pub fn validate(&self, c: &OpinionCommand) -> Result<(), CommandError> {
        match c {
            OpinionCommand::SetMode { mode } => {
                if *mode == self.mode {
                    return Err(conflict("mode already set"));
                }
            }
            OpinionCommand::AddRegion { name, people } => {
                check_text(name)?;
                if *people == 0 || *people > MAX_PEOPLE {
                    return Err(invalid("people out of range"));
                }
                if self.regions.len() >= MAX_ENTITIES {
                    return Err(conflict("too many regions"));
                }
                if self.regions.values().any(|r| r.name == *name) {
                    return Err(conflict("region name taken"));
                }
            }
            OpinionCommand::AddGroup {
                name,
                size,
                organisation,
                ..
            } => {
                check_text(name)?;
                if *size == 0 || *size > 1000 || *organisation > 1000 {
                    return Err(invalid("size or organisation out of range"));
                }
                if self.groups.len() >= MAX_ENTITIES {
                    return Err(conflict("too many groups"));
                }
                if self.groups.values().any(|g| g.name == *name) {
                    return Err(conflict("group name taken"));
                }
                let total: u32 = self.groups.values().map(|g| u32::from(g.size)).sum();
                if total + u32::from(*size) > 1000 {
                    return Err(conflict("groups exceed the people"));
                }
            }
            OpinionCommand::FoundOutlet {
                name,
                kind,
                reach,
                slant,
                state_owned,
            } => {
                check_text(name)?;
                if *reach == 0 || *reach > 1000 || !(-1000..=1000).contains(slant) {
                    return Err(invalid("reach or slant out of range"));
                }
                if self.outlets.len() >= MAX_ENTITIES {
                    return Err(conflict("too many outlets"));
                }
                if self.outlets.values().any(|o| o.name == *name) {
                    return Err(conflict("outlet name taken"));
                }
                if self.mode == Mode::Realism && self.year < kind.since() {
                    return Err(conflict("media kind not yet invented in this epoch"));
                }
                if self.freedom == PressFreedom::Censored && !*state_owned {
                    return Err(conflict("censorship: only state outlets"));
                }
            }
            OpinionCommand::CloseOutlet { outlet } => {
                if !self.outlets.contains_key(outlet) {
                    return Err(unknown("unknown outlet"));
                }
            }
            OpinionCommand::SetPressFreedom { freedom } => {
                if *freedom == self.freedom {
                    return Err(conflict("press freedom already set"));
                }
            }
            OpinionCommand::GrantDemand { demand } | OpinionCommand::RejectDemand { demand } => {
                self.open_demand(*demand)?;
            }
            OpinionCommand::OpenDialogue { protest } => {
                if self.active_protest(*protest)?.dialogue {
                    return Err(conflict("dialogue already open this year"));
                }
            }
            OpinionCommand::Repress { protest } => {
                if self.active_protest(*protest)?.repressed {
                    return Err(conflict("already repressed this year"));
                }
            }
            OpinionCommand::TriggerEvent { .. } => self.sandbox()?,
            OpinionCommand::SetCondition { value, reason, .. } => {
                self.sandbox()?;
                check_text(reason)?;
                if *value > 1000 {
                    return Err(invalid("condition out of range"));
                }
            }
            OpinionCommand::StartProtest {
                group,
                region,
                kind,
            } => {
                self.sandbox()?;
                let g = self
                    .groups
                    .get(group)
                    .ok_or_else(|| unknown("unknown group"))?;
                if !self.regions.contains_key(region) {
                    return Err(unknown("unknown region"));
                }
                if *kind == ProtestKind::Strike && !g.kind.can_strike() {
                    return Err(conflict("group cannot strike"));
                }
                if self
                    .protests
                    .values()
                    .any(|p| p.active() && p.group == *group)
                {
                    return Err(conflict("group already protests"));
                }
                if self.protests.len() >= MAX_ENTITIES {
                    return Err(conflict("too many protests"));
                }
            }
            OpinionCommand::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last year reached"));
                }
            }
            OpinionCommand::SyncYear { year } => {
                if *year <= self.year || !YEAR_RANGE.contains(year) {
                    return Err(invalid("year must be later and in range"));
                }
            }
        }
        Ok(())
    }

    fn note(&mut self, kind: NoteKind, subject: u32, group: u32, issue: u8, delta: i32) {
        self.note_reason(kind, subject, group, issue, delta, String::new());
    }

    fn note_reason(
        &mut self,
        kind: NoteKind,
        subject: u32,
        group: u32,
        issue: u8,
        delta: i32,
        reason: String,
    ) {
        self.notes.push(Note {
            year: self.year,
            kind,
            subject,
            group,
            issue,
            delta,
            reason,
        });
        if self.notes.len() > MAX_NOTES {
            let drop = self.notes.len() - MAX_NOTES;
            self.notes.drain(..drop);
        }
    }

    fn shift(&mut self, issue: Issue, delta: i32) {
        let i = issue as usize;
        self.conditions[i] = clamp_pm(i32::from(self.conditions[i]) + delta);
    }

    fn event(&mut self, kind: EventKind) {
        for (issue, d) in Issue::ALL.iter().zip(kind.effect()) {
            if d != 0 {
                self.shift(*issue, d);
            }
        }
        match kind {
            EventKind::Scandal => self.scandal = (self.scandal + 150).min(1000),
            EventKind::PoliceViolence => {
                for g in self.groups.values_mut() {
                    if matches!(g.kind, GroupKind::Workers | GroupKind::Intellectuals) {
                        g.radicalism = (g.radicalism + 80).min(1000);
                    }
                }
            }
            _ => {}
        }
        self.note(NoteKind::Event, u32::from(kind.tag()), 0, 255, 0);
    }

    fn start_protest(
        &mut self,
        group: GroupId,
        region: RegionId,
        kind: ProtestKind,
        issue: Issue,
        manual: bool,
    ) -> ProtestId {
        let g = self.groups[&group].clone();
        let r_people = self.regions[&region].people;
        let p = Self::group_pressure(&g).max(50);
        let base = (r_people * u64::from(g.size) / 1000 * u64::from(p) / 1000 / 2).max(1);
        let id = ProtestId(self.next_protest);
        self.next_protest += 1;
        self.protests.insert(
            id,
            Protest {
                id,
                group,
                region,
                kind,
                issue,
                level: 1,
                peak: 1,
                base,
                started: self.year,
                ended: 0,
                cause_satisfaction: g.satisfaction,
                cause_pressure: Self::group_pressure(&g),
                dialogue: false,
                repressed: false,
                strike_days: 0,
                manual,
            },
        );
        self.note(
            NoteKind::ProtestStarted,
            id.0,
            group.0,
            issue.tag(),
            i32::from(kind.tag()),
        );
        id
    }

    fn set_level(&mut self, id: ProtestId, level: u8, ev: &mut Vec<OpinionEvent>) {
        let (old, group, issue) = {
            let p = &self.protests[&id];
            (p.level, p.group, p.issue)
        };
        if level == old {
            return;
        }
        let year = self.year;
        let p = self.protests.get_mut(&id).expect("protest");
        p.level = level;
        p.peak = p.peak.max(level);
        if level == 0 {
            p.ended = year;
        }
        let kind = if level == 0 {
            NoteKind::ProtestEnded
        } else if level > old {
            NoteKind::Escalated
        } else {
            NoteKind::Calmed
        };
        self.note(kind, id.0, group.0, issue.tag(), i32::from(level));
        ev.push(OpinionEvent::ProtestChanged { protest: id, level });
    }

    fn refresh(&mut self, ev: &mut Vec<OpinionEvent>) {
        self.legitimacy = self.compute_legitimacy();
        let revolution = self
            .protests
            .values()
            .any(|p| p.active() && p.level >= MAX_LEVEL);
        let severe = self.protests.values().any(|p| p.active() && p.level >= 3);
        if !self.crisis && (revolution || self.legitimacy < CRISIS_BELOW) {
            self.crisis = true;
            self.note(
                NoteKind::CrisisStarted,
                0,
                0,
                255,
                i32::from(self.legitimacy),
            );
            ev.push(OpinionEvent::CrisisChanged { crisis: true });
            self.legitimacy = self.compute_legitimacy();
        } else if self.crisis && !severe && self.legitimacy + 100 >= CRISIS_ENDS {
            // The legitimacy above carries the crisis malus of 100.
            self.crisis = false;
            self.legitimacy = self.compute_legitimacy();
            self.note(NoteKind::CrisisEnded, 0, 0, 255, i32::from(self.legitimacy));
            ev.push(OpinionEvent::CrisisChanged { crisis: false });
        }
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &OpinionCommand) -> Vec<OpinionEvent> {
        let mut ev = Vec::new();
        match c {
            OpinionCommand::SetMode { mode } => {
                self.mode = *mode;
                self.note(NoteKind::Mode, u32::from(mode.tag()), 0, 255, 0);
                ev.push(OpinionEvent::ModeChanged { mode: *mode });
            }
            OpinionCommand::AddRegion { name, people } => {
                let id = RegionId(self.next_region);
                self.next_region += 1;
                self.regions.insert(
                    id,
                    Region {
                        id,
                        name: name.clone(),
                        people: *people,
                    },
                );
                ev.push(OpinionEvent::StructureChanged);
            }
            OpinionCommand::AddGroup {
                name,
                kind,
                size,
                organisation,
            } => {
                let id = GroupId(self.next_group);
                self.next_group += 1;
                let target = self.target(*kind);
                let satisfaction = clamp_pm(i32::from(target) + i32::from(self.media_effect()));
                self.groups.insert(
                    id,
                    Group {
                        id,
                        name: name.clone(),
                        kind: *kind,
                        size: *size,
                        organisation: *organisation,
                        satisfaction,
                        radicalism: 100,
                        volatility: kind.volatility(),
                        explain: Explain {
                            year: self.year,
                            before: satisfaction,
                            target,
                            media: self.media_effect(),
                            swing: 0,
                            after: satisfaction,
                        },
                    },
                );
                ev.push(OpinionEvent::StructureChanged);
            }
            OpinionCommand::FoundOutlet {
                name,
                kind,
                reach,
                slant,
                state_owned,
            } => {
                let id = OutletId(self.next_outlet);
                self.next_outlet += 1;
                self.outlets.insert(
                    id,
                    Outlet {
                        id,
                        name: name.clone(),
                        kind: *kind,
                        reach: *reach,
                        slant: *slant,
                        state_owned: *state_owned,
                        since: self.year,
                    },
                );
                self.note(NoteKind::OutletFounded, id.0, 0, 255, i32::from(*slant));
                ev.push(OpinionEvent::StructureChanged);
            }
            OpinionCommand::CloseOutlet { outlet } => {
                let o = self.outlets.remove(outlet).expect("validated outlet");
                // Closing an outlet that is not the state's is a loss of freedom.
                if !o.state_owned {
                    self.shift(Issue::Rights, -i32::from(o.reach) / 10);
                    ev.push(OpinionEvent::ConditionsChanged);
                }
                self.note(
                    NoteKind::OutletClosed,
                    outlet.0,
                    0,
                    Issue::Rights.tag(),
                    if o.state_owned {
                        0
                    } else {
                        -i32::from(o.reach) / 10
                    },
                );
                ev.push(OpinionEvent::StructureChanged);
            }
            OpinionCommand::SetPressFreedom { freedom } => {
                let delta = freedom.rights() - self.freedom.rights();
                self.freedom = *freedom;
                self.shift(Issue::Rights, delta);
                self.note(
                    NoteKind::Freedom,
                    u32::from(freedom.tag()),
                    0,
                    Issue::Rights.tag(),
                    delta,
                );
                ev.push(OpinionEvent::ConditionsChanged);
            }
            OpinionCommand::GrantDemand { demand } => {
                let (group, issue) = {
                    let d = &self.demands[demand];
                    (d.group, d.issue)
                };
                let kind = self.groups[&group].kind;
                let view = kind.stance()[issue as usize].1;
                let delta = CONCESSION * i32::from(view);
                self.shift(issue, delta);
                let year = self.year;
                let d = self.demands.get_mut(demand).expect("demand");
                d.state = DemandState::Granted;
                d.decided = year;
                let g = self.groups.get_mut(&group).expect("group");
                g.satisfaction = clamp_pm(i32::from(g.satisfaction) + 60);
                g.radicalism = g.radicalism.saturating_sub(60);
                self.note(NoteKind::Granted, demand.0, group.0, issue.tag(), delta);
                let calm: Vec<(ProtestId, u8)> = self
                    .protests
                    .values()
                    .filter(|p| p.active() && p.group == group && p.issue == issue)
                    .map(|p| (p.id, p.level - 1))
                    .collect();
                for (id, level) in calm {
                    self.set_level(id, level, &mut ev);
                }
                ev.push(OpinionEvent::DemandChanged { demand: *demand });
                ev.push(OpinionEvent::ConditionsChanged);
            }
            OpinionCommand::RejectDemand { demand } => {
                let year = self.year;
                let d = self.demands.get_mut(demand).expect("demand");
                d.state = DemandState::Rejected;
                d.decided = year;
                let (group, issue) = (d.group, d.issue);
                let g = self.groups.get_mut(&group).expect("group");
                g.satisfaction = clamp_pm(i32::from(g.satisfaction) - 30);
                g.radicalism = (g.radicalism + 100).min(1000);
                self.note(NoteKind::Rejected, demand.0, group.0, issue.tag(), 100);
                ev.push(OpinionEvent::DemandChanged { demand: *demand });
            }
            OpinionCommand::OpenDialogue { protest } => {
                let p = self.protests.get_mut(protest).expect("protest");
                p.dialogue = true;
                let (group, issue) = (p.group, p.issue);
                let g = self.groups.get_mut(&group).expect("group");
                g.radicalism = g.radicalism.saturating_sub(80);
                self.note(NoteKind::Dialogue, protest.0, group.0, issue.tag(), -80);
                ev.push(OpinionEvent::ProtestChanged {
                    protest: *protest,
                    level: self.protests[protest].level,
                });
            }
            OpinionCommand::Repress { protest } => {
                let p = self.protests.get_mut(protest).expect("protest");
                p.repressed = true;
                let (group, issue, level) = (p.group, p.issue, p.level);
                let g = self.groups.get_mut(&group).expect("group");
                g.radicalism = (g.radicalism + 150).min(1000);
                self.shift(Issue::Rights, -50);
                self.repression = (self.repression + 100).min(1000);
                self.note(NoteKind::Repression, protest.0, group.0, issue.tag(), 150);
                self.set_level(*protest, level - 1, &mut ev);
                ev.push(OpinionEvent::ConditionsChanged);
            }
            OpinionCommand::TriggerEvent { kind } => {
                self.event(*kind);
                ev.push(OpinionEvent::ConditionsChanged);
            }
            OpinionCommand::SetCondition {
                issue,
                value,
                reason,
            } => {
                let delta = i32::from(*value) - i32::from(self.condition(*issue));
                self.conditions[*issue as usize] = *value;
                self.note_reason(
                    NoteKind::Condition,
                    0,
                    0,
                    issue.tag(),
                    delta,
                    reason.clone(),
                );
                ev.push(OpinionEvent::ConditionsChanged);
            }
            OpinionCommand::StartProtest {
                group,
                region,
                kind,
            } => {
                let issue = self.worst(self.groups[group].kind).0;
                let id = self.start_protest(*group, *region, *kind, issue, true);
                ev.push(OpinionEvent::ProtestChanged {
                    protest: id,
                    level: 1,
                });
            }
            OpinionCommand::AdvanceYear { seed } => self.simulate(*seed, &mut ev),
            OpinionCommand::SyncYear { year } => {
                self.year = *year;
                ev.push(OpinionEvent::YearSimulated { year: *year });
            }
        }
        self.refresh(&mut ev);
        ev
    }

    fn simulate(&mut self, seed: u64, ev: &mut Vec<OpinionEvent>) {
        self.year += 1;
        let rng = DetRng::from_seed(seed);
        // Events by chance in realism.
        if self.mode == Mode::Realism {
            let mut r = rng.fork(1);
            if r.below(1000) < 250 {
                let kind = EventKind::ALL[r.below(EventKind::ALL.len() as u64) as usize];
                self.event(kind);
            }
        }
        // Conditions recover toward the middle.
        for c in &mut self.conditions {
            let v = i32::from(*c);
            *c = clamp_pm(v + (NEUTRAL - v) / RECOVERY);
        }
        // Satisfaction: half way to the target, plus media, plus a swing.
        let media = self.media_effect();
        let year = self.year;
        let ids: Vec<GroupId> = self.groups.keys().copied().collect();
        for id in &ids {
            let mut r = rng.fork(100 + u64::from(id.0));
            let kind = self.groups[id].kind;
            let strikes = self.may_strike(kind);
            let target = self.target(kind);
            let g = self.groups.get_mut(id).expect("group");
            let v = i32::from(g.volatility);
            let swing = r.below(2 * v as u64 + 1) as i32 - v;
            let before = i32::from(g.satisfaction);
            let goal = i32::from(target) + i32::from(media);
            let after = clamp_pm(before + (goal - before) / 2 + swing);
            g.explain = Explain {
                year,
                before: g.satisfaction,
                target,
                media,
                swing: swing as i16,
                after,
            };
            g.satisfaction = after;
            // Radicalism and organisation follow discontent.
            if after < 400 {
                g.radicalism = (g.radicalism + 40 + (400 - after) / 10).min(1000);
            } else if after > 600 {
                g.radicalism = g.radicalism.saturating_sub(60);
            }
            if strikes {
                if after < 450 {
                    g.organisation = (g.organisation + 5).min(1000);
                } else if after > 650 {
                    g.organisation = g.organisation.saturating_sub(5);
                }
            }
        }
        // Active protests escalate or calm down.
        let active: Vec<ProtestId> = self
            .protests
            .values()
            .filter(|p| p.active())
            .map(|p| p.id)
            .collect();
        let mut strike_days = 0u64;
        for id in active {
            let mut r = rng.fork(10_000 + u64::from(id.0));
            let (group, level, dialogue, repressed) = {
                let p = &self.protests[&id];
                (p.group, p.level, p.dialogue, p.repressed)
            };
            let g = &self.groups[&group];
            let push = i32::from(Self::group_pressure(g));
            let sat = i32::from(g.satisfaction);
            let up = (push * 2 - 150 + if repressed { 150 } else { 0 }).clamp(0, 600);
            let down = ((sat - 350) * 2
                + if dialogue { 400 } else { 0 }
                + if repressed { 200 } else { 0 })
            .clamp(0, 1000 - up);
            let roll = r.below(1000) as i32;
            let next = if roll < down {
                level - 1
            } else if roll < down + up {
                (level + 1).min(MAX_LEVEL)
            } else {
                level
            };
            self.set_level(id, next, ev);
            let p = self.protests.get_mut(&id).expect("protest");
            p.dialogue = false;
            p.repressed = false;
            if p.active() && p.kind == ProtestKind::Strike {
                let days = p.people().saturating_mul(u64::from(p.level) * STRIKE_DAYS);
                p.strike_days = p.strike_days.saturating_add(days);
                strike_days = strike_days.saturating_add(days);
            }
        }
        self.strike_days = strike_days;
        // Demands and new protests from modelled causes.
        let total_people = self.people();
        for id in &ids {
            let mut r = rng.fork(1_000_000 + u64::from(id.0));
            let g = self.groups[id].clone();
            let (issue, view) = self.worst(g.kind);
            let open = self
                .demands
                .values()
                .filter(|d| d.group == *id && d.state == DemandState::Open)
                .count();
            let exists = self
                .demands
                .values()
                .any(|d| d.group == *id && d.issue == issue && d.state == DemandState::Open);
            if view < DEMAND_BELOW
                && !exists
                && open < MAX_OPEN_DEMANDS
                && self.demands.len() < MAX_ENTITIES
            {
                let did = DemandId(self.next_demand);
                self.next_demand += 1;
                self.demands.insert(
                    did,
                    Demand {
                        id: did,
                        group: *id,
                        issue,
                        since: year,
                        state: DemandState::Open,
                        decided: 0,
                    },
                );
                self.note(
                    NoteKind::DemandRaised,
                    did.0,
                    id.0,
                    issue.tag(),
                    i32::from(view),
                );
                ev.push(OpinionEvent::DemandChanged { demand: did });
            }
            let push = Self::group_pressure(&g);
            let busy = self.protests.values().any(|p| p.active() && p.group == *id);
            if push >= PROTEST_FROM
                && !busy
                && total_people > 0
                && self.protests.len() < MAX_ENTITIES
                && r.below(1000) < u64::from((push - PROTEST_FROM) * 2)
            {
                let mut at = r.below(total_people);
                let mut region = *self.regions.keys().next().expect("people imply regions");
                for reg in self.regions.values() {
                    if at < reg.people {
                        region = reg.id;
                        break;
                    }
                    at -= reg.people;
                }
                let kind = if self.may_strike(g.kind) && g.organisation >= 150 {
                    ProtestKind::Strike
                } else {
                    ProtestKind::Demonstration
                };
                let pid = self.start_protest(*id, region, kind, issue, false);
                ev.push(OpinionEvent::ProtestChanged {
                    protest: pid,
                    level: 1,
                });
            }
        }
        self.scandal = self.scandal.saturating_sub(50);
        self.repression = self.repression.saturating_sub(50);
        self.refresh(ev);
        let ind = self.indicators();
        self.history.push(Record {
            year,
            satisfaction: ind.satisfaction,
            legitimacy: ind.legitimacy,
            trust: ind.trust,
            calm: ind.calm,
            protests: ind.protests,
            strike_days: self.strike_days,
        });
        if self.history.len() > MAX_HISTORY {
            let drop = self.history.len() - MAX_HISTORY;
            self.history.drain(..drop);
        }
        ev.push(OpinionEvent::YearSimulated { year });
    }

    /// Validate and apply.
    pub fn execute(&mut self, c: &OpinionCommand) -> Result<Vec<OpinionEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Answer a query.
    pub fn answer(&self, q: &OpinionQuery) -> OpinionAnswer {
        match q {
            OpinionQuery::Indicators => OpinionAnswer::Indicators(self.indicators()),
            OpinionQuery::Opinion { group } => OpinionAnswer::Opinion(
                self.groups
                    .get(group)
                    .map(|g| self.opinion(g.kind))
                    .unwrap_or_default(),
            ),
            OpinionQuery::Check => OpinionAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        if self.conditions.len() != Issue::ALL.len() || self.conditions.iter().any(|c| *c > 1000) {
            e.push("conditions malformed".into());
        }
        let size: u32 = self.groups.values().map(|g| u32::from(g.size)).sum();
        if size > 1000 {
            e.push("groups exceed the people".into());
        }
        for g in self.groups.values() {
            if g.satisfaction > 1000 || g.radicalism > 1000 || g.organisation > 1000 {
                e.push(format!("group {} out of range", g.id.0));
            }
        }
        for p in self.protests.values() {
            if !self.groups.contains_key(&p.group) || !self.regions.contains_key(&p.region) {
                e.push(format!("protest {} without group or region", p.id.0));
            }
            if p.level > MAX_LEVEL || (p.level == 0) != (p.ended != 0) {
                e.push(format!("protest {} level inconsistent", p.id.0));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for p in self.protests.values().filter(|p| p.active()) {
            if !seen.insert(p.group) {
                e.push(format!("group {} protests twice", p.group.0));
            }
        }
        for d in self.demands.values() {
            if !self.groups.contains_key(&d.group) {
                e.push(format!("demand {} without group", d.id.0));
            }
            if (d.state == DemandState::Open) != (d.decided == 0) {
                e.push(format!("demand {} decision inconsistent", d.id.0));
            }
        }
        for o in self.outlets.values() {
            if o.reach > 1000 || !(-1000..=1000).contains(&o.slant) {
                e.push(format!("outlet {} out of range", o.id.0));
            }
        }
        if self.legitimacy > 1000 || self.scandal > 1000 || self.repression > 1000 {
            e.push("legitimacy out of range".into());
        }
        if self.history.len() > MAX_HISTORY || self.notes.len() > MAX_NOTES {
            e.push("history too long".into());
        }
        e
    }
}

/// The domain for the core runtime.
pub struct OpinionDomain;

impl Domain for OpinionDomain {
    const SCHEMA_ID: &'static str = "kod.opinion";
    const SCHEMA_VERSION: u32 = 1;
    type State = OpinionState;
    type Command = OpinionCommand;
    type Event = OpinionEvent;
    type Query = OpinionQuery;
    type Answer = OpinionAnswer;

    fn validate(
        state: &OpinionState,
        _actor: ActorId,
        c: &OpinionCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut OpinionState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &OpinionCommand,
        events: &mut Vec<OpinionEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &OpinionState, q: &OpinionQuery) -> OpinionAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Region { id, name, people });
struct_codec!(Explain {
    year,
    before,
    target,
    media,
    swing,
    after
});
struct_codec!(Group {
    id,
    name,
    kind,
    size,
    organisation,
    satisfaction,
    radicalism,
    volatility,
    explain
});
struct_codec!(Outlet {
    id,
    name,
    kind,
    reach,
    slant,
    state_owned,
    since
});
struct_codec!(Demand {
    id,
    group,
    issue,
    since,
    state,
    decided
});
struct_codec!(Protest {
    id,
    group,
    region,
    kind,
    issue,
    level,
    peak,
    base,
    started,
    ended,
    cause_satisfaction,
    cause_pressure,
    dialogue,
    repressed,
    strike_days,
    manual
});
struct_codec!(Record {
    year,
    satisfaction,
    legitimacy,
    trust,
    calm,
    protests,
    strike_days
});
struct_codec!(Note {
    year,
    kind,
    subject,
    group,
    issue,
    delta,
    reason
});
struct_codec!(OpinionState {
    year,
    mode,
    regions,
    groups,
    outlets,
    demands,
    protests,
    conditions,
    freedom,
    scandal,
    repression,
    legitimacy,
    crisis,
    strike_days,
    history,
    notes,
    next_region,
    next_group,
    next_outlet,
    next_demand,
    next_protest
});
variant_codec!(OpinionCommand {
    0 => SetMode { mode },
    1 => AddRegion { name, people },
    2 => AddGroup { name, kind, size, organisation },
    3 => FoundOutlet { name, kind, reach, slant, state_owned },
    4 => CloseOutlet { outlet },
    5 => SetPressFreedom { freedom },
    6 => GrantDemand { demand },
    7 => RejectDemand { demand },
    8 => OpenDialogue { protest },
    9 => Repress { protest },
    10 => TriggerEvent { kind },
    11 => SetCondition { issue, value, reason },
    12 => StartProtest { group, region, kind },
    13 => AdvanceYear { seed },
    14 => SyncYear { year },
});
variant_codec!(OpinionEvent {
    0 => ModeChanged { mode },
    1 => StructureChanged {},
    2 => ConditionsChanged {},
    3 => DemandChanged { demand },
    4 => ProtestChanged { protest, level },
    5 => CrisisChanged { crisis },
    6 => YearSimulated { year },
});

// --- seed fixture -------------------------------------------------------------------

/// Fictional example state in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> OpinionState {
    seed_fixture_at(1936)
}

/// Seed of the fixture's simulated year.
pub fn fixture_seed(year: Year) -> u64 {
    0x0F1A_24B5 ^ (year as i64 as u64)
}

/// Fictional example state in `year` (numbers are invented, not historical):
/// four regions of 6.76 million people, seven interest groups, strained
/// wages and prices, and the media the epoch allows (newspapers, a state
/// radio). The year before `year` is simulated once.
pub fn seed_fixture_at(year: Year) -> OpinionState {
    let start = year.saturating_sub(1).max(*YEAR_RANGE.start());
    let mut s = OpinionState::new(start);
    let run = |s: &mut OpinionState, c: OpinionCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    for (name, people) in [
        ("Hauptstadt", 1_900_000u64),
        ("Nordprovinz", 1_700_000),
        ("Südprovinz", 1_600_000),
        ("Ostprovinz", 1_560_000),
    ] {
        run(
            &mut s,
            OpinionCommand::AddRegion {
                name: name.into(),
                people,
            },
        );
    }
    s.conditions = vec![440, 450, 500, 560, 640, 700];
    // name, slant, reach, kind, state owned
    let outlets: [(&str, MediaKind, u16, i16, bool); 4] = [
        (
            "Hauptstädter Tagblatt",
            MediaKind::Newspaper,
            320,
            -50,
            false,
        ),
        ("Volksbote", MediaKind::Newspaper, 260, 250, false),
        ("Arbeiterstimme", MediaKind::Newspaper, 180, -400, false),
        ("Staatsrundfunk", MediaKind::Radio, 400, 300, true),
    ];
    for (name, kind, reach, slant, state_owned) in outlets {
        if s.year >= kind.since() {
            run(
                &mut s,
                OpinionCommand::FoundOutlet {
                    name: name.into(),
                    kind,
                    reach,
                    slant,
                    state_owned,
                },
            );
        }
    }
    let groups: [(&str, GroupKind, u16, u16); 7] = [
        ("Arbeiterschaft", GroupKind::Workers, 380, 210),
        ("Bauernschaft", GroupKind::Farmers, 260, 120),
        ("Unternehmerverband", GroupKind::Entrepreneurs, 40, 400),
        ("Bürgertum", GroupKind::MiddleClass, 220, 100),
        ("Klerus", GroupKind::Clergy, 20, 300),
        ("Offizierskorps", GroupKind::Military, 30, 500),
        ("Studentenschaft", GroupKind::Intellectuals, 50, 80),
    ];
    for (name, kind, size, organisation) in groups {
        run(
            &mut s,
            OpinionCommand::AddGroup {
                name: name.into(),
                kind,
                size,
                organisation,
            },
        );
    }
    // The Arbeiterschaft is already more radical than the rest.
    s.groups.get_mut(&GroupId(1)).expect("workers").radicalism = 250;
    run(
        &mut s,
        OpinionCommand::AdvanceYear {
            seed: fixture_seed(year),
        },
    );
    s
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn pressure_grows_with_discontent() {
        assert_eq!(pressure(1000, 500, 500), 0);
        assert_eq!(pressure(0, 1000, 1000), 1000);
        assert!(pressure(300, 200, 200) > pressure(600, 200, 200));
    }

    #[test]
    fn opposite_views() {
        let s = OpinionState::new(1936);
        let mut w = s.clone();
        w.conditions[Issue::Wages as usize] = 800;
        assert!(w.target(GroupKind::Workers) > s.target(GroupKind::Workers));
        assert!(w.target(GroupKind::Entrepreneurs) < s.target(GroupKind::Entrepreneurs));
    }
}
