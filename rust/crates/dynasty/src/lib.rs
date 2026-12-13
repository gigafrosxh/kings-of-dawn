//! F-09 dynasties, succession and biographies (#19).
//!
//! - **Dynasty**: a named house founded in a year; members belong to at most
//!   one dynasty.
//! - **Kinship**: every member has at most one father (male) and one mother
//!   (female), both born at least [`MIN_PARENT_AGE`] years before the child.
//!   Parent links can never form a cycle; marriages join two living adults
//!   who are neither parent and child nor siblings.
//! - **Title**: a noble title (rank, optional polity) with a succession law
//!   ([`SuccessionRule`]), its current holder, an optional regent and the
//!   complete history of tenures. History entries are only ever appended and
//!   closed, never removed.
//! - **Succession**: when a holder dies or abdicates, the first heir of the
//!   title's law inherits in the same year. Without a lawful heir the title
//!   falls vacant in a **succession crisis** until a member is granted it.
//!   A minor heir (below [`MAJORITY_AGE`]) gets a regent: the surviving
//!   adult parent, otherwise the eldest adult of the heir's dynasty; with no
//!   regent the minority is a crisis as well. Regencies end when the holder
//!   comes of age.
//! - **LifeEvent**: births, marriages, widowhood, deaths (with cause and
//!   age), grants, inheritances, abdications, regencies and crises; a
//!   member's biography is the list of events that name the member.
//! - **Ageing**: ages derive from the birth year and the domain year.
//!   [`DynastyCommand::AdvanceYear`] moves one year forward and applies the
//!   published mortality table ([`mortality_permille`]) with a seeded,
//!   per-member random draw, so every death is reproducible.
//!
//! Stable tags (C ABI and saves): sex 0..=1, ranks 0..=4, rules 0..=4,
//! causes 0..=5, tenure starts 0..=1, tenure ends 0..=1, life-event kinds
//! 0..=10.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Dynasty identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DynastyId(pub u32);
/// Member identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberId(pub u32);
/// Title identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TitleId(pub u32);

/// Astronomical year (1 BC = 0).
pub type Year = i32;

/// Maximum length of names in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Earliest and latest accepted year.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Age of majority: younger holders need a regent; younger members cannot marry.
pub const MAJORITY_AGE: i32 = 16;
/// Minimum age difference between parent and child.
pub const MIN_PARENT_AGE: i32 = 12;
/// Age at which every member has died (mortality 1000 ‰).
pub const MAX_AGE: i32 = 110;
/// Maximum number of members, dynasties and titles each.
pub const MAX_ENTITIES: usize = 10_000;
/// Maximum number of heirs a query returns.
pub const MAX_HEIRS: usize = 50;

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
id_codec!(DynastyId, MemberId, TitleId);

tagged_enum!(
    /// Sex (relevant for the male-line succession laws and parent roles).
    Sex {
        /// Male.
        Male = 0,
        /// Female.
        Female = 1,
    }
);
tagged_enum!(
    /// Rank of a noble title.
    Rank {
        /// Baron.
        Baron = 0,
        /// Count.
        Count = 1,
        /// Duke.
        Duke = 2,
        /// King.
        King = 3,
        /// Emperor.
        Emperor = 4,
    }
);
tagged_enum!(
    /// Succession law of a title.
    SuccessionRule {
        /// Male-line primogeniture: sons and their male lines by age, women excluded.
        AgnaticPrimogeniture = 0,
        /// Male-preference primogeniture: sons before daughters, lines by age.
        CognaticPrimogeniture = 1,
        /// Absolute primogeniture: children by age regardless of sex.
        AbsolutePrimogeniture = 2,
        /// Seniority: eldest living member of the holder's dynasty (men first).
        Seniority = 3,
        /// Elective: no automatic heir; the title is vacant until granted.
        Elective = 4,
    }
);
tagged_enum!(
    /// Cause of death.
    DeathCause {
        /// Old age (mortality table, age 60+).
        Age = 0,
        /// Illness (mortality table below 60, or set by command).
        Illness = 1,
        /// Battle.
        Battle = 2,
        /// Accident.
        Accident = 3,
        /// Murder.
        Murder = 4,
        /// Unknown (historical record without cause).
        Unknown = 5,
    }
);
tagged_enum!(
    /// How a tenure began.
    TenureStart {
        /// Granted by command (creation, election or crisis resolution).
        Granted = 0,
        /// Inherited under the succession law.
        Inherited = 1,
    }
);
tagged_enum!(
    /// How a tenure ended.
    TenureEnd {
        /// The holder died.
        Died = 0,
        /// The holder abdicated.
        Abdicated = 1,
    }
);
tagged_enum!(
    /// Kind of a life event.
    LifeKind {
        /// Birth (`member`).
        Born = 0,
        /// Marriage (`member`, spouse in `other`).
        Married = 1,
        /// Spouse died (`member` is the widow(er), deceased in `other`).
        Widowed = 2,
        /// Death (`member`, cause tag in `other`, age in `age`).
        Died = 3,
        /// Title granted (`member`, `title`).
        Granted = 4,
        /// Title inherited (`member`, `title`, predecessor in `other`).
        Inherited = 5,
        /// Abdication (`member`, `title`).
        Abdicated = 6,
        /// Regency began (`member` is the regent, ward in `other`, `title`).
        RegencyBegan = 7,
        /// Regency ended (`member` is the former regent, ward in `other`, `title`).
        RegencyEnded = 8,
        /// Succession crisis (`title`; last holder or minor holder in `other`).
        Crisis = 9,
        /// Succession law changed (`title`, new rule tag in `other`).
        RuleChanged = 10,
    }
);

/// A dynasty (house).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dynasty {
    /// Identifier.
    pub id: DynastyId,
    /// Name, e.g. "Haus Wettin".
    pub name: String,
    /// Year of foundation.
    pub founded: Year,
}

/// Attributes of a new member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberDraft {
    /// Full name.
    pub name: String,
    /// Sex.
    pub sex: Sex,
    /// Year of birth (not after the domain year).
    pub birth: Year,
    /// Year of death for historical members added already dead.
    pub death: Option<Year>,
    /// Dynasty.
    pub dynasty: Option<DynastyId>,
    /// Father (male).
    pub father: Option<MemberId>,
    /// Mother (female).
    pub mother: Option<MemberId>,
    /// Born in wedlock (illegitimate children never inherit).
    pub legitimate: bool,
}

/// A member of the family tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Identifier.
    pub id: MemberId,
    /// Attributes; `death` is set when the member dies.
    pub data: MemberDraft,
    /// Cause of death once dead.
    pub cause: Option<DeathCause>,
}

impl Member {
    /// Whether the member lives in `year`.
    pub fn alive_in(&self, year: Year) -> bool {
        self.data.birth <= year && self.data.death.is_none()
    }
    /// Age in `year` (or at death).
    pub fn age_in(&self, year: Year) -> i32 {
        self.data.death.unwrap_or(year).min(year) - self.data.birth
    }
}

/// A marriage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marriage {
    /// First spouse (smaller id).
    pub a: MemberId,
    /// Second spouse.
    pub b: MemberId,
    /// Year of the wedding.
    pub from: Year,
    /// Year the marriage ended by death.
    pub to: Option<Year>,
}

/// One holder of a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tenure {
    /// Holder.
    pub member: MemberId,
    /// First year.
    pub from: Year,
    /// Last year, once ended.
    pub to: Option<Year>,
    /// How it began.
    pub start: TenureStart,
    /// How it ended.
    pub end: Option<TenureEnd>,
}

/// A noble title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    /// Identifier.
    pub id: TitleId,
    /// Name, e.g. "Königreich Sachsen".
    pub name: String,
    /// Rank.
    pub rank: Rank,
    /// Polity the title rules (a `kod-polity` id), if any.
    pub polity: Option<u32>,
    /// Succession law.
    pub rule: SuccessionRule,
    /// Current holder (`None`: vacant).
    pub holder: Option<MemberId>,
    /// Regent for a minor holder.
    pub regent: Option<MemberId>,
    /// Whether the title is in a succession crisis (vacant or minor without regent).
    pub crisis: bool,
    /// All tenures in order; the last one is open while the title is held.
    pub history: Vec<Tenure>,
}

/// A recorded life event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifeEvent {
    /// Year.
    pub year: Year,
    /// Kind.
    pub kind: LifeKind,
    /// Main member, if any.
    pub member: Option<MemberId>,
    /// Title concerned, if any.
    pub title: Option<TitleId>,
    /// Second value (see [`LifeKind`]).
    pub other: Option<u32>,
    /// Age of the member at the event, if a member is named.
    pub age: Option<i32>,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynastyState {
    /// Current year.
    pub year: Year,
    /// Dynasties.
    pub dynasties: BTreeMap<DynastyId, Dynasty>,
    /// Members.
    pub members: BTreeMap<MemberId, Member>,
    /// Marriages in order.
    pub marriages: Vec<Marriage>,
    /// Titles.
    pub titles: BTreeMap<TitleId, Title>,
    /// Life events in order.
    pub log: Vec<LifeEvent>,
    /// Next dynasty id.
    pub next_dynasty: u32,
    /// Next member id.
    pub next_member: u32,
    /// Next title id.
    pub next_title: u32,
}

impl Default for DynastyState {
    fn default() -> Self {
        Self::new(1800)
    }
}

/// Commands. Every change happens in the current domain year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynastyCommand {
    /// Found a dynasty in the current year.
    Found {
        /// Name.
        name: String,
    },
    /// Add a member (birth not after the current year).
    AddMember(MemberDraft),
    /// Replace the parents of a member (validated against cycles).
    SetParents {
        /// Member.
        member: MemberId,
        /// Father.
        father: Option<MemberId>,
        /// Mother.
        mother: Option<MemberId>,
    },
    /// Marry two living adults.
    Marry(MemberId, MemberId),
    /// A member dies now; titles pass to their heirs.
    Die {
        /// Member.
        member: MemberId,
        /// Cause.
        cause: DeathCause,
    },
    /// Create a vacant title.
    CreateTitle {
        /// Name.
        name: String,
        /// Rank.
        rank: Rank,
        /// Polity.
        polity: Option<u32>,
        /// Succession law.
        rule: SuccessionRule,
    },
    /// Grant a vacant title to a living member (creation, election, crisis end).
    Grant {
        /// Title.
        title: TitleId,
        /// New holder.
        member: MemberId,
    },
    /// The holder abdicates; the title passes to the heir.
    Abdicate(TitleId),
    /// Change the succession law.
    SetRule {
        /// Title.
        title: TitleId,
        /// New law.
        rule: SuccessionRule,
    },
    /// Appoint the regent of a minor holder.
    SetRegent {
        /// Title.
        title: TitleId,
        /// Regent (living adult, not the holder).
        regent: MemberId,
    },
    /// Move the year forward without mortality (follow the game clock).
    SyncYear(Year),
    /// Age everyone by one year and apply the mortality table.
    AdvanceYear {
        /// Seed of the mortality draw.
        seed: u64,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynastyEvent {
    /// A dynasty was founded.
    Founded(DynastyId),
    /// A member was added.
    MemberAdded(MemberId),
    /// Members changed (parents, marriage, death).
    MembersChanged(Vec<MemberId>),
    /// A title was created.
    TitleCreated(TitleId),
    /// A title changed holder, regent, law or crisis state.
    TitleChanged(TitleId),
    /// The year changed.
    YearChanged(Year),
}

/// Outcome of a succession if the holder died now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuccessionPreview {
    /// Heir who would inherit.
    pub heir: Option<MemberId>,
    /// Regent the heir would get (minor heir).
    pub regent: Option<MemberId>,
    /// Whether a crisis would follow (no heir, or a minor without regent).
    pub crisis: bool,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynastyQuery {
    /// Dynasty and its members.
    Dynasty(DynastyId),
    /// Title.
    Title(TitleId),
    /// Ordered heirs of a title (at most `limit`, capped at [`MAX_HEIRS`]).
    Heirs(TitleId, usize),
    /// What would happen if the holder died now.
    Simulate(TitleId),
    /// Life events naming a member.
    Biography(MemberId),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynastyAnswer {
    /// Dynasty with its members.
    Dynasty(Option<(Dynasty, Vec<MemberId>)>),
    /// Title.
    Title(Option<Title>),
    /// Heirs in order.
    Heirs(Vec<MemberId>),
    /// Succession preview (`None`: unknown title or vacant).
    Simulate(Option<SuccessionPreview>),
    /// Biography.
    Biography(Vec<LifeEvent>),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}
fn conflict(msg: &str) -> CommandError {
    CommandError::Conflict(msg.into())
}
fn unknown(what: &str) -> CommandError {
    CommandError::UnknownTarget(what.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.trim().len() != s.len() {
        return Err(invalid("name must be 1..=120 bytes without outer spaces"));
    }
    Ok(())
}

fn check_year(y: Year) -> Result<(), CommandError> {
    if YEAR_RANGE.contains(&y) {
        Ok(())
    } else {
        Err(invalid("year out of range"))
    }
}

/// Annual probability of death in per mille for an age (published table).
pub fn mortality_permille(age: i32) -> u64 {
    match age {
        i32::MIN..=4 => 30,
        5..=14 => 5,
        15..=39 => 10,
        40..=59 => 20,
        60..=69 => 50,
        70..=79 => 100,
        80..=89 => 200,
        90..=MAX_AGE_MINUS_ONE => 350,
        _ => 1000,
    }
}
const MAX_AGE_MINUS_ONE: i32 = MAX_AGE - 1;

/// Sort key for primogeniture: sex preference, then birth, then id.
fn primo_key(rule: SuccessionRule, m: &Member) -> (u8, Year, MemberId) {
    let sex = match rule {
        SuccessionRule::AbsolutePrimogeniture => 0,
        _ => m.data.sex.tag(),
    };
    (sex, m.data.birth, m.id)
}

impl DynastyState {
    /// Empty state starting in `year`.
    pub fn new(year: Year) -> Self {
        Self {
            year,
            dynasties: BTreeMap::new(),
            members: BTreeMap::new(),
            marriages: Vec::new(),
            titles: BTreeMap::new(),
            log: Vec::new(),
            next_dynasty: 1,
            next_member: 1,
            next_title: 1,
        }
    }

    fn member(&self, id: MemberId) -> Result<&Member, CommandError> {
        self.members.get(&id).ok_or_else(|| unknown("member"))
    }
    fn title(&self, id: TitleId) -> Result<&Title, CommandError> {
        self.titles.get(&id).ok_or_else(|| unknown("title"))
    }
    fn alive(&self, id: MemberId) -> bool {
        self.members.get(&id).is_some_and(|m| m.alive_in(self.year))
    }
    fn adult(&self, id: MemberId) -> bool {
        self.members
            .get(&id)
            .is_some_and(|m| m.alive_in(self.year) && m.age_in(self.year) >= MAJORITY_AGE)
    }

    /// Children of a member, in id order.
    pub fn children(&self, id: MemberId) -> Vec<MemberId> {
        self.members
            .values()
            .filter(|m| m.data.father == Some(id) || m.data.mother == Some(id))
            .map(|m| m.id)
            .collect()
    }

    /// Current spouses (open marriages) of a member.
    pub fn spouses(&self, id: MemberId) -> Vec<MemberId> {
        self.marriages
            .iter()
            .filter(|w| w.to.is_none() && (w.a == id || w.b == id))
            .map(|w| if w.a == id { w.b } else { w.a })
            .collect()
    }

    /// All marriages of a member (open and ended).
    pub fn marriages_of(&self, id: MemberId) -> Vec<Marriage> {
        self.marriages
            .iter()
            .filter(|w| w.a == id || w.b == id)
            .copied()
            .collect()
    }

    /// Titles currently held by a member.
    pub fn titles_of(&self, id: MemberId) -> Vec<TitleId> {
        self.titles
            .values()
            .filter(|t| t.holder == Some(id))
            .map(|t| t.id)
            .collect()
    }

    /// Whether `anc` is an ancestor of `id` (following parent links).
    pub fn is_ancestor(&self, anc: MemberId, id: MemberId) -> bool {
        let mut stack = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur) {
                continue;
            }
            if let Some(m) = self.members.get(&cur) {
                for p in [m.data.father, m.data.mother].into_iter().flatten() {
                    if p == anc {
                        return true;
                    }
                    stack.push(p);
                }
            }
        }
        false
    }

    fn siblings(&self, a: MemberId, b: MemberId) -> bool {
        let (Some(x), Some(y)) = (self.members.get(&a), self.members.get(&b)) else {
            return false;
        };
        (x.data.father.is_some() && x.data.father == y.data.father)
            || (x.data.mother.is_some() && x.data.mother == y.data.mother)
    }

    fn check_parent(
        &self,
        parent: Option<MemberId>,
        sex: Sex,
        birth: Year,
    ) -> Result<(), CommandError> {
        let Some(p) = parent else { return Ok(()) };
        let m = self.member(p)?;
        if m.data.sex != sex {
            return Err(invalid(match sex {
                Sex::Male => "father must be male",
                Sex::Female => "mother must be female",
            }));
        }
        if birth - m.data.birth < MIN_PARENT_AGE {
            return Err(invalid(
                "parent must be born at least 12 years before the child",
            ));
        }
        // A father may die up to a year before the birth; a mother must live.
        let latest = m
            .data
            .death
            .map(|d| if sex == Sex::Male { d + 1 } else { d });
        if latest.is_some_and(|d| birth > d) {
            return Err(invalid("parent died before the birth"));
        }
        Ok(())
    }

    fn check_draft(&self, d: &MemberDraft) -> Result<(), CommandError> {
        check_text(&d.name)?;
        check_year(d.birth)?;
        if d.birth > self.year {
            return Err(invalid("birth after the current year"));
        }
        if let Some(death) = d.death
            && (death < d.birth || death > self.year)
        {
            return Err(invalid("death must lie between birth and the current year"));
        }
        if self.year - d.birth > MAX_AGE && d.death.is_none() {
            return Err(invalid("living members are at most 110 years old"));
        }
        if let Some(dy) = d.dynasty
            && !self.dynasties.contains_key(&dy)
        {
            return Err(unknown("dynasty"));
        }
        self.check_parent(d.father, Sex::Male, d.birth)?;
        self.check_parent(d.mother, Sex::Female, d.birth)
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, c: &DynastyCommand) -> Result<(), CommandError> {
        match c {
            DynastyCommand::Found { name } => {
                check_text(name)?;
                if self.dynasties.len() >= MAX_ENTITIES {
                    return Err(conflict("too many dynasties"));
                }
                if self.dynasties.values().any(|d| d.name == *name) {
                    return Err(conflict("dynasty name already used"));
                }
                Ok(())
            }
            DynastyCommand::AddMember(d) => {
                if self.members.len() >= MAX_ENTITIES {
                    return Err(conflict("too many members"));
                }
                self.check_draft(d)
            }
            DynastyCommand::SetParents {
                member,
                father,
                mother,
            } => {
                let m = self.member(*member)?;
                for p in [father, mother].into_iter().flatten() {
                    if p == member || self.is_ancestor(*member, *p) {
                        return Err(conflict("parent link would form a cycle"));
                    }
                }
                self.check_parent(*father, Sex::Male, m.data.birth)?;
                self.check_parent(*mother, Sex::Female, m.data.birth)
            }
            DynastyCommand::Marry(a, b) => {
                if a == b {
                    return Err(invalid("a member cannot marry themselves"));
                }
                self.member(*a)?;
                self.member(*b)?;
                if !self.adult(*a) || !self.adult(*b) {
                    return Err(conflict("both spouses must be living adults"));
                }
                if !self.spouses(*a).is_empty() || !self.spouses(*b).is_empty() {
                    return Err(conflict("a spouse is already married"));
                }
                if self.is_ancestor(*a, *b) || self.is_ancestor(*b, *a) || self.siblings(*a, *b) {
                    return Err(conflict("close relatives cannot marry"));
                }
                Ok(())
            }
            DynastyCommand::Die { member, .. } => {
                self.member(*member)?;
                if !self.alive(*member) {
                    return Err(conflict("member is not alive"));
                }
                Ok(())
            }
            DynastyCommand::CreateTitle { name, .. } => {
                check_text(name)?;
                if self.titles.len() >= MAX_ENTITIES {
                    return Err(conflict("too many titles"));
                }
                if self.titles.values().any(|t| t.name == *name) {
                    return Err(conflict("title name already used"));
                }
                Ok(())
            }
            DynastyCommand::Grant { title, member } => {
                let t = self.title(*title)?;
                self.member(*member)?;
                if t.holder.is_some() {
                    return Err(conflict("title is not vacant"));
                }
                if !self.alive(*member) {
                    return Err(conflict("member is not alive"));
                }
                Ok(())
            }
            DynastyCommand::Abdicate(title) => {
                if self.title(*title)?.holder.is_none() {
                    return Err(conflict("title is vacant"));
                }
                Ok(())
            }
            DynastyCommand::SetRule { title, rule } => {
                if self.title(*title)?.rule == *rule {
                    return Err(conflict("title already has this law"));
                }
                Ok(())
            }
            DynastyCommand::SetRegent { title, regent } => {
                let t = self.title(*title)?;
                self.member(*regent)?;
                let Some(h) = t.holder else {
                    return Err(conflict("title is vacant"));
                };
                if self.adult(h) {
                    return Err(conflict("holder is of age"));
                }
                if *regent == h || !self.adult(*regent) {
                    return Err(conflict(
                        "regent must be a living adult other than the holder",
                    ));
                }
                Ok(())
            }
            DynastyCommand::SyncYear(y) => {
                check_year(*y)?;
                if *y < self.year {
                    return Err(conflict("year cannot move backwards"));
                }
                Ok(())
            }
            DynastyCommand::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last year reached"));
                }
                Ok(())
            }
        }
    }

    fn record(
        &mut self,
        kind: LifeKind,
        member: Option<MemberId>,
        title: Option<TitleId>,
        other: Option<u32>,
    ) {
        let age = member
            .and_then(|m| self.members.get(&m))
            .map(|m| m.age_in(self.year));
        self.log.push(LifeEvent {
            year: self.year,
            kind,
            member,
            title,
            other,
            age,
        });
    }

    /// Applies a validated command and returns its events.
    pub fn apply(&mut self, c: &DynastyCommand) -> Vec<DynastyEvent> {
        let mut ev = Vec::new();
        match c {
            DynastyCommand::Found { name } => {
                let id = DynastyId(self.next_dynasty);
                self.next_dynasty += 1;
                self.dynasties.insert(
                    id,
                    Dynasty {
                        id,
                        name: name.clone(),
                        founded: self.year,
                    },
                );
                ev.push(DynastyEvent::Founded(id));
            }
            DynastyCommand::AddMember(d) => {
                let id = MemberId(self.next_member);
                self.next_member += 1;
                self.members.insert(
                    id,
                    Member {
                        id,
                        data: d.clone(),
                        cause: d.death.map(|_| DeathCause::Unknown),
                    },
                );
                self.log.push(LifeEvent {
                    year: d.birth,
                    kind: LifeKind::Born,
                    member: Some(id),
                    title: None,
                    other: None,
                    age: Some(0),
                });
                if let Some(death) = d.death {
                    self.log.push(LifeEvent {
                        year: death,
                        kind: LifeKind::Died,
                        member: Some(id),
                        title: None,
                        other: Some(u32::from(DeathCause::Unknown.tag())),
                        age: Some(death - d.birth),
                    });
                }
                ev.push(DynastyEvent::MemberAdded(id));
            }
            DynastyCommand::SetParents {
                member,
                father,
                mother,
            } => {
                if let Some(m) = self.members.get_mut(member) {
                    m.data.father = *father;
                    m.data.mother = *mother;
                }
                ev.push(DynastyEvent::MembersChanged(vec![*member]));
            }
            DynastyCommand::Marry(a, b) => {
                let (a, b) = if a < b { (*a, *b) } else { (*b, *a) };
                self.marriages.push(Marriage {
                    a,
                    b,
                    from: self.year,
                    to: None,
                });
                self.record(LifeKind::Married, Some(a), None, Some(b.0));
                self.record(LifeKind::Married, Some(b), None, Some(a.0));
                ev.push(DynastyEvent::MembersChanged(vec![a, b]));
            }
            DynastyCommand::Die { member, cause } => self.die(*member, *cause, &mut ev),
            DynastyCommand::CreateTitle {
                name,
                rank,
                polity,
                rule,
            } => {
                let id = TitleId(self.next_title);
                self.next_title += 1;
                self.titles.insert(
                    id,
                    Title {
                        id,
                        name: name.clone(),
                        rank: *rank,
                        polity: *polity,
                        rule: *rule,
                        holder: None,
                        regent: None,
                        crisis: false,
                        history: Vec::new(),
                    },
                );
                ev.push(DynastyEvent::TitleCreated(id));
            }
            DynastyCommand::Grant { title, member } => {
                self.install(*title, *member, TenureStart::Granted, None);
                ev.push(DynastyEvent::TitleChanged(*title));
            }
            DynastyCommand::Abdicate(title) => {
                let Some(h) = self.titles.get(title).and_then(|t| t.holder) else {
                    return ev;
                };
                self.close(*title, TenureEnd::Abdicated);
                self.record(LifeKind::Abdicated, Some(h), Some(*title), None);
                self.succeed(*title, h);
                ev.push(DynastyEvent::TitleChanged(*title));
            }
            DynastyCommand::SetRule { title, rule } => {
                if let Some(t) = self.titles.get_mut(title) {
                    t.rule = *rule;
                }
                self.record(
                    LifeKind::RuleChanged,
                    None,
                    Some(*title),
                    Some(u32::from(rule.tag())),
                );
                ev.push(DynastyEvent::TitleChanged(*title));
            }
            DynastyCommand::SetRegent { title, regent } => {
                self.end_regency(*title);
                self.begin_regency(*title, *regent);
                ev.push(DynastyEvent::TitleChanged(*title));
            }
            DynastyCommand::SyncYear(y) => {
                if *y != self.year {
                    self.year = *y;
                    ev.push(DynastyEvent::YearChanged(*y));
                }
                self.majorities(&mut ev);
            }
            DynastyCommand::AdvanceYear { seed } => {
                self.year += 1;
                ev.push(DynastyEvent::YearChanged(self.year));
                let base = DetRng::from_seed(*seed ^ (self.year as i64 as u64));
                let living: Vec<(MemberId, i32)> = self
                    .members
                    .values()
                    .filter(|m| m.alive_in(self.year))
                    .map(|m| (m.id, m.age_in(self.year)))
                    .collect();
                for (id, age) in living {
                    let mut rng = base.fork(u64::from(id.0));
                    if rng.below(1000) < mortality_permille(age) && self.alive(id) {
                        let cause = if age >= 60 {
                            DeathCause::Age
                        } else {
                            DeathCause::Illness
                        };
                        self.die(id, cause, &mut ev);
                    }
                }
                self.majorities(&mut ev);
            }
        }
        ev
    }

    fn die(&mut self, id: MemberId, cause: DeathCause, ev: &mut Vec<DynastyEvent>) {
        let year = self.year;
        let Some(m) = self.members.get_mut(&id) else {
            return;
        };
        m.data.death = Some(year);
        m.cause = Some(cause);
        self.record(LifeKind::Died, Some(id), None, Some(u32::from(cause.tag())));
        let mut touched = vec![id];
        let mut widowed = Vec::new();
        for w in &mut self.marriages {
            if w.to.is_none() && (w.a == id || w.b == id) {
                w.to = Some(year);
                widowed.push(if w.a == id { w.b } else { w.a });
            }
        }
        for s in widowed {
            self.record(LifeKind::Widowed, Some(s), None, Some(id.0));
            touched.push(s);
        }
        ev.push(DynastyEvent::MembersChanged(touched));
        let held: Vec<TitleId> = self.titles_of(id);
        for t in held {
            self.close(t, TenureEnd::Died);
            self.succeed(t, id);
            ev.push(DynastyEvent::TitleChanged(t));
        }
        let regencies: Vec<TitleId> = self
            .titles
            .values()
            .filter(|t| t.regent == Some(id))
            .map(|t| t.id)
            .collect();
        for t in regencies {
            self.end_regency(t);
            self.appoint_regent(t);
            ev.push(DynastyEvent::TitleChanged(t));
        }
    }

    /// Closes the open tenure of a title and clears holder and regent.
    fn close(&mut self, title: TitleId, end: TenureEnd) {
        self.end_regency(title);
        let year = self.year;
        if let Some(t) = self.titles.get_mut(&title) {
            if let Some(last) = t.history.last_mut()
                && last.to.is_none()
            {
                last.to = Some(year);
                last.end = Some(end);
            }
            t.holder = None;
        }
    }

    fn install(
        &mut self,
        title: TitleId,
        member: MemberId,
        start: TenureStart,
        predecessor: Option<MemberId>,
    ) {
        let year = self.year;
        if let Some(t) = self.titles.get_mut(&title) {
            t.holder = Some(member);
            t.crisis = false;
            t.history.push(Tenure {
                member,
                from: year,
                to: None,
                start,
                end: None,
            });
        }
        let kind = match start {
            TenureStart::Granted => LifeKind::Granted,
            TenureStart::Inherited => LifeKind::Inherited,
        };
        self.record(kind, Some(member), Some(title), predecessor.map(|p| p.0));
        if !self.adult(member) {
            self.appoint_regent(title);
        }
    }

    fn succeed(&mut self, title: TitleId, previous: MemberId) {
        match self.heirs(title, 1).first().copied() {
            Some(h) => self.install(title, h, TenureStart::Inherited, Some(previous)),
            None => {
                if let Some(t) = self.titles.get_mut(&title) {
                    t.crisis = true;
                }
                self.record(LifeKind::Crisis, None, Some(title), Some(previous.0));
            }
        }
    }

    /// Regent a minor would get: surviving adult parent (mother first), else
    /// the eldest adult of the ward's dynasty.
    pub fn regent_for(&self, ward: MemberId, exclude: Option<MemberId>) -> Option<MemberId> {
        let w = self.members.get(&ward)?;
        for p in [w.data.mother, w.data.father].into_iter().flatten() {
            if self.adult(p) && Some(p) != exclude {
                return Some(p);
            }
        }
        let dy = w.data.dynasty?;
        self.members
            .values()
            .filter(|m| {
                m.id != ward
                    && Some(m.id) != exclude
                    && m.data.dynasty == Some(dy)
                    && self.adult(m.id)
            })
            .min_by_key(|m| (m.data.birth, m.id))
            .map(|m| m.id)
    }

    fn appoint_regent(&mut self, title: TitleId) {
        let Some(h) = self.titles.get(&title).and_then(|t| t.holder) else {
            return;
        };
        if self.adult(h) {
            return;
        }
        match self.regent_for(h, None) {
            Some(r) => self.begin_regency(title, r),
            None => {
                if let Some(t) = self.titles.get_mut(&title) {
                    t.crisis = true;
                }
                self.record(LifeKind::Crisis, None, Some(title), Some(h.0));
            }
        }
    }

    fn begin_regency(&mut self, title: TitleId, regent: MemberId) {
        let Some(t) = self.titles.get_mut(&title) else {
            return;
        };
        t.regent = Some(regent);
        t.crisis = false;
        let ward = t.holder.map(|h| h.0);
        self.record(LifeKind::RegencyBegan, Some(regent), Some(title), ward);
    }

    fn end_regency(&mut self, title: TitleId) {
        let Some(t) = self.titles.get_mut(&title) else {
            return;
        };
        if let Some(r) = t.regent.take() {
            let ward = t.holder.map(|h| h.0);
            self.record(LifeKind::RegencyEnded, Some(r), Some(title), ward);
        }
    }

    fn majorities(&mut self, ev: &mut Vec<DynastyEvent>) {
        let ids: Vec<TitleId> = self
            .titles
            .values()
            .filter(|t| t.holder.is_some_and(|h| self.adult(h)) && (t.regent.is_some() || t.crisis))
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.end_regency(id);
            if let Some(t) = self.titles.get_mut(&id) {
                t.crisis = false;
            }
            ev.push(DynastyEvent::TitleChanged(id));
        }
    }

    /// Ordered heirs of a title under its law: living, legitimate members,
    /// never the current or last holder. Elective titles have none.
    pub fn heirs(&self, title: TitleId, limit: usize) -> Vec<MemberId> {
        let limit = limit.min(MAX_HEIRS);
        let Some(t) = self.titles.get(&title) else {
            return Vec::new();
        };
        let Some(root) = t.holder.or_else(|| t.history.last().map(|x| x.member)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match t.rule {
            SuccessionRule::Elective => {}
            SuccessionRule::Seniority => {
                let Some(dy) = self.members.get(&root).and_then(|m| m.data.dynasty) else {
                    return out;
                };
                let mut c: Vec<&Member> = self
                    .members
                    .values()
                    .filter(|m| {
                        m.id != root
                            && m.data.dynasty == Some(dy)
                            && m.data.legitimate
                            && m.alive_in(self.year)
                    })
                    .collect();
                c.sort_by_key(|m| (m.data.sex.tag(), m.data.birth, m.id));
                out.extend(c.into_iter().map(|m| m.id).take(limit));
            }
            rule => {
                let mut index: BTreeMap<MemberId, Vec<&Member>> = BTreeMap::new();
                for m in self.members.values() {
                    for p in [m.data.father, m.data.mother].into_iter().flatten() {
                        index.entry(p).or_default().push(m);
                    }
                }
                for v in index.values_mut() {
                    v.sort_by_key(|m| primo_key(rule, m));
                }
                let mut visited = BTreeSet::new();
                visited.insert(root);
                self.line(root, rule, &index, &mut visited, &mut out, limit);
                // Collateral lines: walk up the ancestry of the root.
                let mut cur = root;
                for _ in 0..32 {
                    if out.len() >= limit {
                        break;
                    }
                    let Some(m) = self.members.get(&cur) else {
                        break;
                    };
                    let parent = match rule {
                        SuccessionRule::AgnaticPrimogeniture => m.data.father,
                        _ => m.data.father.or(m.data.mother),
                    };
                    let Some(p) = parent else { break };
                    if !visited.insert(p) {
                        break;
                    }
                    if self.alive(p) && p != root {
                        let ok = rule != SuccessionRule::AgnaticPrimogeniture
                            || self.members[&p].data.sex == Sex::Male;
                        if ok && self.members[&p].data.legitimate && out.len() < limit {
                            out.push(p);
                        }
                    }
                    self.line(p, rule, &index, &mut visited, &mut out, limit);
                    cur = p;
                }
            }
        }
        out.truncate(limit);
        out
    }

    fn line(
        &self,
        root: MemberId,
        rule: SuccessionRule,
        index: &BTreeMap<MemberId, Vec<&Member>>,
        visited: &mut BTreeSet<MemberId>,
        out: &mut Vec<MemberId>,
        limit: usize,
    ) {
        let Some(children) = index.get(&root) else {
            return;
        };
        for c in children {
            if out.len() >= limit {
                return;
            }
            if !c.data.legitimate {
                continue;
            }
            if rule == SuccessionRule::AgnaticPrimogeniture && c.data.sex != Sex::Male {
                continue;
            }
            if !visited.insert(c.id) {
                continue;
            }
            if c.alive_in(self.year) {
                out.push(c.id);
            }
            self.line(c.id, rule, index, visited, out, limit);
        }
    }

    /// What would happen if the holder of `title` died now.
    pub fn simulate(&self, title: TitleId) -> Option<SuccessionPreview> {
        let t = self.titles.get(&title)?;
        t.holder?;
        let heir = self.heirs(title, 1).first().copied();
        let regent = heir
            .filter(|h| !self.adult(*h))
            .and_then(|h| self.regent_for(h, t.holder));
        let crisis = match heir {
            None => true,
            Some(h) => !self.adult(h) && regent.is_none(),
        };
        Some(SuccessionPreview {
            heir,
            regent,
            crisis,
        })
    }

    /// Life events of a member: those naming them as subject, and the
    /// regencies held for them as ward.
    pub fn biography(&self, id: MemberId) -> Vec<LifeEvent> {
        let mut v: Vec<LifeEvent> = self
            .log
            .iter()
            .filter(|e| {
                e.member == Some(id)
                    || (matches!(e.kind, LifeKind::RegencyBegan | LifeKind::RegencyEnded)
                        && e.other == Some(id.0))
            })
            .copied()
            .collect();
        v.sort_by_key(|e| e.year);
        v
    }

    /// Members of a dynasty in birth order.
    pub fn dynasty_members(&self, dy: DynastyId) -> Vec<MemberId> {
        let mut v: Vec<&Member> = self
            .members
            .values()
            .filter(|m| m.data.dynasty == Some(dy))
            .collect();
        v.sort_by_key(|m| (m.data.birth, m.id));
        v.into_iter().map(|m| m.id).collect()
    }

    /// Answers a query.
    pub fn answer(&self, q: &DynastyQuery) -> DynastyAnswer {
        match q {
            DynastyQuery::Dynasty(id) => DynastyAnswer::Dynasty(
                self.dynasties
                    .get(id)
                    .map(|d| (d.clone(), self.dynasty_members(*id))),
            ),
            DynastyQuery::Title(id) => DynastyAnswer::Title(self.titles.get(id).cloned()),
            DynastyQuery::Heirs(id, n) => DynastyAnswer::Heirs(self.heirs(*id, *n)),
            DynastyQuery::Simulate(id) => DynastyAnswer::Simulate(self.simulate(*id)),
            DynastyQuery::Biography(id) => DynastyAnswer::Biography(self.biography(*id)),
            DynastyQuery::Check => DynastyAnswer::Check(self.check()),
        }
    }

    /// Invariant report; empty when consistent.
    pub fn check(&self) -> Vec<String> {
        let mut out = Vec::new();
        for m in self.members.values() {
            for p in [m.data.father, m.data.mother].into_iter().flatten() {
                if !self.members.contains_key(&p) {
                    out.push(format!("member {} has unknown parent {}", m.id.0, p.0));
                }
            }
            if self.is_ancestor(m.id, m.id) {
                out.push(format!("member {} is their own ancestor", m.id.0));
            }
            if m.data.death.is_some() != m.cause.is_some() {
                out.push(format!("member {} death without cause", m.id.0));
            }
        }
        for t in self.titles.values() {
            let open = t.history.iter().filter(|x| x.to.is_none()).count();
            match t.holder {
                Some(h) => {
                    if !self.alive(h) {
                        out.push(format!("title {} held by a dead member", t.id.0));
                    }
                    if open != 1 || t.history.last().map(|x| x.member) != Some(h) {
                        out.push(format!(
                            "title {} history does not end with the holder",
                            t.id.0
                        ));
                    }
                }
                None => {
                    if open != 0 {
                        out.push(format!("vacant title {} has an open tenure", t.id.0));
                    }
                }
            }
            if let Some(r) = t.regent
                && (!self.adult(r) || t.holder.is_none_or(|h| self.adult(h)))
            {
                out.push(format!("title {} has an invalid regency", t.id.0));
            }
            for w in t.history.windows(2) {
                if w[0].to.is_none_or(|to| to > w[1].from) {
                    out.push(format!("title {} history overlaps", t.id.0));
                }
            }
        }
        for w in &self.marriages {
            if w.to.is_none() && (!self.alive(w.a) || !self.alive(w.b)) {
                out.push(format!(
                    "open marriage of {} and {} with a dead spouse",
                    w.a.0, w.b.0
                ));
            }
        }
        out
    }
}

/// Domain adapter for `kod-core`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DynastyDomain;

impl Domain for DynastyDomain {
    const SCHEMA_ID: &'static str = "kod.dynasty";
    const SCHEMA_VERSION: u32 = 1;
    type State = DynastyState;
    type Command = DynastyCommand;
    type Event = DynastyEvent;
    type Query = DynastyQuery;
    type Answer = DynastyAnswer;

    fn validate(
        state: &DynastyState,
        _actor: ActorId,
        c: &DynastyCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut DynastyState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &DynastyCommand,
        events: &mut Vec<DynastyEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &DynastyState, q: &DynastyQuery) -> DynastyAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Dynasty { id, name, founded });
struct_codec!(MemberDraft {
    name,
    sex,
    birth,
    death,
    dynasty,
    father,
    mother,
    legitimate
});
struct_codec!(Member { id, data, cause });
struct_codec!(Marriage { a, b, from, to });
struct_codec!(Tenure {
    member,
    from,
    to,
    start,
    end
});
struct_codec!(Title {
    id,
    name,
    rank,
    polity,
    rule,
    holder,
    regent,
    crisis,
    history
});
struct_codec!(LifeEvent {
    year,
    kind,
    member,
    title,
    other,
    age
});
struct_codec!(DynastyState {
    year,
    dynasties,
    members,
    marriages,
    titles,
    log,
    next_dynasty,
    next_member,
    next_title
});

impl Encode for DynastyCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Found { name } => {
                enc.put(&0u8);
                enc.put(name);
            }
            Self::AddMember(d) => {
                enc.put(&1u8);
                enc.put(d);
            }
            Self::SetParents {
                member,
                father,
                mother,
            } => {
                enc.put(&2u8);
                enc.put(member);
                enc.put(father);
                enc.put(mother);
            }
            Self::Marry(a, b) => {
                enc.put(&3u8);
                enc.put(a);
                enc.put(b);
            }
            Self::Die { member, cause } => {
                enc.put(&4u8);
                enc.put(member);
                enc.put(cause);
            }
            Self::CreateTitle {
                name,
                rank,
                polity,
                rule,
            } => {
                enc.put(&5u8);
                enc.put(name);
                enc.put(rank);
                enc.put(polity);
                enc.put(rule);
            }
            Self::Grant { title, member } => {
                enc.put(&6u8);
                enc.put(title);
                enc.put(member);
            }
            Self::Abdicate(t) => {
                enc.put(&7u8);
                enc.put(t);
            }
            Self::SetRule { title, rule } => {
                enc.put(&8u8);
                enc.put(title);
                enc.put(rule);
            }
            Self::SetRegent { title, regent } => {
                enc.put(&9u8);
                enc.put(title);
                enc.put(regent);
            }
            Self::SyncYear(y) => {
                enc.put(&10u8);
                enc.put(y);
            }
            Self::AdvanceYear { seed } => {
                enc.put(&11u8);
                enc.put(seed);
            }
        }
    }
}

impl Decode for DynastyCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Found { name: dec.get()? },
            1 => Self::AddMember(dec.get()?),
            2 => Self::SetParents {
                member: dec.get()?,
                father: dec.get()?,
                mother: dec.get()?,
            },
            3 => Self::Marry(dec.get()?, dec.get()?),
            4 => Self::Die {
                member: dec.get()?,
                cause: dec.get()?,
            },
            5 => Self::CreateTitle {
                name: dec.get()?,
                rank: dec.get()?,
                polity: dec.get()?,
                rule: dec.get()?,
            },
            6 => Self::Grant {
                title: dec.get()?,
                member: dec.get()?,
            },
            7 => Self::Abdicate(dec.get()?),
            8 => Self::SetRule {
                title: dec.get()?,
                rule: dec.get()?,
            },
            9 => Self::SetRegent {
                title: dec.get()?,
                regent: dec.get()?,
            },
            10 => Self::SyncYear(dec.get()?),
            11 => Self::AdvanceYear { seed: dec.get()? },
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "DynastyCommand",
                    tag: u32::from(tag),
                });
            }
        })
    }
}

impl Encode for DynastyEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Founded(x) => {
                enc.put(&0u8);
                enc.put(x);
            }
            Self::MemberAdded(x) => {
                enc.put(&1u8);
                enc.put(x);
            }
            Self::MembersChanged(x) => {
                enc.put(&2u8);
                enc.put(x);
            }
            Self::TitleCreated(x) => {
                enc.put(&3u8);
                enc.put(x);
            }
            Self::TitleChanged(x) => {
                enc.put(&4u8);
                enc.put(x);
            }
            Self::YearChanged(x) => {
                enc.put(&5u8);
                enc.put(x);
            }
        }
    }
}

impl Decode for DynastyEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Founded(dec.get()?),
            1 => Self::MemberAdded(dec.get()?),
            2 => Self::MembersChanged(dec.get()?),
            3 => Self::TitleCreated(dec.get()?),
            4 => Self::TitleChanged(dec.get()?),
            5 => Self::YearChanged(dec.get()?),
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "DynastyEvent",
                    tag: u32::from(tag),
                });
            }
        })
    }
}

// --- seed fixture --------------------------------------------------------------------

/// Fictional seed fixture used by tests, the C ABI and the UI smoke test: the
/// house "Haus Aurelian" in 1800 with three generations, a kingdom under
/// male-preference primogeniture held by the grandfather, a county under
/// agnatic primogeniture and an elective duchy.
pub fn seed_fixture() -> DynastyState {
    seed_fixture_at(1800)
}

/// The seed fixture moved to `year` (all dates shifted by `year - 1800`),
/// so the house fits any game start. `year` must leave every date in
/// [`YEAR_RANGE`] (at least -4935).
pub fn seed_fixture_at(year: Year) -> DynastyState {
    let o = year - 1800;
    let mut s = DynastyState::new(year);
    let run = |s: &mut DynastyState, c: DynastyCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    run(
        &mut s,
        DynastyCommand::Found {
            name: "Haus Aurelian".into(),
        },
    );
    run(
        &mut s,
        DynastyCommand::Found {
            name: "Haus Varga".into(),
        },
    );
    let a = Some(DynastyId(1));
    let v = Some(DynastyId(2));
    let add = |s: &mut DynastyState, name: &str, sex, birth, dy, f: Option<u32>, m: Option<u32>| {
        run(
            s,
            DynastyCommand::AddMember(MemberDraft {
                name: name.into(),
                sex,
                birth,
                death: None,
                dynasty: dy,
                father: f.map(MemberId),
                mother: m.map(MemberId),
                legitimate: true,
            }),
        );
    };
    add(
        &mut s,
        "Konrad I. Aurelian",
        Sex::Male,
        1735 + o,
        a,
        None,
        None,
    ); // 1
    add(
        &mut s,
        "Elisabeth von Varga",
        Sex::Female,
        1740 + o,
        v,
        None,
        None,
    ); // 2
    add(
        &mut s,
        "Friedrich Aurelian",
        Sex::Male,
        1762 + o,
        a,
        Some(1),
        Some(2),
    ); // 3
    add(
        &mut s,
        "Margarethe Aurelian",
        Sex::Female,
        1760 + o,
        a,
        Some(1),
        Some(2),
    ); // 4
    add(
        &mut s,
        "Ludwig Aurelian",
        Sex::Male,
        1766 + o,
        a,
        Some(1),
        Some(2),
    ); // 5
    add(
        &mut s,
        "Sophie von Varga",
        Sex::Female,
        1765 + o,
        v,
        None,
        None,
    ); // 6
    add(
        &mut s,
        "Karl Aurelian",
        Sex::Male,
        1790 + o,
        a,
        Some(3),
        Some(6),
    ); // 7
    add(
        &mut s,
        "Amalia Aurelian",
        Sex::Female,
        1788 + o,
        a,
        Some(3),
        Some(6),
    ); // 8
    add(
        &mut s,
        "Otto Aurelian",
        Sex::Male,
        1795 + o,
        a,
        Some(5),
        None,
    ); // 9
    // Marriages and grants carry their own (shifted) historical years, so biographies
    // and title histories do not date them to the game's start year (#397).
    run(
        &mut s,
        DynastyCommand::CreateTitle {
            name: "Königreich Aurelien".into(),
            rank: Rank::King,
            polity: None,
            rule: SuccessionRule::CognaticPrimogeniture,
        },
    );
    run(
        &mut s,
        DynastyCommand::CreateTitle {
            name: "Grafschaft Varn".into(),
            rank: Rank::Count,
            polity: None,
            rule: SuccessionRule::AgnaticPrimogeniture,
        },
    );
    run(
        &mut s,
        DynastyCommand::CreateTitle {
            name: "Herzogtum Selm".into(),
            rank: Rank::Duke,
            polity: None,
            rule: SuccessionRule::Elective,
        },
    );
    let grant = |s: &mut DynastyState, title: u32, member: u32| {
        run(
            s,
            DynastyCommand::Grant {
                title: TitleId(title),
                member: MemberId(member),
            },
        );
    };
    s.year = 1759 + o;
    run(&mut s, DynastyCommand::Marry(MemberId(1), MemberId(2)));
    s.year = 1761 + o;
    grant(&mut s, 1, 1);
    s.year = 1785 + o;
    grant(&mut s, 3, 3);
    s.year = 1787 + o;
    run(&mut s, DynastyCommand::Marry(MemberId(3), MemberId(6)));
    s.year = 1790 + o;
    grant(&mut s, 2, 5);
    s.year = year;
    s
}
