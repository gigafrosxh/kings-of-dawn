//! F-16 commodities, markets and price simulation (#26).
//!
//! A [`Commodity`] is a raw material, food, intermediate product or good with
//! a base price, a weight in the consumer basket and an optional substitute.
//! A [`Market`] belongs to a polity and is either a money market or a barter
//! market; markets are linked by market access. Every market keeps an
//! [`Inventory`] per commodity (stock and current price).
//!
//! A period is one month. During the period the host places
//! [`SupplyOrder`]s (production, imports) and [`DemandOrder`]s (households,
//! industry, state, export) and may ship stock between linked markets.
//! [`MarketCommand::ClearPeriod`] settles every market in id order and every
//! commodity in id order:
//!
//! 1. available = stock + supply of the period;
//! 2. substitution: a commodity short of demand moves up to its substitution
//!    share of the shortage to its substitute, as far as the substitute has
//!    spare units (one level, in commodity id order);
//! 3. consumed = min(demand, available), split over the consumers with
//!    deterministic rounding ([`apportion`]); the rest is unmet demand;
//! 4. the new stock is available − consumed (never negative);
//! 5. damped price finding ([`next_price`]): the target price is the price
//!    times (demand + stock target) / available, where the stock target is one
//!    period of demand; the price moves half of the way to the target, at most
//!    [`MAX_STEP_BP`] per period, and stays between a tenth and ten times the
//!    base price.
//!
//! Afterwards the consumer price index of every market and polity is the
//! basket cost at current prices over the basket cost at base prices
//! ([`PriceIndex`]); inflation is its change against the previous period.
//!
//! Rules:
//! - Stock balance per period, market and commodity ([`StockBalance`]):
//!   closing = opening + seeded + produced + imported + shipped in − shipped
//!   out − consumed. Checked by [`MarketState::check`].
//! - Stocks never become negative: units are unsigned and every outflow is
//!   limited by the stock.
//! - Prices react to scarcity, but at most [`MAX_STEP_BP`] per period.
//! - Barter markets have no currency: their prices are shown relative to the
//!   numeraire commodity (see [`MarketState::numeraire`]). In realism mode a
//!   market can only use money from [`MONEY_FROM_YEAR`] (game rule).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Market identifier (> 0).
pub type MarketId = u32;
/// Commodity identifier (> 0).
pub type CommodityId = u32;
/// Price in whole currency units (barter: price points) per unit.
pub type Money = i64;
/// Period: year and month (1..=12).
pub type Period = (i32, u8);

/// Largest stock or order in units.
pub const MAX_UNITS: u64 = 1_000_000_000_000_000;
/// Largest price per unit.
pub const MAX_PRICE: Money = 1_000_000_000;
/// Largest basket weight of a commodity (units per period).
pub const MAX_WEIGHT: u64 = 1_000_000_000;
/// Longest text in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Largest price change per period in basis points.
pub const MAX_STEP_BP: i64 = 1_000;
/// Share of the gap to the target price closed per period, basis points.
pub const DAMPING_BP: i64 = 5_000;
/// First year with coined money in realism mode (game rule, not a measurement).
pub const MONEY_FROM_YEAR: i32 = -650;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<i32> = -5000..=5000;
/// Index value of the base (100.00 %).
pub const INDEX_BASE: i64 = 10_000;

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
    /// Kind of commodity.
    Category {
        /// Raw material (coal, wood, ore).
        Raw = 0,
        /// Food (grain, potatoes).
        Food = 1,
        /// Intermediate product (steel).
        Intermediate = 2,
        /// Finished good (textiles).
        Goods = 3,
    }
);

tagged_enum!(
    /// Origin of a supply order.
    SupplySource {
        /// Production in the market's region (F-21 later; host input now).
        Production = 0,
        /// Import from abroad.
        Import = 1,
    }
);

tagged_enum!(
    /// Consumer of a demand order.
    Consumer {
        /// Households (F-19).
        Households = 0,
        /// Industry (inputs).
        Industry = 1,
        /// State (F-15).
        State = 2,
        /// Export abroad.
        Export = 3,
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

/// Number of consumer kinds.
pub const CONSUMERS: usize = 4;

/// A tradeable commodity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commodity {
    /// Id.
    pub id: CommodityId,
    /// Name.
    pub name: String,
    /// Kind.
    pub category: Category,
    /// Unit ("t", "Ballen", "fm").
    pub unit: String,
    /// Base price per unit (reference of the price index).
    pub base_price: Money,
    /// Units per period in the consumer basket (0 = not in the basket).
    pub basket_weight: u64,
    /// Substitute (0 = none).
    pub substitute: CommodityId,
    /// Share of a shortage that may move to the substitute, basis points.
    pub substitution_bp: u16,
}

/// A regional market.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Market {
    /// Id.
    pub id: MarketId,
    /// Name.
    pub name: String,
    /// Owning polity.
    pub polity: PolityRef,
    /// Money economy (false = barter).
    pub money: bool,
    /// Markets reachable from here (market access, symmetric).
    pub access: BTreeSet<MarketId>,
}

/// Stock and price of one commodity in one market.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inventory {
    /// Units in stock.
    pub stock: u64,
    /// Current price per unit.
    pub price: Money,
    /// Price before the last clearing.
    pub previous_price: Money,
}

/// Supply of the current period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupplyOrder {
    /// Market.
    pub market: MarketId,
    /// Commodity.
    pub commodity: CommodityId,
    /// Units.
    pub amount: u64,
    /// Origin.
    pub source: SupplySource,
}

/// Demand of the current period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemandOrder {
    /// Market.
    pub market: MarketId,
    /// Commodity.
    pub commodity: CommodityId,
    /// Units.
    pub amount: u64,
    /// Consumer.
    pub consumer: Consumer,
}

/// Stock balance of one commodity in one market and period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StockBalance {
    /// Stock when the period began (or the inventory was created).
    pub opening: u64,
    /// Units added by seeding.
    pub seeded: u64,
    /// Units produced.
    pub produced: u64,
    /// Units imported from abroad.
    pub imported: u64,
    /// Units shipped in from linked markets.
    pub shipped_in: u64,
    /// Units shipped out to linked markets.
    pub shipped_out: u64,
    /// Demand placed (before substitution).
    pub demanded: u64,
    /// Demand moved to the substitute (−) or taken over from another commodity (+).
    pub substituted: i64,
    /// Units consumed, per consumer.
    pub consumed: [u64; CONSUMERS],
    /// Demand that found no units.
    pub unmet: u64,
    /// Stock when the period closed; `None` while it is open.
    pub closing: Option<u64>,
    /// Price after clearing.
    pub price: Money,
}

impl StockBalance {
    /// Units consumed by all consumers.
    pub fn consumed_total(&self) -> u64 {
        self.consumed.iter().sum()
    }
    /// Stock the balance predicts.
    pub fn expected_closing(&self) -> u128 {
        u128::from(self.opening)
            + u128::from(self.seeded)
            + u128::from(self.produced)
            + u128::from(self.imported)
            + u128::from(self.shipped_in)
            - u128::from(self.shipped_out)
            - u128::from(self.consumed_total())
    }
}

/// Consumer price index of a market (or polity with market 0) after a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriceIndex {
    /// Period.
    pub period: Period,
    /// Market (0 = polity aggregate).
    pub market: MarketId,
    /// Polity.
    pub polity: PolityRef,
    /// Index, [`INDEX_BASE`] = basket at base prices.
    pub index: i64,
    /// Change against the previous period in basis points.
    pub inflation_bp: i64,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketState {
    /// Current period.
    pub period: Period,
    /// Rules mode.
    pub mode: Mode,
    /// Commodities by id.
    pub commodities: BTreeMap<CommodityId, Commodity>,
    /// Markets by id.
    pub markets: BTreeMap<MarketId, Market>,
    /// Inventories by market and commodity.
    pub inventories: BTreeMap<(MarketId, CommodityId), Inventory>,
    /// Supply orders of the current period.
    pub supply: Vec<SupplyOrder>,
    /// Demand orders of the current period.
    pub demand: Vec<DemandOrder>,
    /// Stock balances by period, market and commodity.
    pub balances: BTreeMap<(Period, (MarketId, CommodityId)), StockBalance>,
    /// Price indices (append only).
    pub indices: Vec<PriceIndex>,
    /// Reasons of mode changes (append only).
    pub mode_log: Vec<String>,
    /// Commodity barter prices are expressed in (0 = first commodity).
    pub numeraire: CommodityId,
}

impl Default for MarketState {
    fn default() -> Self {
        Self {
            period: (1936, 1),
            mode: Mode::Realism,
            commodities: BTreeMap::new(),
            markets: BTreeMap::new(),
            inventories: BTreeMap::new(),
            supply: Vec::new(),
            demand: Vec::new(),
            balances: BTreeMap::new(),
            indices: Vec::new(),
            mode_log: Vec::new(),
            numeraire: 0,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarketCommand {
    /// Define a commodity (id > 0, not yet used).
    AddCommodity {
        /// Id.
        id: CommodityId,
        /// Name.
        name: String,
        /// Kind.
        category: Category,
        /// Unit.
        unit: String,
        /// Base price per unit.
        base_price: Money,
        /// Units per period in the consumer basket.
        basket_weight: u64,
    },
    /// Set or clear (0) the substitute of a commodity.
    SetSubstitute {
        /// Commodity.
        commodity: CommodityId,
        /// Substitute (0 = none).
        substitute: CommodityId,
        /// Share of a shortage that may move, basis points.
        share_bp: u16,
    },
    /// Open a market of a polity.
    AddMarket {
        /// Id.
        id: MarketId,
        /// Name.
        name: String,
        /// Polity.
        polity: PolityRef,
        /// Money economy (false = barter).
        money: bool,
    },
    /// Open or close the access between two markets.
    SetAccess {
        /// First market.
        a: MarketId,
        /// Second market.
        b: MarketId,
        /// Open.
        open: bool,
    },
    /// Switch a market between money and barter.
    SetMoney {
        /// Market.
        market: MarketId,
        /// Money economy.
        money: bool,
    },
    /// Add initial stock (scenario data); creates the inventory at the base price.
    Seed {
        /// Market.
        market: MarketId,
        /// Commodity.
        commodity: CommodityId,
        /// Units.
        amount: u64,
    },
    /// Place a supply order for the current period.
    Supply(SupplyOrder),
    /// Place a demand order for the current period.
    Demand(DemandOrder),
    /// Move stock between two linked markets now.
    Ship {
        /// Sender.
        from: MarketId,
        /// Receiver.
        to: MarketId,
        /// Commodity.
        commodity: CommodityId,
        /// Units.
        amount: u64,
    },
    /// Settle all markets and start the next period.
    ClearPeriod,
    /// Switch realism and sandbox with a reason.
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
    },
    /// Set the first period of a new registry (only while no market exists).
    SetStart(Period),
    /// Set the commodity barter prices are expressed in.
    SetNumeraire(CommodityId),
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarketEvent {
    /// A commodity was added or changed.
    Commodity(CommodityId),
    /// A market was added or changed.
    Market(MarketId),
    /// Stock or orders of a market changed.
    Inventory(MarketId, CommodityId),
    /// Units were shipped.
    Shipped(MarketId, MarketId, CommodityId, u64),
    /// Demand stayed unmet after clearing.
    Shortage(MarketId, CommodityId, u64),
    /// A period was settled; the new current period.
    Cleared(Period),
    /// The rules mode changed.
    Mode(Mode),
}

/// Summary of one commodity in a market or polity.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommoditySummary {
    /// Commodity.
    pub commodity: CommodityId,
    /// Stock now.
    pub stock: u64,
    /// Price now (polity: weighted by stock, else mean).
    pub price: Money,
    /// Price before the last clearing.
    pub previous_price: Money,
    /// Supply ordered in the current period.
    pub supply: u64,
    /// Demand ordered in the current period.
    pub demand: u64,
    /// Balance of the last closed period (summed over markets).
    pub last: StockBalance,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarketQuery {
    /// Commodity summaries of a market.
    Market(MarketId),
    /// Commodity summaries of all markets of a polity.
    Polity(PolityRef),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarketAnswer {
    /// Summaries in commodity id order.
    Summary(Vec<CommoditySummary>),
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

fn check_units(n: u64) -> Result<(), CommandError> {
    if n == 0 || n > MAX_UNITS {
        return Err(invalid("units must be 1 to 10^15"));
    }
    Ok(())
}

/// Splits `total` by `weights` with deterministic rounding: each share is
/// floored, the remaining units go to the largest fractions, ties to the
/// lower index. The shares sum to `total` (if any weight is positive).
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
    fractions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in fractions.into_iter().take(rest as usize) {
        out[i] += 1;
    }
    out
}

/// Damped price finding. `available` is stock plus supply before
/// consumption, `demand` the demand after substitution. The target price is
/// `price × (demand + demand) / available` (one period of demand as stock
/// target); the price moves [`DAMPING_BP`] of the way, at most
/// [`MAX_STEP_BP`] of the current price, and stays within a tenth and ten
/// times the base price (at least 1).
pub fn next_price(price: Money, base: Money, demand: u64, available: u64) -> Money {
    let lo = (base / 10).max(1);
    let hi = base.saturating_mul(10).min(MAX_PRICE);
    if demand == 0 && available == 0 {
        return price.clamp(lo, hi);
    }
    let want = 2 * u128::from(demand);
    // Without units the pressure is the cap; the step limit bounds the move.
    let target: i128 = if available == 0 {
        i128::from(hi)
    } else {
        (i128::from(price) * want as i128 / available as i128).min(i128::from(hi) * 2)
    };
    let p = i128::from(price);
    let step = (target - p) * i128::from(DAMPING_BP) / 10_000;
    let cap = (p * i128::from(MAX_STEP_BP) / 10_000).max(1);
    let next = p + step.clamp(-cap, cap);
    (next as i64).clamp(lo, hi)
}

fn next_period((year, month): Period) -> Period {
    if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

impl MarketState {
    /// Empty state starting in January 1936.
    pub fn new() -> Self {
        Self::default()
    }

    fn market(&self, id: MarketId) -> Result<&Market, CommandError> {
        self.markets
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("market {id}")))
    }

    fn commodity(&self, id: CommodityId) -> Result<&Commodity, CommandError> {
        self.commodities
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("commodity {id}")))
    }

    /// Stock of a commodity in a market (0 without inventory).
    pub fn stock(&self, market: MarketId, commodity: CommodityId) -> u64 {
        self.inventories
            .get(&(market, commodity))
            .map_or(0, |i| i.stock)
    }

    /// Commodity barter prices are expressed in (the numeraire or the first commodity).
    pub fn numeraire(&self) -> Option<CommodityId> {
        if self.commodities.contains_key(&self.numeraire) {
            Some(self.numeraire)
        } else {
            self.commodities.keys().next().copied()
        }
    }

    fn inventory(&mut self, market: MarketId, commodity: CommodityId) -> &mut Inventory {
        let base = self.commodities.get(&commodity).map_or(1, |c| c.base_price);
        let period = self.period;
        if !self.inventories.contains_key(&(market, commodity)) {
            self.balances
                .entry((period, (market, commodity)))
                .or_insert(StockBalance {
                    price: base,
                    ..StockBalance::default()
                });
        }
        self.inventories
            .entry((market, commodity))
            .or_insert(Inventory {
                stock: 0,
                price: base,
                previous_price: base,
            })
    }

    fn balance(&mut self, market: MarketId, commodity: CommodityId) -> &mut StockBalance {
        self.inventory(market, commodity);
        let period = self.period;
        let opening = self.stock(market, commodity);
        let price = self.inventories[&(market, commodity)].price;
        self.balances
            .entry((period, (market, commodity)))
            .or_insert(StockBalance {
                opening,
                price,
                ..StockBalance::default()
            })
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &MarketCommand) -> Result<(), CommandError> {
        use MarketCommand as C;
        match cmd {
            C::AddCommodity {
                id,
                name,
                unit,
                base_price,
                basket_weight,
                ..
            } => {
                check_text(name)?;
                check_text(unit)?;
                if *id == 0 {
                    return Err(invalid("commodity id must be > 0"));
                }
                if self.commodities.contains_key(id) {
                    return Err(conflict("commodity already exists"));
                }
                if !(1..=MAX_PRICE).contains(base_price) || *basket_weight > MAX_WEIGHT {
                    return Err(invalid("base price 1 to 10^9, basket weight up to 10^9"));
                }
            }
            C::SetSubstitute {
                commodity,
                substitute,
                share_bp,
            } => {
                self.commodity(*commodity)?;
                if *substitute != 0 {
                    self.commodity(*substitute)?;
                    if substitute == commodity {
                        return Err(invalid("a commodity cannot substitute itself"));
                    }
                }
                if *share_bp > 10_000 {
                    return Err(invalid("share up to 10 000 bp"));
                }
            }
            C::AddMarket {
                id, name, money, ..
            } => {
                check_text(name)?;
                if *id == 0 {
                    return Err(invalid("market id must be > 0"));
                }
                if self.markets.contains_key(id) {
                    return Err(conflict("market already exists"));
                }
                self.check_money(*money)?;
            }
            C::SetAccess { a, b, .. } => {
                self.market(*a)?;
                self.market(*b)?;
                if a == b {
                    return Err(invalid("a market cannot link to itself"));
                }
            }
            C::SetMoney { market, money } => {
                self.market(*market)?;
                self.check_money(*money)?;
            }
            C::Seed {
                market,
                commodity,
                amount,
            } => {
                self.market(*market)?;
                self.commodity(*commodity)?;
                check_units(*amount)?;
                if u128::from(self.stock(*market, *commodity)) + u128::from(*amount)
                    > u128::from(MAX_UNITS)
                {
                    return Err(invalid("stock out of range"));
                }
            }
            C::Supply(o) => {
                self.market(o.market)?;
                self.commodity(o.commodity)?;
                check_units(o.amount)?;
                let ordered: u128 = self
                    .supply
                    .iter()
                    .filter(|x| x.market == o.market && x.commodity == o.commodity)
                    .map(|x| u128::from(x.amount))
                    .sum();
                if u128::from(self.stock(o.market, o.commodity)) + ordered + u128::from(o.amount)
                    > u128::from(MAX_UNITS)
                {
                    return Err(invalid("supply out of range"));
                }
            }
            C::Demand(o) => {
                self.market(o.market)?;
                self.commodity(o.commodity)?;
                check_units(o.amount)?;
                let ordered: u128 = self
                    .demand
                    .iter()
                    .filter(|x| x.market == o.market && x.commodity == o.commodity)
                    .map(|x| u128::from(x.amount))
                    .sum();
                if ordered + u128::from(o.amount) > u128::from(MAX_UNITS) {
                    return Err(invalid("demand out of range"));
                }
            }
            C::Ship {
                from,
                to,
                commodity,
                amount,
            } => {
                let sender = self.market(*from)?;
                self.market(*to)?;
                self.commodity(*commodity)?;
                check_units(*amount)?;
                if from == to {
                    return Err(invalid("sender and receiver must differ"));
                }
                if !sender.access.contains(to) {
                    return Err(conflict("no market access between the markets"));
                }
                if self.stock(*from, *commodity) < *amount {
                    return Err(conflict("the sender has less stock"));
                }
                if u128::from(self.stock(*to, *commodity)) + u128::from(*amount)
                    > u128::from(MAX_UNITS)
                {
                    return Err(invalid("receiver stock out of range"));
                }
            }
            C::ClearPeriod => {
                if !YEAR_RANGE.contains(&next_period(self.period).0) {
                    return Err(invalid("year out of range"));
                }
            }
            C::SetMode { reason, .. } => check_text(reason)?,
            C::SetStart((year, month)) => {
                if !YEAR_RANGE.contains(year) || !(1..=12).contains(month) {
                    return Err(invalid("year out of range or month not 1..=12"));
                }
                if !self.markets.is_empty() || !self.balances.is_empty() {
                    return Err(conflict("the start is fixed once markets exist"));
                }
            }
            C::SetNumeraire(c) => {
                self.commodity(*c)?;
            }
        }
        Ok(())
    }

    fn check_money(&self, money: bool) -> Result<(), CommandError> {
        if money && self.mode == Mode::Realism && self.period.0 < MONEY_FROM_YEAR {
            return Err(conflict(
                "realism mode: money markets only from 650 BC; use barter",
            ));
        }
        Ok(())
    }

    /// Validates and applies a command.
    pub fn execute(&mut self, c: &MarketCommand) -> Result<Vec<MarketEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &MarketCommand) -> Vec<MarketEvent> {
        use MarketCommand as C;
        let mut ev = Vec::new();
        match cmd {
            C::AddCommodity {
                id,
                name,
                category,
                unit,
                base_price,
                basket_weight,
            } => {
                self.commodities.insert(
                    *id,
                    Commodity {
                        id: *id,
                        name: name.clone(),
                        category: *category,
                        unit: unit.clone(),
                        base_price: *base_price,
                        basket_weight: *basket_weight,
                        substitute: 0,
                        substitution_bp: 0,
                    },
                );
                ev.push(MarketEvent::Commodity(*id));
            }
            C::SetSubstitute {
                commodity,
                substitute,
                share_bp,
            } => {
                if let Some(c) = self.commodities.get_mut(commodity) {
                    c.substitute = *substitute;
                    c.substitution_bp = if *substitute == 0 { 0 } else { *share_bp };
                }
                ev.push(MarketEvent::Commodity(*commodity));
            }
            C::AddMarket {
                id,
                name,
                polity,
                money,
            } => {
                self.markets.insert(
                    *id,
                    Market {
                        id: *id,
                        name: name.clone(),
                        polity: *polity,
                        money: *money,
                        access: BTreeSet::new(),
                    },
                );
                ev.push(MarketEvent::Market(*id));
            }
            C::SetAccess { a, b, open } => {
                for (x, y) in [(a, b), (b, a)] {
                    if let Some(m) = self.markets.get_mut(x) {
                        if *open {
                            m.access.insert(*y);
                        } else {
                            m.access.remove(y);
                        }
                    }
                }
                ev.push(MarketEvent::Market(*a));
                ev.push(MarketEvent::Market(*b));
            }
            C::SetMoney { market, money } => {
                if let Some(m) = self.markets.get_mut(market) {
                    m.money = *money;
                }
                ev.push(MarketEvent::Market(*market));
            }
            C::Seed {
                market,
                commodity,
                amount,
            } => {
                self.balance(*market, *commodity).seeded += amount;
                self.inventory(*market, *commodity).stock += amount;
                ev.push(MarketEvent::Inventory(*market, *commodity));
            }
            C::Supply(o) => {
                self.balance(o.market, o.commodity);
                self.supply.push(*o);
                ev.push(MarketEvent::Inventory(o.market, o.commodity));
            }
            C::Demand(o) => {
                self.balance(o.market, o.commodity);
                self.demand.push(*o);
                ev.push(MarketEvent::Inventory(o.market, o.commodity));
            }
            C::Ship {
                from,
                to,
                commodity,
                amount,
            } => {
                self.balance(*from, *commodity).shipped_out += amount;
                self.balance(*to, *commodity).shipped_in += amount;
                self.inventory(*from, *commodity).stock -= amount;
                self.inventory(*to, *commodity).stock += amount;
                ev.push(MarketEvent::Shipped(*from, *to, *commodity, *amount));
            }
            C::ClearPeriod => {
                self.clear(&mut ev);
            }
            C::SetMode { mode, reason } => {
                self.mode = *mode;
                self.mode_log.push(reason.clone());
                ev.push(MarketEvent::Mode(*mode));
            }
            C::SetStart(p) => {
                self.period = *p;
                ev.push(MarketEvent::Cleared(*p));
            }
            C::SetNumeraire(c) => {
                self.numeraire = *c;
                ev.push(MarketEvent::Commodity(*c));
            }
        }
        ev
    }

    fn clear(&mut self, ev: &mut Vec<MarketEvent>) {
        let period = self.period;
        let markets: Vec<MarketId> = self.markets.keys().copied().collect();
        let commodities: Vec<CommodityId> = self.commodities.keys().copied().collect();
        for &m in &markets {
            // Orders of this market by commodity.
            let mut supply: BTreeMap<CommodityId, [u64; 2]> = BTreeMap::new();
            let mut demand: BTreeMap<CommodityId, [u64; CONSUMERS]> = BTreeMap::new();
            for o in self.supply.iter().filter(|o| o.market == m) {
                supply.entry(o.commodity).or_default()[o.source as usize] += o.amount;
            }
            for o in self.demand.iter().filter(|o| o.market == m) {
                demand.entry(o.commodity).or_default()[o.consumer as usize] += o.amount;
            }
            let touched: BTreeSet<CommodityId> = commodities
                .iter()
                .copied()
                .filter(|c| {
                    self.inventories.contains_key(&(m, *c))
                        || supply.contains_key(c)
                        || demand.contains_key(c)
                })
                .collect();
            for &c in &touched {
                self.balance(m, c);
            }
            // Available units and demand per commodity.
            let mut avail: BTreeMap<CommodityId, u64> = BTreeMap::new();
            let mut want: BTreeMap<CommodityId, [u64; CONSUMERS]> = BTreeMap::new();
            for &c in &touched {
                let s = supply.get(&c).copied().unwrap_or_default();
                avail.insert(c, self.stock(m, c) + s[0] + s[1]);
                want.insert(c, demand.get(&c).copied().unwrap_or_default());
            }
            // Substitution: one level, in commodity id order.
            let mut moved: BTreeMap<CommodityId, i64> = BTreeMap::new();
            for &c in &touched {
                let com = &self.commodities[&c];
                let sub = com.substitute;
                if sub == 0 || !touched.contains(&sub) {
                    continue;
                }
                let need: u64 = want[&c].iter().sum();
                let short = need.saturating_sub(avail[&c]);
                let sub_need: u64 = want[&sub].iter().sum();
                let spare = avail[&sub].saturating_sub(sub_need);
                let shift = (u128::from(short) * u128::from(com.substitution_bp) / 10_000) as u64;
                let shift = shift.min(spare);
                if shift == 0 {
                    continue;
                }
                // Move the shifted units consumer by consumer (deterministic split).
                let parts = apportion(shift, &want[&c]);
                let wc = want.get_mut(&c).expect("touched");
                for (i, p) in parts.iter().enumerate() {
                    wc[i] -= p;
                }
                let ws = want.get_mut(&sub).expect("touched");
                for (i, p) in parts.iter().enumerate() {
                    ws[i] += p;
                }
                *moved.entry(c).or_default() -= shift as i64;
                *moved.entry(sub).or_default() += shift as i64;
            }
            for &c in &touched {
                let base = self.commodities[&c].base_price;
                let s = supply.get(&c).copied().unwrap_or_default();
                let demanded: u64 = demand.get(&c).map_or(0, |d| d.iter().sum());
                let w = want[&c];
                let need: u64 = w.iter().sum();
                let available = avail[&c];
                let used = need.min(available);
                let split = apportion(used, &w);
                let unmet = need - used;
                let price = self.inventories[&(m, c)].price;
                let new_price = next_price(price, base, need, available);
                {
                    let inv = self.inventories.get_mut(&(m, c)).expect("touched");
                    inv.stock = available - used;
                    inv.previous_price = price;
                    inv.price = new_price;
                }
                let stock = self.stock(m, c);
                let b = self
                    .balances
                    .get_mut(&(period, (m, c)))
                    .expect("opened above");
                b.produced += s[SupplySource::Production as usize];
                b.imported += s[SupplySource::Import as usize];
                b.demanded += demanded;
                b.substituted += moved.get(&c).copied().unwrap_or(0);
                for (i, x) in split.iter().enumerate() {
                    b.consumed[i] += x;
                }
                b.unmet += unmet;
                b.closing = Some(stock);
                b.price = new_price;
                if unmet > 0 {
                    ev.push(MarketEvent::Shortage(m, c, unmet));
                }
            }
        }
        self.supply.clear();
        self.demand.clear();
        self.record_indices(period);
        self.period = next_period(period);
        // Open the balances of the new period for every inventory.
        let keys: Vec<(MarketId, CommodityId)> = self.inventories.keys().copied().collect();
        for (m, c) in keys {
            self.balance(m, c);
        }
        ev.push(MarketEvent::Cleared(self.period));
    }

    /// Basket cost of a market at current and at base prices.
    pub fn basket_cost(&self, market: MarketId) -> (i128, i128) {
        let mut now = 0i128;
        let mut base = 0i128;
        for c in self.commodities.values().filter(|c| c.basket_weight > 0) {
            let price = self
                .inventories
                .get(&(market, c.id))
                .map_or(c.base_price, |i| i.price);
            now += i128::from(price) * i128::from(c.basket_weight);
            base += i128::from(c.base_price) * i128::from(c.basket_weight);
        }
        (now, base)
    }

    fn index_of(now: i128, base: i128) -> i64 {
        if base == 0 {
            INDEX_BASE
        } else {
            (now * i128::from(INDEX_BASE) / base) as i64
        }
    }

    fn previous_index(&self, market: MarketId, polity: PolityRef) -> Option<i64> {
        self.indices
            .iter()
            .rev()
            .find(|i| i.market == market && i.polity == polity)
            .map(|i| i.index)
    }

    fn record_indices(&mut self, period: Period) {
        let mut by_polity: BTreeMap<PolityRef, (i128, i128)> = BTreeMap::new();
        let markets: Vec<(MarketId, PolityRef)> =
            self.markets.values().map(|m| (m.id, m.polity)).collect();
        let mut out = Vec::new();
        for (m, p) in markets {
            let (now, base) = self.basket_cost(m);
            let e = by_polity.entry(p).or_default();
            e.0 += now;
            e.1 += base;
            out.push((m, p, Self::index_of(now, base)));
        }
        for (p, (now, base)) in by_polity {
            out.push((0, p, Self::index_of(now, base)));
        }
        for (m, p, index) in out {
            let prev = self.previous_index(m, p).unwrap_or(INDEX_BASE);
            let inflation_bp = if prev == 0 {
                0
            } else {
                (i128::from(index - prev) * 10_000 / i128::from(prev)) as i64
            };
            self.indices.push(PriceIndex {
                period,
                market: m,
                polity: p,
                index,
                inflation_bp,
            });
        }
    }

    /// Latest price index of a market (0 with a polity for the aggregate).
    pub fn latest_index(&self, market: MarketId, polity: PolityRef) -> Option<PriceIndex> {
        self.indices
            .iter()
            .rev()
            .find(|i| i.market == market && i.polity == polity)
            .copied()
    }

    /// Last closed period (none before the first clearing).
    pub fn last_period(&self) -> Option<Period> {
        let (y, m) = self.period;
        let prev = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        self.balances
            .keys()
            .any(|(p, _)| *p == prev)
            .then_some(prev)
    }

    /// Commodity summaries of the given markets in commodity id order.
    pub fn summarise(&self, markets: &[MarketId]) -> Vec<CommoditySummary> {
        let last = self.last_period();
        let mut out = Vec::new();
        for c in self.commodities.keys() {
            let mut s = CommoditySummary {
                commodity: *c,
                ..CommoditySummary::default()
            };
            let mut weighted: i128 = 0;
            let mut prev_weighted: i128 = 0;
            let mut stock_sum: u128 = 0;
            let mut n = 0i128;
            let mut price_sum: i128 = 0;
            let mut prev_sum: i128 = 0;
            for m in markets {
                let Some(inv) = self.inventories.get(&(*m, *c)) else {
                    continue;
                };
                s.stock += inv.stock;
                stock_sum += u128::from(inv.stock);
                weighted += i128::from(inv.price) * i128::from(inv.stock);
                prev_weighted += i128::from(inv.previous_price) * i128::from(inv.stock);
                price_sum += i128::from(inv.price);
                prev_sum += i128::from(inv.previous_price);
                n += 1;
                s.supply += self
                    .supply
                    .iter()
                    .filter(|o| o.market == *m && o.commodity == *c)
                    .map(|o| o.amount)
                    .sum::<u64>();
                s.demand += self
                    .demand
                    .iter()
                    .filter(|o| o.market == *m && o.commodity == *c)
                    .map(|o| o.amount)
                    .sum::<u64>();
                if let Some(p) = last
                    && let Some(b) = self.balances.get(&(p, (*m, *c)))
                {
                    let l = &mut s.last;
                    l.opening += b.opening;
                    l.seeded += b.seeded;
                    l.produced += b.produced;
                    l.imported += b.imported;
                    l.shipped_in += b.shipped_in;
                    l.shipped_out += b.shipped_out;
                    l.demanded += b.demanded;
                    l.substituted += b.substituted;
                    for (x, y) in l.consumed.iter_mut().zip(b.consumed) {
                        *x += y;
                    }
                    l.unmet += b.unmet;
                    l.closing = Some(l.closing.unwrap_or(0) + b.closing.unwrap_or(0));
                }
            }
            if n == 0 {
                continue;
            }
            if stock_sum > 0 {
                s.price = (weighted / stock_sum as i128) as i64;
                s.previous_price = (prev_weighted / stock_sum as i128) as i64;
            } else {
                s.price = (price_sum / n) as i64;
                s.previous_price = (prev_sum / n) as i64;
            }
            s.last.price = s.price;
            out.push(s);
        }
        out
    }

    /// Markets of a polity in id order.
    pub fn markets_of(&self, polity: PolityRef) -> Vec<MarketId> {
        self.markets
            .values()
            .filter(|m| m.polity == polity)
            .map(|m| m.id)
            .collect()
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        for ((m, c), inv) in &self.inventories {
            if !self.markets.contains_key(m) || !self.commodities.contains_key(c) {
                e.push(format!("inventory {m}/{c}: unknown market or commodity"));
            }
            if inv.stock > MAX_UNITS {
                e.push(format!("inventory {m}/{c}: stock out of range"));
            }
            if let Some(com) = self.commodities.get(c) {
                let lo = (com.base_price / 10).max(1);
                let hi = com.base_price.saturating_mul(10).min(MAX_PRICE);
                if !(lo..=hi).contains(&inv.price) {
                    e.push(format!("inventory {m}/{c}: price outside its band"));
                }
                let cap = (inv.previous_price * MAX_STEP_BP / 10_000).max(1);
                if (inv.price - inv.previous_price).abs() > cap
                    && inv.previous_price >= lo
                    && inv.previous_price <= hi
                {
                    e.push(format!("inventory {m}/{c}: price step above the limit"));
                }
            }
        }
        for ((p, (m, c)), b) in &self.balances {
            if let Some(closing) = b.closing {
                if u128::from(closing) != b.expected_closing() {
                    e.push(format!("balance {p:?} {m}/{c}: closing does not match"));
                }
                if b.consumed_total() + b.unmet
                    != (b.demanded as i128 + b.substituted as i128) as u64
                {
                    e.push(format!("balance {p:?} {m}/{c}: demand does not match"));
                }
            } else if *p != self.period {
                e.push(format!("balance {p:?} {m}/{c}: past period left open"));
            } else if u128::from(self.stock(*m, *c))
                != u128::from(b.opening) + u128::from(b.seeded) + u128::from(b.shipped_in)
                    - u128::from(b.shipped_out)
            {
                e.push(format!("balance {p:?} {m}/{c}: open stock does not match"));
            }
        }
        for (id, m) in &self.markets {
            if *id != m.id || *id == 0 {
                e.push(format!("market {id}: id mismatch"));
            }
            for a in &m.access {
                if !self.markets.get(a).is_some_and(|x| x.access.contains(id)) {
                    e.push(format!("market {id}: access to {a} not symmetric"));
                }
            }
        }
        for (id, c) in &self.commodities {
            if *id != c.id || *id == 0 {
                e.push(format!("commodity {id}: id mismatch"));
            }
            if c.substitute != 0 && !self.commodities.contains_key(&c.substitute) {
                e.push(format!("commodity {id}: unknown substitute"));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &MarketQuery) -> MarketAnswer {
        match q {
            MarketQuery::Market(m) => MarketAnswer::Summary(self.summarise(&[*m])),
            MarketQuery::Polity(p) => MarketAnswer::Summary(self.summarise(&self.markets_of(*p))),
            MarketQuery::Check => MarketAnswer::Check(self.check()),
        }
    }
}

/// Seed fixture (game test data, not historical figures): six commodities
/// (grain with potatoes as substitute, coal, steel, textiles, wood), polity 1
/// with a capital and a rural money market linked by market access, polity 2
/// with a barter market; one cleared month with a grain shortage.
pub fn seed_fixture() -> MarketState {
    use MarketCommand as C;
    let mut s = MarketState::new();
    let run = |s: &mut MarketState, c: C| {
        s.execute(&c).expect("seed command");
    };
    for (id, name, category, unit, price, weight) in [
        (1, "Getreide", Category::Food, "t", 48, 300),
        (2, "Kohle", Category::Raw, "t", 32, 100),
        (3, "Stahl", Category::Intermediate, "t", 216, 0),
        (4, "Textilien", Category::Goods, "Ballen", 400, 20),
        (5, "Holz", Category::Raw, "fm", 20, 50),
        (6, "Kartoffeln", Category::Food, "t", 20, 100),
    ] {
        run(
            &mut s,
            C::AddCommodity {
                id,
                name: name.into(),
                category,
                unit: unit.into(),
                base_price: price,
                basket_weight: weight,
            },
        );
    }
    run(
        &mut s,
        C::SetSubstitute {
            commodity: 1,
            substitute: 6,
            share_bp: 5_000,
        },
    );
    for (id, name, polity, money) in [
        (1, "Hauptstadtmarkt", 1, true),
        (2, "Landmarkt", 1, true),
        (3, "Bergtal", 2, false),
    ] {
        run(
            &mut s,
            C::AddMarket {
                id,
                name: name.into(),
                polity,
                money,
            },
        );
    }
    run(
        &mut s,
        C::SetAccess {
            a: 1,
            b: 2,
            open: true,
        },
    );
    for (market, commodity, amount) in [
        (1, 1, 20_000),
        (1, 2, 8_000),
        (1, 3, 2_000),
        (1, 4, 500),
        (1, 6, 30_000),
        (2, 1, 40_000),
        (2, 5, 10_000),
        (3, 1, 5_000),
        (3, 5, 3_000),
    ] {
        run(
            &mut s,
            C::Seed {
                market,
                commodity,
                amount,
            },
        );
    }
    run(
        &mut s,
        C::Ship {
            from: 2,
            to: 1,
            commodity: 1,
            amount: 10_000,
        },
    );
    for (market, commodity, amount, source) in [
        (1, 2, 4_000, SupplySource::Production),
        (2, 1, 15_000, SupplySource::Production),
        (1, 4, 100, SupplySource::Import),
    ] {
        run(
            &mut s,
            C::Supply(SupplyOrder {
                market,
                commodity,
                amount,
                source,
            }),
        );
    }
    for (market, commodity, amount, consumer) in [
        (1, 1, 45_000, Consumer::Households),
        (1, 2, 6_000, Consumer::Industry),
        (1, 3, 1_000, Consumer::State),
        (1, 4, 300, Consumer::Households),
        (1, 6, 5_000, Consumer::Households),
        (2, 1, 20_000, Consumer::Households),
        (3, 1, 2_000, Consumer::Households),
        (3, 5, 1_000, Consumer::Households),
    ] {
        run(
            &mut s,
            C::Demand(DemandOrder {
                market,
                commodity,
                amount,
                consumer,
            }),
        );
    }
    run(&mut s, C::ClearPeriod);
    s
}

/// F-16 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct MarketDomain;

impl Domain for MarketDomain {
    const SCHEMA_ID: &'static str = "kod.market";
    const SCHEMA_VERSION: u32 = 1;
    type State = MarketState;
    type Command = MarketCommand;
    type Event = MarketEvent;
    type Query = MarketQuery;
    type Answer = MarketAnswer;

    fn validate(
        state: &MarketState,
        _actor: ActorId,
        c: &MarketCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut MarketState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &MarketCommand,
        events: &mut Vec<MarketEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &MarketState, q: &MarketQuery) -> MarketAnswer {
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

struct_codec!(Commodity {
    id,
    name,
    category,
    unit,
    base_price,
    basket_weight,
    substitute,
    substitution_bp
});
struct_codec!(Market {
    id,
    name,
    polity,
    money,
    access
});
struct_codec!(Inventory {
    stock,
    price,
    previous_price
});
struct_codec!(SupplyOrder {
    market,
    commodity,
    amount,
    source
});
struct_codec!(DemandOrder {
    market,
    commodity,
    amount,
    consumer
});
struct_codec!(PriceIndex {
    period,
    market,
    polity,
    index,
    inflation_bp
});
struct_codec!(MarketState {
    period,
    mode,
    commodities,
    markets,
    inventories,
    supply,
    demand,
    balances,
    indices,
    mode_log,
    numeraire
});

impl Encode for StockBalance {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.opening);
        enc.put(&self.seeded);
        enc.put(&self.produced);
        enc.put(&self.imported);
        enc.put(&self.shipped_in);
        enc.put(&self.shipped_out);
        enc.put(&self.demanded);
        enc.put(&self.substituted);
        for c in &self.consumed {
            enc.put(c);
        }
        enc.put(&self.unmet);
        enc.put(&self.closing);
        enc.put(&self.price);
    }
}

impl Decode for StockBalance {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            opening: dec.get()?,
            seeded: dec.get()?,
            produced: dec.get()?,
            imported: dec.get()?,
            shipped_in: dec.get()?,
            shipped_out: dec.get()?,
            demanded: dec.get()?,
            substituted: dec.get()?,
            consumed: [dec.get()?, dec.get()?, dec.get()?, dec.get()?],
            unmet: dec.get()?,
            closing: dec.get()?,
            price: dec.get()?,
        })
    }
}

impl Encode for MarketCommand {
    fn encode(&self, enc: &mut Encoder) {
        use MarketCommand as C;
        match self {
            C::AddCommodity {
                id,
                name,
                category,
                unit,
                base_price,
                basket_weight,
            } => {
                enc.put(&0u8);
                enc.put(id);
                enc.put(name);
                enc.put(category);
                enc.put(unit);
                enc.put(base_price);
                enc.put(basket_weight);
            }
            C::SetSubstitute {
                commodity,
                substitute,
                share_bp,
            } => {
                enc.put(&1u8);
                enc.put(commodity);
                enc.put(substitute);
                enc.put(share_bp);
            }
            C::AddMarket {
                id,
                name,
                polity,
                money,
            } => {
                enc.put(&2u8);
                enc.put(id);
                enc.put(name);
                enc.put(polity);
                enc.put(money);
            }
            C::SetAccess { a, b, open } => {
                enc.put(&3u8);
                enc.put(a);
                enc.put(b);
                enc.put(open);
            }
            C::SetMoney { market, money } => {
                enc.put(&4u8);
                enc.put(market);
                enc.put(money);
            }
            C::Seed {
                market,
                commodity,
                amount,
            } => {
                enc.put(&5u8);
                enc.put(market);
                enc.put(commodity);
                enc.put(amount);
            }
            C::Supply(o) => {
                enc.put(&6u8);
                enc.put(o);
            }
            C::Demand(o) => {
                enc.put(&7u8);
                enc.put(o);
            }
            C::Ship {
                from,
                to,
                commodity,
                amount,
            } => {
                enc.put(&8u8);
                enc.put(from);
                enc.put(to);
                enc.put(commodity);
                enc.put(amount);
            }
            C::ClearPeriod => enc.put(&9u8),
            C::SetMode { mode, reason } => {
                enc.put(&10u8);
                enc.put(mode);
                enc.put(reason);
            }
            C::SetStart(p) => {
                enc.put(&11u8);
                enc.put(p);
            }
            C::SetNumeraire(c) => {
                enc.put(&12u8);
                enc.put(c);
            }
        }
    }
}

impl Decode for MarketCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use MarketCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::AddCommodity {
                id: dec.get()?,
                name: dec.get()?,
                category: dec.get()?,
                unit: dec.get()?,
                base_price: dec.get()?,
                basket_weight: dec.get()?,
            },
            1 => C::SetSubstitute {
                commodity: dec.get()?,
                substitute: dec.get()?,
                share_bp: dec.get()?,
            },
            2 => C::AddMarket {
                id: dec.get()?,
                name: dec.get()?,
                polity: dec.get()?,
                money: dec.get()?,
            },
            3 => C::SetAccess {
                a: dec.get()?,
                b: dec.get()?,
                open: dec.get()?,
            },
            4 => C::SetMoney {
                market: dec.get()?,
                money: dec.get()?,
            },
            5 => C::Seed {
                market: dec.get()?,
                commodity: dec.get()?,
                amount: dec.get()?,
            },
            6 => C::Supply(dec.get()?),
            7 => C::Demand(dec.get()?),
            8 => C::Ship {
                from: dec.get()?,
                to: dec.get()?,
                commodity: dec.get()?,
                amount: dec.get()?,
            },
            9 => C::ClearPeriod,
            10 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
            },
            11 => C::SetStart(dec.get()?),
            12 => C::SetNumeraire(dec.get()?),
            _ => return Err(bad_tag("MarketCommand", tag)),
        })
    }
}

impl Encode for MarketEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Commodity(c) => {
                enc.put(&0u8);
                enc.put(c);
            }
            Self::Market(m) => {
                enc.put(&1u8);
                enc.put(m);
            }
            Self::Inventory(m, c) => {
                enc.put(&2u8);
                enc.put(m);
                enc.put(c);
            }
            Self::Shipped(a, b, c, n) => {
                enc.put(&3u8);
                enc.put(a);
                enc.put(b);
                enc.put(c);
                enc.put(n);
            }
            Self::Shortage(m, c, n) => {
                enc.put(&4u8);
                enc.put(m);
                enc.put(c);
                enc.put(n);
            }
            Self::Cleared(p) => {
                enc.put(&5u8);
                enc.put(p);
            }
            Self::Mode(m) => {
                enc.put(&6u8);
                enc.put(m);
            }
        }
    }
}

impl Decode for MarketEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Commodity(dec.get()?),
            1 => Self::Market(dec.get()?),
            2 => Self::Inventory(dec.get()?, dec.get()?),
            3 => Self::Shipped(dec.get()?, dec.get()?, dec.get()?, dec.get()?),
            4 => Self::Shortage(dec.get()?, dec.get()?, dec.get()?),
            5 => Self::Cleared(dec.get()?),
            6 => Self::Mode(dec.get()?),
            _ => return Err(bad_tag("MarketEvent", tag)),
        })
    }
}
