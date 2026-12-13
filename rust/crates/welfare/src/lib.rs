//! F-23 education, health and welfare state (#33).
//!
//! - **EducationLevel** (Bildungsstand): per region, the share of adults (per
//!   mille) by highest level: none, school, vocational training, university.
//!   Literacy is everyone with at least school.
//! - **Education acts with delay**: every simulated year the enrolment of the
//!   school-age cohort (school places and teachers, vocational and university
//!   places, scaled by the education funding) forms a cohort that reaches
//!   adulthood [`EDU_DELAY`] years later. Arriving cohorts replace
//!   1/[`GENERATION`] of the adults. Building schools today changes literacy
//!   only a decade later, and slowly.
//! - **HealthCapacity** (Gesundheitsversorgung): hospital beds and doctors
//!   against the need of the population, the access of the people to care
//!   (infrastructure) and the health funding give a coverage. Coverage lowers
//!   mortality and raises life expectancy ([`mortality`], [`life_expectancy`]).
//! - **EpidemicModel**: an epidemic spreads through a region in yearly steps
//!   (an SIR model with basic reproduction number and lethality). Coverage
//!   slows spread and lowers lethality. Deaths are aggregate expectations with
//!   a seeded swing of ±[`SWING`] %; the model never predicts the death of a
//!   single person. In realism, outbreaks start by seeded chance (more likely
//!   with low coverage); in sandbox they may also be started by hand.
//! - **Pension** (Rente) and **Benefit** (Sozialleistung): a pension per
//!   retiree and benefits per recipient (unemployment, social assistance,
//!   child benefit, health insurance).
//! - **Funding**: benefits need funding. The social budget has a treasury, a
//!   yearly revenue and a yearly allocation per area (education, health,
//!   pensions, benefits). A pension or benefit is refused when the allocation
//!   of its area does not cover all commitments, and an allocation may not
//!   fall below the commitments. Each simulated year credits the revenue and
//!   pays every area its need up to the allocation, pro rata when the
//!   treasury does not suffice; the paid share is the funding of the year.
//! - **Realism** follows game epoch thresholds (pension, benefit kinds,
//!   vocational training) and allows deposits, access changes and epidemics
//!   only in sandbox, where every such override is logged.
//!
//! All constants are game constants, not historical data. Stable tags (C ABI
//! and saves): areas 0..=3, levels 0..=3, place kinds 0..=2, staff 0..=1,
//! benefit kinds 0..=3, modes 0..=1.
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

/// Benefit identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BenefitId(pub u32);

/// Epidemic identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EpidemicId(pub u32);

/// Year (astronomical numbering).
pub type Year = i32;
/// Amount of money in whole currency units.
pub type Money = i64;

/// Maximum name and reason length in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Valid years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Maximum regions, benefits and epidemics each.
pub const MAX_ENTITIES: usize = 1000;
/// Maximum people of a region.
pub const MAX_PEOPLE: u64 = 10_000_000_000;
/// Largest amount of money in any field.
pub const MAX_MONEY: Money = 1_000_000_000_000;
/// Largest amount per recipient and year.
pub const MAX_AMOUNT: Money = 1_000_000;
/// Most yearly records kept.
pub const MAX_HISTORY: usize = 500;
/// Most log entries kept.
pub const MAX_LOG: usize = 500;
/// Years between enrolment and adulthood of a cohort.
pub const EDU_DELAY: Year = 10;
/// Arriving cohorts replace 1/GENERATION of the adults per year.
pub const GENERATION: u64 = 40;
/// School-age years (the children of a region are one school generation).
pub const SCHOOL_YEARS: u64 = 9;
/// Years of vocational training (places hold this many cohorts).
pub const TRAINING_YEARS: u64 = 3;
/// Years of university study (places hold this many cohorts).
pub const STUDY_YEARS: u64 = 5;
/// Pupils one teacher can teach.
pub const PUPILS_PER_TEACHER: u64 = 30;
/// Hospital beds needed per 1000 people.
pub const BEDS_PER_1000: u64 = 5;
/// Doctors needed per 1000 people.
pub const DOCTORS_PER_1000: u64 = 1;
/// Yearly cost of a school place.
pub const COST_SCHOOL_PLACE: Money = 15;
/// Yearly cost of a vocational training place.
pub const COST_TRAINING_PLACE: Money = 30;
/// Yearly cost of a university place.
pub const COST_UNIVERSITY_PLACE: Money = 120;
/// Yearly cost of a teacher.
pub const COST_TEACHER: Money = 250;
/// Yearly cost of a hospital bed.
pub const COST_BED: Money = 150;
/// Yearly cost of a doctor.
pub const COST_DOCTOR: Money = 500;
/// Swing of mortality and epidemics in percent (seeded).
pub const SWING: u64 = 5;
/// Base chance of an outbreak per region and year without care, per mille.
pub const OUTBREAK_CHANCE: u64 = 20;
/// Access gained per year with full health funding in realism, per mille.
pub const ACCESS_GROWTH: u16 = 5;
/// Usual retirement age.
pub const BASE_RETIREMENT_AGE: u8 = 65;
/// Retirement ages allowed.
pub const RETIREMENT_AGES: std::ops::RangeInclusive<u8> = 55..=75;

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
id_codec!(RegionId, BenefitId, EpidemicId);

tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch thresholds; overrides refused.
        Realism = 0,
        /// Free play; overrides logged.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Area of the social budget.
    Area {
        /// Schools, vocational training, universities, teachers.
        Education = 0,
        /// Hospital beds and doctors.
        Health = 1,
        /// Pensions.
        Pensions = 2,
        /// Social benefits.
        Benefits = 3,
    }
);

tagged_enum!(
    /// Highest education level of an adult.
    Level {
        /// No schooling (not literate).
        None = 0,
        /// School.
        School = 1,
        /// Vocational training.
        Vocational = 2,
        /// University.
        University = 3,
    }
);

tagged_enum!(
    /// Kind of education place.
    PlaceKind {
        /// School place.
        School = 0,
        /// Vocational training place.
        Training = 1,
        /// University place.
        University = 2,
    }
);

tagged_enum!(
    /// Kind of staff.
    Staff {
        /// Teachers.
        Teacher = 0,
        /// Doctors.
        Doctor = 1,
    }
);

tagged_enum!(
    /// Kind of social benefit.
    BenefitKind {
        /// Social assistance (share of the people).
        Assistance = 0,
        /// Health insurance (share of the people insured).
        Insurance = 1,
        /// Unemployment benefit (share of the people).
        Unemployment = 2,
        /// Child benefit (share of the children).
        Child = 3,
    }
);

impl BenefitKind {
    /// First year the benefit may be enacted in realism. Game thresholds, not
    /// a claim about any single state.
    pub fn since(self) -> Year {
        match self {
            Self::Assistance => *YEAR_RANGE.start(),
            Self::Insurance => 1883,
            Self::Child => 1900,
            Self::Unemployment => 1911,
        }
    }
}

impl PlaceKind {
    /// First year the place kind may be built in realism (game threshold).
    pub fn since(self) -> Year {
        match self {
            Self::School | Self::University => *YEAR_RANGE.start(),
            Self::Training => 1850,
        }
    }
    /// Yearly cost of one place.
    pub fn cost(self) -> Money {
        match self {
            Self::School => COST_SCHOOL_PLACE,
            Self::Training => COST_TRAINING_PLACE,
            Self::University => COST_UNIVERSITY_PLACE,
        }
    }
}

/// First year a pension may be paid in realism (game threshold).
pub const PENSION_SINCE: Year = 1889;

/// A cohort on its way to adulthood: education shares (‰, by [`Level`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cohort {
    /// Year the cohort reaches adulthood.
    pub arrives: Year,
    /// Shares by level, per mille, summing to 1000.
    pub levels: Vec<u16>,
}

/// A region with its people, education and health capacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Id.
    pub id: RegionId,
    /// Name.
    pub name: String,
    /// Inhabitants.
    pub people: u64,
    /// School-age children (one school generation).
    pub children: u64,
    /// People at or above the usual retirement age.
    pub elderly: u64,
    /// Adults by highest level, per mille, summing to 1000.
    pub education: Vec<u16>,
    /// School places.
    pub school_places: u64,
    /// Vocational training places.
    pub training_places: u64,
    /// University places.
    pub university_places: u64,
    /// Teachers.
    pub teachers: u64,
    /// Hospital beds.
    pub beds: u64,
    /// Doctors.
    pub doctors: u64,
    /// Share of the people who reach care, per mille.
    pub access: u16,
    /// Health coverage of the last year, per mille.
    pub coverage: u16,
    /// Mortality of the last year, deaths per 10 000.
    pub mortality: u16,
    /// Life expectancy at birth, tenths of years.
    pub life_expectancy: u16,
    /// Deaths of the last simulated year (aggregate).
    pub deaths: u64,
    /// Cohorts on their way to adulthood, oldest first.
    pub cohorts: Vec<Cohort>,
}

impl Region {
    /// Literacy, per mille of adults.
    pub fn literacy(&self) -> u16 {
        1000 - self.education.first().copied().unwrap_or(0).min(1000)
    }
}

/// Pension system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pension {
    /// Retirement age.
    pub age: u8,
    /// Yearly amount per retiree; 0 = no pension.
    pub amount: Money,
}

/// A social benefit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Benefit {
    /// Id.
    pub id: BenefitId,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: BenefitKind,
    /// Share of the base (people or children) who receive it, per mille.
    pub share: u16,
    /// Yearly amount per recipient.
    pub amount: Money,
    /// Enacted in.
    pub since: Year,
    /// Paid share of the last year, per mille.
    pub funded: u16,
}

/// An epidemic in a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Epidemic {
    /// Id.
    pub id: EpidemicId,
    /// Name.
    pub name: String,
    /// Region.
    pub region: RegionId,
    /// Basic reproduction number per year, tenths.
    pub r0: u16,
    /// Lethality of an infection without care, per mille.
    pub lethality: u16,
    /// Currently infected.
    pub infected: u64,
    /// Recovered (immune).
    pub recovered: u64,
    /// Deaths so far (aggregate).
    pub deaths: u64,
    /// Outbreak year.
    pub started: Year,
    /// End year.
    pub ended: Option<Year>,
}

/// Payment of one area in one year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    /// Year.
    pub year: Year,
    /// Area.
    pub area: Area,
    /// Need.
    pub need: Money,
    /// Paid.
    pub paid: Money,
}

/// National record of a simulated year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Year.
    pub year: Year,
    /// Literacy, per mille.
    pub literacy: u16,
    /// Health coverage, per mille.
    pub coverage: u16,
    /// Life expectancy, tenths of years.
    pub life_expectancy: u16,
    /// Deaths (aggregate).
    pub deaths: u64,
    /// Of them by epidemics.
    pub epidemic_deaths: u64,
    /// Treasury at year end.
    pub treasury: Money,
}

/// Logged sandbox override or mode change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Year.
    pub year: Year,
    /// What happened.
    pub text: String,
}

/// National indicators (per mille unless noted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Indicators {
    /// Literacy of adults.
    pub literacy: u16,
    /// Health coverage.
    pub coverage: u16,
    /// Funding of the pensions (allocation against need, capped).
    pub pension_funding: u16,
    /// Funding of the benefits (allocation against need, capped).
    pub benefit_funding: u16,
    /// Life expectancy, tenths of years.
    pub life_expectancy: u16,
    /// Mortality, deaths per 10 000.
    pub mortality: u16,
    /// School enrolment of the children.
    pub enrolment: u16,
    /// People.
    pub people: u64,
    /// School places.
    pub school_places: u64,
    /// Hospital beds.
    pub beds: u64,
    /// Retirees.
    pub retirees: u64,
    /// Active epidemics.
    pub epidemics: u32,
}

/// Whole state of the welfare domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WelfareState {
    /// Current year.
    pub year: Year,
    /// Rule set.
    pub mode: Mode,
    /// Regions.
    pub regions: BTreeMap<RegionId, Region>,
    /// Benefits.
    pub benefits: BTreeMap<BenefitId, Benefit>,
    /// Epidemics.
    pub epidemics: BTreeMap<EpidemicId, Epidemic>,
    /// Pension system.
    pub pension: Pension,
    /// Social treasury.
    pub treasury: Money,
    /// Yearly revenue (contributions and state grant).
    pub revenue: Money,
    /// Yearly allocation per area.
    pub allocation: BTreeMap<Area, Money>,
    /// Paid share of the last year per area, per mille.
    pub funded: BTreeMap<Area, u16>,
    /// Payments, oldest first.
    pub payments: Vec<Payment>,
    /// Yearly records, oldest first.
    pub history: Vec<Record>,
    /// Sandbox overrides and mode changes.
    pub log: Vec<LogEntry>,
    /// Next region id.
    pub next_region: u32,
    /// Next benefit id.
    pub next_benefit: u32,
    /// Next epidemic id.
    pub next_epidemic: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WelfareCommand {
    /// Switch realism or sandbox (logged).
    SetMode {
        /// New mode.
        mode: Mode,
    },
    /// Add a region (setup).
    AddRegion {
        /// Name.
        name: String,
        /// Inhabitants.
        people: u64,
        /// School-age children.
        children: u64,
        /// People at or above the usual retirement age.
        elderly: u64,
        /// Adults by level (‰, four values summing to 1000).
        education: Vec<u16>,
        /// Access to care (‰).
        access: u16,
    },
    /// Build (positive) or close (negative) places.
    ChangePlaces {
        /// Region.
        region: RegionId,
        /// Kind.
        kind: PlaceKind,
        /// Change.
        delta: i64,
    },
    /// Hire (positive) or dismiss (negative) staff.
    ChangeStaff {
        /// Region.
        region: RegionId,
        /// Kind.
        staff: Staff,
        /// Change.
        delta: i64,
    },
    /// Add (positive) or remove (negative) hospital beds.
    ChangeBeds {
        /// Region.
        region: RegionId,
        /// Change.
        delta: i64,
    },
    /// Set the access to care of a region (sandbox, logged).
    SetAccess {
        /// Region.
        region: RegionId,
        /// Access (‰).
        access: u16,
        /// Reason for the log.
        reason: String,
    },
    /// Set the yearly allocation of an area.
    SetAllocation {
        /// Area.
        area: Area,
        /// Allocation.
        amount: Money,
    },
    /// Set the yearly revenue.
    SetRevenue {
        /// Revenue.
        amount: Money,
    },
    /// Deposit into the treasury (sandbox, logged).
    Deposit {
        /// Amount.
        amount: Money,
        /// Reason for the log.
        reason: String,
    },
    /// Set the pension; amount 0 abolishes it.
    SetPension {
        /// Retirement age.
        age: u8,
        /// Yearly amount per retiree.
        amount: Money,
    },
    /// Enact a benefit.
    EnactBenefit {
        /// Name.
        name: String,
        /// Kind.
        kind: BenefitKind,
        /// Share of the base (‰).
        share: u16,
        /// Yearly amount per recipient.
        amount: Money,
    },
    /// Change share and amount of a benefit.
    ChangeBenefit {
        /// Benefit.
        benefit: BenefitId,
        /// Share of the base (‰).
        share: u16,
        /// Yearly amount per recipient.
        amount: Money,
    },
    /// Repeal a benefit.
    RepealBenefit {
        /// Benefit.
        benefit: BenefitId,
    },
    /// Start an epidemic (sandbox, logged).
    StartEpidemic {
        /// Region.
        region: RegionId,
        /// Name.
        name: String,
        /// Basic reproduction number per year, tenths (5..=60).
        r0: u16,
        /// Lethality without care (‰, 1..=500).
        lethality: u16,
        /// Initially infected.
        infected: u64,
    },
    /// Simulate one year with a seed.
    AdvanceYear {
        /// Seed of the year.
        seed: u64,
    },
    /// Move to a later year without simulating the years between (cohorts
    /// keep their distance to adulthood).
    SyncYear {
        /// The later year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WelfareEvent {
    /// Mode changed.
    ModeChanged {
        /// New mode.
        mode: Mode,
    },
    /// A region changed.
    RegionChanged {
        /// Region.
        region: RegionId,
    },
    /// Budget (allocation, revenue, treasury) changed.
    BudgetChanged,
    /// Pension changed.
    PensionChanged,
    /// A benefit was enacted, changed or repealed.
    BenefitChanged {
        /// Benefit.
        benefit: BenefitId,
    },
    /// An area was paid less than its need.
    Underfunded {
        /// Area.
        area: Area,
        /// Paid share (‰).
        funded: u16,
    },
    /// An epidemic broke out.
    EpidemicStarted {
        /// Epidemic.
        epidemic: EpidemicId,
    },
    /// An epidemic ended.
    EpidemicEnded {
        /// Epidemic.
        epidemic: EpidemicId,
    },
    /// A year was simulated.
    YearSimulated {
        /// The new year.
        year: Year,
    },
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WelfareQuery {
    /// National indicators.
    Indicators,
    /// Need of an area for the coming year.
    Need {
        /// Area.
        area: Area,
    },
    /// Invariants.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WelfareAnswer {
    /// Indicators.
    Indicators(Indicators),
    /// Need.
    Need(Money),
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

fn check_levels(v: &[u16]) -> bool {
    v.len() == Level::ALL.len() && v.iter().map(|x| u64::from(*x)).sum::<u64>() == 1000
}

fn ratio(have: u64, need: u64) -> u64 {
    if need == 0 {
        1000
    } else {
        (u128::from(have) * 1000 / u128::from(need)).min(1000) as u64
    }
}

fn mul_permille(x: u64, p: u64) -> u64 {
    (u128::from(x) * u128::from(p) / 1000) as u64
}

/// Mortality (deaths per 10 000 and year) at a coverage (‰) before
/// epidemics: 220 without care, 100 with full care. Game constants.
pub fn mortality(coverage: u16) -> u16 {
    (220 - u64::from(coverage.min(1000)) * 120 / 1000) as u16
}

/// Life expectancy (tenths of years) at a coverage (‰) and literacy (‰):
/// 45 years without care, up to 75 with full care and full literacy. Game
/// constants.
pub fn life_expectancy(coverage: u16, literacy: u16) -> u16 {
    (450 + u64::from(coverage.min(1000)) * 250 / 1000 + u64::from(literacy.min(1000)) * 50 / 1000)
        as u16
}

/// Coverage (‰) from bed and doctor supply (‰ of need), access (‰) and
/// health funding (‰).
pub fn coverage(beds: u64, doctors: u64, access: u16, funding: u16) -> u16 {
    let supply = (beds.min(1000) + doctors.min(1000)) / 2;
    mul_permille(
        mul_permille(supply, u64::from(access.min(1000))),
        u64::from(funding.min(1000)),
    ) as u16
}

impl WelfareState {
    /// Empty state in `year` (realism, no regions, no pension).
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            regions: BTreeMap::new(),
            benefits: BTreeMap::new(),
            epidemics: BTreeMap::new(),
            pension: Pension {
                age: BASE_RETIREMENT_AGE,
                amount: 0,
            },
            treasury: 0,
            revenue: 0,
            allocation: Area::ALL.iter().map(|a| (*a, 0)).collect(),
            funded: Area::ALL.iter().map(|a| (*a, 1000)).collect(),
            payments: Vec::new(),
            history: Vec::new(),
            log: Vec::new(),
            next_region: 1,
            next_benefit: 1,
            next_epidemic: 1,
        }
    }

    /// Allocation of an area.
    pub fn allocated(&self, area: Area) -> Money {
        self.allocation.get(&area).copied().unwrap_or(0)
    }

    /// Paid share of the last year of an area (‰).
    pub fn funding(&self, area: Area) -> u16 {
        self.funded.get(&area).copied().unwrap_or(1000)
    }

    /// People.
    pub fn people(&self) -> u64 {
        self.regions.values().map(|r| r.people).sum()
    }

    /// Children.
    pub fn children(&self) -> u64 {
        self.regions.values().map(|r| r.children).sum()
    }

    /// Retirees at the pension age: each year below the usual age adds and
    /// each year above removes 8 % of the elderly (game constant).
    pub fn retirees(&self) -> u64 {
        let elderly: u64 = self.regions.values().map(|r| r.elderly).sum();
        let factor = (1000 + (i64::from(BASE_RETIREMENT_AGE) - i64::from(self.pension.age)) * 80)
            .max(0) as u64;
        mul_permille(elderly, factor)
    }

    /// Recipients of a benefit of `kind` with `share` (‰).
    pub fn recipients(&self, kind: BenefitKind, share: u16) -> u64 {
        let base = if kind == BenefitKind::Child {
            self.children()
        } else {
            self.people()
        };
        mul_permille(base, u64::from(share.min(1000)))
    }

    /// Yearly cost of a benefit of `kind`, `share` and `amount`.
    pub fn benefit_cost(&self, kind: BenefitKind, share: u16, amount: Money) -> Money {
        (self.recipients(kind, share) as i128 * i128::from(amount)).min(i128::from(MAX_MONEY))
            as Money
    }

    /// Need of an area for the coming year.
    pub fn need(&self, area: Area) -> Money {
        let n: i128 = match area {
            Area::Education => self
                .regions
                .values()
                .map(|r| {
                    r.school_places as i128 * i128::from(COST_SCHOOL_PLACE)
                        + r.training_places as i128 * i128::from(COST_TRAINING_PLACE)
                        + r.university_places as i128 * i128::from(COST_UNIVERSITY_PLACE)
                        + r.teachers as i128 * i128::from(COST_TEACHER)
                })
                .sum(),
            Area::Health => self
                .regions
                .values()
                .map(|r| {
                    r.beds as i128 * i128::from(COST_BED)
                        + r.doctors as i128 * i128::from(COST_DOCTOR)
                })
                .sum(),
            Area::Pensions => self.retirees() as i128 * i128::from(self.pension.amount),
            Area::Benefits => self
                .benefits
                .values()
                .map(|b| i128::from(self.benefit_cost(b.kind, b.share, b.amount)))
                .sum(),
        };
        n.min(i128::from(MAX_MONEY)) as Money
    }

    /// Allocation against need of an area (‰, capped at 1000).
    pub fn cover(&self, area: Area) -> u16 {
        ratio(
            self.allocated(area).max(0) as u64,
            self.need(area).max(0) as u64,
        ) as u16
    }

    /// School enrolment of a region (‰) at an education funding (‰): places
    /// and teachers against the children.
    pub fn enrolment(r: &Region, funding: u16) -> u64 {
        let seats = r
            .school_places
            .min(r.teachers.saturating_mul(PUPILS_PER_TEACHER));
        mul_permille(ratio(seats, r.children), u64::from(funding))
    }

    /// The cohort a region enrols now at an education funding (‰).
    pub fn cohort(r: &Region, funding: u16) -> Vec<u16> {
        let school = Self::enrolment(r, funding);
        let size = (r.children / SCHOOL_YEARS).max(1);
        let uni = mul_permille(
            ratio(r.university_places, size * STUDY_YEARS),
            u64::from(funding),
        )
        .min(school);
        let voc = mul_permille(
            ratio(r.training_places, size * TRAINING_YEARS),
            u64::from(funding),
        )
        .min(school - uni);
        vec![
            (1000 - school) as u16,
            (school - uni - voc) as u16,
            voc as u16,
            uni as u16,
        ]
    }

    /// Health coverage of a region at a health funding (‰).
    pub fn region_coverage(r: &Region, funding: u16) -> u16 {
        let beds = ratio(r.beds, mul_permille(r.people, BEDS_PER_1000));
        let doctors = ratio(r.doctors, mul_permille(r.people, DOCTORS_PER_1000));
        coverage(beds, doctors, r.access, funding)
    }

    fn weighted(&self, f: impl Fn(&Region) -> u64, w: impl Fn(&Region) -> u64) -> u16 {
        let total: u64 = self.regions.values().map(&w).sum();
        if total == 0 {
            return 0;
        }
        (self
            .regions
            .values()
            .map(|r| u128::from(f(r)) * u128::from(w(r)))
            .sum::<u128>()
            / u128::from(total)) as u16
    }

    /// National indicators.
    pub fn indicators(&self) -> Indicators {
        let edu = self.funding(Area::Education);
        Indicators {
            literacy: self.weighted(|r| u64::from(r.literacy()), |r| r.people),
            coverage: self.weighted(|r| u64::from(r.coverage), |r| r.people),
            pension_funding: self.cover(Area::Pensions),
            benefit_funding: self.cover(Area::Benefits),
            life_expectancy: self.weighted(|r| u64::from(r.life_expectancy), |r| r.people),
            mortality: self.weighted(|r| u64::from(r.mortality), |r| r.people),
            enrolment: self.weighted(|r| Self::enrolment(r, edu), |r| r.children),
            people: self.people(),
            school_places: self.regions.values().map(|r| r.school_places).sum(),
            beds: self.regions.values().map(|r| r.beds).sum(),
            retirees: self.retirees(),
            epidemics: self
                .epidemics
                .values()
                .filter(|e| e.ended.is_none())
                .count() as u32,
        }
    }

    fn region(&self, id: RegionId) -> Result<&Region, CommandError> {
        self.regions.get(&id).ok_or_else(|| unknown("region"))
    }

    fn sandbox(&self) -> Result<(), CommandError> {
        if self.mode == Mode::Sandbox {
            Ok(())
        } else {
            Err(conflict("only in sandbox"))
        }
    }

    fn check_delta(have: u64, delta: i64) -> Result<(), CommandError> {
        if delta == 0 {
            return Err(invalid("change must not be 0"));
        }
        let now = i128::from(have) + i128::from(delta);
        if now < 0 {
            return Err(conflict("cannot remove more than there is"));
        }
        if now > i128::from(MAX_PEOPLE) {
            return Err(invalid("too many"));
        }
        Ok(())
    }

    /// Validate a command.
    pub fn validate(&self, c: &WelfareCommand) -> Result<(), CommandError> {
        match c {
            WelfareCommand::SetMode { mode } => {
                if *mode == self.mode {
                    return Err(conflict("mode already set"));
                }
                Ok(())
            }
            WelfareCommand::AddRegion {
                name,
                people,
                children,
                elderly,
                education,
                access,
            } => {
                check_text(name)?;
                if self.regions.len() >= MAX_ENTITIES {
                    return Err(conflict("too many regions"));
                }
                if self.regions.values().any(|r| r.name == *name) {
                    return Err(conflict("region name taken"));
                }
                if *people == 0 || *people > MAX_PEOPLE {
                    return Err(invalid("people must be 1..=10 000 000 000"));
                }
                if children.saturating_add(*elderly) > *people {
                    return Err(invalid("children and elderly exceed the people"));
                }
                if !check_levels(education) {
                    return Err(invalid("education needs four shares summing to 1000"));
                }
                if *access > 1000 {
                    return Err(invalid("access must be 0..=1000"));
                }
                Ok(())
            }
            WelfareCommand::ChangePlaces {
                region,
                kind,
                delta,
            } => {
                let r = self.region(*region)?;
                if self.mode == Mode::Realism && *delta > 0 && self.year < kind.since() {
                    return Err(conflict("place kind not yet available in this epoch"));
                }
                let have = match kind {
                    PlaceKind::School => r.school_places,
                    PlaceKind::Training => r.training_places,
                    PlaceKind::University => r.university_places,
                };
                Self::check_delta(have, *delta)
            }
            WelfareCommand::ChangeStaff {
                region,
                staff,
                delta,
            } => {
                let r = self.region(*region)?;
                let have = match staff {
                    Staff::Teacher => r.teachers,
                    Staff::Doctor => r.doctors,
                };
                Self::check_delta(have, *delta)
            }
            WelfareCommand::ChangeBeds { region, delta } => {
                let r = self.region(*region)?;
                Self::check_delta(r.beds, *delta)
            }
            WelfareCommand::SetAccess {
                region,
                access,
                reason,
            } => {
                self.region(*region)?;
                self.sandbox()?;
                check_text(reason)?;
                if *access > 1000 {
                    return Err(invalid("access must be 0..=1000"));
                }
                Ok(())
            }
            WelfareCommand::SetAllocation { area, amount } => {
                if !(0..=MAX_MONEY).contains(amount) {
                    return Err(invalid("allocation out of range"));
                }
                if matches!(area, Area::Pensions | Area::Benefits) && *amount < self.need(*area) {
                    return Err(conflict(
                        "allocation below the commitments: cut pensions or benefits first",
                    ));
                }
                Ok(())
            }
            WelfareCommand::SetRevenue { amount } => {
                if !(0..=MAX_MONEY).contains(amount) {
                    return Err(invalid("revenue out of range"));
                }
                Ok(())
            }
            WelfareCommand::Deposit { amount, reason } => {
                self.sandbox()?;
                check_text(reason)?;
                if *amount == 0 || amount.abs() > MAX_MONEY {
                    return Err(invalid("amount out of range"));
                }
                let now = i128::from(self.treasury) + i128::from(*amount);
                if !(0..=i128::from(MAX_MONEY)).contains(&now) {
                    return Err(conflict("treasury out of range"));
                }
                Ok(())
            }
            WelfareCommand::SetPension { age, amount } => {
                if !RETIREMENT_AGES.contains(age) {
                    return Err(invalid("retirement age must be 55..=75"));
                }
                if !(0..=MAX_AMOUNT).contains(amount) {
                    return Err(invalid("amount out of range"));
                }
                if *age == self.pension.age && *amount == self.pension.amount {
                    return Err(conflict("pension unchanged"));
                }
                if *amount > 0 && self.mode == Mode::Realism && self.year < PENSION_SINCE {
                    return Err(conflict("no pension in this epoch"));
                }
                let mut next = self.clone();
                next.pension = Pension {
                    age: *age,
                    amount: *amount,
                };
                if next.need(Area::Pensions) > self.allocated(Area::Pensions) {
                    return Err(conflict(
                        "pension without funding: raise the pension allocation first",
                    ));
                }
                Ok(())
            }
            WelfareCommand::EnactBenefit {
                name,
                kind,
                share,
                amount,
            } => {
                check_text(name)?;
                if self.benefits.len() >= MAX_ENTITIES {
                    return Err(conflict("too many benefits"));
                }
                if self.benefits.values().any(|b| b.name == *name) {
                    return Err(conflict("benefit name taken"));
                }
                if self.mode == Mode::Realism && self.year < kind.since() {
                    return Err(conflict("benefit not yet available in this epoch"));
                }
                self.check_benefit(None, *kind, *share, *amount)
            }
            WelfareCommand::ChangeBenefit {
                benefit,
                share,
                amount,
            } => {
                let b = self
                    .benefits
                    .get(benefit)
                    .ok_or_else(|| unknown("benefit"))?;
                if b.share == *share && b.amount == *amount {
                    return Err(conflict("benefit unchanged"));
                }
                self.check_benefit(Some(*benefit), b.kind, *share, *amount)
            }
            WelfareCommand::RepealBenefit { benefit } => {
                self.benefits
                    .get(benefit)
                    .ok_or_else(|| unknown("benefit"))?;
                Ok(())
            }
            WelfareCommand::StartEpidemic {
                region,
                name,
                r0,
                lethality,
                infected,
            } => {
                let r = self.region(*region)?;
                self.sandbox()?;
                check_text(name)?;
                if self.epidemics.len() >= MAX_ENTITIES {
                    return Err(conflict("too many epidemics"));
                }
                if !(5..=60).contains(r0) {
                    return Err(invalid("r0 must be 5..=60 tenths"));
                }
                if !(1..=500).contains(lethality) {
                    return Err(invalid("lethality must be 1..=500 per mille"));
                }
                if *infected == 0 || *infected > r.people {
                    return Err(invalid("infected must be 1..=people"));
                }
                if self
                    .epidemics
                    .values()
                    .any(|e| e.region == *region && e.ended.is_none())
                {
                    return Err(conflict("an epidemic is already active in the region"));
                }
                Ok(())
            }
            WelfareCommand::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last supported year"));
                }
                Ok(())
            }
            WelfareCommand::SyncYear { year } => {
                if !YEAR_RANGE.contains(year) {
                    return Err(invalid("year out of range"));
                }
                if *year <= self.year {
                    return Err(conflict("cannot go back in time"));
                }
                Ok(())
            }
        }
    }

    fn check_benefit(
        &self,
        except: Option<BenefitId>,
        kind: BenefitKind,
        share: u16,
        amount: Money,
    ) -> Result<(), CommandError> {
        if !(1..=1000).contains(&share) {
            return Err(invalid("share must be 1..=1000 per mille"));
        }
        if !(1..=MAX_AMOUNT).contains(&amount) {
            return Err(invalid("amount must be 1..=1 000 000"));
        }
        let others: Money = self
            .benefits
            .values()
            .filter(|b| Some(b.id) != except)
            .map(|b| self.benefit_cost(b.kind, b.share, b.amount))
            .sum();
        if others + self.benefit_cost(kind, share, amount) > self.allocated(Area::Benefits) {
            return Err(conflict(
                "benefit without funding: raise the benefit allocation first",
            ));
        }
        Ok(())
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

    fn refresh(r: &mut Region, funding: u16) {
        r.coverage = Self::region_coverage(r, funding);
        r.mortality = mortality(r.coverage);
        r.life_expectancy = life_expectancy(r.coverage, r.literacy());
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &WelfareCommand) -> Vec<WelfareEvent> {
        let mut ev = Vec::new();
        let health = self.funding(Area::Health);
        match c {
            WelfareCommand::SetMode { mode } => {
                self.mode = *mode;
                self.note(format!(
                    "Modus: {}",
                    if *mode == Mode::Sandbox {
                        "Sandbox"
                    } else {
                        "Realismus"
                    }
                ));
                ev.push(WelfareEvent::ModeChanged { mode: *mode });
            }
            WelfareCommand::AddRegion {
                name,
                people,
                children,
                elderly,
                education,
                access,
            } => {
                let id = RegionId(self.next_region);
                self.next_region += 1;
                let mut r = Region {
                    id,
                    name: name.clone(),
                    people: *people,
                    children: *children,
                    elderly: *elderly,
                    education: education.clone(),
                    school_places: 0,
                    training_places: 0,
                    university_places: 0,
                    teachers: 0,
                    beds: 0,
                    doctors: 0,
                    access: *access,
                    coverage: 0,
                    mortality: 0,
                    life_expectancy: 0,
                    deaths: 0,
                    // The people now in school leave it as the adults are.
                    cohorts: (1..=EDU_DELAY)
                        .map(|k| Cohort {
                            arrives: self.year + k,
                            levels: education.clone(),
                        })
                        .collect(),
                };
                Self::refresh(&mut r, health);
                self.regions.insert(id, r);
                ev.push(WelfareEvent::RegionChanged { region: id });
            }
            WelfareCommand::ChangePlaces {
                region,
                kind,
                delta,
            } => {
                if let Some(r) = self.regions.get_mut(region) {
                    let f = match kind {
                        PlaceKind::School => &mut r.school_places,
                        PlaceKind::Training => &mut r.training_places,
                        PlaceKind::University => &mut r.university_places,
                    };
                    *f = (*f as i64 + delta) as u64;
                }
                ev.push(WelfareEvent::RegionChanged { region: *region });
            }
            WelfareCommand::ChangeStaff {
                region,
                staff,
                delta,
            } => {
                if let Some(r) = self.regions.get_mut(region) {
                    let f = match staff {
                        Staff::Teacher => &mut r.teachers,
                        Staff::Doctor => &mut r.doctors,
                    };
                    *f = (*f as i64 + delta) as u64;
                    Self::refresh(r, health);
                }
                ev.push(WelfareEvent::RegionChanged { region: *region });
            }
            WelfareCommand::ChangeBeds { region, delta } => {
                if let Some(r) = self.regions.get_mut(region) {
                    r.beds = (r.beds as i64 + delta) as u64;
                    Self::refresh(r, health);
                }
                ev.push(WelfareEvent::RegionChanged { region: *region });
            }
            WelfareCommand::SetAccess {
                region,
                access,
                reason,
            } => {
                let mut text = String::new();
                if let Some(r) = self.regions.get_mut(region) {
                    text = format!(
                        "Zugang {}: {} → {} ‰ ({})",
                        r.name, r.access, access, reason
                    );
                    r.access = *access;
                    Self::refresh(r, health);
                }
                self.note(text);
                ev.push(WelfareEvent::RegionChanged { region: *region });
            }
            WelfareCommand::SetAllocation { area, amount } => {
                self.allocation.insert(*area, *amount);
                ev.push(WelfareEvent::BudgetChanged);
            }
            WelfareCommand::SetRevenue { amount } => {
                self.revenue = *amount;
                ev.push(WelfareEvent::BudgetChanged);
            }
            WelfareCommand::Deposit { amount, reason } => {
                self.treasury += amount;
                self.note(format!("Einlage {amount} ({reason})"));
                ev.push(WelfareEvent::BudgetChanged);
            }
            WelfareCommand::SetPension { age, amount } => {
                self.pension = Pension {
                    age: *age,
                    amount: *amount,
                };
                ev.push(WelfareEvent::PensionChanged);
            }
            WelfareCommand::EnactBenefit {
                name,
                kind,
                share,
                amount,
            } => {
                let id = BenefitId(self.next_benefit);
                self.next_benefit += 1;
                self.benefits.insert(
                    id,
                    Benefit {
                        id,
                        name: name.clone(),
                        kind: *kind,
                        share: *share,
                        amount: *amount,
                        since: self.year,
                        funded: 1000,
                    },
                );
                ev.push(WelfareEvent::BenefitChanged { benefit: id });
            }
            WelfareCommand::ChangeBenefit {
                benefit,
                share,
                amount,
            } => {
                if let Some(b) = self.benefits.get_mut(benefit) {
                    b.share = *share;
                    b.amount = *amount;
                }
                ev.push(WelfareEvent::BenefitChanged { benefit: *benefit });
            }
            WelfareCommand::RepealBenefit { benefit } => {
                self.benefits.remove(benefit);
                ev.push(WelfareEvent::BenefitChanged { benefit: *benefit });
            }
            WelfareCommand::StartEpidemic {
                region,
                name,
                r0,
                lethality,
                infected,
            } => {
                let id = self.start_epidemic(*region, name.clone(), *r0, *lethality, *infected);
                let rn = self.regions[region].name.clone();
                self.note(format!("Epidemie {name} in {rn} ausgelöst"));
                ev.push(WelfareEvent::EpidemicStarted { epidemic: id });
            }
            WelfareCommand::AdvanceYear { seed } => self.simulate(*seed, &mut ev),
            WelfareCommand::SyncYear { year } => {
                let delta = year - self.year;
                self.year = *year;
                for r in self.regions.values_mut() {
                    for c in &mut r.cohorts {
                        c.arrives += delta;
                    }
                }
                ev.push(WelfareEvent::YearSimulated { year: *year });
            }
        }
        ev
    }

    fn start_epidemic(
        &mut self,
        region: RegionId,
        name: String,
        r0: u16,
        lethality: u16,
        infected: u64,
    ) -> EpidemicId {
        let id = EpidemicId(self.next_epidemic);
        self.next_epidemic += 1;
        self.epidemics.insert(
            id,
            Epidemic {
                id,
                name,
                region,
                r0,
                lethality,
                infected,
                recovered: 0,
                deaths: 0,
                started: self.year,
                ended: None,
            },
        );
        id
    }

    /// Settle the year: credit the revenue, pay each area its need up to the
    /// allocation (pro rata if the treasury does not suffice).
    fn settle(&mut self, ev: &mut Vec<WelfareEvent>) {
        self.treasury = (self.treasury + self.revenue).min(MAX_MONEY);
        let wants: Vec<(Area, Money, Money)> = Area::ALL
            .iter()
            .map(|a| {
                let need = self.need(*a);
                (*a, need, need.min(self.allocated(*a)))
            })
            .collect();
        let total: i128 = wants.iter().map(|w| i128::from(w.2)).sum();
        let cash = i128::from(self.treasury);
        let mut spent: Money = 0;
        for (area, need, want) in wants {
            let paid = if total <= cash || total == 0 {
                want
            } else {
                (i128::from(want) * cash / total) as Money
            };
            spent += paid;
            let funded = ratio(paid.max(0) as u64, need.max(0) as u64) as u16;
            self.funded.insert(area, funded);
            self.payments.push(Payment {
                year: self.year,
                area,
                need,
                paid,
            });
            if funded < 1000 {
                ev.push(WelfareEvent::Underfunded { area, funded });
            }
        }
        self.treasury -= spent;
        let benefits = self.funding(Area::Benefits);
        for b in self.benefits.values_mut() {
            b.funded = benefits;
        }
        if self.payments.len() > MAX_HISTORY * Area::ALL.len() {
            let drop = self.payments.len() - MAX_HISTORY * Area::ALL.len();
            self.payments.drain(..drop);
        }
    }

    fn simulate(&mut self, seed: u64, ev: &mut Vec<WelfareEvent>) {
        self.settle(ev);
        self.year += 1;
        let rng = DetRng::from_seed(seed);
        let edu = self.funding(Area::Education);
        let health = self.funding(Area::Health);
        let realism = self.mode == Mode::Realism;
        let ids: Vec<RegionId> = self.regions.keys().copied().collect();
        let mut deaths_total = 0u64;
        let mut epidemic_total = 0u64;
        for id in ids {
            let mut r = rng.fork(u64::from(id.0));
            let year = self.year;
            let region = self.regions.get_mut(&id).expect("listed region");
            // Education with delay: enrol now, arrive in EDU_DELAY years.
            let cohort = Self::cohort(region, edu);
            region.cohorts.push(Cohort {
                arrives: year + EDU_DELAY,
                levels: cohort,
            });
            while region.cohorts.first().is_some_and(|c| c.arrives <= year) {
                let c = region.cohorts.remove(0);
                let mut next: Vec<u16> = (0..Level::ALL.len())
                    .map(|i| {
                        ((u64::from(region.education[i]) * (GENERATION - 1)
                            + u64::from(c.levels[i]))
                            / GENERATION) as u16
                    })
                    .collect();
                let sum: u16 = next.iter().sum();
                next[0] += 1000 - sum;
                region.education = next;
            }
            // Access grows with full health funding in realism.
            if realism && health >= 1000 && region.access < 1000 {
                region.access = (region.access + ACCESS_GROWTH).min(1000);
            }
            Self::refresh(region, health);
            // Mortality as an aggregate expectation with a seeded swing.
            let swing = 100 - SWING + r.below(2 * SWING + 1);
            let base = (u128::from(region.people) * u128::from(region.mortality) / 10_000
                * u128::from(swing)
                / 100) as u64;
            region.deaths = base;
            deaths_total += base;
            // Outbreak by seeded chance in realism (more likely without care).
            let active = self
                .epidemics
                .values()
                .any(|e| e.region == id && e.ended.is_none());
            let chance = OUTBREAK_CHANCE * (1000 - u64::from(region.coverage.min(1000))) / 1000;
            let roll = r.below(1000);
            let people = region.people;
            if realism && !active && roll < chance {
                let r0 = 12 + r.below(19) as u16;
                let lethality = 5 + r.below(46) as u16;
                let infected = (people / 10_000).max(1);
                let name = format!("Fieber {year}");
                let e = self.start_epidemic(id, name, r0, lethality, infected);
                ev.push(WelfareEvent::EpidemicStarted { epidemic: e });
            }
            let cov = u64::from(self.regions[&id].coverage);
            let mut died_here = 0u64;
            for e in self.epidemics.values_mut() {
                if e.region != id || e.ended.is_some() || e.started == year {
                    continue;
                }
                let swing = 100 - SWING + r.below(2 * SWING + 1);
                let susceptible = people.saturating_sub(e.recovered + e.infected + e.deaths);
                // Care halves spread and cuts lethality by up to 60 %.
                let r_eff = u128::from(e.r0) * u128::from(1000 - cov * 500 / 1000) / 1000;
                let new = (u128::from(e.infected) * r_eff / 10 * u128::from(susceptible)
                    / u128::from(people.max(1))
                    * u128::from(swing)
                    / 100) as u64;
                let lethal = u128::from(e.lethality) * u128::from(1000 - cov * 600 / 1000) / 1000;
                let died = ((u128::from(e.infected) * lethal / 1000 * u128::from(swing) / 100)
                    as u64)
                    .min(e.infected);
                e.recovered += e.infected - died;
                e.deaths += died;
                e.infected = new.min(susceptible);
                died_here += died;
                if e.infected == 0 {
                    e.ended = Some(year);
                    ev.push(WelfareEvent::EpidemicEnded { epidemic: e.id });
                }
            }
            if let Some(region) = self.regions.get_mut(&id) {
                region.deaths += died_here;
            }
            epidemic_total += died_here;
        }
        deaths_total += epidemic_total;
        let ind = self.indicators();
        self.history.push(Record {
            year: self.year,
            literacy: ind.literacy,
            coverage: ind.coverage,
            life_expectancy: ind.life_expectancy,
            deaths: deaths_total,
            epidemic_deaths: epidemic_total,
            treasury: self.treasury,
        });
        if self.history.len() > MAX_HISTORY {
            let drop = self.history.len() - MAX_HISTORY;
            self.history.drain(..drop);
        }
        ev.push(WelfareEvent::YearSimulated { year: self.year });
    }

    /// Validate and apply.
    pub fn execute(&mut self, c: &WelfareCommand) -> Result<Vec<WelfareEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Answer a query.
    pub fn answer(&self, q: &WelfareQuery) -> WelfareAnswer {
        match q {
            WelfareQuery::Indicators => WelfareAnswer::Indicators(self.indicators()),
            WelfareQuery::Need { area } => WelfareAnswer::Need(self.need(*area)),
            WelfareQuery::Check => WelfareAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        if !(0..=MAX_MONEY).contains(&self.treasury) || !(0..=MAX_MONEY).contains(&self.revenue) {
            e.push("treasury or revenue out of range".into());
        }
        if Area::ALL
            .iter()
            .any(|a| !(0..=MAX_MONEY).contains(&self.allocated(*a)) || self.funding(*a) > 1000)
        {
            e.push("allocation or funding out of range".into());
        }
        for a in [Area::Pensions, Area::Benefits] {
            if self.need(a) > self.allocated(a) {
                e.push(format!("{a:?} commitments without funding"));
            }
        }
        if !RETIREMENT_AGES.contains(&self.pension.age)
            || !(0..=MAX_AMOUNT).contains(&self.pension.amount)
        {
            e.push("pension out of range".into());
        }
        for (id, r) in &self.regions {
            if *id != r.id || id.0 == 0 || id.0 >= self.next_region || check_text(&r.name).is_err()
            {
                e.push(format!("region {}", id.0));
            }
            if r.people == 0
                || r.people > MAX_PEOPLE
                || r.children.saturating_add(r.elderly) > r.people
            {
                e.push(format!("region {} people", id.0));
            }
            if !check_levels(&r.education)
                || r.cohorts.iter().any(|c| !check_levels(&c.levels))
                || r.cohorts.len() != EDU_DELAY as usize
                || r.cohorts.windows(2).any(|w| w[0].arrives >= w[1].arrives)
            {
                e.push(format!("region {} education", id.0));
            }
            if r.access > 1000 || r.coverage > 1000 {
                e.push(format!("region {} health", id.0));
            }
        }
        for (id, b) in &self.benefits {
            if *id != b.id
                || id.0 == 0
                || id.0 >= self.next_benefit
                || check_text(&b.name).is_err()
                || !(1..=1000).contains(&b.share)
                || !(1..=MAX_AMOUNT).contains(&b.amount)
                || b.funded > 1000
            {
                e.push(format!("benefit {}", id.0));
            }
        }
        for (id, x) in &self.epidemics {
            let people = self.regions.get(&x.region).map_or(0, |r| r.people);
            if *id != x.id
                || id.0 == 0
                || id.0 >= self.next_epidemic
                || !self.regions.contains_key(&x.region)
                || x.infected + x.recovered + x.deaths > people
                || x.ended.is_some_and(|y| y < x.started || x.infected > 0)
            {
                e.push(format!("epidemic {}", id.0));
            }
        }
        if self.history.len() > MAX_HISTORY || self.log.len() > MAX_LOG {
            e.push("history too long".into());
        }
        e
    }
}

/// The domain for the core runtime.
pub struct WelfareDomain;

impl Domain for WelfareDomain {
    const SCHEMA_ID: &'static str = "kod.welfare";
    const SCHEMA_VERSION: u32 = 1;
    type State = WelfareState;
    type Command = WelfareCommand;
    type Event = WelfareEvent;
    type Query = WelfareQuery;
    type Answer = WelfareAnswer;

    fn validate(
        state: &WelfareState,
        _actor: ActorId,
        c: &WelfareCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut WelfareState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &WelfareCommand,
        events: &mut Vec<WelfareEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &WelfareState, q: &WelfareQuery) -> WelfareAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Cohort { arrives, levels });
struct_codec!(Region {
    id,
    name,
    people,
    children,
    elderly,
    education,
    school_places,
    training_places,
    university_places,
    teachers,
    beds,
    doctors,
    access,
    coverage,
    mortality,
    life_expectancy,
    deaths,
    cohorts
});
struct_codec!(Pension { age, amount });
struct_codec!(Benefit {
    id,
    name,
    kind,
    share,
    amount,
    since,
    funded
});
struct_codec!(Epidemic {
    id,
    name,
    region,
    r0,
    lethality,
    infected,
    recovered,
    deaths,
    started,
    ended
});
struct_codec!(Payment {
    year,
    area,
    need,
    paid
});
struct_codec!(Record {
    year,
    literacy,
    coverage,
    life_expectancy,
    deaths,
    epidemic_deaths,
    treasury
});
struct_codec!(LogEntry { year, text });
struct_codec!(WelfareState {
    year,
    mode,
    regions,
    benefits,
    epidemics,
    pension,
    treasury,
    revenue,
    allocation,
    funded,
    payments,
    history,
    log,
    next_region,
    next_benefit,
    next_epidemic
});
variant_codec!(WelfareCommand {
    0 => SetMode { mode },
    1 => AddRegion { name, people, children, elderly, education, access },
    2 => ChangePlaces { region, kind, delta },
    3 => ChangeStaff { region, staff, delta },
    4 => ChangeBeds { region, delta },
    5 => SetAccess { region, access, reason },
    6 => SetAllocation { area, amount },
    7 => SetRevenue { amount },
    8 => Deposit { amount, reason },
    9 => SetPension { age, amount },
    10 => EnactBenefit { name, kind, share, amount },
    11 => ChangeBenefit { benefit, share, amount },
    12 => RepealBenefit { benefit },
    13 => StartEpidemic { region, name, r0, lethality, infected },
    14 => AdvanceYear { seed },
    15 => SyncYear { year },
});
variant_codec!(WelfareEvent {
    0 => ModeChanged { mode },
    1 => RegionChanged { region },
    2 => BudgetChanged {},
    3 => PensionChanged {},
    4 => BenefitChanged { benefit },
    5 => Underfunded { area, funded },
    6 => EpidemicStarted { epidemic },
    7 => EpidemicEnded { epidemic },
    8 => YearSimulated { year },
});

// --- seed fixture -------------------------------------------------------------------

/// Fictional example state in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> WelfareState {
    seed_fixture_at(1936)
}

/// Seed of the fixture's simulated year.
pub fn fixture_seed(year: Year) -> u64 {
    0x0E1F_A2E3 ^ (year as i64 as u64)
}

/// Fictional example state in `year` (numbers are invented, not historical):
/// four regions of 6.76 million people with schools, vocational training, a
/// university, hospitals and doctors; a social budget with treasury, revenue
/// and allocations; a pension and two benefits where the epoch allows them.
/// The year before `year` is simulated once.
pub fn seed_fixture_at(year: Year) -> WelfareState {
    let start = year.saturating_sub(1).max(*YEAR_RANGE.start());
    let mut s = WelfareState::new(start);
    let run = |s: &mut WelfareState, c: WelfareCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    // name, people, children, elderly, education ‰ (none, school, vocational,
    // university), access ‰, places (school, training, university),
    // teachers, beds, doctors.
    type Census = (
        &'static str,
        u64,
        u64,
        [u16; 4],
        u16,
        [u64; 3],
        u64,
        u64,
        u64,
    );
    let regions: [Census; 4] = [
        (
            "Hauptstadt",
            1_900_000,
            228_000,
            [40, 610, 260, 90],
            950,
            [226_000, 20_000, 12_000],
            7_600,
            8_200,
            2_400,
        ),
        (
            "Nordprovinz",
            1_700_000,
            221_000,
            [110, 690, 180, 20],
            860,
            [205_000, 12_000, 0],
            6_800,
            4_100,
            1_200,
        ),
        (
            "Südprovinz",
            1_600_000,
            224_000,
            [190, 680, 120, 10],
            780,
            [180_000, 8_000, 0],
            5_900,
            3_500,
            900,
        ),
        (
            "Ostprovinz",
            1_560_000,
            226_000,
            [240, 660, 90, 10],
            720,
            [168_000, 6_000, 0],
            5_200,
            2_600,
            700,
        ),
    ];
    for (name, people, children, edu, access, places, teachers, beds, doctors) in regions {
        run(
            &mut s,
            WelfareCommand::AddRegion {
                name: name.into(),
                people,
                children,
                elderly: people * 8 / 100,
                education: edu.to_vec(),
                access,
            },
        );
        let id = RegionId(s.next_region - 1);
        for (kind, n) in PlaceKind::ALL.iter().zip(places) {
            if n > 0 && (s.mode == Mode::Sandbox || s.year >= kind.since()) {
                run(
                    &mut s,
                    WelfareCommand::ChangePlaces {
                        region: id,
                        kind: *kind,
                        delta: n as i64,
                    },
                );
            }
        }
        for (staff, n) in [(Staff::Teacher, teachers), (Staff::Doctor, doctors)] {
            run(
                &mut s,
                WelfareCommand::ChangeStaff {
                    region: id,
                    staff,
                    delta: n as i64,
                },
            );
        }
        run(
            &mut s,
            WelfareCommand::ChangeBeds {
                region: id,
                delta: beds as i64,
            },
        );
    }
    let education = s.need(Area::Education);
    let health = s.need(Area::Health);
    for (area, amount) in [
        (Area::Education, education),
        (Area::Health, health),
        (Area::Pensions, 22_000_000),
        (Area::Benefits, 36_000_000),
    ] {
        run(&mut s, WelfareCommand::SetAllocation { area, amount });
    }
    run(&mut s, WelfareCommand::SetRevenue { amount: 90_000_000 });
    s.treasury = 30_000_000;
    if s.year >= PENSION_SINCE {
        run(
            &mut s,
            WelfareCommand::SetPension {
                age: BASE_RETIREMENT_AGE,
                amount: 40,
            },
        );
    }
    let benefits: [(&str, BenefitKind, u16, Money); 2] = [
        ("Sozialhilfe", BenefitKind::Assistance, 50, 40),
        ("Krankenversicherung", BenefitKind::Insurance, 400, 8),
    ];
    for (name, kind, share, amount) in benefits {
        if s.year >= kind.since() {
            run(
                &mut s,
                WelfareCommand::EnactBenefit {
                    name: name.into(),
                    kind,
                    share,
                    amount,
                },
            );
        }
    }
    if start < year {
        run(
            &mut s,
            WelfareCommand::AdvanceYear {
                seed: fixture_seed(year),
            },
        );
    }
    s
}
