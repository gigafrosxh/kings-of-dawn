//! F-14 currencies and central banks over the C ABI (`kod_currency_*`, #24).
//! Typed entry points construct a `CurrencyCommand` and applied as transactions
//! against the open period. The standalone handle closes months explicitly;
//! the simulation domain's calendar rules apply when using the kernel.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use kod_core::{CommandError, Fixed, SaveFile, SimDate, Simulation};
use kod_currency::{
    Currency, CurrencyCode, CurrencyCommand, CurrencyDomain, CurrencyEvent, CurrencyState,
    Denomination, ExternalFlows, FxQuote, Mode, MonetaryRegime, NoteDesign, QuoteRestriction,
    ReserveAsset, supply_adjustable,
};

use super::market::{self, KodMarket};
use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque currency registry handle. A handle is not thread-safe: one thread
/// at a time, and never concurrently with `kod_currency_destroy`.
pub struct KodCurrency {
    state: CurrencyState,
    commodity_ids: BTreeSet<u32>,
    events: Vec<CurrencyEvent>,
    poisoned: bool,
}

/// One denomination passed to `kod_currency_define`. Kind 0 is a coin,
/// kind 1 a banknote. Artwork strings apply only to banknotes.
#[repr(C)]
pub struct KodCurrencyDenomination {
    pub amount: i64,
    pub kind: u8,
    pub obverse: *const u8,
    pub obverse_len: usize,
    pub reverse: *const u8,
    pub reverse_len: usize,
}

/// Stable localization keys for currency failures. Diagnostics remain available
/// through `kod_last_error`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KodCurrencyErrorReason {
    Unspecified = 0,
    CurrencyCode = 1,
    CurrencyDefinition = 2,
    CurrencyExists = 3,
    UnknownTarget = 4,
    PolicyRate = 5,
    Rate = 6,
    Unauthorized = 7,
    RegimeParity = 8,
    RegimeUnavailable = 9,
    MetalParity = 10,
    CommodityId = 11,
    PegPolicy = 12,
    PegReserves = 13,
    ReserveAmount = 14,
    ReserveCurrency = 15,
    OpenPeriod = 16,
    MonetaryLimit = 17,
    SharedCurrency = 18,
    AccountBalance = 19,
    SuccessorInUse = 20,
}

use KodCurrencyErrorReason as Reason;

thread_local! {
    static CURRENCY_ERROR_REASON: Cell<Reason> = const { Cell::new(Reason::Unspecified) };
}

/// Returns the reason for the last currency operation on the calling thread.
/// Read it before the next currency operation. Unspecified means the caller
/// can show a generic failure with the diagnostic from `kod_last_error`.
#[unsafe(no_mangle)]
pub extern "C" fn kod_currency_last_error_reason() -> KodCurrencyErrorReason {
    CURRENCY_ERROR_REASON.get()
}

fn reason_for(error: &CommandError) -> Reason {
    match error {
        CommandError::Unauthorized => Reason::Unauthorized,
        CommandError::UnknownTarget(_) => Reason::UnknownTarget,
        CommandError::InvalidArgument(what) => match what.as_str() {
            "currency name, denominations or note design" => Reason::CurrencyDefinition,
            "policy rate" => Reason::PolicyRate,
            "FX quote" => Reason::Rate,
            "metal or parity" => Reason::MetalParity,
            "commodity ID" => Reason::CommodityId,
            "peg anchor or parity" => Reason::PegPolicy,
            "reserve amount" => Reason::ReserveAmount,
            "reserve must be foreign currency" => Reason::ReserveCurrency,
            _ => Reason::Unspecified,
        },
        CommandError::Conflict(what) => match what.as_str() {
            "currency code already registered" => Reason::CurrencyExists,
            "successor currency already in use" => Reason::SuccessorInUse,
            "regime sets parity" => Reason::RegimeParity,
            "regime unavailable in this era" => Reason::RegimeUnavailable,
            "peg requires anchor-currency reserves" => Reason::PegReserves,
            "month is not the open accounting period" => Reason::OpenPeriod,
            "monetary limit" => Reason::MonetaryLimit,
            "use currency union or reform for shared currencies"
            | "existing currency requires reform"
            | "use FormUnion to share a currency" => Reason::SharedCurrency,
            detail if detail.starts_with("account balance: ") => Reason::AccountBalance,
            _ => Reason::Unspecified,
        },
    }
}

fn bad(msg: &str) -> KodStatus {
    set_error(msg);
    KodStatus::InvalidArgument
}

/// # Safety
/// `p` valid for `n` elements when non-null.
unsafe fn read_slice<'a, T>(p: *const T, n: usize, null_error: &str) -> Result<&'a [T], KodStatus> {
    if n == 0 {
        return Ok(&[]);
    }
    if p.is_null() {
        set_error(null_error);
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees n readable elements.
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}

/// # Safety
/// `p` valid for `len` bytes when non-null.
unsafe fn read_str<'a>(p: *const u8, len: usize) -> Result<&'a str, KodStatus> {
    // SAFETY: forwarded caller contract.
    let bytes = unsafe { read_slice(p, len, "null string") }?;
    std::str::from_utf8(bytes).map_err(|_| bad("string is not UTF-8"))
}

fn code(s: &str) -> Result<CurrencyCode, KodStatus> {
    let invalid = || {
        CURRENCY_ERROR_REASON.set(Reason::CurrencyCode);
        bad("invalid argument: currency code")
    };
    let bytes = s.as_bytes().try_into().map_err(|_| invalid())?;
    CurrencyCode::new(bytes).map_err(|_| invalid())
}

fn rate(s: &str) -> Result<Fixed, KodStatus> {
    Fixed::parse(s).map_err(|_| {
        CURRENCY_ERROR_REASON.set(Reason::Rate);
        bad("invalid argument: rate")
    })
}

fn asset(kind: u8) -> Result<ReserveAsset, KodStatus> {
    match kind {
        0 => Ok(ReserveAsset::Gold),
        1 => Ok(ReserveAsset::Silver),
        _ => Err(bad("unknown reserve asset kind")),
    }
}

/// # Safety
/// The peg strings are valid for their lengths when non-null.
unsafe fn regime(
    kind: u8,
    value: u32,
    metal_asset: u8,
    anchor: *const u8,
    anchor_len: usize,
    anchor_per_unit: *const u8,
    anchor_per_unit_len: usize,
) -> Result<MonetaryRegime, KodStatus> {
    use MonetaryRegime as R;
    Ok(match kind {
        0 => R::Metal {
            asset: asset(metal_asset)?,
            units_per_reserve: value,
        },
        1 => R::GoldStandard {
            units_per_reserve: value,
        },
        2 => R::Commodity { commodity: value },
        3 => R::Flexible,
        // SAFETY: forwarded caller contract.
        4 => unsafe {
            R::Peg {
                anchor: code(read_str(anchor, anchor_len)?)?,
                anchor_per_unit: rate(read_str(anchor_per_unit, anchor_per_unit_len)?)?,
            }
        },
        5 => R::Union,
        6 => R::Barter,
        _ => return Err(bad("unknown monetary regime")),
    })
}

fn asset_json(o: &mut String, asset: ReserveAsset) {
    match asset {
        ReserveAsset::Gold => o.push_str(r#"{"kind":"gold"}"#),
        ReserveAsset::Silver => o.push_str(r#"{"kind":"silver"}"#),
        ReserveAsset::ForeignExchange { currency } => {
            o.push_str(r#"{"kind":"foreign_exchange","currency":"#);
            json_str(o, currency.as_str());
            o.push('}');
        }
    }
}

fn regime_json(o: &mut String, regime: MonetaryRegime) {
    use MonetaryRegime as R;
    match regime {
        R::Metal {
            asset,
            units_per_reserve,
        } => {
            o.push_str(r#"{"kind":"metal","asset":"#);
            asset_json(o, asset);
            let _ = write!(o, r#","units_per_reserve":{units_per_reserve}}}"#);
        }
        R::GoldStandard { units_per_reserve } => {
            let _ = write!(
                o,
                r#"{{"kind":"gold_standard","units_per_reserve":{units_per_reserve}}}"#
            );
        }
        R::Commodity { commodity } => {
            let _ = write!(o, r#"{{"kind":"commodity","commodity":{commodity}}}"#);
        }
        R::Peg {
            anchor,
            anchor_per_unit,
        } => {
            o.push_str(r#"{"kind":"peg","anchor":"#);
            json_str(o, anchor.as_str());
            let _ = write!(o, r#","anchor_per_unit":{anchor_per_unit}}}"#);
        }
        R::Flexible => o.push_str(r#"{"kind":"flexible"}"#),
        R::Union => o.push_str(r#"{"kind":"union"}"#),
        R::Barter => o.push_str(r#"{"kind":"barter"}"#),
    }
}

fn quote_json(o: &mut String, quote: FxQuote) {
    o.push_str(r#"{"currency":"#);
    json_str(o, quote.currency.as_str());
    let _ = write!(o, r#","reference_per_unit":{}}}"#, quote.reference_per_unit);
}

fn optional_code_json(o: &mut String, code: Option<CurrencyCode>) {
    match code {
        Some(code) => json_str(o, code.as_str()),
        None => o.push_str("null"),
    }
}

fn event_json(o: &mut String, event: &CurrencyEvent) {
    use CurrencyEvent as E;
    let kind = match event {
        E::BankChanged { .. } => "bank_changed",
        E::Adopted { .. } => "adopted",
        E::QuoteChanged { .. } => "quote_changed",
        E::PegBroken { .. } => "peg_broken",
        E::RegimeChanged { .. } => "regime_changed",
        E::Exchanged { .. } => "exchanged",
        E::Reformed { .. } => "reformed",
        E::UnionFormed { .. } => "union_formed",
        E::MonthSkipped { .. } => "month_skipped",
        E::MonthClosed { .. } => "month_closed",
    };
    let _ = write!(o, r#"{{"kind":"{kind}""#);
    match *event {
        E::BankChanged { currency } | E::PegBroken { currency } => {
            o.push_str(r#","currency":"#);
            json_str(o, currency.as_str());
        }
        E::Adopted { polity, currency } => {
            let _ = write!(o, r#","polity":{polity},"currency":"#);
            optional_code_json(o, currency);
        }
        E::QuoteChanged { quote } => {
            o.push_str(r#","quote":"#);
            quote_json(o, quote);
        }
        E::RegimeChanged { currency, regime } => {
            o.push_str(r#","currency":"#);
            json_str(o, currency.as_str());
            o.push_str(r#","regime":"#);
            regime_json(o, regime);
        }
        E::Exchanged {
            polity,
            from,
            to,
            paid,
            received,
        }
        | E::Reformed {
            polity,
            from,
            to,
            paid,
            received,
        } => {
            let _ = write!(o, r#","polity":{polity},"from":"#);
            json_str(o, from.as_str());
            o.push_str(r#","to":"#);
            json_str(o, to.as_str());
            let _ = write!(o, r#","paid":{paid},"received":{received}"#);
        }
        E::UnionFormed {
            currency,
            ref members,
        } => {
            o.push_str(r#","currency":"#);
            json_str(o, currency.as_str());
            let _ = write!(o, r#","members":[{}]"#, ids(members.iter().copied()));
        }
        E::MonthSkipped { period } | E::MonthClosed { period } => {
            let _ = write!(o, r#","period":[{},{}]"#, period.0, period.1);
        }
    }
    o.push('}');
}

fn view_json(handle: &KodCurrency, polity: u32) -> String {
    let state = &handle.state;
    let (year, month) = state.period();
    let mode = match state.mode() {
        Mode::Realism => 0,
        Mode::Sandbox => 1,
    };
    let mut o = format!(
        r#"{{"period":[{year},{month}],"mode":{mode},"polity":{polity},"available_bank_regimes":["#
    );
    // Parameters are illustrative here. The command still validates the
    // actual backing, anchor and membership of the selected bank.
    use MonetaryRegime as R;
    let choices = [
        (
            0,
            R::Metal {
                asset: ReserveAsset::Gold,
                units_per_reserve: 1,
            },
        ),
        (
            1,
            R::GoldStandard {
                units_per_reserve: 1,
            },
        ),
        (2, R::Commodity { commodity: 1 }),
        (3, R::Flexible),
        (
            4,
            R::Peg {
                anchor: CurrencyCode::new(*b"REF").unwrap(),
                anchor_per_unit: Fixed::ONE,
            },
        ),
    ];
    let mut separator = "";
    for (tag, regime) in choices {
        if regime.available(state.mode(), year) {
            let _ = write!(o, "{separator}{tag}");
            separator = ",";
        }
    }
    let barter_available = R::Barter.available(state.mode(), year);
    let _ = write!(
        o,
        r#"],"barter_available":{barter_available},"currencies":["#
    );
    for (i, currency) in state.currencies().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(r#"{"code":"#);
        json_str(&mut o, currency.code.as_str());
        o.push_str(r#","name":"#);
        json_str(&mut o, &currency.name);
        let adoptable = state.can_adopt(polity, currency.code);
        let balance = state.balance(polity, currency.code);
        let _ = write!(
            o,
            r#","adoptable":{adoptable},"balance":{balance},"denominations":{{"#
        );
        for (i, (amount, denomination)) in currency.denominations.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(o, r#""{amount}":"#);
            match denomination {
                Denomination::Coin => o.push_str(r#"{"kind":"coin"}"#),
                Denomination::Banknote { design } => {
                    o.push_str(r#"{"kind":"banknote","design":{"obverse":"#);
                    json_str(&mut o, &design.obverse);
                    o.push_str(r#","reverse":"#);
                    json_str(&mut o, &design.reverse);
                    o.push_str("}}");
                }
            }
        }
        o.push_str("}}");
    }
    o.push_str(r#"],"banks":["#);
    for (i, bank) in state
        .currencies()
        .filter_map(|c| state.bank(c.code))
        .enumerate()
    {
        if i > 0 {
            o.push(',');
        }
        o.push_str(r#"{"currency":"#);
        json_str(&mut o, bank.currency.as_str());
        o.push_str(r#","regime":"#);
        regime_json(&mut o, bank.regime);
        let supply_adjustable = supply_adjustable(bank.regime);
        let _ = write!(
            o,
            r#","supply_adjustable":{supply_adjustable},"policy_rate_bp":{},"money_supply":{},"circulation_inventory":{},"reserves":["#,
            bank.policy_rate_bp, bank.money_supply, bank.circulation_inventory
        );
        for (i, (asset, amount)) in bank.reserves.into_iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(r#"{"asset":"#);
            asset_json(&mut o, asset);
            let _ = write!(o, r#","amount":{amount}}}"#);
        }
        o.push_str(r#"],"quote":"#);
        quote_json(&mut o, bank.quote);
        let permission = state.quote_permission(bank.currency).expect("known bank");
        let reason = match permission {
            Ok(()) => "null",
            Err(QuoteRestriction::Realism) => r#""realism""#,
            Err(QuoteRestriction::RegimeParity) => r#""regime_parity""#,
        };
        let _ = write!(
            o,
            r#","can_set_quote":{},"set_quote_reason":{reason}"#,
            permission.is_ok()
        );
        o.push('}');
    }
    o.push_str(r#"],"selected":"#);
    if let Some(view) = state.view(polity) {
        let _ = write!(o, r#"{{"polity":{},"currency":"#, view.polity);
        optional_code_json(&mut o, view.currency);
        o.push_str(r#","regime":"#);
        regime_json(&mut o, view.regime);
        let _ = write!(o, r#","balance":{},"quote":"#, view.balance);
        match view.quote {
            Some(quote) => quote_json(&mut o, quote),
            None => o.push_str("null"),
        }
        o.push('}');
    } else {
        o.push_str("null");
    }
    o.push_str(r#","payments":"#);
    if let Some(row) = state.payments(polity) {
        let _ = write!(
            o,
            r#"{{"period":[{},{}],"currency":"#,
            row.period.0, row.period.1
        );
        json_str(&mut o, row.currency.as_str());
        let _ = write!(
            o,
            r#","trade_balance":{},"reported_capital":{},"settlement_capital":{},"capital_account":{},"reserve_change":{},"total":{}}}"#,
            row.trade_balance,
            row.reported_capital,
            row.settlement_capital,
            row.capital_account(),
            row.reserve_change,
            row.total()
        );
    } else {
        o.push_str("null");
    }
    o.push_str(r#","events":["#);
    for (i, event) in handle.events.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        event_json(&mut o, event);
    }
    o.push_str("]}");
    o
}

/// # Safety
/// `h` null or a live, exclusively used handle.
unsafe fn with_handle(
    h: *mut KodCurrency,
    body: impl FnOnce(&mut KodCurrency) -> KodStatus,
) -> KodStatus {
    CURRENCY_ERROR_REASON.set(Reason::Unspecified);
    if h.is_null() {
        set_error("null handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a live, exclusively used handle.
    let handle = unsafe { &mut *h };
    if handle.poisoned {
        set_error("handle poisoned by an earlier panic");
        return KodStatus::Poisoned;
    }
    let status = guard(|| body(handle));
    if status == KodStatus::Panic {
        handle.poisoned = true;
    }
    status
}

fn new_handle(state: CurrencyState) -> *mut KodCurrency {
    Box::into_raw(Box::new(KodCurrency {
        state,
        commodity_ids: BTreeSet::new(),
        events: Vec::new(),
        poisoned: false,
    }))
}

fn create(
    abi_version: u32,
    out: *mut *mut KodCurrency,
    state: impl FnOnce() -> Result<CurrencyState, String>,
) -> KodStatus {
    CURRENCY_ERROR_REASON.set(Reason::Unspecified);
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        match state() {
            // SAFETY: checked non-null; caller guarantees validity.
            Ok(state) => unsafe { write_out(out, new_handle(state)) },
            Err(error) => {
                set_error(error);
                KodStatus::InvalidArgument
            }
        }
    })
}

/// Creates an empty registry with the given first period and mode
/// (0 realism, 1 sandbox).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_create(
    abi_version: u32,
    mode: u8,
    year: i32,
    month: u8,
    out: *mut *mut KodCurrency,
) -> KodStatus {
    create(abi_version, out, || {
        let mode = match mode {
            0 => Mode::Realism,
            1 => Mode::Sandbox,
            _ => return Err("unknown mode".into()),
        };
        CurrencyState::new(mode, (year, month)).map_err(|error| error.to_string())
    })
}

/// Creates a registry with the deterministic `kod-currency` seed fixture
/// (realism, January 1950, IKR and SLR).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_create_fixture(
    abi_version: u32,
    out: *mut *mut KodCurrency,
) -> KodStatus {
    create(abi_version, out, || Ok(kod_currency::seed_fixture()))
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_destroy(h: *mut KodCurrency) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Copies the F-16 commodity IDs used to validate new commodity regimes.
/// Pass a null market to clear the catalog. Refresh after changing the catalog
/// and after loading a currency save. Existing regimes remain valid on load.
///
/// # Safety
/// `h` live handle; `markets` null or a live market handle not used concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_sync_market(
    h: *mut KodCurrency,
    markets: *mut KodMarket,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            if markets.is_null() {
                handle.commodity_ids.clear();
            } else {
                match market::read_state(markets, |s| s.commodities.keys().copied().collect()) {
                    Ok(ids) => handle.commodity_ids = ids,
                    Err(status) => return status,
                }
            }
            KodStatus::Ok
        })
    }
}

/// # Safety
/// `h` live handle; `out_code` null or valid for writes.
unsafe fn run(
    h: *mut KodCurrency,
    out_code: *mut u32,
    command: impl FnOnce() -> Result<CurrencyCommand, KodStatus>,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let command = match command() {
                Ok(command) => command,
                Err(status) => return status,
            };
            let commodity_to_validate = match &command {
                CurrencyCommand::Define {
                    regime: MonetaryRegime::Commodity { commodity },
                    ..
                } => Some(commodity),
                CurrencyCommand::SetRegime {
                    currency,
                    regime: regime @ MonetaryRegime::Commodity { commodity },
                } if handle
                    .state
                    .bank(*currency)
                    .is_none_or(|bank| bank.regime != *regime) =>
                {
                    Some(commodity)
                }
                _ => None,
            };
            let result =
                if commodity_to_validate.is_some_and(|id| !handle.commodity_ids.contains(id)) {
                    Err(CommandError::InvalidArgument("commodity ID".into()))
                } else {
                    handle.state.execute(&command)
                };
            let code = match result {
                Ok(events) => {
                    handle.events = events;
                    0
                }
                Err(error) => {
                    handle.events.clear();
                    CURRENCY_ERROR_REASON.set(reason_for(&error));
                    set_error(error.to_string());
                    error.code()
                }
            };
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Registers a currency with zero money and reserves. The currency code is
/// three uppercase ASCII letters. See `kod_currency_set_regime` for tags.
/// Realism derives an initial metallic parity from the starting quote of one.
/// For all currency commands, `out_code` receives 0 if applied or the
/// domain rejection code (1 unauthorized, 2 unknown target, 3 invalid
/// argument, 4 conflict) when the ABI status is OK.
///
/// # Safety
/// `h` live handle; strings and denomination array (including banknote
/// strings) valid for their lengths when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_define(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    name: *const u8,
    name_len: usize,
    denominations: *const KodCurrencyDenomination,
    denomination_count: usize,
    regime_kind: u8,
    regime_value: u32,
    metal_asset: u8,
    anchor: *const u8,
    anchor_len: usize,
    anchor_per_unit: *const u8,
    anchor_per_unit_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            let currency = code(read_str(currency, currency_len)?)?;
            let name = read_str(name, name_len)?.to_owned();
            let denominations = read_slice(denominations, denomination_count, "null array")?;
            let mut values = BTreeMap::new();
            for row in denominations {
                let denomination = match row.kind {
                    0 => Denomination::Coin,
                    1 => Denomination::Banknote {
                        design: NoteDesign {
                            obverse: read_str(row.obverse, row.obverse_len)?.to_owned(),
                            reverse: read_str(row.reverse, row.reverse_len)?.to_owned(),
                        },
                    },
                    _ => return Err(bad("unknown denomination kind")),
                };
                if values.insert(row.amount, denomination).is_some() {
                    return Err(bad("duplicate denomination amount"));
                }
            }
            Ok(CurrencyCommand::Define {
                currency: Currency {
                    code: currency,
                    name,
                    denominations: values,
                },
                regime: regime(
                    regime_kind,
                    regime_value,
                    metal_asset,
                    anchor,
                    anchor_len,
                    anchor_per_unit,
                    anchor_per_unit_len,
                )?,
            })
        })
    }
}

/// Adopts a currency for a new or barter polity.
///
/// # Safety
/// `h` live handle; string valid for its length when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_adopt(
    h: *mut KodCurrency,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::Adopt {
                polity,
                currency: code(read_str(currency, currency_len)?)?,
            })
        })
    }
}

/// Enters barter while retaining existing wallet holdings.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_adopt_barter(
    h: *mut KodCurrency,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe { run(h, out_code, || Ok(CurrencyCommand::AdoptBarter { polity })) }
}

/// Changes monetary regime. Tags: 0 metal, 1 gold standard, 2 commodity,
/// 3 flexible, 4 peg, 5 union, 6 barter. `regime_value` is units per
/// reserve for 0 or 1, or a commodity ID for 2. `metal_asset` is 0 for
/// gold or 1 for silver and applies only to tag 0. The anchor and
/// anchor-rate strings apply only to tag 4; unused arguments may be zero.
/// Rates are UTF-8 decimals with up to nine fractional digits.
/// In Realism, the core derives metallic and peg parities from market quotes.
/// A change to a commodity regime requires an ID in the catalog supplied by
/// `kod_currency_sync_market`.
///
/// # Safety
/// `h` live handle; strings valid for their lengths when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_set_regime(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    regime_kind: u8,
    regime_value: u32,
    metal_asset: u8,
    anchor: *const u8,
    anchor_len: usize,
    anchor_per_unit: *const u8,
    anchor_per_unit_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::SetRegime {
                currency: code(read_str(currency, currency_len)?)?,
                regime: regime(
                    regime_kind,
                    regime_value,
                    metal_asset,
                    anchor,
                    anchor_len,
                    anchor_per_unit,
                    anchor_per_unit_len,
                )?,
            })
        })
    }
}

/// Sets annual policy interest in basis points.
///
/// # Safety
/// `h` live handle; string valid for its length when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_set_policy_rate(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    rate_bp: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::SetPolicyRate {
                currency: code(read_str(currency, currency_len)?)?,
                rate_bp,
            })
        })
    }
}

/// Sets a reserve holding in reference hundredths. Assets are 0 gold,
/// 1 silver, 2 foreign exchange (requires `asset_currency`).
///
/// # Safety
/// `h` live handle; strings valid for their lengths when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_set_reserve(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    asset_kind: u8,
    asset_currency: *const u8,
    asset_currency_len: usize,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            let currency = code(read_str(currency, currency_len)?)?;
            let asset = if asset_kind == 2 {
                ReserveAsset::ForeignExchange {
                    currency: code(read_str(asset_currency, asset_currency_len)?)?,
                }
            } else {
                asset(asset_kind)?
            };
            Ok(CurrencyCommand::SetReserve {
                currency,
                asset,
                amount,
            })
        })
    }
}

/// Issues or retires currency in circulation inventory (signed hundredths).
///
/// # Safety
/// `h` live handle; string valid for its length when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_adjust_supply(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    change: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::AdjustSupply {
                currency: code(read_str(currency, currency_len)?)?,
                change,
            })
        })
    }
}

/// Allocates domestic hundredths from circulation inventory to a polity.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_allocate(
    h: *mut KodCurrency,
    polity: u32,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::Allocate { polity, amount })
        })
    }
}

/// Sets a sandbox market quote from a UTF-8 decimal in reference units per unit.
///
/// # Safety
/// `h` live handle; strings valid for their lengths when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_set_quote(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    reference_per_unit: *const u8,
    reference_per_unit_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::SetQuote {
                quote: FxQuote {
                    currency: code(read_str(currency, currency_len)?)?,
                    reference_per_unit: rate(read_str(
                        reference_per_unit,
                        reference_per_unit_len,
                    )?)?,
                },
            })
        })
    }
}

/// Converts a polity's holdings at current quotes. Amount is in source hundredths.
///
/// # Safety
/// `h` live handle; strings valid for their lengths when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_exchange(
    h: *mut KodCurrency,
    polity: u32,
    from: *const u8,
    from_len: usize,
    to: *const u8,
    to_len: usize,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::Exchange {
                polity,
                from: code(read_str(from, from_len)?)?,
                to: code(read_str(to, to_len)?)?,
                amount,
            })
        })
    }
}

/// Redenominates domestic holdings at a statutory rate (UTF-8 decimal,
/// successor units per old unit).
///
/// # Safety
/// `h` live handle; strings valid for their lengths when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_reform(
    h: *mut KodCurrency,
    polity: u32,
    successor: *const u8,
    successor_len: usize,
    successor_per_old: *const u8,
    successor_per_old_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::Reform {
                polity,
                successor: code(read_str(successor, successor_len)?)?,
                successor_per_old: rate(read_str(successor_per_old, successor_per_old_len)?)?,
            })
        })
    }
}

/// Forms or expands a union with the supplied polity IDs.
///
/// # Safety
/// `h` live handle; string and member array valid for their lengths
/// when non-null; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_form_union(
    h: *mut KodCurrency,
    currency: *const u8,
    currency_len: usize,
    members: *const u32,
    member_count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            Ok(CurrencyCommand::FormUnion {
                currency: code(read_str(currency, currency_len)?)?,
                members: read_slice(members, member_count, "null array")?
                    .iter()
                    .copied()
                    .collect(),
            })
        })
    }
}

/// Closes the specified open period. Each array has `flow_count` entries.
/// A month outside 1–12 returns `InvalidArgument`.
/// Trade balances and capital flows are in reference hundredths.
///
/// # Safety
/// `h` live handle; arrays valid for their lengths when non-null;
/// `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_advance_month(
    h: *mut KodCurrency,
    year: i32,
    month: u8,
    polities: *const u32,
    trade_balances: *const i64,
    capital_flows: *const i64,
    flow_count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, || {
            if !(1..=12).contains(&month) {
                return Err(bad("month must be 1-12"));
            }
            let polities = read_slice(polities, flow_count, "null array")?;
            let trade = read_slice(trade_balances, flow_count, "null array")?;
            let capital = read_slice(capital_flows, flow_count, "null array")?;
            let mut flows = BTreeMap::new();
            for ((&polity, &trade_balance), &capital_flow) in
                polities.iter().zip(trade).zip(capital)
            {
                if flows
                    .insert(
                        polity,
                        ExternalFlows {
                            trade_balance,
                            capital_flow,
                        },
                    )
                    .is_some()
                {
                    return Err(bad("duplicate flow polity"));
                }
            }
            Ok(CurrencyCommand::AdvanceMonth {
                period: (year, month),
                flows,
            })
        })
    }
}

/// Copies the read-only JSON view (two-call pattern). Includes all currencies
/// and central banks with manual supply adjustment permission
/// (`supply_adjustable`), reference quotes and manual quote permissions
/// (`can_set_quote` and `set_quote_reason`), bank regime tags available
/// in the current mode and era (excluding union and barter), separate barter
/// availability (`barter_available`), the selected polity's balance for each
/// currency, its domestic currency and
/// latest balance of payments, and the most recent typed
/// command's events. Events are empty after create, load or domain rejection.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_view_json(
    h: *mut KodCurrency,
    polity: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            copy_out(view_json(handle, polity).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.currency`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_save(
    h: *mut KodCurrency,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let (year, month) = handle.state.period();
            let date = SimDate::new(year, month, 1).expect("validated currency period");
            let sim = Simulation::<CurrencyDomain>::new(0, date, handle.state.clone());
            copy_out(&SaveFile::write(&sim), buf, cap, out_len)
        })
    }
}

/// Restores a validated registry from a `kod.currency` save with no pending
/// commands. Events are transient and start empty.
///
/// # Safety
/// `data` valid for `len` bytes; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_currency_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodCurrency,
) -> KodStatus {
    CURRENCY_ERROR_REASON.set(Reason::Unspecified);
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if data.is_null() || out.is_null() {
            set_error("null pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: caller guarantees `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        match SaveFile::load::<CurrencyDomain>(bytes) {
            Ok(sim) if sim.queued() == 0 => {
                // SAFETY: checked non-null; caller guarantees validity.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save contains pending currency commands");
                KodStatus::InvalidSave
            }
            Err(error) => {
                set_error(error.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
