//! F-15 state budget, taxes and public debt over the C ABI (`kod_budget_*`, #25).
//! Every command runs as one simulation tick; the validation result comes back
//! through `out_code` (0 = applied, otherwise `CommandError::code()`: 1
//! unauthorized, 2 unknown target, 3 invalid argument, 4 conflict).
//! `kod_budget_view_json` is the read-only snapshot for the budget panel.
//! Dates are year/month/day. Polity ids are `kod_polity` ids. Currencies are
//! three upper-case ASCII letters (pointer + length).
//!
//! Stable tags: tax kinds 0..=4 (income, corporate, consumption, customs,
//! land); spending categories 0..=6 (administration, military, education,
//! health, infrastructure, transfers, other); modes 0..=1 (realism, sandbox).
//! Rates are basis points (10 000 = 100 %).
//!
//! Links to other features:
//! - F-10: `kod_budget_sync_legislation` turns the income tax in force into a
//!   flat income tax rule.
//! - F-12: `kod_budget_collect_taxes` with an administration handle uses its
//!   tax enforcement; `kod_budget_fund_administration` spends from the budget
//!   line "administration" and transfers the money into the treasury of the
//!   civil service, which pays the ministries.

use std::fmt::Write as _;

use kod_administration::AdministrationCommand;
use kod_budget::{
    AccountKind, BondId, BondStatus, Bracket, BudgetCommand, BudgetDomain, BudgetEvent,
    BudgetState, BudgetStatus, Category, Currency, EntryId, EntrySource, FiscalDate, LogKind, Mode,
    TaxKind,
};
use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_legislation::{LawDate, Scope};

use super::administration::{self, KodAdministration};
use super::legislation::KodLegislation;
use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque budget registry handle.
pub struct KodBudget {
    sim: Simulation<BudgetDomain>,
    sequence: u64,
    poisoned: bool,
}

/// Read-only access to the state of a live budget handle (links of other domains).
///
/// # Safety
/// `h` null or a live handle not used concurrently.
pub(crate) unsafe fn read_state<R>(
    h: *mut KodBudget,
    body: impl FnOnce(&BudgetState) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        set_error("null budget handle");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees a live handle; read only.
    let handle = unsafe { &*h };
    if handle.poisoned {
        set_error("budget handle poisoned by an earlier panic");
        return Err(KodStatus::Poisoned);
    }
    Ok(body(handle.sim.state()))
}

/// One marginal tax bracket.
#[repr(C)]
pub struct KodTaxBracket {
    /// Lower bound of the bracket.
    pub from: i64,
    /// Marginal rate in basis points.
    pub rate_bp: u16,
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
/// `s` valid for `len` bytes.
unsafe fn read_currency(s: *const u8, len: usize) -> Result<Currency, KodStatus> {
    // SAFETY: forwarded.
    let code = unsafe { read_str(s, len) }?;
    Currency::parse(&code).ok_or_else(|| bad("currency must be three upper-case letters"))
}

fn date(year: i32, month: u8, day: u8) -> FiscalDate {
    FiscalDate::new(year, month, day)
}

fn tax_kind(tag: u8) -> Result<TaxKind, KodStatus> {
    TaxKind::from_tag(tag).ok_or_else(|| bad("tax kind must be 0..=4"))
}

fn category(tag: u8) -> Result<Category, KodStatus> {
    Category::from_tag(tag).ok_or_else(|| bad("category must be 0..=6"))
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodBudget,
    body: impl FnOnce(&mut KodBudget) -> KodStatus,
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

/// Runs one budget command for another adapter (one tick, code out).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
pub(crate) unsafe fn submit(
    h: *mut KodBudget,
    command: BudgetCommand,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut()) }
}

fn new_handle(sim: Simulation<BudgetDomain>) -> *mut KodBudget {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodBudget {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty budget registry (realism mode).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_create(
    abi_version: u32,
    out: *mut *mut KodBudget,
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
            BudgetState::new(),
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
pub unsafe extern "C" fn kod_budget_destroy(h: *mut KodBudget) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Runs one command; `out_id` receives a new bond id (else 0).
///
/// # Safety
/// `h` live handle; outputs null or valid.
unsafe fn run(
    h: *mut KodBudget,
    command: BudgetCommand,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let creates_bond = matches!(
        command,
        BudgetCommand::IssueBond { .. } | BudgetCommand::Restructure { .. }
    );
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            c.sequence += 1;
            let env = CommandEnvelope {
                actor: ActorId::new(1),
                sequence: c.sequence,
                execute_at: c.sim.next_tick(),
                command,
            };
            if let Err(e) = c.sim.submit(env) {
                set_error(e.to_string());
                return KodStatus::SubmitRejected;
            }
            let report = c.sim.step();
            let (code, created) = match crate::own_outcome(&report.commands, c.sequence) {
                CommandOutcome::Applied => {
                    // The new bond is the last bond event (restructuring also reports the old one).
                    let created = report.events.iter().rev().find_map(|e| match e {
                        BudgetEvent::Bond(id) if creates_bond => Some(id.0),
                        _ => None,
                    });
                    (0, created.unwrap_or(0))
                }
                CommandOutcome::Rejected(e) => {
                    set_error(e.to_string());
                    (e.code(), 0)
                }
            };
            if !out_id.is_null() {
                write_out(out_id, created);
            }
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Opens the treasury of a polity in a currency with an opening cash balance.
///
/// # Safety
/// `h` live handle; `currency` valid for `currency_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_open_treasury(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    opening: i64,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::OpenTreasury {
                polity,
                currency,
                opening,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sets a progressive tax rule (count 0 removes it).
///
/// # Safety
/// `h` live handle; `brackets` valid for `count`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_set_tax_rule(
    h: *mut KodBudget,
    polity: u32,
    kind: u8,
    brackets: *const KodTaxBracket,
    count: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    let kind = try_status!(tax_kind(kind));
    if count > 0 && brackets.is_null() {
        set_error("null array");
        return KodStatus::NullPointer;
    }
    if count > 64 {
        return bad("too many brackets");
    }
    let raw = if count == 0 {
        &[][..]
    } else {
        // SAFETY: caller contract.
        unsafe { std::slice::from_raw_parts(brackets, count) }
    };
    let brackets = raw
        .iter()
        .map(|b| Bracket {
            from: b.from,
            rate_bp: b.rate_bp,
        })
        .collect();
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::SetTaxRule {
                polity,
                kind,
                brackets,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sets the tax base of a kind and year (host input until an economic model exists).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_set_tax_base(
    h: *mut KodBudget,
    polity: u32,
    kind: u8,
    year: i32,
    base: i64,
    out_code: *mut u32,
) -> KodStatus {
    let kind = try_status!(tax_kind(kind));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::SetTaxBase {
                polity,
                kind,
                year,
                base,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Collects the taxes of a year once. With an administration handle the tax
/// enforcement of its civil service applies (0 without one); otherwise
/// `enforcement` (percent).
///
/// # Safety
/// `h` live handle; `adm` null or live handle; `currency` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_collect_taxes(
    h: *mut KodBudget,
    adm: *mut KodAdministration,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    fiscal_year: i32,
    enforcement: u8,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    let enforcement = if adm.is_null() {
        enforcement
    } else {
        // SAFETY: caller guarantees a live administration handle.
        unsafe { (*adm).state() }
            .capacity(polity)
            .map_or(0, |c| c.tax_enforcement)
    };
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::CollectTaxes {
                polity,
                currency,
                year: fiscal_year,
                enforcement,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// F-10: turns the income tax in force at the date into a flat income tax
/// rule. `out_rate_bp` receives the rate, -1 if no law sets it (rule unchanged).
///
/// # Safety
/// `h`, `leg` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_sync_legislation(
    h: *mut KodBudget,
    leg: *mut KodLegislation,
    polity: u32,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
    out_rate_bp: *mut i32,
) -> KodStatus {
    if leg.is_null() {
        set_error("null legislation handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a live legislation handle.
    let tax = unsafe { (*leg).state() }
        .policy(polity, Scope::National, LawDate::new(year, month, day))
        .income_tax;
    if !out_rate_bp.is_null() {
        // SAFETY: caller contract.
        unsafe { write_out(out_rate_bp, tax.map_or(-1, |t| i32::from(t) * 100)) };
    }
    let Some(tax) = tax else {
        return if out_code.is_null() {
            KodStatus::Ok
        } else {
            // SAFETY: caller contract.
            unsafe { write_out(out_code, 0) }
        };
    };
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::SetTaxRule {
                polity,
                kind: TaxKind::Income,
                brackets: vec![Bracket {
                    from: 0,
                    rate_bp: u16::from(tax) * 100,
                }],
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Replaces the draft budget of a year. `spending` holds one amount per
/// category tag (`count` ≤ 7; missing categories are 0).
///
/// # Safety
/// `h` live handle; `currency` valid; `spending` valid for `count`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_plan(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    fiscal_year: i32,
    spending: *const i64,
    count: usize,
    revenue: i64,
    borrowing: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    if count > Category::ALL.len() {
        return bad("at most 7 categories");
    }
    if count > 0 && spending.is_null() {
        set_error("null array");
        return KodStatus::NullPointer;
    }
    let raw = if count == 0 {
        &[][..]
    } else {
        // SAFETY: caller contract.
        unsafe { std::slice::from_raw_parts(spending, count) }
    };
    let spending = Category::ALL
        .iter()
        .zip(raw)
        .map(|(c, v)| (*c, *v))
        .collect();
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::PlanBudget {
                polity,
                currency,
                year: fiscal_year,
                spending,
                revenue,
                borrowing,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Releases the draft budget of a year if it is financed (code 4 otherwise).
///
/// # Safety
/// `h` live handle; `currency` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_release(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    fiscal_year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::ReleaseBudget {
                polity,
                currency,
                year: fiscal_year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Spends from a released budget line (needs cash).
///
/// # Safety
/// `h` live handle; `currency`, `memo` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_spend(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    category_tag: u8,
    amount: i64,
    memo: *const u8,
    memo_len: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    let category = try_status!(category(category_tag));
    // SAFETY: forwarded.
    let memo = try_status!(unsafe { read_str(memo, memo_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::Spend {
                polity,
                currency,
                category,
                amount,
                date: date(year, month, day),
                memo,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// F-12: spends `amount` from the budget line "administration" and transfers
/// it into the treasury of the civil service. Both sides are validated first;
/// nothing is booked unless both succeed.
///
/// # Safety
/// `h`, `adm` live handles; `currency` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_fund_administration(
    h: *mut KodBudget,
    adm: *mut KodAdministration,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    amount: i64,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    if adm.is_null() {
        set_error("null administration handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    let transfer = AdministrationCommand::Appropriate {
        polity,
        amount,
        year,
    };
    let spend = BudgetCommand::Spend {
        polity,
        currency,
        category: Category::Administration,
        amount,
        date: date(year, month, day),
        memo: "Mittel für die Verwaltung".into(),
    };
    // SAFETY: caller guarantees a live administration handle.
    let adm_check = unsafe { (*adm).state() }.validate(&transfer);
    let mut code = 0u32;
    // SAFETY: forwarded.
    let status = unsafe {
        with_handle(h, |c| {
            if let Err(e) = adm_check
                .clone()
                .and_then(|()| c.sim.state().validate(&spend))
            {
                set_error(e.to_string());
                code = e.code();
            }
            KodStatus::Ok
        })
    };
    if status != KodStatus::Ok {
        return status;
    }
    if code == 0 {
        // SAFETY: forwarded.
        let s = unsafe { run(h, spend, &mut code, std::ptr::null_mut()) };
        if s != KodStatus::Ok {
            return s;
        }
    }
    if code == 0 {
        // SAFETY: forwarded.
        let s = unsafe { administration::submit(adm, transfer, &mut code) };
        if s != KodStatus::Ok {
            return s;
        }
    }
    if out_code.is_null() {
        KodStatus::Ok
    } else {
        // SAFETY: caller contract.
        unsafe { write_out(out_code, code) }
    }
}

/// Issues a bond within the authorised borrowing; `out_bond` receives its id.
///
/// # Safety
/// `h` live handle; `currency` valid; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_issue_bond(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    principal: i64,
    coupon_bp: u16,
    years: u8,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
    out_bond: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::IssueBond {
                polity,
                currency,
                principal,
                coupon_bp,
                years,
                date: date(year, month, day),
            },
            out_code,
            out_bond,
        )
    }
}

/// Pays every coupon and principal due up to the date; shortfalls become arrears.
///
/// # Safety
/// `h` live handle; `currency` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_service_debt(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::ServiceDebt {
                polity,
                currency,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Repays principal early (`arrears` false) or pays arrears (`arrears` true).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_repay(
    h: *mut KodBudget,
    bond: u32,
    amount: i64,
    arrears: bool,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    let bond = BondId(bond);
    let date = date(year, month, day);
    let command = if arrears {
        BudgetCommand::PayArrears { bond, amount, date }
    } else {
        BudgetCommand::Repay { bond, amount, date }
    };
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut()) }
}

/// Replaces a bond (principal and arrears) by a new one with an optional
/// haircut; `out_bond` receives the new id.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_restructure(
    h: *mut KodBudget,
    bond: u32,
    coupon_bp: u16,
    years: u8,
    haircut_bp: u16,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
    out_bond: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::Restructure {
                bond: BondId(bond),
                coupon_bp,
                years,
                haircut_bp,
                date: date(year, month, day),
            },
            out_code,
            out_bond,
        )
    }
}

/// Reverses (storno) a spending or manual entry.
///
/// # Safety
/// `h` live handle; `memo` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_reverse(
    h: *mut KodBudget,
    entry: u32,
    memo: *const u8,
    memo_len: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let memo = try_status!(unsafe { read_str(memo, memo_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::Reverse {
                entry: EntryId(entry),
                memo,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Switches between realism (0) and sandbox (1); logged.
///
/// # Safety
/// `h` live handle; `reason` valid; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_set_mode(
    h: *mut KodBudget,
    mode: u8,
    reason: *const u8,
    len: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    let mode = try_status!(Mode::from_tag(mode).ok_or_else(|| bad("mode must be 0..=1")));
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            BudgetCommand::SetMode {
                mode,
                reason,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

fn date_json(o: &mut String, d: FiscalDate) {
    let _ = write!(o, "\"{:04}-{:02}-{:02}\"", d.year, d.month, d.day);
}

fn list<T>(
    o: &mut String,
    items: impl IntoIterator<Item = T>,
    mut each: impl FnMut(&mut String, T),
) {
    o.push('[');
    for (i, x) in items.into_iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        each(o, x);
    }
    o.push(']');
}

fn source_name(s: EntrySource) -> &'static str {
    match s {
        EntrySource::Opening => "opening",
        EntrySource::Tax => "tax",
        EntrySource::Spending => "spending",
        EntrySource::BondIssue => "bond",
        EntrySource::Interest => "interest",
        EntrySource::Principal => "principal",
        EntrySource::Repayment => "repayment",
        EntrySource::Arrears => "arrears",
        EntrySource::Restructure => "restructure",
        EntrySource::Manual => "manual",
        EntrySource::Reversal => "reversal",
    }
}

fn status_name(s: BondStatus) -> &'static str {
    match s {
        BondStatus::Active => "active",
        BondStatus::Repaid => "repaid",
        BondStatus::Defaulted => "defaulted",
        BondStatus::Restructured => "restructured",
    }
}

/// Most recent journal entries in the view.
const JOURNAL_SHOWN: usize = 40;

/// JSON snapshot of one treasury and fiscal year: summary, revenue per tax
/// kind, spending per category, budget, tax rules and bases, bonds, schedule,
/// the most recent journal entries and the log.
pub fn view_json(state: &BudgetState, polity: u32, currency: Currency, year: i32) -> String {
    let open = state.treasuries.contains(&(polity, currency));
    let mut o = format!(
        "{{\"mode\":{},\"polity\":{polity},\"currency\":",
        state.mode as u8
    );
    json_str(&mut o, currency.as_str());
    let _ = write!(o, ",\"year\":{year},\"open\":{open},\"currencies\":");
    list(
        &mut o,
        state.treasuries.iter().filter(|(p, _)| *p == polity),
        |o, (_, c)| json_str(o, c.as_str()),
    );
    let s = state.summary(polity, currency, year);
    let _ = write!(
        o,
        ",\"summary\":{{\"revenue\":{},\"spending\":{},\"interest\":{},\"balance\":{},\"debt_service\":{},\"borrowed\":{},\"cash\":{},\"debt\":{},\"arrears\":{},\"defaulted\":{}}}",
        s.revenue,
        s.spending,
        s.interest,
        s.balance,
        s.debt_service,
        s.borrowed,
        s.cash,
        s.debt,
        s.arrears,
        s.defaulted
    );
    o.push_str(",\"revenue_by_kind\":");
    list(&mut o, TaxKind::ALL, |o, k| {
        let _ = write!(
            o,
            "{}",
            -state.flow(polity, currency, AccountKind::Tax(*k), year)
        );
    });
    o.push_str(",\"spending_by_category\":");
    list(&mut o, Category::ALL, |o, c| {
        let _ = write!(
            o,
            "{}",
            state.flow(polity, currency, AccountKind::Expense(*c), year)
        );
    });
    o.push_str(",\"budget\":");
    match state.budgets.get(&((polity, currency), year)) {
        None => o.push_str("null"),
        Some(b) => {
            let _ = write!(
                o,
                "{{\"status\":\"{}\",\"revenue\":{},\"borrowing\":{},\"total\":{},\"spending\":",
                if b.status == BudgetStatus::Released {
                    "released"
                } else {
                    "draft"
                },
                b.revenue,
                b.borrowing,
                b.total_spending()
            );
            list(&mut o, Category::ALL, |o, c| {
                let _ = write!(o, "{}", b.spending.get(c).copied().unwrap_or(0));
            });
            o.push_str(",\"available\":");
            list(&mut o, Category::ALL, |o, c| {
                let _ = write!(o, "{}", state.available(polity, currency, *c, year));
            });
            o.push('}');
        }
    }
    o.push_str(",\"rules\":");
    list(
        &mut o,
        state.rules.iter().filter(|((p, _), _)| *p == polity),
        |o, ((_, k), r)| {
            let _ = write!(o, "{{\"kind\":{},\"brackets\":", *k as u8);
            list(o, &r.brackets, |o, b| {
                let _ = write!(o, "{{\"from\":{},\"rate_bp\":{}}}", b.from, b.rate_bp);
            });
            o.push('}');
        },
    );
    o.push_str(",\"bases\":");
    list(&mut o, TaxKind::ALL, |o, k| {
        match state.bases.get(&((polity, *k), year)) {
            Some(v) => {
                let _ = write!(o, "{v}");
            }
            None => o.push_str("null"),
        }
    });
    let _ = write!(
        o,
        ",\"collected\":{},\"bonds\":",
        state.collected.contains(&((polity, currency), year))
    );
    list(
        &mut o,
        state
            .bonds
            .values()
            .filter(|b| b.polity == polity && b.currency == currency),
        |o, b| {
            let _ = write!(
                o,
                "{{\"id\":{},\"principal\":{},\"outstanding\":{},\"coupon_bp\":{},\"years\":{},\"settled\":{},\"arrears\":{},\"status\":\"{}\",\"replaces\":{},\"issued\":",
                b.id.0,
                b.principal,
                b.outstanding,
                b.coupon_bp,
                b.years,
                b.settled,
                b.arrears,
                status_name(b.status),
                b.replaces.map_or(0, |r| r.0)
            );
            date_json(o, b.issued);
            o.push_str(",\"maturity\":");
            date_json(o, b.maturity());
            o.push('}');
        },
    );
    o.push_str(",\"schedule\":");
    list(
        &mut o,
        state.schedule(polity, currency).into_iter().take(20),
        |o, p| {
            o.push_str("{\"date\":");
            date_json(o, p.date);
            let _ = write!(
                o,
                ",\"bond\":{},\"interest\":{},\"principal\":{}}}",
                p.bond.0, p.interest, p.principal
            );
        },
    );
    let entries: Vec<_> = state.entries(polity, currency).collect();
    let skip = entries.len().saturating_sub(JOURNAL_SHOWN);
    let _ = write!(o, ",\"journal_count\":{},\"journal\":", entries.len());
    list(&mut o, entries.iter().skip(skip), |o, e| {
        let (debits, _) = e.totals();
        let reversed = state.journal.iter().any(|x| x.reverses == Some(e.id));
        let _ = write!(o, "{{\"id\":{},\"date\":", e.id.0);
        date_json(o, e.date);
        let _ = write!(
            o,
            ",\"source\":\"{}\",\"amount\":{debits},\"cash\":{},\"reverses\":{},\"reversed\":{reversed},\"memo\":",
            source_name(e.source),
            e.net(AccountKind::Cash),
            e.reverses.map_or(0, |r| r.0)
        );
        json_str(o, &e.memo);
        o.push('}');
    });
    o.push_str(",\"log\":");
    list(&mut o, &state.log, |o, l| {
        let kind = match l.kind {
            LogKind::ModeChanged => "mode",
            LogKind::ManualBooking => "booking",
        };
        let _ = write!(o, "{{\"kind\":\"{kind}\",\"date\":");
        date_json(o, l.date);
        o.push_str(",\"reason\":");
        json_str(o, &l.reason);
        o.push('}');
    });
    let _ = write!(o, ",\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view of one treasury and fiscal year (two-call pattern).
///
/// # Safety
/// `h` live handle; `currency` valid; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_view_json(
    h: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    fiscal_year: i32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    let currency = try_status!(unsafe { read_currency(currency, currency_len) });
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, currency, fiscal_year).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.budget`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_save(
    h: *mut KodBudget,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_budget_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_budget_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodBudget,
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
        match SaveFile::load::<BudgetDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates budget invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
