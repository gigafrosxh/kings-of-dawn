//! F-17 firms, production and supply chains (#27).
//!
//! A [`Firm`] belongs to its owners ([`Ownership`]: polities, persons or its
//! workers as a cooperative) and has cash, a goods stock, a wage and loans.
//! It runs [`Facility`]s: a facility stands in a settlement (F-21), follows
//! one production [`Recipe`] and has machines (capacity) and a workforce.
//!
//! [`FirmCommand::AdvanceMonth`] settles one month, firm by firm in id order:
//!
//! 1. workers: every settlement offers `min(labour, jobs)` of its [`Site`]
//!    (F-19 labour force, F-21 industry jobs); facilities take their hired
//!    workers from it in id order;
//! 2. production per facility (id order): batches are limited by capacity
//!    (machines × batches per machine), labour (workers ÷ workers per batch),
//!    inputs (stock, plus purchases at market price) and funds; missing
//!    inputs are bought, inputs used up and outputs stored;
//! 3. the stock of every output commodity with a price is sold;
//! 4. wages, then interest are paid; a firm that cannot pay becomes
//!    insolvent (step 5);
//! 5. insolvency: the stock is sold at market price and the machines at
//!    [`LIQUIDATION_BP`] of their cost; workers are paid first, then the
//!    loans pro rata, then the owners pro rata. Every unpaid claim is booked
//!    as [`BookingKind::WriteOff`]; nothing is erased without a booking.
//!
//! Rules:
//! - Production is limited by inputs, labour and capacity ([`Limit`]).
//! - Every cash movement of a firm is a [`Booking`] of the ledger: the cash
//!   of a firm always equals the sum of its bookings (write-offs excluded).
//! - Ownership shares (basis points) always sum to 10 000; every change of
//!   owner (sale, privatisation, nationalisation) is logged
//!   ([`OwnershipChange`]) with its price.
//! - In realism mode a recipe is available from its `from_year` (game rule);
//!   sandbox lifts only that rule.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Reserved site owner for a settlement missing from F-21.
pub const MISSING_SETTLEMENT_POLITY: PolityRef = PolityRef::MAX;
/// Settlement identifier (from `kod-settlement`).
pub type SettlementRef = u32;
/// Commodity identifier (from `kod-market`).
pub type CommodityRef = u32;
/// Firm identifier (> 0).
pub type FirmId = u32;
/// Recipe identifier (> 0).
pub type RecipeId = u32;
/// Facility identifier (> 0, assigned in building order).
pub type FacilityId = u32;
/// Loan identifier (> 0, assigned in borrowing order).
pub type LoanId = u32;
/// Money in whole currency units.
pub type Money = i64;
/// Period: year and month (1..=12).
pub type Period = (i32, u8);

/// Full ownership in basis points.
pub const FULL_SHARE: u16 = 10_000;
/// Largest amount of money (cash, cost, price × units).
pub const MAX_MONEY: Money = 1_000_000_000_000_000;
/// Largest price of one unit.
pub const MAX_PRICE: Money = 1_000_000_000;
/// Largest stock or amount of goods in units.
pub const MAX_UNITS: u64 = 1_000_000_000_000;
/// Largest number of people (labour, jobs, workers).
pub const MAX_PEOPLE: u64 = 100_000_000;
/// Most machines of one facility.
pub const MAX_MACHINES: u32 = 10_000;
/// Largest batches per machine and month, and goods or workers per batch.
pub const MAX_PER_BATCH: u64 = 10_000;
/// Most inputs or outputs of a recipe.
pub const MAX_GOODS: usize = 8;
/// Most owners of a firm.
pub const MAX_OWNERS: usize = 16;
/// Most open loans of a firm.
pub const MAX_LOANS: usize = 16;
/// Largest annual interest rate in basis points.
pub const MAX_RATE_BP: u16 = 5_000;
/// Longest text in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Share of the machine cost recovered in insolvency, basis points (game rule).
pub const LIQUIDATION_BP: i64 = 5_000;
/// Largest cash of a firm while it is wound up (the estate is paid out at once).
const ESTATE_LIMIT: Money = Money::MAX / 2;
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
    /// Kind of a party (owner, creditor or counterparty).
    PartyKind {
        /// A polity (state ownership, state loans).
        Polity = 0,
        /// A person (private ownership, private loans).
        Person = 1,
        /// The workers of the firm (cooperative ownership, wages); id 0.
        Workers = 2,
        /// The market (purchases, sales, machines); id 0.
        Market = 3,
        /// A bank (loans).
        Bank = 4,
    }
);

/// A party: kind and id (0 for workers and market, else > 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Party {
    /// Kind.
    pub kind: PartyKind,
    /// Id.
    pub id: u32,
}

impl Party {
    /// A polity.
    pub fn polity(id: PolityRef) -> Self {
        Self {
            kind: PartyKind::Polity,
            id,
        }
    }
    /// A person.
    pub fn person(id: u32) -> Self {
        Self {
            kind: PartyKind::Person,
            id,
        }
    }
    /// A bank.
    pub fn bank(id: u32) -> Self {
        Self {
            kind: PartyKind::Bank,
            id,
        }
    }
    /// The workers.
    pub const WORKERS: Self = Self {
        kind: PartyKind::Workers,
        id: 0,
    };
    /// The market.
    pub const MARKET: Self = Self {
        kind: PartyKind::Market,
        id: 0,
    };

    fn valid(self) -> bool {
        match self.kind {
            PartyKind::Workers | PartyKind::Market => self.id == 0,
            PartyKind::Polity => self.id != 0 && self.id != MISSING_SETTLEMENT_POLITY,
            _ => self.id > 0,
        }
    }

    /// Whether this party may own a firm (polity, person or workers).
    pub fn can_own(self) -> bool {
        self.valid()
            && matches!(
                self.kind,
                PartyKind::Polity | PartyKind::Person | PartyKind::Workers
            )
    }

    /// Whether this party may lend money (polity, person or bank).
    pub fn can_lend(self) -> bool {
        self.valid()
            && matches!(
                self.kind,
                PartyKind::Polity | PartyKind::Person | PartyKind::Bank
            )
    }
}

tagged_enum!(
    /// Legal form of a firm, from its owners.
    FirmKind {
        /// Only polities own it.
        State = 0,
        /// Only persons own it.
        Private = 1,
        /// Only its workers own it.
        Cooperative = 2,
        /// Mixed ownership.
        Mixed = 3,
    }
);

tagged_enum!(
    /// Whether a firm still operates.
    FirmStatus {
        /// Operates.
        Active = 0,
        /// Insolvent and wound up; kept for its history.
        Insolvent = 1,
    }
);

tagged_enum!(
    /// What limited the production of a facility in a month (first binding
    /// limit in this order).
    Limit {
        /// Machines (or room in the stock).
        Capacity = 0,
        /// Workers.
        Labour = 1,
        /// Inputs without price and stock.
        Inputs = 2,
        /// Cash for purchases.
        Funds = 3,
        /// Recipe is not available in the current realism epoch.
        Epoch = 4,
    }
);

tagged_enum!(
    /// Kind of a booking.
    BookingKind {
        /// Capital paid in by an owner.
        Capital = 0,
        /// Inputs bought.
        Purchase = 1,
        /// Outputs sold.
        Sale = 2,
        /// Wages paid to the workers.
        Wages = 3,
        /// Interest paid to a creditor.
        Interest = 4,
        /// Loan received.
        Loan = 5,
        /// Loan repaid.
        Repayment = 6,
        /// Machines bought.
        Investment = 7,
        /// Assets sold (closing a facility or insolvency).
        Liquidation = 8,
        /// Claim paid in insolvency.
        Settlement = 9,
        /// Unpaid claim written off in insolvency (not a cash flow; amount =
        /// claim written off).
        WriteOff = 10,
        /// Rest paid out to an owner in insolvency.
        Payout = 11,
    }
);

tagged_enum!(
    /// Rules mode.
    Mode {
        /// Epoch rules apply.
        Realism = 0,
        /// Epoch rules are lifted.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Whether a recipe can be built by a firm now, or the first reason why not.
    Availability {
        /// Can be built.
        Available = 0,
        /// Not yet available in this year (realism mode).
        Epoch = 1,
        /// Not enough cash for one machine.
        Funds = 2,
        /// The firm is insolvent.
        Insolvent = 3,
    }
);

/// A production recipe: goods per batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    /// Id.
    pub id: RecipeId,
    /// Name.
    pub name: String,
    /// Inputs per batch: commodity and units.
    pub inputs: Vec<(CommodityRef, u64)>,
    /// Outputs per batch: commodity and units (at least one).
    pub outputs: Vec<(CommodityRef, u64)>,
    /// Workers per batch (≥ 1).
    pub workers: u64,
    /// Batches per machine and month (≥ 1).
    pub batches_per_machine: u64,
    /// Cost of one machine.
    pub machine_cost: Money,
    /// First year in realism mode (game rule).
    pub from_year: i32,
}

impl Recipe {
    /// Jobs of `machines` machines.
    pub fn jobs(&self, machines: u32) -> u64 {
        u64::from(machines) * self.batches_per_machine * self.workers
    }
}

/// An owner and its share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ownership {
    /// Owner.
    pub owner: Party,
    /// Share in basis points (> 0).
    pub share_bp: u16,
}

/// A firm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Firm {
    /// Id.
    pub id: FirmId,
    /// Name.
    pub name: String,
    /// Home polity (where it is registered).
    pub polity: PolityRef,
    /// Founding period.
    pub founded: Period,
    /// Status.
    pub status: FirmStatus,
    /// Cash (≥ 0).
    pub cash: Money,
    /// Goods stock by commodity.
    pub stock: BTreeMap<CommodityRef, u64>,
    /// Owners in party order; shares sum to [`FULL_SHARE`] (empty when insolvent).
    pub owners: Vec<Ownership>,
    /// Wage per worker and month.
    pub wage: Money,
}

/// A production site of a firm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facility {
    /// Id.
    pub id: FacilityId,
    /// Firm.
    pub firm: FirmId,
    /// Settlement.
    pub settlement: SettlementRef,
    /// Recipe.
    pub recipe: RecipeId,
    /// Machines (≥ 1).
    pub machines: u32,
    /// Workers the firm wants (≤ jobs).
    pub hired: u64,
    /// Workers of the last month (≤ hired).
    pub workers: u64,
    /// Period of building.
    pub built: Period,
    /// Batches of the last month.
    pub batches: u64,
    /// Machine capacity of the last month in batches (#200: utilisation stays
    /// that of the month when machines are added later).
    pub capacity: u64,
    /// Limit of the last month (`None` before the first month).
    pub limit: Option<Limit>,
}

/// A loan of a firm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loan {
    /// Id.
    pub id: LoanId,
    /// Firm.
    pub firm: FirmId,
    /// Creditor.
    pub creditor: Party,
    /// Outstanding principal (> 0).
    pub principal: Money,
    /// Annual interest rate in basis points.
    pub rate_bp: u16,
}

impl Loan {
    /// Interest of one month (floored).
    pub fn monthly_interest(&self) -> Money {
        (i128::from(self.principal) * i128::from(self.rate_bp) / 120_000) as Money
    }
}

/// Labour and industry jobs of a settlement (synchronised with F-19 and F-21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Site {
    /// Labour force.
    pub labour: u64,
    /// Industry jobs (completed industry buildings).
    pub jobs: u64,
    /// Polity the settlement belongs to; 0 = not assigned (saves of schema 1,
    /// [`FirmCommand::SetSite`]). [`MISSING_SETTLEMENT_POLITY`] marks a missing settlement.
    pub polity: PolityRef,
}

impl Site {
    /// Workers firms may employ here.
    pub fn workforce(&self) -> u64 {
        self.labour.min(self.jobs)
    }

    /// Whether firms of `polity` may build and employ here (#194).
    pub fn open_to(&self, polity: PolityRef) -> bool {
        self.polity != MISSING_SETTLEMENT_POLITY && (self.polity == 0 || self.polity == polity)
    }
}

/// A cash movement of a firm (or a write-off).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booking {
    /// Period.
    pub period: Period,
    /// Firm.
    pub firm: FirmId,
    /// Kind.
    pub kind: BookingKind,
    /// Counterparty.
    pub party: Party,
    /// Commodity of a purchase, sale or stock liquidation (else 0).
    pub commodity: CommodityRef,
    /// Units of goods or machines (else 0).
    pub units: u64,
    /// Cash flow seen from the firm (inflow positive); for a write-off the
    /// claim written off.
    pub amount: Money,
}

/// A change of owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipChange {
    /// Period.
    pub period: Period,
    /// Firm.
    pub firm: FirmId,
    /// Seller (the firm itself as [`PartyKind::Market`] at founding).
    pub from: Party,
    /// Buyer (the market when shares are extinguished in insolvency).
    pub to: Party,
    /// Share in basis points.
    pub share_bp: u16,
    /// Price paid by the buyer to the seller (outside the firm).
    pub price: Money,
}

/// Income statement of one month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Statement {
    /// Sales.
    pub revenue: Money,
    /// Purchased inputs.
    pub inputs: Money,
    /// Wages.
    pub wages: Money,
    /// Interest.
    pub interest: Money,
    /// Profit (revenue − inputs − wages − interest).
    pub profit: Money,
}

/// Balance sheet of a firm at market prices (wide integers: stock values
/// may exceed the money range).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BalanceSheet {
    /// Cash.
    pub cash: i128,
    /// Stock at market prices (stock without price counts 0).
    pub inventory: i128,
    /// Machines at cost.
    pub machines: i128,
    /// Total assets.
    pub assets: i128,
    /// Outstanding loans.
    pub debt: i128,
    /// Equity (assets − debt, may be negative).
    pub equity: i128,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmState {
    /// Current period.
    pub period: Period,
    /// Rules mode.
    pub mode: Mode,
    /// Recipes.
    pub recipes: BTreeMap<RecipeId, Recipe>,
    /// Firms.
    pub firms: BTreeMap<FirmId, Firm>,
    /// Facilities.
    pub facilities: BTreeMap<FacilityId, Facility>,
    /// Loans.
    pub loans: BTreeMap<LoanId, Loan>,
    /// Labour and jobs per settlement.
    pub sites: BTreeMap<SettlementRef, Site>,
    /// Market prices per polity and commodity (synchronised with F-16).
    pub prices: BTreeMap<(PolityRef, CommodityRef), Money>,
    /// Bookings (append only).
    pub ledger: Vec<Booking>,
    /// Changes of owner (append only).
    pub ownership_log: Vec<OwnershipChange>,
    /// Income statement of the last month per firm.
    pub statements: BTreeMap<FirmId, Statement>,
    /// Next facility id.
    pub next_facility: FacilityId,
    /// Next loan id.
    pub next_loan: LoanId,
    /// Reasons of mode changes (append only).
    pub mode_log: Vec<String>,
}

impl Default for FirmState {
    fn default() -> Self {
        Self {
            period: (1936, 1),
            mode: Mode::Realism,
            recipes: BTreeMap::new(),
            firms: BTreeMap::new(),
            facilities: BTreeMap::new(),
            loans: BTreeMap::new(),
            sites: BTreeMap::new(),
            prices: BTreeMap::new(),
            ledger: Vec::new(),
            ownership_log: Vec::new(),
            statements: BTreeMap::new(),
            next_facility: 1,
            next_loan: 1,
            mode_log: Vec::new(),
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirmCommand {
    /// Add a recipe (id > 0, not yet used).
    AddRecipe(Recipe),
    /// Found a firm: every owner pays in capital; shares follow the capital.
    Found {
        /// Id (> 0, new).
        id: FirmId,
        /// Name.
        name: String,
        /// Home polity (> 0).
        polity: PolityRef,
        /// Owners and their capital (> 0 each, distinct owners).
        owners: Vec<(Party, Money)>,
        /// Wage per worker and month.
        wage: Money,
    },
    /// Set labour and industry jobs of a settlement (F-19, F-21).
    SetSite {
        /// Settlement (> 0).
        settlement: SettlementRef,
        /// Labour force.
        labour: u64,
        /// Industry jobs.
        jobs: u64,
    },
    /// Set labour, industry jobs and owner of a settlement (F-19, F-21, #194):
    /// only firms of that polity build and employ there.
    SetSiteOf {
        /// Settlement (> 0).
        settlement: SettlementRef,
        /// Owner (> 0), or [`MISSING_SETTLEMENT_POLITY`] with zero labour and jobs.
        polity: PolityRef,
        /// Labour force.
        labour: u64,
        /// Industry jobs.
        jobs: u64,
    },
    /// Set the market price of a commodity (F-16); 0 removes it.
    SetPrice {
        /// Polity whose markets set the price (> 0).
        polity: PolityRef,
        /// Commodity (> 0).
        commodity: CommodityRef,
        /// Price per unit.
        price: Money,
    },
    /// Build a facility: pays its machines and hires all its jobs.
    BuildFacility {
        /// Firm.
        firm: FirmId,
        /// Settlement (> 0).
        settlement: SettlementRef,
        /// Recipe.
        recipe: RecipeId,
        /// Machines (≥ 1).
        machines: u32,
    },
    /// Buy more machines for a facility (and hire their jobs).
    Invest {
        /// Facility.
        facility: FacilityId,
        /// Additional machines (≥ 1).
        machines: u32,
    },
    /// Close a facility: its machines are sold at [`LIQUIDATION_BP`].
    CloseFacility(FacilityId),
    /// Set the workers a facility wants (≤ its jobs).
    Hire {
        /// Facility.
        facility: FacilityId,
        /// Workers.
        workers: u64,
    },
    /// Set the wage of a firm.
    SetWage {
        /// Firm.
        firm: FirmId,
        /// Wage per worker and month.
        wage: Money,
    },
    /// Take up a loan.
    Borrow {
        /// Firm.
        firm: FirmId,
        /// Creditor (polity, person or bank).
        creditor: Party,
        /// Amount (> 0).
        amount: Money,
        /// Annual rate in basis points.
        rate_bp: u16,
    },
    /// Repay part or all of a loan from cash.
    Repay {
        /// Loan.
        loan: LoanId,
        /// Amount (> 0, ≤ principal and cash).
        amount: Money,
    },
    /// Sell shares from one owner to another party.
    TransferShares {
        /// Firm.
        firm: FirmId,
        /// Seller (an owner).
        from: Party,
        /// Buyer.
        to: Party,
        /// Share (≤ the seller's share).
        share_bp: u16,
        /// Price paid by the buyer.
        price: Money,
    },
    /// Sell all state shares to a private buyer (person or workers); the
    /// price is split among the selling polities by share.
    Privatise {
        /// Firm.
        firm: FirmId,
        /// Buyer.
        buyer: Party,
        /// Price.
        price: Money,
    },
    /// Take all shares of persons and workers into state ownership; the
    /// price (compensation) is split among the sellers by share.
    Nationalise {
        /// Firm.
        firm: FirmId,
        /// Polity taking over (> 0).
        polity: PolityRef,
        /// Price.
        price: Money,
    },
    /// Declare insolvency and wind the firm up.
    Liquidate(FirmId),
    /// Produce, trade and pay for one month and start the next.
    AdvanceMonth,
    /// Switch realism and sandbox with a reason.
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
    },
    /// Set the first period (only while no firm exists).
    SetStart(Period),
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirmEvent {
    /// A recipe was added.
    Recipe(RecipeId),
    /// A firm was founded or changed.
    Firm(FirmId),
    /// A facility was built or changed.
    Facility(FacilityId),
    /// A facility was closed.
    Closed(FacilityId),
    /// A loan was taken up or changed.
    Loan(LoanId),
    /// Owners changed.
    Owners(FirmId),
    /// A site changed.
    Site(SettlementRef),
    /// A price changed.
    Price(CommodityRef),
    /// A facility produced: batches and limit.
    Produced(FacilityId, u64, Limit),
    /// A firm became insolvent; claims written off.
    Insolvent(FirmId, Money),
    /// A month was settled; the new current period.
    Month(Period),
    /// The rules mode changed.
    Mode(Mode),
}

/// View of a facility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacilityView {
    /// Facility.
    pub facility: Facility,
    /// Jobs (machines × batches per machine × workers per batch).
    pub jobs: u64,
    /// Capacity in batches per month.
    pub capacity: u64,
}

/// Full view of a firm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmView {
    /// Firm.
    pub firm: Firm,
    /// Legal form.
    pub kind: FirmKind,
    /// Facilities in id order.
    pub facilities: Vec<FacilityView>,
    /// Loans in id order.
    pub loans: Vec<Loan>,
    /// Balance sheet.
    pub balance: BalanceSheet,
    /// Income statement of the last month.
    pub statement: Statement,
    /// Changes of owner in order.
    pub ownership: Vec<OwnershipChange>,
}

/// One recipe of the build palette of a firm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    /// Recipe.
    pub recipe: RecipeId,
    /// Availability.
    pub availability: Availability,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirmQuery {
    /// View of a firm.
    Firm(FirmId),
    /// Views of all firms of a polity in id order.
    Polity(PolityRef),
    /// Build palette of a firm in recipe order.
    Palette(FirmId),
    /// Bookings of a firm in order.
    Ledger(FirmId),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirmAnswer {
    /// Firm views.
    Firms(Vec<FirmView>),
    /// Palette.
    Palette(Vec<PaletteEntry>),
    /// Bookings.
    Ledger(Vec<Booking>),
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

fn check_period((year, month): Period) -> Result<(), CommandError> {
    if !YEAR_RANGE.contains(&year) || !(1..=12).contains(&month) {
        return Err(invalid("period out of range"));
    }
    Ok(())
}

fn next_period((year, month): Period) -> Period {
    if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

fn check_goods(goods: &[(CommodityRef, u64)]) -> Result<(), CommandError> {
    if goods.len() > MAX_GOODS {
        return Err(invalid("too many goods"));
    }
    let mut seen = BTreeSet::new();
    for (c, n) in goods {
        if *c == 0 || *n == 0 || *n > MAX_PER_BATCH || !seen.insert(*c) {
            return Err(invalid("goods must be distinct, > 0 and in range"));
        }
    }
    Ok(())
}

/// Splits `total` by `weights` (largest remainder, ties in index order).
/// All weights 0 gives everything to the first entry. `total × weight` must
/// fit into `u128` (money and basis points always do).
fn split(total: u128, weights: &[u128]) -> Vec<u128> {
    let sum: u128 = weights.iter().sum();
    if weights.is_empty() {
        return Vec::new();
    }
    if sum == 0 {
        let mut out = vec![0; weights.len()];
        out[0] = total;
        return out;
    }
    let mut out: Vec<u128> = weights.iter().map(|w| total * w / sum).collect();
    let rem: Vec<u128> = weights.iter().map(|w| total * w % sum).collect();
    let mut left = total - out.iter().sum::<u128>();
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|a, b| rem[*b].cmp(&rem[*a]).then(a.cmp(b)));
    for i in order {
        if left == 0 {
            break;
        }
        out[i] += 1;
        left -= 1;
    }
    out
}

/// Legal form of a set of owners.
pub fn kind_of(owners: &[Ownership]) -> FirmKind {
    let all = |k: PartyKind| !owners.is_empty() && owners.iter().all(|o| o.owner.kind == k);
    if all(PartyKind::Polity) {
        FirmKind::State
    } else if all(PartyKind::Person) {
        FirmKind::Private
    } else if all(PartyKind::Workers) {
        FirmKind::Cooperative
    } else {
        FirmKind::Mixed
    }
}

impl FirmState {
    /// Empty state starting in January 1936.
    pub fn new() -> Self {
        Self::default()
    }

    fn firm(&self, id: FirmId) -> Result<&Firm, CommandError> {
        self.firms
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("firm {id}")))
    }

    fn active_firm(&self, id: FirmId) -> Result<&Firm, CommandError> {
        let f = self.firm(id)?;
        if f.status != FirmStatus::Active {
            return Err(conflict("firm is insolvent"));
        }
        Ok(f)
    }

    fn recipe(&self, id: RecipeId) -> Result<&Recipe, CommandError> {
        self.recipes
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("recipe {id}")))
    }

    fn facility(&self, id: FacilityId) -> Result<&Facility, CommandError> {
        self.facilities
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("facility {id}")))
    }

    fn check_construction_site(
        &self,
        settlement: SettlementRef,
        polity: PolityRef,
    ) -> Result<(), CommandError> {
        if let Some(site) = self.sites.get(&settlement) {
            if site.polity == MISSING_SETTLEMENT_POLITY {
                return Err(conflict("settlement no longer exists"));
            }
            if !site.open_to(polity) {
                return Err(conflict("settlement belongs to another polity"));
            }
        }
        Ok(())
    }

    /// Workers wanted by all facilities of a firm, except `skip`.
    fn hired_of(&self, firm: FirmId, skip: FacilityId) -> u64 {
        self.facilities
            .values()
            .filter(|x| x.firm == firm && x.id != skip)
            .map(|x| x.hired)
            .sum()
    }

    fn machine_price(&self, recipe: RecipeId, machines: u32) -> Option<Money> {
        let r = self.recipes.get(&recipe)?;
        let cost = i128::from(r.machine_cost) * i128::from(machines);
        (cost <= i128::from(MAX_MONEY)).then_some(cost as Money)
    }

    /// Price of a commodity in the markets of a polity, if it is traded there.
    pub fn price(&self, polity: PolityRef, commodity: CommodityRef) -> Option<Money> {
        self.prices.get(&(polity, commodity)).copied()
    }

    /// Whether `firm` may build `recipe` now.
    pub fn availability(&self, firm: FirmId, recipe: RecipeId) -> Availability {
        let (Some(f), Some(r)) = (self.firms.get(&firm), self.recipes.get(&recipe)) else {
            return Availability::Insolvent;
        };
        if f.status != FirmStatus::Active {
            Availability::Insolvent
        } else if self.mode == Mode::Realism && self.period.0 < r.from_year {
            Availability::Epoch
        } else if f.cash < r.machine_cost {
            Availability::Funds
        } else {
            Availability::Available
        }
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &FirmCommand) -> Result<(), CommandError> {
        use FirmCommand as C;
        match cmd {
            C::AddRecipe(r) => {
                if r.id == 0 || self.recipes.contains_key(&r.id) {
                    return Err(invalid("recipe id must be new and > 0"));
                }
                check_text(&r.name)?;
                check_goods(&r.inputs)?;
                check_goods(&r.outputs)?;
                if r.outputs.is_empty() {
                    return Err(invalid("a recipe needs an output"));
                }
                if r.inputs
                    .iter()
                    .any(|(c, _)| r.outputs.iter().any(|(o, _)| o == c))
                {
                    return Err(invalid("a commodity cannot be input and output"));
                }
                if !(1..=MAX_PER_BATCH).contains(&r.workers)
                    || !(1..=MAX_PER_BATCH).contains(&r.batches_per_machine)
                {
                    return Err(invalid("workers and batches per machine out of range"));
                }
                if !(0..=MAX_PRICE).contains(&r.machine_cost) {
                    return Err(invalid("machine cost out of range"));
                }
                if !YEAR_RANGE.contains(&r.from_year) {
                    return Err(invalid("year out of range"));
                }
            }
            C::Found {
                id,
                name,
                polity,
                owners,
                wage,
            } => {
                if *id == 0 || self.firms.contains_key(id) {
                    return Err(invalid("firm id must be new and > 0"));
                }
                check_text(name)?;
                if *polity == 0 || *polity == MISSING_SETTLEMENT_POLITY {
                    return Err(invalid("polity out of range"));
                }
                if owners.is_empty() || owners.len() > MAX_OWNERS {
                    return Err(invalid("a firm needs 1 to 16 owners"));
                }
                let mut seen = BTreeSet::new();
                let mut total: i128 = 0;
                for (p, capital) in owners {
                    if !p.can_own() || !seen.insert(*p) {
                        return Err(invalid(
                            "owners must be distinct polities, persons or workers",
                        ));
                    }
                    if *capital <= 0 {
                        return Err(invalid("capital must be > 0"));
                    }
                    total += i128::from(*capital);
                }
                if total > i128::from(MAX_MONEY) {
                    return Err(invalid("capital out of range"));
                }
                // #193: split in the canonical (sorted) order that apply uses.
                let mut sorted = owners.clone();
                sorted.sort_by_key(|(p, _)| *p);
                let weights: Vec<u128> = sorted.iter().map(|(_, c)| *c as u128).collect();
                if split(u128::from(FULL_SHARE), &weights).contains(&0) {
                    return Err(invalid("every owner needs at least one basis point"));
                }
                if !(0..=MAX_PRICE).contains(wage) {
                    return Err(invalid("wage out of range"));
                }
            }
            C::SetSite {
                settlement,
                labour,
                jobs,
            } => {
                if *settlement == 0 || *labour > MAX_PEOPLE || *jobs > MAX_PEOPLE {
                    return Err(invalid("settlement, labour or jobs out of range"));
                }
                if self.sites.get(settlement).is_some_and(|site| {
                    site.polity == MISSING_SETTLEMENT_POLITY && (*labour != 0 || *jobs != 0)
                }) {
                    return Err(conflict("settlement no longer exists"));
                }
            }
            C::SetSiteOf {
                settlement,
                polity,
                labour,
                jobs,
            } => {
                if *settlement == 0
                    || *polity == 0
                    || (*polity == MISSING_SETTLEMENT_POLITY && (*labour != 0 || *jobs != 0))
                    || *labour > MAX_PEOPLE
                    || *jobs > MAX_PEOPLE
                {
                    return Err(invalid("settlement, polity, labour or jobs out of range"));
                }
            }
            C::SetPrice {
                polity,
                commodity,
                price,
            } => {
                if *polity == 0 || *commodity == 0 || !(0..=MAX_PRICE).contains(price) {
                    return Err(invalid("commodity or price out of range"));
                }
            }
            C::BuildFacility {
                firm,
                settlement,
                recipe,
                machines,
            } => {
                let f = self.active_firm(*firm)?;
                let r = self.recipe(*recipe)?;
                if *settlement == 0 || *machines == 0 || *machines > MAX_MACHINES {
                    return Err(invalid("settlement or machines out of range"));
                }
                if self.next_facility == FacilityId::MAX {
                    return Err(conflict("no facility ids left"));
                }
                if self.mode == Mode::Realism && self.period.0 < r.from_year {
                    return Err(conflict("recipe not yet available in this epoch"));
                }
                self.check_construction_site(*settlement, f.polity)?;
                if self
                    .machine_price(*recipe, *machines)
                    .is_none_or(|cost| f.cash < cost)
                {
                    return Err(conflict("not enough cash"));
                }
            }
            C::Invest { facility, machines } => {
                let x = self.facility(*facility)?;
                let f = self.active_firm(x.firm)?;
                if *machines == 0 || *machines > MAX_MACHINES - x.machines {
                    return Err(invalid("machines out of range"));
                }
                // #197: expanding is building; the epoch rule applies alike.
                if self.mode == Mode::Realism && self.period.0 < self.recipe(x.recipe)?.from_year {
                    return Err(conflict("recipe not yet available in this epoch"));
                }
                self.check_construction_site(x.settlement, f.polity)?;
                if self
                    .machine_price(x.recipe, *machines)
                    .is_none_or(|cost| f.cash < cost)
                {
                    return Err(conflict("not enough cash"));
                }
            }
            C::CloseFacility(x) => {
                let x = self.facility(*x)?;
                // #198: the sale must be bookable in full.
                let cash = self.firms.get(&x.firm).map_or(0, |f| f.cash);
                if self.liquidation_value(x) > MAX_MONEY - cash {
                    return Err(conflict("sale exceeds the firm's cash limit"));
                }
            }
            C::Hire { facility, workers } => {
                let x = self.facility(*facility)?;
                let r = self.recipe(x.recipe)?;
                if *workers > r.jobs(x.machines) {
                    return Err(invalid("more workers than jobs"));
                }
                if self.hired_of(x.firm, x.id).saturating_add(*workers) > MAX_PEOPLE {
                    return Err(invalid("more workers than a firm may hire"));
                }
            }
            C::SetWage { firm, wage } => {
                self.active_firm(*firm)?;
                if !(0..=MAX_PRICE).contains(wage) {
                    return Err(invalid("wage out of range"));
                }
            }
            C::Borrow {
                firm,
                creditor,
                amount,
                rate_bp,
            } => {
                let f = self.active_firm(*firm)?;
                if !creditor.can_lend() {
                    return Err(invalid("creditor must be a polity, person or bank"));
                }
                if *amount <= 0 || f.cash.checked_add(*amount).is_none_or(|c| c > MAX_MONEY) {
                    return Err(invalid("amount out of range"));
                }
                if *rate_bp > MAX_RATE_BP {
                    return Err(invalid("rate out of range"));
                }
                if self.next_loan == LoanId::MAX {
                    return Err(conflict("no loan ids left"));
                }
                if self.loans.values().filter(|l| l.firm == *firm).count() >= MAX_LOANS {
                    return Err(conflict("too many loans"));
                }
            }
            C::Repay { loan, amount } => {
                let l = self
                    .loans
                    .get(loan)
                    .ok_or_else(|| CommandError::UnknownTarget(format!("loan {loan}")))?;
                let f = self.active_firm(l.firm)?;
                if *amount <= 0 || *amount > l.principal {
                    return Err(invalid("amount out of range"));
                }
                if *amount > f.cash {
                    return Err(conflict("not enough cash"));
                }
            }
            C::TransferShares {
                firm,
                from,
                to,
                share_bp,
                price,
            } => {
                let f = self.active_firm(*firm)?;
                if !to.can_own() || from == to {
                    return Err(invalid("buyer must be another polity, person or workers"));
                }
                let held = f
                    .owners
                    .iter()
                    .find(|o| o.owner == *from)
                    .map_or(0, |o| o.share_bp);
                if *share_bp == 0 || *share_bp > held {
                    return Err(conflict("seller does not hold this share"));
                }
                if !f.owners.iter().any(|o| o.owner == *to)
                    && f.owners.len() >= MAX_OWNERS
                    && *share_bp < held
                {
                    return Err(conflict("too many owners"));
                }
                if !(0..=MAX_MONEY).contains(price) {
                    return Err(invalid("price out of range"));
                }
            }
            C::Privatise { firm, buyer, price } => {
                let f = self.active_firm(*firm)?;
                if !buyer.can_own() || buyer.kind == PartyKind::Polity {
                    return Err(invalid("buyer must be a person or the workers"));
                }
                if !f.owners.iter().any(|o| o.owner.kind == PartyKind::Polity) {
                    return Err(conflict("firm has no state shares"));
                }
                if !(0..=MAX_MONEY).contains(price) {
                    return Err(invalid("price out of range"));
                }
            }
            C::Nationalise {
                firm,
                polity,
                price,
            } => {
                let f = self.active_firm(*firm)?;
                if *polity == 0 || *polity == MISSING_SETTLEMENT_POLITY {
                    return Err(invalid("polity out of range"));
                }
                if !f.owners.iter().any(|o| o.owner.kind != PartyKind::Polity) {
                    return Err(conflict("firm has no private shares"));
                }
                if !(0..=MAX_MONEY).contains(price) {
                    return Err(invalid("price out of range"));
                }
            }
            C::Liquidate(firm) => {
                self.active_firm(*firm)?;
            }
            C::AdvanceMonth => {
                if !YEAR_RANGE.contains(&next_period(self.period).0) {
                    return Err(conflict("end of the supported years"));
                }
            }
            C::SetMode { reason, .. } => check_text(reason)?,
            C::SetStart(p) => {
                check_period(*p)?;
                if !self.firms.is_empty() {
                    return Err(conflict("start can only be set before founding"));
                }
            }
        }
        Ok(())
    }

    /// Validates and applies a command.
    pub fn execute(&mut self, c: &FirmCommand) -> Result<Vec<FirmEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    #[allow(clippy::too_many_arguments)]
    fn book(
        &mut self,
        firm: FirmId,
        kind: BookingKind,
        party: Party,
        commodity: CommodityRef,
        units: u64,
        amount: Money,
    ) {
        if kind != BookingKind::WriteOff {
            let f = self.firms.get_mut(&firm).expect("booked firm");
            f.cash += amount;
        }
        self.ledger.push(Booking {
            period: self.period,
            firm,
            kind,
            party,
            commodity,
            units,
            amount,
        });
    }

    fn change_owner(&mut self, firm: FirmId, from: Party, to: Party, share_bp: u16, price: Money) {
        let f = self.firms.get_mut(&firm).expect("firm");
        if from.kind != PartyKind::Market {
            let o = f
                .owners
                .iter_mut()
                .find(|o| o.owner == from)
                .expect("validated seller");
            o.share_bp -= share_bp;
        }
        if to.kind != PartyKind::Market {
            match f.owners.iter_mut().find(|o| o.owner == to) {
                Some(o) => o.share_bp += share_bp,
                None => f.owners.push(Ownership {
                    owner: to,
                    share_bp,
                }),
            }
        }
        f.owners.retain(|o| o.share_bp > 0);
        f.owners.sort_by_key(|o| o.owner);
        self.ownership_log.push(OwnershipChange {
            period: self.period,
            firm,
            from,
            to,
            share_bp,
            price,
        });
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &FirmCommand) -> Vec<FirmEvent> {
        use FirmCommand as C;
        use FirmEvent as E;
        let mut ev = Vec::new();
        match cmd {
            C::AddRecipe(r) => {
                self.recipes.insert(r.id, r.clone());
                ev.push(E::Recipe(r.id));
            }
            C::Found {
                id,
                name,
                polity,
                owners,
                wage,
            } => {
                let mut owners: Vec<(Party, Money)> = owners.clone();
                owners.sort_by_key(|(p, _)| *p);
                self.firms.insert(
                    *id,
                    Firm {
                        id: *id,
                        name: name.clone(),
                        polity: *polity,
                        founded: self.period,
                        status: FirmStatus::Active,
                        cash: 0,
                        stock: BTreeMap::new(),
                        owners: Vec::new(),
                        wage: *wage,
                    },
                );
                let weights: Vec<u128> = owners.iter().map(|(_, c)| *c as u128).collect();
                let shares = split(u128::from(FULL_SHARE), &weights);
                for ((p, capital), share) in owners.iter().zip(shares) {
                    self.book(*id, BookingKind::Capital, *p, 0, 0, *capital);
                    if share > 0 {
                        self.change_owner(*id, Party::MARKET, *p, share as u16, *capital);
                    }
                }
                ev.push(E::Firm(*id));
                ev.push(E::Owners(*id));
            }
            C::SetSite {
                settlement,
                labour,
                jobs,
            } => {
                let polity = self.sites.get(settlement).map_or(0, |x| x.polity);
                self.sites.insert(
                    *settlement,
                    Site {
                        labour: *labour,
                        jobs: *jobs,
                        polity,
                    },
                );
                ev.push(E::Site(*settlement));
            }
            C::SetSiteOf {
                settlement,
                polity,
                labour,
                jobs,
            } => {
                self.sites.insert(
                    *settlement,
                    Site {
                        labour: *labour,
                        jobs: *jobs,
                        polity: *polity,
                    },
                );
                ev.push(E::Site(*settlement));
            }
            C::SetPrice {
                polity,
                commodity,
                price,
            } => {
                if *price == 0 {
                    self.prices.remove(&(*polity, *commodity));
                } else {
                    self.prices.insert((*polity, *commodity), *price);
                }
                ev.push(E::Price(*commodity));
            }
            C::BuildFacility {
                firm,
                settlement,
                recipe,
                machines,
            } => {
                let cost = self.machine_price(*recipe, *machines).expect("validated");
                let id = self.next_facility;
                self.next_facility += 1;
                let room = MAX_PEOPLE.saturating_sub(self.hired_of(*firm, 0));
                let hired = self.recipes[recipe].jobs(*machines).min(room);
                self.facilities.insert(
                    id,
                    Facility {
                        id,
                        firm: *firm,
                        settlement: *settlement,
                        recipe: *recipe,
                        machines: *machines,
                        hired,
                        workers: 0,
                        built: self.period,
                        batches: 0,
                        capacity: 0,
                        limit: None,
                    },
                );
                self.book(
                    *firm,
                    BookingKind::Investment,
                    Party::MARKET,
                    0,
                    u64::from(*machines),
                    -cost,
                );
                ev.push(E::Facility(id));
                ev.push(E::Firm(*firm));
            }
            C::Invest { facility, machines } => {
                let x = self.facilities[facility].clone();
                let cost = self.machine_price(x.recipe, *machines).expect("validated");
                let r = &self.recipes[&x.recipe];
                let room = MAX_PEOPLE.saturating_sub(self.hired_of(x.firm, 0));
                let added = (r.jobs(x.machines + machines) - r.jobs(x.machines)).min(room);
                let f = self.facilities.get_mut(facility).expect("facility");
                f.machines += machines;
                f.hired += added;
                self.book(
                    x.firm,
                    BookingKind::Investment,
                    Party::MARKET,
                    0,
                    u64::from(*machines),
                    -cost,
                );
                ev.push(E::Facility(*facility));
                ev.push(E::Firm(x.firm));
            }
            C::CloseFacility(id) => {
                let x = self.facilities.remove(id).expect("validated");
                let value = self.liquidation_value(&x);
                self.book(
                    x.firm,
                    BookingKind::Liquidation,
                    Party::MARKET,
                    0,
                    u64::from(x.machines),
                    value,
                );
                ev.push(E::Closed(*id));
                ev.push(E::Firm(x.firm));
            }
            C::Hire { facility, workers } => {
                let f = self.facilities.get_mut(facility).expect("facility");
                f.hired = *workers;
                f.workers = f.workers.min(*workers);
                ev.push(E::Facility(*facility));
            }
            C::SetWage { firm, wage } => {
                self.firms.get_mut(firm).expect("firm").wage = *wage;
                ev.push(E::Firm(*firm));
            }
            C::Borrow {
                firm,
                creditor,
                amount,
                rate_bp,
            } => {
                let id = self.next_loan;
                self.next_loan += 1;
                self.loans.insert(
                    id,
                    Loan {
                        id,
                        firm: *firm,
                        creditor: *creditor,
                        principal: *amount,
                        rate_bp: *rate_bp,
                    },
                );
                self.book(*firm, BookingKind::Loan, *creditor, 0, 0, *amount);
                ev.push(E::Loan(id));
                ev.push(E::Firm(*firm));
            }
            C::Repay { loan, amount } => {
                let l = self.loans.get_mut(loan).expect("loan");
                l.principal -= amount;
                let (firm, creditor) = (l.firm, l.creditor);
                if l.principal == 0 {
                    self.loans.remove(loan);
                }
                self.book(firm, BookingKind::Repayment, creditor, 0, 0, -amount);
                ev.push(E::Loan(*loan));
                ev.push(E::Firm(firm));
            }
            C::TransferShares {
                firm,
                from,
                to,
                share_bp,
                price,
            } => {
                self.change_owner(*firm, *from, *to, *share_bp, *price);
                ev.push(E::Owners(*firm));
            }
            C::Privatise { firm, buyer, price } => {
                let sellers: Vec<Ownership> = self.firms[firm]
                    .owners
                    .iter()
                    .filter(|o| o.owner.kind == PartyKind::Polity)
                    .copied()
                    .collect();
                let weights: Vec<u128> = sellers.iter().map(|o| u128::from(o.share_bp)).collect();
                let prices = split(*price as u128, &weights);
                for (o, p) in sellers.iter().zip(prices) {
                    self.change_owner(*firm, o.owner, *buyer, o.share_bp, p as Money);
                }
                ev.push(E::Owners(*firm));
            }
            C::Nationalise {
                firm,
                polity,
                price,
            } => {
                let sellers: Vec<Ownership> = self.firms[firm]
                    .owners
                    .iter()
                    .filter(|o| o.owner.kind != PartyKind::Polity)
                    .copied()
                    .collect();
                let weights: Vec<u128> = sellers.iter().map(|o| u128::from(o.share_bp)).collect();
                let prices = split(*price as u128, &weights);
                for (o, p) in sellers.iter().zip(prices) {
                    self.change_owner(
                        *firm,
                        o.owner,
                        Party::polity(*polity),
                        o.share_bp,
                        p as Money,
                    );
                }
                ev.push(E::Owners(*firm));
            }
            C::Liquidate(firm) => {
                let lost = self.insolve(*firm, 0, &BTreeMap::new());
                ev.push(E::Insolvent(*firm, lost));
                ev.push(E::Firm(*firm));
            }
            C::AdvanceMonth => self.advance(&mut ev),
            C::SetMode { mode, reason } => {
                self.mode = *mode;
                self.mode_log.push(reason.clone());
                ev.push(E::Mode(*mode));
            }
            C::SetStart(p) => self.period = *p,
        }
        ev
    }

    fn liquidation_value(&self, x: &Facility) -> Money {
        let cost = self
            .recipes
            .get(&x.recipe)
            .map_or(0, |r| i128::from(r.machine_cost) * i128::from(x.machines));
        (cost * i128::from(LIQUIDATION_BP) / 10_000) as Money
    }

    /// Winds up a firm: sells stock and machines, pays claims (workers' wage
    /// arrears, then loans with unpaid interest, pro rata), pays the rest to
    /// the owners and books every unpaid claim as a write-off. Returns the
    /// claims written off.
    fn insolve(
        &mut self,
        firm: FirmId,
        arrears: Money,
        unpaid_interest: &BTreeMap<LoanId, Money>,
    ) -> Money {
        // 1. liquidate the stock
        let stock: Vec<(CommodityRef, u64)> =
            std::mem::take(&mut self.firms.get_mut(&firm).expect("firm").stock)
                .into_iter()
                .collect();
        for (c, units) in stock {
            let room = ESTATE_LIMIT - self.firms[&firm].cash;
            let value = self.price(self.firms[&firm].polity, c).map_or(0, |p| {
                (i128::from(p) * i128::from(units)).min(i128::from(room)) as Money
            });
            self.book(
                firm,
                BookingKind::Liquidation,
                Party::MARKET,
                c,
                units,
                value,
            );
        }
        // 2. liquidate the facilities
        let ids: Vec<FacilityId> = self
            .facilities
            .values()
            .filter(|x| x.firm == firm)
            .map(|x| x.id)
            .collect();
        for id in ids {
            let x = self.facilities.remove(&id).expect("facility");
            let room = ESTATE_LIMIT - self.firms[&firm].cash;
            let value = self.liquidation_value(&x).min(room);
            self.book(
                firm,
                BookingKind::Liquidation,
                Party::MARKET,
                0,
                u64::from(x.machines),
                value,
            );
        }
        let mut lost: i128 = 0;
        // 3. wage arrears first
        if arrears > 0 {
            let paid = arrears.min(self.firms[&firm].cash);
            if paid > 0 {
                self.book(firm, BookingKind::Settlement, Party::WORKERS, 0, 0, -paid);
            }
            if arrears > paid {
                self.book(
                    firm,
                    BookingKind::WriteOff,
                    Party::WORKERS,
                    0,
                    0,
                    arrears - paid,
                );
                lost += i128::from(arrears - paid);
            }
        }
        // 4. loans pro rata
        let loans: Vec<Loan> = self
            .loans
            .values()
            .filter(|l| l.firm == firm)
            .cloned()
            .collect();
        let claims: Vec<u128> = loans
            .iter()
            .map(|l| {
                (i128::from(l.principal)
                    + i128::from(unpaid_interest.get(&l.id).copied().unwrap_or(0)))
                    as u128
            })
            .collect();
        let total: u128 = claims.iter().sum();
        let cash = self.firms[&firm].cash as u128;
        let pays = if cash >= total {
            claims.clone()
        } else {
            split(cash, &claims)
        };
        for ((l, claim), pay) in loans.iter().zip(&claims).zip(pays) {
            self.loans.remove(&l.id);
            if pay > 0 {
                self.book(
                    firm,
                    BookingKind::Settlement,
                    l.creditor,
                    0,
                    0,
                    -(pay as Money),
                );
            }
            if *claim > pay {
                let w = (*claim - pay) as Money;
                self.book(firm, BookingKind::WriteOff, l.creditor, 0, 0, w);
                lost += i128::from(w);
            }
        }
        // 5. the rest to the owners, shares extinguished
        let owners = self.firms[&firm].owners.clone();
        let weights: Vec<u128> = owners.iter().map(|o| u128::from(o.share_bp)).collect();
        let rest = self.firms[&firm].cash as u128;
        for (o, pay) in owners.iter().zip(split(rest, &weights)) {
            if pay > 0 {
                self.book(firm, BookingKind::Payout, o.owner, 0, 0, -(pay as Money));
            }
            self.change_owner(firm, o.owner, Party::MARKET, o.share_bp, pay as Money);
        }
        let f = self.firms.get_mut(&firm).expect("firm");
        f.status = FirmStatus::Insolvent;
        f.wage = 0;
        lost.min(i128::from(Money::MAX)) as Money
    }

    /// Batches a facility can run with `cash`, and the binding limit.
    fn plan(
        &self,
        x: &Facility,
        polity: PolityRef,
        stock: &BTreeMap<CommodityRef, u64>,
        cash: Money,
    ) -> (u64, Limit) {
        let r = &self.recipes[&x.recipe];
        let mut capacity = u64::from(x.machines) * r.batches_per_machine;
        for (c, n) in &r.outputs {
            let held = stock.get(c).copied().unwrap_or(0);
            capacity = capacity.min(MAX_UNITS.saturating_sub(held) / n);
        }
        let labour = x.workers / r.workers;
        let mut inputs = u64::MAX;
        for (c, n) in &r.inputs {
            if self.price(polity, *c).is_none() {
                inputs = inputs.min(stock.get(c).copied().unwrap_or(0) / n);
            }
        }
        let upper = capacity.min(labour).min(inputs);
        let cost = |b: u64| -> i128 {
            r.inputs
                .iter()
                .map(|(c, n)| {
                    let need = u128::from(b) * u128::from(*n);
                    let held = u128::from(stock.get(c).copied().unwrap_or(0));
                    let buy = need.saturating_sub(held);
                    i128::from(self.price(polity, *c).unwrap_or(0)) * buy as i128
                })
                .sum()
        };
        let mut funds = upper;
        if cost(upper) > i128::from(cash) {
            let (mut lo, mut hi) = (0u64, upper);
            while lo < hi {
                let mid = lo + (hi - lo).div_ceil(2);
                if cost(mid) <= i128::from(cash) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            funds = lo;
        }
        let batches = funds;
        let limit = if batches == capacity {
            Limit::Capacity
        } else if batches == labour {
            Limit::Labour
        } else if batches == inputs {
            Limit::Inputs
        } else {
            Limit::Funds
        };
        (batches, limit)
    }

    fn advance(&mut self, ev: &mut Vec<FirmEvent>) {
        // 1. workers per settlement, facilities in id order
        let mut left: BTreeMap<SettlementRef, u64> = BTreeMap::new();
        let ids: Vec<FacilityId> = self.facilities.keys().copied().collect();
        for id in &ids {
            let x = &self.facilities[id];
            let polity = self.firms.get(&x.firm).map_or(0, |f| f.polity);
            let site = self.sites.get(&x.settlement).copied().unwrap_or_default();
            let free = left.entry(x.settlement).or_insert_with(|| site.workforce());
            let epoch_locked =
                self.mode == Mode::Realism && self.period.0 < self.recipes[&x.recipe].from_year;
            // #194: no workers from a settlement of another polity.
            // #221: epoch-locked facilities leave the workforce available.
            let n = if site.open_to(polity) && !epoch_locked {
                x.hired.min(*free)
            } else {
                0
            };
            *free -= n;
            self.facilities.get_mut(id).expect("facility").workers = n;
        }
        let firms: Vec<FirmId> = self
            .firms
            .values()
            .filter(|f| f.status == FirmStatus::Active)
            .map(|f| f.id)
            .collect();
        for firm in firms {
            let polity = self.firms[&firm].polity;
            let mut st = Statement::default();
            // 2. production
            let own: Vec<FacilityId> = ids
                .iter()
                .copied()
                .filter(|i| self.facilities.get(i).is_some_and(|x| x.firm == firm))
                .collect();
            for id in own {
                let x = self.facilities[&id].clone();
                let r = &self.recipes[&x.recipe];
                let capacity = u64::from(x.machines) * r.batches_per_machine;
                if self.mode == Mode::Realism && self.period.0 < r.from_year {
                    let facility = self.facilities.get_mut(&id).expect("facility");
                    facility.capacity = capacity;
                    facility.batches = 0;
                    facility.limit = Some(Limit::Epoch);
                    continue;
                }
                let (batches, limit) = {
                    let f = &self.firms[&firm];
                    self.plan(&x, f.polity, &f.stock, f.cash)
                };
                let r = r.clone();
                for (c, n) in &r.inputs {
                    let need = batches * n;
                    let held = self.firms[&firm].stock.get(c).copied().unwrap_or(0);
                    let buy = need.saturating_sub(held);
                    if buy > 0 {
                        let cost = self.price(polity, *c).unwrap_or(0) * buy as Money;
                        self.book(firm, BookingKind::Purchase, Party::MARKET, *c, buy, -cost);
                        st.inputs += cost;
                    }
                    let stock = &mut self.firms.get_mut(&firm).expect("firm").stock;
                    let rest = held + buy - need;
                    if rest == 0 {
                        stock.remove(c);
                    } else {
                        stock.insert(*c, rest);
                    }
                }
                let stock = &mut self.firms.get_mut(&firm).expect("firm").stock;
                for (c, n) in &r.outputs {
                    if batches > 0 {
                        *stock.entry(*c).or_insert(0) += batches * n;
                    }
                }
                let f = self.facilities.get_mut(&id).expect("facility");
                f.capacity = capacity;
                f.batches = batches;
                f.limit = Some(limit);
                ev.push(FirmEvent::Produced(id, batches, limit));
            }
            // 3. sales of output commodities with a price
            let inputs: BTreeSet<CommodityRef> = self
                .facilities
                .values()
                .filter(|x| x.firm == firm)
                .map(|x| &self.recipes[&x.recipe])
                .filter(|r| self.mode != Mode::Realism || self.period.0 >= r.from_year)
                .flat_map(|r| r.inputs.iter().map(|(c, _)| *c))
                .collect();
            let goods: Vec<CommodityRef> = self.firms[&firm]
                .stock
                .keys()
                .copied()
                .filter(|c| !inputs.contains(c))
                .collect();
            for c in goods {
                let (Some(p), Some(units)) = (
                    self.price(polity, c),
                    self.firms[&firm].stock.get(&c).copied(),
                ) else {
                    continue;
                };
                let room = (MAX_MONEY - self.firms[&firm].cash).max(0) / p;
                let sold = units.min(room as u64);
                if sold == 0 {
                    continue;
                }
                let value = p * sold as Money;
                let stock = &mut self.firms.get_mut(&firm).expect("firm").stock;
                if sold == units {
                    stock.remove(&c);
                } else {
                    stock.insert(c, units - sold);
                }
                self.book(firm, BookingKind::Sale, Party::MARKET, c, sold, value);
                st.revenue += value;
            }
            // 4. wages, then interest
            let workers: u64 = self
                .facilities
                .values()
                .filter(|x| x.firm == firm)
                .map(|x| x.workers)
                .sum();
            // ≤ MAX_PEOPLE × MAX_PRICE: no rounding or limit needed.
            let due = self.firms[&firm].wage * workers as Money;
            let paid = due.min(self.firms[&firm].cash);
            if paid > 0 {
                self.book(firm, BookingKind::Wages, Party::WORKERS, 0, workers, -paid);
            }
            st.wages = paid;
            let arrears = due - paid;
            let mut unpaid = BTreeMap::new();
            let loans: Vec<Loan> = self
                .loans
                .values()
                .filter(|l| l.firm == firm)
                .cloned()
                .collect();
            // Interest is paid in full or not at all, so that no creditor is
            // preferred before an insolvency (the claims are then pro rata).
            let interest: i128 = loans.iter().map(|l| i128::from(l.monthly_interest())).sum();
            let solvent = arrears == 0 && interest <= i128::from(self.firms[&firm].cash);
            for l in loans {
                let due = l.monthly_interest();
                if due == 0 {
                    continue;
                }
                if solvent {
                    self.book(firm, BookingKind::Interest, l.creditor, 0, 0, -due);
                    st.interest += due;
                } else {
                    unpaid.insert(l.id, due);
                }
            }
            st.profit = st.revenue - st.inputs - st.wages - st.interest;
            self.statements.insert(firm, st);
            // 5. insolvency
            if arrears > 0 || !unpaid.is_empty() {
                let lost = self.insolve(firm, arrears, &unpaid);
                ev.push(FirmEvent::Insolvent(firm, lost));
            }
            ev.push(FirmEvent::Firm(firm));
        }
        self.period = next_period(self.period);
        ev.push(FirmEvent::Month(self.period));
    }

    /// Balance sheet of a firm at market prices.
    pub fn balance(&self, firm: FirmId) -> BalanceSheet {
        let Some(f) = self.firms.get(&firm) else {
            return BalanceSheet::default();
        };
        let inventory: i128 = f
            .stock
            .iter()
            .map(|(c, n)| i128::from(self.price(f.polity, *c).unwrap_or(0)) * i128::from(*n))
            .sum();
        let machines: i128 = self
            .facilities
            .values()
            .filter(|x| x.firm == firm)
            .map(|x| {
                i128::from(self.recipes.get(&x.recipe).map_or(0, |r| r.machine_cost))
                    * i128::from(x.machines)
            })
            .sum();
        let debt: i128 = self
            .loans
            .values()
            .filter(|l| l.firm == firm)
            .map(|l| i128::from(l.principal))
            .sum();
        let assets = i128::from(f.cash) + inventory + machines;
        BalanceSheet {
            cash: i128::from(f.cash),
            inventory,
            machines,
            assets,
            debt,
            equity: assets - debt,
        }
    }

    /// View of a firm.
    pub fn view(&self, id: FirmId) -> Option<FirmView> {
        let f = self.firms.get(&id)?;
        Some(FirmView {
            firm: f.clone(),
            kind: kind_of(&f.owners),
            facilities: self
                .facilities
                .values()
                .filter(|x| x.firm == id)
                .map(|x| {
                    let r = self.recipes.get(&x.recipe);
                    FacilityView {
                        facility: x.clone(),
                        jobs: r.map_or(0, |r| r.jobs(x.machines)),
                        capacity: r.map_or(0, |r| u64::from(x.machines) * r.batches_per_machine),
                    }
                })
                .collect(),
            loans: self
                .loans
                .values()
                .filter(|l| l.firm == id)
                .cloned()
                .collect(),
            balance: self.balance(id),
            statement: self.statements.get(&id).copied().unwrap_or_default(),
            ownership: self
                .ownership_log
                .iter()
                .filter(|c| c.firm == id)
                .cloned()
                .collect(),
        })
    }

    /// Build palette of a firm in recipe id order.
    pub fn palette(&self, firm: FirmId) -> Vec<PaletteEntry> {
        if !self.firms.contains_key(&firm) {
            return Vec::new();
        }
        self.recipes
            .keys()
            .map(|r| PaletteEntry {
                recipe: *r,
                availability: self.availability(firm, *r),
            })
            .collect()
    }

    /// Consistency report; empty if every invariant holds.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        let mut cash: BTreeMap<FirmId, i128> = BTreeMap::new();
        for b in &self.ledger {
            if !self.firms.contains_key(&b.firm) {
                e.push(format!("booking of unknown firm {}", b.firm));
            }
            if b.kind != BookingKind::WriteOff {
                *cash.entry(b.firm).or_default() += i128::from(b.amount);
            } else if b.amount <= 0 {
                e.push(format!("firm {}: write-off not positive", b.firm));
            }
        }
        for (id, f) in &self.firms {
            if *id != f.id || *id == 0 || f.polity == 0 || f.polity == MISSING_SETTLEMENT_POLITY {
                e.push(format!("firm {id}: id or polity invalid"));
            }
            if !(0..=MAX_MONEY).contains(&f.cash) {
                e.push(format!("firm {id}: cash out of range"));
            }
            if i128::from(f.cash) != cash.get(id).copied().unwrap_or(0) {
                e.push(format!("firm {id}: cash does not match the ledger"));
            }
            if f.stock.values().any(|n| *n == 0 || *n > MAX_UNITS) {
                e.push(format!("firm {id}: stock out of range"));
            }
            let shares: u32 = f.owners.iter().map(|o| u32::from(o.share_bp)).sum();
            let active = f.status == FirmStatus::Active;
            if active && shares != u32::from(FULL_SHARE) || !active && !f.owners.is_empty() {
                e.push(format!("firm {id}: shares do not sum to 10 000"));
            }
            if f.owners
                .iter()
                .any(|o| o.share_bp == 0 || !o.owner.can_own())
                || f.owners.windows(2).any(|w| w[0].owner >= w[1].owner)
            {
                e.push(format!("firm {id}: owners invalid"));
            }
            if !active && (f.cash != 0 || !f.stock.is_empty()) {
                e.push(format!("firm {id}: insolvent firm holds assets"));
            }
        }
        for ((p, c), price) in &self.prices {
            if *p == 0 || *c == 0 || !(1..=MAX_PRICE).contains(price) {
                e.push(format!("price {p}/{c}: out of range"));
            }
        }
        if self.next_facility == 0 || self.next_loan == 0 {
            e.push("id counters must start at 1".into());
        }
        for (id, r) in &self.recipes {
            let goods_ok = |g: &[(CommodityRef, u64)]| {
                g.len() <= MAX_GOODS
                    && g.iter()
                        .all(|(c, n)| *c > 0 && (1..=MAX_PER_BATCH).contains(n))
            };
            if *id != r.id
                || *id == 0
                || r.outputs.is_empty()
                || !goods_ok(&r.inputs)
                || !goods_ok(&r.outputs)
                || !(1..=MAX_PER_BATCH).contains(&r.workers)
                || !(1..=MAX_PER_BATCH).contains(&r.batches_per_machine)
                || !(0..=MAX_PRICE).contains(&r.machine_cost)
            {
                e.push(format!("recipe {id}: invalid"));
            }
        }
        for (id, x) in &self.facilities {
            if *id != x.id || *id == 0 || *id >= self.next_facility {
                e.push(format!("facility {id}: id mismatch"));
            }
            if !self
                .firms
                .get(&x.firm)
                .is_some_and(|f| f.status == FirmStatus::Active)
            {
                e.push(format!("facility {id}: firm unknown or insolvent"));
            }
            match self.recipes.get(&x.recipe) {
                Some(r) => {
                    if x.hired > r.jobs(x.machines) || x.workers > x.hired {
                        e.push(format!("facility {id}: workforce out of range"));
                    }
                }
                None => e.push(format!("facility {id}: unknown recipe")),
            }
            if x.machines == 0 || x.machines > MAX_MACHINES {
                e.push(format!("facility {id}: machines out of range"));
            }
            // #200: a month never produces more than its machine capacity.
            if x.batches > x.capacity {
                e.push(format!("facility {id}: batches above the month's capacity"));
            }
        }
        let mut per_firm: BTreeMap<FirmId, usize> = BTreeMap::new();
        for l in self.loans.values() {
            *per_firm.entry(l.firm).or_default() += 1;
        }
        for (id, l) in &self.loans {
            if *id != l.id || *id == 0 || *id >= self.next_loan || l.principal <= 0 {
                e.push(format!("loan {id}: id or principal invalid"));
            }
            // #195: the same bounds as Borrow.
            if l.principal > MAX_MONEY || l.rate_bp > MAX_RATE_BP || !l.creditor.can_lend() {
                e.push(format!(
                    "loan {id}: principal, rate or creditor out of range"
                ));
            }
            // #206: loans counted once per firm, not per loan.
            if per_firm[&l.firm] > MAX_LOANS {
                e.push(format!("loan {id}: firm has more than {MAX_LOANS} loans"));
            }
            if !self
                .firms
                .get(&l.firm)
                .is_some_and(|f| f.status == FirmStatus::Active)
            {
                e.push(format!("loan {id}: firm unknown or insolvent"));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &FirmQuery) -> FirmAnswer {
        match q {
            FirmQuery::Firm(f) => FirmAnswer::Firms(self.view(*f).into_iter().collect()),
            FirmQuery::Polity(p) => FirmAnswer::Firms(
                self.firms
                    .values()
                    .filter(|f| f.polity == *p)
                    .filter_map(|f| self.view(f.id))
                    .collect(),
            ),
            FirmQuery::Palette(f) => FirmAnswer::Palette(self.palette(*f)),
            FirmQuery::Ledger(f) => FirmAnswer::Ledger(
                self.ledger
                    .iter()
                    .filter(|b| b.firm == *f)
                    .cloned()
                    .collect(),
            ),
            FirmQuery::Check => FirmAnswer::Check(self.check()),
        }
    }
}

/// Commodity ids of the seed fixture (match the `kod-market` seed fixture).
pub mod fixture_goods {
    use super::CommodityRef;
    /// Grain.
    pub const GRAIN: CommodityRef = 1;
    /// Coal.
    pub const COAL: CommodityRef = 2;
    /// Steel.
    pub const STEEL: CommodityRef = 3;
    /// Wood.
    pub const WOOD: CommodityRef = 5;
}

/// Seed recipes (game test data, not historical figures): coal mine, sawmill,
/// estate (grain) and steelworks (from 1760).
pub fn seed_recipes() -> Vec<Recipe> {
    use fixture_goods::{COAL, GRAIN, STEEL, WOOD};
    let r =
        |id, name: &str, inputs, outputs, workers, batches_per_machine, machine_cost, from_year| {
            Recipe {
                id,
                name: String::from(name),
                inputs,
                outputs,
                workers,
                batches_per_machine,
                machine_cost,
                from_year,
            }
        };
    vec![
        r(
            1,
            "Kohlezeche",
            vec![],
            vec![(COAL, 10)],
            50,
            10,
            2_000,
            -3000,
        ),
        r(2, "Sägewerk", vec![], vec![(WOOD, 20)], 20, 10, 500, -3000),
        r(3, "Gutshof", vec![], vec![(GRAIN, 10)], 30, 5, 300, -5000),
        r(
            4,
            "Stahlwerk",
            vec![(COAL, 30), (WOOD, 10)],
            vec![(STEEL, 10)],
            40,
            5,
            5_000,
            1760,
        ),
    ]
}

/// Seed fixture (game test data): the recipes, prices of the market fixture,
/// sites for the settlement fixture, a state coal mine, a private steelworks
/// with a bank loan, a sawmill cooperative and a private estate in polity 2;
/// one privatised share and three months of production.
pub fn seed_fixture() -> FirmState {
    use FirmCommand as C;
    use fixture_goods::{COAL, GRAIN, STEEL, WOOD};
    let mut s = FirmState::new();
    let run = |s: &mut FirmState, c: C| {
        s.execute(&c).expect("seed command");
    };
    for r in seed_recipes() {
        run(&mut s, C::AddRecipe(r));
    }
    for polity in [1, 2] {
        for (commodity, price) in [(GRAIN, 48), (COAL, 32), (STEEL, 216), (WOOD, 20)] {
            run(
                &mut s,
                C::SetPrice {
                    polity,
                    commodity,
                    price,
                },
            );
        }
    }
    for (settlement, labour, jobs) in [(1, 12_000, 3_000), (2, 600, 300), (3, 400, 200)] {
        run(
            &mut s,
            C::SetSite {
                settlement,
                labour,
                jobs,
            },
        );
    }
    let firms = [
        (
            1,
            "Staatliche Kohlezeche",
            1,
            vec![(Party::polity(1), 50_000)],
        ),
        (
            2,
            "Stahlwerk Hauptstadt AG",
            1,
            vec![(Party::person(1), 60_000), (Party::person(2), 40_000)],
        ),
        (
            3,
            "Holzgenossenschaft Flussdorf",
            1,
            vec![(Party::WORKERS, 5_000)],
        ),
        (4, "Gut Bergtal", 2, vec![(Party::person(3), 4_000)]),
    ];
    for (id, name, polity, owners) in firms {
        run(
            &mut s,
            C::Found {
                id,
                name: name.into(),
                polity,
                owners,
                wage: 4,
            },
        );
    }
    for (firm, settlement, recipe, machines) in
        [(1, 1, 1, 4), (2, 1, 4, 2), (3, 2, 2, 2), (4, 3, 3, 3)]
    {
        run(
            &mut s,
            C::BuildFacility {
                firm,
                settlement,
                recipe,
                machines,
            },
        );
    }
    run(
        &mut s,
        C::Borrow {
            firm: 2,
            creditor: Party::bank(1),
            amount: 50_000,
            rate_bp: 600,
        },
    );
    for _ in 0..3 {
        run(&mut s, C::AdvanceMonth);
    }
    run(
        &mut s,
        C::TransferShares {
            firm: 1,
            from: Party::polity(1),
            to: Party::person(4),
            share_bp: 2_500,
            price: 15_000,
        },
    );
    s
}

/// F-17 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct FirmDomain;

impl Domain for FirmDomain {
    const SCHEMA_ID: &'static str = "kod.firm";
    /// 2: sites carry their polity (#194); schema 1 migrates with owner 0.
    /// 3: facilities keep the capacity of the last month (#200); older
    /// schemas migrate with the current machine capacity.
    /// 4: marks the Epoch limit tag already written by v0.16.1 and v0.16.2.
    const SCHEMA_VERSION: u32 = 4;
    type State = FirmState;
    type Command = FirmCommand;
    type Event = FirmEvent;
    type Query = FirmQuery;
    type Answer = FirmAnswer;

    fn validate(state: &FirmState, _actor: ActorId, c: &FirmCommand) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut FirmState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &FirmCommand,
        events: &mut Vec<FirmEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &FirmState, q: &FirmQuery) -> FirmAnswer {
        state.answer(q)
    }
    fn migrate(from_version: u32, payload: &[u8]) -> Result<FirmState, DecodeError> {
        if from_version == 3 {
            // Same layout as schema 4, including existing saves with Epoch.
            return FirmState::from_canonical_bytes(payload);
        }
        if from_version != 1 && from_version != 2 {
            return Err(DecodeError::Invalid("no migration path for schema version"));
        }
        let mut dec = Decoder::new(payload);
        let period = dec.get()?;
        let mode = dec.get()?;
        let recipes: BTreeMap<RecipeId, Recipe> = dec.get()?;
        let firms = dec.get()?;
        let old: BTreeMap<FacilityId, FacilityV2> = dec.get()?;
        let loans = dec.get()?;
        let sites: BTreeMap<SettlementRef, Site> = if from_version == 1 {
            let v1: BTreeMap<SettlementRef, SiteV1> = dec.get()?;
            v1.into_iter()
                .map(|(k, v)| {
                    let site = Site {
                        labour: v.labour,
                        jobs: v.jobs,
                        polity: 0,
                    };
                    (k, site)
                })
                .collect()
        } else {
            dec.get()?
        };
        let facilities = old
            .into_iter()
            .map(|(k, v)| {
                // Facilities without a month yet have no month capacity.
                let capacity = match v.limit {
                    None => 0,
                    Some(_) => recipes
                        .get(&v.recipe)
                        .map_or(0, |r| u64::from(v.machines) * r.batches_per_machine),
                };
                let x = Facility {
                    id: v.id,
                    firm: v.firm,
                    settlement: v.settlement,
                    recipe: v.recipe,
                    machines: v.machines,
                    hired: v.hired,
                    workers: v.workers,
                    built: v.built,
                    batches: v.batches,
                    capacity,
                    limit: v.limit,
                };
                (k, x)
            })
            .collect();
        let state = FirmState {
            period,
            mode,
            recipes,
            firms,
            facilities,
            loans,
            sites,
            prices: dec.get()?,
            ledger: dec.get()?,
            ownership_log: dec.get()?,
            statements: dec.get()?,
            next_facility: dec.get()?,
            next_loan: dec.get()?,
            mode_log: dec.get()?,
        };
        dec.finish()?;
        Ok(state)
    }
}

// --- canonical encoding --------------------------------------------------------------

fn bad_tag(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

struct_codec!(Party { kind, id });
struct_codec!(Recipe {
    id,
    name,
    inputs,
    outputs,
    workers,
    batches_per_machine,
    machine_cost,
    from_year
});
struct_codec!(Ownership { owner, share_bp });
struct_codec!(Firm {
    id,
    name,
    polity,
    founded,
    status,
    cash,
    stock,
    owners,
    wage
});
struct_codec!(Facility {
    id,
    firm,
    settlement,
    recipe,
    machines,
    hired,
    workers,
    built,
    batches,
    capacity,
    limit
});

/// Facility of schemas 1 and 2 (without the capacity of the last month).
struct FacilityV2 {
    id: FacilityId,
    firm: FirmId,
    settlement: SettlementRef,
    recipe: RecipeId,
    machines: u32,
    hired: u64,
    workers: u64,
    built: Period,
    batches: u64,
    limit: Option<Limit>,
}
struct_codec!(FacilityV2 {
    id,
    firm,
    settlement,
    recipe,
    machines,
    hired,
    workers,
    built,
    batches,
    limit
});
struct_codec!(Loan {
    id,
    firm,
    creditor,
    principal,
    rate_bp
});
struct_codec!(Site {
    labour,
    jobs,
    polity
});

/// Site of schema 1 (without owner).
struct SiteV1 {
    labour: u64,
    jobs: u64,
}
struct_codec!(SiteV1 { labour, jobs });
struct_codec!(Booking {
    period,
    firm,
    kind,
    party,
    commodity,
    units,
    amount
});
struct_codec!(OwnershipChange {
    period,
    firm,
    from,
    to,
    share_bp,
    price
});
struct_codec!(Statement {
    revenue,
    inputs,
    wages,
    interest,
    profit
});
struct_codec!(FirmState {
    period,
    mode,
    recipes,
    firms,
    facilities,
    loans,
    sites,
    prices,
    ledger,
    ownership_log,
    statements,
    next_facility,
    next_loan,
    mode_log
});

impl Encode for FirmCommand {
    fn encode(&self, enc: &mut Encoder) {
        use FirmCommand as C;
        match self {
            C::AddRecipe(r) => {
                enc.put(&0u8);
                enc.put(r);
            }
            C::Found {
                id,
                name,
                polity,
                owners,
                wage,
            } => {
                enc.put(&1u8);
                enc.put(id);
                enc.put(name);
                enc.put(polity);
                enc.put(owners);
                enc.put(wage);
            }
            C::SetSite {
                settlement,
                labour,
                jobs,
            } => {
                enc.put(&2u8);
                enc.put(settlement);
                enc.put(labour);
                enc.put(jobs);
            }
            C::SetPrice {
                polity,
                commodity,
                price,
            } => {
                enc.put(&3u8);
                enc.put(polity);
                enc.put(commodity);
                enc.put(price);
            }
            C::BuildFacility {
                firm,
                settlement,
                recipe,
                machines,
            } => {
                enc.put(&4u8);
                enc.put(firm);
                enc.put(settlement);
                enc.put(recipe);
                enc.put(machines);
            }
            C::Invest { facility, machines } => {
                enc.put(&5u8);
                enc.put(facility);
                enc.put(machines);
            }
            C::CloseFacility(x) => {
                enc.put(&6u8);
                enc.put(x);
            }
            C::Hire { facility, workers } => {
                enc.put(&7u8);
                enc.put(facility);
                enc.put(workers);
            }
            C::SetWage { firm, wage } => {
                enc.put(&8u8);
                enc.put(firm);
                enc.put(wage);
            }
            C::Borrow {
                firm,
                creditor,
                amount,
                rate_bp,
            } => {
                enc.put(&9u8);
                enc.put(firm);
                enc.put(creditor);
                enc.put(amount);
                enc.put(rate_bp);
            }
            C::Repay { loan, amount } => {
                enc.put(&10u8);
                enc.put(loan);
                enc.put(amount);
            }
            C::TransferShares {
                firm,
                from,
                to,
                share_bp,
                price,
            } => {
                enc.put(&11u8);
                enc.put(firm);
                enc.put(from);
                enc.put(to);
                enc.put(share_bp);
                enc.put(price);
            }
            C::Privatise { firm, buyer, price } => {
                enc.put(&12u8);
                enc.put(firm);
                enc.put(buyer);
                enc.put(price);
            }
            C::Liquidate(f) => {
                enc.put(&13u8);
                enc.put(f);
            }
            C::AdvanceMonth => enc.put(&14u8),
            C::SetMode { mode, reason } => {
                enc.put(&15u8);
                enc.put(mode);
                enc.put(reason);
            }
            C::SetStart(p) => {
                enc.put(&16u8);
                enc.put(p);
            }
            C::Nationalise {
                firm,
                polity,
                price,
            } => {
                enc.put(&17u8);
                enc.put(firm);
                enc.put(polity);
                enc.put(price);
            }
            C::SetSiteOf {
                settlement,
                polity,
                labour,
                jobs,
            } => {
                enc.put(&18u8);
                enc.put(settlement);
                enc.put(polity);
                enc.put(labour);
                enc.put(jobs);
            }
        }
    }
}

impl Decode for FirmCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use FirmCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::AddRecipe(dec.get()?),
            1 => C::Found {
                id: dec.get()?,
                name: dec.get()?,
                polity: dec.get()?,
                owners: dec.get()?,
                wage: dec.get()?,
            },
            2 => C::SetSite {
                settlement: dec.get()?,
                labour: dec.get()?,
                jobs: dec.get()?,
            },
            3 => C::SetPrice {
                polity: dec.get()?,
                commodity: dec.get()?,
                price: dec.get()?,
            },
            4 => C::BuildFacility {
                firm: dec.get()?,
                settlement: dec.get()?,
                recipe: dec.get()?,
                machines: dec.get()?,
            },
            5 => C::Invest {
                facility: dec.get()?,
                machines: dec.get()?,
            },
            6 => C::CloseFacility(dec.get()?),
            7 => C::Hire {
                facility: dec.get()?,
                workers: dec.get()?,
            },
            8 => C::SetWage {
                firm: dec.get()?,
                wage: dec.get()?,
            },
            9 => C::Borrow {
                firm: dec.get()?,
                creditor: dec.get()?,
                amount: dec.get()?,
                rate_bp: dec.get()?,
            },
            10 => C::Repay {
                loan: dec.get()?,
                amount: dec.get()?,
            },
            11 => C::TransferShares {
                firm: dec.get()?,
                from: dec.get()?,
                to: dec.get()?,
                share_bp: dec.get()?,
                price: dec.get()?,
            },
            12 => C::Privatise {
                firm: dec.get()?,
                buyer: dec.get()?,
                price: dec.get()?,
            },
            13 => C::Liquidate(dec.get()?),
            14 => C::AdvanceMonth,
            15 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
            },
            16 => C::SetStart(dec.get()?),
            17 => C::Nationalise {
                firm: dec.get()?,
                polity: dec.get()?,
                price: dec.get()?,
            },
            18 => C::SetSiteOf {
                settlement: dec.get()?,
                polity: dec.get()?,
                labour: dec.get()?,
                jobs: dec.get()?,
            },
            _ => return Err(bad_tag("FirmCommand", tag)),
        })
    }
}

impl Encode for FirmEvent {
    fn encode(&self, enc: &mut Encoder) {
        use FirmEvent as E;
        match self {
            E::Recipe(x) => {
                enc.put(&0u8);
                enc.put(x);
            }
            E::Firm(x) => {
                enc.put(&1u8);
                enc.put(x);
            }
            E::Facility(x) => {
                enc.put(&2u8);
                enc.put(x);
            }
            E::Closed(x) => {
                enc.put(&3u8);
                enc.put(x);
            }
            E::Loan(x) => {
                enc.put(&4u8);
                enc.put(x);
            }
            E::Owners(x) => {
                enc.put(&5u8);
                enc.put(x);
            }
            E::Site(x) => {
                enc.put(&6u8);
                enc.put(x);
            }
            E::Price(x) => {
                enc.put(&7u8);
                enc.put(x);
            }
            E::Produced(x, b, l) => {
                enc.put(&8u8);
                enc.put(x);
                enc.put(b);
                enc.put(l);
            }
            E::Insolvent(f, m) => {
                enc.put(&9u8);
                enc.put(f);
                enc.put(m);
            }
            E::Month(p) => {
                enc.put(&10u8);
                enc.put(p);
            }
            E::Mode(m) => {
                enc.put(&11u8);
                enc.put(m);
            }
        }
    }
}

impl Decode for FirmEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use FirmEvent as E;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => E::Recipe(dec.get()?),
            1 => E::Firm(dec.get()?),
            2 => E::Facility(dec.get()?),
            3 => E::Closed(dec.get()?),
            4 => E::Loan(dec.get()?),
            5 => E::Owners(dec.get()?),
            6 => E::Site(dec.get()?),
            7 => E::Price(dec.get()?),
            8 => E::Produced(dec.get()?, dec.get()?, dec.get()?),
            9 => E::Insolvent(dec.get()?, dec.get()?),
            10 => E::Month(dec.get()?),
            11 => E::Mode(dec.get()?),
            _ => return Err(bad_tag("FirmEvent", tag)),
        })
    }
}
