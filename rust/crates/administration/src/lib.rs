//! F-12 administration, ministries and public services (#22).
//!
//! Every polity may have one civil service ([`CivilService`]): a treasury,
//! a salary per post, a base corruption, a federal structure and a degree
//! of local autonomy. Ministries ([`Ministry`]) group agencies ([`Agency`])
//! that have a function, staff and a staff target. Each ministry has a
//! yearly budget allocation and may have a responsible minister.
//!
//! Rules:
//! - Budgets are booked: [`AdministrationCommand::Settle`] pays the budgets
//!   of one year from the treasury (pro rata when it does not suffice). Every
//!   payment is a journal entry; opening balance + deposits − payments is
//!   always the treasury.
//! - Performance = staffing × funding × (1 − corruption loss). Missing staff
//!   lowers performance. Capacity is the staff-weighted mean of all ministries.
//! - Appointing a minister changes responsibility only; treasury, budgets and
//!   staff stay as they are.
//! - In realism mode portfolios respect their epoch (game thresholds, not a
//!   claim about any single state). Deposits into the treasury and changes of
//!   the base corruption are sandbox overrides and are logged with year and
//!   reason; so is every mode change. Revenue comes later from F-15.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Person identifier (from `kod-person`).
pub type PersonRef = u32;
/// Year (astronomical numbering).
pub type Year = i32;
/// Amount of money in whole currency units.
pub type Money = i64;

/// Ministry identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MinistryId(pub u32);

/// Agency identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AgencyId(pub u32);

/// Maximum name length in bytes.
pub const MAX_NAME_BYTES: usize = 60;
/// Maximum reason length in bytes.
pub const MAX_REASON_BYTES: usize = 120;
/// Maximum agencies per ministry.
pub const MAX_AGENCIES: usize = 16;
/// Maximum staff (and staff target) of one agency.
pub const MAX_STAFF: u32 = 10_000_000;
/// Largest amount of money in any field.
pub const MAX_MONEY: Money = 1_000_000_000_000;
/// Largest yearly salary per post.
pub const MAX_SALARY: Money = 1_000_000;
/// Valid years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Name of the central office every ministry is founded with.
pub const CENTRAL_OFFICE: &str = "Zentralstelle";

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
    /// Portfolio of a ministry.
    Portfolio {
        /// Interior.
        Interior = 0,
        /// Finance.
        Finance = 1,
        /// Justice.
        Justice = 2,
        /// Education.
        Education = 3,
        /// Health.
        Health = 4,
        /// Defence.
        Defense = 5,
        /// Foreign affairs.
        Foreign = 6,
        /// Economy and trade.
        Economy = 7,
        /// Infrastructure and transport.
        Infrastructure = 8,
    }
);

impl Portfolio {
    /// First year a ministry of this portfolio may be founded in realism mode.
    /// Game thresholds, not a claim about any single state.
    pub fn since(self) -> Year {
        match self {
            Self::Interior | Self::Finance | Self::Justice | Self::Defense | Self::Foreign => {
                *YEAR_RANGE.start()
            }
            Self::Education => 1774,
            Self::Economy => 1800,
            Self::Infrastructure => 1830,
            Self::Health => 1880,
        }
    }
}

tagged_enum!(
    /// Function of an agency.
    Function {
        /// General administration.
        General = 0,
        /// Tax collection (finance ministries only).
        Taxation = 1,
        /// Police.
        Police = 2,
        /// Courts.
        Courts = 3,
        /// Schools.
        Schools = 4,
        /// Health services.
        Health = 5,
        /// Roads and transport.
        Roads = 6,
        /// Statistics and census.
        Statistics = 7,
    }
);

tagged_enum!(
    /// Territorial structure of the administration.
    Federalism {
        /// Unitary state: local autonomy at most 30 %.
        Unitary = 0,
        /// Decentralised state: local autonomy at most 60 %.
        Decentralized = 1,
        /// Federal state: local autonomy at least 20 %.
        Federal = 2,
    }
);

impl Federalism {
    /// Allowed local autonomy in percent.
    pub fn autonomy_range(self) -> std::ops::RangeInclusive<u8> {
        match self {
            Self::Unitary => 0..=30,
            Self::Decentralized => 0..=60,
            Self::Federal => 20..=100,
        }
    }
}

tagged_enum!(
    /// Rule mode.
    Mode {
        /// Epoch rules apply; overrides are rejected.
        Realism = 0,
        /// Overrides are allowed and logged.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Kind of a journal entry.
    BookingKind {
        /// Opening balance when the civil service was established.
        Opening = 0,
        /// Sandbox deposit.
        Deposit = 1,
        /// Budget payment to a ministry.
        Payment = 2,
        /// Appropriation from the state budget (F-15).
        Appropriation = 3,
    }
);

/// Agency: a public service with a function, staff and a staff target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agency {
    /// Id.
    pub id: AgencyId,
    /// Name.
    pub name: String,
    /// Function.
    pub function: Function,
    /// Staff employed.
    pub staff: u32,
    /// Staff the agency needs for full performance.
    pub staff_needed: u32,
}

/// Ministry with its agencies, budget allocation and minister.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ministry {
    /// Id.
    pub id: MinistryId,
    /// Polity.
    pub polity: PolityRef,
    /// Portfolio.
    pub portfolio: Portfolio,
    /// Name.
    pub name: String,
    /// Responsible minister (person), if any.
    pub minister: Option<PersonRef>,
    /// Yearly budget allocation.
    pub budget: Money,
    /// Year of foundation.
    pub founded: Year,
    /// Agencies by id.
    pub agencies: BTreeMap<AgencyId, Agency>,
    /// Amount paid in the last settled year.
    pub paid: Money,
    /// Last settled year.
    pub paid_year: Option<Year>,
}

impl Ministry {
    /// Total staff.
    pub fn staff(&self) -> u64 {
        self.agencies.values().map(|a| u64::from(a.staff)).sum()
    }
    /// Total staff target.
    pub fn staff_needed(&self) -> u64 {
        self.agencies
            .values()
            .map(|a| u64::from(a.staff_needed))
            .sum()
    }
}

/// Civil service of one polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CivilService {
    /// Polity.
    pub polity: PolityRef,
    /// Treasury balance, never negative.
    pub treasury: Money,
    /// Opening balance.
    pub opening: Money,
    /// Sum of sandbox deposits.
    pub deposits: Money,
    /// Sum of budget payments.
    pub payments: Money,
    /// Yearly salary per post.
    pub salary: Money,
    /// Base corruption in percent.
    pub corruption: u8,
    /// Territorial structure.
    pub federalism: Federalism,
    /// Local autonomy in percent.
    pub autonomy: u8,
    /// Settled years.
    pub settled: BTreeSet<Year>,
}

/// Journal entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booking {
    /// Polity.
    pub polity: PolityRef,
    /// Year.
    pub year: Year,
    /// Kind.
    pub kind: BookingKind,
    /// Ministry for payments.
    pub ministry: Option<MinistryId>,
    /// Amount (always positive or zero).
    pub amount: Money,
}

/// Sandbox log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    /// Money was deposited into a treasury.
    Deposit {
        /// Polity.
        polity: PolityRef,
        /// Year.
        year: Year,
        /// Amount.
        amount: Money,
        /// Reason given.
        reason: String,
    },
    /// The base corruption was set.
    Corruption {
        /// Polity.
        polity: PolityRef,
        /// Year.
        year: Year,
        /// New base corruption.
        corruption: u8,
        /// Reason given.
        reason: String,
    },
    /// The rule mode changed.
    ModeChanged {
        /// Year.
        year: Year,
        /// New mode.
        mode: Mode,
        /// Reason given.
        reason: String,
    },
}

/// Computed figures of one ministry (all in percent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinistryCapacity {
    /// Ministry.
    pub ministry: MinistryId,
    /// Staff / staff target.
    pub staffing: u8,
    /// Paid / staff cost of the last settled year.
    pub funding: u8,
    /// Corruption risk.
    pub corruption_risk: u8,
    /// Performance.
    pub performance: u8,
    /// Yearly staff cost.
    pub cost: Money,
}

/// Computed administrative capacity of a polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdministrativeCapacity {
    /// Polity.
    pub polity: PolityRef,
    /// Staff-weighted mean performance in percent.
    pub capacity: u8,
    /// Staff / staff target over all ministries.
    pub staffing: u8,
    /// Paid / staff cost over all ministries.
    pub funding: u8,
    /// Tax enforcement in percent (tax agencies, less local autonomy).
    pub tax_enforcement: u8,
    /// Staff-weighted corruption risk.
    pub corruption_risk: u8,
    /// Total staff.
    pub staff: u64,
    /// Total staff target.
    pub staff_needed: u64,
    /// Sum of budget allocations.
    pub budget: Money,
    /// Per ministry, in id order.
    pub ministries: Vec<MinistryCapacity>,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdministrationState {
    /// Rule mode.
    pub mode: Mode,
    /// Civil services by polity.
    pub services: BTreeMap<PolityRef, CivilService>,
    /// Ministries by id.
    pub ministries: BTreeMap<MinistryId, Ministry>,
    /// Journal (append only).
    pub journal: Vec<Booking>,
    /// Sandbox log (append only).
    pub log: Vec<LogEntry>,
    /// Next ministry id.
    pub next_ministry: u32,
    /// Next agency id.
    pub next_agency: u32,
}

impl Default for AdministrationState {
    fn default() -> Self {
        Self {
            mode: Mode::Realism,
            services: BTreeMap::new(),
            ministries: BTreeMap::new(),
            journal: Vec::new(),
            log: Vec::new(),
            next_ministry: 1,
            next_agency: 1,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdministrationCommand {
    /// Establish the civil service of a polity (scenario setup).
    Establish {
        /// Polity.
        polity: PolityRef,
        /// Opening treasury balance.
        treasury: Money,
        /// Yearly salary per post.
        salary: Money,
        /// Base corruption in percent.
        corruption: u8,
        /// Territorial structure.
        federalism: Federalism,
        /// Local autonomy in percent.
        autonomy: u8,
        /// Year.
        year: Year,
    },
    /// Found a ministry with a central office; one per portfolio and polity.
    FoundMinistry {
        /// Polity.
        polity: PolityRef,
        /// Portfolio.
        portfolio: Portfolio,
        /// Name.
        name: String,
        /// Staff target of the central office.
        staff_needed: u32,
        /// Year.
        year: Year,
    },
    /// Dissolve a ministry with its agencies.
    DissolveMinistry(MinistryId),
    /// Add an agency to a ministry.
    FoundAgency {
        /// Ministry.
        ministry: MinistryId,
        /// Name.
        name: String,
        /// Function.
        function: Function,
        /// Staff target.
        staff_needed: u32,
    },
    /// Close an agency (a ministry keeps at least one).
    CloseAgency(AgencyId),
    /// Hire or dismiss staff of an agency.
    SetStaff {
        /// Agency.
        agency: AgencyId,
        /// New staff.
        staff: u32,
    },
    /// Set the yearly budget allocation of a ministry.
    SetBudget {
        /// Ministry.
        ministry: MinistryId,
        /// Amount.
        amount: Money,
    },
    /// Appoint or remove the minister; changes responsibility only.
    AppointMinister {
        /// Ministry.
        ministry: MinistryId,
        /// Person, `None` leaves the post vacant.
        person: Option<PersonRef>,
    },
    /// Set the yearly salary per post.
    SetSalary {
        /// Polity.
        polity: PolityRef,
        /// Salary.
        salary: Money,
    },
    /// Set the territorial structure and local autonomy.
    SetFederalism {
        /// Polity.
        polity: PolityRef,
        /// Structure.
        federalism: Federalism,
        /// Local autonomy in percent.
        autonomy: u8,
    },
    /// Book the budget payments of one year (later than every settled year).
    Settle {
        /// Polity.
        polity: PolityRef,
        /// Year.
        year: Year,
    },
    /// Sandbox only: deposit money into a treasury (logged).
    Deposit {
        /// Polity.
        polity: PolityRef,
        /// Amount.
        amount: Money,
        /// Reason.
        reason: String,
        /// Year.
        year: Year,
    },
    /// Transfer from the state budget (F-15) into the treasury; counted with the deposits.
    Appropriate {
        /// Polity.
        polity: PolityRef,
        /// Amount.
        amount: Money,
        /// Year.
        year: Year,
    },
    /// Sandbox only: set the base corruption (logged).
    SetCorruption {
        /// Polity.
        polity: PolityRef,
        /// Base corruption in percent.
        corruption: u8,
        /// Reason.
        reason: String,
        /// Year.
        year: Year,
    },
    /// Remove the civil service and ministries of a polity (journal stays).
    Abolish(PolityRef),
    /// Switch the rule mode (logged).
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
        /// Year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdministrationEvent {
    /// A civil service was established, changed or abolished.
    Service(PolityRef),
    /// A ministry was founded, changed or dissolved.
    Ministry(MinistryId),
    /// An agency was founded, changed or closed.
    Agency(AgencyId),
    /// The minister of a ministry changed.
    MinisterChanged {
        /// Ministry.
        ministry: MinistryId,
        /// Previous minister.
        from: Option<PersonRef>,
        /// New minister.
        to: Option<PersonRef>,
    },
    /// The budgets of a year were booked.
    Settled {
        /// Polity.
        polity: PolityRef,
        /// Year.
        year: Year,
        /// Total paid.
        paid: Money,
    },
    /// A log entry was appended (index into the log).
    Logged(u32),
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdministrationQuery {
    /// Civil service of a polity.
    Service(PolityRef),
    /// Ministries of a polity in id order.
    Ministries(PolityRef),
    /// Administrative capacity of a polity.
    Capacity(PolityRef),
    /// Journal entries of a polity.
    Journal(PolityRef),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdministrationAnswer {
    /// Civil service.
    Service(Option<CivilService>),
    /// Ministries.
    Ministries(Vec<Ministry>),
    /// Capacity (None without civil service).
    Capacity(Option<AdministrativeCapacity>),
    /// Journal.
    Journal(Vec<Booking>),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}

fn conflict(msg: String) -> CommandError {
    CommandError::Conflict(msg)
}

fn unknown(msg: String) -> CommandError {
    CommandError::UnknownTarget(msg)
}

fn check_text(s: &str, max: usize) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > max || s.trim().len() != s.len() {
        return Err(invalid(
            "text must be non-empty, without outer spaces and not too long",
        ));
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

fn check_money(m: Money, max: Money) -> Result<(), CommandError> {
    if (0..=max).contains(&m) {
        Ok(())
    } else {
        Err(invalid("amount out of range"))
    }
}

fn check_percent(p: u8) -> Result<(), CommandError> {
    if p <= 100 {
        Ok(())
    } else {
        Err(invalid("percentage above 100"))
    }
}

fn check_autonomy(f: Federalism, autonomy: u8) -> Result<(), CommandError> {
    check_percent(autonomy)?;
    if f.autonomy_range().contains(&autonomy) {
        Ok(())
    } else {
        Err(invalid(
            "local autonomy does not fit the territorial structure",
        ))
    }
}

/// `part * 100 / whole`, capped at 100; `whole == 0` counts as full.
pub fn percent(part: u64, whole: u64) -> u8 {
    if whole == 0 {
        100
    } else {
        (u128::from(part) * 100 / u128::from(whole)).min(100) as u8
    }
}

/// Corruption risk in percent: base + underfunding / 2 + autonomy / 10.
pub fn corruption_risk(base: u8, funding: u8, autonomy: u8) -> u8 {
    (u32::from(base) + u32::from(100 - funding.min(100)) / 2 + u32::from(autonomy) / 10).min(100)
        as u8
}

/// Performance in percent: staffing × funding × (1 − risk / 4).
pub fn performance(staffing: u8, funding: u8, risk: u8) -> u8 {
    let loss = u32::from(risk) / 4;
    (u32::from(staffing) * u32::from(funding) * (100 - loss) / 10_000) as u8
}

impl AdministrationState {
    /// Empty state in realism mode.
    pub fn new() -> Self {
        Self::default()
    }

    fn service(&self, p: PolityRef) -> Result<&CivilService, CommandError> {
        self.services
            .get(&p)
            .ok_or_else(|| unknown(format!("polity {p} has no civil service")))
    }

    fn ministry(&self, m: MinistryId) -> Result<&Ministry, CommandError> {
        self.ministries
            .get(&m)
            .ok_or_else(|| unknown(format!("ministry {}", m.0)))
    }

    /// Ministry holding an agency.
    pub fn agency_owner(&self, a: AgencyId) -> Option<MinistryId> {
        self.ministries
            .values()
            .find(|m| m.agencies.contains_key(&a))
            .map(|m| m.id)
    }

    fn sandbox(&self) -> Result<(), CommandError> {
        if self.mode == Mode::Sandbox {
            Ok(())
        } else {
            Err(CommandError::Unauthorized)
        }
    }

    /// Figures of one ministry under its civil service.
    pub fn ministry_capacity(&self, m: &Ministry) -> MinistryCapacity {
        let svc = &self.services[&m.polity];
        let staff = m.staff();
        let staffing = percent(staff, m.staff_needed());
        let cost =
            (i128::from(staff) * i128::from(svc.salary)).min(i128::from(MAX_MONEY) * 10) as Money;
        let funding = if m.paid_year.is_none() {
            if cost == 0 { 100 } else { 0 }
        } else {
            percent(m.paid.max(0) as u64, cost.max(0) as u64)
        };
        let corruption_risk = corruption_risk(svc.corruption, funding, svc.autonomy);
        MinistryCapacity {
            ministry: m.id,
            staffing,
            funding,
            corruption_risk,
            performance: performance(staffing, funding, corruption_risk),
            cost,
        }
    }

    /// Administrative capacity of a polity.
    pub fn capacity(&self, p: PolityRef) -> Option<AdministrativeCapacity> {
        let svc = self.services.get(&p)?;
        let ms: Vec<&Ministry> = self.ministries.values().filter(|m| m.polity == p).collect();
        let caps: Vec<MinistryCapacity> = ms.iter().map(|m| self.ministry_capacity(m)).collect();
        let staff: u64 = ms.iter().map(|m| m.staff()).sum();
        let needed: u64 = ms.iter().map(|m| m.staff_needed()).sum();
        let weight = |m: &Ministry| m.staff_needed().max(1);
        let total_weight: u64 = ms.iter().map(|m| weight(m)).sum();
        let weighted = |f: &dyn Fn(&MinistryCapacity) -> u8, empty: u8| -> u8 {
            if total_weight == 0 {
                return empty;
            }
            let sum: u64 = ms
                .iter()
                .zip(&caps)
                .map(|(m, c)| weight(m) * u64::from(f(c)))
                .sum();
            (sum / total_weight) as u8
        };
        let cost: Money = caps.iter().map(|c| c.cost).sum();
        let paid: Money = ms
            .iter()
            .filter(|m| m.paid_year.is_some())
            .map(|m| m.paid)
            .sum();
        let settled = ms.iter().any(|m| m.paid_year.is_some());
        // Tax enforcement: staffing of the tax agencies × performance factors of their ministry.
        let mut tax_staff = 0u64;
        let mut tax_needed = 0u64;
        let mut tax_factor = 0u8;
        for (m, c) in ms.iter().zip(&caps) {
            for a in m
                .agencies
                .values()
                .filter(|a| a.function == Function::Taxation)
            {
                tax_staff += u64::from(a.staff);
                tax_needed += u64::from(a.staff_needed);
                tax_factor = performance(100, c.funding, c.corruption_risk);
            }
        }
        let tax_enforcement = if tax_needed == 0 && tax_staff == 0 {
            0
        } else {
            let base = u32::from(percent(tax_staff, tax_needed)) * u32::from(tax_factor) / 100;
            (base * (100 - u32::from(svc.autonomy) / 2) / 100) as u8
        };
        Some(AdministrativeCapacity {
            polity: p,
            capacity: weighted(&|c| c.performance, 0),
            staffing: if ms.is_empty() {
                0
            } else {
                percent(staff, needed)
            },
            funding: if !settled {
                if cost == 0 && !ms.is_empty() { 100 } else { 0 }
            } else {
                percent(paid.max(0) as u64, cost.max(0) as u64)
            },
            tax_enforcement,
            corruption_risk: weighted(&|c| c.corruption_risk, svc.corruption),
            staff,
            staff_needed: needed,
            budget: ms.iter().map(|m| m.budget).sum(),
            ministries: caps,
        })
    }

    /// Payments of a settlement: full budgets, or pro rata when the treasury
    /// does not cover their sum. In ministry id order.
    pub fn payments(&self, p: PolityRef) -> Vec<(MinistryId, Money)> {
        let treasury = self.services.get(&p).map_or(0, |s| s.treasury);
        let ms: Vec<&Ministry> = self.ministries.values().filter(|m| m.polity == p).collect();
        let total: i128 = ms.iter().map(|m| i128::from(m.budget)).sum();
        ms.iter()
            .map(|m| {
                let amount = if total <= i128::from(treasury) {
                    m.budget
                } else {
                    (i128::from(m.budget) * i128::from(treasury) / total) as Money
                };
                (m.id, amount)
            })
            .collect()
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &AdministrationCommand) -> Result<(), CommandError> {
        use AdministrationCommand as C;
        match cmd {
            C::Establish {
                polity,
                treasury,
                salary,
                corruption,
                federalism,
                autonomy,
                year,
            } => {
                check_year(*year)?;
                check_money(*treasury, MAX_MONEY)?;
                check_money(*salary, MAX_SALARY)?;
                check_percent(*corruption)?;
                check_autonomy(*federalism, *autonomy)?;
                if self.services.contains_key(polity) {
                    return Err(conflict(format!(
                        "polity {polity} already has a civil service"
                    )));
                }
            }
            C::FoundMinistry {
                polity,
                portfolio,
                name,
                staff_needed,
                year,
            } => {
                check_year(*year)?;
                check_text(name, MAX_NAME_BYTES)?;
                if *staff_needed > MAX_STAFF {
                    return Err(invalid("staff target too large"));
                }
                self.service(*polity)?;
                if self
                    .ministries
                    .values()
                    .any(|m| m.polity == *polity && m.portfolio == *portfolio)
                {
                    return Err(conflict(format!(
                        "polity {polity} already has this portfolio"
                    )));
                }
                if self.mode == Mode::Realism && *year < portfolio.since() {
                    return Err(conflict(format!(
                        "portfolio {portfolio:?} only from {}",
                        portfolio.since()
                    )));
                }
            }
            C::DissolveMinistry(m) => {
                self.ministry(*m)?;
            }
            C::FoundAgency {
                ministry,
                name,
                function,
                staff_needed,
            } => {
                check_text(name, MAX_NAME_BYTES)?;
                if *staff_needed > MAX_STAFF {
                    return Err(invalid("staff target too large"));
                }
                let m = self.ministry(*ministry)?;
                if m.agencies.len() >= MAX_AGENCIES {
                    return Err(conflict("too many agencies".into()));
                }
                if *function == Function::Taxation && m.portfolio != Portfolio::Finance {
                    return Err(conflict(
                        "tax agencies belong to the finance ministry".into(),
                    ));
                }
            }
            C::CloseAgency(a) => {
                let m = self
                    .agency_owner(*a)
                    .ok_or_else(|| unknown(format!("agency {}", a.0)))?;
                if self.ministries[&m].agencies.len() == 1 {
                    return Err(conflict("a ministry keeps at least one agency".into()));
                }
            }
            C::SetStaff { agency, staff } => {
                self.agency_owner(*agency)
                    .ok_or_else(|| unknown(format!("agency {}", agency.0)))?;
                if *staff > MAX_STAFF {
                    return Err(invalid("staff too large"));
                }
            }
            C::SetBudget { ministry, amount } => {
                self.ministry(*ministry)?;
                check_money(*amount, MAX_MONEY)?;
            }
            C::AppointMinister { ministry, person } => {
                let m = self.ministry(*ministry)?;
                if m.minister == *person {
                    return Err(conflict("already the minister".into()));
                }
                if *person == Some(0) {
                    return Err(invalid("person 0 does not exist"));
                }
            }
            C::SetSalary { polity, salary } => {
                self.service(*polity)?;
                check_money(*salary, MAX_SALARY)?;
            }
            C::SetFederalism {
                polity,
                federalism,
                autonomy,
            } => {
                self.service(*polity)?;
                check_autonomy(*federalism, *autonomy)?;
            }
            C::Settle { polity, year } => {
                check_year(*year)?;
                let s = self.service(*polity)?;
                if s.settled.last().is_some_and(|last| *year <= *last) {
                    return Err(conflict(format!(
                        "year {year} is not after the last settled year"
                    )));
                }
            }
            C::Deposit {
                polity,
                amount,
                reason,
                year,
            } => {
                self.sandbox()?;
                check_year(*year)?;
                check_text(reason, MAX_REASON_BYTES)?;
                let s = self.service(*polity)?;
                if *amount <= 0 || *amount > MAX_MONEY {
                    return Err(invalid("deposit out of range"));
                }
                if s.treasury + amount > MAX_MONEY || s.deposits + amount > MAX_MONEY * 10 {
                    return Err(invalid("treasury would exceed its limit"));
                }
            }
            C::Appropriate {
                polity,
                amount,
                year,
            } => {
                check_year(*year)?;
                let s = self.service(*polity)?;
                if *amount <= 0 || *amount > MAX_MONEY {
                    return Err(invalid("appropriation out of range"));
                }
                if s.treasury + amount > MAX_MONEY || s.deposits + amount > MAX_MONEY * 10 {
                    return Err(invalid("treasury would exceed its limit"));
                }
            }
            C::SetCorruption {
                polity,
                corruption,
                reason,
                year,
            } => {
                self.sandbox()?;
                check_year(*year)?;
                check_text(reason, MAX_REASON_BYTES)?;
                check_percent(*corruption)?;
                self.service(*polity)?;
            }
            C::Abolish(p) => {
                self.service(*p)?;
            }
            C::SetMode { mode, reason, year } => {
                check_year(*year)?;
                check_text(reason, MAX_REASON_BYTES)?;
                if *mode == self.mode {
                    return Err(conflict("mode unchanged".into()));
                }
            }
        }
        Ok(())
    }

    fn log(&mut self, e: LogEntry) -> AdministrationEvent {
        self.log.push(e);
        AdministrationEvent::Logged(self.log.len() as u32 - 1)
    }

    fn new_agency(&mut self, name: &str, function: Function, staff_needed: u32) -> Agency {
        let id = AgencyId(self.next_agency);
        self.next_agency += 1;
        Agency {
            id,
            name: name.into(),
            function,
            staff: 0,
            staff_needed,
        }
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &AdministrationCommand) -> Vec<AdministrationEvent> {
        use AdministrationCommand as C;
        use AdministrationEvent as E;
        let mut ev = Vec::new();
        match cmd {
            C::Establish {
                polity,
                treasury,
                salary,
                corruption,
                federalism,
                autonomy,
                year,
            } => {
                self.services.insert(
                    *polity,
                    CivilService {
                        polity: *polity,
                        treasury: *treasury,
                        opening: *treasury,
                        deposits: 0,
                        payments: 0,
                        salary: *salary,
                        corruption: *corruption,
                        federalism: *federalism,
                        autonomy: *autonomy,
                        settled: BTreeSet::new(),
                    },
                );
                self.journal.push(Booking {
                    polity: *polity,
                    year: *year,
                    kind: BookingKind::Opening,
                    ministry: None,
                    amount: *treasury,
                });
                ev.push(E::Service(*polity));
            }
            C::FoundMinistry {
                polity,
                portfolio,
                name,
                staff_needed,
                year,
            } => {
                let id = MinistryId(self.next_ministry);
                self.next_ministry += 1;
                let central = self.new_agency(CENTRAL_OFFICE, Function::General, *staff_needed);
                let agency = central.id;
                self.ministries.insert(
                    id,
                    Ministry {
                        id,
                        polity: *polity,
                        portfolio: *portfolio,
                        name: name.clone(),
                        minister: None,
                        budget: 0,
                        founded: *year,
                        agencies: BTreeMap::from([(agency, central)]),
                        paid: 0,
                        paid_year: None,
                    },
                );
                ev.push(E::Ministry(id));
                ev.push(E::Agency(agency));
            }
            C::DissolveMinistry(m) => {
                self.ministries.remove(m);
                ev.push(E::Ministry(*m));
            }
            C::FoundAgency {
                ministry,
                name,
                function,
                staff_needed,
            } => {
                let a = self.new_agency(name, *function, *staff_needed);
                let id = a.id;
                self.ministries
                    .get_mut(ministry)
                    .expect("validated")
                    .agencies
                    .insert(id, a);
                ev.push(E::Agency(id));
            }
            C::CloseAgency(a) => {
                let m = self.agency_owner(*a).expect("validated");
                self.ministries
                    .get_mut(&m)
                    .expect("validated")
                    .agencies
                    .remove(a);
                ev.push(E::Agency(*a));
            }
            C::SetStaff { agency, staff } => {
                let m = self.agency_owner(*agency).expect("validated");
                self.ministries
                    .get_mut(&m)
                    .expect("validated")
                    .agencies
                    .get_mut(agency)
                    .expect("validated")
                    .staff = *staff;
                ev.push(E::Agency(*agency));
            }
            C::SetBudget { ministry, amount } => {
                self.ministries.get_mut(ministry).expect("validated").budget = *amount;
                ev.push(E::Ministry(*ministry));
            }
            C::AppointMinister { ministry, person } => {
                let m = self.ministries.get_mut(ministry).expect("validated");
                let from = m.minister;
                m.minister = *person;
                ev.push(E::MinisterChanged {
                    ministry: *ministry,
                    from,
                    to: *person,
                });
            }
            C::SetSalary { polity, salary } => {
                self.services.get_mut(polity).expect("validated").salary = *salary;
                ev.push(E::Service(*polity));
            }
            C::SetFederalism {
                polity,
                federalism,
                autonomy,
            } => {
                let s = self.services.get_mut(polity).expect("validated");
                s.federalism = *federalism;
                s.autonomy = *autonomy;
                ev.push(E::Service(*polity));
            }
            C::Settle { polity, year } => {
                let pay = self.payments(*polity);
                let mut total = 0;
                for (id, amount) in pay {
                    let m = self.ministries.get_mut(&id).expect("listed");
                    m.paid = amount;
                    m.paid_year = Some(*year);
                    total += amount;
                    self.journal.push(Booking {
                        polity: *polity,
                        year: *year,
                        kind: BookingKind::Payment,
                        ministry: Some(id),
                        amount,
                    });
                }
                let s = self.services.get_mut(polity).expect("validated");
                s.treasury -= total;
                s.payments += total;
                s.settled.insert(*year);
                ev.push(E::Settled {
                    polity: *polity,
                    year: *year,
                    paid: total,
                });
                ev.push(E::Service(*polity));
            }
            C::Deposit {
                polity,
                amount,
                reason,
                year,
            } => {
                let s = self.services.get_mut(polity).expect("validated");
                s.treasury += amount;
                s.deposits += amount;
                self.journal.push(Booking {
                    polity: *polity,
                    year: *year,
                    kind: BookingKind::Deposit,
                    ministry: None,
                    amount: *amount,
                });
                ev.push(E::Service(*polity));
                ev.push(self.log(LogEntry::Deposit {
                    polity: *polity,
                    year: *year,
                    amount: *amount,
                    reason: reason.clone(),
                }));
            }
            C::Appropriate {
                polity,
                amount,
                year,
            } => {
                let s = self.services.get_mut(polity).expect("validated");
                s.treasury += amount;
                s.deposits += amount;
                self.journal.push(Booking {
                    polity: *polity,
                    year: *year,
                    kind: BookingKind::Appropriation,
                    ministry: None,
                    amount: *amount,
                });
                ev.push(E::Service(*polity));
            }
            C::SetCorruption {
                polity,
                corruption,
                reason,
                year,
            } => {
                self.services.get_mut(polity).expect("validated").corruption = *corruption;
                ev.push(E::Service(*polity));
                ev.push(self.log(LogEntry::Corruption {
                    polity: *polity,
                    year: *year,
                    corruption: *corruption,
                    reason: reason.clone(),
                }));
            }
            C::Abolish(p) => {
                self.services.remove(p);
                let gone: Vec<MinistryId> = self
                    .ministries
                    .values()
                    .filter(|m| m.polity == *p)
                    .map(|m| m.id)
                    .collect();
                for m in gone {
                    self.ministries.remove(&m);
                    ev.push(E::Ministry(m));
                }
                ev.push(E::Service(*p));
            }
            C::SetMode { mode, reason, year } => {
                self.mode = *mode;
                ev.push(self.log(LogEntry::ModeChanged {
                    year: *year,
                    mode: *mode,
                    reason: reason.clone(),
                }));
            }
        }
        debug_assert!(self.check().is_empty(), "{:?}", self.check());
        ev
    }

    /// Validates and applies.
    pub fn execute(
        &mut self,
        c: &AdministrationCommand,
    ) -> Result<Vec<AdministrationEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        for (p, s) in &self.services {
            if s.polity != *p {
                e.push(format!("service {p}: polity mismatch"));
            }
            if s.treasury < 0 {
                e.push(format!("service {p}: negative treasury"));
            }
            if s.opening + s.deposits - s.payments != s.treasury {
                e.push(format!("service {p}: treasury does not match its bookings"));
            }
            // The journal since the last opening must add up to the treasury.
            let start = self
                .journal
                .iter()
                .rposition(|b| b.polity == *p && b.kind == BookingKind::Opening);
            match start {
                None => e.push(format!("service {p}: no opening booking")),
                Some(i) => {
                    let sum: i128 = self.journal[i..]
                        .iter()
                        .filter(|b| b.polity == *p)
                        .map(|b| match b.kind {
                            BookingKind::Payment => -i128::from(b.amount),
                            _ => i128::from(b.amount),
                        })
                        .sum();
                    if sum != i128::from(s.treasury) {
                        e.push(format!("service {p}: journal does not add up"));
                    }
                }
            }
            if !s.federalism.autonomy_range().contains(&s.autonomy) || s.corruption > 100 {
                e.push(format!("service {p}: percentages out of range"));
            }
        }
        if self.journal.iter().any(|b| b.amount < 0) {
            e.push("negative journal amount".into());
        }
        let mut agencies = BTreeSet::new();
        let mut portfolios = BTreeSet::new();
        for (id, m) in &self.ministries {
            if *id != m.id || id.0 == 0 || id.0 >= self.next_ministry {
                e.push(format!("ministry {} id mismatch", id.0));
            }
            match self.services.get(&m.polity) {
                None => e.push(format!("ministry {} without civil service", id.0)),
                Some(s) => {
                    if m.paid_year.is_some_and(|y| !s.settled.contains(&y)) {
                        e.push(format!("ministry {} paid in an unsettled year", id.0));
                    }
                }
            }
            if !portfolios.insert((m.polity, m.portfolio)) {
                e.push(format!("ministry {}: portfolio twice", id.0));
            }
            if m.agencies.is_empty() || m.agencies.len() > MAX_AGENCIES {
                e.push(format!("ministry {}: agency count", id.0));
            }
            for (aid, a) in &m.agencies {
                if *aid != a.id || aid.0 == 0 || aid.0 >= self.next_agency || !agencies.insert(*aid)
                {
                    e.push(format!("agency {} id mismatch", aid.0));
                }
                if a.function == Function::Taxation && m.portfolio != Portfolio::Finance {
                    e.push(format!("agency {}: taxation outside finance", aid.0));
                }
                if a.staff > MAX_STAFF || a.staff_needed > MAX_STAFF {
                    e.push(format!("agency {}: staff out of range", aid.0));
                }
            }
            if !(0..=MAX_MONEY).contains(&m.budget) || m.paid < 0 {
                e.push(format!("ministry {}: money out of range", id.0));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &AdministrationQuery) -> AdministrationAnswer {
        use AdministrationAnswer as A;
        match q {
            AdministrationQuery::Service(p) => A::Service(self.services.get(p).cloned()),
            AdministrationQuery::Ministries(p) => A::Ministries(
                self.ministries
                    .values()
                    .filter(|m| m.polity == *p)
                    .cloned()
                    .collect(),
            ),
            AdministrationQuery::Capacity(p) => A::Capacity(self.capacity(*p)),
            AdministrationQuery::Journal(p) => A::Journal(
                self.journal
                    .iter()
                    .filter(|b| b.polity == *p)
                    .cloned()
                    .collect(),
            ),
            AdministrationQuery::Check => A::Check(self.check()),
        }
    }
}

/// Seed fixture: a federal state with three staffed and settled ministries,
/// an underfunded unitary state (pro-rata payment) and a sandbox deposit.
pub fn seed_fixture() -> AdministrationState {
    use AdministrationCommand as C;
    let mut s = AdministrationState::new();
    let run = |s: &mut AdministrationState, c: C| s.execute(&c).expect("fixture command");
    run(
        &mut s,
        C::Establish {
            polity: 1,
            treasury: 142_000_000,
            salary: 2_000,
            corruption: 10,
            federalism: Federalism::Federal,
            autonomy: 40,
            year: 1936,
        },
    );
    let staffed = [
        (Portfolio::Interior, "Innenministerium", 20_000, 18_400),
        (Portfolio::Finance, "Finanzministerium", 4_000, 3_600),
        (
            Portfolio::Education,
            "Unterrichtsministerium",
            25_000,
            24_100,
        ),
    ];
    for (portfolio, name, needed, staff) in staffed {
        let ev = run(
            &mut s,
            C::FoundMinistry {
                polity: 1,
                portfolio,
                name: name.into(),
                staff_needed: needed,
                year: 1936,
            },
        );
        let (AdministrationEvent::Ministry(m), AdministrationEvent::Agency(a)) = (&ev[0], &ev[1])
        else {
            unreachable!()
        };
        run(&mut s, C::SetStaff { agency: *a, staff });
        run(
            &mut s,
            C::SetBudget {
                ministry: *m,
                amount: i64::from(staff) * 2_000,
            },
        );
    }
    let ev = run(
        &mut s,
        C::FoundAgency {
            ministry: MinistryId(2),
            name: "Steuerverwaltung".into(),
            function: Function::Taxation,
            staff_needed: 6_000,
        },
    );
    let AdministrationEvent::Agency(tax) = ev[0] else {
        unreachable!()
    };
    run(
        &mut s,
        C::SetStaff {
            agency: tax,
            staff: 6_000,
        },
    );
    run(
        &mut s,
        C::SetBudget {
            ministry: MinistryId(2),
            amount: 9_600 * 2_000,
        },
    );
    run(
        &mut s,
        C::AppointMinister {
            ministry: MinistryId(2),
            person: Some(1),
        },
    );
    run(
        &mut s,
        C::Settle {
            polity: 1,
            year: 1936,
        },
    );

    run(
        &mut s,
        C::Establish {
            polity: 2,
            treasury: 1_000_000,
            salary: 500,
            corruption: 30,
            federalism: Federalism::Unitary,
            autonomy: 10,
            year: 1850,
        },
    );
    let ev = run(
        &mut s,
        C::FoundMinistry {
            polity: 2,
            portfolio: Portfolio::Interior,
            name: "Ministerium des Innern".into(),
            staff_needed: 4_000,
            year: 1850,
        },
    );
    let (AdministrationEvent::Ministry(m), AdministrationEvent::Agency(a)) = (&ev[0], &ev[1])
    else {
        unreachable!()
    };
    let (m, a) = (*m, *a);
    run(
        &mut s,
        C::SetStaff {
            agency: a,
            staff: 4_000,
        },
    );
    run(
        &mut s,
        C::SetBudget {
            ministry: m,
            amount: 2_000_000,
        },
    );
    run(
        &mut s,
        C::Settle {
            polity: 2,
            year: 1850,
        },
    );
    run(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Szenario-Test".into(),
            year: 1851,
        },
    );
    run(
        &mut s,
        C::Deposit {
            polity: 2,
            amount: 1_500_000,
            reason: "Anleihe (bis F-15)".into(),
            year: 1851,
        },
    );
    s
}

/// F-12 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct AdministrationDomain;

impl Domain for AdministrationDomain {
    const SCHEMA_ID: &'static str = "kod.administration";
    const SCHEMA_VERSION: u32 = 1;
    type State = AdministrationState;
    type Command = AdministrationCommand;
    type Event = AdministrationEvent;
    type Query = AdministrationQuery;
    type Answer = AdministrationAnswer;

    fn validate(
        state: &AdministrationState,
        _actor: ActorId,
        c: &AdministrationCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut AdministrationState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &AdministrationCommand,
        events: &mut Vec<AdministrationEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &AdministrationState, q: &AdministrationQuery) -> AdministrationAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for MinistryId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for MinistryId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}
impl Encode for AgencyId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for AgencyId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}

fn bad_tag(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

struct_codec!(Agency {
    id,
    name,
    function,
    staff,
    staff_needed
});
struct_codec!(Ministry {
    id,
    polity,
    portfolio,
    name,
    minister,
    budget,
    founded,
    agencies,
    paid,
    paid_year
});
struct_codec!(CivilService {
    polity,
    treasury,
    opening,
    deposits,
    payments,
    salary,
    corruption,
    federalism,
    autonomy,
    settled
});
struct_codec!(Booking {
    polity,
    year,
    kind,
    ministry,
    amount
});
struct_codec!(AdministrationState {
    mode,
    services,
    ministries,
    journal,
    log,
    next_ministry,
    next_agency
});

impl Encode for LogEntry {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Deposit {
                polity,
                year,
                amount,
                reason,
            } => {
                enc.put(&0u8);
                enc.put(polity);
                enc.put(year);
                enc.put(amount);
                enc.put(reason);
            }
            Self::Corruption {
                polity,
                year,
                corruption,
                reason,
            } => {
                enc.put(&1u8);
                enc.put(polity);
                enc.put(year);
                enc.put(corruption);
                enc.put(reason);
            }
            Self::ModeChanged { year, mode, reason } => {
                enc.put(&2u8);
                enc.put(year);
                enc.put(mode);
                enc.put(reason);
            }
        }
    }
}
impl Decode for LogEntry {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Deposit {
                polity: dec.get()?,
                year: dec.get()?,
                amount: dec.get()?,
                reason: dec.get()?,
            },
            1 => Self::Corruption {
                polity: dec.get()?,
                year: dec.get()?,
                corruption: dec.get()?,
                reason: dec.get()?,
            },
            2 => Self::ModeChanged {
                year: dec.get()?,
                mode: dec.get()?,
                reason: dec.get()?,
            },
            _ => return Err(bad_tag("LogEntry", tag)),
        })
    }
}

impl Encode for AdministrationCommand {
    fn encode(&self, enc: &mut Encoder) {
        use AdministrationCommand as C;
        match self {
            C::Establish {
                polity,
                treasury,
                salary,
                corruption,
                federalism,
                autonomy,
                year,
            } => {
                enc.put(&0u8);
                enc.put(polity);
                enc.put(treasury);
                enc.put(salary);
                enc.put(corruption);
                enc.put(federalism);
                enc.put(autonomy);
                enc.put(year);
            }
            C::FoundMinistry {
                polity,
                portfolio,
                name,
                staff_needed,
                year,
            } => {
                enc.put(&1u8);
                enc.put(polity);
                enc.put(portfolio);
                enc.put(name);
                enc.put(staff_needed);
                enc.put(year);
            }
            C::DissolveMinistry(m) => {
                enc.put(&2u8);
                enc.put(m);
            }
            C::FoundAgency {
                ministry,
                name,
                function,
                staff_needed,
            } => {
                enc.put(&3u8);
                enc.put(ministry);
                enc.put(name);
                enc.put(function);
                enc.put(staff_needed);
            }
            C::CloseAgency(a) => {
                enc.put(&4u8);
                enc.put(a);
            }
            C::SetStaff { agency, staff } => {
                enc.put(&5u8);
                enc.put(agency);
                enc.put(staff);
            }
            C::SetBudget { ministry, amount } => {
                enc.put(&6u8);
                enc.put(ministry);
                enc.put(amount);
            }
            C::AppointMinister { ministry, person } => {
                enc.put(&7u8);
                enc.put(ministry);
                enc.put(person);
            }
            C::SetSalary { polity, salary } => {
                enc.put(&8u8);
                enc.put(polity);
                enc.put(salary);
            }
            C::SetFederalism {
                polity,
                federalism,
                autonomy,
            } => {
                enc.put(&9u8);
                enc.put(polity);
                enc.put(federalism);
                enc.put(autonomy);
            }
            C::Settle { polity, year } => {
                enc.put(&10u8);
                enc.put(polity);
                enc.put(year);
            }
            C::Deposit {
                polity,
                amount,
                reason,
                year,
            } => {
                enc.put(&11u8);
                enc.put(polity);
                enc.put(amount);
                enc.put(reason);
                enc.put(year);
            }
            C::Appropriate {
                polity,
                amount,
                year,
            } => {
                enc.put(&15u8);
                enc.put(polity);
                enc.put(amount);
                enc.put(year);
            }
            C::SetCorruption {
                polity,
                corruption,
                reason,
                year,
            } => {
                enc.put(&12u8);
                enc.put(polity);
                enc.put(corruption);
                enc.put(reason);
                enc.put(year);
            }
            C::Abolish(p) => {
                enc.put(&13u8);
                enc.put(p);
            }
            C::SetMode { mode, reason, year } => {
                enc.put(&14u8);
                enc.put(mode);
                enc.put(reason);
                enc.put(year);
            }
        }
    }
}
impl Decode for AdministrationCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use AdministrationCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::Establish {
                polity: dec.get()?,
                treasury: dec.get()?,
                salary: dec.get()?,
                corruption: dec.get()?,
                federalism: dec.get()?,
                autonomy: dec.get()?,
                year: dec.get()?,
            },
            1 => C::FoundMinistry {
                polity: dec.get()?,
                portfolio: dec.get()?,
                name: dec.get()?,
                staff_needed: dec.get()?,
                year: dec.get()?,
            },
            2 => C::DissolveMinistry(dec.get()?),
            3 => C::FoundAgency {
                ministry: dec.get()?,
                name: dec.get()?,
                function: dec.get()?,
                staff_needed: dec.get()?,
            },
            4 => C::CloseAgency(dec.get()?),
            5 => C::SetStaff {
                agency: dec.get()?,
                staff: dec.get()?,
            },
            6 => C::SetBudget {
                ministry: dec.get()?,
                amount: dec.get()?,
            },
            7 => C::AppointMinister {
                ministry: dec.get()?,
                person: dec.get()?,
            },
            8 => C::SetSalary {
                polity: dec.get()?,
                salary: dec.get()?,
            },
            9 => C::SetFederalism {
                polity: dec.get()?,
                federalism: dec.get()?,
                autonomy: dec.get()?,
            },
            10 => C::Settle {
                polity: dec.get()?,
                year: dec.get()?,
            },
            11 => C::Deposit {
                polity: dec.get()?,
                amount: dec.get()?,
                reason: dec.get()?,
                year: dec.get()?,
            },
            12 => C::SetCorruption {
                polity: dec.get()?,
                corruption: dec.get()?,
                reason: dec.get()?,
                year: dec.get()?,
            },
            13 => C::Abolish(dec.get()?),
            15 => C::Appropriate {
                polity: dec.get()?,
                amount: dec.get()?,
                year: dec.get()?,
            },
            14 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
                year: dec.get()?,
            },
            _ => return Err(bad_tag("AdministrationCommand", tag)),
        })
    }
}

impl Encode for AdministrationEvent {
    fn encode(&self, enc: &mut Encoder) {
        use AdministrationEvent as E;
        match self {
            E::Service(p) => {
                enc.put(&0u8);
                enc.put(p);
            }
            E::Ministry(m) => {
                enc.put(&1u8);
                enc.put(m);
            }
            E::Agency(a) => {
                enc.put(&2u8);
                enc.put(a);
            }
            E::MinisterChanged { ministry, from, to } => {
                enc.put(&3u8);
                enc.put(ministry);
                enc.put(from);
                enc.put(to);
            }
            E::Settled { polity, year, paid } => {
                enc.put(&4u8);
                enc.put(polity);
                enc.put(year);
                enc.put(paid);
            }
            E::Logged(i) => {
                enc.put(&5u8);
                enc.put(i);
            }
        }
    }
}
impl Decode for AdministrationEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use AdministrationEvent as E;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => E::Service(dec.get()?),
            1 => E::Ministry(dec.get()?),
            2 => E::Agency(dec.get()?),
            3 => E::MinisterChanged {
                ministry: dec.get()?,
                from: dec.get()?,
                to: dec.get()?,
            },
            4 => E::Settled {
                polity: dec.get()?,
                year: dec.get()?,
                paid: dec.get()?,
            },
            5 => E::Logged(dec.get()?),
            _ => return Err(bad_tag("AdministrationEvent", tag)),
        })
    }
}
