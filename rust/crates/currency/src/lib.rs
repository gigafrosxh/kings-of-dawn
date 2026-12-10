//! F-14 currencies and central banks (#24), schema 1.
//!
//! Monetary amounts are integer hundredths. Quotes give reference units per
//! currency unit, with nine decimal places. Reserve amounts and international
//! flows are in reference hundredths. The reference unit is fixed per scenario.
//!
//! Currency accounts track the monetary base, central-bank circulation
//! inventory and each polity's holdings. Conversion and reform settle against
//! that inventory in both currencies, rounding the destination down. Pegged FX
//! also sells or acquires the participating banks' anchor reserves via the
//! reference counterparty. An
//! international settlement records reserve purchases or sales separately in
//! reference units. The capital account includes private FX settlement as the
//! residual after reported flows and central-bank intervention.
//!
//! Current scope: the caller supplies polity IDs, net trade and capital flows.
//! Fiscal, market and external counterparty ledgers, debt redenomination and
//! automatic calendar scheduling require integration. Commodity money uses an
//! abstract stock issued by policy. Reserve balances use book values and peg
//! intervention uses the anchor currency's FX reserves. An anchor cannot itself
//! be pegged. Historical year gates are provisional scenario rules. Applying
//! era packages and polity technology prerequisites requires integration: the
//! kernel and firm domain expose no shared package or polity unlock state.
//! A union shares a flexible
//! currency and one central bank. The balance-of-payments query retains the
//! latest closed month. Monetary holdings become dormant when a polity enters barter.
//! The kernel closes an open period on the first day of the following month.
//! Kernel validation has no date, so a correctly targeted command on another
//! day emits `MonthSkipped` and leaves the period open. The standalone state
//! API has no kernel clock and checks the requested period only.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod codec;
mod ledger;
mod state;

pub use ledger::{Account, Booking, BookingKind, Unit};
pub use state::{CurrencyState, seed_fixture, supply_adjustable};

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{ActorId, CommandError, Domain, Fixed, TickContext};

/// F-05 polity identifier.
pub type PolityRef = u32;
/// Money in integer hundredths of the accounting unit.
pub type Money = i64;
/// Calendar year and month (1–12).
pub type Period = (i32, u8);

/// Why an existing bank cannot accept a manually set quote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteRestriction {
    /// The simulation determines quotes in Realism.
    Realism,
    /// The bank's monetary regime fixes its parity.
    RegimeParity,
}

/// Internal ISO-like currency code, exactly three uppercase ASCII letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CurrencyCode([u8; 3]);

impl CurrencyCode {
    /// Validates a currency code.
    pub fn new(code: [u8; 3]) -> Result<Self, CommandError> {
        if code.iter().all(u8::is_ascii_uppercase) {
            Ok(Self(code))
        } else {
            Err(CommandError::InvalidArgument("currency code".into()))
        }
    }

    /// The three ASCII letters.
    pub const fn bytes(self) -> [u8; 3] {
        self.0
    }

    /// The code as text.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("validated ASCII")
    }
}

/// A coin or banknote denomination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denomination {
    /// Coin.
    Coin,
    /// Banknote and its artwork metadata.
    Banknote {
        /// Note design.
        design: NoteDesign,
    },
}

/// Artwork metadata for a banknote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteDesign {
    /// Front motif.
    pub obverse: String,
    /// Back motif.
    pub reverse: String,
}

/// A named monetary unit and its available physical denominations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Currency {
    /// Stable internal code.
    pub code: CurrencyCode,
    /// Display name.
    pub name: String,
    /// Face value in hundredths and the corresponding coins or notes.
    pub denominations: BTreeMap<Money, Denomination>,
}

/// Financial assets that back a monetary regime or fund interventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReserveAsset {
    /// Gold, at its book value.
    Gold,
    /// Silver, at its book value.
    Silver,
    /// Holdings of a foreign currency, at their reference book value.
    ForeignExchange {
        /// Foreign currency.
        currency: CurrencyCode,
    },
}

/// How money is supplied and its external price established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonetaryRegime {
    /// Specie money with a fixed metallic parity.
    Metal {
        /// Backing metal (gold or silver).
        asset: ReserveAsset,
        /// Currency hundredths minted per reference hundredth of metal.
        units_per_reserve: u32,
    },
    /// Industrial-era gold standard with fixed convertibility.
    GoldStandard {
        /// Currency hundredths minted per reference hundredth of gold.
        units_per_reserve: u32,
    },
    /// Commodity money denominated in an F-16 commodity.
    Commodity {
        /// F-16 commodity identifier.
        commodity: u32,
    },
    /// Fiat money with a market-cleared exchange rate.
    Flexible,
    /// Fixed exchange rate supported by anchor-currency reserves.
    Peg {
        /// Currency to which the rate is tied.
        anchor: CurrencyCode,
        /// Anchor currency units per domestic unit. Realism derives this on adoption.
        anchor_per_unit: Fixed,
    },
    /// Shared fiat currency with a flexible external rate.
    Union,
    /// Non-monetary economy, represented by a polity without a currency.
    Barter,
}

/// Player permissions and historical availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Market-determined quotes and historical adoption rules.
    Realism,
    /// All adoption years and manual market quotes.
    Sandbox,
}

impl MonetaryRegime {
    /// Provisional scenario availability by year, inclusive at both endpoints.
    pub fn available(self, mode: Mode, year: i32) -> bool {
        mode == Mode::Sandbox
            || match self {
                Self::Flexible | Self::Union => year >= 1700,
                Self::Peg { .. } => year >= 1944,
                Self::GoldStandard { .. } => (1816..=1971).contains(&year),
                Self::Metal { .. } | Self::Commodity { .. } | Self::Barter => true,
            }
    }
}

/// Reference price of one monetary unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FxQuote {
    /// Currency priced by the quote.
    pub currency: CurrencyCode,
    /// Reference units per currency unit.
    pub reference_per_unit: Fixed,
}

/// Read-only central-bank accounts and policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CentralBank {
    /// Currency administered by the bank.
    pub currency: CurrencyCode,
    /// Current monetary regime.
    pub regime: MonetaryRegime,
    /// Annual policy rate in basis points.
    pub policy_rate_bp: u16,
    /// Monetary base in currency hundredths.
    pub money_supply: Money,
    /// Currency available to allocate or pay out on conversion.
    pub circulation_inventory: Money,
    /// Reserve holdings at reference book value.
    pub reserves: BTreeMap<ReserveAsset, Money>,
    /// Current external price.
    pub quote: FxQuote,
}

/// International flows supplied for one polity and month.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExternalFlows {
    /// Exports minus imports.
    pub trade_balance: Money,
    /// Reported net private capital inflow.
    pub capital_flow: Money,
}

/// Monthly balance of payments in reference hundredths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceOfPayments {
    /// Settled accounting period.
    pub period: Period,
    /// Currency through which the flows settled.
    pub currency: CurrencyCode,
    /// Exports minus imports.
    pub trade_balance: Money,
    /// Reported net private capital inflow.
    pub reported_capital: Money,
    /// Net private FX settlement for the remaining imbalance.
    pub settlement_capital: Money,
    /// Reserve drawdown (positive) or accumulation (negative).
    pub reserve_change: Money,
}

impl BalanceOfPayments {
    /// Capital account inclusive of private FX settlement.
    pub fn capital_account(self) -> i128 {
        i128::from(self.reported_capital) + i128::from(self.settlement_capital)
    }

    /// The three accounts must sum to zero.
    pub fn total(self) -> i128 {
        i128::from(self.trade_balance) + self.capital_account() + i128::from(self.reserve_change)
    }
}

/// Read-only polity currency information.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrencyView {
    /// State whose economy is shown.
    pub polity: PolityRef,
    /// Current monetary regime.
    pub regime: MonetaryRegime,
    /// Domestic currency, if monetary.
    pub currency: Option<CurrencyCode>,
    /// Domestic currency balance.
    pub balance: Money,
    /// Domestic quote, if monetary.
    pub quote: Option<FxQuote>,
}

/// Currency commands executed atomically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurrencyCommand {
    /// Register a currency with zero money and reserves.
    Define {
        /// Monetary unit and denominations.
        currency: Currency,
        /// Initial regime. Adopt a peg later, after funding its reserves.
        regime: MonetaryRegime,
    },
    /// Adopt a currency for a new or barter polity.
    Adopt {
        /// State.
        polity: PolityRef,
        /// Currency.
        currency: CurrencyCode,
    },
    /// Enter non-monetary settlement. Existing holdings are retained.
    AdoptBarter {
        /// State.
        polity: PolityRef,
    },
    /// Change a bank's monetary regime.
    SetRegime {
        /// Currency.
        currency: CurrencyCode,
        /// New regime.
        regime: MonetaryRegime,
    },
    /// Set annual policy interest in basis points.
    SetPolicyRate {
        /// Currency.
        currency: CurrencyCode,
        /// Policy interest.
        rate_bp: u16,
    },
    /// Set the booked reserve holding, recording its change in the journal.
    SetReserve {
        /// Currency of the bank.
        currency: CurrencyCode,
        /// Reserve asset.
        asset: ReserveAsset,
        /// New amount in reference hundredths.
        amount: Money,
    },
    /// Issue or retire currency in the bank's circulation inventory.
    AdjustSupply {
        /// Currency.
        currency: CurrencyCode,
        /// Signed change in monetary base.
        change: Money,
    },
    /// Transfer currency from circulation inventory to a domestic wallet.
    Allocate {
        /// Recipient.
        polity: PolityRef,
        /// Amount in domestic hundredths.
        amount: Money,
    },
    /// Set a market-priced currency's quote in sandbox mode.
    SetQuote {
        /// New quote.
        quote: FxQuote,
    },
    /// Convert a polity's holdings at current quotes.
    Exchange {
        /// Owner of the holdings.
        polity: PolityRef,
        /// Currency surrendered.
        from: CurrencyCode,
        /// Currency received.
        to: CurrencyCode,
        /// Amount surrendered.
        amount: Money,
    },
    /// Redenominate a polity's domestic holdings at a statutory rate.
    Reform {
        /// State.
        polity: PolityRef,
        /// Successor, with circulation inventory available for settlement.
        successor: CurrencyCode,
        /// Successor units per old unit.
        successor_per_old: Fixed,
    },
    /// Adopt a common flexible currency at market conversion rates.
    FormUnion {
        /// Shared currency, funded before conversion.
        currency: CurrencyCode,
        /// States joining the union. Existing members remain in it.
        members: BTreeSet<PolityRef>,
    },
    /// Clear international flows for the given open period (system command).
    AdvanceMonth {
        /// The accounting period to close.
        period: Period,
        /// Net trade and capital flows by state. Omitted economies have zero flows.
        flows: BTreeMap<PolityRef, ExternalFlows>,
    },
}

/// Facts emitted from successful commands in deterministic order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurrencyEvent {
    /// Currency metadata or bank balance sheet / policy changed.
    BankChanged {
        /// Currency.
        currency: CurrencyCode,
    },
    /// A polity adopted a new currency or entered barter.
    Adopted {
        /// State.
        polity: PolityRef,
        /// New currency, if any.
        currency: Option<CurrencyCode>,
    },
    /// Currency quote changed.
    QuoteChanged {
        /// New quote.
        quote: FxQuote,
    },
    /// Eligible reserves ran out and the bank moved to flexible fiat.
    PegBroken {
        /// Currency.
        currency: CurrencyCode,
    },
    /// A monetary regime changed.
    RegimeChanged {
        /// Currency.
        currency: CurrencyCode,
        /// New regime.
        regime: MonetaryRegime,
    },
    /// FX inventory and wallet entries were settled.
    Exchanged {
        /// Owner of the holdings.
        polity: PolityRef,
        /// Currency surrendered.
        from: CurrencyCode,
        /// Currency received.
        to: CurrencyCode,
        /// Amount surrendered.
        paid: Money,
        /// Amount received.
        received: Money,
    },
    /// A state's domestic holdings were redenominated.
    Reformed {
        /// State.
        polity: PolityRef,
        /// Predecessor.
        from: CurrencyCode,
        /// Successor.
        to: CurrencyCode,
        /// Old nominal amount.
        paid: Money,
        /// New nominal amount.
        received: Money,
    },
    /// A currency union was opened or expanded.
    UnionFormed {
        /// Shared currency.
        currency: CurrencyCode,
        /// All member states.
        members: BTreeSet<PolityRef>,
    },
    /// The kernel date did not match the requested month-end boundary.
    MonthSkipped {
        /// Period requested by the system command.
        period: Period,
    },
    /// Monthly international flows were cleared.
    MonthClosed {
        /// Period settled.
        period: Period,
    },
}

/// Read-only domain queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrencyQuery {
    /// Currency and note designs.
    Currency(CurrencyCode),
    /// Bank, regime, reserves and quote.
    Bank(CurrencyCode),
    /// Domestic currency and wallet.
    Polity(PolityRef),
    /// Latest monetary balance of payments.
    Payments(PolityRef),
}

/// Typed results. An absent value means the requested record is unavailable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurrencyAnswer {
    /// Currency metadata.
    Currency(Option<Currency>),
    /// Central-bank view.
    Bank(Option<CentralBank>),
    /// Polity currency view.
    Polity(Option<CurrencyView>),
    /// Last settlement.
    Payments(Option<BalanceOfPayments>),
}

/// Simulation kernel adapter.
#[derive(Debug, Clone, Copy)]
pub struct CurrencyDomain;

impl Domain for CurrencyDomain {
    const SCHEMA_ID: &'static str = "kod.currency";
    const SCHEMA_VERSION: u32 = 1;
    type State = CurrencyState;
    type Command = CurrencyCommand;
    type Event = CurrencyEvent;
    type Query = CurrencyQuery;
    type Answer = CurrencyAnswer;

    fn validate(
        state: &CurrencyState,
        actor: ActorId,
        c: &CurrencyCommand,
    ) -> Result<(), CommandError> {
        if actor != ActorId::SYSTEM && matches!(c, CurrencyCommand::AdvanceMonth { .. }) {
            return Err(CommandError::Unauthorized);
        }
        state.validate(c)
    }

    fn apply(
        state: &mut CurrencyState,
        ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &CurrencyCommand,
        events: &mut Vec<CurrencyEvent>,
    ) {
        if let CurrencyCommand::AdvanceMonth { period, .. } = c
            && (!ctx.cadence.month_start
                || state::next_period(*period) != Some((ctx.date.year(), ctx.date.month())))
        {
            events.push(CurrencyEvent::MonthSkipped { period: *period });
            return;
        }
        events.extend(
            state
                .execute(c)
                .expect("validated command in the same state"),
        );
    }

    fn query(state: &CurrencyState, q: &CurrencyQuery) -> CurrencyAnswer {
        state.answer(*q)
    }
}
