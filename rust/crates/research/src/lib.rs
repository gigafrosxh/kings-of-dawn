//! F-26 research, inventions and knowledge transfer (#36).
//!
//! - **Technology** ([`Technology`]): a node of a data-driven graph with a
//!   field, a historical year (game threshold), research cost, an optional
//!   minimum institution and whether it can be patented. The graph travels in
//!   the state (saves), so scenarios and the sandbox can add technologies.
//! - **Prerequisite**: the edges of the graph. [`check_graph`] orders the graph
//!   topologically and refuses unknown prerequisites and cycles; every
//!   command that changes the edges is checked so the graph stays acyclic.
//! - **ResearchProject** ([`Project`]): each institution researches one
//!   technology at a time. Its yearly research points depend on its kind, the
//!   budget, the education of the population and a small seeded variation.
//!   A technology is unlocked only when all its prerequisites are known.
//! - **Early invention** (alternative history): in realism a technology may be
//!   researched before its historical year when its prerequisites and its
//!   institution exist; it costs more the earlier it is (at most four times).
//! - **KnowledgeDiffusion** ([`Diffusion`]): technologies known abroad spread
//!   into the country year by year once their prerequisites are known; a
//!   foreign patent halves the spread. Foreign states follow their own
//!   historical path, ahead or behind.
//! - **Patent** ([`Patent`]): from 1474 (realism) the first inventor of a
//!   patentable technology holds a patent for 20 years. Foreign states pay
//!   licence fees for own patents; a foreign patent can be bypassed by
//!   buying a licence.
//!
//! All constants are game constants, not historical data. Stable tags (C ABI
//! and saves): modes 0..=1, fields 0..=3, institution kinds 0..=5, sources
//! 0..=4.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Technology identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TechId(pub u32);

/// Institution identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstitutionId(pub u32);

/// Foreign state identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForeignId(pub u32);

/// Patent identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PatentId(pub u32);

/// Calendar year (negative before Christ).
pub type Year = i32;

/// Longest name in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Most technologies, institutions or foreign states.
pub const MAX_ENTITIES: usize = 500;
/// Most prerequisites of one technology.
pub const MAX_PREREQUISITES: usize = 8;
/// Highest research cost of a technology, points.
pub const MAX_COST: u64 = 1_000_000;
/// Most institutions (research slots).
pub const MAX_INSTITUTIONS: usize = 12;
/// Kept log entries.
pub const MAX_LOG: usize = 500;
/// Kept yearly records.
pub const MAX_HISTORY: usize = 200;
/// Patents exist in realism from this year (game threshold).
pub const PATENT_SINCE: Year = 1474;
/// Years a patent lasts.
pub const PATENT_YEARS: Year = 20;
/// Extra cost per year of early invention, ‰ of the cost.
pub const EARLY_PER_YEAR: u64 = 5;
/// Highest extra cost of early invention, ‰ (four times the cost in all).
pub const EARLY_MAX: u64 = 3000;
/// Cost reduction per foreign state that knows a technology, ‰.
pub const KNOWN_ABROAD_DISCOUNT: u64 = 100;
/// Highest cost reduction from knowledge abroad, ‰.
pub const KNOWN_ABROAD_MAX: u64 = 400;
/// Diffusion per foreign state that knows a technology, ‰ per year.
pub const DIFFUSION_PER_STATE: u64 = 150;
/// Licence fee per foreign state using an own patent, thousand per year.
pub const ROYALTY: u64 = 500;
/// Most technologies a foreign state learns per year.
pub const FOREIGN_PER_YEAR: usize = 3;
/// Yearly variation of research points, ± ‰.
pub const VARIATION: u64 = 100;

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
id_codec!(TechId, InstitutionId, ForeignId, PatentId);

tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch rules (patents from 1474, early invention costs more).
        Realism = 0,
        /// Free play: technologies can be granted, no early surcharge.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Field of research (the branches of the tree).
    Field {
        /// Writing, mathematics, science, computing.
        Basics = 0,
        /// Metals, machines, production.
        Industry = 1,
        /// Healing, hygiene, medicine.
        Medicine = 2,
        /// Ships, railways, cars, flight.
        Transport = 3,
    }
);

tagged_enum!(
    /// Kind of research institution, ordered by capability.
    InstitutionKind {
        /// Craft workshop (always).
        Workshop = 0,
        /// Monastery school (needs writing).
        Monastery = 1,
        /// University (needs writing).
        University = 2,
        /// Academy of sciences (needs printing).
        Academy = 3,
        /// Industrial laboratory (needs electricity).
        IndustrialLab = 4,
        /// Research centre (needs computers).
        ResearchCentre = 5,
    }
);

impl InstitutionKind {
    /// Research points per year at the normal budget (game value).
    pub fn output(self) -> u64 {
        match self {
            Self::Workshop => 100,
            Self::Monastery => 150,
            Self::University => 300,
            Self::Academy => 500,
            Self::IndustrialLab => 1_000,
            Self::ResearchCentre => 2_000,
        }
    }

    /// Upkeep per year at the normal budget, thousand.
    pub fn upkeep(self) -> u64 {
        match self {
            Self::Workshop => 200,
            Self::Monastery => 300,
            Self::University => 1_000,
            Self::Academy => 2_000,
            Self::IndustrialLab => 4_000,
            Self::ResearchCentre => 8_000,
        }
    }

    /// Key of the technology that must be known to found it.
    pub fn requires(self) -> Option<&'static str> {
        match self {
            Self::Workshop => None,
            Self::Monastery | Self::University => Some("writing"),
            Self::Academy => Some("printing"),
            Self::IndustrialLab => Some("electricity"),
            Self::ResearchCentre => Some("computer"),
        }
    }
}

tagged_enum!(
    /// How a technology became known.
    Source {
        /// Known when the game started.
        Start = 0,
        /// Own research.
        Research = 1,
        /// Knowledge transfer from abroad.
        Transfer = 2,
        /// Licence bought from a foreign patent holder.
        Licence = 3,
        /// Granted in the sandbox.
        Grant = 4,
    }
);

/// A technology (node of the graph).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Technology {
    /// Id.
    pub id: TechId,
    /// Stable key (data id).
    pub key: String,
    /// Display name.
    pub name: String,
    /// Field.
    pub field: Field,
    /// Historical year of the invention (game threshold).
    pub year: Year,
    /// Research cost, points.
    pub cost: u64,
    /// Prerequisites (edges).
    pub prerequisites: Vec<TechId>,
    /// Least institution kind that can research it.
    pub institution: Option<InstitutionKind>,
    /// Can be patented.
    pub patentable: bool,
}

/// A known technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    /// Year it became known.
    pub year: Year,
    /// How.
    pub source: Source,
}

/// A research project of an institution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Project {
    /// Technology.
    pub tech: TechId,
    /// Collected points.
    pub progress: u64,
    /// Cost when started (early surcharge and discount included).
    pub cost: u64,
    /// Start year.
    pub started: Year,
}

/// A research institution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Institution {
    /// Id.
    pub id: InstitutionId,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: InstitutionKind,
    /// Year founded.
    pub founded: Year,
    /// Current project.
    pub project: Option<Project>,
}

/// A foreign state that research knowledge can come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreign {
    /// Id.
    pub id: ForeignId,
    /// Name.
    pub name: String,
    /// Years ahead (positive) or behind of the historical path.
    pub lead: i32,
    /// Known technologies.
    pub known: BTreeSet<TechId>,
}

/// Knowledge of a technology spreading into the country.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Diffusion {
    /// Progress, ‰ (1000 = learned).
    pub progress: u16,
    /// Foreign states that knew it last year.
    pub states: u16,
}

/// A patent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patent {
    /// Id.
    pub id: PatentId,
    /// Technology.
    pub tech: TechId,
    /// Holder; `None` is the own country.
    pub holder: Option<ForeignId>,
    /// Granted.
    pub granted: Year,
    /// Last year in force.
    pub expires: Year,
}

impl Patent {
    /// In force in `year`.
    pub fn active(&self, year: Year) -> bool {
        year <= self.expires
    }
}

/// One year of research.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    /// Year.
    pub year: Year,
    /// Known technologies at its end.
    pub known: u32,
    /// Research points spent.
    pub points: u64,
    /// Technologies learned this year.
    pub learned: u32,
}

/// A chronicle entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Year.
    pub year: Year,
    /// Text.
    pub text: String,
}

/// State of the research of one country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchState {
    /// Current year.
    pub year: Year,
    /// Rules.
    pub mode: Mode,
    /// Graph.
    pub technologies: BTreeMap<TechId, Technology>,
    /// Known technologies.
    pub known: BTreeMap<TechId, Known>,
    /// Institutions.
    pub institutions: BTreeMap<InstitutionId, Institution>,
    /// Foreign states.
    pub foreign: BTreeMap<ForeignId, Foreign>,
    /// Knowledge spreading in.
    pub diffusion: BTreeMap<TechId, Diffusion>,
    /// Patents (expired ones stay for the record).
    pub patents: Vec<Patent>,
    /// Budget, ‰ of normal (0..=2000).
    pub budget: u16,
    /// Education of the population, ‰ (scales research).
    pub education: u16,
    /// Money spent on research, thousand.
    pub spent: u64,
    /// Licence fees received, thousand.
    pub royalties: u64,
    /// Licence fees paid, thousand.
    pub licences: u64,
    /// Yearly records.
    pub history: Vec<Record>,
    /// Chronicle.
    pub log: Vec<LogEntry>,
    /// Next ids.
    pub next_tech: u32,
    /// Next institution id.
    pub next_institution: u32,
    /// Next foreign id.
    pub next_foreign: u32,
    /// Next patent id.
    pub next_patent: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchCommand {
    /// Switch rules.
    SetMode {
        /// Mode.
        mode: Mode,
    },
    /// Add a technology (prerequisites must exist).
    AddTechnology {
        /// Stable key.
        key: String,
        /// Name.
        name: String,
        /// Field.
        field: Field,
        /// Historical year.
        year: Year,
        /// Cost.
        cost: u64,
        /// Prerequisites.
        prerequisites: Vec<TechId>,
        /// Least institution.
        institution: Option<InstitutionKind>,
        /// Patentable.
        patentable: bool,
    },
    /// Replace the prerequisites of a technology (sandbox; refused on a cycle).
    SetPrerequisites {
        /// Technology.
        tech: TechId,
        /// New prerequisites.
        prerequisites: Vec<TechId>,
    },
    /// Found an institution.
    FoundInstitution {
        /// Name.
        name: String,
        /// Kind.
        kind: InstitutionKind,
    },
    /// Close an institution (its project is lost).
    CloseInstitution {
        /// Institution.
        institution: InstitutionId,
    },
    /// Set the budget (‰ of normal, 0..=2000).
    SetBudget {
        /// Level.
        level: u16,
    },
    /// Set the education of the population (‰).
    SetEducation {
        /// Level.
        level: u16,
    },
    /// Start researching a technology at an idle institution.
    StartResearch {
        /// Institution.
        institution: InstitutionId,
        /// Technology.
        tech: TechId,
    },
    /// Cancel the project of an institution.
    CancelResearch {
        /// Institution.
        institution: InstitutionId,
    },
    /// Grant a technology at once (sandbox; prerequisites still needed).
    GrantTechnology {
        /// Technology.
        tech: TechId,
    },
    /// Buy a licence of a foreign patent.
    BuyLicence {
        /// Technology.
        tech: TechId,
    },
    /// Add a foreign state.
    AddForeign {
        /// Name.
        name: String,
        /// Lead in years.
        lead: i32,
    },
    /// A foreign state learns a technology (scenario or sandbox).
    ForeignLearns {
        /// Foreign state.
        foreign: ForeignId,
        /// Technology.
        tech: TechId,
    },
    /// Simulate one year.
    AdvanceYear {
        /// Seed of the year.
        seed: u64,
    },
    /// Move the calendar without simulating.
    SyncYear {
        /// Year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchEvent {
    /// Mode changed.
    ModeChanged {
        /// Mode.
        mode: Mode,
    },
    /// Technology added or its edges changed.
    GraphChanged {
        /// Technology.
        tech: TechId,
    },
    /// Institution founded.
    InstitutionFounded {
        /// Institution.
        institution: InstitutionId,
    },
    /// Institution closed.
    InstitutionClosed {
        /// Institution.
        institution: InstitutionId,
    },
    /// Research started.
    ResearchStarted {
        /// Institution.
        institution: InstitutionId,
        /// Technology.
        tech: TechId,
    },
    /// Research cancelled.
    ResearchCancelled {
        /// Institution.
        institution: InstitutionId,
    },
    /// A technology became known.
    TechnologyLearned {
        /// Technology.
        tech: TechId,
        /// How.
        source: Source,
    },
    /// Patent granted.
    PatentGranted {
        /// Patent.
        patent: PatentId,
    },
    /// Patent expired.
    PatentExpired {
        /// Patent.
        patent: PatentId,
    },
    /// A foreign state learned a technology.
    ForeignLearned {
        /// Foreign state.
        foreign: ForeignId,
        /// Technology.
        tech: TechId,
    },
    /// Budget or education changed.
    SettingsChanged,
    /// A year was simulated.
    YearSimulated {
        /// Year.
        year: Year,
    },
}

/// Status of a technology for the country.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Known.
    Known,
    /// Being researched.
    Researching,
    /// All prerequisites known.
    Available,
    /// A prerequisite is missing.
    Locked,
}

/// Key figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indicators {
    /// Known technologies.
    pub known: u32,
    /// All technologies.
    pub total: u32,
    /// Researchable now.
    pub available: u32,
    /// Institutions (research slots).
    pub slots: u32,
    /// Active projects.
    pub active: u32,
    /// Research points per year (expected).
    pub points: u64,
    /// Budget per year, thousand.
    pub budget_money: u64,
    /// Own patents in force.
    pub own_patents: u32,
    /// Foreign patents in force.
    pub foreign_patents: u32,
    /// Technologies spreading in.
    pub spreading: u32,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchQuery {
    /// Key figures.
    Indicators,
    /// Status of a technology.
    Status {
        /// Technology.
        tech: TechId,
    },
    /// Invariants.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchAnswer {
    /// Key figures.
    Indicators(Indicators),
    /// Status; `None` for an unknown id.
    Status(Option<Status>),
    /// Broken invariants; empty if consistent.
    Check(Vec<String>),
}

/// Error of a technology graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    /// A prerequisite does not exist.
    UnknownPrerequisite {
        /// Technology.
        tech: TechId,
        /// Missing prerequisite.
        missing: TechId,
    },
    /// A technology requires itself (directly or through others).
    Cycle(Vec<TechId>),
}

/// Topological order of a graph (prerequisites first, ties by id); refuses
/// unknown prerequisites and cycles.
pub fn check_graph(techs: &BTreeMap<TechId, Technology>) -> Result<Vec<TechId>, GraphError> {
    let mut indegree: BTreeMap<TechId, usize> = BTreeMap::new();
    let mut dependants: BTreeMap<TechId, Vec<TechId>> = BTreeMap::new();
    for (id, t) in techs {
        indegree.entry(*id).or_insert(0);
        for p in &t.prerequisites {
            if !techs.contains_key(p) {
                return Err(GraphError::UnknownPrerequisite {
                    tech: *id,
                    missing: *p,
                });
            }
            *indegree.entry(*id).or_insert(0) += 1;
            dependants.entry(*p).or_default().push(*id);
        }
    }
    let mut ready: BTreeSet<TechId> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::with_capacity(techs.len());
    while let Some(id) = ready.pop_first() {
        order.push(id);
        for d in dependants.get(&id).into_iter().flatten() {
            let n = indegree.get_mut(d).expect("listed");
            *n -= 1;
            if *n == 0 {
                ready.insert(*d);
            }
        }
    }
    if order.len() < techs.len() {
        let done: BTreeSet<TechId> = order.into_iter().collect();
        let rest = techs
            .keys()
            .copied()
            .filter(|id| !done.contains(id))
            .collect();
        return Err(GraphError::Cycle(rest));
    }
    Ok(order)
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

fn field_name(f: Field) -> &'static str {
    match f {
        Field::Basics => "Grundlagen",
        Field::Industry => "Industrie",
        Field::Medicine => "Medizin",
        Field::Transport => "Verkehr",
    }
}

fn kind_name(k: InstitutionKind) -> &'static str {
    match k {
        InstitutionKind::Workshop => "Werkstatt",
        InstitutionKind::Monastery => "Klosterschule",
        InstitutionKind::University => "Universität",
        InstitutionKind::Academy => "Akademie",
        InstitutionKind::IndustrialLab => "Industrielabor",
        InstitutionKind::ResearchCentre => "Forschungszentrum",
    }
}

impl ResearchState {
    /// Empty state in `year` (realism, no technologies).
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            technologies: BTreeMap::new(),
            known: BTreeMap::new(),
            institutions: BTreeMap::new(),
            foreign: BTreeMap::new(),
            diffusion: BTreeMap::new(),
            patents: Vec::new(),
            budget: 1000,
            education: 500,
            spent: 0,
            royalties: 0,
            licences: 0,
            history: Vec::new(),
            log: Vec::new(),
            next_tech: 1,
            next_institution: 1,
            next_foreign: 1,
            next_patent: 1,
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

    /// Technology by its key.
    pub fn by_key(&self, key: &str) -> Option<TechId> {
        self.technologies
            .values()
            .find(|t| t.key == key)
            .map(|t| t.id)
    }

    /// Name of a technology ("?" if unknown).
    pub fn name_of(&self, tech: TechId) -> &str {
        self.technologies
            .get(&tech)
            .map_or("?", |t| t.name.as_str())
    }

    /// The technology is known.
    pub fn knows(&self, tech: TechId) -> bool {
        self.known.contains_key(&tech)
    }

    /// Prerequisites of `tech` that are not known yet.
    pub fn missing(&self, tech: TechId) -> Vec<TechId> {
        self.technologies.get(&tech).map_or_else(Vec::new, |t| {
            t.prerequisites
                .iter()
                .copied()
                .filter(|p| !self.knows(*p))
                .collect()
        })
    }

    /// Institution researching `tech`.
    pub fn researching(&self, tech: TechId) -> Option<InstitutionId> {
        self.institutions
            .values()
            .find(|i| i.project.is_some_and(|p| p.tech == tech))
            .map(|i| i.id)
    }

    /// Status of a technology.
    pub fn status(&self, tech: TechId) -> Option<Status> {
        self.technologies.get(&tech)?;
        Some(if self.knows(tech) {
            Status::Known
        } else if self.researching(tech).is_some() {
            Status::Researching
        } else if self.missing(tech).is_empty() {
            Status::Available
        } else {
            Status::Locked
        })
    }

    /// Foreign states that know `tech`.
    pub fn known_abroad(&self, tech: TechId) -> u32 {
        self.foreign
            .values()
            .filter(|f| f.known.contains(&tech))
            .count() as u32
    }

    /// Patent in force on `tech`.
    pub fn patent_on(&self, tech: TechId) -> Option<&Patent> {
        self.patents
            .iter()
            .find(|p| p.tech == tech && p.active(self.year))
    }

    /// Years before its historical year that `tech` would be invented now
    /// (0 if not early).
    pub fn years_early(&self, tech: TechId) -> u32 {
        self.technologies
            .get(&tech)
            .map_or(0, |t| (t.year - self.year).max(0) as u32)
    }

    /// Surcharge of early invention, ‰ (realism only).
    pub fn early_surcharge(&self, tech: TechId) -> u64 {
        if self.mode == Mode::Sandbox {
            return 0;
        }
        (u64::from(self.years_early(tech)) * EARLY_PER_YEAR).min(EARLY_MAX)
    }

    /// Discount because foreign states know `tech`, ‰.
    pub fn abroad_discount(&self, tech: TechId) -> u64 {
        (u64::from(self.known_abroad(tech)) * KNOWN_ABROAD_DISCOUNT).min(KNOWN_ABROAD_MAX)
    }

    /// Cost of researching `tech` now (surcharge and discount included).
    pub fn cost_now(&self, tech: TechId) -> u64 {
        let Some(t) = self.technologies.get(&tech) else {
            return 0;
        };
        let factor = 1000 + self.early_surcharge(tech) - self.abroad_discount(tech);
        (t.cost * factor / 1000).max(1)
    }

    /// Research points of an institution per year (without variation).
    pub fn points_of(&self, kind: InstitutionKind) -> u64 {
        kind.output() * u64::from(self.budget) / 1000 * (500 + u64::from(self.education) / 2) / 1000
    }

    /// Days until the project of an institution is done (expected).
    pub fn days_left(&self, institution: InstitutionId) -> Option<u64> {
        let i = self.institutions.get(&institution)?;
        let p = i.project?;
        let per_year = self.points_of(i.kind);
        if per_year == 0 {
            return None;
        }
        Some((p.cost.saturating_sub(p.progress) * 365).div_ceil(per_year))
    }

    /// An institution of at least `kind` exists.
    pub fn has_institution(&self, kind: InstitutionKind) -> bool {
        self.institutions.values().any(|i| i.kind >= kind)
    }

    /// Why `tech` cannot be researched at `institution` now, if so.
    pub fn research_blocker(&self, institution: InstitutionId, tech: TechId) -> Option<String> {
        let Some(t) = self.technologies.get(&tech) else {
            return Some("unknown technology".into());
        };
        let Some(i) = self.institutions.get(&institution) else {
            return Some("unknown institution".into());
        };
        if self.knows(tech) {
            return Some("technology already known".into());
        }
        if i.project.is_some() {
            return Some("institution is busy".into());
        }
        if self.researching(tech).is_some() {
            return Some("technology is already being researched".into());
        }
        if !self.missing(tech).is_empty() {
            return Some("prerequisites missing".into());
        }
        if let Some(need) = t.institution
            && i.kind < need
        {
            return Some("institution too small".into());
        }
        None
    }

    /// Key figures.
    pub fn indicators(&self) -> Indicators {
        Indicators {
            known: self.known.len() as u32,
            total: self.technologies.len() as u32,
            available: self
                .technologies
                .keys()
                .filter(|t| self.status(**t) == Some(Status::Available))
                .count() as u32,
            slots: self.institutions.len() as u32,
            active: self
                .institutions
                .values()
                .filter(|i| i.project.is_some())
                .count() as u32,
            points: self
                .institutions
                .values()
                .map(|i| self.points_of(i.kind))
                .sum(),
            budget_money: self.budget_money(),
            own_patents: self
                .patents
                .iter()
                .filter(|p| p.holder.is_none() && p.active(self.year))
                .count() as u32,
            foreign_patents: self
                .patents
                .iter()
                .filter(|p| p.holder.is_some() && p.active(self.year))
                .count() as u32,
            spreading: self
                .diffusion
                .iter()
                .filter(|(t, d)| d.progress > 0 && !self.knows(**t))
                .count() as u32,
        }
    }

    /// Research budget per year, thousand.
    pub fn budget_money(&self) -> u64 {
        self.institutions
            .values()
            .map(|i| i.kind.upkeep())
            .sum::<u64>()
            * u64::from(self.budget)
            / 1000
    }

    /// Validate a command.
    pub fn validate(&self, c: &ResearchCommand) -> Result<(), CommandError> {
        use ResearchCommand as C;
        match c {
            C::SetMode { mode } => {
                if *mode == self.mode {
                    return Err(conflict("mode unchanged"));
                }
                Ok(())
            }
            C::AddTechnology {
                key,
                name,
                year,
                cost,
                prerequisites,
                ..
            } => {
                check_text(key)?;
                check_text(name)?;
                if self.technologies.len() >= MAX_ENTITIES {
                    return Err(conflict("too many technologies"));
                }
                if self.by_key(key).is_some() {
                    return Err(conflict("key already used"));
                }
                if !YEAR_RANGE.contains(year) {
                    return Err(invalid("year out of range"));
                }
                if *cost == 0 || *cost > MAX_COST {
                    return Err(invalid("cost must be 1..=1000000"));
                }
                self.check_prerequisites(None, prerequisites)
            }
            C::SetPrerequisites {
                tech,
                prerequisites,
            } => {
                if self.mode != Mode::Sandbox {
                    return Err(conflict("only in the sandbox"));
                }
                if !self.technologies.contains_key(tech) {
                    return Err(unknown("technology"));
                }
                self.check_prerequisites(Some(*tech), prerequisites)?;
                if self.knows(*tech) && prerequisites.iter().any(|p| !self.knows(*p)) {
                    return Err(conflict("a known technology needs known prerequisites"));
                }
                let mut graph = self.technologies.clone();
                graph.get_mut(tech).expect("checked").prerequisites = prerequisites.clone();
                check_graph(&graph).map_err(|_| conflict("prerequisites would form a cycle"))?;
                Ok(())
            }
            C::FoundInstitution { name, kind } => {
                check_text(name)?;
                if self.institutions.len() >= MAX_INSTITUTIONS {
                    return Err(conflict("too many institutions"));
                }
                if let Some(key) = kind.requires() {
                    let known = self.by_key(key).is_some_and(|t| self.knows(t));
                    if !known && self.mode == Mode::Realism {
                        return Err(conflict("institution needs a technology"));
                    }
                }
                Ok(())
            }
            C::CloseInstitution { institution } | C::CancelResearch { institution } => {
                let i = self
                    .institutions
                    .get(institution)
                    .ok_or_else(|| unknown("institution"))?;
                if matches!(c, C::CancelResearch { .. }) && i.project.is_none() {
                    return Err(conflict("no project"));
                }
                Ok(())
            }
            C::SetBudget { level } => {
                if *level > 2000 {
                    return Err(invalid("budget must be 0..=2000"));
                }
                Ok(())
            }
            C::SetEducation { level } => {
                if *level > 1000 {
                    return Err(invalid("education must be 0..=1000"));
                }
                Ok(())
            }
            C::StartResearch { institution, tech } => {
                match self.research_blocker(*institution, *tech) {
                    None => Ok(()),
                    Some(why) if why.starts_with("unknown") => Err(unknown(&why)),
                    Some(why) => Err(conflict(&why)),
                }
            }
            C::GrantTechnology { tech } => {
                if self.mode != Mode::Sandbox {
                    return Err(conflict("only in the sandbox"));
                }
                if !self.technologies.contains_key(tech) {
                    return Err(unknown("technology"));
                }
                if self.knows(*tech) {
                    return Err(conflict("technology already known"));
                }
                if !self.missing(*tech).is_empty() {
                    return Err(conflict("prerequisites missing"));
                }
                Ok(())
            }
            C::BuyLicence { tech } => {
                if !self.technologies.contains_key(tech) {
                    return Err(unknown("technology"));
                }
                if self.knows(*tech) {
                    return Err(conflict("technology already known"));
                }
                if !self.missing(*tech).is_empty() {
                    return Err(conflict("prerequisites missing"));
                }
                if !self.patent_on(*tech).is_some_and(|p| p.holder.is_some()) {
                    return Err(conflict("no foreign patent in force"));
                }
                Ok(())
            }
            C::AddForeign { name, lead } => {
                check_text(name)?;
                if self.foreign.len() >= MAX_ENTITIES {
                    return Err(conflict("too many foreign states"));
                }
                if !(-500..=500).contains(lead) {
                    return Err(invalid("lead must be -500..=500 years"));
                }
                Ok(())
            }
            C::ForeignLearns { foreign, tech } => {
                let f = self
                    .foreign
                    .get(foreign)
                    .ok_or_else(|| unknown("foreign state"))?;
                let t = self
                    .technologies
                    .get(tech)
                    .ok_or_else(|| unknown("technology"))?;
                if f.known.contains(tech) {
                    return Err(conflict("already known there"));
                }
                if t.prerequisites.iter().any(|p| !f.known.contains(p)) {
                    return Err(conflict("prerequisites missing there"));
                }
                Ok(())
            }
            C::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last year reached"));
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

    fn check_prerequisites(
        &self,
        tech: Option<TechId>,
        prerequisites: &[TechId],
    ) -> Result<(), CommandError> {
        if prerequisites.len() > MAX_PREREQUISITES {
            return Err(invalid("at most 8 prerequisites"));
        }
        let mut seen = BTreeSet::new();
        for p in prerequisites {
            if !self.technologies.contains_key(p) {
                return Err(unknown("prerequisite"));
            }
            if Some(*p) == tech {
                return Err(conflict("a technology cannot require itself"));
            }
            if !seen.insert(*p) {
                return Err(invalid("duplicate prerequisite"));
            }
        }
        Ok(())
    }

    fn learn(&mut self, tech: TechId, source: Source, ev: &mut Vec<ResearchEvent>) {
        self.known.insert(
            tech,
            Known {
                year: self.year,
                source,
            },
        );
        self.diffusion.remove(&tech);
        // Another institution working on it stops.
        for i in self.institutions.values_mut() {
            if i.project.is_some_and(|p| p.tech == tech) {
                i.project = None;
            }
        }
        let how = match source {
            Source::Start => "bekannt",
            Source::Research => "erforscht",
            Source::Transfer => "durch Wissenstransfer übernommen",
            Source::Licence => "durch Lizenz erworben",
            Source::Grant => "gewährt (Sandbox)",
        };
        let early = self.years_early(tech);
        let name = self.name_of(tech).to_owned();
        if early > 0 && source == Source::Research {
            self.note(format!("{name} {how}, {early} Jahre vor der Geschichte"));
        } else {
            self.note(format!("{name} {how}"));
        }
        ev.push(ResearchEvent::TechnologyLearned { tech, source });
    }

    fn grant_patent(
        &mut self,
        tech: TechId,
        holder: Option<ForeignId>,
        granted: Year,
        ev: &mut Vec<ResearchEvent>,
    ) {
        let id = PatentId(self.next_patent);
        self.next_patent += 1;
        self.patents.push(Patent {
            id,
            tech,
            holder,
            granted,
            expires: granted + PATENT_YEARS - 1,
        });
        let who = holder
            .and_then(|f| self.foreign.get(&f))
            .map_or_else(|| "eigenes Land".to_owned(), |f| f.name.clone());
        let name = self.name_of(tech).to_owned();
        self.note(format!("Patent auf {name} für {who}"));
        ev.push(ResearchEvent::PatentGranted { patent: id });
    }

    fn patents_allowed(&self) -> bool {
        self.mode == Mode::Sandbox || self.year >= PATENT_SINCE
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &ResearchCommand) -> Vec<ResearchEvent> {
        use ResearchCommand as C;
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
                ev.push(ResearchEvent::ModeChanged { mode: *mode });
            }
            C::AddTechnology {
                key,
                name,
                field,
                year,
                cost,
                prerequisites,
                institution,
                patentable,
            } => {
                let id = TechId(self.next_tech);
                self.next_tech += 1;
                self.technologies.insert(
                    id,
                    Technology {
                        id,
                        key: key.clone(),
                        name: name.clone(),
                        field: *field,
                        year: *year,
                        cost: *cost,
                        prerequisites: prerequisites.clone(),
                        institution: *institution,
                        patentable: *patentable,
                    },
                );
                ev.push(ResearchEvent::GraphChanged { tech: id });
            }
            C::SetPrerequisites {
                tech,
                prerequisites,
            } => {
                if let Some(t) = self.technologies.get_mut(tech) {
                    t.prerequisites = prerequisites.clone();
                }
                let name = self.name_of(*tech).to_owned();
                self.note(format!("Voraussetzungen von {name} geändert (Sandbox)"));
                // Projects whose prerequisites are no longer known stop.
                let stale: Vec<InstitutionId> = self
                    .institutions
                    .values()
                    .filter(|i| i.project.is_some_and(|p| !self.missing(p.tech).is_empty()))
                    .map(|i| i.id)
                    .collect();
                for id in stale {
                    if let Some(i) = self.institutions.get_mut(&id) {
                        i.project = None;
                    }
                    ev.push(ResearchEvent::ResearchCancelled { institution: id });
                }
                ev.push(ResearchEvent::GraphChanged { tech: *tech });
            }
            C::FoundInstitution { name, kind } => {
                let id = InstitutionId(self.next_institution);
                self.next_institution += 1;
                self.institutions.insert(
                    id,
                    Institution {
                        id,
                        name: name.clone(),
                        kind: *kind,
                        founded: self.year,
                        project: None,
                    },
                );
                self.note(format!("{} {name} gegründet", kind_name(*kind)));
                ev.push(ResearchEvent::InstitutionFounded { institution: id });
            }
            C::CloseInstitution { institution } => {
                if let Some(i) = self.institutions.remove(institution) {
                    self.note(format!("{} geschlossen", i.name));
                }
                ev.push(ResearchEvent::InstitutionClosed {
                    institution: *institution,
                });
            }
            C::SetBudget { level } => {
                self.budget = *level;
                self.note(format!("Forschungsbudget {} %", level / 10));
                ev.push(ResearchEvent::SettingsChanged);
            }
            C::SetEducation { level } => {
                self.education = *level;
                ev.push(ResearchEvent::SettingsChanged);
            }
            C::StartResearch { institution, tech } => {
                let cost = self.cost_now(*tech);
                let early = self.years_early(*tech);
                let year = self.year;
                let name = self.name_of(*tech).to_owned();
                if let Some(i) = self.institutions.get_mut(institution) {
                    i.project = Some(Project {
                        tech: *tech,
                        progress: 0,
                        cost,
                        started: year,
                    });
                    let at = i.name.clone();
                    if early > 0 {
                        self.note(format!(
                            "{at} erforscht {name} ({early} Jahre vor der Geschichte)"
                        ));
                    } else {
                        self.note(format!("{at} erforscht {name}"));
                    }
                }
                ev.push(ResearchEvent::ResearchStarted {
                    institution: *institution,
                    tech: *tech,
                });
            }
            C::CancelResearch { institution } => {
                if let Some(i) = self.institutions.get_mut(institution) {
                    i.project = None;
                    let at = i.name.clone();
                    self.note(format!("{at}: Forschung abgebrochen"));
                }
                ev.push(ResearchEvent::ResearchCancelled {
                    institution: *institution,
                });
            }
            C::GrantTechnology { tech } => self.learn(*tech, Source::Grant, &mut ev),
            C::BuyLicence { tech } => {
                let fee = self.cost_now(*tech) * 10;
                self.licences += fee;
                self.learn(*tech, Source::Licence, &mut ev);
            }
            C::AddForeign { name, lead } => {
                let id = ForeignId(self.next_foreign);
                self.next_foreign += 1;
                self.foreign.insert(
                    id,
                    Foreign {
                        id,
                        name: name.clone(),
                        lead: *lead,
                        known: BTreeSet::new(),
                    },
                );
            }
            C::ForeignLearns { foreign, tech } => self.foreign_learns(*foreign, *tech, &mut ev),
            C::AdvanceYear { seed } => self.simulate(*seed, &mut ev),
            C::SyncYear { year } => self.year = *year,
        }
        ev
    }

    fn foreign_learns(&mut self, foreign: ForeignId, tech: TechId, ev: &mut Vec<ResearchEvent>) {
        let first = !self.knows(tech) && self.known_abroad(tech) == 0;
        let patentable = self.technologies.get(&tech).is_some_and(|t| t.patentable);
        if let Some(f) = self.foreign.get_mut(&foreign) {
            f.known.insert(tech);
        }
        ev.push(ResearchEvent::ForeignLearned { foreign, tech });
        if first && patentable && self.patents_allowed() && self.patent_on(tech).is_none() {
            self.grant_patent(tech, Some(foreign), self.year, ev);
        }
    }

    fn simulate(&mut self, seed: u64, ev: &mut Vec<ResearchEvent>) {
        let rng = DetRng::from_seed(seed);
        let mut points_year = 0u64;
        let known_before = self.known.len();
        // 1. Own research.
        let ids: Vec<InstitutionId> = self.institutions.keys().copied().collect();
        for id in ids {
            let i = &self.institutions[&id];
            let Some(p) = i.project else {
                continue;
            };
            let mut r = rng.fork(u64::from(id.0));
            let base = self.points_of(i.kind);
            let points = base * (1000 - VARIATION + r.below(2 * VARIATION + 1)) / 1000;
            points_year += points;
            let progress = p.progress + points;
            if progress >= p.cost {
                let tech = p.tech;
                self.learn(tech, Source::Research, ev);
                let patentable = self.technologies.get(&tech).is_some_and(|t| t.patentable);
                if patentable && self.patents_allowed() && self.patent_on(tech).is_none() {
                    self.grant_patent(tech, None, self.year, ev);
                }
            } else if let Some(i) = self.institutions.get_mut(&id) {
                i.project = Some(Project { progress, ..p });
            }
        }
        // 2. Knowledge spreads in from abroad.
        let candidates: Vec<TechId> = self
            .technologies
            .keys()
            .copied()
            .filter(|t| !self.knows(*t) && self.known_abroad(*t) > 0 && self.missing(*t).is_empty())
            .collect();
        let openness = 500 + u64::from(self.education) / 2;
        for tech in candidates {
            let states = self.known_abroad(tech);
            let mut gain = u64::from(states) * DIFFUSION_PER_STATE * openness / 1000;
            if self.patent_on(tech).is_some_and(|p| p.holder.is_some()) {
                gain /= 2;
            }
            let d = self.diffusion.entry(tech).or_insert(Diffusion {
                progress: 0,
                states: 0,
            });
            d.progress = (u64::from(d.progress) + gain).min(1000) as u16;
            d.states = states as u16;
            if d.progress >= 1000 {
                self.learn(tech, Source::Transfer, ev);
            }
        }
        // 3. Foreign states follow their own path; they pay for own patents.
        let foreign: Vec<ForeignId> = self.foreign.keys().copied().collect();
        let order = check_graph(&self.technologies).unwrap_or_default();
        for f in foreign {
            let (lead, known) = {
                let s = &self.foreign[&f];
                (s.lead, s.known.clone())
            };
            let horizon = self.year.saturating_add(lead);
            let mut learned = 0;
            let mut have = known.clone();
            for tech in &order {
                if learned >= FOREIGN_PER_YEAR {
                    break;
                }
                let t = &self.technologies[tech];
                if have.contains(tech)
                    || t.year > horizon
                    || t.prerequisites.iter().any(|p| !have.contains(p))
                {
                    continue;
                }
                have.insert(*tech);
                self.foreign_learns(f, *tech, ev);
                learned += 1;
            }
            let users = self
                .patents
                .iter()
                .filter(|p| p.holder.is_none() && p.active(self.year) && have.contains(&p.tech))
                .count() as u64;
            self.royalties += users * ROYALTY;
        }
        // 4. Money.
        self.spent += self.budget_money();
        // 5. Patents run out.
        let year = self.year;
        let expiring: Vec<(PatentId, TechId)> = self
            .patents
            .iter()
            .filter(|p| p.expires == year)
            .map(|p| (p.id, p.tech))
            .collect();
        for (id, tech) in expiring {
            let name = self.name_of(tech).to_owned();
            self.note(format!("Patent auf {name} erloschen"));
            ev.push(ResearchEvent::PatentExpired { patent: id });
        }
        self.history.push(Record {
            year,
            known: self.known.len() as u32,
            points: points_year,
            learned: (self.known.len() - known_before) as u32,
        });
        if self.history.len() > MAX_HISTORY {
            let drop = self.history.len() - MAX_HISTORY;
            self.history.drain(..drop);
        }
        self.year += 1;
        ev.push(ResearchEvent::YearSimulated { year });
    }

    /// Answer a query.
    pub fn answer(&self, q: &ResearchQuery) -> ResearchAnswer {
        match q {
            ResearchQuery::Indicators => ResearchAnswer::Indicators(self.indicators()),
            ResearchQuery::Status { tech } => ResearchAnswer::Status(self.status(*tech)),
            ResearchQuery::Check => ResearchAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        match check_graph(&self.technologies) {
            Ok(_) => {}
            Err(GraphError::Cycle(c)) => e.push(format!("cycle through {} technologies", c.len())),
            Err(GraphError::UnknownPrerequisite { tech, .. }) => {
                e.push(format!("technology {} has an unknown prerequisite", tech.0));
            }
        }
        let mut keys = BTreeSet::new();
        for (id, t) in &self.technologies {
            if *id != t.id || id.0 == 0 || id.0 >= self.next_tech {
                e.push(format!("technology id {}", id.0));
            }
            if check_text(&t.key).is_err() || check_text(&t.name).is_err() || !keys.insert(&t.key) {
                e.push(format!("technology {} key or name", id.0));
            }
            if t.cost == 0 || t.cost > MAX_COST || t.prerequisites.len() > MAX_PREREQUISITES {
                e.push(format!("technology {} cost or prerequisites", id.0));
            }
        }
        for tech in self.known.keys() {
            if !self.technologies.contains_key(tech) {
                e.push(format!("known technology {} does not exist", tech.0));
            } else if !self.missing(*tech).is_empty() {
                e.push(format!(
                    "technology {} known without its prerequisites",
                    tech.0
                ));
            }
        }
        let mut busy = BTreeSet::new();
        for (id, i) in &self.institutions {
            if *id != i.id || id.0 == 0 || id.0 >= self.next_institution {
                e.push(format!("institution id {}", id.0));
            }
            if let Some(p) = i.project {
                if !self.technologies.contains_key(&p.tech) || self.knows(p.tech) {
                    e.push(format!("institution {} project", id.0));
                } else if !self.missing(p.tech).is_empty() {
                    e.push(format!(
                        "institution {} researches without prerequisites",
                        id.0
                    ));
                }
                if !busy.insert(p.tech) {
                    e.push(format!("technology {} researched twice", p.tech.0));
                }
                if p.cost == 0 || p.progress >= p.cost {
                    e.push(format!("institution {} progress", id.0));
                }
            }
        }
        if self.institutions.len() > MAX_INSTITUTIONS {
            e.push("too many institutions".into());
        }
        for (id, f) in &self.foreign {
            if *id != f.id || id.0 == 0 || id.0 >= self.next_foreign {
                e.push(format!("foreign id {}", id.0));
            }
            for t in &f.known {
                match self.technologies.get(t) {
                    None => e.push(format!("foreign {} knows a missing technology", id.0)),
                    Some(tech) if tech.prerequisites.iter().any(|p| !f.known.contains(p)) => {
                        e.push(format!(
                            "foreign {} knows {} without prerequisites",
                            id.0, t.0
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
        for (t, d) in &self.diffusion {
            if !self.technologies.contains_key(t) || d.progress > 1000 {
                e.push(format!("diffusion {}", t.0));
            }
        }
        let mut active = BTreeSet::new();
        for p in &self.patents {
            if p.id.0 == 0 || p.id.0 >= self.next_patent || !self.technologies.contains_key(&p.tech)
            {
                e.push(format!("patent {}", p.id.0));
            }
            if p.holder.is_some_and(|f| !self.foreign.contains_key(&f)) {
                e.push(format!("patent {} holder", p.id.0));
            }
            if p.expires != p.granted + PATENT_YEARS - 1 {
                e.push(format!("patent {} term", p.id.0));
            }
            if p.active(self.year) && !active.insert(p.tech) {
                e.push(format!("two patents on technology {}", p.tech.0));
            }
        }
        if self.budget > 2000 || self.education > 1000 {
            e.push("budget or education out of range".into());
        }
        e
    }

    /// Field name in German.
    pub fn field_name(field: Field) -> &'static str {
        field_name(field)
    }

    /// Institution kind name in German.
    pub fn kind_name(kind: InstitutionKind) -> &'static str {
        kind_name(kind)
    }
}

/// Domain glue.
pub struct ResearchDomain;

impl Domain for ResearchDomain {
    const SCHEMA_ID: &'static str = "kod.research";
    const SCHEMA_VERSION: u32 = 1;
    type State = ResearchState;
    type Command = ResearchCommand;
    type Event = ResearchEvent;
    type Query = ResearchQuery;
    type Answer = ResearchAnswer;

    fn validate(
        state: &ResearchState,
        _actor: ActorId,
        c: &ResearchCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut ResearchState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &ResearchCommand,
        events: &mut Vec<ResearchEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &ResearchState, q: &ResearchQuery) -> ResearchAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Technology {
    id,
    key,
    name,
    field,
    year,
    cost,
    prerequisites,
    institution,
    patentable
});
struct_codec!(Known { year, source });
struct_codec!(Project {
    tech,
    progress,
    cost,
    started
});
struct_codec!(Institution {
    id,
    name,
    kind,
    founded,
    project
});
struct_codec!(Foreign {
    id,
    name,
    lead,
    known
});
struct_codec!(Diffusion { progress, states });
struct_codec!(Patent {
    id,
    tech,
    holder,
    granted,
    expires
});
struct_codec!(Record {
    year,
    known,
    points,
    learned
});
struct_codec!(LogEntry { year, text });
struct_codec!(ResearchState {
    year,
    mode,
    technologies,
    known,
    institutions,
    foreign,
    diffusion,
    patents,
    budget,
    education,
    spent,
    royalties,
    licences,
    history,
    log,
    next_tech,
    next_institution,
    next_foreign,
    next_patent
});
variant_codec!(ResearchCommand {
    0 => SetMode { mode },
    1 => AddTechnology { key, name, field, year, cost, prerequisites, institution, patentable },
    2 => SetPrerequisites { tech, prerequisites },
    3 => FoundInstitution { name, kind },
    4 => CloseInstitution { institution },
    5 => SetBudget { level },
    6 => SetEducation { level },
    7 => StartResearch { institution, tech },
    8 => CancelResearch { institution },
    9 => GrantTechnology { tech },
    10 => BuyLicence { tech },
    11 => AddForeign { name, lead },
    12 => ForeignLearns { foreign, tech },
    13 => AdvanceYear { seed },
    14 => SyncYear { year },
});
variant_codec!(ResearchEvent {
    0 => ModeChanged { mode },
    1 => GraphChanged { tech },
    2 => InstitutionFounded { institution },
    3 => InstitutionClosed { institution },
    4 => ResearchStarted { institution, tech },
    5 => ResearchCancelled { institution },
    6 => TechnologyLearned { tech, source },
    7 => PatentGranted { patent },
    8 => PatentExpired { patent },
    9 => ForeignLearned { foreign, tech },
    10 => SettingsChanged {},
    11 => YearSimulated { year },
});

// --- catalogue ---------------------------------------------------------------------

/// One entry of the built-in catalogue: key, name, field, historical year,
/// cost, prerequisite keys, least institution, patentable.
pub type CatalogueEntry = (
    &'static str,
    &'static str,
    Field,
    Year,
    u64,
    &'static [&'static str],
    Option<InstitutionKind>,
    bool,
);

/// Built-in technology graph from antiquity to the future. Years are game
/// thresholds for the historical path (rounded, not dates of record); years
/// after today are speculative.
pub const CATALOGUE: &[CatalogueEntry] = {
    use Field::{Basics as B, Industry as I, Medicine as M, Transport as T};
    use InstitutionKind as K;
    &[
        ("writing", "Schrift", B, -3200, 100, &[], None, false),
        ("wheel", "Rad", T, -3500, 100, &[], None, false),
        ("herbs", "Heilkräuterkunde", M, -2000, 120, &[], None, false),
        (
            "ironworking",
            "Eisenverarbeitung",
            I,
            -1200,
            150,
            &[],
            None,
            false,
        ),
        (
            "mathematics",
            "Mathematik",
            B,
            -600,
            200,
            &["writing"],
            None,
            false,
        ),
        (
            "watermill",
            "Wassermühle",
            I,
            -250,
            250,
            &["ironworking", "mathematics"],
            None,
            false,
        ),
        (
            "paper",
            "Papier",
            B,
            1150,
            300,
            &["writing", "watermill"],
            None,
            false,
        ),
        (
            "blast_furnace",
            "Hochofen",
            I,
            1150,
            400,
            &["ironworking", "watermill"],
            None,
            false,
        ),
        (
            "hospital",
            "Hospitalwesen",
            M,
            1100,
            350,
            &["herbs", "writing"],
            Some(K::Monastery),
            false,
        ),
        (
            "compass",
            "Kompass",
            T,
            1190,
            300,
            &["mathematics", "ironworking"],
            None,
            false,
        ),
        (
            "navigation",
            "Hochseeschifffahrt",
            T,
            1400,
            500,
            &["wheel", "compass"],
            None,
            true,
        ),
        (
            "printing",
            "Buchdruck",
            B,
            1450,
            600,
            &["paper", "ironworking"],
            None,
            true,
        ),
        (
            "anatomy",
            "Anatomie",
            M,
            1543,
            700,
            &["hospital", "printing"],
            Some(K::University),
            false,
        ),
        (
            "science",
            "Wissenschaftliche Methode",
            B,
            1620,
            900,
            &["printing", "mathematics"],
            Some(K::University),
            false,
        ),
        (
            "steam_engine",
            "Dampfmaschine",
            I,
            1712,
            1200,
            &["blast_furnace", "science"],
            None,
            true,
        ),
        (
            "loom",
            "Mechanischer Webstuhl",
            I,
            1785,
            1000,
            &["steam_engine"],
            None,
            true,
        ),
        (
            "vaccination",
            "Impfung",
            M,
            1796,
            1200,
            &["anatomy", "science"],
            None,
            false,
        ),
        (
            "electricity",
            "Elektrizität",
            B,
            1800,
            1500,
            &["science"],
            Some(K::University),
            true,
        ),
        (
            "railway",
            "Eisenbahn",
            T,
            1825,
            1500,
            &["steam_engine"],
            None,
            true,
        ),
        (
            "steamship",
            "Dampfschiff",
            T,
            1838,
            1400,
            &["steam_engine", "navigation"],
            None,
            true,
        ),
        (
            "telegraph",
            "Telegrafie",
            B,
            1837,
            1300,
            &["electricity"],
            None,
            true,
        ),
        (
            "steel",
            "Stahlverfahren",
            I,
            1856,
            1600,
            &["steam_engine"],
            None,
            true,
        ),
        (
            "antisepsis",
            "Antisepsis",
            M,
            1867,
            1400,
            &["vaccination"],
            None,
            false,
        ),
        (
            "chemistry",
            "Industriechemie",
            I,
            1876,
            1800,
            &["steel", "science"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "automobile",
            "Automobil",
            T,
            1886,
            2000,
            &["steel", "chemistry"],
            None,
            true,
        ),
        (
            "xray",
            "Röntgendiagnostik",
            M,
            1895,
            1800,
            &["antisepsis", "electricity"],
            Some(K::University),
            true,
        ),
        (
            "flight",
            "Motorflug",
            T,
            1903,
            2500,
            &["automobile"],
            None,
            true,
        ),
        (
            "assembly",
            "Fließband",
            I,
            1913,
            2500,
            &["steel", "electricity"],
            None,
            true,
        ),
        (
            "quantum",
            "Quantenphysik",
            B,
            1925,
            3500,
            &["electricity"],
            Some(K::University),
            false,
        ),
        (
            "transfusion",
            "Bluttransfusion",
            M,
            1937,
            2500,
            &["antisepsis", "chemistry"],
            None,
            false,
        ),
        (
            "plastics",
            "Kunststoffe",
            I,
            1938,
            3000,
            &["chemistry"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "jet",
            "Strahltriebwerk",
            T,
            1939,
            3500,
            &["flight", "chemistry"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "antibiotics",
            "Antibiotika",
            M,
            1928,
            3000,
            &["antisepsis", "chemistry"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "computer",
            "Computer",
            B,
            1945,
            5000,
            &["quantum", "electricity"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "nuclear",
            "Kernenergie",
            I,
            1954,
            6000,
            &["quantum", "steel"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "polio",
            "Polioimpfstoff",
            M,
            1955,
            4000,
            &["vaccination", "antibiotics"],
            Some(K::IndustrialLab),
            false,
        ),
        (
            "spaceflight",
            "Raumfahrt",
            T,
            1957,
            6000,
            &["flight", "computer"],
            Some(K::ResearchCentre),
            true,
        ),
        (
            "automation",
            "Automatisierung",
            I,
            1960,
            5000,
            &["assembly", "computer"],
            Some(K::IndustrialLab),
            true,
        ),
        (
            "genetics",
            "Gentechnik",
            M,
            1973,
            6000,
            &["antibiotics", "computer"],
            Some(K::ResearchCentre),
            true,
        ),
        (
            "ai",
            "Künstliche Intelligenz",
            B,
            2030,
            12000,
            &["computer"],
            Some(K::ResearchCentre),
            true,
        ),
        (
            "regeneration",
            "Regenerative Medizin",
            M,
            2040,
            15000,
            &["genetics", "ai"],
            Some(K::ResearchCentre),
            true,
        ),
        (
            "fusion",
            "Kernfusion",
            I,
            2060,
            30000,
            &["automation", "quantum"],
            Some(K::ResearchCentre),
            true,
        ),
        (
            "interplanetary",
            "Interplanetare Raumfahrt",
            T,
            2080,
            30000,
            &["spaceflight", "fusion"],
            Some(K::ResearchCentre),
            true,
        ),
    ]
};

/// Empty state in `year` with the built-in graph.
pub fn with_catalogue(year: Year) -> ResearchState {
    let mut s = ResearchState::new(year);
    for (key, name, field, y, cost, pre, institution, patentable) in CATALOGUE {
        let prerequisites = pre
            .iter()
            .map(|k| s.by_key(k).expect("catalogue lists prerequisites first"))
            .collect();
        let c = ResearchCommand::AddTechnology {
            key: (*key).into(),
            name: (*name).into(),
            field: *field,
            year: *y,
            cost: *cost,
            prerequisites,
            institution: *institution,
            patentable: *patentable,
        };
        s.validate(&c).expect("catalogue entry");
        s.apply(&c);
    }
    s
}

// --- seed fixture -------------------------------------------------------------------

/// Fictional example country in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> ResearchState {
    seed_fixture_at(1936)
}

/// Seed of the fixture's simulated year.
pub fn fixture_seed(year: Year) -> u64 {
    0x0F26_7EC4 ^ (year as i64 as u64)
}

/// Name of the `n`-th fixture institution of a kind.
fn fixture_institution_name(kind: InstitutionKind, n: usize) -> &'static str {
    let names: [&str; 3] = match kind {
        InstitutionKind::Workshop => [
            "Werkstatt am Markt",
            "Werkstatt am Fluss",
            "Werkstatt am Tor",
        ],
        InstitutionKind::Monastery => [
            "Klosterschule St. Albin",
            "Klosterschule Heiligenberg",
            "Klosterschule Lindau",
        ],
        InstitutionKind::University => [
            "Landesuniversität",
            "Universität Altstadt",
            "Universität am Strom",
        ],
        InstitutionKind::Academy => [
            "Akademie der Wissenschaften",
            "Königliche Akademie",
            "Akademie Nord",
        ],
        InstitutionKind::IndustrialLab => [
            "Technische Versuchsanstalt",
            "Industrielabor Süd",
            "Chemisches Labor",
        ],
        InstitutionKind::ResearchCentre => [
            "Reichsforschungszentrum",
            "Forschungszentrum Nord",
            "Forschungszentrum Süd",
        ],
    };
    names[n.min(2)]
}

/// Fictional example country in `year` (numbers are invented, not
/// historical): the built-in graph, every technology of the historical path
/// before `year` known, three institutions of the epoch with projects in
/// industry, medicine and transport, three foreign states ahead of, on and
/// behind the path, recent own and foreign patents. The year before `year`
/// is simulated once.
pub fn seed_fixture_at(year: Year) -> ResearchState {
    let start = year.saturating_sub(1).max(*YEAR_RANGE.start());
    let mut s = with_catalogue(start);
    let run = |s: &mut ResearchState, c: ResearchCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    // The historical path: everything invented before the start is known.
    let order = check_graph(&s.technologies).expect("catalogue is acyclic");
    for tech in &order {
        if s.technologies[tech].year < start {
            s.known.insert(
                *tech,
                Known {
                    year: s.technologies[tech].year.max(*YEAR_RANGE.start()),
                    source: Source::Start,
                },
            );
        }
    }
    // Own patents of the last 20 years.
    for tech in &order {
        let t = &s.technologies[tech];
        if t.patentable && t.year >= PATENT_SINCE && t.year < start && t.year > start - PATENT_YEARS
        {
            let mut ev = Vec::new();
            let granted = t.year;
            s.grant_patent(*tech, None, granted, &mut ev);
        }
    }
    // Three institutions: the most advanced kinds the epoch allows.
    let kinds: Vec<InstitutionKind> = InstitutionKind::ALL
        .iter()
        .rev()
        .copied()
        .filter(|k| {
            k.requires()
                .is_none_or(|key| s.by_key(key).is_some_and(|t| s.knows(t)))
        })
        .collect();
    // Two of the best kind and one of the next.
    let picks = [kinds[0], kinds[0], kinds[1.min(kinds.len() - 1)]];
    for (n, kind) in picks.iter().enumerate() {
        let same = picks[..n].iter().filter(|k| *k == kind).count();
        run(
            &mut s,
            ResearchCommand::FoundInstitution {
                name: fixture_institution_name(*kind, same).into(),
                kind: *kind,
            },
        );
    }
    run(&mut s, ResearchCommand::SetEducation { level: 600 });
    // Foreign states ahead of, on and behind the historical path.
    for (name, lead) in [("Nordreich", 15), ("Westbund", 0), ("Südliga", -60)] {
        run(
            &mut s,
            ResearchCommand::AddForeign {
                name: name.into(),
                lead,
            },
        );
        let id = ForeignId(s.next_foreign - 1);
        let horizon = start.saturating_add(lead);
        for tech in &order {
            let t = &s.technologies[tech];
            if t.year <= horizon
                && t.prerequisites
                    .iter()
                    .all(|p| s.foreign[&id].known.contains(p))
            {
                s.foreign.get_mut(&id).expect("added").known.insert(*tech);
            }
        }
    }
    // Foreign patents on what only the leading state knows.
    for tech in &order {
        let t = &s.technologies[tech];
        if t.patentable && !s.knows(*tech) && s.known_abroad(*tech) > 0 && start >= PATENT_SINCE {
            let holder = s
                .foreign
                .values()
                .find(|f| f.known.contains(tech))
                .map(|f| f.id);
            let mut ev = Vec::new();
            let granted = t.year.clamp(start - PATENT_YEARS + 1, start);
            s.grant_patent(*tech, holder, granted, &mut ev);
        }
    }
    // Projects: the earliest available technology of industry, medicine,
    // transport and basics in turn, each at the least capable idle
    // institution able to research it; already part done.
    let mut by_year = order.clone();
    by_year.sort_by_key(|t| (s.technologies[t].year, *t));
    let fields = [
        Field::Industry,
        Field::Medicine,
        Field::Transport,
        Field::Basics,
    ];
    let mut done_share = [60u64, 35, 10].into_iter();
    for field in fields.iter().cycle().take(fields.len() * 3) {
        let mut idle: Vec<&Institution> = s
            .institutions
            .values()
            .filter(|i| i.project.is_none())
            .collect();
        if idle.is_empty() {
            break;
        }
        idle.sort_by_key(|i| (i.kind, i.id));
        let pick = by_year.iter().find_map(|t| {
            if s.technologies[t].field != *field {
                return None;
            }
            idle.iter()
                .find(|i| s.research_blocker(i.id, *t).is_none())
                .map(|i| (i.id, *t))
        });
        let Some((institution, tech)) = pick else {
            continue;
        };
        run(&mut s, ResearchCommand::StartResearch { institution, tech });
        let share = done_share.next().unwrap_or(0);
        if let Some(p) = s
            .institutions
            .get_mut(&institution)
            .and_then(|i| i.project.as_mut())
        {
            p.progress = p.cost * share / 100;
        }
    }
    if start < year {
        run(
            &mut s,
            ResearchCommand::AdvanceYear {
                seed: fixture_seed(year),
            },
        );
    }
    s
}
