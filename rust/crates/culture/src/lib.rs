//! F-20 culture, religion and language (#30).
//!
//! - **Culture, Language, Religion**: freely defined by name. A culture
//!   carries traditions (names only). None of them carries a performance
//!   value: the model never gives a group a fixed bonus or malus.
//! - **AffiliationShare** (Zugehörigkeitsanteil): per region, the share of
//!   the people (per mille) who belong to a culture, speak a language or
//!   follow a religion. Membership is multiple: culture and language shares
//!   of a region may add up to more than 1000 (a person may hold two
//!   cultures or speak two languages). Religion shares add up to at most
//!   1000; the rest belongs to no religion.
//! - **Process** (Prozess): shares change only through traceable processes,
//!   never by a direct edit after the census of a region: assimilation
//!   (culture A to B), language acquisition (adds a language), language
//!   shift (language A to B) and conversion (religion A to B or to none).
//!   Every simulated year writes one [`Step`] per active process with the
//!   moved per mille, so each change of identity can be traced.
//! - **Rates** depend only on the process rate, institutions of the target
//!   and of the source in the region (members per inhabitant), the policy
//!   (state religion, religious freedom, official languages) and a seeded
//!   swing of ±[`SWING`] %. See [`effective_rate`].
//! - **Institution**: schools (language), places of worship (religion) and
//!   cultural associations (culture) with members in a region.
//! - **Holiday**: a named date of a culture, a religion or the state.
//! - **Policy**: religious freedom (free, tolerated, state church,
//!   suppressed), a state religion and official languages. Under
//!   suppression, conversions to and places of worship of other religions
//!   than the state religion are refused.
//! - **Realism** caps a process rate at [`REALISM_MAX_RATE`] ‰ per year
//!   (identities change slowly); **sandbox** allows up to 1000 ‰.
//!
//! The rates are game constants, not historical data. Stable tags (C ABI
//! and saves): affiliation kinds 0..=2, institution kinds 0..=2, freedom
//! 0..=3, process kinds 0..=3, process statuses 0..=2, modes 0..=1.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Culture identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CultureId(pub u32);
/// Language identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LanguageId(pub u32);
/// Religion identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReligionId(pub u32);
/// Institution identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstitutionId(pub u32);
/// Holiday identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HolidayId(pub u32);
/// Region identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(pub u32);
/// Process identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProcessId(pub u32);
/// Calendar year (negative = BCE).
pub type Year = i32;

/// Longest name in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Most cultures, languages, religions, institutions, holidays, regions or processes.
pub const MAX_ENTITIES: usize = 1000;
/// Most traditions of one culture.
pub const MAX_TRADITIONS: usize = 20;
/// Most process steps kept (the oldest are dropped).
pub const MAX_STEPS: usize = 100_000;
/// Most people of one region.
pub const MAX_PEOPLE: u64 = 10_000_000_000;
/// Highest process rate under realism, per mille per year.
pub const REALISM_MAX_RATE: u16 = 50;
/// Highest process rate under sandbox, per mille per year.
pub const MAX_RATE: u16 = 1000;
/// Seeded swing of a process rate in percent (±).
pub const SWING: u64 = 10;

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
id_codec!(
    CultureId,
    LanguageId,
    ReligionId,
    InstitutionId,
    HolidayId,
    RegionId,
    ProcessId
);

tagged_enum!(
    /// What an affiliation refers to.
    AffKind {
        /// A culture.
        Culture = 0,
        /// A language.
        Language = 1,
        /// A religion.
        Religion = 2,
    }
);
tagged_enum!(
    /// Kind of an institution and the affiliation it serves.
    InstitutionKind {
        /// School teaching a language.
        School = 0,
        /// Place of worship of a religion.
        Worship = 1,
        /// Cultural association of a culture.
        Association = 2,
    }
);
tagged_enum!(
    /// Religious freedom.
    Freedom {
        /// Every religion may be practised and joined.
        Free = 0,
        /// Every religion is tolerated; a state religion may exist.
        Tolerated = 1,
        /// A state church is favoured.
        StateChurch = 2,
        /// Only the state religion may grow.
        Suppressed = 3,
    }
);
tagged_enum!(
    /// Kind of a process.
    ProcessKind {
        /// People of culture `from` take culture `to` and leave `from`.
        Assimilation = 0,
        /// People learn language `to` in addition to their languages.
        Acquisition = 1,
        /// Speakers of language `from` change to language `to`.
        Shift = 2,
        /// Followers of religion `from` convert to `to` (0: to no religion).
        Conversion = 3,
    }
);
tagged_enum!(
    /// State of a process.
    ProcessStatus {
        /// Runs every simulated year.
        Active = 0,
        /// Nothing left to move.
        Completed = 1,
        /// Stopped by command.
        Stopped = 2,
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

impl Freedom {
    /// Religious freedom indicator in per mille.
    pub fn score(self) -> u64 {
        match self {
            Self::Free => 1000,
            Self::Tolerated => 700,
            Self::StateChurch => 450,
            Self::Suppressed => 100,
        }
    }
}

impl InstitutionKind {
    /// The affiliation kind the institution serves.
    pub fn serves(self) -> AffKind {
        match self {
            Self::School => AffKind::Language,
            Self::Worship => AffKind::Religion,
            Self::Association => AffKind::Culture,
        }
    }
}

impl ProcessKind {
    /// The affiliation kind the process moves.
    pub fn moves(self) -> AffKind {
        match self {
            Self::Assimilation => AffKind::Culture,
            Self::Acquisition | Self::Shift => AffKind::Language,
            Self::Conversion => AffKind::Religion,
        }
    }
}

/// A culture, language or religion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Affiliation {
    /// Kind.
    pub kind: AffKind,
    /// Id of the culture, language or religion.
    pub id: u32,
}

impl Affiliation {
    /// A culture.
    pub fn culture(id: CultureId) -> Self {
        Self {
            kind: AffKind::Culture,
            id: id.0,
        }
    }
    /// A language.
    pub fn language(id: LanguageId) -> Self {
        Self {
            kind: AffKind::Language,
            id: id.0,
        }
    }
    /// A religion.
    pub fn religion(id: ReligionId) -> Self {
        Self {
            kind: AffKind::Religion,
            id: id.0,
        }
    }
}

/// An affiliation and its share of a region's people (AffiliationShare).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffiliationShare {
    /// Culture, language or religion.
    pub of: Affiliation,
    /// Per mille of the people.
    pub permille: u16,
}

/// A culture with its traditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Culture {
    /// Id.
    pub id: CultureId,
    /// Name.
    pub name: String,
    /// Traditions (names only).
    pub traditions: Vec<String>,
    /// Year of definition.
    pub defined: Year,
}

/// A language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    /// Id.
    pub id: LanguageId,
    /// Name.
    pub name: String,
    /// Year of definition.
    pub defined: Year,
}

/// A religion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Religion {
    /// Id.
    pub id: ReligionId,
    /// Name.
    pub name: String,
    /// Year of definition.
    pub defined: Year,
}

/// An institution of a culture, language or religion in a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Institution {
    /// Id.
    pub id: InstitutionId,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: InstitutionKind,
    /// Region.
    pub region: RegionId,
    /// Served affiliation (its kind matches the institution kind).
    pub of: Affiliation,
    /// Members or pupils.
    pub members: u64,
    /// Year of foundation.
    pub founded: Year,
    /// Year of closure.
    pub closed: Option<Year>,
}

/// A holiday.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    /// Id.
    pub id: HolidayId,
    /// Name.
    pub name: String,
    /// Month 1..=12.
    pub month: u8,
    /// Day of the month.
    pub day: u8,
    /// Culture or religion of the holiday; none: a state holiday.
    pub of: Option<Affiliation>,
}

/// A region with its people and affiliation shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Id.
    pub id: RegionId,
    /// Name.
    pub name: String,
    /// People.
    pub people: u64,
    /// Shares per affiliation in per mille.
    pub shares: BTreeMap<Affiliation, u16>,
}

impl Region {
    /// Share of an affiliation in per mille.
    pub fn share(&self, of: Affiliation) -> u16 {
        self.shares.get(&of).copied().unwrap_or(0)
    }
    /// Sum of the shares of a kind in per mille.
    pub fn sum(&self, kind: AffKind) -> u64 {
        self.shares
            .iter()
            .filter(|(a, _)| a.kind == kind)
            .map(|(_, v)| u64::from(*v))
            .sum()
    }
}

/// A process that changes affiliation shares in a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    /// Id.
    pub id: ProcessId,
    /// Region.
    pub region: RegionId,
    /// Kind.
    pub kind: ProcessKind,
    /// Source id (0 for an acquisition).
    pub from: u32,
    /// Target id (0 for a conversion to no religion).
    pub to: u32,
    /// Base rate in per mille per year.
    pub rate: u16,
    /// Year it started.
    pub started: Year,
    /// State.
    pub status: ProcessStatus,
    /// Year it completed or stopped.
    pub ended: Option<Year>,
    /// Per mille moved so far.
    pub moved: u32,
}

impl Process {
    /// Source affiliation, if any.
    pub fn source(&self) -> Option<Affiliation> {
        (self.from != 0).then_some(Affiliation {
            kind: self.kind.moves(),
            id: self.from,
        })
    }
    /// Target affiliation, if any.
    pub fn target(&self) -> Option<Affiliation> {
        (self.to != 0).then_some(Affiliation {
            kind: self.kind.moves(),
            id: self.to,
        })
    }
}

/// One year of one process (the trace of a change of identity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Simulated year.
    pub year: Year,
    /// Process.
    pub process: ProcessId,
    /// Effective rate in per mille.
    pub rate: u16,
    /// Per mille of the region's people moved.
    pub moved: u16,
}

/// Policy on religion and language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    /// Religious freedom.
    pub freedom: Freedom,
    /// State religion.
    pub state_religion: Option<ReligionId>,
    /// Official languages.
    pub official: Vec<LanguageId>,
}

/// Indicators in per mille.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Indicators {
    /// I: cultural diversity (1000 − Herfindahl index of the culture shares).
    pub diversity: u64,
    /// II: multilingualism (people speaking at least two languages, lower bound).
    pub multilingual: u64,
    /// III: religious freedom.
    pub freedom: u64,
    /// IV: integration (people speaking an official language, lower bound).
    pub integration: u64,
}

/// State of the domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CultureState {
    /// Current year.
    pub year: Year,
    /// Rule set.
    pub mode: Mode,
    /// Cultures.
    pub cultures: BTreeMap<CultureId, Culture>,
    /// Languages.
    pub languages: BTreeMap<LanguageId, Language>,
    /// Religions.
    pub religions: BTreeMap<ReligionId, Religion>,
    /// Institutions.
    pub institutions: BTreeMap<InstitutionId, Institution>,
    /// Holidays.
    pub holidays: BTreeMap<HolidayId, Holiday>,
    /// Regions.
    pub regions: BTreeMap<RegionId, Region>,
    /// Processes.
    pub processes: BTreeMap<ProcessId, Process>,
    /// Process steps, oldest first.
    pub steps: Vec<Step>,
    /// Policy.
    pub policy: Policy,
    /// Next culture id.
    pub next_culture: u32,
    /// Next language id.
    pub next_language: u32,
    /// Next religion id.
    pub next_religion: u32,
    /// Next institution id.
    pub next_institution: u32,
    /// Next holiday id.
    pub next_holiday: u32,
    /// Next region id.
    pub next_region: u32,
    /// Next process id.
    pub next_process: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CultureCommand {
    /// Switch realism or sandbox.
    SetMode {
        /// Mode.
        mode: Mode,
    },
    /// Define a culture.
    AddCulture {
        /// Name.
        name: String,
        /// Traditions.
        traditions: Vec<String>,
    },
    /// Add a tradition to a culture.
    AddTradition {
        /// Culture.
        culture: CultureId,
        /// Name.
        name: String,
    },
    /// Define a language.
    AddLanguage {
        /// Name.
        name: String,
    },
    /// Define a religion.
    AddReligion {
        /// Name.
        name: String,
    },
    /// Rename a culture, language or religion.
    Rename {
        /// Affiliation.
        of: Affiliation,
        /// New name.
        name: String,
    },
    /// Add a region with its census (the only direct setting of shares).
    AddRegion {
        /// Name.
        name: String,
        /// People.
        people: u64,
        /// Shares.
        shares: Vec<AffiliationShare>,
    },
    /// Change the people of a region (shares stay).
    SetPeople {
        /// Region.
        region: RegionId,
        /// People.
        people: u64,
    },
    /// Start a process.
    StartProcess {
        /// Region.
        region: RegionId,
        /// Kind.
        kind: ProcessKind,
        /// Source id (0 for an acquisition).
        from: u32,
        /// Target id (0: conversion to no religion).
        to: u32,
        /// Rate in per mille per year.
        rate: u16,
    },
    /// Change the base rate of an active process.
    SetRate {
        /// Process.
        process: ProcessId,
        /// Rate in per mille per year.
        rate: u16,
    },
    /// Stop an active process.
    StopProcess {
        /// Process.
        process: ProcessId,
    },
    /// Found an institution.
    FoundInstitution {
        /// Name.
        name: String,
        /// Kind.
        kind: InstitutionKind,
        /// Region.
        region: RegionId,
        /// Served culture, language or religion id.
        of: u32,
        /// Members.
        members: u64,
    },
    /// Change the members of an open institution.
    SetMembers {
        /// Institution.
        institution: InstitutionId,
        /// Members.
        members: u64,
    },
    /// Close an open institution.
    CloseInstitution {
        /// Institution.
        institution: InstitutionId,
    },
    /// Add a holiday.
    AddHoliday {
        /// Name.
        name: String,
        /// Month 1..=12.
        month: u8,
        /// Day.
        day: u8,
        /// Culture or religion; none: state holiday.
        of: Option<Affiliation>,
    },
    /// Remove a holiday.
    RemoveHoliday {
        /// Holiday.
        holiday: HolidayId,
    },
    /// Set religious freedom.
    SetFreedom {
        /// Freedom.
        freedom: Freedom,
    },
    /// Set or clear the state religion.
    SetStateReligion {
        /// Religion.
        religion: Option<ReligionId>,
    },
    /// Make a language official or not.
    SetOfficial {
        /// Language.
        language: LanguageId,
        /// Official.
        official: bool,
    },
    /// Move to a year without simulating the years between.
    SyncYear {
        /// Year.
        year: Year,
    },
    /// Simulate one year: every active process moves shares.
    AdvanceYear {
        /// Seed of the swing.
        seed: u64,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CultureEvent {
    /// Mode changed.
    ModeChanged {
        /// Mode.
        mode: Mode,
    },
    /// A culture, language or religion was defined or changed.
    AffiliationChanged {
        /// Affiliation.
        of: Affiliation,
    },
    /// Region added or changed.
    RegionChanged {
        /// Region.
        region: RegionId,
    },
    /// Process started, changed, stopped or completed.
    ProcessChanged {
        /// Process.
        process: ProcessId,
        /// State.
        status: ProcessStatus,
    },
    /// Institution founded, changed or closed.
    InstitutionChanged {
        /// Institution.
        institution: InstitutionId,
    },
    /// Holiday added or removed.
    HolidayChanged {
        /// Holiday.
        holiday: HolidayId,
    },
    /// Policy changed.
    PolicyChanged {},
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
pub enum CultureQuery {
    /// Indicators.
    Indicators,
    /// National shares of a kind, largest first.
    National {
        /// Kind.
        kind: AffKind,
    },
    /// Consistency check.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CultureAnswer {
    /// See [`CultureQuery::Indicators`].
    Indicators(Indicators),
    /// See [`CultureQuery::National`].
    National(Vec<AffiliationShare>),
    /// See [`CultureQuery::Check`].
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

fn check_year(y: Year) -> Result<(), CommandError> {
    if !YEAR_RANGE.contains(&y) {
        return Err(invalid("year out of range"));
    }
    Ok(())
}

/// Days of a month (February with 29 days: a holiday may fall on 29 February).
pub fn days_in_month(month: u8) -> u8 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    }
}

/// Effective rate of a process in per mille per year, before the swing.
///
/// `rate × factor / 100`, factor = 100 + target support / 10 (institutions
/// of the target: members per mille of the region, at most +100)
/// − source support / 20 (at most −50) + policy (conversion to the state
/// religion: +50 under a state church, +100 under suppression; a language
/// acquisition or shift to an official language: +25). Only these factors
/// count: no culture, language or religion has a fixed value of its own.
pub fn effective_rate(rate: u16, target_support: u64, source_support: u64, policy: u64) -> u64 {
    let factor = (100 + target_support.min(1000) / 10 + policy)
        .saturating_sub(source_support.min(1000) / 20);
    (u64::from(rate) * factor / 100).min(1000)
}

impl CultureState {
    /// Empty state in `year`: no affiliations, tolerated religion, no
    /// official language.
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            cultures: BTreeMap::new(),
            languages: BTreeMap::new(),
            religions: BTreeMap::new(),
            institutions: BTreeMap::new(),
            holidays: BTreeMap::new(),
            regions: BTreeMap::new(),
            processes: BTreeMap::new(),
            steps: Vec::new(),
            policy: Policy {
                freedom: Freedom::Tolerated,
                state_religion: None,
                official: Vec::new(),
            },
            next_culture: 1,
            next_language: 1,
            next_religion: 1,
            next_institution: 1,
            next_holiday: 1,
            next_region: 1,
            next_process: 1,
        }
    }

    /// Whether an affiliation exists.
    pub fn exists(&self, of: Affiliation) -> bool {
        match of.kind {
            AffKind::Culture => self.cultures.contains_key(&CultureId(of.id)),
            AffKind::Language => self.languages.contains_key(&LanguageId(of.id)),
            AffKind::Religion => self.religions.contains_key(&ReligionId(of.id)),
        }
    }

    /// Name of an affiliation ("" if unknown).
    pub fn name(&self, of: Affiliation) -> &str {
        match of.kind {
            AffKind::Culture => self
                .cultures
                .get(&CultureId(of.id))
                .map(|c| c.name.as_str()),
            AffKind::Language => self
                .languages
                .get(&LanguageId(of.id))
                .map(|c| c.name.as_str()),
            AffKind::Religion => self
                .religions
                .get(&ReligionId(of.id))
                .map(|c| c.name.as_str()),
        }
        .unwrap_or("")
    }

    fn name_taken(&self, kind: AffKind, name: &str, except: u32) -> bool {
        match kind {
            AffKind::Culture => self
                .cultures
                .values()
                .any(|c| c.name == name && c.id.0 != except),
            AffKind::Language => self
                .languages
                .values()
                .any(|c| c.name == name && c.id.0 != except),
            AffKind::Religion => self
                .religions
                .values()
                .any(|c| c.name == name && c.id.0 != except),
        }
    }

    /// People of all regions.
    pub fn people(&self) -> u64 {
        self.regions.values().map(|r| r.people).sum()
    }

    /// National share of an affiliation in per mille (people-weighted).
    pub fn national(&self, of: Affiliation) -> u64 {
        let people = self.people();
        if people == 0 {
            return 0;
        }
        let sum: u128 = self
            .regions
            .values()
            .map(|r| u128::from(r.people) * u128::from(r.share(of)))
            .sum();
        (sum / u128::from(people)) as u64
    }

    /// National shares of every defined affiliation of a kind, largest first
    /// (ties by id).
    pub fn national_shares(&self, kind: AffKind) -> Vec<AffiliationShare> {
        let ids: Vec<u32> = match kind {
            AffKind::Culture => self.cultures.keys().map(|k| k.0).collect(),
            AffKind::Language => self.languages.keys().map(|k| k.0).collect(),
            AffKind::Religion => self.religions.keys().map(|k| k.0).collect(),
        };
        let mut v: Vec<AffiliationShare> = ids
            .into_iter()
            .map(|id| {
                let of = Affiliation { kind, id };
                AffiliationShare {
                    of,
                    permille: self.national(of).min(1000) as u16,
                }
            })
            .collect();
        v.sort_by(|a, b| b.permille.cmp(&a.permille).then(a.of.id.cmp(&b.of.id)));
        v
    }

    fn weighted(&self, f: impl Fn(&Region) -> u64) -> u64 {
        let people = self.people();
        if people == 0 {
            return 0;
        }
        let sum: u128 = self
            .regions
            .values()
            .map(|r| u128::from(r.people) * u128::from(f(r).min(1000)))
            .sum();
        (sum / u128::from(people)) as u64
    }

    /// Indicators I–IV.
    pub fn indicators(&self) -> Indicators {
        let shares = self.national_shares(AffKind::Culture);
        let total: u64 = shares.iter().map(|s| u64::from(s.permille)).sum();
        let diversity = if total == 0 {
            0
        } else {
            let hhi: u64 = shares
                .iter()
                .map(|s| {
                    let n = u64::from(s.permille) * 1000 / total;
                    n * n
                })
                .sum::<u64>()
                / 1000;
            1000 - hhi.min(1000)
        };
        let multilingual = self.weighted(|r| r.sum(AffKind::Language).saturating_sub(1000));
        let integration = self.weighted(|r| {
            self.policy
                .official
                .iter()
                .map(|l| u64::from(r.share(Affiliation::language(*l))))
                .max()
                .unwrap_or(0)
        });
        Indicators {
            diversity,
            multilingual,
            freedom: self.policy.freedom.score(),
            integration,
        }
    }

    /// Members of open institutions serving `of` in a region, per mille of
    /// its people (at most 1000).
    pub fn support(&self, region: RegionId, of: Affiliation) -> u64 {
        let Some(r) = self.regions.get(&region) else {
            return 0;
        };
        if r.people == 0 {
            return 0;
        }
        let members: u64 = self
            .institutions
            .values()
            .filter(|i| i.region == region && i.of == of && i.closed.is_none())
            .map(|i| i.members)
            .sum();
        (u128::from(members) * 1000 / u128::from(r.people)).min(1000) as u64
    }

    /// Policy bonus of a process in percent points.
    pub fn policy_bonus(&self, p: &Process) -> u64 {
        match p.kind {
            ProcessKind::Conversion
                if p.to != 0 && self.policy.state_religion == Some(ReligionId(p.to)) =>
            {
                match self.policy.freedom {
                    Freedom::StateChurch => 50,
                    Freedom::Suppressed => 100,
                    _ => 0,
                }
            }
            ProcessKind::Acquisition | ProcessKind::Shift
                if self.policy.official.contains(&LanguageId(p.to)) =>
            {
                25
            }
            _ => 0,
        }
    }

    /// Effective rate of a process (see [`effective_rate`]).
    pub fn rate_of(&self, p: &Process) -> u64 {
        let target = p.target().map_or(0, |a| self.support(p.region, a));
        let source = p.source().map_or(0, |a| self.support(p.region, a));
        effective_rate(p.rate, target, source, self.policy_bonus(p))
    }

    /// Highest rate the mode allows.
    pub fn max_rate(&self) -> u16 {
        match self.mode {
            Mode::Realism => REALISM_MAX_RATE,
            Mode::Sandbox => MAX_RATE,
        }
    }

    /// Active processes.
    pub fn active(&self) -> usize {
        self.processes
            .values()
            .filter(|p| p.status == ProcessStatus::Active)
            .count()
    }

    fn check_rate(&self, rate: u16) -> Result<(), CommandError> {
        if rate == 0 || rate > MAX_RATE {
            return Err(invalid("rate must be 1..=1000 per mille per year"));
        }
        if rate > self.max_rate() {
            return Err(conflict(
                "realism: a process moves at most 50 per mille per year",
            ));
        }
        Ok(())
    }

    fn region(&self, id: RegionId) -> Result<&Region, CommandError> {
        self.regions
            .get(&id)
            .ok_or_else(|| unknown("unknown region"))
    }

    fn suppressed(&self, religion: u32) -> bool {
        self.policy.freedom == Freedom::Suppressed
            && self.policy.state_religion != Some(ReligionId(religion))
    }

    /// Validate a command.
    pub fn validate(&self, c: &CultureCommand) -> Result<(), CommandError> {
        match c {
            CultureCommand::SetMode { .. } => Ok(()),
            CultureCommand::AddCulture { name, traditions } => {
                check_text(name)?;
                if self.cultures.len() >= MAX_ENTITIES {
                    return Err(conflict("too many cultures"));
                }
                if self.name_taken(AffKind::Culture, name, 0) {
                    return Err(conflict("name already used"));
                }
                if traditions.len() > MAX_TRADITIONS {
                    return Err(invalid("too many traditions"));
                }
                for t in traditions {
                    check_text(t)?;
                }
                Ok(())
            }
            CultureCommand::AddTradition { culture, name } => {
                check_text(name)?;
                let c = self
                    .cultures
                    .get(culture)
                    .ok_or_else(|| unknown("unknown culture"))?;
                if c.traditions.len() >= MAX_TRADITIONS {
                    return Err(conflict("too many traditions"));
                }
                if c.traditions.contains(name) {
                    return Err(conflict("tradition listed twice"));
                }
                Ok(())
            }
            CultureCommand::AddLanguage { name } | CultureCommand::AddReligion { name } => {
                check_text(name)?;
                let (kind, n) = if matches!(c, CultureCommand::AddLanguage { .. }) {
                    (AffKind::Language, self.languages.len())
                } else {
                    (AffKind::Religion, self.religions.len())
                };
                if n >= MAX_ENTITIES {
                    return Err(conflict("too many entries"));
                }
                if self.name_taken(kind, name, 0) {
                    return Err(conflict("name already used"));
                }
                Ok(())
            }
            CultureCommand::Rename { of, name } => {
                check_text(name)?;
                if !self.exists(*of) {
                    return Err(unknown("unknown culture, language or religion"));
                }
                if self.name_taken(of.kind, name, of.id) {
                    return Err(conflict("name already used"));
                }
                Ok(())
            }
            CultureCommand::AddRegion {
                name,
                people,
                shares,
            } => {
                check_text(name)?;
                if self.regions.len() >= MAX_ENTITIES {
                    return Err(conflict("too many regions"));
                }
                if *people > MAX_PEOPLE {
                    return Err(invalid("people must be at most 10 000 000 000"));
                }
                let mut seen = Vec::new();
                let mut religion = 0u64;
                for s in shares {
                    if !self.exists(s.of) {
                        return Err(unknown("unknown culture, language or religion"));
                    }
                    if s.permille > 1000 {
                        return Err(invalid("a share is at most 1000 per mille"));
                    }
                    if seen.contains(&s.of) {
                        return Err(invalid("affiliation listed twice"));
                    }
                    seen.push(s.of);
                    if s.of.kind == AffKind::Religion {
                        religion += u64::from(s.permille);
                    }
                }
                if religion > 1000 {
                    return Err(invalid("religion shares add up to at most 1000 per mille"));
                }
                Ok(())
            }
            CultureCommand::SetPeople { region, people } => {
                self.region(*region)?;
                if *people > MAX_PEOPLE {
                    return Err(invalid("people must be at most 10 000 000 000"));
                }
                Ok(())
            }
            CultureCommand::StartProcess {
                region,
                kind,
                from,
                to,
                rate,
            } => {
                let r = self.region(*region)?;
                if self.processes.len() >= MAX_ENTITIES {
                    return Err(conflict("too many processes"));
                }
                self.check_rate(*rate)?;
                let k = kind.moves();
                let exists = |id: u32| self.exists(Affiliation { kind: k, id });
                match kind {
                    ProcessKind::Acquisition => {
                        if *from != 0 {
                            return Err(invalid("an acquisition has no source"));
                        }
                    }
                    _ => {
                        if !exists(*from) {
                            return Err(unknown("unknown source"));
                        }
                    }
                }
                let to_none = *kind == ProcessKind::Conversion && *to == 0;
                if !to_none && !exists(*to) {
                    return Err(unknown("unknown target"));
                }
                if from == to {
                    return Err(invalid("source and target are the same"));
                }
                if *kind == ProcessKind::Acquisition {
                    if r.share(Affiliation { kind: k, id: *to }) >= 1000 {
                        return Err(conflict("everybody speaks the language already"));
                    }
                } else if r.share(Affiliation { kind: k, id: *from }) == 0 {
                    return Err(conflict("nobody in the region holds the source"));
                }
                if *kind == ProcessKind::Conversion && *to != 0 && self.suppressed(*to) {
                    return Err(conflict(
                        "religious freedom: only the state religion may grow",
                    ));
                }
                if self.processes.values().any(|p| {
                    p.status == ProcessStatus::Active
                        && p.region == *region
                        && p.kind == *kind
                        && p.from == *from
                        && p.to == *to
                }) {
                    return Err(conflict("the same process is already active"));
                }
                Ok(())
            }
            CultureCommand::SetRate { process, rate } => {
                let p = self
                    .processes
                    .get(process)
                    .ok_or_else(|| unknown("unknown process"))?;
                if p.status != ProcessStatus::Active {
                    return Err(conflict("the process is not active"));
                }
                self.check_rate(*rate)
            }
            CultureCommand::StopProcess { process } => {
                let p = self
                    .processes
                    .get(process)
                    .ok_or_else(|| unknown("unknown process"))?;
                if p.status != ProcessStatus::Active {
                    return Err(conflict("the process is not active"));
                }
                Ok(())
            }
            CultureCommand::FoundInstitution {
                name,
                kind,
                region,
                of,
                members,
            } => {
                check_text(name)?;
                let r = self.region(*region)?;
                if self.institutions.len() >= MAX_ENTITIES {
                    return Err(conflict("too many institutions"));
                }
                if !self.exists(Affiliation {
                    kind: kind.serves(),
                    id: *of,
                }) {
                    return Err(unknown("unknown culture, language or religion"));
                }
                if *members > r.people {
                    return Err(invalid("members must not exceed the people of the region"));
                }
                if *kind == InstitutionKind::Worship && self.suppressed(*of) {
                    return Err(conflict(
                        "religious freedom: only the state religion may open places of worship",
                    ));
                }
                Ok(())
            }
            CultureCommand::SetMembers {
                institution,
                members,
            } => {
                let i = self
                    .institutions
                    .get(institution)
                    .ok_or_else(|| unknown("unknown institution"))?;
                if i.closed.is_some() {
                    return Err(conflict("the institution is closed"));
                }
                if *members > self.region(i.region)?.people {
                    return Err(invalid("members must not exceed the people of the region"));
                }
                Ok(())
            }
            CultureCommand::CloseInstitution { institution } => {
                let i = self
                    .institutions
                    .get(institution)
                    .ok_or_else(|| unknown("unknown institution"))?;
                if i.closed.is_some() {
                    return Err(conflict("the institution is closed"));
                }
                Ok(())
            }
            CultureCommand::AddHoliday {
                name,
                month,
                day,
                of,
            } => {
                check_text(name)?;
                if self.holidays.len() >= MAX_ENTITIES {
                    return Err(conflict("too many holidays"));
                }
                if *day == 0 || *day > days_in_month(*month) {
                    return Err(invalid("date must be a valid day and month"));
                }
                if let Some(a) = of {
                    if a.kind == AffKind::Language {
                        return Err(invalid(
                            "a holiday belongs to a culture, a religion or the state",
                        ));
                    }
                    if !self.exists(*a) {
                        return Err(unknown("unknown culture or religion"));
                    }
                }
                if self
                    .holidays
                    .values()
                    .any(|h| h.name == *name && h.of == *of)
                {
                    return Err(conflict("name already used"));
                }
                Ok(())
            }
            CultureCommand::RemoveHoliday { holiday } => {
                if !self.holidays.contains_key(holiday) {
                    return Err(unknown("unknown holiday"));
                }
                Ok(())
            }
            CultureCommand::SetFreedom { freedom } => {
                if matches!(freedom, Freedom::StateChurch | Freedom::Suppressed)
                    && self.policy.state_religion.is_none()
                {
                    return Err(conflict("a state church needs a state religion"));
                }
                Ok(())
            }
            CultureCommand::SetStateReligion { religion } => match religion {
                Some(r) if !self.religions.contains_key(r) => Err(unknown("unknown religion")),
                None if matches!(
                    self.policy.freedom,
                    Freedom::StateChurch | Freedom::Suppressed
                ) =>
                {
                    Err(conflict("a state church needs a state religion"))
                }
                _ => Ok(()),
            },
            CultureCommand::SetOfficial { language, .. } => {
                if !self.languages.contains_key(language) {
                    return Err(unknown("unknown language"));
                }
                Ok(())
            }
            CultureCommand::SyncYear { year } => {
                check_year(*year)?;
                if *year < self.year {
                    return Err(conflict("cannot go back in time"));
                }
                Ok(())
            }
            CultureCommand::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last supported year"));
                }
                Ok(())
            }
        }
    }

    fn simulate(&mut self, seed: u64, ev: &mut Vec<CultureEvent>) {
        self.year += 1;
        let rng = DetRng::from_seed(seed);
        let ids: Vec<ProcessId> = self
            .processes
            .values()
            .filter(|p| p.status == ProcessStatus::Active)
            .map(|p| p.id)
            .collect();
        for id in ids {
            let p = self.processes[&id].clone();
            let mut r = rng.fork(u64::from(id.0));
            let swing = 100 - SWING + r.below(2 * SWING + 1);
            let rate = (self.rate_of(&p) * swing / 100).min(1000);
            let region = self.regions.get_mut(&p.region).expect("checked region");
            let k = p.kind.moves();
            let to = p.target();
            let moved: u64;
            let done: bool;
            if let Some(src) = p.source() {
                let have = u64::from(region.share(src));
                moved = if have == 0 {
                    0
                } else {
                    (have * rate / 1000).max(u64::from(rate > 0)).min(have)
                };
                region.shares.insert(src, (have - moved) as u16);
                if let Some(t) = to {
                    let now = u64::from(region.share(t));
                    region.shares.insert(t, (now + moved).min(1000) as u16);
                }
                done = have - moved == 0;
            } else {
                let t = Affiliation { kind: k, id: p.to };
                let now = u64::from(region.share(t));
                let gap = 1000 - now.min(1000);
                moved = if gap == 0 {
                    0
                } else {
                    (gap * rate / 1000).max(u64::from(rate > 0)).min(gap)
                };
                region.shares.insert(t, (now + moved) as u16);
                done = now + moved >= 1000;
            }
            self.steps.push(Step {
                year: self.year,
                process: id,
                rate: rate as u16,
                moved: moved as u16,
            });
            let p = self.processes.get_mut(&id).expect("listed process");
            p.moved += moved as u32;
            if done {
                p.status = ProcessStatus::Completed;
                p.ended = Some(self.year);
                ev.push(CultureEvent::ProcessChanged {
                    process: id,
                    status: ProcessStatus::Completed,
                });
            }
        }
        if self.steps.len() > MAX_STEPS {
            let drop = self.steps.len() - MAX_STEPS;
            self.steps.drain(..drop);
        }
        ev.push(CultureEvent::YearSimulated { year: self.year });
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &CultureCommand) -> Vec<CultureEvent> {
        let mut ev = Vec::new();
        match c {
            CultureCommand::SetMode { mode } => {
                self.mode = *mode;
                ev.push(CultureEvent::ModeChanged { mode: *mode });
            }
            CultureCommand::AddCulture { name, traditions } => {
                let id = CultureId(self.next_culture);
                self.next_culture += 1;
                self.cultures.insert(
                    id,
                    Culture {
                        id,
                        name: name.clone(),
                        traditions: traditions.clone(),
                        defined: self.year,
                    },
                );
                ev.push(CultureEvent::AffiliationChanged {
                    of: Affiliation::culture(id),
                });
            }
            CultureCommand::AddTradition { culture, name } => {
                if let Some(c) = self.cultures.get_mut(culture) {
                    c.traditions.push(name.clone());
                }
                ev.push(CultureEvent::AffiliationChanged {
                    of: Affiliation::culture(*culture),
                });
            }
            CultureCommand::AddLanguage { name } => {
                let id = LanguageId(self.next_language);
                self.next_language += 1;
                self.languages.insert(
                    id,
                    Language {
                        id,
                        name: name.clone(),
                        defined: self.year,
                    },
                );
                ev.push(CultureEvent::AffiliationChanged {
                    of: Affiliation::language(id),
                });
            }
            CultureCommand::AddReligion { name } => {
                let id = ReligionId(self.next_religion);
                self.next_religion += 1;
                self.religions.insert(
                    id,
                    Religion {
                        id,
                        name: name.clone(),
                        defined: self.year,
                    },
                );
                ev.push(CultureEvent::AffiliationChanged {
                    of: Affiliation::religion(id),
                });
            }
            CultureCommand::Rename { of, name } => {
                match of.kind {
                    AffKind::Culture => {
                        if let Some(x) = self.cultures.get_mut(&CultureId(of.id)) {
                            x.name = name.clone();
                        }
                    }
                    AffKind::Language => {
                        if let Some(x) = self.languages.get_mut(&LanguageId(of.id)) {
                            x.name = name.clone();
                        }
                    }
                    AffKind::Religion => {
                        if let Some(x) = self.religions.get_mut(&ReligionId(of.id)) {
                            x.name = name.clone();
                        }
                    }
                }
                ev.push(CultureEvent::AffiliationChanged { of: *of });
            }
            CultureCommand::AddRegion {
                name,
                people,
                shares,
            } => {
                let id = RegionId(self.next_region);
                self.next_region += 1;
                self.regions.insert(
                    id,
                    Region {
                        id,
                        name: name.clone(),
                        people: *people,
                        shares: shares.iter().map(|s| (s.of, s.permille)).collect(),
                    },
                );
                ev.push(CultureEvent::RegionChanged { region: id });
            }
            CultureCommand::SetPeople { region, people } => {
                if let Some(r) = self.regions.get_mut(region) {
                    r.people = *people;
                }
                ev.push(CultureEvent::RegionChanged { region: *region });
            }
            CultureCommand::StartProcess {
                region,
                kind,
                from,
                to,
                rate,
            } => {
                let id = ProcessId(self.next_process);
                self.next_process += 1;
                self.processes.insert(
                    id,
                    Process {
                        id,
                        region: *region,
                        kind: *kind,
                        from: *from,
                        to: *to,
                        rate: *rate,
                        started: self.year,
                        status: ProcessStatus::Active,
                        ended: None,
                        moved: 0,
                    },
                );
                ev.push(CultureEvent::ProcessChanged {
                    process: id,
                    status: ProcessStatus::Active,
                });
            }
            CultureCommand::SetRate { process, rate } => {
                if let Some(p) = self.processes.get_mut(process) {
                    p.rate = *rate;
                }
                ev.push(CultureEvent::ProcessChanged {
                    process: *process,
                    status: ProcessStatus::Active,
                });
            }
            CultureCommand::StopProcess { process } => {
                if let Some(p) = self.processes.get_mut(process) {
                    p.status = ProcessStatus::Stopped;
                    p.ended = Some(self.year);
                }
                ev.push(CultureEvent::ProcessChanged {
                    process: *process,
                    status: ProcessStatus::Stopped,
                });
            }
            CultureCommand::FoundInstitution {
                name,
                kind,
                region,
                of,
                members,
            } => {
                let id = InstitutionId(self.next_institution);
                self.next_institution += 1;
                self.institutions.insert(
                    id,
                    Institution {
                        id,
                        name: name.clone(),
                        kind: *kind,
                        region: *region,
                        of: Affiliation {
                            kind: kind.serves(),
                            id: *of,
                        },
                        members: *members,
                        founded: self.year,
                        closed: None,
                    },
                );
                ev.push(CultureEvent::InstitutionChanged { institution: id });
            }
            CultureCommand::SetMembers {
                institution,
                members,
            } => {
                if let Some(i) = self.institutions.get_mut(institution) {
                    i.members = *members;
                }
                ev.push(CultureEvent::InstitutionChanged {
                    institution: *institution,
                });
            }
            CultureCommand::CloseInstitution { institution } => {
                if let Some(i) = self.institutions.get_mut(institution) {
                    i.closed = Some(self.year);
                }
                ev.push(CultureEvent::InstitutionChanged {
                    institution: *institution,
                });
            }
            CultureCommand::AddHoliday {
                name,
                month,
                day,
                of,
            } => {
                let id = HolidayId(self.next_holiday);
                self.next_holiday += 1;
                self.holidays.insert(
                    id,
                    Holiday {
                        id,
                        name: name.clone(),
                        month: *month,
                        day: *day,
                        of: *of,
                    },
                );
                ev.push(CultureEvent::HolidayChanged { holiday: id });
            }
            CultureCommand::RemoveHoliday { holiday } => {
                self.holidays.remove(holiday);
                ev.push(CultureEvent::HolidayChanged { holiday: *holiday });
            }
            CultureCommand::SetFreedom { freedom } => {
                self.policy.freedom = *freedom;
                ev.push(CultureEvent::PolicyChanged {});
            }
            CultureCommand::SetStateReligion { religion } => {
                self.policy.state_religion = *religion;
                ev.push(CultureEvent::PolicyChanged {});
            }
            CultureCommand::SetOfficial { language, official } => {
                self.policy.official.retain(|l| l != language);
                if *official {
                    self.policy.official.push(*language);
                    self.policy.official.sort();
                }
                ev.push(CultureEvent::PolicyChanged {});
            }
            CultureCommand::SyncYear { year } => {
                self.year = *year;
                ev.push(CultureEvent::YearChanged { year: *year });
            }
            CultureCommand::AdvanceYear { seed } => self.simulate(*seed, &mut ev),
        }
        ev
    }

    /// Validate and apply.
    pub fn execute(&mut self, c: &CultureCommand) -> Result<Vec<CultureEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Answer a query.
    pub fn answer(&self, q: &CultureQuery) -> CultureAnswer {
        match q {
            CultureQuery::Indicators => CultureAnswer::Indicators(self.indicators()),
            CultureQuery::National { kind } => CultureAnswer::National(self.national_shares(*kind)),
            CultureQuery::Check => CultureAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        for (id, c) in &self.cultures {
            if *id != c.id || id.0 == 0 || id.0 >= self.next_culture || check_text(&c.name).is_err()
            {
                e.push(format!("culture {}", id.0));
            }
            if c.traditions.len() > MAX_TRADITIONS
                || c.traditions.iter().any(|t| check_text(t).is_err())
            {
                e.push(format!("culture {} traditions", id.0));
            }
        }
        for (id, l) in &self.languages {
            if *id != l.id
                || id.0 == 0
                || id.0 >= self.next_language
                || check_text(&l.name).is_err()
            {
                e.push(format!("language {}", id.0));
            }
        }
        for (id, r) in &self.religions {
            if *id != r.id
                || id.0 == 0
                || id.0 >= self.next_religion
                || check_text(&r.name).is_err()
            {
                e.push(format!("religion {}", id.0));
            }
        }
        for (id, r) in &self.regions {
            if *id != r.id || id.0 == 0 || id.0 >= self.next_region || r.people > MAX_PEOPLE {
                e.push(format!("region {}", id.0));
            }
            if r.shares.iter().any(|(a, v)| !self.exists(*a) || *v > 1000) {
                e.push(format!("region {} shares", id.0));
            }
            if r.sum(AffKind::Religion) > 1000 {
                e.push(format!("region {} religions above 1000", id.0));
            }
        }
        for (id, p) in &self.processes {
            if *id != p.id || id.0 == 0 || id.0 >= self.next_process {
                e.push(format!("process {} id", id.0));
            }
            if !self.regions.contains_key(&p.region)
                || p.source().is_some_and(|a| !self.exists(a))
                || p.target().is_some_and(|a| !self.exists(a))
                || (p.kind == ProcessKind::Acquisition) != (p.from == 0)
                || (p.to == 0 && p.kind != ProcessKind::Conversion)
                || p.rate == 0
                || p.rate > MAX_RATE
            {
                e.push(format!("process {}", id.0));
            }
            if (p.status == ProcessStatus::Active) != p.ended.is_none() {
                e.push(format!("process {} end year", id.0));
            }
        }
        let mut last = i64::MIN;
        for s in &self.steps {
            if !self.processes.contains_key(&s.process) || s.moved > 1000 || s.rate > 1000 {
                e.push(format!("step of process {}", s.process.0));
            }
            if i64::from(s.year) < last {
                e.push("steps out of order".into());
            }
            last = i64::from(s.year);
        }
        for (id, i) in &self.institutions {
            if *id != i.id
                || id.0 == 0
                || id.0 >= self.next_institution
                || !self.regions.contains_key(&i.region)
                || !self.exists(i.of)
                || i.of.kind != i.kind.serves()
            {
                e.push(format!("institution {}", id.0));
            }
        }
        for (id, h) in &self.holidays {
            if *id != h.id
                || id.0 == 0
                || id.0 >= self.next_holiday
                || h.day == 0
                || h.day > days_in_month(h.month)
                || h.of
                    .is_some_and(|a| a.kind == AffKind::Language || !self.exists(a))
            {
                e.push(format!("holiday {}", id.0));
            }
        }
        if let Some(r) = self.policy.state_religion
            && !self.religions.contains_key(&r)
        {
            e.push("state religion".into());
        }
        if matches!(
            self.policy.freedom,
            Freedom::StateChurch | Freedom::Suppressed
        ) && self.policy.state_religion.is_none()
        {
            e.push("state church without a state religion".into());
        }
        if self
            .policy
            .official
            .iter()
            .any(|l| !self.languages.contains_key(l))
            || self.policy.official.windows(2).any(|w| w[0] >= w[1])
        {
            e.push("official languages".into());
        }
        e
    }
}

/// The domain for the core runtime.
pub struct CultureDomain;

impl Domain for CultureDomain {
    const SCHEMA_ID: &'static str = "kod.culture";
    const SCHEMA_VERSION: u32 = 1;
    type State = CultureState;
    type Command = CultureCommand;
    type Event = CultureEvent;
    type Query = CultureQuery;
    type Answer = CultureAnswer;

    fn validate(
        state: &CultureState,
        _actor: ActorId,
        c: &CultureCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut CultureState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &CultureCommand,
        events: &mut Vec<CultureEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &CultureState, q: &CultureQuery) -> CultureAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Affiliation { kind, id });
struct_codec!(AffiliationShare { of, permille });
struct_codec!(Culture {
    id,
    name,
    traditions,
    defined
});
struct_codec!(Language { id, name, defined });
struct_codec!(Religion { id, name, defined });
struct_codec!(Institution {
    id,
    name,
    kind,
    region,
    of,
    members,
    founded,
    closed
});
struct_codec!(Holiday {
    id,
    name,
    month,
    day,
    of
});
struct_codec!(Region {
    id,
    name,
    people,
    shares
});
struct_codec!(Process {
    id,
    region,
    kind,
    from,
    to,
    rate,
    started,
    status,
    ended,
    moved
});
struct_codec!(Step {
    year,
    process,
    rate,
    moved
});
struct_codec!(Policy {
    freedom,
    state_religion,
    official
});
struct_codec!(CultureState {
    year,
    mode,
    cultures,
    languages,
    religions,
    institutions,
    holidays,
    regions,
    processes,
    steps,
    policy,
    next_culture,
    next_language,
    next_religion,
    next_institution,
    next_holiday,
    next_region,
    next_process
});
variant_codec!(CultureCommand {
    0 => SetMode { mode },
    1 => AddCulture { name, traditions },
    2 => AddTradition { culture, name },
    3 => AddLanguage { name },
    4 => AddReligion { name },
    5 => Rename { of, name },
    6 => AddRegion { name, people, shares },
    7 => SetPeople { region, people },
    8 => StartProcess { region, kind, from, to, rate },
    9 => SetRate { process, rate },
    10 => StopProcess { process },
    11 => FoundInstitution { name, kind, region, of, members },
    12 => SetMembers { institution, members },
    13 => CloseInstitution { institution },
    14 => AddHoliday { name, month, day, of },
    15 => RemoveHoliday { holiday },
    16 => SetFreedom { freedom },
    17 => SetStateReligion { religion },
    18 => SetOfficial { language, official },
    19 => SyncYear { year },
    20 => AdvanceYear { seed },
});
variant_codec!(CultureEvent {
    0 => ModeChanged { mode },
    1 => AffiliationChanged { of },
    2 => RegionChanged { region },
    3 => ProcessChanged { process, status },
    4 => InstitutionChanged { institution },
    5 => HolidayChanged { holiday },
    6 => PolicyChanged {},
    7 => YearChanged { year },
    8 => YearSimulated { year },
});

// --- seed fixture -------------------------------------------------------------------

/// Fictional example state in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> CultureState {
    seed_fixture_at(1936)
}

/// Seed of the fixture's simulated year.
pub fn fixture_seed(year: Year) -> u64 {
    0xC017_0E20 ^ (year as i64 as u64)
}

/// Fictional example state in `year` (names and numbers are invented, not
/// historical): three cultures, languages and religions in four regions of
/// 6.76 million people with multiple membership, a tolerated religion with
/// the Sonnenkirche as state religion, Aurelisch as official language, four
/// institutions, six holidays and four processes. The year before `year` is
/// simulated once.
pub fn seed_fixture_at(year: Year) -> CultureState {
    let start = year.saturating_sub(1).max(*YEAR_RANGE.start());
    let mut s = CultureState::new(start);
    let run = |s: &mut CultureState, c: CultureCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    let cultures: [(&str, [&str; 2]); 3] = [
        ("Aurelisch", ["Zunftwesen", "Erntedank"]),
        ("Vargisch", ["Bergbauerntum", "Liedtradition"]),
        ("Lisonisch", ["Fischerei", "Bootsbau"]),
    ];
    for (name, t) in cultures {
        run(
            &mut s,
            CultureCommand::AddCulture {
                name: name.into(),
                traditions: t.iter().map(|x| (*x).into()).collect(),
            },
        );
    }
    for name in ["Aurelisch", "Vargisch", "Lisonisch"] {
        run(&mut s, CultureCommand::AddLanguage { name: name.into() });
    }
    for name in ["Sonnenkirche", "Mondgemeinde", "Sternbund"] {
        run(&mut s, CultureCommand::AddReligion { name: name.into() });
    }
    // Culture, language, religion shares (‰) in id order 1, 2, 3.
    type Census = (&'static str, u64, [u16; 3], [u16; 3], [u16; 3]);
    let regions: [Census; 4] = [
        (
            "Hauptstadt",
            1_900_000,
            [820, 260, 40],
            [960, 300, 50],
            [700, 150, 50],
        ),
        (
            "Nordprovinz",
            1_700_000,
            [940, 60, 0],
            [990, 80, 0],
            [880, 40, 20],
        ),
        (
            "Südprovinz",
            1_600_000,
            [180, 860, 0],
            [420, 930, 10],
            [330, 620, 0],
        ),
        (
            "Ostprovinz",
            1_560_000,
            [150, 610, 300],
            [380, 700, 330],
            [690, 120, 150],
        ),
    ];
    for (name, people, c, l, r) in regions {
        let mut shares = Vec::new();
        for (i, v) in c.iter().enumerate() {
            if *v > 0 {
                shares.push(AffiliationShare {
                    of: Affiliation::culture(CultureId(i as u32 + 1)),
                    permille: *v,
                });
            }
        }
        for (i, v) in l.iter().enumerate() {
            if *v > 0 {
                shares.push(AffiliationShare {
                    of: Affiliation::language(LanguageId(i as u32 + 1)),
                    permille: *v,
                });
            }
        }
        for (i, v) in r.iter().enumerate() {
            if *v > 0 {
                shares.push(AffiliationShare {
                    of: Affiliation::religion(ReligionId(i as u32 + 1)),
                    permille: *v,
                });
            }
        }
        run(
            &mut s,
            CultureCommand::AddRegion {
                name: name.into(),
                people,
                shares,
            },
        );
    }
    run(
        &mut s,
        CultureCommand::SetStateReligion {
            religion: Some(ReligionId(1)),
        },
    );
    run(
        &mut s,
        CultureCommand::SetOfficial {
            language: LanguageId(1),
            official: true,
        },
    );
    let institutions: [(&str, InstitutionKind, u32, u32, u64); 4] = [
        (
            "Aurelische Schulen Süd",
            InstitutionKind::School,
            3,
            1,
            120_000,
        ),
        (
            "Vargischer Kulturverein",
            InstitutionKind::Association,
            1,
            2,
            30_000,
        ),
        (
            "Gotteshäuser der Mondgemeinde",
            InstitutionKind::Worship,
            3,
            2,
            400_000,
        ),
        ("Lisonische Schulen", InstitutionKind::School, 4, 3, 40_000),
    ];
    for (name, kind, region, of, members) in institutions {
        run(
            &mut s,
            CultureCommand::FoundInstitution {
                name: name.into(),
                kind,
                region: RegionId(region),
                of,
                members,
            },
        );
    }
    let holidays: [(&str, u8, u8, Option<Affiliation>); 6] = [
        ("Neujahr", 1, 1, None),
        ("Gründungstag", 3, 12, None),
        ("Liedertag", 5, 3, Some(Affiliation::culture(CultureId(2)))),
        (
            "Sonnenwende",
            6,
            21,
            Some(Affiliation::religion(ReligionId(1))),
        ),
        (
            "Mondfest",
            9,
            15,
            Some(Affiliation::religion(ReligionId(2))),
        ),
        ("Erntedank", 10, 4, Some(Affiliation::culture(CultureId(1)))),
    ];
    for (name, month, day, of) in holidays {
        run(
            &mut s,
            CultureCommand::AddHoliday {
                name: name.into(),
                month,
                day,
                of,
            },
        );
    }
    let processes: [(u32, ProcessKind, u32, u32, u16); 4] = [
        (3, ProcessKind::Acquisition, 0, 1, 12),
        (1, ProcessKind::Assimilation, 2, 1, 8),
        (4, ProcessKind::Shift, 3, 2, 10),
        (4, ProcessKind::Conversion, 2, 1, 6),
    ];
    for (region, kind, from, to, rate) in processes {
        run(
            &mut s,
            CultureCommand::StartProcess {
                region: RegionId(region),
                kind,
                from,
                to,
                rate,
            },
        );
    }
    if start < year {
        run(
            &mut s,
            CultureCommand::AdvanceYear {
                seed: fixture_seed(year),
            },
        );
    }
    s
}
