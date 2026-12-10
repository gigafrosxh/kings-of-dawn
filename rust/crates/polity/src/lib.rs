//! F-05 polities, territories and national identity (#15).
//!
//! Possession of territory (`owners`) and diplomatic recognition
//! (`recognitions`) are stored separately: changing one never touches the
//! other. A polity is founded on unowned territory or explicitly in exile.
//! Merging adds assets and debts exactly (checked arithmetic) and transfers
//! territory, capitals of the absorbed polity are dropped, its subjects move to
//! the receiving polity. Sovereignty relations never form a cycle.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PolityId(pub u32);

/// Territory identifier (a province of the F-04 editor).
pub type TerritoryId = u32;

/// Maximum length of names, languages, holidays and anthems in bytes.
pub const MAX_TEXT_BYTES: usize = 120;

macro_rules! tagged_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub enum $name { $($(#[$vm])* $v = $n),+ }
        impl $name {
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

tagged_enum!(
    /// Form of state.
    GovernmentForm { /// Monarchy.
        Monarchy = 0, /// Republic.
        Republic = 1, /// Federal state.
        Federation = 2, /// Theocracy.
        Theocracy = 3, /// Confederation.
        Confederation = 4, /// Other form.
        Other = 5 }
);
tagged_enum!(
    /// Lifecycle status.
    Status {
        /// Holds territory.
        Sovereign = 0,
        /// Founded or kept without territory.
        Exile = 1,
        /// Dissolved or merged; kept for history.
        Dissolved = 2,
    }
);
tagged_enum!(
    /// Acquisition of citizenship.
    Citizenship { /// Ius sanguinis.
        Descent = 0, /// Ius soli.
        Birthplace = 1, /// Both rules.
        Mixed = 2 }
);
tagged_enum!(
    /// Kind of dependency of a subject on its overlord.
    RelationKind { /// Colony.
        Colony = 0, /// Protectorate.
        Protectorate = 1, /// Vassal state.
        Vassal = 2 }
);

/// A public holiday.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    /// Month 1..=12.
    pub month: u8,
    /// Day 1..=31.
    pub day: u8,
    /// Name.
    pub name: String,
}

/// National identity attributes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NationalIdentity {
    /// Official languages in order.
    pub languages: Vec<String>,
    /// Public holidays.
    pub holidays: Vec<Holiday>,
    /// Anthem title, if any.
    pub anthem: Option<String>,
}

/// A polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Polity {
    /// Identifier.
    pub id: PolityId,
    /// Name.
    pub name: String,
    /// Form of state.
    pub form: GovernmentForm,
    /// Map colour 0xRRGGBB.
    pub color: u32,
    /// Status.
    pub status: Status,
    /// Capital territory (must be owned).
    pub capital: Option<TerritoryId>,
    /// Seat of government (must be owned).
    pub seat: Option<TerritoryId>,
    /// Citizenship rule.
    pub citizenship: Citizenship,
    /// Identity.
    pub identity: NationalIdentity,
    /// Assets in currency units.
    pub assets: i64,
    /// Debts in currency units.
    pub debts: i64,
}

/// Authoritative state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolityState {
    /// Territories known to the game (provinces); ownership only for these.
    pub territories: BTreeSet<TerritoryId>,
    /// Polities by id, dissolved ones included.
    pub polities: BTreeMap<PolityId, Polity>,
    /// Possession of territory.
    pub owners: BTreeMap<TerritoryId, PolityId>,
    /// Recognition: (recognising polity, recognised polity).
    pub recognitions: BTreeSet<(PolityId, PolityId)>,
    /// Dependencies: subject -> (overlord, kind).
    pub relations: BTreeMap<PolityId, (PolityId, RelationKind)>,
    /// Next polity id.
    pub next_id: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolityCommand {
    /// Found a polity on unowned territory, or with an empty list and `exile`.
    Found {
        /// Name.
        name: String,
        /// Form of state.
        form: GovernmentForm,
        /// Colour 0xRRGGBB.
        color: u32,
        /// Territories (unowned).
        territory: Vec<TerritoryId>,
        /// Explicit exile status (requires empty territory).
        exile: bool,
    },
    /// Rename.
    Rename(PolityId, String),
    /// Dissolve: territory becomes unowned, relations end, recognitions stay as history-free facts removed.
    Dissolve(PolityId),
    /// Merge `from` into `into`.
    Merge {
        /// Absorbed polity.
        from: PolityId,
        /// Receiving polity.
        into: PolityId,
    },
    /// Secede territories of `from` into a new polity.
    Secede {
        /// Parent polity.
        from: PolityId,
        /// Territories (owned by `from`, not all of them).
        territory: Vec<TerritoryId>,
        /// Name.
        name: String,
        /// Form of state.
        form: GovernmentForm,
        /// Colour.
        color: u32,
    },
    /// Transfer possession; recognition is unaffected.
    Transfer {
        /// Territories.
        territory: Vec<TerritoryId>,
        /// New owner.
        to: PolityId,
    },
    /// Set capital and seat of government (owned territories).
    SetSeats {
        /// Polity.
        polity: PolityId,
        /// Capital.
        capital: Option<TerritoryId>,
        /// Seat of government.
        seat: Option<TerritoryId>,
    },
    /// Set form of state and colour.
    SetForm(PolityId, GovernmentForm, u32),
    /// Set citizenship rule.
    SetCitizenship(PolityId, Citizenship),
    /// Replace the national identity.
    SetIdentity(PolityId, NationalIdentity),
    /// Make `subject` dependent on `overlord`.
    SetRelation {
        /// Subject.
        subject: PolityId,
        /// Overlord.
        overlord: PolityId,
        /// Kind.
        kind: RelationKind,
    },
    /// End the dependency of `subject`.
    ClearRelation(PolityId),
    /// Make territories known (e.g. provinces created in the F-04 editor); idempotent.
    RegisterTerritories(Vec<TerritoryId>),
    /// Set assets and debts (system/sandbox entry until the budget feature F-15 owns them).
    SetFinances(PolityId, i64, i64),
    /// `by` recognises (`true`) or withdraws recognition of `of`; possession is unaffected.
    Recognize {
        /// Recognising polity.
        by: PolityId,
        /// Recognised polity.
        of: PolityId,
        /// Recognise or withdraw.
        recognized: bool,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolityEvent {
    /// A polity was founded (also by secession).
    Founded(PolityId),
    /// Any other applied change touching these polities.
    Changed(Vec<PolityId>),
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolityQuery {
    /// One polity with its territory.
    Polity(PolityId),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolityAnswer {
    /// Polity and its territories.
    Polity(Option<(Polity, Vec<TerritoryId>)>),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.trim().len() != s.len() {
        return Err(invalid("text must be 1..=120 bytes without outer spaces"));
    }
    Ok(())
}

impl PolityState {
    /// A state with the given territories and no polities.
    pub fn new(territories: impl IntoIterator<Item = TerritoryId>) -> Self {
        Self {
            territories: territories.into_iter().collect(),
            next_id: 1,
            ..Self::default()
        }
    }

    /// Territories owned by a polity.
    pub fn territory_of(&self, id: PolityId) -> Vec<TerritoryId> {
        self.owners
            .iter()
            .filter(|(_, o)| **o == id)
            .map(|(t, _)| *t)
            .collect()
    }

    fn active(&self, id: PolityId) -> Result<&Polity, CommandError> {
        match self.polities.get(&id) {
            Some(p) if p.status != Status::Dissolved => Ok(p),
            Some(_) => Err(CommandError::Conflict(format!(
                "polity {} is dissolved",
                id.0
            ))),
            None => Err(CommandError::UnknownTarget(format!("polity {}", id.0))),
        }
    }

    fn check_territories(&self, list: &[TerritoryId]) -> Result<(), CommandError> {
        let mut seen = BTreeSet::new();
        for t in list {
            if !self.territories.contains(t) {
                return Err(CommandError::UnknownTarget(format!("territory {t}")));
            }
            if !seen.insert(t) {
                return Err(invalid("territory listed twice"));
            }
        }
        Ok(())
    }

    fn overlord_chain_contains(&self, start: PolityId, needle: PolityId) -> bool {
        let mut cur = start;
        let mut steps = 0;
        while let Some((over, _)) = self.relations.get(&cur) {
            if *over == needle {
                return true;
            }
            cur = *over;
            steps += 1;
            if steps > self.polities.len() {
                return true; // defensive: treat a corrupt cycle as a conflict
            }
        }
        false
    }

    /// Validates without side effects.
    pub fn validate(&self, c: &PolityCommand) -> Result<(), CommandError> {
        // The maximum ID is reserved by the firm domain for missing settlements.
        if self.next_id == u32::MAX
            && matches!(
                c,
                PolityCommand::Found { .. } | PolityCommand::Secede { .. }
            )
        {
            return Err(CommandError::Conflict("no polity ids left".into()));
        }
        match c {
            PolityCommand::Found {
                name,
                color,
                territory,
                exile,
                ..
            } => {
                check_text(name)?;
                if *color > 0xFF_FFFF {
                    return Err(invalid("colour must be 0xRRGGBB"));
                }
                match (territory.is_empty(), exile) {
                    (true, false) => {
                        return Err(invalid("founding needs territory or explicit exile status"));
                    }
                    (false, true) => return Err(invalid("exile founding takes no territory")),
                    _ => {}
                }
                self.check_territories(territory)?;
                if territory.iter().any(|t| self.owners.contains_key(t)) {
                    return Err(CommandError::Conflict(
                        "territory already owned; use secession or transfer".into(),
                    ));
                }
                Ok(())
            }
            PolityCommand::Rename(id, name) => {
                check_text(name)?;
                self.active(*id).map(|_| ())
            }
            PolityCommand::Dissolve(id) => {
                self.active(*id)?;
                if self.relations.values().any(|(o, _)| o == id) {
                    return Err(CommandError::Conflict(
                        "release or transfer the subjects first".into(),
                    ));
                }
                Ok(())
            }
            PolityCommand::Merge { from, into } => {
                let (f, i) = (self.active(*from)?, self.active(*into)?);
                if from == into {
                    return Err(invalid("merge two different polities"));
                }
                f.assets
                    .checked_add(i.assets)
                    .ok_or_else(|| CommandError::Conflict("asset overflow".into()))?;
                f.debts
                    .checked_add(i.debts)
                    .ok_or_else(|| CommandError::Conflict("debt overflow".into()))?;
                if self.relations.get(into).is_some_and(|(o, _)| o == from) {
                    return Err(CommandError::Conflict(
                        "a subject cannot absorb its overlord".into(),
                    ));
                }
                Ok(())
            }
            PolityCommand::Secede {
                from,
                territory,
                name,
                color,
                ..
            } => {
                check_text(name)?;
                self.active(*from)?;
                if *color > 0xFF_FFFF || territory.is_empty() {
                    return Err(invalid("secession needs territory and a 0xRRGGBB colour"));
                }
                self.check_territories(territory)?;
                if territory.iter().any(|t| self.owners.get(t) != Some(from)) {
                    return Err(invalid("territory must belong to the parent polity"));
                }
                if territory.len() == self.territory_of(*from).len() {
                    return Err(invalid(
                        "the parent polity must keep territory; rename instead",
                    ));
                }
                Ok(())
            }
            PolityCommand::Transfer { territory, to } => {
                self.active(*to)?;
                if territory.is_empty() {
                    return Err(invalid("no territory"));
                }
                self.check_territories(territory)
            }
            PolityCommand::SetSeats {
                polity,
                capital,
                seat,
            } => {
                self.active(*polity)?;
                for t in [capital, seat].into_iter().flatten() {
                    if self.owners.get(t) != Some(polity) {
                        return Err(invalid("capital and seat must be own territory"));
                    }
                }
                Ok(())
            }
            PolityCommand::SetForm(id, _, color) => {
                if *color > 0xFF_FFFF {
                    return Err(invalid("colour must be 0xRRGGBB"));
                }
                self.active(*id).map(|_| ())
            }
            PolityCommand::SetCitizenship(id, _) => self.active(*id).map(|_| ()),
            PolityCommand::RegisterTerritories(list) => {
                if list.is_empty() || list.len() > 1_000_000 {
                    return Err(invalid("1..=1000000 territories"));
                }
                Ok(())
            }
            PolityCommand::SetFinances(id, assets, debts) => {
                if *assets < 0 || *debts < 0 {
                    return Err(invalid("assets and debts are non-negative"));
                }
                self.active(*id).map(|_| ())
            }
            PolityCommand::SetIdentity(id, identity) => {
                self.active(*id)?;
                if identity.languages.len() > 16 || identity.holidays.len() > 64 {
                    return Err(invalid("at most 16 languages and 64 holidays"));
                }
                for l in &identity.languages {
                    check_text(l)?;
                }
                if let Some(a) = &identity.anthem {
                    check_text(a)?;
                }
                for h in &identity.holidays {
                    check_text(&h.name)?;
                    let days = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
                    if !(1..=12).contains(&h.month)
                        || h.day == 0
                        || h.day > days[(h.month - 1) as usize]
                    {
                        return Err(invalid("invalid holiday date"));
                    }
                }
                Ok(())
            }
            PolityCommand::SetRelation {
                subject, overlord, ..
            } => {
                self.active(*subject)?;
                self.active(*overlord)?;
                if subject == overlord || self.overlord_chain_contains(*overlord, *subject) {
                    return Err(CommandError::Conflict(
                        "dependency would form a cycle".into(),
                    ));
                }
                Ok(())
            }
            PolityCommand::ClearRelation(id) => {
                if self.relations.contains_key(id) {
                    Ok(())
                } else {
                    Err(CommandError::UnknownTarget("no dependency".into()))
                }
            }
            PolityCommand::Recognize { by, of, .. } => {
                self.active(*by)?;
                self.active(*of)?;
                if by == of {
                    Err(invalid("a polity cannot recognise itself"))
                } else {
                    Ok(())
                }
            }
        }
    }

    fn new_polity(
        &mut self,
        name: &str,
        form: GovernmentForm,
        color: u32,
        status: Status,
    ) -> PolityId {
        let id = PolityId(self.next_id);
        self.next_id += 1;
        self.polities.insert(
            id,
            Polity {
                id,
                name: name.to_owned(),
                form,
                color,
                status,
                capital: None,
                seat: None,
                citizenship: Citizenship::Mixed,
                identity: NationalIdentity::default(),
                assets: 0,
                debts: 0,
            },
        );
        id
    }

    /// Keeps capital/seat on own territory and the status in line with territory.
    fn settle(&mut self, id: PolityId) {
        let owned: BTreeSet<TerritoryId> = self.territory_of(id).into_iter().collect();
        if let Some(p) = self.polities.get_mut(&id) {
            if p.status == Status::Dissolved {
                return;
            }
            p.capital = p.capital.filter(|t| owned.contains(t));
            p.seat = p.seat.filter(|t| owned.contains(t));
            p.status = if owned.is_empty() {
                Status::Exile
            } else {
                Status::Sovereign
            };
        }
    }

    fn dissolve(&mut self, id: PolityId) {
        self.owners.retain(|_, o| *o != id);
        self.relations.remove(&id);
        self.recognitions.retain(|(a, b)| *a != id && *b != id);
        if let Some(p) = self.polities.get_mut(&id) {
            p.status = Status::Dissolved;
            p.capital = None;
            p.seat = None;
        }
    }

    /// Applies a validated command.
    pub fn apply(&mut self, c: &PolityCommand) -> Vec<PolityEvent> {
        debug_assert!(self.validate(c).is_ok());
        let touched: Vec<PolityId> = match c {
            PolityCommand::Found {
                name,
                form,
                color,
                territory,
                exile,
            } => {
                let status = if *exile {
                    Status::Exile
                } else {
                    Status::Sovereign
                };
                let id = self.new_polity(name, *form, *color, status);
                for t in territory {
                    self.owners.insert(*t, id);
                }
                return vec![PolityEvent::Founded(id)];
            }
            PolityCommand::Rename(id, name) => {
                self.polities.get_mut(id).expect("validated").name = name.clone();
                vec![*id]
            }
            PolityCommand::Dissolve(id) => {
                self.dissolve(*id);
                vec![*id]
            }
            PolityCommand::Merge { from, into } => {
                let (fa, fd) = {
                    let f = &self.polities[from];
                    (f.assets, f.debts)
                };
                let i = self.polities.get_mut(into).expect("validated");
                i.assets += fa;
                i.debts += fd;
                for o in self.owners.values_mut() {
                    if o == from {
                        *o = *into;
                    }
                }
                let subjects: Vec<PolityId> = self
                    .relations
                    .iter()
                    .filter(|(_, (o, _))| o == from)
                    .map(|(s, _)| *s)
                    .collect();
                for s in subjects {
                    if s == *into {
                        self.relations.remove(&s);
                    } else if let Some(r) = self.relations.get_mut(&s) {
                        r.0 = *into;
                    }
                }
                if let Some(p) = self.polities.get_mut(from) {
                    p.assets = 0;
                    p.debts = 0;
                }
                self.dissolve(*from);
                self.settle(*into);
                vec![*from, *into]
            }
            PolityCommand::Secede {
                from,
                territory,
                name,
                form,
                color,
            } => {
                let id = self.new_polity(name, *form, *color, Status::Sovereign);
                for t in territory {
                    self.owners.insert(*t, id);
                }
                self.settle(*from);
                return vec![PolityEvent::Founded(id)];
            }
            PolityCommand::Transfer { territory, to } => {
                let mut touched = BTreeSet::from([*to]);
                for t in territory {
                    if let Some(prev) = self.owners.insert(*t, *to) {
                        touched.insert(prev);
                    }
                }
                for id in &touched {
                    self.settle(*id);
                }
                touched.into_iter().collect()
            }
            PolityCommand::SetSeats {
                polity,
                capital,
                seat,
            } => {
                let p = self.polities.get_mut(polity).expect("validated");
                p.capital = *capital;
                p.seat = *seat;
                vec![*polity]
            }
            PolityCommand::SetForm(id, form, color) => {
                let p = self.polities.get_mut(id).expect("validated");
                p.form = *form;
                p.color = *color;
                vec![*id]
            }
            PolityCommand::SetCitizenship(id, rule) => {
                self.polities.get_mut(id).expect("validated").citizenship = *rule;
                vec![*id]
            }
            PolityCommand::RegisterTerritories(list) => {
                self.territories.extend(list.iter().copied());
                Vec::new()
            }
            PolityCommand::SetFinances(id, assets, debts) => {
                let p = self.polities.get_mut(id).expect("validated");
                p.assets = *assets;
                p.debts = *debts;
                vec![*id]
            }
            PolityCommand::SetIdentity(id, identity) => {
                self.polities.get_mut(id).expect("validated").identity = identity.clone();
                vec![*id]
            }
            PolityCommand::SetRelation {
                subject,
                overlord,
                kind,
            } => {
                self.relations.insert(*subject, (*overlord, *kind));
                vec![*subject, *overlord]
            }
            PolityCommand::ClearRelation(id) => {
                let (over, _) = self.relations.remove(id).expect("validated");
                vec![*id, over]
            }
            PolityCommand::Recognize { by, of, recognized } => {
                if *recognized {
                    self.recognitions.insert((*by, *of));
                } else {
                    self.recognitions.remove(&(*by, *of));
                }
                vec![*by, *of]
            }
        };
        debug_assert!(self.check().is_empty(), "{:?}", self.check());
        vec![PolityEvent::Changed(touched)]
    }

    /// Validates and applies.
    pub fn execute(&mut self, c: &PolityCommand) -> Result<Vec<PolityEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        for (t, o) in &self.owners {
            if !self.territories.contains(t) {
                e.push(format!("owned territory {t} unknown"));
            }
            match self.polities.get(o) {
                Some(p) if p.status == Status::Sovereign => {}
                _ => e.push(format!("territory {t} owned by inactive polity {}", o.0)),
            }
        }
        for p in self.polities.values() {
            let owned = self.owners.values().any(|o| *o == p.id);
            match p.status {
                Status::Sovereign if !owned => {
                    e.push(format!("sovereign polity {} without territory", p.id.0))
                }
                Status::Exile | Status::Dissolved if owned => {
                    e.push(format!("polity {} owns territory", p.id.0))
                }
                _ => {}
            }
            for t in [p.capital, p.seat].into_iter().flatten() {
                if self.owners.get(&t) != Some(&p.id) {
                    e.push(format!("polity {} seat outside its territory", p.id.0));
                }
            }
        }
        for (s, (o, _)) in &self.relations {
            if self.overlord_chain_contains(*o, *s) {
                e.push(format!("dependency cycle through {}", s.0));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &PolityQuery) -> PolityAnswer {
        match q {
            PolityQuery::Polity(id) => PolityAnswer::Polity(
                self.polities
                    .get(id)
                    .map(|p| (p.clone(), self.territory_of(*id))),
            ),
            PolityQuery::Check => PolityAnswer::Check(self.check()),
        }
    }
}

/// F-05 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct PolityDomain;

impl Domain for PolityDomain {
    const SCHEMA_ID: &'static str = "kod.polity";
    const SCHEMA_VERSION: u32 = 1;
    type State = PolityState;
    type Command = PolityCommand;
    type Event = PolityEvent;
    type Query = PolityQuery;
    type Answer = PolityAnswer;

    fn validate(
        state: &PolityState,
        _actor: ActorId,
        c: &PolityCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut PolityState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &PolityCommand,
        events: &mut Vec<PolityEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &PolityState, q: &PolityQuery) -> PolityAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for PolityId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for PolityId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let id = dec.get()?;
        if id == u32::MAX {
            return Err(DecodeError::Invalid("reserved polity id"));
        }
        Ok(Self(id))
    }
}
impl Encode for Holiday {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.month);
        enc.put(&self.day);
        enc.put(&self.name);
    }
}
impl Decode for Holiday {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            month: dec.get()?,
            day: dec.get()?,
            name: dec.get()?,
        })
    }
}
impl Encode for NationalIdentity {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.languages);
        enc.put(&self.holidays);
        enc.put(&self.anthem);
    }
}
impl Decode for NationalIdentity {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            languages: dec.get()?,
            holidays: dec.get()?,
            anthem: dec.get()?,
        })
    }
}
impl Encode for Polity {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.id);
        enc.put(&self.name);
        enc.put(&self.form);
        enc.put(&self.color);
        enc.put(&self.status);
        enc.put(&self.capital);
        enc.put(&self.seat);
        enc.put(&self.citizenship);
        enc.put(&self.identity);
        enc.put(&self.assets);
        enc.put(&self.debts);
    }
}
impl Decode for Polity {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            id: dec.get()?,
            name: dec.get()?,
            form: dec.get()?,
            color: dec.get()?,
            status: dec.get()?,
            capital: dec.get()?,
            seat: dec.get()?,
            citizenship: dec.get()?,
            identity: dec.get()?,
            assets: dec.get()?,
            debts: dec.get()?,
        })
    }
}
impl Encode for PolityState {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.territories);
        enc.put(&self.polities);
        enc.put(&self.owners);
        enc.put(&self.recognitions);
        enc.put(&self.relations);
        enc.put(&self.next_id);
    }
}
impl Decode for PolityState {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            territories: dec.get()?,
            polities: dec.get()?,
            owners: dec.get()?,
            recognitions: dec.get()?,
            relations: dec.get()?,
            next_id: dec.get()?,
        })
    }
}

impl Encode for PolityCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Found {
                name,
                form,
                color,
                territory,
                exile,
            } => {
                enc.put(&0u8);
                enc.put(name);
                enc.put(form);
                enc.put(color);
                enc.put(territory);
                enc.put(exile);
            }
            Self::Rename(id, n) => {
                enc.put(&1u8);
                enc.put(id);
                enc.put(n);
            }
            Self::Dissolve(id) => {
                enc.put(&2u8);
                enc.put(id);
            }
            Self::Merge { from, into } => {
                enc.put(&3u8);
                enc.put(from);
                enc.put(into);
            }
            Self::Secede {
                from,
                territory,
                name,
                form,
                color,
            } => {
                enc.put(&4u8);
                enc.put(from);
                enc.put(territory);
                enc.put(name);
                enc.put(form);
                enc.put(color);
            }
            Self::Transfer { territory, to } => {
                enc.put(&5u8);
                enc.put(territory);
                enc.put(to);
            }
            Self::SetSeats {
                polity,
                capital,
                seat,
            } => {
                enc.put(&6u8);
                enc.put(polity);
                enc.put(capital);
                enc.put(seat);
            }
            Self::SetForm(id, f, c) => {
                enc.put(&7u8);
                enc.put(id);
                enc.put(f);
                enc.put(c);
            }
            Self::SetCitizenship(id, r) => {
                enc.put(&8u8);
                enc.put(id);
                enc.put(r);
            }
            Self::SetIdentity(id, i) => {
                enc.put(&9u8);
                enc.put(id);
                enc.put(i);
            }
            Self::SetRelation {
                subject,
                overlord,
                kind,
            } => {
                enc.put(&10u8);
                enc.put(subject);
                enc.put(overlord);
                enc.put(kind);
            }
            Self::ClearRelation(id) => {
                enc.put(&11u8);
                enc.put(id);
            }
            Self::RegisterTerritories(list) => {
                enc.put(&14u8);
                enc.put(list);
            }
            Self::SetFinances(id, a, d) => {
                enc.put(&13u8);
                enc.put(id);
                enc.put(a);
                enc.put(d);
            }
            Self::Recognize { by, of, recognized } => {
                enc.put(&12u8);
                enc.put(by);
                enc.put(of);
                enc.put(recognized);
            }
        }
    }
}
impl Decode for PolityCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Found {
                name: dec.get()?,
                form: dec.get()?,
                color: dec.get()?,
                territory: dec.get()?,
                exile: dec.get()?,
            },
            1 => Self::Rename(dec.get()?, dec.get()?),
            2 => Self::Dissolve(dec.get()?),
            3 => Self::Merge {
                from: dec.get()?,
                into: dec.get()?,
            },
            4 => Self::Secede {
                from: dec.get()?,
                territory: dec.get()?,
                name: dec.get()?,
                form: dec.get()?,
                color: dec.get()?,
            },
            5 => Self::Transfer {
                territory: dec.get()?,
                to: dec.get()?,
            },
            6 => Self::SetSeats {
                polity: dec.get()?,
                capital: dec.get()?,
                seat: dec.get()?,
            },
            7 => Self::SetForm(dec.get()?, dec.get()?, dec.get()?),
            8 => Self::SetCitizenship(dec.get()?, dec.get()?),
            9 => Self::SetIdentity(dec.get()?, dec.get()?),
            10 => Self::SetRelation {
                subject: dec.get()?,
                overlord: dec.get()?,
                kind: dec.get()?,
            },
            11 => Self::ClearRelation(dec.get()?),
            14 => Self::RegisterTerritories(dec.get()?),
            13 => Self::SetFinances(dec.get()?, dec.get()?, dec.get()?),
            12 => Self::Recognize {
                by: dec.get()?,
                of: dec.get()?,
                recognized: dec.get()?,
            },
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "PolityCommand",
                    tag: u32::from(tag),
                });
            }
        })
    }
}
impl Encode for PolityEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Founded(id) => {
                enc.put(&0u8);
                enc.put(id);
            }
            Self::Changed(ids) => {
                enc.put(&1u8);
                enc.put(ids);
            }
        }
    }
}
impl Decode for PolityEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Founded(dec.get()?),
            1 => Self::Changed(dec.get()?),
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "PolityEvent",
                    tag: u32::from(tag),
                });
            }
        })
    }
}
