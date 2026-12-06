//! F-16 commodities, markets and prices over the C ABI (`kod_market_*`,
//! #26). Every command runs as one simulation tick; the validation result
//! comes back through `out_code` (0 = applied, otherwise
//! `CommandError::code()`: 1 unauthorized, 2 unknown target, 3 invalid
//! argument, 4 conflict). `kod_market_view_json` is the read-only snapshot
//! for the market panel.
//!
//! A period is one month. Stable tags: categories 0..=3 (raw, food,
//! intermediate, goods); supply sources 0..=1 (production, import);
//! consumers 0..=3 (households, industry, state, export); modes 0..=1
//! (realism, sandbox). Shares are basis points; the price index is in
//! hundredths of a percent (10 000 = basket at base prices).
//!
//! Link to F-19: `kod_market_sync_population` places household demand in
//! every market of a polity whose id is a population region: inhabitants ×
//! basket weight / 1 000 per commodity (the basket weight is the household
//! need in units per 1 000 inhabitants and month).

use std::fmt::Write as _;

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_market::{
    CONSUMERS, Category, Consumer, DemandOrder, MarketCommand, MarketDomain, MarketId, MarketState,
    Mode, Period, PolityRef, StockBalance, SupplyOrder, SupplySource,
};

use super::polity::json_str;
use super::population::{self, KodPopulation};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque market registry handle.
pub struct KodMarket {
    sim: Simulation<MarketDomain>,
    sequence: u64,
    poisoned: bool,
}

/// Read-only access to the state of a live market handle (links of other domains).
///
/// # Safety
/// `h` null or a live handle not used concurrently.
pub(crate) unsafe fn read_state<R>(
    h: *mut KodMarket,
    body: impl FnOnce(&MarketState) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        set_error("null market handle");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees a live handle; read only.
    let handle = unsafe { &*h };
    if handle.poisoned {
        set_error("market handle poisoned by an earlier panic");
        return Err(KodStatus::Poisoned);
    }
    Ok(body(handle.sim.state()))
}

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

fn bad(msg: &str) -> KodStatus {
    set_error(msg);
    KodStatus::InvalidArgument
}

/// # Safety
/// `s` valid for `len` bytes.
unsafe fn read_str(s: *const u8, len: usize) -> Result<String, KodStatus> {
    if len == 0 {
        return Ok(String::new());
    }
    if s.is_null() {
        set_error("null string");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `len` readable bytes.
    String::from_utf8(unsafe { std::slice::from_raw_parts(s, len) }.to_vec()).map_err(|_| {
        set_error("string is not UTF-8");
        KodStatus::InvalidArgument
    })
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodMarket,
    body: impl FnOnce(&mut KodMarket) -> KodStatus,
) -> KodStatus {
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
        // SAFETY: as above.
        unsafe { (*h).poisoned = true };
    }
    status
}

fn new_handle(sim: Simulation<MarketDomain>) -> *mut KodMarket {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodMarket {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Applies one command in one tick; returns the validation code (0 applied).
fn submit(c: &mut KodMarket, command: MarketCommand) -> Result<u32, KodStatus> {
    c.sequence += 1;
    let env = CommandEnvelope {
        actor: ActorId::new(1),
        sequence: c.sequence,
        execute_at: c.sim.next_tick(),
        command,
    };
    if let Err(e) = c.sim.submit(env) {
        set_error(e.to_string());
        return Err(KodStatus::SubmitRejected);
    }
    let report = c.sim.step();
    Ok(match crate::own_outcome(&report.commands, c.sequence) {
        CommandOutcome::Applied => 0,
        CommandOutcome::Rejected(e) => {
            set_error(e.to_string());
            e.code()
        }
    })
}

/// Runs one command.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(h: *mut KodMarket, command: MarketCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let code = try_status!(submit(c, command));
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Creates an empty market registry (first period January 1936).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_create(
    abi_version: u32,
    out: *mut *mut KodMarket,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        let sim = Simulation::new(
            0,
            SimDate::new_year(2026).expect("valid"),
            MarketState::new(),
        );
        // SAFETY: checked non-null.
        unsafe { write_out(out, new_handle(sim)) }
    })
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_destroy(h: *mut KodMarket) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Sets the first period of a new registry (only while no market exists).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_set_start(
    h: *mut KodMarket,
    year: i32,
    month: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, MarketCommand::SetStart((year, month)), out_code) }
}

/// Defines a commodity: category tag, unit, base price and basket weight
/// (household need per 1 000 inhabitants and month; 0 = not in the basket).
///
/// # Safety
/// `h` live handle; `name`, `unit` valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_add_commodity(
    h: *mut KodMarket,
    id: u32,
    name: *const u8,
    name_len: usize,
    category: u8,
    unit: *const u8,
    unit_len: usize,
    base_price: i64,
    basket_weight: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    let unit = try_status!(unsafe { read_str(unit, unit_len) });
    let category =
        try_status!(Category::from_tag(category).ok_or_else(|| bad("category must be 0..=3")));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::AddCommodity {
                id,
                name,
                category,
                unit,
                base_price,
                basket_weight,
            },
            out_code,
        )
    }
}

/// Sets or clears (0) the substitute of a commodity with the share of a
/// shortage that may move to it (basis points).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_set_substitute(
    h: *mut KodMarket,
    commodity: u32,
    substitute: u32,
    share_bp: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::SetSubstitute {
                commodity,
                substitute,
                share_bp,
            },
            out_code,
        )
    }
}

/// Opens a market of a polity (money economy or barter).
///
/// # Safety
/// `h` live handle; `name` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_add_market(
    h: *mut KodMarket,
    id: u32,
    name: *const u8,
    len: usize,
    polity: u32,
    money: bool,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::AddMarket {
                id,
                name,
                polity,
                money,
            },
            out_code,
        )
    }
}

/// Opens or closes the market access between two markets.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_set_access(
    h: *mut KodMarket,
    a: u32,
    b: u32,
    open: bool,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, MarketCommand::SetAccess { a, b, open }, out_code) }
}

/// Switches a market between money and barter (epoch rule in realism mode).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_set_money(
    h: *mut KodMarket,
    market: u32,
    money: bool,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, MarketCommand::SetMoney { market, money }, out_code) }
}

/// Adds initial stock (scenario data).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_seed(
    h: *mut KodMarket,
    market: u32,
    commodity: u32,
    amount: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::Seed {
                market,
                commodity,
                amount,
            },
            out_code,
        )
    }
}

/// Places a supply order of the current period (source 0 production, 1 import).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_supply(
    h: *mut KodMarket,
    market: u32,
    commodity: u32,
    amount: u64,
    source: u8,
    out_code: *mut u32,
) -> KodStatus {
    let source =
        try_status!(SupplySource::from_tag(source).ok_or_else(|| bad("source must be 0..=1")));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::Supply(SupplyOrder {
                market,
                commodity,
                amount,
                source,
            }),
            out_code,
        )
    }
}

/// Places a demand order of the current period (consumer 0 households,
/// 1 industry, 2 state, 3 export).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_demand(
    h: *mut KodMarket,
    market: u32,
    commodity: u32,
    amount: u64,
    consumer: u8,
    out_code: *mut u32,
) -> KodStatus {
    let consumer =
        try_status!(Consumer::from_tag(consumer).ok_or_else(|| bad("consumer must be 0..=3")));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::Demand(DemandOrder {
                market,
                commodity,
                amount,
                consumer,
            }),
            out_code,
        )
    }
}

/// Ships stock between two linked markets now.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_ship(
    h: *mut KodMarket,
    from: u32,
    to: u32,
    commodity: u32,
    amount: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            MarketCommand::Ship {
                from,
                to,
                commodity,
                amount,
            },
            out_code,
        )
    }
}

/// Settles all markets and starts the next month.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_clear_period(
    h: *mut KodMarket,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, MarketCommand::ClearPeriod, out_code) }
}

/// Switches realism (0) and sandbox (1) with a reason.
///
/// # Safety
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_set_mode(
    h: *mut KodMarket,
    mode: u8,
    reason: *const u8,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    let mode = try_status!(Mode::from_tag(mode).ok_or_else(|| bad("mode must be 0..=1")));
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe { run(h, MarketCommand::SetMode { mode, reason }, out_code) }
}

/// Sets the commodity barter prices are expressed in.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_set_numeraire(
    h: *mut KodMarket,
    commodity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, MarketCommand::SetNumeraire(commodity), out_code) }
}

/// F-19: places household demand of the current period in every market of
/// the polity whose id is a population region: inhabitants × basket weight /
/// 1 000 per commodity. `out_orders` receives the number of orders placed;
/// `out_code` the first rejection (0 if all applied).
///
/// # Safety
/// `h`, `pop` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_sync_population(
    h: *mut KodMarket,
    pop: *mut KodPopulation,
    polity: u32,
    out_code: *mut u32,
    out_orders: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            let state = c.sim.state();
            let markets: Vec<MarketId> = state.markets_of(polity);
            let weights: Vec<(u32, u64)> = state
                .commodities
                .values()
                .filter(|x| x.basket_weight > 0)
                .map(|x| (x.id, x.basket_weight))
                .collect();
            let people = try_status!(population::read_state(pop, |p| {
                markets
                    .iter()
                    .filter(|m| p.regions.contains_key(m))
                    .map(|m| (*m, p.region_population(*m)))
                    .collect::<Vec<_>>()
            }));
            let mut first = 0u32;
            let mut placed = 0u32;
            for (market, persons) in people {
                for (commodity, weight) in &weights {
                    let amount = (u128::from(persons) * u128::from(*weight) / 1_000) as u64;
                    if amount == 0 {
                        continue;
                    }
                    let code = try_status!(submit(
                        c,
                        MarketCommand::Demand(DemandOrder {
                            market,
                            commodity: *commodity,
                            amount,
                            consumer: Consumer::Households,
                        })
                    ));
                    if code == 0 {
                        placed += 1;
                    } else if first == 0 {
                        first = code;
                    }
                }
            }
            if !out_orders.is_null() {
                write_out(out_orders, placed);
            }
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, first)
            }
        })
    }
}

fn balance_json(o: &mut String, b: &StockBalance) {
    let consumed: Vec<String> = b.consumed.iter().map(u64::to_string).collect();
    let _ = write!(
        o,
        "{{\"opening\":{},\"seeded\":{},\"produced\":{},\"imported\":{},\"shipped_in\":{},\"shipped_out\":{},\"demanded\":{},\"substituted\":{},\"consumed\":[{}],\"consumed_total\":{},\"unmet\":{},\"closing\":{}}}",
        b.opening,
        b.seeded,
        b.produced,
        b.imported,
        b.shipped_in,
        b.shipped_out,
        b.demanded,
        b.substituted,
        consumed.join(","),
        b.consumed_total(),
        b.unmet,
        b.closing.map_or("null".to_string(), |v| v.to_string())
    );
}

fn period_json(p: Period) -> String {
    format!("[{},{}]", p.0, p.1)
}

/// JSON snapshot of a polity (`market` 0: all its markets) or one market:
/// period, mode, numeraire, commodities, the polity's markets with access and
/// price index, commodity summaries of the scope, price index history and
/// the invariant error count.
pub fn view_json(state: &MarketState, polity: PolityRef, market: MarketId) -> String {
    let scope: Vec<MarketId> = if market == 0 {
        state.markets_of(polity)
    } else {
        vec![market]
    };
    let mut o = format!(
        "{{\"period\":{},\"mode\":{},\"numeraire\":{},\"polity\":{polity},\"market\":{market},\"consumers\":{CONSUMERS},\"commodities\":[",
        period_json(state.period),
        state.mode as u8,
        state.numeraire().unwrap_or(0)
    );
    for (i, c) in state.commodities.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", c.id);
        json_str(&mut o, &c.name);
        let _ = write!(o, ",\"category\":{},\"unit\":", c.category as u8);
        json_str(&mut o, &c.unit);
        let _ = write!(
            o,
            ",\"base_price\":{},\"basket_weight\":{},\"substitute\":{},\"substitution_bp\":{}}}",
            c.base_price, c.basket_weight, c.substitute, c.substitution_bp
        );
    }
    o.push_str("],\"markets\":[");
    for (i, m) in state
        .markets
        .values()
        .filter(|m| m.polity == polity)
        .enumerate()
    {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", m.id);
        json_str(&mut o, &m.name);
        let access: Vec<String> = m.access.iter().map(u32::to_string).collect();
        let idx = state.latest_index(m.id, polity);
        let _ = write!(
            o,
            ",\"money\":{},\"access\":[{}],\"index\":{},\"inflation_bp\":{}}}",
            m.money,
            access.join(","),
            idx.map_or(kod_market::INDEX_BASE, |x| x.index),
            idx.map_or(0, |x| x.inflation_bp)
        );
    }
    o.push_str("],\"summary\":[");
    for (i, s) in state.summarise(&scope).iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"commodity\":{},\"stock\":{},\"price\":{},\"previous_price\":{},\"supply\":{},\"demand\":{},\"last\":",
            s.commodity, s.stock, s.price, s.previous_price, s.supply, s.demand
        );
        balance_json(&mut o, &s.last);
        o.push('}');
    }
    let idx = state.latest_index(market, polity);
    let _ = write!(
        o,
        "],\"index\":{},\"inflation_bp\":{},\"last_period\":{},\"history\":[",
        idx.map_or(kod_market::INDEX_BASE, |x| x.index),
        idx.map_or(0, |x| x.inflation_bp),
        state.last_period().map_or("null".to_string(), period_json)
    );
    let history: Vec<String> = state
        .indices
        .iter()
        .filter(|x| x.market == market && x.polity == polity)
        .rev()
        .take(12)
        .map(|x| {
            format!(
                "{{\"period\":{},\"index\":{}}}",
                period_json(x.period),
                x.index
            )
        })
        .collect();
    o.push_str(&history.into_iter().rev().collect::<Vec<_>>().join(","));
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view of a polity (`market` 0) or one market (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_view_json(
    h: *mut KodMarket,
    polity: u32,
    market: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, market).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.market`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_save(
    h: *mut KodMarket,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_market_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_market_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodMarket,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if data.is_null() || out.is_null() {
            set_error("null pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: caller guarantees `len` bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        match SaveFile::load::<MarketDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates market invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
