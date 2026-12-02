//! F-19 population, demography and migration (#29).
//!
//! The population is a set of aggregated cohorts ([`CohortKey`] → [`Cohort`]):
//! people of one region and settlement type (urban, rural), age band, sex,
//! education, occupation, culture and religion. Counts are whole persons;
//! every rate is applied with deterministic rounding (floor, then the
//! remainder by largest fraction, ties in key order, see [`apportion`]).
//!
//! A year ([`PopulationCommand::AdvanceYear`]) applies, per region and in this
//! order: deaths (per age band), births (to women aged 15–44), ageing (one
//! band width per year), urbanisation (rural adults move to towns of the same
//! region) and the change of labour status (school leavers start work by the
//! sector shares of the region, the 65+ retire). Migration
//! ([`PopulationCommand::Migrate`]) moves people between two regions or from
//! and to abroad (region 0); it is validated against the sender and the
//! receiver.
//!
//! Rules:
//! - Population balance per year and region ([`DemographicFlow`]):
//!   end = start + seeded + births − deaths + inflow − outflow. Checked by
//!   [`PopulationState::check`].
//! - No negative cohorts: counts are unsigned and every outflow is limited by
//!   the cohort it leaves.
//! - Internal migration cancels nationally: inflows from regions of the same
//!   polity equal the outflows to them.
//! - Provenance: seeded cohorts are surveyed or estimated; everything the model
//!   derives is estimated ([`Provenance`]).
//! - Income: until markets exist (F-16) wages per sector and the subsistence
//!   level are host inputs per region; households, income, wealth and living
//!   standard are derived from them.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Region identifier (F-04 unit id); 0 is abroad.
pub type RegionId = u32;
/// Amount of money in whole currency units.
pub type Money = i64;

/// Region id of abroad (migration source and target outside the map).
pub const ABROAD: RegionId = 0;
/// Number of age bands.
pub const AGE_BANDS: usize = 7;
/// Lower bounds of the age bands: 0–14, 15–24, 25–34, 35–44, 45–54, 55–64, 65+.
pub const AGE_FROM: [u8; AGE_BANDS] = [0, 15, 25, 35, 45, 55, 65];
/// Width of each band in years (the last is open; it does not age further).
pub const AGE_WIDTH: [u64; AGE_BANDS] = [15, 10, 10, 10, 10, 10, 0];
/// Number of employment sectors (agriculture, industry, services).
pub const SECTORS: usize = 3;
/// Largest cohort and flow (10^10 persons).
pub const MAX_PERSONS: u64 = 10_000_000_000;
/// Largest wage or subsistence amount.
pub const MAX_MONEY: Money = 1_000_000_000;
/// Most cohorts in one seed command.
pub const MAX_SEED: usize = 4096;
/// Longest name or source text.
pub const MAX_TEXT_BYTES: usize = 120;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<i32> = -5000..=5000;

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
    /// Settlement type.
    Settlement {
        /// Countryside.
        Rural = 0,
        /// Towns and cities.
        Urban = 1,
    }
);

tagged_enum!(
    /// Sex.
    Sex {
        /// Male.
        Male = 0,
        /// Female.
        Female = 1,
    }
);

tagged_enum!(
    /// Highest education.
    Education {
        /// No formal schooling.
        None = 0,
        /// Primary school.
        Primary = 1,
        /// Secondary school.
        Secondary = 2,
        /// University.
        Tertiary = 3,
    }
);

tagged_enum!(
    /// Labour status and sector.
    Occupation {
        /// Under working age.
        Child = 0,
        /// Agriculture.
        Agriculture = 1,
        /// Industry and crafts.
        Industry = 2,
        /// Services and administration.
        Services = 3,
        /// Of working age without work.
        Unemployed = 4,
        /// Retired.
        Retired = 5,
    }
);

impl Occupation {
    /// Sector index of working occupations.
    pub fn sector(self) -> Option<usize> {
        match self {
            Self::Agriculture => Some(0),
            Self::Industry => Some(1),
            Self::Services => Some(2),
            _ => None,
        }
    }
    /// Occupation of a sector index.
    pub fn of_sector(i: usize) -> Self {
        match i {
            0 => Self::Agriculture,
            1 => Self::Industry,
            _ => Self::Services,
        }
    }
    /// Whether the person belongs to the labour force (employed or unemployed).
    pub fn in_labour_force(self) -> bool {
        !matches!(self, Self::Child | Self::Retired)
    }
}

tagged_enum!(
    /// Whether a value was surveyed or estimated.
    Provenance {
        /// Estimated or derived by the model.
        Estimated = 0,
        /// Surveyed (census or register).
        Surveyed = 1,
    }
);

/// Identity of an aggregated cohort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CohortKey {
    /// Region.
    pub region: RegionId,
    /// Settlement type.
    pub settlement: Settlement,
    /// Age band 0..7.
    pub age: u8,
    /// Sex.
    pub sex: Sex,
    /// Education.
    pub education: Education,
    /// Occupation.
    pub occupation: Occupation,
    /// Culture id (F-03 culture layer or scenario).
    pub culture: u32,
    /// Religion id.
    pub religion: u32,
}

/// Population of a cohort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cohort {
    /// Persons (never negative).
    pub count: u64,
    /// Whether the count was surveyed or estimated.
    pub provenance: Provenance,
}

/// Region with its demographic and economic parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Id (F-04 unit).
    pub id: RegionId,
    /// Owning polity.
    pub polity: PolityRef,
    /// Name.
    pub name: String,
    /// Crude birth rate in per mille of the population per year.
    pub birth_rate: u16,
    /// Mortality per age band in per mille per year.
    pub mortality: Vec<u16>,
    /// Share of rural adults moving to towns per year, per mille.
    pub urbanisation: u16,
    /// Sector shares of school leavers in basis points (agriculture, industry, services; sum 10 000).
    pub sectors: Vec<u16>,
    /// Education of school leavers.
    pub entry_education: Education,
    /// Yearly wage per worker and sector (host input until F-16).
    pub wages: Vec<Money>,
    /// Yearly subsistence cost per person (host input until F-16).
    pub subsistence: Money,
    /// Average household size in tenths of persons.
    pub household_size: u16,
    /// Accumulated household wealth.
    pub wealth: Money,
}

/// Demographic flows of a region in one year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DemographicFlow {
    /// Population when the year began (or the region was added).
    pub start: u64,
    /// Persons added by seeding commands.
    pub seeded: u64,
    /// Births.
    pub births: u64,
    /// Deaths.
    pub deaths: u64,
    /// Inflow from regions of the same polity.
    pub in_internal: u64,
    /// Outflow to regions of the same polity.
    pub out_internal: u64,
    /// Inflow from abroad or other polities.
    pub in_external: u64,
    /// Outflow to abroad or other polities.
    pub out_external: u64,
    /// Rural persons who moved to towns of the region.
    pub urbanised: u64,
    /// Population when the year closed; `None` while it is open.
    pub end: Option<u64>,
}

impl DemographicFlow {
    /// Population the balance predicts.
    pub fn expected_end(&self) -> u128 {
        u128::from(self.start)
            + u128::from(self.seeded)
            + u128::from(self.births)
            + u128::from(self.in_internal)
            + u128::from(self.in_external)
            - u128::from(self.deaths)
            - u128::from(self.out_internal)
            - u128::from(self.out_external)
    }
}

/// One migration movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationFlow {
    /// Year.
    pub year: i32,
    /// Sender (0 = abroad).
    pub from: RegionId,
    /// Receiver (0 = abroad).
    pub to: RegionId,
    /// Persons.
    pub amount: u64,
    /// Whether both regions belonged to the same polity.
    pub internal: bool,
}

/// Initial cohort of a seed command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedCohort {
    /// Key (its region must be the seeded region).
    pub key: CohortKey,
    /// Persons.
    pub count: u64,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopulationState {
    /// Current year (the population is as of 1 January).
    pub year: i32,
    /// Regions by id.
    pub regions: BTreeMap<RegionId, Region>,
    /// Cohorts (only positive counts are kept).
    pub cohorts: BTreeMap<CohortKey, Cohort>,
    /// Flows per year and region.
    pub flows: BTreeMap<(i32, RegionId), DemographicFlow>,
    /// Migration movements (append only).
    pub migrations: Vec<MigrationFlow>,
    /// Source notes of seeded data (append only).
    pub sources: Vec<String>,
}

impl Default for PopulationState {
    fn default() -> Self {
        Self {
            year: 1936,
            regions: BTreeMap::new(),
            cohorts: BTreeMap::new(),
            flows: BTreeMap::new(),
            migrations: Vec::new(),
            sources: Vec::new(),
        }
    }
}

/// Demographic parameters of a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rates {
    /// Crude birth rate ‰.
    pub birth_rate: u16,
    /// Mortality per age band ‰ (7 values).
    pub mortality: Vec<u16>,
    /// Urbanisation ‰ of rural adults per year.
    pub urbanisation: u16,
}

/// Labour and income parameters of a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Economy {
    /// Sector shares of school leavers in basis points (3 values, sum 10 000).
    pub sectors: Vec<u16>,
    /// Education of school leavers.
    pub entry_education: Education,
    /// Yearly wage per sector (3 values).
    pub wages: Vec<Money>,
    /// Yearly subsistence per person.
    pub subsistence: Money,
    /// Household size in tenths (10..=200).
    pub household_size: u16,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopulationCommand {
    /// Add a region of a polity with default parameters.
    AddRegion {
        /// Region id (> 0).
        region: RegionId,
        /// Polity.
        polity: PolityRef,
        /// Name.
        name: String,
    },
    /// Move a region to another polity (border change).
    SetPolity {
        /// Region.
        region: RegionId,
        /// New polity.
        polity: PolityRef,
    },
    /// Add initial cohorts to a region (scenario data with its provenance and source).
    Seed {
        /// Region.
        region: RegionId,
        /// Cohorts (keys of this region).
        cohorts: Vec<SeedCohort>,
        /// Surveyed or estimated.
        provenance: Provenance,
        /// Source note.
        source: String,
    },
    /// Set the demographic rates of a region.
    SetRates {
        /// Region.
        region: RegionId,
        /// Rates.
        rates: Rates,
    },
    /// Set labour and income parameters of a region.
    SetEconomy {
        /// Region.
        region: RegionId,
        /// Parameters.
        economy: Economy,
    },
    /// Move persons between regions or from and to abroad (0).
    Migrate {
        /// Sender.
        from: RegionId,
        /// Receiver.
        to: RegionId,
        /// Persons.
        amount: u64,
        /// Culture of immigrants from abroad.
        culture: u32,
        /// Religion of immigrants from abroad.
        religion: u32,
    },
    /// Close the current year: deaths, births, ageing, urbanisation, labour status, wealth.
    AdvanceYear,
    /// Set the current year of a new registry (scenario start; only while no region exists).
    SetStartYear(i32),
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopulationEvent {
    /// A region was added or changed.
    Region(RegionId),
    /// Persons migrated.
    Migrated(RegionId, RegionId, u64),
    /// A year was closed; the new current year.
    Year(i32),
}

/// Population summary of a polity (or region) at the current year.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PopulationSummary {
    /// Inhabitants.
    pub population: u64,
    /// Persons per age band and sex (male, female).
    pub pyramid: Vec<(u64, u64)>,
    /// Urban persons.
    pub urban: u64,
    /// Labour force (employed and unemployed).
    pub labour_force: u64,
    /// Persons per occupation (tag order).
    pub occupations: Vec<u64>,
    /// Persons per education (tag order).
    pub education: Vec<u64>,
    /// Households.
    pub households: u64,
    /// Yearly income of all households.
    pub income: Money,
    /// Household wealth.
    pub wealth: Money,
    /// Income per person in percent of subsistence (0 without subsistence).
    pub living_standard: u32,
    /// Births, deaths, external in/outflow and internal in/outflow of the previous (closed) year.
    pub last_year: DemographicFlow,
    /// Whether any cohort is estimated.
    pub estimated: bool,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopulationQuery {
    /// Summary of a polity.
    Polity(PolityRef),
    /// Summary of a region.
    Region(RegionId),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopulationAnswer {
    /// Summary.
    Summary(PopulationSummary),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}

fn conflict(msg: &str) -> CommandError {
    CommandError::Conflict(msg.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.trim().len() != s.len() {
        return Err(invalid(
            "text must be non-empty, without outer spaces and not too long",
        ));
    }
    Ok(())
}

/// Splits `total` by `weights` with deterministic rounding: each share is
/// floored, the remaining units go to the largest fractions, ties to the
/// lower index. The shares sum to `total` (if any weight is positive) and no
/// share exceeds its weight when `total` ≤ the sum of weights.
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
    // Largest remainder first; ties by index.
    fractions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in fractions.into_iter().take(rest as usize) {
        out[i] += 1;
    }
    out
}

fn per_mille(count: u64, rate: u16) -> u64 {
    (u128::from(count) * u128::from(rate) / 1000) as u64
}

impl Region {
    fn new(id: RegionId, polity: PolityRef, name: String) -> Self {
        Self {
            id,
            polity,
            name,
            birth_rate: 0,
            mortality: vec![0; AGE_BANDS],
            urbanisation: 0,
            sectors: vec![4_000, 3_000, 3_000],
            entry_education: Education::Primary,
            wages: vec![0; SECTORS],
            subsistence: 0,
            household_size: 45,
            wealth: 0,
        }
    }
}

impl PopulationState {
    /// Empty state starting in 1936.
    pub fn new() -> Self {
        Self::default()
    }

    fn region(&self, id: RegionId) -> Result<&Region, CommandError> {
        self.regions
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("region {id}")))
    }

    /// Population of a region.
    pub fn region_population(&self, region: RegionId) -> u64 {
        self.cohorts_of(region).map(|(_, c)| c.count).sum()
    }

    /// Cohorts of a region in key order.
    pub fn cohorts_of(&self, region: RegionId) -> impl Iterator<Item = (&CohortKey, &Cohort)> {
        let lo = CohortKey {
            region,
            settlement: Settlement::Rural,
            age: 0,
            sex: Sex::Male,
            education: Education::None,
            occupation: Occupation::Child,
            culture: 0,
            religion: 0,
        };
        self.cohorts
            .range(lo..)
            .take_while(move |(k, _)| k.region == region)
    }

    fn flow(&mut self, region: RegionId) -> &mut DemographicFlow {
        let year = self.year;
        let start = if self.flows.contains_key(&(year, region)) {
            0
        } else {
            self.region_population(region)
        };
        self.flows.entry((year, region)).or_insert(DemographicFlow {
            start,
            ..DemographicFlow::default()
        })
    }

    fn add(&mut self, key: CohortKey, count: u64, provenance: Provenance) {
        if count == 0 {
            return;
        }
        let c = self.cohorts.entry(key).or_insert(Cohort {
            count: 0,
            provenance,
        });
        // Mixing with derived persons makes the count an estimate.
        if c.count > 0 && c.provenance != provenance {
            c.provenance = Provenance::Estimated;
        }
        c.count += count;
    }

    fn remove(&mut self, key: &CohortKey, count: u64) {
        if count == 0 {
            return;
        }
        if let Some(c) = self.cohorts.get_mut(key) {
            c.count -= count.min(c.count);
            if c.count == 0 {
                self.cohorts.remove(key);
            }
        }
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &PopulationCommand) -> Result<(), CommandError> {
        use PopulationCommand as C;
        match cmd {
            C::AddRegion { region, name, .. } => {
                check_text(name)?;
                if *region == ABROAD {
                    return Err(invalid("region 0 is abroad"));
                }
                if self.regions.contains_key(region) {
                    return Err(conflict("region already exists"));
                }
            }
            C::SetPolity { region, .. } => {
                self.region(*region)?;
            }
            C::Seed {
                region,
                cohorts,
                source,
                ..
            } => {
                self.region(*region)?;
                check_text(source)?;
                if cohorts.is_empty() || cohorts.len() > MAX_SEED {
                    return Err(invalid("1 to 4096 cohorts"));
                }
                let mut total: u128 = 0;
                for c in cohorts {
                    if c.key.region != *region || usize::from(c.key.age) >= AGE_BANDS {
                        return Err(invalid("cohort of another region or invalid age band"));
                    }
                    if c.count == 0 || c.count > MAX_PERSONS {
                        return Err(invalid("cohort size out of range"));
                    }
                    if (c.key.age == 0) != (c.key.occupation == Occupation::Child) {
                        return Err(invalid("children are exactly the age band 0-14"));
                    }
                    total += u128::from(c.count);
                }
                if total + u128::from(self.region_population(*region)) > u128::from(MAX_PERSONS) {
                    return Err(invalid("region population out of range"));
                }
            }
            C::SetRates { region, rates } => {
                self.region(*region)?;
                if rates.birth_rate > 100
                    || rates.mortality.len() != AGE_BANDS
                    || rates.mortality.iter().any(|m| *m > 1000)
                    || rates.urbanisation > 1000
                {
                    return Err(invalid(
                        "birth rate up to 100 ‰, 7 mortality rates up to 1000 ‰, urbanisation up to 1000 ‰",
                    ));
                }
            }
            C::SetEconomy { region, economy } => {
                self.region(*region)?;
                if economy.sectors.len() != SECTORS
                    || economy.sectors.iter().map(|s| u32::from(*s)).sum::<u32>() != 10_000
                {
                    return Err(invalid("three sector shares summing to 10 000 bp"));
                }
                if economy.wages.len() != SECTORS
                    || economy.wages.iter().any(|w| !(0..=MAX_MONEY).contains(w))
                    || !(0..=MAX_MONEY).contains(&economy.subsistence)
                {
                    return Err(invalid("three wages and a subsistence level in range"));
                }
                if !(10..=200).contains(&economy.household_size) {
                    return Err(invalid("household size 1.0 to 20.0"));
                }
            }
            C::Migrate {
                from, to, amount, ..
            } => {
                if from == to {
                    return Err(invalid("sender and receiver must differ"));
                }
                if *amount == 0 || *amount > MAX_PERSONS {
                    return Err(invalid("amount out of range"));
                }
                if *from != ABROAD {
                    self.region(*from)?;
                    if self.region_population(*from) < *amount {
                        return Err(conflict("the sender region has fewer inhabitants"));
                    }
                }
                if *to != ABROAD {
                    self.region(*to)?;
                    if u128::from(self.region_population(*to)) + u128::from(*amount)
                        > u128::from(MAX_PERSONS)
                    {
                        return Err(invalid("receiver population out of range"));
                    }
                }
            }
            C::AdvanceYear => {
                if !YEAR_RANGE.contains(&(self.year + 1)) {
                    return Err(invalid("year out of range"));
                }
            }
            C::SetStartYear(year) => {
                if !YEAR_RANGE.contains(year) {
                    return Err(invalid("year out of range"));
                }
                if !self.regions.is_empty() || !self.flows.is_empty() {
                    return Err(conflict("the start year is fixed once regions exist"));
                }
            }
        }
        Ok(())
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &PopulationCommand) -> Vec<PopulationEvent> {
        use PopulationCommand as C;
        let mut ev = Vec::new();
        match cmd {
            C::AddRegion {
                region,
                polity,
                name,
            } => {
                self.regions
                    .insert(*region, Region::new(*region, *polity, name.clone()));
                self.flow(*region);
                ev.push(PopulationEvent::Region(*region));
            }
            C::SetPolity { region, polity } => {
                if let Some(r) = self.regions.get_mut(region) {
                    r.polity = *polity;
                }
                ev.push(PopulationEvent::Region(*region));
            }
            C::Seed {
                region,
                cohorts,
                provenance,
                source,
            } => {
                self.flow(*region);
                let mut total = 0;
                for c in cohorts {
                    self.add(c.key, c.count, *provenance);
                    total += c.count;
                }
                self.flow(*region).seeded += total;
                self.sources.push(source.clone());
                ev.push(PopulationEvent::Region(*region));
            }
            C::SetRates { region, rates } => {
                if let Some(r) = self.regions.get_mut(region) {
                    r.birth_rate = rates.birth_rate;
                    r.mortality = rates.mortality.clone();
                    r.urbanisation = rates.urbanisation;
                }
                ev.push(PopulationEvent::Region(*region));
            }
            C::SetEconomy { region, economy } => {
                if let Some(r) = self.regions.get_mut(region) {
                    r.sectors = economy.sectors.clone();
                    r.entry_education = economy.entry_education;
                    r.wages = economy.wages.clone();
                    r.subsistence = economy.subsistence;
                    r.household_size = economy.household_size;
                }
                ev.push(PopulationEvent::Region(*region));
            }
            C::Migrate {
                from,
                to,
                amount,
                culture,
                religion,
            } => {
                self.migrate(*from, *to, *amount, *culture, *religion);
                ev.push(PopulationEvent::Migrated(*from, *to, *amount));
            }
            C::AdvanceYear => {
                let ids: Vec<RegionId> = self.regions.keys().copied().collect();
                for id in ids {
                    self.advance_region(id);
                }
                self.year += 1;
                for id in self.regions.keys().copied().collect::<Vec<_>>() {
                    self.flow(id);
                }
                ev.push(PopulationEvent::Year(self.year));
            }
            C::SetStartYear(year) => {
                self.year = *year;
                ev.push(PopulationEvent::Year(self.year));
            }
        }
        ev
    }

    fn migrate(&mut self, from: RegionId, to: RegionId, amount: u64, culture: u32, religion: u32) {
        let polity = |s: &Self, r: RegionId| s.regions.get(&r).map(|x| x.polity);
        let internal = from != ABROAD && to != ABROAD && polity(self, from) == polity(self, to);
        // Who moves: a proportional slice of the sender's cohorts, or adults from abroad.
        let movers: Vec<(CohortKey, u64)> = if from == ABROAD {
            let base = CohortKey {
                region: to,
                settlement: Settlement::Urban,
                age: 2,
                sex: Sex::Male,
                education: Education::Primary,
                occupation: Occupation::Unemployed,
                culture,
                religion,
            };
            let female = CohortKey {
                sex: Sex::Female,
                ..base
            };
            let split = apportion(amount, &[1, 1]);
            vec![(base, split[0]), (female, split[1])]
        } else {
            let keys: Vec<(CohortKey, u64)> =
                self.cohorts_of(from).map(|(k, c)| (*k, c.count)).collect();
            let weights: Vec<u64> = keys.iter().map(|(_, c)| *c).collect();
            let shares = apportion(amount, &weights);
            keys.into_iter()
                .zip(shares)
                .map(|((k, _), s)| (k, s))
                .collect()
        };
        for (k, n) in &movers {
            if from != ABROAD {
                self.remove(k, *n);
            }
            if to != ABROAD {
                self.add(CohortKey { region: to, ..*k }, *n, Provenance::Estimated);
            }
        }
        if from != ABROAD {
            let f = self.flow(from);
            if internal {
                f.out_internal += amount;
            } else {
                f.out_external += amount;
            }
        }
        if to != ABROAD {
            let f = self.flow(to);
            if internal {
                f.in_internal += amount;
            } else {
                f.in_external += amount;
            }
        }
        self.migrations.push(MigrationFlow {
            year: self.year,
            from,
            to,
            amount,
            internal,
        });
    }

    fn advance_region(&mut self, id: RegionId) {
        let region = self.regions[&id].clone();
        self.flow(id);
        // 1. Deaths per age band.
        let keys: Vec<(CohortKey, u64)> = self.cohorts_of(id).map(|(k, c)| (*k, c.count)).collect();
        let mut deaths = 0;
        for (k, n) in &keys {
            let d = per_mille(*n, region.mortality[usize::from(k.age)]);
            self.remove(k, d);
            deaths += d;
        }
        // 2. Births to women aged 15–44, by the crude birth rate of the population after deaths.
        let pop = self.region_population(id);
        let births = per_mille(pop, region.birth_rate);
        let mothers: Vec<(CohortKey, u64)> = self
            .cohorts_of(id)
            .filter(|(k, _)| k.sex == Sex::Female && (1..=3).contains(&k.age))
            .map(|(k, c)| (*k, c.count))
            .collect();
        let born = if mothers.is_empty() { 0 } else { births };
        let by_mother = apportion(born, &mothers.iter().map(|(_, c)| *c).collect::<Vec<_>>());
        let mut newborn: Vec<(CohortKey, u64)> = Vec::new();
        for ((m, _), b) in mothers.iter().zip(by_mother) {
            let sexes = apportion(b, &[1, 1]);
            for (sex, n) in [(Sex::Male, sexes[0]), (Sex::Female, sexes[1])] {
                newborn.push((
                    CohortKey {
                        age: 0,
                        sex,
                        education: Education::None,
                        occupation: Occupation::Child,
                        ..*m
                    },
                    n,
                ));
            }
        }
        // 3. Ageing: one band width per year leaves each band (the last band stays).
        let keys: Vec<(CohortKey, u64)> = self.cohorts_of(id).map(|(k, c)| (*k, c.count)).collect();
        let mut moves: Vec<(CohortKey, CohortKey, u64)> = Vec::new();
        let leavers_by_key: Vec<(CohortKey, u64)> = keys
            .iter()
            .filter(|(k, _)| AGE_WIDTH[usize::from(k.age)] > 0)
            .map(|(k, n)| (*k, *n / AGE_WIDTH[usize::from(k.age)]))
            .filter(|(_, n)| *n > 0)
            .collect();
        for (k, n) in leavers_by_key {
            let next = k.age + 1;
            if k.age == 0 {
                // School leavers start work by the sector shares of the region.
                let shares = apportion(
                    n,
                    &region
                        .sectors
                        .iter()
                        .map(|s| u64::from(*s))
                        .collect::<Vec<_>>(),
                );
                for (i, s) in shares.into_iter().enumerate() {
                    moves.push((
                        k,
                        CohortKey {
                            age: next,
                            education: region.entry_education,
                            occupation: Occupation::of_sector(i),
                            ..k
                        },
                        s,
                    ));
                }
            } else if usize::from(next) == AGE_BANDS - 1 {
                moves.push((
                    k,
                    CohortKey {
                        age: next,
                        occupation: Occupation::Retired,
                        ..k
                    },
                    n,
                ));
            } else {
                moves.push((k, CohortKey { age: next, ..k }, n));
            }
        }
        for (from, _, n) in &moves {
            self.remove(from, *n);
        }
        for (_, to, n) in &moves {
            self.add(*to, *n, Provenance::Estimated);
        }
        for (k, n) in newborn {
            self.add(k, n, Provenance::Estimated);
        }
        // 4. Urbanisation of rural adults.
        let rural: Vec<(CohortKey, u64)> = self
            .cohorts_of(id)
            .filter(|(k, _)| k.settlement == Settlement::Rural && k.age >= 1)
            .map(|(k, c)| (*k, c.count))
            .collect();
        let mut urbanised = 0;
        for (k, n) in rural {
            let u = per_mille(n, region.urbanisation);
            if u > 0 {
                self.remove(&k, u);
                self.add(
                    CohortKey {
                        settlement: Settlement::Urban,
                        ..k
                    },
                    u,
                    Provenance::Estimated,
                );
                urbanised += u;
            }
        }
        // 5. Household wealth grows by a tenth of the income above subsistence.
        let s = self.summarise(|r| r == id);
        let saving =
            (s.income - region.subsistence.saturating_mul(s.population as Money)).max(0) / 10;
        if let Some(r) = self.regions.get_mut(&id) {
            r.wealth = r.wealth.saturating_add(saving);
        }
        let end = self.region_population(id);
        let f = self.flow(id);
        f.deaths += deaths;
        f.births += born;
        f.urbanised += urbanised;
        f.end = Some(end);
    }

    fn summarise(&self, include: impl Fn(RegionId) -> bool) -> PopulationSummary {
        let mut s = PopulationSummary {
            pyramid: vec![(0, 0); AGE_BANDS],
            occupations: vec![0; Occupation::ALL.len()],
            education: vec![0; Education::ALL.len()],
            ..PopulationSummary::default()
        };
        let mut income: i128 = 0;
        let mut subsistence: i128 = 0;
        let mut households: u64 = 0;
        for r in self.regions.values().filter(|r| include(r.id)) {
            let mut pop = 0u64;
            for (k, c) in self.cohorts_of(r.id) {
                pop += c.count;
                let p = &mut s.pyramid[usize::from(k.age)];
                match k.sex {
                    Sex::Male => p.0 += c.count,
                    Sex::Female => p.1 += c.count,
                }
                if k.settlement == Settlement::Urban {
                    s.urban += c.count;
                }
                if k.occupation.in_labour_force() {
                    s.labour_force += c.count;
                }
                s.occupations[k.occupation as usize] += c.count;
                s.education[k.education as usize] += c.count;
                if let Some(i) = k.occupation.sector() {
                    income += i128::from(c.count) * i128::from(r.wages[i]);
                }
                if c.provenance == Provenance::Estimated {
                    s.estimated = true;
                }
            }
            s.population += pop;
            households += (u128::from(pop) * 10).div_ceil(u128::from(r.household_size)) as u64;
            subsistence += i128::from(pop) * i128::from(r.subsistence);
            s.wealth = s.wealth.saturating_add(r.wealth);
            if let Some(f) = self.flows.get(&(self.year - 1, r.id)) {
                let l = &mut s.last_year;
                l.start += f.start;
                l.seeded += f.seeded;
                l.births += f.births;
                l.deaths += f.deaths;
                l.in_internal += f.in_internal;
                l.out_internal += f.out_internal;
                l.in_external += f.in_external;
                l.out_external += f.out_external;
                l.urbanised += f.urbanised;
                l.end = Some(l.end.unwrap_or(0) + f.end.unwrap_or(0));
            }
        }
        s.households = households;
        s.income = Money::try_from(income).unwrap_or(Money::MAX);
        s.living_standard = if subsistence > 0 {
            u32::try_from(income * 100 / subsistence).unwrap_or(u32::MAX)
        } else {
            0
        };
        s
    }

    /// Summary of a polity at the current year.
    pub fn polity_summary(&self, polity: PolityRef) -> PopulationSummary {
        self.summarise(|r| self.regions.get(&r).is_some_and(|x| x.polity == polity))
    }

    /// Summary of one region at the current year.
    pub fn region_summary(&self, region: RegionId) -> PopulationSummary {
        self.summarise(|r| r == region)
    }

    /// Validates and applies.
    pub fn execute(&mut self, c: &PopulationCommand) -> Result<Vec<PopulationEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        for (k, c) in &self.cohorts {
            if c.count == 0 || c.count > MAX_PERSONS {
                e.push(format!("cohort {k:?}: count out of range"));
            }
            if !self.regions.contains_key(&k.region) || usize::from(k.age) >= AGE_BANDS {
                e.push(format!("cohort {k:?}: unknown region or age band"));
            }
        }
        for (id, r) in &self.regions {
            if *id != r.id || *id == ABROAD {
                e.push(format!("region {id}: id mismatch"));
            }
            if r.mortality.len() != AGE_BANDS
                || r.sectors.len() != SECTORS
                || r.wages.len() != SECTORS
            {
                e.push(format!("region {id}: parameter arrays"));
            }
            if !self.flows.contains_key(&(self.year, *id)) {
                e.push(format!("region {id}: no flow for the current year"));
            }
        }
        // Population balance of every flow; open flows end at the current population.
        for ((year, region), f) in &self.flows {
            let end = match f.end {
                Some(v) => u128::from(v),
                None if *year == self.year => u128::from(self.region_population(*region)),
                None => {
                    e.push(format!("flow {year}/{region} not closed"));
                    continue;
                }
            };
            let start_side = u128::from(f.start)
                + u128::from(f.seeded)
                + u128::from(f.births)
                + u128::from(f.in_internal)
                + u128::from(f.in_external);
            let out_side =
                u128::from(f.deaths) + u128::from(f.out_internal) + u128::from(f.out_external);
            if start_side < out_side || start_side - out_side != end {
                e.push(format!("flow {year}/{region}: population balance broken"));
            }
        }
        // Internal migration cancels per year and polity at the time of the move.
        let mut moves: BTreeMap<i32, (u64, u64)> = BTreeMap::new();
        for m in self.migrations.iter().filter(|m| m.internal) {
            let x = moves.entry(m.year).or_default();
            x.0 += m.amount;
            x.1 += m.amount;
        }
        for (year, (inn, out)) in moves {
            let flows_in: u64 = self
                .flows
                .range((year, 0)..=(year, u32::MAX))
                .map(|(_, f)| f.in_internal)
                .sum();
            let flows_out: u64 = self
                .flows
                .range((year, 0)..=(year, u32::MAX))
                .map(|(_, f)| f.out_internal)
                .sum();
            if flows_in != inn || flows_out != out || flows_in != flows_out {
                e.push(format!("{year}: internal migration does not cancel"));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &PopulationQuery) -> PopulationAnswer {
        match q {
            PopulationQuery::Polity(p) => PopulationAnswer::Summary(self.polity_summary(*p)),
            PopulationQuery::Region(r) => PopulationAnswer::Summary(self.region_summary(*r)),
            PopulationQuery::Check => PopulationAnswer::Check(self.check()),
        }
    }
}

/// Seed cohorts of a region from totals per age band and sex: each band is
/// split by settlement (urban share in basis points), occupation (children,
/// sectors by the shares, retired 65+) with one culture and religion.
pub fn seed_cohorts(
    region: RegionId,
    pyramid: &[(u64, u64); AGE_BANDS],
    urban_bp: u16,
    sectors_bp: [u16; SECTORS],
    education: Education,
    culture: u32,
    religion: u32,
) -> Vec<SeedCohort> {
    let mut out = Vec::new();
    for (age, (m, f)) in pyramid.iter().enumerate() {
        for (sex, n) in [(Sex::Male, *m), (Sex::Female, *f)] {
            let by_settlement = apportion(
                n,
                &[
                    u64::from(10_000 - urban_bp.min(10_000)),
                    u64::from(urban_bp.min(10_000)),
                ],
            );
            for (settlement, s) in [
                (Settlement::Rural, by_settlement[0]),
                (Settlement::Urban, by_settlement[1]),
            ] {
                let key = CohortKey {
                    region,
                    settlement,
                    age: age as u8,
                    sex,
                    education: if age == 0 { Education::None } else { education },
                    occupation: Occupation::Child,
                    culture,
                    religion,
                };
                if age == 0 {
                    out.push(SeedCohort { key, count: s });
                } else if age == AGE_BANDS - 1 {
                    out.push(SeedCohort {
                        key: CohortKey {
                            occupation: Occupation::Retired,
                            ..key
                        },
                        count: s,
                    });
                } else {
                    let by_sector = apportion(s, &sectors_bp.map(u64::from));
                    for (i, w) in by_sector.into_iter().enumerate() {
                        out.push(SeedCohort {
                            key: CohortKey {
                                occupation: Occupation::of_sector(i),
                                ..key
                            },
                            count: w,
                        });
                    }
                }
            }
        }
    }
    out.retain(|c| c.count > 0);
    out
}

/// Seed fixture (game test data, not historical figures): polity 1 with two
/// regions (10 capital, 11 province) and polity 2 with region 20; estimated
/// pyramids, rates and wages; one year advanced with internal and external
/// migration.
pub fn seed_fixture() -> PopulationState {
    use PopulationCommand as C;
    let mut s = PopulationState::new();
    let run = |s: &mut PopulationState, c: C| {
        s.execute(&c).expect("seed command");
    };
    let pyramid: [(u64, u64); AGE_BANDS] = [
        (900_000, 880_000),
        (560_000, 560_000),
        (520_000, 530_000),
        (470_000, 490_000),
        (400_000, 430_000),
        (300_000, 340_000),
        (250_000, 330_000),
    ];
    for (region, polity, name, urban) in [
        (10, 1, "Hauptstadtregion", 8_000u16),
        (11, 1, "Provinz", 2_500),
        (20, 2, "Nachbarland", 4_000),
    ] {
        run(
            &mut s,
            C::AddRegion {
                region,
                polity,
                name: name.into(),
            },
        );
        run(
            &mut s,
            C::Seed {
                region,
                cohorts: seed_cohorts(
                    region,
                    &pyramid,
                    urban,
                    [3_000, 3_500, 3_500],
                    Education::Primary,
                    1,
                    1,
                ),
                provenance: Provenance::Estimated,
                source: "Testdaten (geschätzt), keine historische Quelle".into(),
            },
        );
        run(
            &mut s,
            C::SetRates {
                region,
                rates: Rates {
                    birth_rate: 18,
                    mortality: vec![8, 2, 3, 4, 8, 16, 60],
                    urbanisation: 10,
                },
            },
        );
        run(
            &mut s,
            C::SetEconomy {
                region,
                economy: Economy {
                    sectors: vec![3_000, 3_500, 3_500],
                    entry_education: Education::Primary,
                    wages: vec![900, 1_400, 1_600],
                    subsistence: 400,
                    household_size: 42,
                },
            },
        );
    }
    run(
        &mut s,
        C::Migrate {
            from: 11,
            to: 10,
            amount: 12_000,
            culture: 0,
            religion: 0,
        },
    );
    run(
        &mut s,
        C::Migrate {
            from: 20,
            to: 10,
            amount: 8_000,
            culture: 0,
            religion: 0,
        },
    );
    run(
        &mut s,
        C::Migrate {
            from: ABROAD,
            to: 11,
            amount: 3_000,
            culture: 2,
            religion: 2,
        },
    );
    run(&mut s, C::AdvanceYear);
    s
}

/// F-19 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct PopulationDomain;

impl Domain for PopulationDomain {
    const SCHEMA_ID: &'static str = "kod.population";
    const SCHEMA_VERSION: u32 = 1;
    type State = PopulationState;
    type Command = PopulationCommand;
    type Event = PopulationEvent;
    type Query = PopulationQuery;
    type Answer = PopulationAnswer;

    fn validate(
        state: &PopulationState,
        _actor: ActorId,
        c: &PopulationCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut PopulationState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &PopulationCommand,
        events: &mut Vec<PopulationEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &PopulationState, q: &PopulationQuery) -> PopulationAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

fn bad_tag(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

struct_codec!(CohortKey {
    region,
    settlement,
    age,
    sex,
    education,
    occupation,
    culture,
    religion
});
struct_codec!(Cohort { count, provenance });
struct_codec!(Region {
    id,
    polity,
    name,
    birth_rate,
    mortality,
    urbanisation,
    sectors,
    entry_education,
    wages,
    subsistence,
    household_size,
    wealth
});
struct_codec!(DemographicFlow {
    start,
    seeded,
    births,
    deaths,
    in_internal,
    out_internal,
    in_external,
    out_external,
    urbanised,
    end
});
struct_codec!(MigrationFlow {
    year,
    from,
    to,
    amount,
    internal
});
struct_codec!(SeedCohort { key, count });
struct_codec!(Rates {
    birth_rate,
    mortality,
    urbanisation
});
struct_codec!(Economy {
    sectors,
    entry_education,
    wages,
    subsistence,
    household_size
});
struct_codec!(PopulationState {
    year,
    regions,
    cohorts,
    flows,
    migrations,
    sources
});

impl Encode for PopulationCommand {
    fn encode(&self, enc: &mut Encoder) {
        use PopulationCommand as C;
        match self {
            C::AddRegion {
                region,
                polity,
                name,
            } => {
                enc.put(&0u8);
                enc.put(region);
                enc.put(polity);
                enc.put(name);
            }
            C::SetPolity { region, polity } => {
                enc.put(&1u8);
                enc.put(region);
                enc.put(polity);
            }
            C::Seed {
                region,
                cohorts,
                provenance,
                source,
            } => {
                enc.put(&2u8);
                enc.put(region);
                enc.put(cohorts);
                enc.put(provenance);
                enc.put(source);
            }
            C::SetRates { region, rates } => {
                enc.put(&3u8);
                enc.put(region);
                enc.put(rates);
            }
            C::SetEconomy { region, economy } => {
                enc.put(&4u8);
                enc.put(region);
                enc.put(economy);
            }
            C::Migrate {
                from,
                to,
                amount,
                culture,
                religion,
            } => {
                enc.put(&5u8);
                enc.put(from);
                enc.put(to);
                enc.put(amount);
                enc.put(culture);
                enc.put(religion);
            }
            C::AdvanceYear => enc.put(&6u8),
            C::SetStartYear(y) => {
                enc.put(&7u8);
                enc.put(y);
            }
        }
    }
}

impl Decode for PopulationCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use PopulationCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::AddRegion {
                region: dec.get()?,
                polity: dec.get()?,
                name: dec.get()?,
            },
            1 => C::SetPolity {
                region: dec.get()?,
                polity: dec.get()?,
            },
            2 => C::Seed {
                region: dec.get()?,
                cohorts: dec.get()?,
                provenance: dec.get()?,
                source: dec.get()?,
            },
            3 => C::SetRates {
                region: dec.get()?,
                rates: dec.get()?,
            },
            4 => C::SetEconomy {
                region: dec.get()?,
                economy: dec.get()?,
            },
            5 => C::Migrate {
                from: dec.get()?,
                to: dec.get()?,
                amount: dec.get()?,
                culture: dec.get()?,
                religion: dec.get()?,
            },
            6 => C::AdvanceYear,
            7 => C::SetStartYear(dec.get()?),
            _ => return Err(bad_tag("PopulationCommand", tag)),
        })
    }
}

impl Encode for PopulationEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Region(r) => {
                enc.put(&0u8);
                enc.put(r);
            }
            Self::Migrated(a, b, n) => {
                enc.put(&1u8);
                enc.put(a);
                enc.put(b);
                enc.put(n);
            }
            Self::Year(y) => {
                enc.put(&2u8);
                enc.put(y);
            }
        }
    }
}

impl Decode for PopulationEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Region(dec.get()?),
            1 => Self::Migrated(dec.get()?, dec.get()?, dec.get()?),
            2 => Self::Year(dec.get()?),
            _ => return Err(bad_tag("PopulationEvent", tag)),
        })
    }
}
