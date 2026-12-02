//! F-15 public finance: state budget, taxes and public debt (#25).
//!
//! Every movement of money is a journal entry ([`JournalEntry`]) in double
//! entry: debits equal credits, in one currency per entry. Entries are never
//! changed or deleted; a mistake is cancelled by a reversal (storno) entry.
//! Each polity keeps one treasury per currency ([`Currency`]); currencies are
//! never mixed.
//!
//! Building blocks:
//! - Accounts ([`AccountKind`]): cash, bond debt, arrears, equity, one revenue
//!   account per tax kind, one expense account per spending category, interest.
//! - Tax rules ([`TaxRule`]): progressive marginal brackets per tax kind. The
//!   tax base comes from the host (no economic model yet); collection is
//!   multiplied by the tax enforcement of the administration (F-12).
//! - Budgets ([`Budget`]): planned spending per category, planned revenue and
//!   authorised borrowing for a year. A budget is released only if it is
//!   financed (cash + revenue + borrowing covers spending and debt service).
//! - Bonds ([`Bond`]): principal, annual coupon, maturity. Coupons and principal
//!   are paid on their due dates ([`BudgetCommand::ServiceDebt`]); what the
//!   treasury cannot pay becomes arrears and the bond is in default.
//!   Restructuring replaces a bond by a new one, optionally with a haircut.
//!
//! Rules:
//! - Debits equal credits in every entry.
//! - No unfunded spending: cash never becomes negative; spending needs a
//!   released budget line (realism mode) and cash.
//! - A deficit is always financed: by cash, by bonds within the authorised
//!   borrowing, or (only for debt service) by arrears.
//! - In realism mode tax kinds respect their epoch (game thresholds, not a
//!   claim about any single state). Sandbox mode allows manual bookings and
//!   spending without a budget; every mode change and manual booking is logged.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Amount of money in whole currency units.
pub type Money = i64;

/// Largest single amount (10^15 units).
pub const MAX_AMOUNT: Money = 1_000_000_000_000_000;
/// 100 % in basis points.
pub const FULL_BP: u16 = 10_000;
/// Highest bond coupon (50 % per year).
pub const MAX_COUPON_BP: u16 = 5_000;
/// Highest haircut of a restructuring (90 %).
pub const MAX_HAIRCUT_BP: u16 = 9_000;
/// Most brackets of a tax rule.
pub const MAX_BRACKETS: usize = 8;
/// Longest bond maturity in years.
pub const MAX_MATURITY_YEARS: u8 = 100;
/// Most lines of a manual booking.
pub const MAX_LINES: usize = 16;
/// Longest memo or reason.
pub const MAX_MEMO_BYTES: usize = 120;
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
    /// Rule mode.
    Mode {
        /// Epochs, budgets and borrowing limits apply.
        Realism = 0,
        /// Manual bookings and spending without a budget are allowed (logged).
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Kind of tax; each has its own revenue account and rule.
    TaxKind {
        /// Personal income tax.
        Income = 0,
        /// Corporate profit tax.
        Corporate = 1,
        /// Consumption and excise taxes.
        Consumption = 2,
        /// Customs duties.
        Customs = 3,
        /// Land and property tax.
        Land = 4,
    }
);

impl TaxKind {
    /// First year the tax kind is available in realism mode (game threshold).
    pub fn since(self) -> i32 {
        match self {
            Self::Income => 1799,
            Self::Corporate => 1900,
            Self::Consumption | Self::Customs | Self::Land => *YEAR_RANGE.start(),
        }
    }
}

tagged_enum!(
    /// Spending category; each has its own expense account and budget line.
    Category {
        /// Civil service and ministries (F-12).
        Administration = 0,
        /// Armed forces.
        Military = 1,
        /// Schools and universities.
        Education = 2,
        /// Health care.
        Health = 3,
        /// Roads, rail, ports.
        Infrastructure = 4,
        /// Transfers to households and regions.
        Transfers = 5,
        /// Everything else.
        Other = 6,
    }
);

tagged_enum!(
    /// What created a journal entry.
    EntrySource {
        /// Opening balance of a treasury.
        Opening = 0,
        /// Tax collection.
        Tax = 1,
        /// Spending within a budget.
        Spending = 2,
        /// Bond issue.
        BondIssue = 3,
        /// Coupon payment (paid part and arrears).
        Interest = 4,
        /// Repayment at maturity (paid part and arrears).
        Principal = 5,
        /// Early repayment of a bond.
        Repayment = 6,
        /// Payment of arrears.
        Arrears = 7,
        /// Restructuring of a bond.
        Restructure = 8,
        /// Manual booking (sandbox).
        Manual = 9,
        /// Reversal (storno) of another entry.
        Reversal = 10,
    }
);

tagged_enum!(
    /// State of a bond.
    BondStatus {
        /// Outstanding, all payments made.
        Active = 0,
        /// Fully repaid.
        Repaid = 1,
        /// Payments missed; arrears outstanding.
        Defaulted = 2,
        /// Replaced by a new bond.
        Restructured = 3,
    }
);

tagged_enum!(
    /// State of a budget.
    BudgetStatus {
        /// Editable plan.
        Draft = 0,
        /// Released: spending and borrowing may use it.
        Released = 1,
    }
);

tagged_enum!(
    /// Kind of a log entry.
    LogKind {
        /// The rule mode changed.
        ModeChanged = 0,
        /// A manual booking was made.
        ManualBooking = 1,
    }
);

/// Calendar date (proleptic Gregorian), ordered by year, month and day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FiscalDate {
    /// Year (astronomical numbering).
    pub year: i32,
    /// Month 1..=12.
    pub month: u8,
    /// Day 1..=31 (checked against the month).
    pub day: u8,
}

fn days_in_month(year: i32, month: u8) -> u8 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

impl FiscalDate {
    /// Date from its parts (not validated).
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    /// Whether the date exists.
    pub fn is_valid(self) -> bool {
        YEAR_RANGE.contains(&self.year)
            && (1..=days_in_month(self.year, self.month)).contains(&self.day)
    }

    /// Same month and day `years` later (29 February becomes 28 February).
    pub fn plus_years(self, years: i32) -> Self {
        let year = self.year + years;
        let day = self.day.min(days_in_month(year, self.month));
        Self::new(year, self.month, day)
    }
}

/// ISO-like currency code of three upper-case ASCII letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Currency(pub [u8; 3]);

impl Currency {
    /// Code from text; `None` unless exactly three upper-case ASCII letters.
    pub fn parse(code: &str) -> Option<Self> {
        let b = code.as_bytes();
        (b.len() == 3 && b.iter().all(u8::is_ascii_uppercase)).then(|| Self([b[0], b[1], b[2]]))
    }

    /// The code as text.
    pub fn as_str(&self) -> &str {
        // Valid by construction (parse and decode check the letters).
        std::str::from_utf8(&self.0).unwrap_or("???")
    }

    fn is_valid(&self) -> bool {
        self.0.iter().all(u8::is_ascii_uppercase)
    }
}

/// Ledger account of a treasury (polity and currency are part of the entry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccountKind {
    /// Cash at the treasury (asset).
    Cash,
    /// Outstanding bonds (liability).
    Debt,
    /// Missed debt payments (liability).
    Arrears,
    /// Net worth: opening balances and haircuts (equity).
    Equity,
    /// Tax revenue of one kind.
    Tax(TaxKind),
    /// Spending of one category.
    Expense(Category),
    /// Interest on debt (expense).
    Interest,
}

impl AccountKind {
    /// Whether the account grows with debits (assets and expenses).
    pub fn is_debit_normal(self) -> bool {
        matches!(self, Self::Cash | Self::Expense(_) | Self::Interest)
    }

    /// Whether only the debt module may book on the account.
    fn is_debt_account(self) -> bool {
        matches!(self, Self::Debt | Self::Arrears | Self::Interest)
    }

    /// All accounts in canonical order.
    pub fn all() -> Vec<Self> {
        let mut v = vec![Self::Cash, Self::Debt, Self::Arrears, Self::Equity];
        v.extend(TaxKind::ALL.iter().map(|k| Self::Tax(*k)));
        v.extend(Category::ALL.iter().map(|c| Self::Expense(*c)));
        v.push(Self::Interest);
        v
    }
}

/// One line of an entry: exactly one of debit and credit is positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Account.
    pub account: AccountKind,
    /// Debit amount.
    pub debit: Money,
    /// Credit amount.
    pub credit: Money,
}

impl Line {
    /// Debit line.
    pub const fn debit(account: AccountKind, amount: Money) -> Self {
        Self {
            account,
            debit: amount,
            credit: 0,
        }
    }
    /// Credit line.
    pub const fn credit(account: AccountKind, amount: Money) -> Self {
        Self {
            account,
            debit: 0,
            credit: amount,
        }
    }
    fn is_valid(&self) -> bool {
        let side = |v: Money| (1..=MAX_AMOUNT).contains(&v);
        (side(self.debit) && self.credit == 0) || (self.debit == 0 && side(self.credit))
    }
}

/// Entry identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub u32);

/// Bond identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BondId(pub u32);

/// Immutable journal entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    /// Id (ascending in journal order).
    pub id: EntryId,
    /// Polity.
    pub polity: PolityRef,
    /// Currency of every line.
    pub currency: Currency,
    /// Booking date.
    pub date: FiscalDate,
    /// Origin.
    pub source: EntrySource,
    /// Memo.
    pub memo: String,
    /// Lines; debits equal credits.
    pub lines: Vec<Line>,
    /// Entry this one reverses.
    pub reverses: Option<EntryId>,
    /// Bond this entry belongs to.
    pub bond: Option<BondId>,
}

impl JournalEntry {
    /// Sum of debits and of credits.
    pub fn totals(&self) -> (i128, i128) {
        self.lines.iter().fold((0, 0), |(d, c), l| {
            (d + i128::from(l.debit), c + i128::from(l.credit))
        })
    }

    /// Debit minus credit on one account.
    pub fn net(&self, account: AccountKind) -> i128 {
        self.lines
            .iter()
            .filter(|l| l.account == account)
            .map(|l| i128::from(l.debit) - i128::from(l.credit))
            .sum()
    }
}

/// Marginal tax bracket: `rate_bp` applies to the base from `from` up to the next bracket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bracket {
    /// Lower bound of the bracket.
    pub from: Money,
    /// Marginal rate in basis points.
    pub rate_bp: u16,
}

/// Progressive tax rule of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxRule {
    /// Brackets with ascending bounds; the first starts at 0.
    pub brackets: Vec<Bracket>,
}

impl TaxRule {
    /// Flat rate.
    pub fn flat(rate_bp: u16) -> Self {
        Self {
            brackets: vec![Bracket { from: 0, rate_bp }],
        }
    }

    /// Tax due on a base (marginal rates, rounded down).
    pub fn due(&self, base: Money) -> Money {
        let base = i128::from(base.max(0));
        let mut total: i128 = 0;
        for (i, b) in self.brackets.iter().enumerate() {
            let lo = i128::from(b.from);
            let hi = self
                .brackets
                .get(i + 1)
                .map_or(i128::MAX, |n| i128::from(n.from));
            let part = base.min(hi) - lo;
            if part > 0 {
                total += part * i128::from(b.rate_bp) / i128::from(FULL_BP);
            }
        }
        Money::try_from(total).unwrap_or(MAX_AMOUNT)
    }

    fn is_valid(&self) -> bool {
        !self.brackets.is_empty()
            && self.brackets.len() <= MAX_BRACKETS
            && self.brackets[0].from == 0
            && self.brackets.windows(2).all(|w| w[0].from < w[1].from)
            && self
                .brackets
                .iter()
                .all(|b| b.rate_bp <= FULL_BP && (0..=MAX_AMOUNT).contains(&b.from))
    }
}

/// Budget of a polity, currency and year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    /// Planned spending per category.
    pub spending: BTreeMap<Category, Money>,
    /// Planned revenue.
    pub revenue: Money,
    /// Authorised borrowing (bond issues).
    pub borrowing: Money,
    /// Draft or released.
    pub status: BudgetStatus,
}

impl Budget {
    /// Total planned spending.
    pub fn total_spending(&self) -> Money {
        self.spending.values().sum()
    }
}

/// Bond with annual coupons and repayment at maturity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bond {
    /// Id.
    pub id: BondId,
    /// Issuing polity.
    pub polity: PolityRef,
    /// Currency.
    pub currency: Currency,
    /// Principal at issue.
    pub principal: Money,
    /// Principal still owed (not yet due).
    pub outstanding: Money,
    /// Annual coupon in basis points of the outstanding principal.
    pub coupon_bp: u16,
    /// Issue date.
    pub issued: FiscalDate,
    /// Maturity in years.
    pub years: u8,
    /// Coupons already settled (paid or turned into arrears).
    pub settled: u8,
    /// Missed payments not yet paid.
    pub arrears: Money,
    /// State.
    pub status: BondStatus,
    /// Bond this one replaced in a restructuring.
    pub replaces: Option<BondId>,
}

impl Bond {
    /// Due date of coupon `k` (1-based); the last coupon is the maturity.
    pub fn coupon_date(&self, k: u8) -> FiscalDate {
        self.issued.plus_years(i32::from(k))
    }

    /// Maturity date.
    pub fn maturity(&self) -> FiscalDate {
        self.coupon_date(self.years)
    }

    /// Interest of one coupon on the outstanding principal.
    pub fn coupon(&self) -> Money {
        interest(self.outstanding, self.coupon_bp)
    }

    fn is_open(&self) -> bool {
        matches!(self.status, BondStatus::Active | BondStatus::Defaulted)
    }
}

/// Interest on an amount at a rate in basis points (rounded down).
pub fn interest(amount: Money, rate_bp: u16) -> Money {
    let v = i128::from(amount.max(0)) * i128::from(rate_bp) / i128::from(FULL_BP);
    Money::try_from(v).unwrap_or(MAX_AMOUNT)
}

/// Scheduled payment of a bond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Payment {
    /// Due date.
    pub date: FiscalDate,
    /// Bond.
    pub bond: BondId,
    /// Interest due.
    pub interest: Money,
    /// Principal due.
    pub principal: Money,
}

/// Log entry (append only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Kind.
    pub kind: LogKind,
    /// Polity (0 for mode changes).
    pub polity: PolityRef,
    /// Date.
    pub date: FiscalDate,
    /// Reason given.
    pub reason: String,
}

/// Key of a treasury, budget year or collection.
pub type TreasuryKey = (PolityRef, Currency);

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetState {
    /// Rule mode.
    pub mode: Mode,
    /// Open treasuries.
    pub treasuries: BTreeSet<TreasuryKey>,
    /// Tax rules per polity and kind.
    pub rules: BTreeMap<(PolityRef, TaxKind), TaxRule>,
    /// Tax bases per polity, kind and year (from the host).
    pub bases: BTreeMap<((PolityRef, TaxKind), i32), Money>,
    /// Years whose taxes were collected, per treasury.
    pub collected: BTreeSet<(TreasuryKey, i32)>,
    /// Budgets per treasury and year.
    pub budgets: BTreeMap<(TreasuryKey, i32), Budget>,
    /// Bonds by id.
    pub bonds: BTreeMap<BondId, Bond>,
    /// Journal (append only).
    pub journal: Vec<JournalEntry>,
    /// Sandbox log (append only).
    pub log: Vec<LogEntry>,
    /// Next entry id.
    pub next_entry: u32,
    /// Next bond id.
    pub next_bond: u32,
}

impl Default for BudgetState {
    fn default() -> Self {
        Self {
            mode: Mode::Realism,
            treasuries: BTreeSet::new(),
            rules: BTreeMap::new(),
            bases: BTreeMap::new(),
            collected: BTreeSet::new(),
            budgets: BTreeMap::new(),
            bonds: BTreeMap::new(),
            journal: Vec::new(),
            log: Vec::new(),
            next_entry: 1,
            next_bond: 1,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetCommand {
    /// Open a treasury with an opening cash balance (booked against equity).
    OpenTreasury {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Opening cash (may be 0).
        opening: Money,
        /// Date.
        date: FiscalDate,
    },
    /// Set or (with no brackets) remove a tax rule.
    SetTaxRule {
        /// Polity.
        polity: PolityRef,
        /// Tax kind.
        kind: TaxKind,
        /// Brackets; empty removes the rule.
        brackets: Vec<Bracket>,
        /// Date of the decision (epoch check).
        date: FiscalDate,
    },
    /// Set the tax base of a year (host input until an economic model exists).
    SetTaxBase {
        /// Polity.
        polity: PolityRef,
        /// Tax kind.
        kind: TaxKind,
        /// Year.
        year: i32,
        /// Base.
        base: Money,
    },
    /// Collect the taxes of a year once: rule(base) × enforcement.
    CollectTaxes {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Fiscal year.
        year: i32,
        /// Tax enforcement in percent (F-12).
        enforcement: u8,
        /// Booking date (within or after the year).
        date: FiscalDate,
    },
    /// Replace the draft budget of a year.
    PlanBudget {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Year.
        year: i32,
        /// Planned spending per category.
        spending: BTreeMap<Category, Money>,
        /// Planned revenue.
        revenue: Money,
        /// Authorised borrowing.
        borrowing: Money,
    },
    /// Release a draft budget if it is financed.
    ReleaseBudget {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Year.
        year: i32,
    },
    /// Spend from a released budget line (needs cash).
    Spend {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Category.
        category: Category,
        /// Amount.
        amount: Money,
        /// Date (its year selects the budget).
        date: FiscalDate,
        /// Memo.
        memo: String,
    },
    /// Issue a bond within the authorised borrowing of the year.
    IssueBond {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Principal.
        principal: Money,
        /// Annual coupon in basis points.
        coupon_bp: u16,
        /// Maturity in years.
        years: u8,
        /// Issue date.
        date: FiscalDate,
    },
    /// Pay every coupon and principal due up to the date; shortfalls become arrears.
    ServiceDebt {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Date.
        date: FiscalDate,
    },
    /// Repay principal early.
    Repay {
        /// Bond.
        bond: BondId,
        /// Amount (at most the outstanding principal).
        amount: Money,
        /// Date.
        date: FiscalDate,
    },
    /// Pay arrears of a bond.
    PayArrears {
        /// Bond.
        bond: BondId,
        /// Amount (at most the arrears).
        amount: Money,
        /// Date.
        date: FiscalDate,
    },
    /// Replace a bond (principal and arrears) by a new one, with an optional haircut.
    Restructure {
        /// Bond.
        bond: BondId,
        /// New coupon.
        coupon_bp: u16,
        /// New maturity in years.
        years: u8,
        /// Haircut on the claim in basis points.
        haircut_bp: u16,
        /// Date.
        date: FiscalDate,
    },
    /// Sandbox only: manual balanced booking (not on debt accounts; logged).
    Book {
        /// Polity.
        polity: PolityRef,
        /// Currency.
        currency: Currency,
        /// Lines.
        lines: Vec<Line>,
        /// Reason.
        memo: String,
        /// Date.
        date: FiscalDate,
    },
    /// Reverse (storno) a spending or manual entry.
    Reverse {
        /// Entry.
        entry: EntryId,
        /// Reason.
        memo: String,
        /// Date.
        date: FiscalDate,
    },
    /// Switch the rule mode (logged).
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
        /// Date.
        date: FiscalDate,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetEvent {
    /// A journal entry was appended.
    Booked(EntryId),
    /// A treasury was opened.
    TreasuryOpened(PolityRef, Currency),
    /// A tax rule or base changed.
    TaxChanged(PolityRef, TaxKind),
    /// A budget was planned or released.
    Budget(PolityRef, Currency, i32),
    /// A bond was issued, repaid, restructured or changed state.
    Bond(BondId),
    /// A bond went into default.
    Default(BondId),
    /// A log entry was appended (index).
    Logged(u32),
}

/// Fiscal summary of a treasury and year (UI and checks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FiscalSummary {
    /// Tax revenue booked in the year.
    pub revenue: Money,
    /// Spending booked in the year (without interest).
    pub spending: Money,
    /// Interest booked in the year.
    pub interest: Money,
    /// Revenue minus spending and interest.
    pub balance: Money,
    /// Interest and principal scheduled in the year.
    pub debt_service: Money,
    /// Bond proceeds of the year.
    pub borrowed: Money,
    /// Cash now.
    pub cash: Money,
    /// Outstanding bond principal now.
    pub debt: Money,
    /// Arrears now.
    pub arrears: Money,
    /// Whether any bond is in default.
    pub defaulted: bool,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetQuery {
    /// Summary of a treasury and year.
    Summary(PolityRef, Currency, i32),
    /// Future payments of a treasury.
    Schedule(PolityRef, Currency),
    /// Journal of a treasury.
    Journal(PolityRef, Currency),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetAnswer {
    /// Summary.
    Summary(FiscalSummary),
    /// Payments in date order.
    Schedule(Vec<Payment>),
    /// Entries in journal order.
    Journal(Vec<JournalEntry>),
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
    if s.trim().is_empty() || s.len() > MAX_MEMO_BYTES || s.trim().len() != s.len() {
        return Err(invalid(
            "text must be non-empty, without outer spaces and not too long",
        ));
    }
    Ok(())
}

fn check_date(d: FiscalDate) -> Result<(), CommandError> {
    if d.is_valid() {
        Ok(())
    } else {
        Err(invalid("date does not exist"))
    }
}

fn check_amount(v: Money, allow_zero: bool) -> Result<(), CommandError> {
    let lo = if allow_zero { 0 } else { 1 };
    if (lo..=MAX_AMOUNT).contains(&v) {
        Ok(())
    } else {
        Err(invalid("amount out of range"))
    }
}

fn check_year(y: i32) -> Result<(), CommandError> {
    if YEAR_RANGE.contains(&y) {
        Ok(())
    } else {
        Err(invalid("year out of range"))
    }
}

fn clamp_money(v: i128) -> Money {
    Money::try_from(v.clamp(
        -i128::from(MAX_AMOUNT) * 1000,
        i128::from(MAX_AMOUNT) * 1000,
    ))
    .unwrap_or(0)
}

impl BudgetState {
    /// Empty state in realism mode.
    pub fn new() -> Self {
        Self::default()
    }

    /// Balance of an account (debit minus credit; credit-normal accounts are negative).
    pub fn balance(&self, polity: PolityRef, currency: Currency, account: AccountKind) -> Money {
        clamp_money(
            self.entries(polity, currency)
                .map(|e| e.net(account))
                .sum::<i128>(),
        )
    }

    /// Cash of a treasury.
    pub fn cash(&self, polity: PolityRef, currency: Currency) -> Money {
        self.balance(polity, currency, AccountKind::Cash)
    }

    /// Entries of a treasury in journal order.
    pub fn entries(
        &self,
        polity: PolityRef,
        currency: Currency,
    ) -> impl Iterator<Item = &JournalEntry> {
        self.journal
            .iter()
            .filter(move |e| e.polity == polity && e.currency == currency)
    }

    /// Debit minus credit on an account for entries dated in a year.
    pub fn flow(
        &self,
        polity: PolityRef,
        currency: Currency,
        account: AccountKind,
        year: i32,
    ) -> Money {
        clamp_money(
            self.entries(polity, currency)
                .filter(|e| e.date.year == year)
                .map(|e| e.net(account))
                .sum::<i128>(),
        )
    }

    /// Spending still available on a released budget line.
    pub fn available(
        &self,
        polity: PolityRef,
        currency: Currency,
        category: Category,
        year: i32,
    ) -> Money {
        let Some(b) = self.budgets.get(&((polity, currency), year)) else {
            return 0;
        };
        if b.status != BudgetStatus::Released {
            return 0;
        }
        let line = b.spending.get(&category).copied().unwrap_or(0);
        line - self
            .flow(polity, currency, AccountKind::Expense(category), year)
            .max(0)
    }

    /// Bond proceeds booked in a year.
    pub fn borrowed(&self, polity: PolityRef, currency: Currency, year: i32) -> Money {
        clamp_money(
            self.entries(polity, currency)
                .filter(|e| e.date.year == year && e.source == EntrySource::BondIssue)
                .map(|e| -e.net(AccountKind::Debt))
                .sum::<i128>(),
        )
    }

    /// Scheduled payments of open bonds (not yet settled), in date and bond order.
    pub fn schedule(&self, polity: PolityRef, currency: Currency) -> Vec<Payment> {
        let mut v = Vec::new();
        for b in self
            .bonds
            .values()
            .filter(|b| b.polity == polity && b.currency == currency && b.is_open())
        {
            for k in (b.settled + 1)..=b.years {
                v.push(Payment {
                    date: b.coupon_date(k),
                    bond: b.id,
                    interest: b.coupon(),
                    principal: if k == b.years { b.outstanding } else { 0 },
                });
            }
        }
        v.sort_by_key(|p| (p.date, p.bond));
        v
    }

    /// Interest and principal scheduled in a year.
    pub fn debt_service(&self, polity: PolityRef, currency: Currency, year: i32) -> Money {
        self.schedule(polity, currency)
            .iter()
            .filter(|p| p.date.year == year)
            .map(|p| p.interest + p.principal)
            .sum()
    }

    /// Summary of a treasury and year.
    pub fn summary(&self, polity: PolityRef, currency: Currency, year: i32) -> FiscalSummary {
        let revenue: Money = TaxKind::ALL
            .iter()
            .map(|k| -self.flow(polity, currency, AccountKind::Tax(*k), year))
            .sum();
        let spending: Money = Category::ALL
            .iter()
            .map(|c| self.flow(polity, currency, AccountKind::Expense(*c), year))
            .sum();
        let interest = self.flow(polity, currency, AccountKind::Interest, year);
        FiscalSummary {
            revenue,
            spending,
            interest,
            balance: revenue - spending - interest,
            debt_service: self.debt_service(polity, currency, year),
            borrowed: self.borrowed(polity, currency, year),
            cash: self.cash(polity, currency),
            debt: -self.balance(polity, currency, AccountKind::Debt),
            arrears: -self.balance(polity, currency, AccountKind::Arrears),
            defaulted: self.bonds.values().any(|b| {
                b.polity == polity && b.currency == currency && b.status == BondStatus::Defaulted
            }),
        }
    }

    fn treasury(&self, polity: PolityRef, currency: Currency) -> Result<(), CommandError> {
        if self.treasuries.contains(&(polity, currency)) {
            Ok(())
        } else {
            Err(CommandError::UnknownTarget(format!(
                "treasury {polity} {}",
                currency.as_str()
            )))
        }
    }

    fn bond(&self, id: BondId) -> Result<&Bond, CommandError> {
        self.bonds
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("bond {}", id.0)))
    }

    fn entry(&self, id: EntryId) -> Result<&JournalEntry, CommandError> {
        self.journal
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("entry {}", id.0)))
    }

    fn sandbox(&self) -> bool {
        self.mode == Mode::Sandbox
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &BudgetCommand) -> Result<(), CommandError> {
        use BudgetCommand as C;
        match cmd {
            C::OpenTreasury {
                polity,
                currency,
                opening,
                date,
            } => {
                check_date(*date)?;
                check_amount(*opening, true)?;
                if !currency.is_valid() {
                    return Err(invalid("currency code must be three upper-case letters"));
                }
                if self.treasuries.contains(&(*polity, *currency)) {
                    return Err(conflict("treasury already open"));
                }
            }
            C::SetTaxRule {
                kind,
                brackets,
                date,
                ..
            } => {
                check_date(*date)?;
                if !brackets.is_empty() {
                    let rule = TaxRule {
                        brackets: brackets.clone(),
                    };
                    if !rule.is_valid() {
                        return Err(invalid(
                            "brackets: 1 to 8, first from 0, ascending, rates up to 100 %",
                        ));
                    }
                    if !self.sandbox() && date.year < kind.since() {
                        return Err(conflict("tax kind not available in this epoch"));
                    }
                }
            }
            C::SetTaxBase { year, base, .. } => {
                check_year(*year)?;
                check_amount(*base, true)?;
            }
            C::CollectTaxes {
                polity,
                currency,
                year,
                enforcement,
                date,
            } => {
                check_date(*date)?;
                check_year(*year)?;
                self.treasury(*polity, *currency)?;
                if *enforcement > 100 {
                    return Err(invalid("enforcement is a percentage"));
                }
                if date.year < *year {
                    return Err(conflict("taxes are collected within or after their year"));
                }
                if self.collected.contains(&((*polity, *currency), *year)) {
                    return Err(conflict("taxes of this year already collected"));
                }
            }
            C::PlanBudget {
                polity,
                currency,
                year,
                spending,
                revenue,
                borrowing,
            } => {
                check_year(*year)?;
                self.treasury(*polity, *currency)?;
                check_amount(*revenue, true)?;
                check_amount(*borrowing, true)?;
                for v in spending.values() {
                    check_amount(*v, true)?;
                }
                if spending.values().map(|v| i128::from(*v)).sum::<i128>() > i128::from(MAX_AMOUNT)
                {
                    return Err(invalid("total spending out of range"));
                }
                if self
                    .budgets
                    .get(&((*polity, *currency), *year))
                    .is_some_and(|b| b.status == BudgetStatus::Released)
                {
                    return Err(conflict("budget already released"));
                }
            }
            C::ReleaseBudget {
                polity,
                currency,
                year,
            } => {
                self.treasury(*polity, *currency)?;
                let b = self
                    .budgets
                    .get(&((*polity, *currency), *year))
                    .ok_or_else(|| CommandError::UnknownTarget(format!("budget {year}")))?;
                if b.status == BudgetStatus::Released {
                    return Err(conflict("budget already released"));
                }
                let need = i128::from(b.total_spending())
                    + i128::from(self.debt_service(*polity, *currency, *year));
                let have = i128::from(self.cash(*polity, *currency))
                    + i128::from(b.revenue)
                    + i128::from(b.borrowing);
                if need > have {
                    return Err(conflict(
                        "budget not financed: spending and debt service exceed cash, revenue and borrowing",
                    ));
                }
            }
            C::Spend {
                polity,
                currency,
                category,
                amount,
                date,
                memo,
            } => {
                check_date(*date)?;
                check_amount(*amount, false)?;
                check_text(memo)?;
                self.treasury(*polity, *currency)?;
                if !self.sandbox()
                    && self.available(*polity, *currency, *category, date.year) < *amount
                {
                    return Err(conflict("no released budget line covers the spending"));
                }
                if self.cash(*polity, *currency) < *amount {
                    return Err(conflict("not enough cash: spending must be financed"));
                }
            }
            C::IssueBond {
                polity,
                currency,
                principal,
                coupon_bp,
                years,
                date,
            } => {
                check_date(*date)?;
                check_amount(*principal, false)?;
                self.treasury(*polity, *currency)?;
                if *coupon_bp > MAX_COUPON_BP {
                    return Err(invalid("coupon above 50 %"));
                }
                if *years == 0 || *years > MAX_MATURITY_YEARS {
                    return Err(invalid("maturity 1 to 100 years"));
                }
                if !date.plus_years(i32::from(*years)).is_valid() {
                    return Err(invalid("maturity outside the supported years"));
                }
                if !self.sandbox() {
                    let b = self
                        .budgets
                        .get(&((*polity, *currency), date.year))
                        .filter(|b| b.status == BudgetStatus::Released)
                        .ok_or_else(|| conflict("borrowing needs a released budget"))?;
                    if self.borrowed(*polity, *currency, date.year) + *principal > b.borrowing {
                        return Err(conflict("bond exceeds the authorised borrowing"));
                    }
                }
            }
            C::ServiceDebt {
                polity,
                currency,
                date,
            } => {
                check_date(*date)?;
                self.treasury(*polity, *currency)?;
            }
            C::Repay { bond, amount, date } => {
                check_date(*date)?;
                check_amount(*amount, false)?;
                let b = self.bond(*bond)?;
                if !b.is_open() || *amount > b.outstanding {
                    return Err(conflict("repayment exceeds the outstanding principal"));
                }
                if self.cash(b.polity, b.currency) < *amount {
                    return Err(conflict("not enough cash"));
                }
            }
            C::PayArrears { bond, amount, date } => {
                check_date(*date)?;
                check_amount(*amount, false)?;
                let b = self.bond(*bond)?;
                if *amount > b.arrears {
                    return Err(conflict("payment exceeds the arrears"));
                }
                if self.cash(b.polity, b.currency) < *amount {
                    return Err(conflict("not enough cash"));
                }
            }
            C::Restructure {
                bond,
                coupon_bp,
                years,
                haircut_bp,
                date,
            } => {
                check_date(*date)?;
                let b = self.bond(*bond)?;
                if !b.is_open() || b.outstanding + b.arrears == 0 {
                    return Err(conflict("only open bonds with a claim can be restructured"));
                }
                if *coupon_bp > MAX_COUPON_BP || *haircut_bp > MAX_HAIRCUT_BP {
                    return Err(invalid("coupon up to 50 %, haircut up to 90 %"));
                }
                if *years == 0
                    || *years > MAX_MATURITY_YEARS
                    || !date.plus_years(i32::from(*years)).is_valid()
                {
                    return Err(invalid("maturity 1 to 100 years"));
                }
            }
            C::Book {
                polity,
                currency,
                lines,
                memo,
                date,
            } => {
                check_date(*date)?;
                check_text(memo)?;
                self.treasury(*polity, *currency)?;
                if !self.sandbox() {
                    return Err(conflict("manual bookings only in sandbox mode"));
                }
                if lines.is_empty() || lines.len() > MAX_LINES || !lines.iter().all(Line::is_valid)
                {
                    return Err(invalid(
                        "1 to 16 lines, each with exactly one positive side",
                    ));
                }
                if lines.iter().any(|l| l.account.is_debt_account()) {
                    return Err(conflict(
                        "debt accounts are booked by the debt commands only",
                    ));
                }
                let (d, c) = lines.iter().fold((0i128, 0i128), |(d, c), l| {
                    (d + i128::from(l.debit), c + i128::from(l.credit))
                });
                if d != c {
                    return Err(invalid("debits must equal credits"));
                }
                let cash_change: i128 = lines
                    .iter()
                    .filter(|l| l.account == AccountKind::Cash)
                    .map(|l| i128::from(l.debit) - i128::from(l.credit))
                    .sum();
                if i128::from(self.cash(*polity, *currency)) + cash_change < 0 {
                    return Err(conflict("cash may not become negative"));
                }
            }
            C::Reverse { entry, memo, date } => {
                check_date(*date)?;
                check_text(memo)?;
                let e = self.entry(*entry)?;
                if !matches!(e.source, EntrySource::Spending | EntrySource::Manual) {
                    return Err(conflict("only spending and manual entries can be reversed"));
                }
                if self.journal.iter().any(|x| x.reverses == Some(*entry)) {
                    return Err(conflict("entry already reversed"));
                }
                if *date < e.date {
                    return Err(conflict("a reversal cannot precede the entry"));
                }
                if i128::from(self.cash(e.polity, e.currency)) - e.net(AccountKind::Cash) < 0 {
                    return Err(conflict("cash may not become negative"));
                }
            }
            C::SetMode { mode, reason, date } => {
                check_date(*date)?;
                check_text(reason)?;
                if *mode == self.mode {
                    return Err(conflict("mode unchanged"));
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn book(
        &mut self,
        polity: PolityRef,
        currency: Currency,
        date: FiscalDate,
        source: EntrySource,
        memo: &str,
        lines: Vec<Line>,
        bond: Option<BondId>,
        reverses: Option<EntryId>,
    ) -> Option<BudgetEvent> {
        let lines: Vec<Line> = lines
            .into_iter()
            .filter(|l| l.debit != 0 || l.credit != 0)
            .collect();
        if lines.is_empty() {
            return None;
        }
        let id = EntryId(self.next_entry);
        self.next_entry += 1;
        self.journal.push(JournalEntry {
            id,
            polity,
            currency,
            date,
            source,
            memo: memo.to_string(),
            lines,
            reverses,
            bond,
        });
        Some(BudgetEvent::Booked(id))
    }

    /// Settles due payments of one bond up to a date.
    fn service_bond(&mut self, id: BondId, date: FiscalDate, ev: &mut Vec<BudgetEvent>) {
        loop {
            let Some(b) = self.bonds.get(&id).cloned() else {
                return;
            };
            if !b.is_open() || b.settled >= b.years || b.coupon_date(b.settled + 1) > date {
                return;
            }
            let k = b.settled + 1;
            let due_date = b.coupon_date(k);
            let mut missed = 0;
            // Coupon.
            let coupon = b.coupon();
            let cash = self.cash(b.polity, b.currency);
            let paid = coupon.min(cash.max(0));
            missed += coupon - paid;
            ev.extend(self.book(
                b.polity,
                b.currency,
                due_date,
                EntrySource::Interest,
                &format!("Zinsen Anleihe {} ({k}/{})", id.0, b.years),
                vec![
                    Line::debit(AccountKind::Interest, coupon),
                    Line::credit(AccountKind::Cash, paid),
                    Line::credit(AccountKind::Arrears, coupon - paid),
                ],
                Some(id),
                None,
            ));
            // Principal at maturity.
            let mut outstanding = b.outstanding;
            if k == b.years && outstanding > 0 {
                let cash = self.cash(b.polity, b.currency);
                let paid = outstanding.min(cash.max(0));
                missed += outstanding - paid;
                ev.extend(self.book(
                    b.polity,
                    b.currency,
                    due_date,
                    EntrySource::Principal,
                    &format!("Tilgung Anleihe {}", id.0),
                    vec![
                        Line::debit(AccountKind::Debt, outstanding),
                        Line::credit(AccountKind::Cash, paid),
                        Line::credit(AccountKind::Arrears, outstanding - paid),
                    ],
                    Some(id),
                    None,
                ));
                outstanding = 0;
            }
            let bm = self.bonds.get_mut(&id).expect("bond exists");
            bm.settled = k;
            bm.outstanding = outstanding;
            bm.arrears += missed;
            let was = bm.status;
            bm.status = if bm.arrears > 0 {
                BondStatus::Defaulted
            } else if bm.outstanding == 0 {
                BondStatus::Repaid
            } else {
                BondStatus::Active
            };
            ev.push(BudgetEvent::Bond(id));
            if bm.status == BondStatus::Defaulted && was != BondStatus::Defaulted {
                ev.push(BudgetEvent::Default(id));
            }
        }
    }

    fn after_payment(&mut self, id: BondId) {
        if let Some(b) = self.bonds.get_mut(&id) {
            b.status = if b.arrears > 0 {
                BondStatus::Defaulted
            } else if b.outstanding == 0 && b.settled >= b.years {
                BondStatus::Repaid
            } else if b.outstanding == 0 {
                // Fully repaid early: no further coupons.
                b.settled = b.years;
                BondStatus::Repaid
            } else {
                BondStatus::Active
            };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new_bond(
        &mut self,
        polity: PolityRef,
        currency: Currency,
        principal: Money,
        coupon_bp: u16,
        years: u8,
        date: FiscalDate,
        replaces: Option<BondId>,
    ) -> BondId {
        let id = BondId(self.next_bond);
        self.next_bond += 1;
        self.bonds.insert(
            id,
            Bond {
                id,
                polity,
                currency,
                principal,
                outstanding: principal,
                coupon_bp,
                issued: date,
                years,
                settled: 0,
                arrears: 0,
                status: BondStatus::Active,
                replaces,
            },
        );
        id
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &BudgetCommand) -> Vec<BudgetEvent> {
        use BudgetCommand as C;
        let mut ev = Vec::new();
        match cmd {
            C::OpenTreasury {
                polity,
                currency,
                opening,
                date,
            } => {
                self.treasuries.insert((*polity, *currency));
                ev.push(BudgetEvent::TreasuryOpened(*polity, *currency));
                ev.extend(self.book(
                    *polity,
                    *currency,
                    *date,
                    EntrySource::Opening,
                    "Eröffnungsbestand",
                    vec![
                        Line::debit(AccountKind::Cash, *opening),
                        Line::credit(AccountKind::Equity, *opening),
                    ],
                    None,
                    None,
                ));
            }
            C::SetTaxRule {
                polity,
                kind,
                brackets,
                ..
            } => {
                if brackets.is_empty() {
                    self.rules.remove(&(*polity, *kind));
                } else {
                    self.rules.insert(
                        (*polity, *kind),
                        TaxRule {
                            brackets: brackets.clone(),
                        },
                    );
                }
                ev.push(BudgetEvent::TaxChanged(*polity, *kind));
            }
            C::SetTaxBase {
                polity,
                kind,
                year,
                base,
            } => {
                self.bases.insert(((*polity, *kind), *year), *base);
                ev.push(BudgetEvent::TaxChanged(*polity, *kind));
            }
            C::CollectTaxes {
                polity,
                currency,
                year,
                enforcement,
                date,
            } => {
                self.collected.insert(((*polity, *currency), *year));
                for kind in TaxKind::ALL {
                    let (Some(rule), Some(base)) = (
                        self.rules.get(&(*polity, *kind)),
                        self.bases.get(&((*polity, *kind), *year)),
                    ) else {
                        continue;
                    };
                    let due = rule.due(*base);
                    let amount = clamp_money(i128::from(due) * i128::from(*enforcement) / 100);
                    ev.extend(self.book(
                        *polity,
                        *currency,
                        *date,
                        EntrySource::Tax,
                        &format!("Steuern {year}"),
                        vec![
                            Line::debit(AccountKind::Cash, amount),
                            Line::credit(AccountKind::Tax(*kind), amount),
                        ],
                        None,
                        None,
                    ));
                }
            }
            C::PlanBudget {
                polity,
                currency,
                year,
                spending,
                revenue,
                borrowing,
            } => {
                self.budgets.insert(
                    ((*polity, *currency), *year),
                    Budget {
                        spending: spending
                            .iter()
                            .filter(|(_, v)| **v > 0)
                            .map(|(k, v)| (*k, *v))
                            .collect(),
                        revenue: *revenue,
                        borrowing: *borrowing,
                        status: BudgetStatus::Draft,
                    },
                );
                ev.push(BudgetEvent::Budget(*polity, *currency, *year));
            }
            C::ReleaseBudget {
                polity,
                currency,
                year,
            } => {
                if let Some(b) = self.budgets.get_mut(&((*polity, *currency), *year)) {
                    b.status = BudgetStatus::Released;
                }
                ev.push(BudgetEvent::Budget(*polity, *currency, *year));
            }
            C::Spend {
                polity,
                currency,
                category,
                amount,
                date,
                memo,
            } => {
                ev.extend(self.book(
                    *polity,
                    *currency,
                    *date,
                    EntrySource::Spending,
                    memo,
                    vec![
                        Line::debit(AccountKind::Expense(*category), *amount),
                        Line::credit(AccountKind::Cash, *amount),
                    ],
                    None,
                    None,
                ));
            }
            C::IssueBond {
                polity,
                currency,
                principal,
                coupon_bp,
                years,
                date,
            } => {
                let id = self.new_bond(
                    *polity, *currency, *principal, *coupon_bp, *years, *date, None,
                );
                ev.extend(self.book(
                    *polity,
                    *currency,
                    *date,
                    EntrySource::BondIssue,
                    &format!("Anleihe {} ausgegeben", id.0),
                    vec![
                        Line::debit(AccountKind::Cash, *principal),
                        Line::credit(AccountKind::Debt, *principal),
                    ],
                    Some(id),
                    None,
                ));
                ev.push(BudgetEvent::Bond(id));
            }
            C::ServiceDebt {
                polity,
                currency,
                date,
            } => {
                // In due-date order across bonds, so earlier payments get the cash first.
                loop {
                    let next = self
                        .schedule(*polity, *currency)
                        .into_iter()
                        .find(|p| p.date <= *date);
                    let Some(p) = next else { break };
                    let before = self.bonds.get(&p.bond).map(|b| b.settled);
                    self.service_one(p.bond, &mut ev);
                    if self.bonds.get(&p.bond).map(|b| b.settled) == before {
                        break;
                    }
                }
            }
            C::Repay { bond, amount, date } => {
                let b = self.bonds[bond].clone();
                ev.extend(self.book(
                    b.polity,
                    b.currency,
                    *date,
                    EntrySource::Repayment,
                    &format!("Vorzeitige Tilgung Anleihe {}", bond.0),
                    vec![
                        Line::debit(AccountKind::Debt, *amount),
                        Line::credit(AccountKind::Cash, *amount),
                    ],
                    Some(*bond),
                    None,
                ));
                if let Some(bm) = self.bonds.get_mut(bond) {
                    bm.outstanding -= amount;
                }
                self.after_payment(*bond);
                ev.push(BudgetEvent::Bond(*bond));
            }
            C::PayArrears { bond, amount, date } => {
                let b = self.bonds[bond].clone();
                ev.extend(self.book(
                    b.polity,
                    b.currency,
                    *date,
                    EntrySource::Arrears,
                    &format!("Rückstände Anleihe {}", bond.0),
                    vec![
                        Line::debit(AccountKind::Arrears, *amount),
                        Line::credit(AccountKind::Cash, *amount),
                    ],
                    Some(*bond),
                    None,
                ));
                if let Some(bm) = self.bonds.get_mut(bond) {
                    bm.arrears -= amount;
                }
                self.after_payment(*bond);
                ev.push(BudgetEvent::Bond(*bond));
            }
            C::Restructure {
                bond,
                coupon_bp,
                years,
                haircut_bp,
                date,
            } => {
                let b = self.bonds[bond].clone();
                let claim = b.outstanding + b.arrears;
                let cut = interest(claim, *haircut_bp);
                let new_principal = claim - cut;
                let new_id = self.new_bond(
                    b.polity,
                    b.currency,
                    new_principal,
                    *coupon_bp,
                    *years,
                    *date,
                    Some(*bond),
                );
                ev.extend(self.book(
                    b.polity,
                    b.currency,
                    *date,
                    EntrySource::Restructure,
                    &format!("Umschuldung Anleihe {} in Anleihe {}", bond.0, new_id.0),
                    vec![
                        Line::debit(AccountKind::Debt, b.outstanding),
                        Line::debit(AccountKind::Arrears, b.arrears),
                        Line::credit(AccountKind::Debt, new_principal),
                        Line::credit(AccountKind::Equity, cut),
                    ],
                    Some(new_id),
                    None,
                ));
                if let Some(bm) = self.bonds.get_mut(bond) {
                    bm.outstanding = 0;
                    bm.arrears = 0;
                    bm.status = BondStatus::Restructured;
                }
                ev.push(BudgetEvent::Bond(*bond));
                ev.push(BudgetEvent::Bond(new_id));
            }
            C::Book {
                polity,
                currency,
                lines,
                memo,
                date,
            } => {
                ev.extend(self.book(
                    *polity,
                    *currency,
                    *date,
                    EntrySource::Manual,
                    memo,
                    lines.clone(),
                    None,
                    None,
                ));
                self.log.push(LogEntry {
                    kind: LogKind::ManualBooking,
                    polity: *polity,
                    date: *date,
                    reason: memo.clone(),
                });
                ev.push(BudgetEvent::Logged((self.log.len() - 1) as u32));
            }
            C::Reverse { entry, memo, date } => {
                let e = self.entry(*entry).cloned().expect("validated");
                let lines = e
                    .lines
                    .iter()
                    .map(|l| Line {
                        account: l.account,
                        debit: l.credit,
                        credit: l.debit,
                    })
                    .collect();
                ev.extend(self.book(
                    e.polity,
                    e.currency,
                    *date,
                    EntrySource::Reversal,
                    memo,
                    lines,
                    e.bond,
                    Some(*entry),
                ));
            }
            C::SetMode { mode, reason, date } => {
                self.mode = *mode;
                self.log.push(LogEntry {
                    kind: LogKind::ModeChanged,
                    polity: 0,
                    date: *date,
                    reason: reason.clone(),
                });
                ev.push(BudgetEvent::Logged((self.log.len() - 1) as u32));
            }
        }
        ev
    }

    fn service_one(&mut self, id: BondId, ev: &mut Vec<BudgetEvent>) {
        // Settle exactly the next payment of this bond (its own due date bounds it).
        let Some(b) = self.bonds.get(&id) else { return };
        if !b.is_open() || b.settled >= b.years {
            return;
        }
        let due = b.coupon_date(b.settled + 1);
        self.service_bond(id, due, ev);
    }

    /// Validates and applies.
    pub fn execute(&mut self, c: &BudgetCommand) -> Result<Vec<BudgetEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        let mut last = 0;
        let mut reversed = BTreeSet::new();
        let mut running: BTreeMap<TreasuryKey, i128> = BTreeMap::new();
        for j in &self.journal {
            if j.id.0 <= last || j.id.0 >= self.next_entry {
                e.push(format!("entry {} out of order", j.id.0));
            }
            last = j.id.0;
            if j.lines.is_empty() || !j.lines.iter().all(Line::is_valid) {
                e.push(format!("entry {}: invalid lines", j.id.0));
            }
            let (d, c) = j.totals();
            if d != c {
                e.push(format!("entry {}: debits {d} != credits {c}", j.id.0));
            }
            if !self.treasuries.contains(&(j.polity, j.currency)) {
                e.push(format!("entry {}: no treasury", j.id.0));
            }
            if let Some(r) = j.reverses {
                if !reversed.insert(r) {
                    e.push(format!("entry {} reversed twice", r.0));
                }
                match self.journal.iter().find(|x| x.id == r) {
                    Some(o) if o.id < j.id && o.polity == j.polity && o.currency == j.currency => {}
                    _ => e.push(format!("entry {}: bad reversal target", j.id.0)),
                }
            }
            let cash = running.entry((j.polity, j.currency)).or_insert(0);
            *cash += j.net(AccountKind::Cash);
            if *cash < 0 {
                e.push(format!("entry {}: cash negative (unfunded)", j.id.0));
            }
        }
        for &(p, c) in &self.treasuries {
            let open = self
                .bonds
                .values()
                .filter(|b| b.polity == p && b.currency == c);
            let (out, arr) = open.fold((0i128, 0i128), |(o, a), b| {
                (o + i128::from(b.outstanding), a + i128::from(b.arrears))
            });
            if i128::from(-self.balance(p, c, AccountKind::Debt)) != out {
                e.push(format!(
                    "{p} {}: debt account != outstanding bonds",
                    c.as_str()
                ));
            }
            if i128::from(-self.balance(p, c, AccountKind::Arrears)) != arr {
                e.push(format!(
                    "{p} {}: arrears account != bond arrears",
                    c.as_str()
                ));
            }
        }
        for (id, b) in &self.bonds {
            if *id != b.id || id.0 == 0 || id.0 >= self.next_bond {
                e.push(format!("bond {} id mismatch", id.0));
            }
            if b.outstanding < 0 || b.arrears < 0 || b.settled > b.years {
                e.push(format!("bond {}: negative amounts or schedule", id.0));
            }
            let expect = match b.status {
                BondStatus::Restructured => b.outstanding == 0 && b.arrears == 0,
                BondStatus::Defaulted => b.arrears > 0,
                BondStatus::Repaid => b.outstanding == 0 && b.arrears == 0,
                BondStatus::Active => b.arrears == 0 && b.outstanding > 0,
            };
            if !expect {
                e.push(format!("bond {}: status does not match amounts", id.0));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &BudgetQuery) -> BudgetAnswer {
        match q {
            BudgetQuery::Summary(p, c, y) => BudgetAnswer::Summary(self.summary(*p, *c, *y)),
            BudgetQuery::Schedule(p, c) => BudgetAnswer::Schedule(self.schedule(*p, *c)),
            BudgetQuery::Journal(p, c) => {
                BudgetAnswer::Journal(self.entries(*p, *c).cloned().collect())
            }
            BudgetQuery::Check => BudgetAnswer::Check(self.check()),
        }
    }
}

/// Currency of the seed fixture (game currency, not a historical one).
pub const SEED_CURRENCY: Currency = Currency(*b"KDS");

/// Seed fixture: polity 1 opens a treasury on 1 January 1936, collects
/// progressive income tax and customs, releases a financed budget, issues a
/// five-year bond and pays its first coupon in 1937. Polity 2 defaults on a
/// one-year bond and restructures it with a haircut.
pub fn seed_fixture() -> BudgetState {
    use BudgetCommand as C;
    let cur = SEED_CURRENCY;
    let mut s = BudgetState::new();
    let jan = FiscalDate::new(1936, 1, 1);
    let run = |s: &mut BudgetState, c: C| {
        s.execute(&c).expect("seed command");
    };
    run(
        &mut s,
        C::OpenTreasury {
            polity: 1,
            currency: cur,
            opening: 100_000_000,
            date: jan,
        },
    );
    run(
        &mut s,
        C::SetTaxRule {
            polity: 1,
            kind: TaxKind::Income,
            brackets: vec![
                Bracket {
                    from: 0,
                    rate_bp: 0,
                },
                Bracket {
                    from: 200_000_000,
                    rate_bp: 1_500,
                },
                Bracket {
                    from: 1_000_000_000,
                    rate_bp: 3_000,
                },
            ],
            date: jan,
        },
    );
    run(
        &mut s,
        C::SetTaxRule {
            polity: 1,
            kind: TaxKind::Customs,
            brackets: TaxRule::flat(800).brackets,
            date: jan,
        },
    );
    run(
        &mut s,
        C::SetTaxBase {
            polity: 1,
            kind: TaxKind::Income,
            year: 1936,
            base: 1_400_000_000,
        },
    );
    run(
        &mut s,
        C::SetTaxBase {
            polity: 1,
            kind: TaxKind::Customs,
            year: 1936,
            base: 500_000_000,
        },
    );
    run(
        &mut s,
        C::PlanBudget {
            polity: 1,
            currency: cur,
            year: 1936,
            spending: BTreeMap::from([
                (Category::Administration, 120_000_000),
                (Category::Military, 90_000_000),
                (Category::Education, 40_000_000),
                (Category::Transfers, 20_000_000),
            ]),
            revenue: 200_000_000,
            borrowing: 50_000_000,
        },
    );
    run(
        &mut s,
        C::ReleaseBudget {
            polity: 1,
            currency: cur,
            year: 1936,
        },
    );
    run(
        &mut s,
        C::IssueBond {
            polity: 1,
            currency: cur,
            principal: 50_000_000,
            coupon_bp: 450,
            years: 5,
            date: FiscalDate::new(1936, 3, 1),
        },
    );
    run(
        &mut s,
        C::CollectTaxes {
            polity: 1,
            currency: cur,
            year: 1936,
            enforcement: 80,
            date: FiscalDate::new(1936, 12, 31),
        },
    );
    for (cat, amount) in [
        (Category::Administration, 110_000_000),
        (Category::Military, 90_000_000),
        (Category::Education, 35_000_000),
    ] {
        run(
            &mut s,
            C::Spend {
                polity: 1,
                currency: cur,
                category: cat,
                amount,
                date: FiscalDate::new(1936, 6, 30),
                memo: "Haushaltsvollzug".into(),
            },
        );
    }
    run(
        &mut s,
        C::ServiceDebt {
            polity: 1,
            currency: cur,
            date: FiscalDate::new(1937, 3, 1),
        },
    );
    // Polity 2: small treasury, one-year bond, missed repayment, restructuring.
    run(
        &mut s,
        C::OpenTreasury {
            polity: 2,
            currency: cur,
            opening: 1_000_000,
            date: jan,
        },
    );
    run(
        &mut s,
        C::PlanBudget {
            polity: 2,
            currency: cur,
            year: 1936,
            spending: BTreeMap::from([(Category::Military, 10_000_000)]),
            revenue: 0,
            borrowing: 10_000_000,
        },
    );
    run(
        &mut s,
        C::ReleaseBudget {
            polity: 2,
            currency: cur,
            year: 1936,
        },
    );
    run(
        &mut s,
        C::IssueBond {
            polity: 2,
            currency: cur,
            principal: 10_000_000,
            coupon_bp: 800,
            years: 1,
            date: FiscalDate::new(1936, 2, 1),
        },
    );
    run(
        &mut s,
        C::Spend {
            polity: 2,
            currency: cur,
            category: Category::Military,
            amount: 10_000_000,
            date: FiscalDate::new(1936, 4, 1),
            memo: "Rüstung".into(),
        },
    );
    run(
        &mut s,
        C::ServiceDebt {
            polity: 2,
            currency: cur,
            date: FiscalDate::new(1937, 2, 1),
        },
    );
    run(
        &mut s,
        C::Restructure {
            bond: BondId(2),
            coupon_bp: 300,
            years: 10,
            haircut_bp: 3_000,
            date: FiscalDate::new(1937, 6, 1),
        },
    );
    s
}

/// F-15 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct BudgetDomain;

impl Domain for BudgetDomain {
    const SCHEMA_ID: &'static str = "kod.budget";
    const SCHEMA_VERSION: u32 = 1;
    type State = BudgetState;
    type Command = BudgetCommand;
    type Event = BudgetEvent;
    type Query = BudgetQuery;
    type Answer = BudgetAnswer;

    fn validate(
        state: &BudgetState,
        _actor: ActorId,
        c: &BudgetCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut BudgetState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &BudgetCommand,
        events: &mut Vec<BudgetEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &BudgetState, q: &BudgetQuery) -> BudgetAnswer {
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

impl Encode for EntryId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for EntryId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}
impl Encode for BondId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for BondId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}
impl Encode for Currency {
    fn encode(&self, enc: &mut Encoder) {
        for b in self.0 {
            enc.put(&b);
        }
    }
}
impl Decode for Currency {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let c = Self([dec.get()?, dec.get()?, dec.get()?]);
        if c.is_valid() {
            Ok(c)
        } else {
            Err(bad_tag("Currency", c.0[0]))
        }
    }
}

impl Encode for AccountKind {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Cash => enc.put(&0u8),
            Self::Debt => enc.put(&1u8),
            Self::Arrears => enc.put(&2u8),
            Self::Equity => enc.put(&3u8),
            Self::Tax(k) => {
                enc.put(&4u8);
                enc.put(k);
            }
            Self::Expense(c) => {
                enc.put(&5u8);
                enc.put(c);
            }
            Self::Interest => enc.put(&6u8),
        }
    }
}
impl Decode for AccountKind {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Cash,
            1 => Self::Debt,
            2 => Self::Arrears,
            3 => Self::Equity,
            4 => Self::Tax(dec.get()?),
            5 => Self::Expense(dec.get()?),
            6 => Self::Interest,
            _ => return Err(bad_tag("AccountKind", tag)),
        })
    }
}

struct_codec!(FiscalDate { year, month, day });
struct_codec!(Line {
    account,
    debit,
    credit
});
struct_codec!(JournalEntry {
    id,
    polity,
    currency,
    date,
    source,
    memo,
    lines,
    reverses,
    bond
});
struct_codec!(Bracket { from, rate_bp });
struct_codec!(TaxRule { brackets });
struct_codec!(Budget {
    spending,
    revenue,
    borrowing,
    status
});
struct_codec!(Bond {
    id,
    polity,
    currency,
    principal,
    outstanding,
    coupon_bp,
    issued,
    years,
    settled,
    arrears,
    status,
    replaces
});
struct_codec!(Payment {
    date,
    bond,
    interest,
    principal
});
struct_codec!(LogEntry {
    kind,
    polity,
    date,
    reason
});
struct_codec!(FiscalSummary {
    revenue,
    spending,
    interest,
    balance,
    debt_service,
    borrowed,
    cash,
    debt,
    arrears,
    defaulted
});
struct_codec!(BudgetState {
    mode,
    treasuries,
    rules,
    bases,
    collected,
    budgets,
    bonds,
    journal,
    log,
    next_entry,
    next_bond
});

impl Encode for BudgetCommand {
    fn encode(&self, enc: &mut Encoder) {
        use BudgetCommand as C;
        match self {
            C::OpenTreasury {
                polity,
                currency,
                opening,
                date,
            } => {
                enc.put(&0u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(opening);
                enc.put(date);
            }
            C::SetTaxRule {
                polity,
                kind,
                brackets,
                date,
            } => {
                enc.put(&1u8);
                enc.put(polity);
                enc.put(kind);
                enc.put(brackets);
                enc.put(date);
            }
            C::SetTaxBase {
                polity,
                kind,
                year,
                base,
            } => {
                enc.put(&2u8);
                enc.put(polity);
                enc.put(kind);
                enc.put(year);
                enc.put(base);
            }
            C::CollectTaxes {
                polity,
                currency,
                year,
                enforcement,
                date,
            } => {
                enc.put(&3u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(year);
                enc.put(enforcement);
                enc.put(date);
            }
            C::PlanBudget {
                polity,
                currency,
                year,
                spending,
                revenue,
                borrowing,
            } => {
                enc.put(&4u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(year);
                enc.put(spending);
                enc.put(revenue);
                enc.put(borrowing);
            }
            C::ReleaseBudget {
                polity,
                currency,
                year,
            } => {
                enc.put(&5u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(year);
            }
            C::Spend {
                polity,
                currency,
                category,
                amount,
                date,
                memo,
            } => {
                enc.put(&6u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(category);
                enc.put(amount);
                enc.put(date);
                enc.put(memo);
            }
            C::IssueBond {
                polity,
                currency,
                principal,
                coupon_bp,
                years,
                date,
            } => {
                enc.put(&7u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(principal);
                enc.put(coupon_bp);
                enc.put(years);
                enc.put(date);
            }
            C::ServiceDebt {
                polity,
                currency,
                date,
            } => {
                enc.put(&8u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(date);
            }
            C::Repay { bond, amount, date } => {
                enc.put(&9u8);
                enc.put(bond);
                enc.put(amount);
                enc.put(date);
            }
            C::PayArrears { bond, amount, date } => {
                enc.put(&10u8);
                enc.put(bond);
                enc.put(amount);
                enc.put(date);
            }
            C::Restructure {
                bond,
                coupon_bp,
                years,
                haircut_bp,
                date,
            } => {
                enc.put(&11u8);
                enc.put(bond);
                enc.put(coupon_bp);
                enc.put(years);
                enc.put(haircut_bp);
                enc.put(date);
            }
            C::Book {
                polity,
                currency,
                lines,
                memo,
                date,
            } => {
                enc.put(&12u8);
                enc.put(polity);
                enc.put(currency);
                enc.put(lines);
                enc.put(memo);
                enc.put(date);
            }
            C::Reverse { entry, memo, date } => {
                enc.put(&13u8);
                enc.put(entry);
                enc.put(memo);
                enc.put(date);
            }
            C::SetMode { mode, reason, date } => {
                enc.put(&14u8);
                enc.put(mode);
                enc.put(reason);
                enc.put(date);
            }
        }
    }
}

impl Decode for BudgetCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use BudgetCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::OpenTreasury {
                polity: dec.get()?,
                currency: dec.get()?,
                opening: dec.get()?,
                date: dec.get()?,
            },
            1 => C::SetTaxRule {
                polity: dec.get()?,
                kind: dec.get()?,
                brackets: dec.get()?,
                date: dec.get()?,
            },
            2 => C::SetTaxBase {
                polity: dec.get()?,
                kind: dec.get()?,
                year: dec.get()?,
                base: dec.get()?,
            },
            3 => C::CollectTaxes {
                polity: dec.get()?,
                currency: dec.get()?,
                year: dec.get()?,
                enforcement: dec.get()?,
                date: dec.get()?,
            },
            4 => C::PlanBudget {
                polity: dec.get()?,
                currency: dec.get()?,
                year: dec.get()?,
                spending: dec.get()?,
                revenue: dec.get()?,
                borrowing: dec.get()?,
            },
            5 => C::ReleaseBudget {
                polity: dec.get()?,
                currency: dec.get()?,
                year: dec.get()?,
            },
            6 => C::Spend {
                polity: dec.get()?,
                currency: dec.get()?,
                category: dec.get()?,
                amount: dec.get()?,
                date: dec.get()?,
                memo: dec.get()?,
            },
            7 => C::IssueBond {
                polity: dec.get()?,
                currency: dec.get()?,
                principal: dec.get()?,
                coupon_bp: dec.get()?,
                years: dec.get()?,
                date: dec.get()?,
            },
            8 => C::ServiceDebt {
                polity: dec.get()?,
                currency: dec.get()?,
                date: dec.get()?,
            },
            9 => C::Repay {
                bond: dec.get()?,
                amount: dec.get()?,
                date: dec.get()?,
            },
            10 => C::PayArrears {
                bond: dec.get()?,
                amount: dec.get()?,
                date: dec.get()?,
            },
            11 => C::Restructure {
                bond: dec.get()?,
                coupon_bp: dec.get()?,
                years: dec.get()?,
                haircut_bp: dec.get()?,
                date: dec.get()?,
            },
            12 => C::Book {
                polity: dec.get()?,
                currency: dec.get()?,
                lines: dec.get()?,
                memo: dec.get()?,
                date: dec.get()?,
            },
            13 => C::Reverse {
                entry: dec.get()?,
                memo: dec.get()?,
                date: dec.get()?,
            },
            14 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
                date: dec.get()?,
            },
            _ => return Err(bad_tag("BudgetCommand", tag)),
        })
    }
}

impl Encode for BudgetEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Booked(e) => {
                enc.put(&0u8);
                enc.put(e);
            }
            Self::TreasuryOpened(p, c) => {
                enc.put(&1u8);
                enc.put(p);
                enc.put(c);
            }
            Self::TaxChanged(p, k) => {
                enc.put(&2u8);
                enc.put(p);
                enc.put(k);
            }
            Self::Budget(p, c, y) => {
                enc.put(&3u8);
                enc.put(p);
                enc.put(c);
                enc.put(y);
            }
            Self::Bond(b) => {
                enc.put(&4u8);
                enc.put(b);
            }
            Self::Default(b) => {
                enc.put(&5u8);
                enc.put(b);
            }
            Self::Logged(i) => {
                enc.put(&6u8);
                enc.put(i);
            }
        }
    }
}

impl Decode for BudgetEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Booked(dec.get()?),
            1 => Self::TreasuryOpened(dec.get()?, dec.get()?),
            2 => Self::TaxChanged(dec.get()?, dec.get()?),
            3 => Self::Budget(dec.get()?, dec.get()?, dec.get()?),
            4 => Self::Bond(dec.get()?),
            5 => Self::Default(dec.get()?),
            6 => Self::Logged(dec.get()?),
            _ => return Err(bad_tag("BudgetEvent", tag)),
        })
    }
}
