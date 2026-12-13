//! F-13 justice, security and civil rights (#23).
//!
//! - **Court** (Gericht): a level of the judiciary (local courts, appeal
//!   courts, constitutional court) with a number of court houses and
//!   judges. Its yearly capacity is judges × [`cases_per_judge`]; cases it
//!   cannot decide stay pending. Processing therefore needs capacity.
//! - **Case load** (Fallbestand): criminal and civil cases per court,
//!   aggregated. Local courts decide criminal cases first, then civil
//!   cases. A share of the decided first-instance cases (the appeal rate)
//!   goes to the appeal courts (Rechtsmittel); without an appeal court
//!   there is no appeal.
//! - **Right** (Grundrecht): each fundamental right is guaranteed,
//!   restrictable by law or suspended.
//! - **Rule** (Norm): an ordinary rule that restricts rights. A rule that
//!   restricts a *guaranteed* right conflicts with the constitution
//!   (conflict between norms). Any rule in force can be challenged before
//!   a constitutional court ([`Case`]); the court decides when it has
//!   capacity left in the year and annuls the rule if it still restricts a
//!   guaranteed right ([`LegalDecision`]).
//! - **Police agency** (Polizei): officers. Officers per 100 000
//!   inhabitants give the clearance rate (at most [`MAX_CLEARANCE`] ‰).
//! - **Crime** is an aggregate per population group from social factors
//!   (unemployment, poverty, share of young adults, urbanisation) and legal
//!   factors (clearance rate, rule of law). A group's culture and religion
//!   are labels for display only: the model never reads them, so no crime
//!   is attributed to a culture or religion ([`crime_rate`]).
//! - **Rule of law** (Rechtsstaat) is the mean of four indicators: rights,
//!   conformity of rules, length of proceedings and clearance rate.
//! - **Realism**: specialised constitutional courts exist from 1920 (the
//!   Austrian Federal Constitution of 1 October 1920 created the first).
//!   **Sandbox** allows all.
//!
//! The rates are game constants, not historical data. Stable tags (C ABI
//! and saves): levels 0..=2, rights 0..=6, statuses 0..=2, rule statuses
//! 0..=2, verdicts 0..=2, modes 0..=1.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Court identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CourtId(pub u32);
/// Rule identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleId(pub u32);
/// Case identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CaseId(pub u32);
/// Police agency identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AgencyId(pub u32);
/// Population group identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub u32);
/// Calendar year (negative = BCE).
pub type Year = i32;

/// Longest name in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Most courts, rules, agencies or groups.
pub const MAX_ENTITIES: usize = 1000;
/// Most constitutional cases kept.
pub const MAX_CASES: usize = 100_000;
/// Most court houses of one court entry.
pub const MAX_COURT_HOUSES: u32 = 100_000;
/// Most judges of one court entry.
pub const MAX_JUDGES: u32 = 1_000_000;
/// Most officers of one agency.
pub const MAX_OFFICERS: u64 = 100_000_000;
/// Most people of one group.
pub const MAX_PEOPLE: u64 = 10_000_000_000;
/// Highest appeal rate in per mille.
pub const MAX_APPEAL_RATE: u16 = 500;
/// Highest clearance rate in per mille.
pub const MAX_CLEARANCE: u64 = 800;
/// Clearance per mille for each officer per 100 000 inhabitants.
pub const CLEARANCE_PER_OFFICER: u64 = 3;
/// Offences per 100 000 inhabitants and year before the factors.
pub const BASE_OFFENCES: u64 = 1500;
/// Civil lawsuits per 100 000 inhabitants and year.
pub const CIVIL_SUITS: u64 = 400;
/// Random swing of the offences per group and year, in percent.
pub const CRIME_SWING: u64 = 5;
/// First year of specialised constitutional courts under realism.
pub const CONSTITUTIONAL_COURT_SINCE: Year = 1920;
/// Proceedings take at least this many days at a local court.
pub const MIN_DAYS: u64 = 60;
/// Days up to which the length of proceedings scores fully.
pub const GOOD_DAYS: u64 = 90;
/// Days from which the length of proceedings scores nothing.
pub const BAD_DAYS: u64 = 730;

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
id_codec!(CourtId, RuleId, CaseId, AgencyId, GroupId);

tagged_enum!(
    /// Level of a court.
    CourtLevel {
        /// First instance for criminal and civil cases.
        Local = 0,
        /// Second instance: decides appeals.
        Appeal = 1,
        /// Reviews rules against the fundamental rights.
        Constitutional = 2,
    }
);
tagged_enum!(
    /// Fundamental right.
    RightKind {
        /// Freedom of expression and of the press.
        Speech = 0,
        /// Freedom of assembly and association.
        Assembly = 1,
        /// Freedom of religion and conscience.
        Religion = 2,
        /// Fair trial and legal remedy.
        FairTrial = 3,
        /// Privacy of home, mail and data.
        Privacy = 4,
        /// Equality before the law.
        Equality = 5,
        /// Protection of property.
        Property = 6,
    }
);
tagged_enum!(
    /// Constitutional status of a right.
    RightStatus {
        /// No ordinary rule may restrict it.
        Guaranteed = 0,
        /// Ordinary rules may restrict it.
        Restricted = 1,
        /// Not in force.
        Suspended = 2,
    }
);
tagged_enum!(
    /// State of a rule.
    RuleStatus {
        /// In force.
        InForce = 0,
        /// Annulled by a constitutional court.
        Annulled = 1,
        /// Repealed by its maker.
        Repealed = 2,
    }
);
tagged_enum!(
    /// Outcome of a constitutional case.
    Verdict {
        /// Not decided yet.
        Pending = 0,
        /// The rule restricts a guaranteed right and is void.
        Annulled = 1,
        /// The rule conforms to the constitution.
        Upheld = 2,
    }
);
tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch rules apply.
        Realism = 0,
        /// Everything is allowed.
        Sandbox = 1,
    }
);

impl RightStatus {
    /// Score of the status for the rights indicator, in per mille.
    pub fn score(self) -> u64 {
        match self {
            Self::Guaranteed => 1000,
            Self::Restricted => 500,
            Self::Suspended => 0,
        }
    }
}

/// Cases one judge decides per year at a level (game constant).
pub fn cases_per_judge(level: CourtLevel) -> u64 {
    match level {
        CourtLevel::Local => 200,
        CourtLevel::Appeal => 60,
        CourtLevel::Constitutional => 20,
    }
}

/// Criminal and civil cases.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Load {
    /// Criminal cases.
    pub criminal: u64,
    /// Civil cases.
    pub civil: u64,
}

impl Load {
    /// Both kinds.
    pub fn total(&self) -> u64 {
        self.criminal + self.civil
    }
}

/// A court level entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Court {
    /// Identifier.
    pub id: CourtId,
    /// Name.
    pub name: String,
    /// Level.
    pub level: CourtLevel,
    /// Court houses.
    pub houses: u32,
    /// Judges.
    pub judges: u32,
    /// Cases waiting for a decision.
    pub pending: Load,
    /// Cases filed in the last simulated year.
    pub filed: Load,
    /// Cases decided in the last simulated year.
    pub decided: Load,
    /// Decisions taken in the current year (constitutional cases).
    pub used: u64,
}

impl Court {
    /// Cases per year.
    pub fn capacity(&self) -> u64 {
        u64::from(self.judges) * cases_per_judge(self.level)
    }
}

/// A fundamental right and its status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Right {
    /// Which right.
    pub kind: RightKind,
    /// Status.
    pub status: RightStatus,
    /// Year of the last change of status.
    pub since: Year,
}

/// An ordinary rule that restricts rights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Identifier.
    pub id: RuleId,
    /// Name.
    pub name: String,
    /// Restricted rights, without duplicates.
    pub restricts: Vec<RightKind>,
    /// Year it came into force.
    pub enacted: Year,
    /// State.
    pub status: RuleStatus,
    /// Year it was annulled or repealed.
    pub ended: Option<Year>,
}

/// A constitutional case against a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Identifier.
    pub id: CaseId,
    /// Challenged rule.
    pub rule: RuleId,
    /// Constitutional court.
    pub court: CourtId,
    /// Year filed.
    pub filed: Year,
    /// Outcome.
    pub verdict: Verdict,
    /// Year decided.
    pub decided: Option<Year>,
}

/// Decision of a constitutional court.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalDecision {
    /// Case.
    pub case: CaseId,
    /// Rule.
    pub rule: RuleId,
    /// Court.
    pub court: CourtId,
    /// Year.
    pub year: Year,
    /// Outcome (never pending).
    pub verdict: Verdict,
    /// Guaranteed rights the rule restricted.
    pub violated: Vec<RightKind>,
}

/// Police agency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoliceAgency {
    /// Identifier.
    pub id: AgencyId,
    /// Name.
    pub name: String,
    /// Officers.
    pub officers: u64,
}

/// Social factors of a population group, in per mille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Social {
    /// Unemployed share of the labour force.
    pub unemployment: u16,
    /// Share below the poverty line.
    pub poverty: u16,
    /// Share of young adults (15–29).
    pub youth: u16,
    /// Share living in cities.
    pub urban: u16,
}

/// Population group as given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDraft {
    /// Name (region or milieu).
    pub name: String,
    /// Culture, a display label the model never reads.
    pub culture: String,
    /// Religion, a display label the model never reads.
    pub religion: String,
    /// People.
    pub people: u64,
    /// Social factors.
    pub social: Social,
}

/// Population group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Identifier.
    pub id: GroupId,
    /// Data.
    pub data: GroupDraft,
    /// Offences in the last simulated year.
    pub offences: u64,
}

/// Results of the last simulated year.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct YearReport {
    /// Year.
    pub year: Year,
    /// Offences.
    pub offences: u64,
    /// Solved offences (all go to court as criminal cases).
    pub solved: u64,
    /// Cases filed at local courts.
    pub filed: Load,
    /// Cases decided by all courts.
    pub decided: Load,
    /// Cases appealed.
    pub appealed: u64,
    /// Cases without a local court to hear them.
    pub unheard: u64,
    /// Clearance rate in per mille.
    pub clearance: u64,
}

/// The four indicators and the rule of law, in per mille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indicators {
    /// I: fundamental rights.
    pub rights: u64,
    /// II: rules without conflict with the constitution.
    pub norms: u64,
    /// III: length of proceedings.
    pub speed: u64,
    /// IV: clearance rate relative to its maximum.
    pub clearance: u64,
    /// Rule of law: mean of the four.
    pub rule_of_law: u64,
    /// Average length of first-instance proceedings in days (None without capacity).
    pub days: Option<u64>,
}

/// State of the domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JusticeState {
    /// Current year.
    pub year: Year,
    /// Rule set.
    pub mode: Mode,
    /// Courts.
    pub courts: BTreeMap<CourtId, Court>,
    /// One entry per right, in tag order.
    pub rights: Vec<Right>,
    /// Rules.
    pub rules: BTreeMap<RuleId, Rule>,
    /// Constitutional cases.
    pub cases: BTreeMap<CaseId, Case>,
    /// Decisions, oldest first.
    pub decisions: Vec<LegalDecision>,
    /// Police agencies.
    pub agencies: BTreeMap<AgencyId, PoliceAgency>,
    /// Population groups.
    pub groups: BTreeMap<GroupId, Group>,
    /// Share of decided first-instance cases that is appealed, per mille.
    pub appeal_rate: u16,
    /// Cases no local court could take.
    pub unheard: u64,
    /// Last simulated year.
    pub last: Option<YearReport>,
    /// Next court id.
    pub next_court: u32,
    /// Next rule id.
    pub next_rule: u32,
    /// Next case id.
    pub next_case: u32,
    /// Next agency id.
    pub next_agency: u32,
    /// Next group id.
    pub next_group: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JusticeCommand {
    /// Switch realism or sandbox.
    SetMode {
        /// Mode.
        mode: Mode,
    },
    /// Add a court level entry.
    AddCourt {
        /// Name.
        name: String,
        /// Level.
        level: CourtLevel,
        /// Court houses (≥ 1).
        houses: u32,
        /// Judges.
        judges: u32,
    },
    /// Change the number of judges.
    SetJudges {
        /// Court.
        court: CourtId,
        /// Judges.
        judges: u32,
    },
    /// Change the status of a right.
    SetRight {
        /// Right.
        right: RightKind,
        /// Status.
        status: RightStatus,
    },
    /// Enact a rule.
    EnactRule {
        /// Name.
        name: String,
        /// Restricted rights.
        restricts: Vec<RightKind>,
    },
    /// Repeal a rule in force.
    RepealRule {
        /// Rule.
        rule: RuleId,
    },
    /// Challenge a rule before the constitutional court (Rechtsmittel).
    Challenge {
        /// Rule.
        rule: RuleId,
    },
    /// Add a police agency.
    AddAgency {
        /// Name.
        name: String,
        /// Officers.
        officers: u64,
    },
    /// Change the officers of an agency.
    SetOfficers {
        /// Agency.
        agency: AgencyId,
        /// Officers.
        officers: u64,
    },
    /// Add a population group.
    AddGroup {
        /// Data.
        group: GroupDraft,
    },
    /// Change the social factors of a group.
    SetSocial {
        /// Group.
        group: GroupId,
        /// Factors.
        social: Social,
    },
    /// Change the appeal rate.
    SetAppealRate {
        /// Per mille.
        permille: u16,
    },
    /// Move to a year without simulating the years between.
    SyncYear {
        /// Year.
        year: Year,
    },
    /// Simulate one year: crime, filings, decisions, appeals, pending challenges.
    AdvanceYear {
        /// Seed of the crime swing.
        seed: u64,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JusticeEvent {
    /// Mode changed.
    ModeChanged {
        /// Mode.
        mode: Mode,
    },
    /// Court added or changed.
    CourtChanged {
        /// Court.
        court: CourtId,
    },
    /// Right changed.
    RightChanged {
        /// Right.
        right: RightKind,
    },
    /// Rule enacted, repealed or annulled.
    RuleChanged {
        /// Rule.
        rule: RuleId,
    },
    /// Constitutional case filed.
    CaseFiled {
        /// Case.
        case: CaseId,
    },
    /// Constitutional case decided.
    CaseDecided {
        /// Case.
        case: CaseId,
        /// Outcome.
        verdict: Verdict,
    },
    /// Agency added or changed.
    PoliceChanged {
        /// Agency.
        agency: AgencyId,
    },
    /// Group added or changed.
    GroupChanged {
        /// Group.
        group: GroupId,
    },
    /// Appeal rate changed.
    LawChanged {},
    /// Year moved without simulation.
    YearChanged {
        /// Year.
        year: Year,
    },
    /// A year was simulated.
    YearSimulated {
        /// Year.
        year: Year,
    },
}

/// Read-only queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JusticeQuery {
    /// Indicators and rule of law.
    Indicators,
    /// Rules in force that restrict guaranteed rights.
    Conflicts,
    /// Consistency check.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JusticeAnswer {
    /// See [`JusticeQuery::Indicators`].
    Indicators(Indicators),
    /// See [`JusticeQuery::Conflicts`].
    Conflicts(Vec<(RuleId, Vec<RightKind>)>),
    /// See [`JusticeQuery::Check`].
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
            "name must be 1..=120 bytes without control characters",
        ));
    }
    Ok(())
}

fn check_label(s: &str) -> Result<(), CommandError> {
    if s.len() > MAX_TEXT_BYTES || s.chars().any(char::is_control) {
        return Err(invalid(
            "label must be 0..=120 bytes without control characters",
        ));
    }
    Ok(())
}

fn check_year(y: Year) -> Result<(), CommandError> {
    if !YEAR_RANGE.contains(&y) {
        return Err(invalid("year out of range"));
    }
    Ok(())
}

fn check_social(s: &Social) -> Result<(), CommandError> {
    if [s.unemployment, s.poverty, s.youth, s.urban]
        .iter()
        .any(|v| *v > 1000)
    {
        return Err(invalid("social factors are per mille (0..=1000)"));
    }
    Ok(())
}

/// Split `total` by `weights` with the largest remainder method.
pub fn apportion(total: u64, weights: &[u64]) -> Vec<u64> {
    let sum: u128 = weights.iter().map(|w| u128::from(*w)).sum();
    let mut out = vec![0u64; weights.len()];
    if sum == 0 || total == 0 {
        return out;
    }
    let total = u128::from(total);
    let mut rest = total;
    let mut fractions: Vec<(u128, usize)> = Vec::with_capacity(weights.len());
    for (i, w) in weights.iter().enumerate() {
        let exact = total * u128::from(*w);
        let share = exact / sum;
        out[i] = share as u64;
        rest -= share;
        fractions.push((exact % sum, i));
    }
    fractions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in fractions.into_iter().take(rest as usize) {
        out[i] += 1;
    }
    out
}

/// Clearance rate in per mille for `officers` among `people`.
pub fn clearance(officers: u64, people: u64) -> u64 {
    if people == 0 {
        return 0;
    }
    let per_100k = u128::from(officers) * 100_000 / u128::from(people);
    (per_100k * u128::from(CLEARANCE_PER_OFFICER)).min(u128::from(MAX_CLEARANCE)) as u64
}

/// Offences per 100 000 inhabitants and year from social and legal factors
/// alone (no culture, no religion):
/// `BASE × (1 + unemployment) × (1 + poverty) × (1 + 2·max(0, youth − 0.2))
/// × (1 + urban/2) × (1 − clearance/2) × (1 − 0.3·rule of law)`.
pub fn crime_rate(social: &Social, clearance: u64, rule_of_law: u64) -> u64 {
    let factors: [u128; 6] = [
        1000 + u128::from(social.unemployment),
        1000 + u128::from(social.poverty),
        1000 + 2 * u128::from(social.youth.saturating_sub(200)),
        1000 + u128::from(social.urban) / 2,
        1000 - u128::from(clearance.min(1000)) / 2,
        1000 - u128::from(rule_of_law.min(1000)) * 3 / 10,
    ];
    let mut rate = u128::from(BASE_OFFENCES);
    for f in factors {
        rate = rate * f / 1000;
    }
    rate as u64
}

fn speed_score(days: Option<u64>) -> u64 {
    match days {
        None => 0,
        Some(d) if d <= GOOD_DAYS => 1000,
        Some(d) if d >= BAD_DAYS => 0,
        Some(d) => (BAD_DAYS - d) * 1000 / (BAD_DAYS - GOOD_DAYS),
    }
}

impl JusticeState {
    /// Empty state in `year`: every right guaranteed, appeal rate 0.
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            courts: BTreeMap::new(),
            rights: RightKind::ALL
                .iter()
                .map(|k| Right {
                    kind: *k,
                    status: RightStatus::Guaranteed,
                    since: year,
                })
                .collect(),
            rules: BTreeMap::new(),
            cases: BTreeMap::new(),
            decisions: Vec::new(),
            agencies: BTreeMap::new(),
            groups: BTreeMap::new(),
            appeal_rate: 0,
            unheard: 0,
            last: None,
            next_court: 1,
            next_rule: 1,
            next_case: 1,
            next_agency: 1,
            next_group: 1,
        }
    }

    /// Status of a right.
    pub fn right(&self, kind: RightKind) -> RightStatus {
        self.rights
            .iter()
            .find(|r| r.kind == kind)
            .map_or(RightStatus::Guaranteed, |r| r.status)
    }

    /// Guaranteed rights a rule restricts (its conflict with the constitution).
    pub fn violations(&self, rule: &Rule) -> Vec<RightKind> {
        rule.restricts
            .iter()
            .copied()
            .filter(|k| self.right(*k) == RightStatus::Guaranteed)
            .collect()
    }

    /// Rules in force that restrict guaranteed rights.
    pub fn conflicts(&self) -> Vec<(RuleId, Vec<RightKind>)> {
        self.rules
            .values()
            .filter(|r| r.status == RuleStatus::InForce)
            .filter_map(|r| {
                let v = self.violations(r);
                (!v.is_empty()).then_some((r.id, v))
            })
            .collect()
    }

    /// People of all groups.
    pub fn people(&self) -> u64 {
        self.groups.values().map(|g| g.data.people).sum()
    }

    /// Officers of all agencies.
    pub fn officers(&self) -> u64 {
        self.agencies.values().map(|a| a.officers).sum()
    }

    /// Current clearance rate in per mille.
    pub fn clearance(&self) -> u64 {
        clearance(self.officers(), self.people())
    }

    /// Pending cases of all courts (criminal and civil) plus unheard cases.
    pub fn pending(&self) -> u64 {
        self.courts.values().map(|c| c.pending.total()).sum::<u64>() + self.unheard
    }

    /// Pending constitutional cases.
    pub fn pending_cases(&self) -> usize {
        self.cases
            .values()
            .filter(|c| c.verdict == Verdict::Pending)
            .count()
    }

    /// Average length of first-instance proceedings in days: the local
    /// courts' open cases relative to the cases they decided in the last
    /// year (or, before any year, to their capacity); at least [`MIN_DAYS`].
    /// None if no local court can decide anything.
    pub fn days(&self) -> Option<u64> {
        let (pending, decided, capacity) = self
            .courts
            .values()
            .filter(|c| c.level == CourtLevel::Local)
            .fold((self.unheard, 0u64, 0u64), |(p, d, k), c| {
                (
                    p + c.pending.total(),
                    d + c.decided.total(),
                    k + c.capacity(),
                )
            });
        if capacity == 0 {
            return None;
        }
        let per_year = if decided > 0 { decided } else { capacity };
        Some((pending.saturating_mul(365) / per_year).max(MIN_DAYS))
    }

    /// The four indicators and the rule of law.
    pub fn indicators(&self) -> Indicators {
        let rights = self.rights.iter().map(|r| r.status.score()).sum::<u64>()
            / self.rights.len().max(1) as u64;
        let in_force = self
            .rules
            .values()
            .filter(|r| r.status == RuleStatus::InForce)
            .count() as u64;
        let conflicting = self.conflicts().len() as u64;
        let norms = (1000 * conflicting)
            .checked_div(in_force)
            .map_or(1000, |share| 1000 - share);
        let days = self.days();
        let speed = speed_score(days);
        let clearance = self.clearance() * 1000 / MAX_CLEARANCE;
        Indicators {
            rights,
            norms,
            speed,
            clearance,
            rule_of_law: (rights + norms + speed + clearance) / 4,
            days,
        }
    }

    fn court(&self, id: CourtId) -> Result<&Court, CommandError> {
        self.courts.get(&id).ok_or_else(|| unknown("court"))
    }

    /// The constitutional court with the most judges (lower id on a tie).
    pub fn constitutional_court(&self) -> Option<CourtId> {
        self.courts
            .values()
            .filter(|c| c.level == CourtLevel::Constitutional)
            .max_by(|a, b| a.judges.cmp(&b.judges).then(b.id.cmp(&a.id)))
            .map(|c| c.id)
    }

    /// Check a command without changing anything.
    pub fn validate(&self, c: &JusticeCommand) -> Result<(), CommandError> {
        match c {
            JusticeCommand::SetMode { .. } => Ok(()),
            JusticeCommand::AddCourt {
                name,
                level,
                houses,
                judges,
            } => {
                check_text(name)?;
                if *houses == 0 || *houses > MAX_COURT_HOUSES {
                    return Err(invalid("court houses must be 1..=100000"));
                }
                if *judges > MAX_JUDGES {
                    return Err(invalid("judges must be at most 1000000"));
                }
                if self.courts.len() >= MAX_ENTITIES {
                    return Err(conflict("too many courts"));
                }
                if *level == CourtLevel::Constitutional
                    && self.mode == Mode::Realism
                    && self.year < CONSTITUTIONAL_COURT_SINCE
                {
                    return Err(conflict(
                        "constitutional courts exist from 1920 under realism",
                    ));
                }
                Ok(())
            }
            JusticeCommand::SetJudges { court, judges } => {
                self.court(*court)?;
                if *judges > MAX_JUDGES {
                    return Err(invalid("judges must be at most 1000000"));
                }
                Ok(())
            }
            JusticeCommand::SetRight { .. } => Ok(()),
            JusticeCommand::EnactRule { name, restricts } => {
                check_text(name)?;
                if restricts.is_empty() {
                    return Err(invalid("a rule restricts at least one right"));
                }
                let mut sorted = restricts.clone();
                sorted.sort();
                sorted.dedup();
                if sorted.len() != restricts.len() {
                    return Err(invalid("a right is listed twice"));
                }
                if self.rules.len() >= MAX_ENTITIES {
                    return Err(conflict("too many rules"));
                }
                Ok(())
            }
            JusticeCommand::RepealRule { rule } => {
                let r = self.rules.get(rule).ok_or_else(|| unknown("rule"))?;
                if r.status != RuleStatus::InForce {
                    return Err(conflict("the rule is not in force"));
                }
                Ok(())
            }
            JusticeCommand::Challenge { rule } => {
                let r = self.rules.get(rule).ok_or_else(|| unknown("rule"))?;
                if r.status != RuleStatus::InForce {
                    return Err(conflict("the rule is not in force"));
                }
                if self.constitutional_court().is_none() {
                    return Err(conflict("there is no constitutional court"));
                }
                if self
                    .cases
                    .values()
                    .any(|c| c.rule == *rule && c.verdict == Verdict::Pending)
                {
                    return Err(conflict("the rule is already challenged"));
                }
                if self.cases.len() >= MAX_CASES {
                    return Err(conflict("too many cases"));
                }
                Ok(())
            }
            JusticeCommand::AddAgency { name, officers } => {
                check_text(name)?;
                if *officers > MAX_OFFICERS {
                    return Err(invalid("officers must be at most 100000000"));
                }
                if self.agencies.len() >= MAX_ENTITIES {
                    return Err(conflict("too many agencies"));
                }
                Ok(())
            }
            JusticeCommand::SetOfficers { agency, officers } => {
                self.agencies.get(agency).ok_or_else(|| unknown("agency"))?;
                if *officers > MAX_OFFICERS {
                    return Err(invalid("officers must be at most 100000000"));
                }
                Ok(())
            }
            JusticeCommand::AddGroup { group } => {
                check_text(&group.name)?;
                check_label(&group.culture)?;
                check_label(&group.religion)?;
                check_social(&group.social)?;
                if group.people > MAX_PEOPLE {
                    return Err(invalid("people must be at most 10000000000"));
                }
                if self.groups.len() >= MAX_ENTITIES {
                    return Err(conflict("too many groups"));
                }
                Ok(())
            }
            JusticeCommand::SetSocial { group, social } => {
                self.groups.get(group).ok_or_else(|| unknown("group"))?;
                check_social(social)
            }
            JusticeCommand::SetAppealRate { permille } => {
                if *permille > MAX_APPEAL_RATE {
                    return Err(invalid("appeal rate must be at most 500 per mille"));
                }
                Ok(())
            }
            JusticeCommand::SyncYear { year } => check_year(*year),
            JusticeCommand::AdvanceYear { .. } => check_year(self.year + 1),
        }
    }

    /// Decide pending constitutional cases while their courts have capacity left.
    fn decide_cases(&mut self, ev: &mut Vec<JusticeEvent>) {
        let pending: Vec<CaseId> = self
            .cases
            .values()
            .filter(|c| c.verdict == Verdict::Pending)
            .map(|c| c.id)
            .collect();
        for id in pending {
            let (court_id, rule_id) = {
                let c = &self.cases[&id];
                (c.court, c.rule)
            };
            let Some(court) = self.courts.get_mut(&court_id) else {
                continue;
            };
            if court.used >= court.capacity() {
                continue;
            }
            court.used += 1;
            let violated = self
                .rules
                .get(&rule_id)
                .map(|r| {
                    if r.status == RuleStatus::InForce {
                        self.violations(r)
                    } else {
                        Vec::new()
                    }
                })
                .unwrap_or_default();
            let verdict = if violated.is_empty() {
                Verdict::Upheld
            } else {
                Verdict::Annulled
            };
            if verdict == Verdict::Annulled
                && let Some(r) = self.rules.get_mut(&rule_id)
            {
                r.status = RuleStatus::Annulled;
                r.ended = Some(self.year);
                ev.push(JusticeEvent::RuleChanged { rule: rule_id });
            }
            let case = self.cases.get_mut(&id).expect("pending case");
            case.verdict = verdict;
            case.decided = Some(self.year);
            self.decisions.push(LegalDecision {
                case: id,
                rule: rule_id,
                court: court_id,
                year: self.year,
                verdict,
                violated,
            });
            ev.push(JusticeEvent::CaseDecided { case: id, verdict });
        }
    }

    /// Distribute `load` over the courts of `level` by judges; returns what
    /// no court could take.
    fn file(&mut self, level: CourtLevel, load: Load) -> u64 {
        let ids: Vec<CourtId> = self
            .courts
            .values()
            .filter(|c| c.level == level)
            .map(|c| c.id)
            .collect();
        let weights: Vec<u64> = ids
            .iter()
            .map(|id| u64::from(self.courts[id].judges).max(1))
            .collect();
        if ids.is_empty() {
            return load.total();
        }
        let criminal = apportion(load.criminal, &weights);
        let civil = apportion(load.civil, &weights);
        for (i, id) in ids.iter().enumerate() {
            let c = self.courts.get_mut(id).expect("court");
            c.pending.criminal += criminal[i];
            c.pending.civil += civil[i];
            c.filed.criminal += criminal[i];
            c.filed.civil += civil[i];
        }
        0
    }

    /// Courts of a level decide what their capacity allows (criminal first).
    /// A case needs at least [`MIN_DAYS`], so of the cases filed this year
    /// only the share filed early enough can be decided in the year.
    fn process(&mut self, level: CourtLevel) -> Load {
        let ready = |pending: u64, filed: u64| {
            let fresh = filed.min(pending);
            pending - fresh + fresh * (365 - MIN_DAYS) / 365
        };
        let mut total = Load::default();
        for c in self.courts.values_mut().filter(|c| c.level == level) {
            let cap = c.capacity();
            let criminal = ready(c.pending.criminal, c.filed.criminal).min(cap);
            let civil = ready(c.pending.civil, c.filed.civil).min(cap - criminal);
            c.pending.criminal -= criminal;
            c.pending.civil -= civil;
            c.decided.criminal += criminal;
            c.decided.civil += civil;
            total.criminal += criminal;
            total.civil += civil;
        }
        total
    }

    fn simulate(&mut self, seed: u64, ev: &mut Vec<JusticeEvent>) {
        let ind = self.indicators();
        let clearance = self.clearance();
        self.year += 1;
        let rng = DetRng::from_seed(seed);
        let mut offences = 0u64;
        let mut civil = 0u64;
        for g in self.groups.values_mut() {
            let mut r = rng.fork(u64::from(g.id.0));
            let swing = 100 - CRIME_SWING + r.below(2 * CRIME_SWING + 1);
            let rate = crime_rate(&g.data.social, clearance, ind.rule_of_law);
            let count = (u128::from(g.data.people) * u128::from(rate) * u128::from(swing)
                / 10_000_000) as u64;
            g.offences = count;
            offences += count;
            civil += (u128::from(g.data.people) * u128::from(CIVIL_SUITS) / 100_000) as u64;
        }
        let solved = (u128::from(offences) * u128::from(clearance) / 1000) as u64;
        for c in self.courts.values_mut() {
            c.filed = Load::default();
            c.decided = Load::default();
            c.used = 0;
        }
        let filed = Load {
            criminal: solved,
            civil,
        };
        let unheard = self.file(CourtLevel::Local, filed);
        self.unheard += unheard;
        // Unheard cases reach the first local court that exists again.
        if unheard == 0 && self.unheard > 0 {
            let backlog = Load {
                criminal: self.unheard,
                civil: 0,
            };
            self.unheard = self.file(CourtLevel::Local, backlog);
        }
        let first = self.process(CourtLevel::Local);
        let rate = u128::from(self.appeal_rate);
        let appealed = Load {
            criminal: (u128::from(first.criminal) * rate / 1000) as u64,
            civil: (u128::from(first.civil) * rate / 1000) as u64,
        };
        let lost = self.file(CourtLevel::Appeal, appealed);
        let second = self.process(CourtLevel::Appeal);
        self.decide_cases(ev);
        self.last = Some(YearReport {
            year: self.year,
            offences,
            solved,
            filed,
            decided: Load {
                criminal: first.criminal + second.criminal,
                civil: first.civil + second.civil,
            },
            appealed: appealed.total() - lost,
            unheard: self.unheard,
            clearance,
        });
        ev.push(JusticeEvent::YearSimulated { year: self.year });
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &JusticeCommand) -> Vec<JusticeEvent> {
        let mut ev = Vec::new();
        match c {
            JusticeCommand::SetMode { mode } => {
                self.mode = *mode;
                ev.push(JusticeEvent::ModeChanged { mode: *mode });
            }
            JusticeCommand::AddCourt {
                name,
                level,
                houses,
                judges,
            } => {
                let id = CourtId(self.next_court);
                self.next_court += 1;
                self.courts.insert(
                    id,
                    Court {
                        id,
                        name: name.clone(),
                        level: *level,
                        houses: *houses,
                        judges: *judges,
                        pending: Load::default(),
                        filed: Load::default(),
                        decided: Load::default(),
                        used: 0,
                    },
                );
                ev.push(JusticeEvent::CourtChanged { court: id });
                self.decide_cases(&mut ev);
            }
            JusticeCommand::SetJudges { court, judges } => {
                if let Some(c) = self.courts.get_mut(court) {
                    c.judges = *judges;
                }
                ev.push(JusticeEvent::CourtChanged { court: *court });
                self.decide_cases(&mut ev);
            }
            JusticeCommand::SetRight { right, status } => {
                let year = self.year;
                if let Some(r) = self.rights.iter_mut().find(|r| r.kind == *right)
                    && r.status != *status
                {
                    r.status = *status;
                    r.since = year;
                }
                ev.push(JusticeEvent::RightChanged { right: *right });
            }
            JusticeCommand::EnactRule { name, restricts } => {
                let id = RuleId(self.next_rule);
                self.next_rule += 1;
                self.rules.insert(
                    id,
                    Rule {
                        id,
                        name: name.clone(),
                        restricts: restricts.clone(),
                        enacted: self.year,
                        status: RuleStatus::InForce,
                        ended: None,
                    },
                );
                ev.push(JusticeEvent::RuleChanged { rule: id });
            }
            JusticeCommand::RepealRule { rule } => {
                if let Some(r) = self.rules.get_mut(rule) {
                    r.status = RuleStatus::Repealed;
                    r.ended = Some(self.year);
                }
                ev.push(JusticeEvent::RuleChanged { rule: *rule });
            }
            JusticeCommand::Challenge { rule } => {
                let Some(court) = self.constitutional_court() else {
                    return ev;
                };
                let id = CaseId(self.next_case);
                self.next_case += 1;
                self.cases.insert(
                    id,
                    Case {
                        id,
                        rule: *rule,
                        court,
                        filed: self.year,
                        verdict: Verdict::Pending,
                        decided: None,
                    },
                );
                ev.push(JusticeEvent::CaseFiled { case: id });
                self.decide_cases(&mut ev);
            }
            JusticeCommand::AddAgency { name, officers } => {
                let id = AgencyId(self.next_agency);
                self.next_agency += 1;
                self.agencies.insert(
                    id,
                    PoliceAgency {
                        id,
                        name: name.clone(),
                        officers: *officers,
                    },
                );
                ev.push(JusticeEvent::PoliceChanged { agency: id });
            }
            JusticeCommand::SetOfficers { agency, officers } => {
                if let Some(a) = self.agencies.get_mut(agency) {
                    a.officers = *officers;
                }
                ev.push(JusticeEvent::PoliceChanged { agency: *agency });
            }
            JusticeCommand::AddGroup { group } => {
                let id = GroupId(self.next_group);
                self.next_group += 1;
                self.groups.insert(
                    id,
                    Group {
                        id,
                        data: group.clone(),
                        offences: 0,
                    },
                );
                ev.push(JusticeEvent::GroupChanged { group: id });
            }
            JusticeCommand::SetSocial { group, social } => {
                if let Some(g) = self.groups.get_mut(group) {
                    g.data.social = *social;
                }
                ev.push(JusticeEvent::GroupChanged { group: *group });
            }
            JusticeCommand::SetAppealRate { permille } => {
                self.appeal_rate = *permille;
                ev.push(JusticeEvent::LawChanged {});
            }
            JusticeCommand::SyncYear { year } => {
                if *year != self.year {
                    self.year = *year;
                    for c in self.courts.values_mut() {
                        c.used = 0;
                    }
                    ev.push(JusticeEvent::YearChanged { year: *year });
                    self.decide_cases(&mut ev);
                }
            }
            JusticeCommand::AdvanceYear { seed } => self.simulate(*seed, &mut ev),
        }
        ev
    }

    /// Validate and apply.
    pub fn execute(&mut self, c: &JusticeCommand) -> Result<Vec<JusticeEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Answer a query.
    pub fn answer(&self, q: &JusticeQuery) -> JusticeAnswer {
        match q {
            JusticeQuery::Indicators => JusticeAnswer::Indicators(self.indicators()),
            JusticeQuery::Conflicts => JusticeAnswer::Conflicts(self.conflicts()),
            JusticeQuery::Check => JusticeAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        if self.rights.len() != RightKind::ALL.len()
            || self
                .rights
                .iter()
                .zip(RightKind::ALL)
                .any(|(r, k)| r.kind != *k)
        {
            e.push("rights must list every right once in tag order".into());
        }
        if self.appeal_rate > MAX_APPEAL_RATE {
            e.push("appeal rate too high".into());
        }
        for (id, c) in &self.courts {
            if *id != c.id || id.0 == 0 || id.0 >= self.next_court {
                e.push(format!("court {} id", id.0));
            }
            if c.houses == 0 || c.houses > MAX_COURT_HOUSES || c.judges > MAX_JUDGES {
                e.push(format!("court {} size", id.0));
            }
            if c.level == CourtLevel::Constitutional && c.pending.total() > 0 {
                e.push(format!(
                    "constitutional court {} holds criminal or civil cases",
                    id.0
                ));
            }
            if c.used > c.capacity() && c.level == CourtLevel::Constitutional {
                e.push(format!("court {} decided beyond its capacity", id.0));
            }
        }
        for (id, r) in &self.rules {
            if *id != r.id || id.0 == 0 || id.0 >= self.next_rule {
                e.push(format!("rule {} id", id.0));
            }
            if r.restricts.is_empty() {
                e.push(format!("rule {} restricts nothing", id.0));
            }
            if (r.status == RuleStatus::InForce) != r.ended.is_none() {
                e.push(format!("rule {} end year", id.0));
            }
            if r.status == RuleStatus::Annulled
                && !self
                    .decisions
                    .iter()
                    .any(|d| d.rule == *id && d.verdict == Verdict::Annulled)
            {
                e.push(format!("rule {} annulled without a decision", id.0));
            }
        }
        for (id, c) in &self.cases {
            if *id != c.id || id.0 == 0 || id.0 >= self.next_case {
                e.push(format!("case {} id", id.0));
            }
            if !self.rules.contains_key(&c.rule) {
                e.push(format!("case {} rule", id.0));
            }
            if self
                .courts
                .get(&c.court)
                .is_some_and(|k| k.level != CourtLevel::Constitutional)
            {
                e.push(format!("case {} is not at a constitutional court", id.0));
            }
            if (c.verdict == Verdict::Pending) != c.decided.is_none() {
                e.push(format!("case {} decision year", id.0));
            }
            let decided = self.decisions.iter().filter(|d| d.case == *id).count();
            if decided != usize::from(c.verdict != Verdict::Pending) {
                e.push(format!("case {} decisions", id.0));
            }
        }
        for d in &self.decisions {
            if d.verdict == Verdict::Pending || !self.cases.contains_key(&d.case) {
                e.push(format!("decision of case {}", d.case.0));
            }
            if (d.verdict == Verdict::Annulled) == d.violated.is_empty() {
                e.push(format!("decision of case {} reasons", d.case.0));
            }
        }
        for (id, a) in &self.agencies {
            if *id != a.id || id.0 == 0 || id.0 >= self.next_agency || a.officers > MAX_OFFICERS {
                e.push(format!("agency {}", id.0));
            }
        }
        for (id, g) in &self.groups {
            if *id != g.id || id.0 == 0 || id.0 >= self.next_group || g.data.people > MAX_PEOPLE {
                e.push(format!("group {}", id.0));
            }
            if check_social(&g.data.social).is_err() {
                e.push(format!("group {} social factors", id.0));
            }
        }
        e
    }
}

/// The domain for the core runtime.
pub struct JusticeDomain;

impl Domain for JusticeDomain {
    const SCHEMA_ID: &'static str = "kod.justice";
    const SCHEMA_VERSION: u32 = 1;
    type State = JusticeState;
    type Command = JusticeCommand;
    type Event = JusticeEvent;
    type Query = JusticeQuery;
    type Answer = JusticeAnswer;

    fn validate(
        state: &JusticeState,
        _actor: ActorId,
        c: &JusticeCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut JusticeState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &JusticeCommand,
        events: &mut Vec<JusticeEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &JusticeState, q: &JusticeQuery) -> JusticeAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Load { criminal, civil });
struct_codec!(Court {
    id,
    name,
    level,
    houses,
    judges,
    pending,
    filed,
    decided,
    used
});
struct_codec!(Right {
    kind,
    status,
    since
});
struct_codec!(Rule {
    id,
    name,
    restricts,
    enacted,
    status,
    ended
});
struct_codec!(Case {
    id,
    rule,
    court,
    filed,
    verdict,
    decided
});
struct_codec!(LegalDecision {
    case,
    rule,
    court,
    year,
    verdict,
    violated
});
struct_codec!(PoliceAgency { id, name, officers });
struct_codec!(Social {
    unemployment,
    poverty,
    youth,
    urban
});
struct_codec!(GroupDraft {
    name,
    culture,
    religion,
    people,
    social
});
struct_codec!(Group { id, data, offences });
struct_codec!(YearReport {
    year,
    offences,
    solved,
    filed,
    decided,
    appealed,
    unheard,
    clearance
});
struct_codec!(JusticeState {
    year,
    mode,
    courts,
    rights,
    rules,
    cases,
    decisions,
    agencies,
    groups,
    appeal_rate,
    unheard,
    last,
    next_court,
    next_rule,
    next_case,
    next_agency,
    next_group
});
variant_codec!(JusticeCommand {
    0 => SetMode { mode },
    1 => AddCourt { name, level, houses, judges },
    2 => SetJudges { court, judges },
    3 => SetRight { right, status },
    4 => EnactRule { name, restricts },
    5 => RepealRule { rule },
    6 => Challenge { rule },
    7 => AddAgency { name, officers },
    8 => SetOfficers { agency, officers },
    9 => AddGroup { group },
    10 => SetSocial { group, social },
    11 => SetAppealRate { permille },
    12 => SyncYear { year },
    13 => AdvanceYear { seed },
});
variant_codec!(JusticeEvent {
    0 => ModeChanged { mode },
    1 => CourtChanged { court },
    2 => RightChanged { right },
    3 => RuleChanged { rule },
    4 => CaseFiled { case },
    5 => CaseDecided { case, verdict },
    6 => PoliceChanged { agency },
    7 => GroupChanged { group },
    8 => LawChanged {},
    9 => YearChanged { year },
    10 => YearSimulated { year },
});

// --- seed fixture -------------------------------------------------------------------

/// Fictional example state in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> JusticeState {
    seed_fixture_at(1936)
}

/// Seed of the fixture's simulated year.
pub fn fixture_seed(year: Year) -> u64 {
    0x7057_1CE0 ^ (year as i64 as u64)
}

/// Fictional example judiciary in `year` (the numbers are invented, not
/// historical): local courts, appeal courts and, from 1920 under realism, a
/// constitutional court; three rules, one of which restricts the guaranteed
/// freedom of assembly; a police agency and four population groups of
/// 6.76 million people. The year before `year` is simulated once.
pub fn seed_fixture_at(year: Year) -> JusticeState {
    let start = year.saturating_sub(1).max(*YEAR_RANGE.start());
    let mut s = JusticeState::new(start);
    let run = |s: &mut JusticeState, c: JusticeCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    let courts: [(&str, CourtLevel, u32, u32); 3] = [
        ("Bezirksgerichte", CourtLevel::Local, 72, 440),
        ("Landesgerichte", CourtLevel::Appeal, 11, 130),
        ("Verfassungsgerichtshof", CourtLevel::Constitutional, 1, 14),
    ];
    for (name, level, houses, judges) in courts {
        if level == CourtLevel::Constitutional && start < CONSTITUTIONAL_COURT_SINCE {
            continue;
        }
        run(
            &mut s,
            JusticeCommand::AddCourt {
                name: name.into(),
                level,
                houses,
                judges,
            },
        );
    }
    for (right, status) in [
        (RightKind::Speech, RightStatus::Restricted),
        (RightKind::Privacy, RightStatus::Restricted),
    ] {
        run(&mut s, JusticeCommand::SetRight { right, status });
    }
    // Rules enacted before the start, oldest first.
    let rules: [(&str, RightKind, Year); 3] = [
        ("Meldegesetz", RightKind::Privacy, 20),
        ("Pressegesetz", RightKind::Speech, 14),
        ("Versammlungsverordnung", RightKind::Assembly, 3),
    ];
    for (name, right, ago) in rules {
        s.year = year.saturating_sub(ago).max(*YEAR_RANGE.start());
        run(
            &mut s,
            JusticeCommand::EnactRule {
                name: name.into(),
                restricts: vec![right],
            },
        );
    }
    s.year = start;
    run(
        &mut s,
        JusticeCommand::AddAgency {
            name: "Bundespolizei".into(),
            officers: 15_800,
        },
    );
    let groups: [(&str, &str, &str, u64, [u16; 4]); 4] = [
        (
            "Hauptstadt",
            "Aurelisch",
            "Sonnenkirche",
            1_900_000,
            [90, 120, 230, 1000],
        ),
        (
            "Nordprovinz",
            "Aurelisch",
            "Sonnenkirche",
            1_700_000,
            [70, 150, 210, 350],
        ),
        (
            "Südprovinz",
            "Vargisch",
            "Mondgemeinde",
            1_600_000,
            [110, 200, 240, 300],
        ),
        (
            "Ostprovinz",
            "Vargisch",
            "Sonnenkirche",
            1_560_000,
            [130, 180, 220, 450],
        ),
    ];
    for (name, culture, religion, people, f) in groups {
        run(
            &mut s,
            JusticeCommand::AddGroup {
                group: GroupDraft {
                    name: name.into(),
                    culture: culture.into(),
                    religion: religion.into(),
                    people,
                    social: Social {
                        unemployment: f[0],
                        poverty: f[1],
                        youth: f[2],
                        urban: f[3],
                    },
                },
            },
        );
    }
    run(&mut s, JusticeCommand::SetAppealRate { permille: 80 });
    if start < year {
        run(
            &mut s,
            JusticeCommand::AdvanceYear {
                seed: fixture_seed(year),
            },
        );
    }
    s
}
