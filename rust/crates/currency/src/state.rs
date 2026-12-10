use std::collections::{BTreeMap, BTreeSet};

use kod_core::{CommandError, Fixed, SimDate};

use crate::ledger::{Balances, MAX_AMOUNT};
use crate::*;

const ONE: i128 = Fixed::ONE.raw();
const MIN_MARKET_QUOTE: i128 = ONE / 10_000;
const MAX_MARKET_QUOTE: i128 = ONE * 10_000;
const MAX_RATE_BP: u16 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Bank {
    pub(crate) regime: MonetaryRegime,
    pub(crate) rate_bp: u16,
    pub(crate) market_quote: Fixed,
    pub(crate) last_supply: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Economy {
    pub(crate) period: Period,
    pub(crate) mode: Mode,
    pub(crate) currencies: BTreeMap<CurrencyCode, Currency>,
    pub(crate) banks: BTreeMap<CurrencyCode, Bank>,
    pub(crate) polities: BTreeMap<PolityRef, Option<CurrencyCode>>,
    pub(crate) payments: BTreeMap<PolityRef, BalanceOfPayments>,
    pub(crate) balances: Balances,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FxSettlement {
    pub(crate) paid_quote: Fixed,
    pub(crate) received_quote: Fixed,
    pub(crate) sale: Option<Booking>,
    pub(crate) purchase: Option<Booking>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JournalEntry {
    Posting {
        booking: Booking,
    },
    Transfer {
        paid: Booking,
        received: Booking,
        fx: Option<FxSettlement>,
    },
    Peg {
        period: Period,
        bank: CurrencyCode,
        anchor: Option<CurrencyCode>,
    },
}

impl JournalEntry {
    fn period(self) -> Period {
        match self {
            Self::Posting { booking } | Self::Transfer { paid: booking, .. } => booking.period,
            Self::Peg { period, .. } => period,
        }
    }

    fn bookings(self) -> impl Iterator<Item = Booking> {
        match self {
            Self::Posting { booking } => [Some(booking), None, None, None],
            Self::Transfer { paid, received, fx } => [
                Some(paid),
                Some(received),
                fx.and_then(|fx| fx.sale),
                fx.and_then(|fx| fx.purchase),
            ],
            Self::Peg { .. } => [None; 4],
        }
        .into_iter()
        .flatten()
    }
}

/// Authoritative state. Journal order is posting order and account balances
/// are reconstructed from the journal when loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyState {
    pub(crate) economy: Economy,
    pub(crate) entries: Vec<JournalEntry>,
    pub(crate) journal: Vec<Booking>,
}

impl CurrencyState {
    /// Create an empty scenario from the first month to settle.
    pub fn new(mode: Mode, period: Period) -> Result<Self, CommandError> {
        if !valid_period(period) {
            return Err(invalid("period"));
        }
        Ok(Self {
            economy: Economy {
                period,
                mode,
                currencies: BTreeMap::new(),
                banks: BTreeMap::new(),
                polities: BTreeMap::new(),
                payments: BTreeMap::new(),
                balances: Balances::default(),
            },
            entries: Vec::new(),
            journal: Vec::new(),
        })
    }

    /// Current period, open for settlement.
    pub fn period(&self) -> Period {
        self.economy.period
    }

    /// Scenario mode.
    pub fn mode(&self) -> Mode {
        self.economy.mode
    }

    /// Currency metadata.
    pub fn currency(&self, code: CurrencyCode) -> Option<&Currency> {
        self.economy.currencies.get(&code)
    }

    /// Registered currencies, ordered by currency code.
    pub fn currencies(&self) -> impl Iterator<Item = &Currency> {
        self.economy.currencies.values()
    }

    /// Whether a new or barter polity can adopt the registered currency.
    pub fn can_adopt(&self, polity: PolityRef, currency: CurrencyCode) -> bool {
        self.economy.check_adoption(polity, currency).is_ok()
    }

    /// Read-only central-bank view.
    pub fn bank(&self, currency: CurrencyCode) -> Option<CentralBank> {
        let bank = self.economy.banks.get(&currency)?;
        Some(CentralBank {
            currency,
            regime: bank.regime,
            policy_rate_bp: bank.rate_bp,
            money_supply: self.economy.supply(currency),
            circulation_inventory: self.economy.money(currency, Account::Circulation),
            reserves: self.economy.balances.reserves(currency),
            quote: self.quote(currency)?,
        })
    }

    /// Quote for a registered currency.
    pub fn quote(&self, currency: CurrencyCode) -> Option<FxQuote> {
        Some(FxQuote {
            currency,
            reference_per_unit: self.economy.price(currency).ok()?,
        })
    }

    /// Quote permission for a registered currency, or `None` if it is unknown.
    pub fn quote_permission(&self, currency: CurrencyCode) -> Option<Result<(), QuoteRestriction>> {
        let bank = self.economy.banks.get(&currency)?;
        Some(quote_permission(self.mode(), bank.regime))
    }

    /// Wallet balance in the given currency.
    pub fn balance(&self, polity: PolityRef, currency: CurrencyCode) -> Money {
        self.economy.money(currency, Account::Wallet { polity })
    }

    /// Regime, currency, balance and quote for a known polity.
    pub fn view(&self, polity: PolityRef) -> Option<CurrencyView> {
        let currency = *self.economy.polities.get(&polity)?;
        Some(CurrencyView {
            polity,
            currency,
            regime: currency.map_or(MonetaryRegime::Barter, |code| {
                self.economy.banks[&code].regime
            }),
            balance: currency.map_or(0, |code| self.balance(polity, code)),
            quote: currency.and_then(|code| self.quote(code)),
        })
    }

    /// Last month of monetary settlement for the polity, if present.
    pub fn payments(&self, polity: PolityRef) -> Option<BalanceOfPayments> {
        self.economy.payments.get(&polity).copied()
    }

    /// Immutable double-entry journal.
    pub fn journal(&self) -> &[Booking] {
        &self.journal
    }

    /// Answer a domain query without changing the state.
    pub fn answer(&self, query: CurrencyQuery) -> CurrencyAnswer {
        match query {
            CurrencyQuery::Currency(code) => CurrencyAnswer::Currency(self.currency(code).cloned()),
            CurrencyQuery::Bank(code) => CurrencyAnswer::Bank(self.bank(code)),
            CurrencyQuery::Polity(polity) => CurrencyAnswer::Polity(self.view(polity)),
            CurrencyQuery::Payments(polity) => CurrencyAnswer::Payments(self.payments(polity)),
        }
    }

    /// Validate the complete transaction, including all resulting postings.
    pub fn validate(&self, command: &CurrencyCommand) -> Result<(), CommandError> {
        self.plan(command).map(|_| ())
    }

    /// Run a transaction. All changes and events commit together.
    pub fn execute(
        &mut self,
        command: &CurrencyCommand,
    ) -> Result<Vec<CurrencyEvent>, CommandError> {
        let transaction = self.plan(command)?;
        self.economy = transaction.economy;
        self.journal.extend(
            transaction
                .entries
                .iter()
                .flat_map(|entry| entry.bookings()),
        );
        self.entries.extend(transaction.entries);
        Ok(transaction.events)
    }

    fn plan(&self, command: &CurrencyCommand) -> Result<Transaction, CommandError> {
        let mut transaction = Transaction {
            economy: self.economy.clone(),
            entries: Vec::new(),
            events: Vec::new(),
        };
        transaction.apply(command)?;
        Ok(transaction)
    }

    /// Report a violated state invariant. Also run on canonical decoding.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.checked_balances()? != self.economy.balances
            || self
                .entries
                .iter()
                .flat_map(|entry| entry.bookings())
                .ne(self.journal.iter().copied())
        {
            return Err("journal does not reconcile");
        }
        Ok(())
    }

    fn checked_balances(&self) -> Result<Balances, &'static str> {
        let economy = &self.economy;
        let (balances, interventions) = self.replay_journal()?;
        if !valid_period(economy.period)
            || economy.banks.len() != economy.currencies.len()
            || economy.polities.iter().any(|(polity, currency)| {
                *polity == 0 || currency.is_some_and(|code| !economy.banks.contains_key(&code))
            })
        {
            return Err("currency state metadata");
        }
        for (&code, currency) in &economy.currencies {
            if currency.code != code || !valid_currency(currency) {
                return Err("currency metadata");
            }
            let bank = economy.banks.get(&code).ok_or("missing central bank")?;
            if !market_quote(bank.market_quote)
                || bank.rate_bp > MAX_RATE_BP
                || !(0..=MAX_AMOUNT).contains(&bank.last_supply)
                || economy.check_regime(&balances, code, bank.regime).is_err()
                || !valid_membership(bank.regime, economy.members(code).count())
                || backed_supply(&balances, code, bank.regime)
                    .map_err(|_| "metal backing")?
                    .is_some_and(|supply| {
                        supply
                            != -balances
                                .get(Unit::Currency { currency: code }, Account::MonetaryBase)
                    })
            {
                return Err("central bank invariant");
            }
        }
        let mut recorded = BTreeMap::new();
        for (&polity, row) in &economy.payments {
            if !valid_period(row.period)
                || next_period(row.period) != Some(economy.period)
                || !economy.polities.contains_key(&polity)
                || !economy.banks.contains_key(&row.currency)
                || row.total() != 0
                || !bounded(row.trade_balance)
                || !bounded(row.reported_capital)
                || !bounded(row.reserve_change)
                || (row.reserve_change != 0
                    && (row.reserve_change.signum()
                        != -(row.trade_balance + row.reported_capital).signum()
                        || row.reserve_change.abs()
                            > (row.trade_balance + row.reported_capital).abs()))
            {
                return Err("balance of payments invariant");
            }
            if row.reserve_change != 0 {
                recorded.insert((polity, row.currency), row.reserve_change);
            }
        }
        if recorded != interventions {
            return Err("reserve movement does not reconcile");
        }
        Ok(balances)
    }

    pub(crate) fn rebuild_balances(&mut self) -> Result<(), &'static str> {
        self.economy.balances = self.checked_balances()?;
        self.journal = self
            .entries
            .iter()
            .flat_map(|entry| entry.bookings())
            .collect();
        Ok(())
    }

    fn replay_journal(&self) -> Result<(Balances, Interventions), &'static str> {
        let economy = &self.economy;
        let mut balances = Balances::default();
        let mut period = None;
        let mut pegs = BTreeMap::new();
        let mut interventions = BTreeMap::new();
        for &entry in &self.entries {
            let date = entry.period();
            if !valid_period(date)
                || date > economy.period
                || period.is_some_and(|last| last > date)
            {
                return Err("journal date");
            }
            period = Some(date);
            match entry {
                JournalEntry::Peg { bank, anchor, .. } => {
                    if let Some(anchor) = anchor {
                        let asset = ReserveAsset::ForeignExchange { currency: anchor };
                        economy
                            .check_asset(bank, asset)
                            .map_err(|_| "journal peg anchor")?;
                        if pegs.contains_key(&anchor)
                            || pegs.values().any(|&active_anchor| active_anchor == bank)
                            || pegs.get(&bank) == Some(&anchor)
                            || balances.get(Unit::Reference, Account::Reserve { bank, asset }) == 0
                        {
                            return Err("journal peg adoption");
                        }
                        pegs.insert(bank, anchor);
                    } else if pegs.remove(&bank).is_none() {
                        return Err("journal peg removal");
                    }
                }
                JournalEntry::Transfer { paid, received, fx } => {
                    check_transfer(paid, received, fx, &pegs)?;
                }
                JournalEntry::Posting { booking } => match booking.kind {
                    BookingKind::Exchange | BookingKind::Reform | BookingKind::ExchangeReserve => {
                        return Err("ungrouped currency transfer");
                    }
                    BookingKind::Intervention { polity } => {
                        if !(1..=MAX_AMOUNT).contains(&booking.amount) {
                            return Err("journal intervention amount");
                        }
                        let (bank, asset, movement) = booking
                            .reserve_movement()
                            .ok_or("journal intervention accounts")?;
                        let ReserveAsset::ForeignExchange { currency: anchor } = asset else {
                            return Err("journal intervention asset");
                        };
                        if pegs.get(&bank) != Some(&anchor)
                            || balances.get(Unit::Reference, Account::Reserve { bank, asset }) == 0
                            || date == economy.period
                            || !economy.polities.contains_key(&polity)
                        {
                            return Err("journal intervention");
                        }
                        if next_period(date) == Some(economy.period)
                            && interventions.insert((polity, bank), -movement).is_some()
                        {
                            return Err("duplicate intervention");
                        }
                    }
                    _ => {}
                },
            }
            for booking in entry.bookings() {
                if let Unit::Currency { currency } = booking.unit
                    && !economy.banks.contains_key(&currency)
                {
                    return Err("journal currency");
                }
                for account in [booking.debit, booking.credit] {
                    if let Account::Wallet { polity } = account
                        && !economy.polities.contains_key(&polity)
                    {
                        return Err("journal wallet");
                    }
                }
                balances
                    .post(booking)
                    .map_err(|_| "invalid journal posting")?;
                if let Some((bank, asset, _)) = booking.reserve_movement() {
                    economy
                        .check_asset(bank, asset)
                        .map_err(|_| "journal reserve asset")?;
                }
            }
        }
        if economy
            .banks
            .iter()
            .any(|(bank, state)| pegs.get(bank).copied() != peg_anchor(state.regime))
        {
            return Err("journal peg state");
        }
        Ok((balances, interventions))
    }
}

type Interventions = BTreeMap<(PolityRef, CurrencyCode), Money>;

fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.into())
}

fn conflict(what: &str) -> CommandError {
    CommandError::Conflict(what.into())
}

fn unknown(what: &str) -> CommandError {
    CommandError::UnknownTarget(what.into())
}

fn valid_period((year, month): Period) -> bool {
    SimDate::new(year, month, 1).is_some()
}

pub(crate) fn next_period((year, month): Period) -> Option<Period> {
    let next = if month == 12 {
        (year.checked_add(1)?, 1)
    } else {
        (year, month.checked_add(1)?)
    };
    valid_period(next).then_some(next)
}

fn valid_text(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 120 && !text.chars().any(char::is_control)
}

fn valid_currency(currency: &Currency) -> bool {
    valid_text(&currency.name)
        && !currency.denominations.is_empty()
        && currency.denominations.len() <= 64
        && currency.denominations.iter().all(|(value, denomination)| {
            (1..=MAX_AMOUNT).contains(value)
                && match denomination {
                    Denomination::Coin => true,
                    Denomination::Banknote { design } => {
                        valid_text(&design.obverse) && valid_text(&design.reverse)
                    }
                }
        })
}

fn bounded(amount: Money) -> bool {
    (-MAX_AMOUNT..=MAX_AMOUNT).contains(&amount)
}

fn market_quote(price: Fixed) -> bool {
    (MIN_MARKET_QUOTE..=MAX_MARKET_QUOTE).contains(&price.raw())
}

fn valid_membership(regime: MonetaryRegime, members: usize) -> bool {
    if regime == MonetaryRegime::Union {
        members >= 2
    } else {
        members <= 1
    }
}

fn metallic(regime: MonetaryRegime) -> Option<(ReserveAsset, u32)> {
    match regime {
        MonetaryRegime::Metal {
            asset,
            units_per_reserve,
        } => Some((asset, units_per_reserve)),
        MonetaryRegime::GoldStandard { units_per_reserve } => {
            Some((ReserveAsset::Gold, units_per_reserve))
        }
        _ => None,
    }
}

/// Whether the regime permits manual adjustments to its money supply.
pub fn supply_adjustable(regime: MonetaryRegime) -> bool {
    metallic(regime).is_none()
}

fn quote_permission(mode: Mode, regime: MonetaryRegime) -> Result<(), QuoteRestriction> {
    if mode == Mode::Realism {
        return Err(QuoteRestriction::Realism);
    }
    if metallic(regime).is_some() || matches!(regime, MonetaryRegime::Peg { .. }) {
        return Err(QuoteRestriction::RegimeParity);
    }
    Ok(())
}

fn metallic_policy(mode: Mode, requested: MonetaryRegime, market: Fixed) -> MonetaryRegime {
    if mode != Mode::Realism || metallic(requested).is_none() {
        return requested;
    }
    // The integer parity is the rounded reciprocal of the independent quote,
    // within the range supported by the reserve accounting.
    let units_per_reserve = ((ONE + market.raw() / 2) / market.raw()).clamp(1, 10_000) as u32;
    match requested {
        MonetaryRegime::Metal { asset, .. } => MonetaryRegime::Metal {
            asset,
            units_per_reserve,
        },
        MonetaryRegime::GoldStandard { .. } => MonetaryRegime::GoldStandard { units_per_reserve },
        _ => requested,
    }
}

impl Economy {
    fn lookup(&self, code: CurrencyCode) -> Result<&Bank, CommandError> {
        self.banks.get(&code).ok_or_else(|| unknown(code.as_str()))
    }

    fn domestic(&self, polity: PolityRef) -> Result<CurrencyCode, CommandError> {
        self.polities
            .get(&polity)
            .ok_or_else(|| unknown("polity"))?
            .ok_or_else(|| conflict("barter economy"))
    }

    fn members(&self, code: CurrencyCode) -> impl Iterator<Item = PolityRef> + '_ {
        self.polities
            .iter()
            .filter_map(move |(&polity, &currency)| (currency == Some(code)).then_some(polity))
    }

    fn ensure_vacancy(&self, currency: CurrencyCode, occupied: &str) -> Result<(), CommandError> {
        let bank = self.lookup(currency)?;
        if bank.regime != MonetaryRegime::Union && self.members(currency).next().is_some() {
            return Err(conflict(occupied));
        }
        Ok(())
    }

    fn check_adoption(
        &self,
        polity: PolityRef,
        currency: CurrencyCode,
    ) -> Result<(), CommandError> {
        if self.polities.get(&polity).is_some_and(Option::is_some) {
            return Err(conflict("existing currency requires reform"));
        }
        self.ensure_vacancy(currency, "use FormUnion to share a currency")?;
        if polity == 0 {
            return Err(invalid("polity ID"));
        }
        Ok(())
    }

    fn price(&self, code: CurrencyCode) -> Result<Fixed, CommandError> {
        let bank = self.lookup(code)?;
        if let MonetaryRegime::Peg {
            anchor,
            anchor_per_unit,
        } = bank.regime
        {
            let anchor = self.lookup(anchor)?;
            if matches!(anchor.regime, MonetaryRegime::Peg { .. }) {
                return Err(conflict("pegged anchor"));
            }
            return Ok(Fixed::from_raw(
                price_without_peg(anchor).raw() * anchor_per_unit.raw() / ONE,
            ));
        }
        Ok(price_without_peg(bank))
    }

    fn money(&self, currency: CurrencyCode, account: Account) -> Money {
        self.balances.get(Unit::Currency { currency }, account)
    }

    fn supply(&self, code: CurrencyCode) -> Money {
        -self.money(code, Account::MonetaryBase)
    }

    fn reserve(&self, bank: CurrencyCode, asset: ReserveAsset) -> Money {
        self.balances
            .get(Unit::Reference, Account::Reserve { bank, asset })
    }

    fn check_asset(&self, bank: CurrencyCode, asset: ReserveAsset) -> Result<(), CommandError> {
        self.lookup(bank)?;
        if let ReserveAsset::ForeignExchange { currency } = asset {
            self.lookup(currency)?;
            if currency == bank {
                return Err(invalid("reserve must be foreign currency"));
            }
        }
        Ok(())
    }

    fn check_regime(
        &self,
        balances: &Balances,
        code: CurrencyCode,
        regime: MonetaryRegime,
    ) -> Result<(), CommandError> {
        if !regime.available(self.mode, self.period.0) {
            return Err(conflict("regime unavailable in this era"));
        }
        match regime {
            MonetaryRegime::Barter => return Err(invalid("barter is a polity regime")),
            MonetaryRegime::Commodity { commodity: 0 } => return Err(invalid("commodity ID")),
            MonetaryRegime::Peg {
                anchor,
                anchor_per_unit,
            } => {
                let anchor_bank = self.lookup(anchor)?;
                if anchor == code || !market_quote(anchor_per_unit)
                    || matches!(anchor_bank.regime, MonetaryRegime::Peg { .. })
                    || self.banks.values().any(|bank| {
                        matches!(bank.regime, MonetaryRegime::Peg { anchor, .. } if anchor == code)
                    })
                {
                    return Err(invalid("peg anchor or parity"));
                }
                if balances.get(
                    Unit::Reference,
                    Account::Reserve {
                        bank: code,
                        asset: ReserveAsset::ForeignExchange { currency: anchor },
                    },
                ) == 0
                {
                    return Err(conflict("peg requires anchor-currency reserves"));
                }
            }
            _ => {}
        }
        if let Some((asset, parity)) = metallic(regime)
            && (!matches!(asset, ReserveAsset::Gold | ReserveAsset::Silver)
                || !(1..=10_000).contains(&parity))
        {
            return Err(invalid("metal or parity"));
        }
        Ok(())
    }
}

fn backed_supply(
    balances: &Balances,
    bank: CurrencyCode,
    regime: MonetaryRegime,
) -> Result<Option<Money>, CommandError> {
    metallic(regime)
        .map(|(asset, parity)| {
            let reserves = balances.get(Unit::Reference, Account::Reserve { bank, asset });
            checked_amount(i128::from(reserves) * i128::from(parity))
        })
        .transpose()
}

fn price_without_peg(bank: &Bank) -> Fixed {
    metallic(bank.regime).map_or(bank.market_quote, |(_, parity)| {
        Fixed::from_raw(ONE / i128::from(parity))
    })
}

fn checked_amount(amount: i128) -> Result<Money, CommandError> {
    if (0..=i128::from(MAX_AMOUNT)).contains(&amount) {
        Ok(amount as Money)
    } else {
        Err(conflict("monetary limit"))
    }
}

struct Transaction {
    economy: Economy,
    entries: Vec<JournalEntry>,
    events: Vec<CurrencyEvent>,
}

impl Transaction {
    fn apply(&mut self, command: &CurrencyCommand) -> Result<(), CommandError> {
        use CurrencyCommand as C;

        let prior_quotes: BTreeMap<_, _> = self
            .economy
            .banks
            .keys()
            .map(|&code| (code, self.economy.price(code).expect("valid bank")))
            .collect();

        match command {
            C::Define { currency, regime } => self.define(currency, *regime)?,
            C::Adopt { polity, currency } => {
                self.economy.check_adoption(*polity, *currency)?;
                self.assign(*polity, Some(*currency))?;
            }
            C::AdoptBarter { polity } => self.assign(*polity, None)?,
            C::SetRegime { currency, regime } => {
                let bank = self.economy.lookup(*currency)?;
                let old_regime = bank.regime;
                let mut regime = metallic_policy(self.economy.mode, *regime, bank.market_quote);
                if !valid_membership(regime, self.economy.members(*currency).count()) {
                    return Err(conflict(
                        "use currency union or reform for shared currencies",
                    ));
                }
                if self.economy.mode == Mode::Realism
                    && let MonetaryRegime::Peg { anchor, .. } = regime
                {
                    if peg_anchor(old_regime) == Some(anchor) {
                        return Ok(());
                    }
                    let domestic = bank.market_quote;
                    let reference = self.economy.price(anchor)?;
                    regime = MonetaryRegime::Peg {
                        anchor,
                        anchor_per_unit: Fixed::from_raw(domestic.raw() * ONE / reference.raw()),
                    };
                }
                if old_regime != regime {
                    self.change_regime(*currency, regime)?;
                }
            }
            C::SetPolicyRate { currency, rate_bp } => {
                if *rate_bp > MAX_RATE_BP {
                    return Err(invalid("policy rate"));
                }
                self.economy.lookup(*currency)?;
                self.economy.banks.get_mut(currency).unwrap().rate_bp = *rate_bp;
                self.bank_changed(*currency);
            }
            C::SetReserve {
                currency,
                asset,
                amount,
            } => self.set_reserve(*currency, *asset, *amount)?,
            C::AdjustSupply { currency, change } => {
                if !supply_adjustable(self.economy.lookup(*currency)?.regime) {
                    return Err(conflict("money supply follows backing metal"));
                }
                self.adjust_supply(*currency, *change)?;
                self.bank_changed(*currency);
            }
            C::Allocate { polity, amount } => {
                let currency = self.economy.domestic(*polity)?;
                self.post(
                    Unit::Currency { currency },
                    BookingKind::Allocation,
                    Account::Wallet { polity: *polity },
                    Account::Circulation,
                    *amount,
                )?;
                self.bank_changed(currency);
            }
            C::SetQuote { quote } => {
                let bank = self.economy.lookup(quote.currency)?;
                match quote_permission(self.economy.mode, bank.regime) {
                    Ok(()) => {}
                    Err(QuoteRestriction::Realism) => return Err(CommandError::Unauthorized),
                    Err(QuoteRestriction::RegimeParity) => {
                        return Err(conflict("regime sets parity"));
                    }
                }
                if !market_quote(quote.reference_per_unit) {
                    return Err(invalid("FX quote"));
                }
                self.economy
                    .banks
                    .get_mut(&quote.currency)
                    .unwrap()
                    .market_quote = quote.reference_per_unit;
            }
            C::Exchange {
                polity,
                from,
                to,
                amount,
            } => self.exchange(*polity, *from, *to, *amount)?,
            C::Reform {
                polity,
                successor,
                successor_per_old,
            } => {
                if !market_quote(*successor_per_old) {
                    return Err(invalid("conversion rate"));
                }
                self.economy
                    .ensure_vacancy(*successor, "successor currency already in use")?;
                let from = self.economy.domestic(*polity)?;
                let amount = self
                    .economy
                    .money(from, Account::Wallet { polity: *polity });
                let receive = convert(amount, successor_per_old.raw(), ONE)?;
                self.reform(*polity, from, *successor, amount, receive)?;
            }
            C::FormUnion { currency, members } => self.form_union(*currency, members)?,
            C::AdvanceMonth { period, flows } => {
                if *period != self.economy.period {
                    return Err(conflict("month is not the open accounting period"));
                }
                self.advance_month(flows)?;
            }
        }

        for (code, previous) in prior_quotes {
            let quote = self.economy.price(code)?;
            if quote != previous {
                self.events.push(CurrencyEvent::QuoteChanged {
                    quote: FxQuote {
                        currency: code,
                        reference_per_unit: quote,
                    },
                });
            }
        }
        Ok(())
    }

    fn bank_changed(&mut self, currency: CurrencyCode) {
        self.events.push(CurrencyEvent::BankChanged { currency });
    }

    fn define(&mut self, currency: &Currency, regime: MonetaryRegime) -> Result<(), CommandError> {
        if self.economy.banks.contains_key(&currency.code) {
            return Err(conflict("currency code already registered"));
        }
        if !valid_currency(currency) {
            return Err(invalid("currency name, denominations or note design"));
        }
        if !valid_membership(regime, 0) {
            return Err(conflict("a union requires at least two member states"));
        }
        let regime = metallic_policy(self.economy.mode, regime, Fixed::ONE);
        self.economy
            .check_regime(&self.economy.balances, currency.code, regime)?;
        self.economy.banks.insert(
            currency.code,
            Bank {
                regime,
                rate_bp: 0,
                market_quote: Fixed::ONE,
                last_supply: 0,
            },
        );
        self.economy
            .currencies
            .insert(currency.code, currency.clone());
        self.bank_changed(currency.code);
        Ok(())
    }

    fn change_regime(
        &mut self,
        currency: CurrencyCode,
        regime: MonetaryRegime,
    ) -> Result<(), CommandError> {
        self.economy
            .check_regime(&self.economy.balances, currency, regime)?;
        let old_regime = self.economy.banks[&currency].regime;
        if let Some(supply) = backed_supply(&self.economy.balances, currency, regime)? {
            self.adjust_supply(currency, supply - self.economy.supply(currency))?;
        }
        let bank = self.economy.banks.get_mut(&currency).unwrap();
        bank.regime = regime;
        if peg_anchor(old_regime) != peg_anchor(regime) {
            self.entries.push(JournalEntry::Peg {
                period: self.economy.period,
                bank: currency,
                anchor: peg_anchor(regime),
            });
        }
        self.events
            .push(CurrencyEvent::RegimeChanged { currency, regime });
        Ok(())
    }

    fn assign(
        &mut self,
        polity: PolityRef,
        currency: Option<CurrencyCode>,
    ) -> Result<(), CommandError> {
        if polity == 0 {
            return Err(invalid("polity ID"));
        }
        if let Some(currency) = currency {
            self.economy.lookup(currency)?;
        }
        let old = self.economy.polities.insert(polity, currency).flatten();
        if let Some(old) = old
            && self.economy.banks[&old].regime == MonetaryRegime::Union
            && self.economy.members(old).count() < 2
        {
            self.change_regime(old, MonetaryRegime::Flexible)?;
        }
        self.events
            .push(CurrencyEvent::Adopted { polity, currency });
        Ok(())
    }

    fn post(
        &mut self,
        unit: Unit,
        kind: BookingKind,
        debit: Account,
        credit: Account,
        amount: Money,
    ) -> Result<(), CommandError> {
        let booking = Booking {
            period: self.economy.period,
            unit,
            kind,
            debit,
            credit,
            amount,
        };
        self.post_entry(JournalEntry::Posting { booking })
    }

    fn post_entry(&mut self, entry: JournalEntry) -> Result<(), CommandError> {
        for booking in entry.bookings() {
            self.economy.balances.post(booking)?;
        }
        self.entries.push(entry);
        Ok(())
    }

    fn adjust_supply(&mut self, currency: CurrencyCode, change: Money) -> Result<(), CommandError> {
        if !bounded(change) {
            return Err(invalid("supply change"));
        }
        self.post_change(
            Unit::Currency { currency },
            BookingKind::Supply,
            Account::Circulation,
            Account::MonetaryBase,
            change,
        )
    }

    fn post_change(
        &mut self,
        unit: Unit,
        kind: BookingKind,
        debit: Account,
        credit: Account,
        change: Money,
    ) -> Result<(), CommandError> {
        match change.cmp(&0) {
            std::cmp::Ordering::Greater => self.post(unit, kind, debit, credit, change),
            std::cmp::Ordering::Less => self.post(unit, kind, credit, debit, -change),
            std::cmp::Ordering::Equal => Ok(()),
        }
    }

    fn set_reserve(
        &mut self,
        currency: CurrencyCode,
        asset: ReserveAsset,
        amount: Money,
    ) -> Result<(), CommandError> {
        self.economy.check_asset(currency, asset)?;
        if !(0..=MAX_AMOUNT).contains(&amount) {
            return Err(invalid("reserve amount"));
        }
        let change = amount - self.economy.reserve(currency, asset);
        self.move_reserve(currency, asset, change, BookingKind::ReservePolicy)?;
        let regime = self.economy.banks[&currency].regime;
        if let Some(supply) = backed_supply(&self.economy.balances, currency, regime)? {
            self.adjust_supply(currency, supply - self.economy.supply(currency))?;
        }
        if let MonetaryRegime::Peg { anchor, .. } = regime
            && asset == (ReserveAsset::ForeignExchange { currency: anchor })
            && amount == 0
        {
            self.break_peg(currency)?;
        }
        self.bank_changed(currency);
        Ok(())
    }

    fn move_reserve(
        &mut self,
        bank: CurrencyCode,
        asset: ReserveAsset,
        delta: Money,
        kind: BookingKind,
    ) -> Result<(), CommandError> {
        self.post_change(
            Unit::Reference,
            kind,
            Account::Reserve { bank, asset },
            Account::ReserveCounterparty,
            delta,
        )
    }

    fn break_peg(&mut self, currency: CurrencyCode) -> Result<(), CommandError> {
        self.change_regime(currency, MonetaryRegime::Flexible)?;
        self.events.push(CurrencyEvent::PegBroken { currency });
        Ok(())
    }

    fn exchange(
        &mut self,
        polity: PolityRef,
        from: CurrencyCode,
        to: CurrencyCode,
        amount: Money,
    ) -> Result<(), CommandError> {
        self.economy.domestic(polity)?;
        if from == to || !(1..=MAX_AMOUNT).contains(&amount) {
            return Err(invalid("currency pair or FX amount"));
        }
        let paid_price = self.economy.price(from)?;
        let received_price = self.economy.price(to)?;
        let received = convert(amount, paid_price.raw(), received_price.raw())?;
        if received == 0 {
            return Err(conflict("FX conversion rounds to zero"));
        }
        let (paid, received_leg) = self.transfer_legs(
            polity,
            (from, amount),
            (to, received),
            BookingKind::Exchange,
        );
        let from_anchor = peg_anchor(self.economy.banks[&from].regime);
        let to_anchor = peg_anchor(self.economy.banks[&to].regime);
        let fx = fx_settlement(
            paid,
            received_leg,
            paid_price,
            received_price,
            from_anchor,
            to_anchor,
        )?;
        self.post_entry(JournalEntry::Transfer {
            paid,
            received: received_leg,
            fx: Some(fx),
        })?;
        for booking in [fx.sale, fx.purchase].into_iter().flatten() {
            let (bank, asset, _) = booking.reserve_movement().expect("FX reserve posting");
            self.bank_changed(bank);
            if self.economy.reserve(bank, asset) == 0 {
                self.break_peg(bank)?;
            }
        }
        self.events.push(CurrencyEvent::Exchanged {
            polity,
            from,
            to,
            paid: amount,
            received,
        });
        Ok(())
    }

    fn reform(
        &mut self,
        polity: PolityRef,
        from: CurrencyCode,
        to: CurrencyCode,
        paid: Money,
        received: Money,
    ) -> Result<(), CommandError> {
        if from == to {
            return Err(invalid("successor must differ from predecessor"));
        }
        self.economy.lookup(to)?;
        if paid > 0 {
            if received == 0 {
                return Err(conflict("redenomination rounds to zero"));
            }
            let (paid, received) =
                self.transfer_legs(polity, (from, paid), (to, received), BookingKind::Reform);
            self.post_entry(JournalEntry::Transfer {
                paid,
                received,
                fx: None,
            })?;
        }
        self.assign(polity, Some(to))?;
        self.events.push(CurrencyEvent::Reformed {
            polity,
            from,
            to,
            paid,
            received,
        });
        Ok(())
    }

    fn transfer_legs(
        &self,
        polity: PolityRef,
        (from, paid): (CurrencyCode, Money),
        (to, received): (CurrencyCode, Money),
        kind: BookingKind,
    ) -> (Booking, Booking) {
        let wallet = Account::Wallet { polity };
        (
            Booking {
                period: self.economy.period,
                unit: Unit::Currency { currency: from },
                kind,
                debit: Account::Circulation,
                credit: wallet,
                amount: paid,
            },
            Booking {
                period: self.economy.period,
                unit: Unit::Currency { currency: to },
                kind,
                debit: wallet,
                credit: Account::Circulation,
                amount: received,
            },
        )
    }

    fn form_union(
        &mut self,
        currency: CurrencyCode,
        members: &BTreeSet<PolityRef>,
    ) -> Result<(), CommandError> {
        let regime = self.economy.lookup(currency)?.regime;
        if !matches!(regime, MonetaryRegime::Flexible | MonetaryRegime::Union) || members.is_empty()
        {
            return Err(conflict(
                "union needs a flexible common currency and members",
            ));
        }
        let all: BTreeSet<_> = self
            .economy
            .members(currency)
            .chain(members.iter().copied())
            .collect();
        if all.len() < 2 {
            return Err(invalid("union requires at least two member states"));
        }
        if regime != MonetaryRegime::Union {
            self.change_regime(currency, MonetaryRegime::Union)?;
        }
        let union_price = self.economy.price(currency)?.raw();
        for &polity in members {
            let from = self.economy.domestic(polity)?;
            if from != currency {
                let paid = self.economy.money(from, Account::Wallet { polity });
                let received = convert(paid, self.economy.price(from)?.raw(), union_price)?;
                self.reform(polity, from, currency, paid, received)?;
            }
        }
        self.events.push(CurrencyEvent::UnionFormed {
            currency,
            members: all,
        });
        Ok(())
    }

    fn advance_month(
        &mut self,
        flows: &BTreeMap<PolityRef, ExternalFlows>,
    ) -> Result<(), CommandError> {
        let period = self.economy.period;
        let next = next_period(period).ok_or_else(|| conflict("end of calendar"))?;
        for (&polity, &flow) in flows {
            if !self.economy.polities.contains_key(&polity) {
                return Err(unknown("polity in international flows"));
            }
            if !bounded(flow.trade_balance) || !bounded(flow.capital_flow) {
                return Err(invalid("monthly flow"));
            }
            if self.economy.polities[&polity].is_none() && flow != ExternalFlows::default() {
                return Err(conflict("barter has no monetary flows"));
            }
        }

        let mut pressure = BTreeMap::<CurrencyCode, i128>::new();
        let mut payments = BTreeMap::new();
        let economies = self.economy.polities.clone();
        for (polity, currency) in economies {
            let Some(currency) = currency else { continue };
            let flow = flows.get(&polity).copied().unwrap_or_default();
            let net = flow.trade_balance + flow.capital_flow;
            let reserve_change = self.intervene(polity, currency, net)?;
            let uncleared = net + reserve_change;
            *pressure.entry(currency).or_default() += i128::from(uncleared);
            payments.insert(
                polity,
                BalanceOfPayments {
                    period,
                    currency,
                    trade_balance: flow.trade_balance,
                    reported_capital: flow.capital_flow,
                    settlement_capital: -uncleared,
                    reserve_change,
                },
            );
        }
        self.economy.payments = payments;

        for (&currency, bank) in &mut self.economy.banks {
            let supply = -self
                .economy
                .balances
                .get(Unit::Currency { currency }, Account::MonetaryBase);
            let regime = bank.regime;
            // Commodity money uses the fiat FX formula until commodity
            // market prices feed into currency settlement.
            if metallic(regime).is_none() {
                let net = pressure.get(&currency).copied().unwrap_or(0);
                let reserves = self
                    .economy
                    .balances
                    .reserves(currency)
                    .values()
                    .map(|&v| i128::from(v))
                    .sum();
                bank.market_quote = monthly_quote(
                    bank.market_quote,
                    net,
                    supply,
                    bank.last_supply,
                    bank.rate_bp,
                    reserves,
                );
            }
            bank.last_supply = supply;
        }

        self.economy.period = next;
        for currency in self.economy.banks.keys().copied().collect::<Vec<_>>() {
            if !self.economy.banks[&currency]
                .regime
                .available(self.economy.mode, next.0)
            {
                self.change_regime(currency, MonetaryRegime::Flexible)?;
            }
        }
        self.events.push(CurrencyEvent::MonthClosed { period });
        Ok(())
    }

    fn intervene(
        &mut self,
        polity: PolityRef,
        bank: CurrencyCode,
        net: Money,
    ) -> Result<Money, CommandError> {
        let MonetaryRegime::Peg { anchor, .. } = self.economy.banks[&bank].regime else {
            return Ok(0);
        };
        let asset = ReserveAsset::ForeignExchange { currency: anchor };
        let reserves = self.economy.reserve(bank, asset);
        let movement = net.clamp(-reserves, MAX_AMOUNT - reserves);
        if movement != 0 {
            self.move_reserve(bank, asset, movement, BookingKind::Intervention { polity })?;
            self.bank_changed(bank);
        }
        if reserves + movement == 0 {
            self.break_peg(bank)?;
        }
        Ok(-movement)
    }
}

fn peg_anchor(regime: MonetaryRegime) -> Option<CurrencyCode> {
    match regime {
        MonetaryRegime::Peg { anchor, .. } => Some(anchor),
        _ => None,
    }
}

fn check_transfer(
    paid: Booking,
    received: Booking,
    fx: Option<FxSettlement>,
    pegs: &BTreeMap<CurrencyCode, CurrencyCode>,
) -> Result<(), &'static str> {
    let (Unit::Currency { currency: from }, Unit::Currency { currency: to }) =
        (paid.unit, received.unit)
    else {
        return Err("transfer units");
    };
    let kind = if fx.is_some() {
        BookingKind::Exchange
    } else {
        BookingKind::Reform
    };
    if paid.period != received.period
        || from == to
        || paid.kind != kind
        || received.kind != kind
        || !(1..=MAX_AMOUNT).contains(&paid.amount)
        || !(1..=MAX_AMOUNT).contains(&received.amount)
        || paid.debit != Account::Circulation
        || received.credit != Account::Circulation
        || !matches!(paid.credit, Account::Wallet { .. })
        || paid.credit != received.debit
    {
        return Err("transfer legs");
    }
    if let Some(fx) = fx {
        // A peg can compound two quotes, each bounded by MAX_MARKET_QUOTE.
        let max = MAX_MARKET_QUOTE * MAX_MARKET_QUOTE / ONE;
        if !(1..=max).contains(&fx.paid_quote.raw())
            || !(1..=max).contains(&fx.received_quote.raw())
            || convert(paid.amount, fx.paid_quote.raw(), fx.received_quote.raw()).ok()
                != Some(received.amount)
            || fx_settlement(
                paid,
                received,
                fx.paid_quote,
                fx.received_quote,
                pegs.get(&from).copied(),
                pegs.get(&to).copied(),
            )
            .ok()
                != Some(fx)
        {
            return Err("FX settlement");
        }
    }
    Ok(())
}

fn fx_settlement(
    paid: Booking,
    received: Booking,
    paid_quote: Fixed,
    received_quote: Fixed,
    from_anchor: Option<CurrencyCode>,
    to_anchor: Option<CurrencyCode>,
) -> Result<FxSettlement, CommandError> {
    // Reserve accounts use reference hundredths. Round a sale up so every
    // guaranteed payout consumes reserves, and round purchases down.
    let delivered = i128::from(received.amount) * received_quote.raw();
    let reserve_leg = |leg: Booking, anchor, sale| {
        let Some(anchor) = anchor else {
            return Ok(None);
        };
        let Unit::Currency { currency: bank } = leg.unit else {
            unreachable!("currency transfer")
        };
        let amount = checked_amount(if sale {
            (delivered + ONE - 1) / ONE
        } else {
            delivered / ONE
        })?;
        let reserve = Account::Reserve {
            bank,
            asset: ReserveAsset::ForeignExchange { currency: anchor },
        };
        let (debit, credit) = if sale {
            (Account::ReserveCounterparty, reserve)
        } else {
            (reserve, Account::ReserveCounterparty)
        };
        Ok((amount != 0).then_some(Booking {
            period: leg.period,
            unit: Unit::Reference,
            kind: BookingKind::ExchangeReserve,
            debit,
            credit,
            amount,
        }))
    };
    Ok(FxSettlement {
        paid_quote,
        received_quote,
        sale: reserve_leg(paid, from_anchor, true)?,
        purchase: reserve_leg(received, to_anchor, false)?,
    })
}

fn convert(amount: Money, numerator: i128, denominator: i128) -> Result<Money, CommandError> {
    checked_amount(i128::from(amount) * numerator / denominator)
}

fn float_quote(raw: i128) -> Fixed {
    Fixed::from_raw(raw.clamp(MIN_MARKET_QUOTE, MAX_MARKET_QUOTE))
}

fn monthly_quote(
    prior: Fixed,
    net: i128,
    supply: Money,
    last_supply: Money,
    rate_bp: u16,
    reserves: i128,
) -> Fixed {
    // All four signals are measured in basis points. Bound individual inputs so
    // a thin market or a large first issue cannot dominate the monthly move.
    let reference_supply = (i128::from(supply) * prior.raw() / ONE).max(100);
    let flow_bp = (net * 10_000 / reference_supply).clamp(-1_000, 1_000);
    let growth_bp = (i128::from(supply - last_supply) * 10_000 / i128::from(last_supply.max(100)))
        .clamp(-1_000, 1_000);
    let interest_bp = i128::from(rate_bp) / 20;
    let backing_bp = (reserves * 100 / reference_supply).min(100);
    let movement_bp = flow_bp - growth_bp / 2 + interest_bp + backing_bp;
    float_quote(prior.raw() * (10_000 + movement_bp) / 10_000)
}

/// Deterministic fictional scenario with two currencies, funded banks and states.
pub fn seed_fixture() -> CurrencyState {
    use CurrencyCommand as C;
    let mut state = CurrencyState::new(Mode::Realism, (1950, 1)).unwrap();
    for (polity, bytes, name) in [(1, *b"IKR", "Iron Crown"), (2, *b"SLR", "Silver Laurel")] {
        let code = CurrencyCode::new(bytes).unwrap();
        let currency = Currency {
            code,
            name: name.into(),
            denominations: BTreeMap::from([
                (100, Denomination::Coin),
                (
                    1_000,
                    Denomination::Banknote {
                        design: NoteDesign {
                            obverse: name.into(),
                            reverse: "River bridge".into(),
                        },
                    },
                ),
            ]),
        };
        for command in [
            C::Define {
                currency,
                regime: MonetaryRegime::Flexible,
            },
            C::Adopt {
                polity,
                currency: code,
            },
            C::AdjustSupply {
                currency: code,
                change: 100_000,
            },
            C::Allocate {
                polity,
                amount: 10_000,
            },
        ] {
            state.execute(&command).expect("valid currency fixture");
        }
        state.economy.banks.get_mut(&code).unwrap().last_supply = 100_000;
    }
    state
}
