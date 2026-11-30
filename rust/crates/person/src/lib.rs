//! F-08 persons, offices and careers (#18).
//!
//! A person carries name, life dates, origin, appearance (portrait seed),
//! education, profession, skills, charisma, loyalty, traits, beliefs and a
//! source status. Historical persons must name their source and record;
//! everything the generator creates is fictional. Offices belong to a polity
//! and have a fixed number of seats. Appointments follow the office rules:
//! only living persons of minimum age, never above the seat count, one ruler
//! per polity, judges never also ruler or minister of the same polity. Death
//! ends every office and closes the career.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

mod portrait;
pub use portrait::{Appearance, MAX_PORTRAIT_EDGE, render_portrait};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Person identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersonId(pub u32);

/// Office identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OfficeId(pub u32);

/// Polity reference (a `kod-polity` id).
pub type PolityRef = u32;

/// Astronomical year (1 BC = 0).
pub type Year = i32;

/// Maximum length of names, titles and source fields in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Minimum age for any office.
pub const MIN_OFFICE_AGE: i32 = 16;
/// Earliest and latest accepted year.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Maximum number of traits and of beliefs per person.
pub const MAX_TRAITS: usize = 6;
/// Maximum seats of one office.
pub const MAX_SEATS: u8 = 50;
/// Maximum persons per generator call.
pub const MAX_GENERATE: u16 = 50;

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

tagged_enum!(
    /// Highest education.
    Education {
        /// None.
        None = 0,
        /// Primary school.
        Basic = 1,
        /// Secondary school.
        Secondary = 2,
        /// University.
        University = 3,
        /// Military academy.
        Military = 4,
        /// Clerical school.
        Clerical = 5,
    }
);
tagged_enum!(
    /// Profession.
    Profession {
        /// None.
        None = 0,
        /// Politician.
        Politician = 1,
        /// Jurist.
        Jurist = 2,
        /// Civil servant.
        Official = 3,
        /// Soldier.
        Soldier = 4,
        /// Entrepreneur.
        Entrepreneur = 5,
        /// Scientist.
        Scientist = 6,
        /// Clergy.
        Clergy = 7,
        /// Worker.
        Worker = 8,
        /// Farmer.
        Farmer = 9,
    }
);
tagged_enum!(
    /// Character trait.
    Trait {
        /// Ambitious.
        Ambitious = 0,
        /// Cautious.
        Cautious = 1,
        /// Honest (excludes Corrupt).
        Honest = 2,
        /// Corrupt (excludes Honest).
        Corrupt = 3,
        /// Brave.
        Brave = 4,
        /// Cruel (excludes Kind).
        Cruel = 5,
        /// Kind (excludes Cruel).
        Kind = 6,
        /// Pious.
        Pious = 7,
        /// Reformer (excludes Traditionalist).
        Reformer = 8,
        /// Traditionalist (excludes Reformer).
        Traditionalist = 9,
        /// Scholarly.
        Scholarly = 10,
        /// Pragmatic.
        Pragmatic = 11,
    }
);
tagged_enum!(
    /// Political or religious conviction.
    Belief {
        /// Conservative.
        Conservative = 0,
        /// Liberal.
        Liberal = 1,
        /// Socialist.
        Socialist = 2,
        /// Nationalist.
        Nationalist = 3,
        /// Monarchist (excludes Republican).
        Monarchist = 4,
        /// Republican (excludes Monarchist).
        Republican = 5,
        /// Religious.
        Religious = 6,
        /// Pacifist (excludes Militarist).
        Pacifist = 7,
        /// Militarist (excludes Pacifist).
        Militarist = 8,
    }
);
tagged_enum!(
    /// Relationship between two persons.
    RelationKind {
        /// Spouses (symmetric).
        Spouse = 0,
        /// First person is a parent of the second (directed).
        Parent = 1,
        /// Siblings (symmetric).
        Sibling = 2,
        /// Friends (symmetric).
        Friend = 3,
        /// Rivals (symmetric).
        Rival = 4,
        /// First person mentors the second (directed).
        Mentor = 5,
    }
);
tagged_enum!(
    /// Kind of office.
    OfficeKind {
        /// Head of state or government (one per polity, one seat).
        Ruler = 0,
        /// Minister.
        Minister = 1,
        /// Judge (never also ruler or minister of the same polity).
        Judge = 2,
        /// Civil servant.
        Official = 3,
        /// General.
        General = 4,
        /// Entrepreneur.
        Entrepreneur = 5,
        /// Researcher.
        Researcher = 6,
    }
);

impl RelationKind {
    /// Whether the relation reads the same in both directions.
    pub fn symmetric(self) -> bool {
        !matches!(self, Self::Parent | Self::Mentor)
    }
}

const EXCLUSIVE_TRAITS: &[(Trait, Trait)] = &[
    (Trait::Honest, Trait::Corrupt),
    (Trait::Cruel, Trait::Kind),
    (Trait::Reformer, Trait::Traditionalist),
    (Trait::Ambitious, Trait::Cautious),
];
const EXCLUSIVE_BELIEFS: &[(Belief, Belief)] = &[
    (Belief::Monarchist, Belief::Republican),
    (Belief::Pacifist, Belief::Militarist),
    (Belief::Socialist, Belief::Conservative),
];

/// Where the data of a person comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStatus {
    /// Generated or created by the player.
    Fictional,
    /// Historical person; source and record are mandatory.
    Historical {
        /// Citation of the source (work, database, edition).
        source: String,
        /// Record within the source (page, entry id, URL).
        record: String,
    },
}

/// Skills 0..=100.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skills {
    /// Administration.
    pub administration: u8,
    /// Diplomacy.
    pub diplomacy: u8,
    /// Military.
    pub military: u8,
    /// Economy.
    pub economy: u8,
    /// Science.
    pub science: u8,
}

impl Skills {
    fn values(&self) -> [u8; 5] {
        [
            self.administration,
            self.diplomacy,
            self.military,
            self.economy,
            self.science,
        ]
    }
}

/// Editable attributes of a person (everything except id and death).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonDraft {
    /// Full name.
    pub name: String,
    /// Year of birth.
    pub birth: Year,
    /// Polity of origin.
    pub origin: Option<PolityRef>,
    /// Portrait seed (procedural portrait, no external images).
    pub portrait: u32,
    /// Education.
    pub education: Education,
    /// Profession.
    pub profession: Profession,
    /// Skills.
    pub skills: Skills,
    /// Charisma 0..=100.
    pub charisma: u8,
    /// Loyalty to the origin polity 0..=100.
    pub loyalty: u8,
    /// Traits.
    pub traits: BTreeSet<Trait>,
    /// Beliefs.
    pub beliefs: BTreeSet<Belief>,
    /// Source status.
    pub source: SourceStatus,
}

/// A person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Identifier.
    pub id: PersonId,
    /// Attributes.
    pub data: PersonDraft,
    /// Year of death.
    pub death: Option<Year>,
}

impl Person {
    /// Whether the person lives in `year` (born, not dead).
    pub fn alive_in(&self, year: Year) -> bool {
        self.data.birth <= year && self.death.is_none_or(|d| year < d)
    }
    /// Age in `year`.
    pub fn age_in(&self, year: Year) -> i32 {
        year - self.data.birth
    }
}

/// An office of a polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Office {
    /// Identifier.
    pub id: OfficeId,
    /// Polity.
    pub polity: PolityRef,
    /// Kind.
    pub kind: OfficeKind,
    /// Title shown in the UI, e.g. "Bundespräsident".
    pub title: String,
    /// Number of seats (1 for rulers).
    pub seats: u8,
}

/// A current appointment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OfficeAssignment {
    /// Office.
    pub office: OfficeId,
    /// Holder.
    pub person: PersonId,
    /// Year of appointment.
    pub since: Year,
}

/// One step of a career (past or current office).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Career {
    /// Office.
    pub office: OfficeId,
    /// Title at the time of appointment.
    pub title: String,
    /// Polity.
    pub polity: PolityRef,
    /// Kind.
    pub kind: OfficeKind,
    /// First year.
    pub from: Year,
    /// Last year; `None` while held.
    pub to: Option<Year>,
}

/// A relationship between two persons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relationship {
    /// First person (for symmetric kinds the smaller id).
    pub a: PersonId,
    /// Second person.
    pub b: PersonId,
    /// Kind.
    pub kind: RelationKind,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonState {
    /// Persons by id.
    pub persons: BTreeMap<PersonId, Person>,
    /// Offices by id.
    pub offices: BTreeMap<OfficeId, Office>,
    /// Current appointments: (office, person) -> since.
    pub assignments: BTreeMap<(OfficeId, PersonId), Year>,
    /// Careers in chronological order.
    pub careers: BTreeMap<PersonId, Vec<Career>>,
    /// Relationships keyed by (a, b); symmetric kinds with a < b.
    pub relations: BTreeMap<(PersonId, PersonId), RelationKind>,
    /// Next person id.
    pub next_person: u32,
    /// Next office id.
    pub next_office: u32,
}

impl Default for PersonState {
    fn default() -> Self {
        Self {
            persons: BTreeMap::new(),
            offices: BTreeMap::new(),
            assignments: BTreeMap::new(),
            careers: BTreeMap::new(),
            relations: BTreeMap::new(),
            next_person: 1,
            next_office: 1,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonCommand {
    /// Create a person (alive).
    Create(PersonDraft),
    /// Replace the attributes of a person; current offices must stay valid.
    Edit(PersonId, PersonDraft),
    /// Record a death; ends all offices in that year.
    Die(PersonId, Year),
    /// Remove a person who holds no office (with relations and career).
    Remove(PersonId),
    /// Generate fictional persons deterministically from a seed.
    Generate {
        /// Seed.
        seed: u64,
        /// Origin polity.
        origin: Option<PolityRef>,
        /// Reference year (all are adults alive in it).
        year: Year,
        /// Number of persons 1..=50.
        count: u16,
    },
    /// Create an office.
    CreateOffice {
        /// Polity.
        polity: PolityRef,
        /// Kind.
        kind: OfficeKind,
        /// Title.
        title: String,
        /// Seats 1..=50 (rulers: 1).
        seats: u8,
    },
    /// Remove a vacant office.
    RemoveOffice(OfficeId),
    /// Appoint a person to an office.
    Appoint {
        /// Office.
        office: OfficeId,
        /// Person.
        person: PersonId,
        /// Year of appointment.
        year: Year,
    },
    /// Dismiss a person from an office.
    Dismiss {
        /// Office.
        office: OfficeId,
        /// Person.
        person: PersonId,
        /// Year of dismissal.
        year: Year,
    },
    /// Set (or replace) the relationship between two persons.
    Relate(Relationship),
    /// Remove the relationship between two persons.
    Unrelate(PersonId, PersonId),
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonEvent {
    /// Persons created (one for `Create`, several for `Generate`).
    Created(Vec<PersonId>),
    /// An office was created.
    OfficeCreated(OfficeId),
    /// Any other applied change touching these persons.
    Changed(Vec<PersonId>),
    /// An office changed or was removed.
    OfficeChanged(OfficeId),
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonQuery {
    /// Person, career and current offices.
    Person(PersonId),
    /// Office and its holders.
    Office(OfficeId),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonAnswer {
    /// Person with career and current offices.
    Person(Option<(Person, Vec<Career>, Vec<OfficeId>)>),
    /// Office with its holders.
    Office(Option<(Office, Vec<PersonId>)>),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}

fn conflict(msg: String) -> CommandError {
    CommandError::Conflict(msg)
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.trim().len() != s.len() {
        return Err(invalid("text must be 1..=120 bytes without outer spaces"));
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

fn exclusive_conflict<T: Ord + Copy>(set: &BTreeSet<T>, pairs: &[(T, T)]) -> bool {
    pairs
        .iter()
        .any(|(a, b)| set.contains(a) && set.contains(b))
}

/// Validates the attributes of a person.
pub fn validate_draft(d: &PersonDraft) -> Result<(), CommandError> {
    check_text(&d.name)?;
    check_year(d.birth)?;
    if d.skills.values().iter().any(|v| *v > 100) || d.charisma > 100 || d.loyalty > 100 {
        return Err(invalid("skills, charisma and loyalty are 0..=100"));
    }
    if d.traits.len() > MAX_TRAITS || d.beliefs.len() > MAX_TRAITS {
        return Err(invalid("at most 6 traits and 6 beliefs"));
    }
    if exclusive_conflict(&d.traits, EXCLUSIVE_TRAITS) {
        return Err(invalid("contradicting traits"));
    }
    if exclusive_conflict(&d.beliefs, EXCLUSIVE_BELIEFS) {
        return Err(invalid("contradicting beliefs"));
    }
    if let SourceStatus::Historical { source, record } = &d.source {
        check_text(source).map_err(|_| invalid("historical person needs a source"))?;
        check_text(record).map_err(|_| invalid("historical person needs a record"))?;
    }
    Ok(())
}

impl PersonState {
    /// Empty state.
    pub fn new() -> Self {
        Self::default()
    }

    fn person(&self, id: PersonId) -> Result<&Person, CommandError> {
        self.persons
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("person {}", id.0)))
    }

    fn office(&self, id: OfficeId) -> Result<&Office, CommandError> {
        self.offices
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("office {}", id.0)))
    }

    /// Current offices of a person.
    pub fn offices_of(&self, person: PersonId) -> Vec<OfficeId> {
        self.assignments
            .keys()
            .filter(|(_, p)| *p == person)
            .map(|(o, _)| *o)
            .collect()
    }

    /// Current holders of an office.
    pub fn holders(&self, office: OfficeId) -> Vec<PersonId> {
        self.assignments
            .range((office, PersonId(0))..=(office, PersonId(u32::MAX)))
            .map(|((_, p), _)| *p)
            .collect()
    }

    fn is_ancestor(&self, ancestor: PersonId, of: PersonId) -> bool {
        let mut stack = vec![of];
        let mut seen = BTreeSet::new();
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur) {
                continue;
            }
            for ((a, b), k) in &self.relations {
                if *k == RelationKind::Parent && *b == cur {
                    if *a == ancestor {
                        return true;
                    }
                    stack.push(*a);
                }
            }
        }
        false
    }

    /// The office rules for appointing `person` (as `p`) to `office` in `year`.
    fn appointment_allowed(
        &self,
        p: &Person,
        office: &Office,
        year: Year,
    ) -> Result<(), CommandError> {
        if p.data.birth > year {
            return Err(conflict(format!("person {} is not born in {year}", p.id.0)));
        }
        if !p.alive_in(year) || p.death.is_some() {
            return Err(conflict(format!("person {} is dead", p.id.0)));
        }
        if p.age_in(year) < MIN_OFFICE_AGE {
            return Err(conflict(format!("person {} is younger than 16", p.id.0)));
        }
        let held: Vec<&Office> = self
            .offices_of(p.id)
            .into_iter()
            .filter(|o| *o != office.id)
            .map(|o| &self.offices[&o])
            .collect();
        let same = |k: &[OfficeKind]| {
            held.iter()
                .any(|o| o.polity == office.polity && k.contains(&o.kind))
        };
        match office.kind {
            OfficeKind::Ruler if held.iter().any(|o| o.kind == OfficeKind::Ruler) => {
                return Err(conflict("a person rules at most one polity".into()));
            }
            OfficeKind::Judge if same(&[OfficeKind::Ruler, OfficeKind::Minister]) => {
                return Err(conflict("a judge may not be ruler or minister".into()));
            }
            OfficeKind::Ruler | OfficeKind::Minister if same(&[OfficeKind::Judge]) => {
                return Err(conflict("a judge may not be ruler or minister".into()));
            }
            _ => {}
        }
        Ok(())
    }

    /// Validates without side effects.
    pub fn validate(&self, c: &PersonCommand) -> Result<(), CommandError> {
        match c {
            PersonCommand::Create(d) => {
                validate_draft(d)?;
                if self.next_person == u32::MAX {
                    return Err(conflict("person ids exhausted".into()));
                }
            }
            PersonCommand::Edit(id, d) => {
                validate_draft(d)?;
                let mut p = self.person(*id)?.clone();
                if p.death.is_some_and(|death| d.birth > death) {
                    return Err(invalid("birth after death"));
                }
                p.data = d.clone();
                for o in self.offices_of(*id) {
                    let since = self.assignments[&(o, *id)];
                    if p.data.birth > since || p.age_in(since) < MIN_OFFICE_AGE {
                        return Err(conflict(format!(
                            "birth year conflicts with office {}",
                            o.0
                        )));
                    }
                }
                let parents_ok = self.relations.iter().all(|((a, b), k)| {
                    if *k != RelationKind::Parent || (*a != *id && *b != *id) {
                        return true;
                    }
                    let birth = |x: PersonId| {
                        if x == *id {
                            d.birth
                        } else {
                            self.persons[&x].data.birth
                        }
                    };
                    birth(*a) < birth(*b)
                });
                if !parents_ok {
                    return Err(conflict(
                        "parents must be born before their children".into(),
                    ));
                }
            }
            PersonCommand::Die(id, year) => {
                check_year(*year)?;
                let p = self.person(*id)?;
                if p.death.is_some() {
                    return Err(conflict(format!("person {} is already dead", id.0)));
                }
                if *year < p.data.birth {
                    return Err(invalid("death before birth"));
                }
                if self
                    .offices_of(*id)
                    .iter()
                    .any(|o| self.assignments[&(*o, *id)] > *year)
                {
                    return Err(invalid("death before appointment"));
                }
            }
            PersonCommand::Remove(id) => {
                self.person(*id)?;
                if !self.offices_of(*id).is_empty() {
                    return Err(conflict(format!("person {} holds an office", id.0)));
                }
            }
            PersonCommand::Generate { year, count, .. } => {
                check_year(*year)?;
                check_year(year.saturating_sub(80))?;
                if *count == 0 || *count > MAX_GENERATE {
                    return Err(invalid("count must be 1..=50"));
                }
                if u64::from(self.next_person) + u64::from(*count) >= u64::from(u32::MAX) {
                    return Err(conflict("person ids exhausted".into()));
                }
            }
            PersonCommand::CreateOffice {
                polity,
                kind,
                title,
                seats,
            } => {
                check_text(title)?;
                if *seats == 0 || *seats > MAX_SEATS {
                    return Err(invalid("seats must be 1..=50"));
                }
                if *kind == OfficeKind::Ruler {
                    if *seats != 1 {
                        return Err(invalid("a ruler office has exactly one seat"));
                    }
                    if self
                        .offices
                        .values()
                        .any(|o| o.polity == *polity && o.kind == OfficeKind::Ruler)
                    {
                        return Err(conflict(format!(
                            "polity {polity} already has a ruler office"
                        )));
                    }
                }
                if self.next_office == u32::MAX {
                    return Err(conflict("office ids exhausted".into()));
                }
            }
            PersonCommand::RemoveOffice(id) => {
                self.office(*id)?;
                if !self.holders(*id).is_empty() {
                    return Err(conflict(format!("office {} is occupied", id.0)));
                }
            }
            PersonCommand::Appoint {
                office,
                person,
                year,
            } => {
                check_year(*year)?;
                let off = self.office(*office)?;
                let p = self.person(*person)?;
                if self.assignments.contains_key(&(*office, *person)) {
                    return Err(conflict(format!(
                        "person {} already holds office {}",
                        person.0, office.0
                    )));
                }
                if self.holders(*office).len() >= usize::from(off.seats) {
                    return Err(conflict(format!("office {} has no free seat", office.0)));
                }
                self.appointment_allowed(p, off, *year)?;
            }
            PersonCommand::Dismiss {
                office,
                person,
                year,
            } => {
                check_year(*year)?;
                match self.assignments.get(&(*office, *person)) {
                    None => {
                        return Err(CommandError::UnknownTarget(format!(
                            "person {} does not hold office {}",
                            person.0, office.0
                        )));
                    }
                    Some(since) if *year < *since => {
                        return Err(invalid("dismissal before appointment"));
                    }
                    Some(_) => {}
                }
            }
            PersonCommand::Relate(r) => {
                let a = self.person(r.a)?;
                let b = self.person(r.b)?;
                if r.a == r.b {
                    return Err(invalid("a person cannot relate to itself"));
                }
                if r.kind == RelationKind::Parent {
                    if a.data.birth >= b.data.birth {
                        return Err(conflict(
                            "parents must be born before their children".into(),
                        ));
                    }
                    if self.is_ancestor(r.b, r.a) {
                        return Err(conflict("descent must not form a cycle".into()));
                    }
                }
            }
            PersonCommand::Unrelate(a, b) => {
                if !self.relations.contains_key(&(*a, *b))
                    && !self.relations.contains_key(&(*b, *a))
                {
                    return Err(CommandError::UnknownTarget("relationship".into()));
                }
            }
        }
        Ok(())
    }

    fn close_career(&mut self, person: PersonId, office: OfficeId, year: Year) {
        if let Some(c) = self.careers.get_mut(&person).and_then(|v| {
            v.iter_mut()
                .rev()
                .find(|c| c.office == office && c.to.is_none())
        }) {
            c.to = Some(year);
        }
    }

    fn insert_person(&mut self, data: PersonDraft) -> PersonId {
        let id = PersonId(self.next_person);
        self.next_person += 1;
        self.persons.insert(
            id,
            Person {
                id,
                data,
                death: None,
            },
        );
        id
    }

    /// Applies a validated command.
    pub fn apply(&mut self, c: &PersonCommand) -> Vec<PersonEvent> {
        let ev = match c {
            PersonCommand::Create(d) => PersonEvent::Created(vec![self.insert_person(d.clone())]),
            PersonCommand::Edit(id, d) => {
                self.persons.get_mut(id).expect("validated").data = d.clone();
                PersonEvent::Changed(vec![*id])
            }
            PersonCommand::Die(id, year) => {
                for o in self.offices_of(*id) {
                    self.assignments.remove(&(o, *id));
                    self.close_career(*id, o, *year);
                }
                self.persons.get_mut(id).expect("validated").death = Some(*year);
                PersonEvent::Changed(vec![*id])
            }
            PersonCommand::Remove(id) => {
                self.persons.remove(id);
                self.careers.remove(id);
                let mut touched = vec![*id];
                self.relations.retain(|(a, b), _| {
                    if *a == *id || *b == *id {
                        touched.push(if *a == *id { *b } else { *a });
                        false
                    } else {
                        true
                    }
                });
                PersonEvent::Changed(touched)
            }
            PersonCommand::Generate {
                seed,
                origin,
                year,
                count,
            } => {
                let mut rng = DetRng::from_seed(*seed);
                let ids = (0..*count)
                    .map(|_| {
                        let d = generate(&mut rng, *origin, *year);
                        self.insert_person(d)
                    })
                    .collect();
                PersonEvent::Created(ids)
            }
            PersonCommand::CreateOffice {
                polity,
                kind,
                title,
                seats,
            } => {
                let id = OfficeId(self.next_office);
                self.next_office += 1;
                self.offices.insert(
                    id,
                    Office {
                        id,
                        polity: *polity,
                        kind: *kind,
                        title: title.clone(),
                        seats: *seats,
                    },
                );
                PersonEvent::OfficeCreated(id)
            }
            PersonCommand::RemoveOffice(id) => {
                self.offices.remove(id);
                PersonEvent::OfficeChanged(*id)
            }
            PersonCommand::Appoint {
                office,
                person,
                year,
            } => {
                let off = &self.offices[office];
                let entry = Career {
                    office: *office,
                    title: off.title.clone(),
                    polity: off.polity,
                    kind: off.kind,
                    from: *year,
                    to: None,
                };
                self.assignments.insert((*office, *person), *year);
                self.careers.entry(*person).or_default().push(entry);
                PersonEvent::Changed(vec![*person])
            }
            PersonCommand::Dismiss {
                office,
                person,
                year,
            } => {
                self.assignments.remove(&(*office, *person));
                self.close_career(*person, *office, *year);
                PersonEvent::Changed(vec![*person])
            }
            PersonCommand::Relate(r) => {
                self.relations.remove(&(r.a, r.b));
                self.relations.remove(&(r.b, r.a));
                let key = if r.kind.symmetric() && r.b < r.a {
                    (r.b, r.a)
                } else {
                    (r.a, r.b)
                };
                self.relations.insert(key, r.kind);
                PersonEvent::Changed(vec![r.a, r.b])
            }
            PersonCommand::Unrelate(a, b) => {
                self.relations.remove(&(*a, *b));
                self.relations.remove(&(*b, *a));
                PersonEvent::Changed(vec![*a, *b])
            }
        };
        debug_assert!(self.check().is_empty(), "{:?}", self.check());
        vec![ev]
    }

    /// Validates and applies.
    pub fn execute(&mut self, c: &PersonCommand) -> Result<Vec<PersonEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        let mut per_office: BTreeMap<OfficeId, usize> = BTreeMap::new();
        for ((o, p), since) in &self.assignments {
            *per_office.entry(*o).or_default() += 1;
            let (Some(off), Some(person)) = (self.offices.get(o), self.persons.get(p)) else {
                e.push(format!("assignment {}/{} dangling", o.0, p.0));
                continue;
            };
            if person.death.is_some() {
                e.push(format!("dead person {} holds office {}", p.0, o.0));
            }
            if person.data.birth > *since || person.age_in(*since) < MIN_OFFICE_AGE {
                e.push(format!("person {} too young for office {}", p.0, o.0));
            }
            if self.appointment_allowed(person, off, *since).is_err() && person.death.is_none() {
                e.push(format!("appointment {}/{} breaks office rules", o.0, p.0));
            }
            let open = self.careers.get(p).is_some_and(|v| {
                v.iter()
                    .filter(|c| c.office == *o && c.to.is_none())
                    .count()
                    == 1
            });
            if !open {
                e.push(format!("career of {} misses office {}", p.0, o.0));
            }
        }
        for (o, n) in per_office {
            if let Some(off) = self.offices.get(&o)
                && n > usize::from(off.seats)
            {
                e.push(format!("office {} over its seats", o.0));
            }
        }
        let mut rulers = BTreeSet::new();
        for off in self.offices.values() {
            if off.kind == OfficeKind::Ruler && (!rulers.insert(off.polity) || off.seats != 1) {
                e.push(format!(
                    "polity {} has more than one ruler seat",
                    off.polity
                ));
            }
        }
        for (p, v) in &self.careers {
            for c in v.iter().filter(|c| c.to.is_none()) {
                if !self.assignments.contains_key(&(c.office, *p)) {
                    e.push(format!(
                        "open career of {} without office {}",
                        p.0, c.office.0
                    ));
                }
            }
        }
        for person in self.persons.values() {
            if validate_draft(&person.data).is_err() {
                e.push(format!("person {} has invalid attributes", person.id.0));
            }
            if person.death.is_some_and(|d| d < person.data.birth) {
                e.push(format!("person {} dies before birth", person.id.0));
            }
        }
        for ((a, b), k) in &self.relations {
            match (self.persons.get(a), self.persons.get(b)) {
                (Some(pa), Some(pb)) => {
                    if a == b || (k.symmetric() && b < a) {
                        e.push(format!("relationship {}/{} not normalised", a.0, b.0));
                    }
                    if *k == RelationKind::Parent && pa.data.birth >= pb.data.birth {
                        e.push(format!("parent {} not older than {}", a.0, b.0));
                    }
                }
                _ => e.push(format!("relationship {}/{} dangling", a.0, b.0)),
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &PersonQuery) -> PersonAnswer {
        match q {
            PersonQuery::Person(id) => PersonAnswer::Person(self.persons.get(id).map(|p| {
                (
                    p.clone(),
                    self.careers.get(id).cloned().unwrap_or_default(),
                    self.offices_of(*id),
                )
            })),
            PersonQuery::Office(id) => {
                PersonAnswer::Office(self.offices.get(id).map(|o| (o.clone(), self.holders(*id))))
            }
            PersonQuery::Check => PersonAnswer::Check(self.check()),
        }
    }
}

// --- generator (fictional persons only; syllables are own work) ---------------------

const GIVEN_HEAD: &[&str] = &[
    "Al", "Bern", "Cle", "Dor", "El", "Fen", "Gis", "Hal", "Il", "Jor", "Kas", "Lio", "Mar", "Nel",
    "Os", "Per", "Ro", "Sil", "Tam", "Ul", "Ver", "Wen",
];
const GIVEN_TAIL: &[&str] = &[
    "a", "ian", "mar", "wig", "rid", "ena", "olf", "inde", "bert", "is", "ald", "ora",
];
const FAMILY_HEAD: &[&str] = &[
    "Holz", "Stein", "Berg", "Brun", "Feld", "Lind", "Rot", "Kron", "Mohn", "Wald", "Eich", "Sand",
    "Hag", "Rau",
];
const FAMILY_TAIL: &[&str] = &[
    "er", "mann", "ner", "bach", "hof", "inger", "au", "ried", "eck", "ler",
];

fn pick<'a, T>(rng: &mut DetRng, list: &'a [T]) -> &'a T {
    &list[rng.below(list.len() as u64) as usize]
}

fn roll(rng: &mut DetRng, max: u64) -> u8 {
    // Sum of two dice: values cluster in the middle.
    ((rng.below(max / 2 + 1) + rng.below(max / 2 + 1)) as u8).min(100)
}

fn pick_set<T: Copy + Ord>(
    rng: &mut DetRng,
    all: &[T],
    n: u64,
    exclusive: &[(T, T)],
) -> BTreeSet<T> {
    let mut set = BTreeSet::new();
    for _ in 0..n {
        let t = *pick(rng, all);
        set.insert(t);
        if exclusive_conflict(&set, exclusive) {
            set.remove(&t);
        }
    }
    set
}

/// One fictional adult alive in `year`.
pub fn generate(rng: &mut DetRng, origin: Option<PolityRef>, year: Year) -> PersonDraft {
    let name = format!(
        "{}{} {}{}",
        pick(rng, GIVEN_HEAD),
        pick(rng, GIVEN_TAIL),
        pick(rng, FAMILY_HEAD),
        pick(rng, FAMILY_TAIL)
    );
    let age = 20 + rng.below(56) as i32;
    let n_traits = 1 + rng.below(3);
    let n_beliefs = 1 + rng.below(2);
    PersonDraft {
        name,
        birth: year - age,
        origin,
        portrait: rng.next_u64() as u32,
        education: *pick(rng, Education::ALL),
        profession: *pick(rng, Profession::ALL),
        skills: Skills {
            administration: roll(rng, 100),
            diplomacy: roll(rng, 100),
            military: roll(rng, 100),
            economy: roll(rng, 100),
            science: roll(rng, 100),
        },
        charisma: roll(rng, 100),
        loyalty: roll(rng, 100),
        traits: pick_set(rng, Trait::ALL, n_traits, EXCLUSIVE_TRAITS),
        beliefs: pick_set(rng, Belief::ALL, n_beliefs, EXCLUSIVE_BELIEFS),
        source: SourceStatus::Fictional,
    }
}

/// F-08 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct PersonDomain;

impl Domain for PersonDomain {
    const SCHEMA_ID: &'static str = "kod.person";
    const SCHEMA_VERSION: u32 = 1;
    type State = PersonState;
    type Command = PersonCommand;
    type Event = PersonEvent;
    type Query = PersonQuery;
    type Answer = PersonAnswer;

    fn validate(
        state: &PersonState,
        _actor: ActorId,
        c: &PersonCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut PersonState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &PersonCommand,
        events: &mut Vec<PersonEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &PersonState, q: &PersonQuery) -> PersonAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for PersonId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for PersonId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}
impl Encode for OfficeId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for OfficeId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}
impl Encode for SourceStatus {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Fictional => enc.put(&0u8),
            Self::Historical { source, record } => {
                enc.put(&1u8);
                enc.put(source);
                enc.put(record);
            }
        }
    }
}
impl Decode for SourceStatus {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Fictional,
            1 => Self::Historical {
                source: dec.get()?,
                record: dec.get()?,
            },
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "SourceStatus",
                    tag: u32::from(tag),
                });
            }
        })
    }
}
struct_codec!(Skills {
    administration,
    diplomacy,
    military,
    economy,
    science
});
struct_codec!(PersonDraft {
    name,
    birth,
    origin,
    portrait,
    education,
    profession,
    skills,
    charisma,
    loyalty,
    traits,
    beliefs,
    source
});
struct_codec!(Person { id, data, death });
struct_codec!(Office {
    id,
    polity,
    kind,
    title,
    seats
});
struct_codec!(OfficeAssignment {
    office,
    person,
    since
});
struct_codec!(Career {
    office,
    title,
    polity,
    kind,
    from,
    to
});
struct_codec!(Relationship { a, b, kind });
struct_codec!(PersonState {
    persons,
    offices,
    assignments,
    careers,
    relations,
    next_person,
    next_office
});

impl Encode for PersonCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Create(d) => {
                enc.put(&0u8);
                enc.put(d);
            }
            Self::Edit(id, d) => {
                enc.put(&1u8);
                enc.put(id);
                enc.put(d);
            }
            Self::Die(id, y) => {
                enc.put(&2u8);
                enc.put(id);
                enc.put(y);
            }
            Self::Remove(id) => {
                enc.put(&3u8);
                enc.put(id);
            }
            Self::Generate {
                seed,
                origin,
                year,
                count,
            } => {
                enc.put(&4u8);
                enc.put(seed);
                enc.put(origin);
                enc.put(year);
                enc.put(count);
            }
            Self::CreateOffice {
                polity,
                kind,
                title,
                seats,
            } => {
                enc.put(&5u8);
                enc.put(polity);
                enc.put(kind);
                enc.put(title);
                enc.put(seats);
            }
            Self::RemoveOffice(id) => {
                enc.put(&6u8);
                enc.put(id);
            }
            Self::Appoint {
                office,
                person,
                year,
            } => {
                enc.put(&7u8);
                enc.put(office);
                enc.put(person);
                enc.put(year);
            }
            Self::Dismiss {
                office,
                person,
                year,
            } => {
                enc.put(&8u8);
                enc.put(office);
                enc.put(person);
                enc.put(year);
            }
            Self::Relate(r) => {
                enc.put(&9u8);
                enc.put(r);
            }
            Self::Unrelate(a, b) => {
                enc.put(&10u8);
                enc.put(a);
                enc.put(b);
            }
        }
    }
}
impl Decode for PersonCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Create(dec.get()?),
            1 => Self::Edit(dec.get()?, dec.get()?),
            2 => Self::Die(dec.get()?, dec.get()?),
            3 => Self::Remove(dec.get()?),
            4 => Self::Generate {
                seed: dec.get()?,
                origin: dec.get()?,
                year: dec.get()?,
                count: dec.get()?,
            },
            5 => Self::CreateOffice {
                polity: dec.get()?,
                kind: dec.get()?,
                title: dec.get()?,
                seats: dec.get()?,
            },
            6 => Self::RemoveOffice(dec.get()?),
            7 => Self::Appoint {
                office: dec.get()?,
                person: dec.get()?,
                year: dec.get()?,
            },
            8 => Self::Dismiss {
                office: dec.get()?,
                person: dec.get()?,
                year: dec.get()?,
            },
            9 => Self::Relate(dec.get()?),
            10 => Self::Unrelate(dec.get()?, dec.get()?),
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "PersonCommand",
                    tag: u32::from(tag),
                });
            }
        })
    }
}
impl Encode for PersonEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Created(ids) => {
                enc.put(&0u8);
                enc.put(ids);
            }
            Self::OfficeCreated(id) => {
                enc.put(&1u8);
                enc.put(id);
            }
            Self::Changed(ids) => {
                enc.put(&2u8);
                enc.put(ids);
            }
            Self::OfficeChanged(id) => {
                enc.put(&3u8);
                enc.put(id);
            }
        }
    }
}
impl Decode for PersonEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Created(dec.get()?),
            1 => Self::OfficeCreated(dec.get()?),
            2 => Self::Changed(dec.get()?),
            3 => Self::OfficeChanged(dec.get()?),
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "PersonEvent",
                    tag: u32::from(tag),
                });
            }
        })
    }
}
