//! F-10 legislation over the C ABI (`kod_legislation_*`, #20).
//! Every command runs as one simulation tick; the validation result comes back
//! through `out_code` (0 = applied, otherwise `CommandError::code()`: 1
//! unauthorized, 2 unknown target, 3 invalid argument, 4 conflict).
//! `kod_legislation_view_json` is the read-only snapshot for the legislation
//! panel; `kod_legislation_preview_json` is the impact preview of a law.
//! Dates are year/month/day. Polity ids are `kod_polity` ids.
//!
//! Stable tags: parameters 0..=3 (income tax %, minimum wage per day,
//! compulsory schooling years, conscription months); addressees 0..=5
//! (everyone, workers, employers, children, young men, taxpayers); sanctions
//! 0..=2 (none, fine, prison months); modes 0..=1 (realism, sandbox); organs
//! as in `kod_constitution_*`.
//!
//! Effects on F-12: `kod_legislation_sync_administration` raises the salary
//! per post of a civil service to the floor of the minimum wage in force
//! (wage × 250 working days), so staff costs rise and funding falls.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use kod_administration::AdministrationCommand;
use kod_constitution::{Action, Holder, Power};
use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_legislation::{
    Addressee, Clause, Enforcement, LawDate, LawId, LawStatus, LegislationCommand,
    LegislationDomain, LegislationEvent, LegislationState, LogEntry, Mode, Parameter,
    RuleExpression, Sanction, Scope, effective_tax, salary_floor,
};

use super::administration::{self, KodAdministration};
use super::constitution::KodConstitution;
use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque legislation registry handle.
pub struct KodLegislation {
    sim: Simulation<LegislationDomain>,
    sequence: u64,
    poisoned: bool,
}

/// One clause of a law.
#[repr(C)]
pub struct KodLawClause {
    /// Parameter tag 0..=3.
    pub parameter: u8,
    /// Value (percent, money per day, years or months).
    pub value: i64,
    /// Addressee tag 0..=5.
    pub addressee: u8,
    /// Province (F-04 unit id); 0 = national.
    pub province: u32,
    /// Enforcement level 0..=100.
    pub enforcement: u8,
    /// Sanction tag 0..=2.
    pub sanction: u8,
    /// Fine amount or prison months.
    pub sanction_value: i64,
}

/// Policy in force; -1 where no law sets the parameter.
#[repr(C)]
pub struct KodPolicy {
    /// Income tax %.
    pub income_tax: i32,
    /// Minimum wage per day.
    pub minimum_wage: i64,
    /// Compulsory schooling years.
    pub schooling: i32,
    /// Conscription months.
    pub conscription: i32,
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

fn date(year: i32, month: u8, day: u8) -> LawDate {
    LawDate::new(year, month, day)
}

/// # Safety
/// `clauses` valid for `count`, `repeals` valid for `repeal_count`.
unsafe fn read_content(
    clauses: *const KodLawClause,
    count: usize,
    repeals: *const u32,
    repeal_count: usize,
) -> Result<(Vec<Clause>, BTreeSet<LawId>), KodStatus> {
    if (count > 0 && clauses.is_null()) || (repeal_count > 0 && repeals.is_null()) {
        set_error("null array");
        return Err(KodStatus::NullPointer);
    }
    if count > 64 || repeal_count > 64 {
        return Err(bad("too many entries"));
    }
    let raw = if count == 0 {
        &[][..]
    } else {
        // SAFETY: caller contract.
        unsafe { std::slice::from_raw_parts(clauses, count) }
    };
    let mut out = Vec::with_capacity(count);
    for c in raw {
        let p = Parameter::from_tag(c.parameter).ok_or_else(|| bad("parameter must be 0..=3"))?;
        let rule = RuleExpression::from_parts(p, c.value)
            .ok_or_else(|| bad("parameter value out of range"))?;
        let sanction = match c.sanction {
            0 => Sanction::None,
            1 => Sanction::Fine(c.sanction_value),
            2 => Sanction::Prison(
                u8::try_from(c.sanction_value).map_err(|_| bad("prison term out of range"))?,
            ),
            _ => return Err(bad("sanction must be 0..=2")),
        };
        out.push(Clause {
            rule,
            addressees: Addressee::from_tag(c.addressee)
                .ok_or_else(|| bad("addressee must be 0..=5"))?,
            scope: if c.province == 0 {
                Scope::National
            } else {
                Scope::Province(c.province)
            },
            enforcement: Enforcement {
                level: c.enforcement,
                sanction,
            },
        });
    }
    let reps = if repeal_count == 0 {
        BTreeSet::new()
    } else {
        // SAFETY: caller contract.
        unsafe { std::slice::from_raw_parts(repeals, repeal_count) }
            .iter()
            .map(|r| LawId(*r))
            .collect()
    };
    Ok((out, reps))
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodLegislation,
    body: impl FnOnce(&mut KodLegislation) -> KodStatus,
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

impl KodLegislation {
    /// Read-only state for other adapters (the budget reads the income tax in force).
    pub(crate) fn state(&self) -> &LegislationState {
        self.sim.state()
    }
}

fn new_handle(sim: Simulation<LegislationDomain>) -> *mut KodLegislation {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodLegislation {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty legislation registry (realism mode).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_create(
    abi_version: u32,
    out: *mut *mut KodLegislation,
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
            LegislationState::new(),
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
pub unsafe extern "C" fn kod_legislation_destroy(h: *mut KodLegislation) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Runs one command; `out_law` receives a new law id (else 0).
///
/// # Safety
/// `h` live handle; outputs null or valid.
unsafe fn run(
    h: *mut KodLegislation,
    command: LegislationCommand,
    out_code: *mut u32,
    out_law: *mut u32,
) -> KodStatus {
    let drafts = matches!(command, LegislationCommand::Draft { .. });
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
                    let created = report.events.iter().find_map(|e| match e {
                        LegislationEvent::Law(id) if drafts => Some(id.0),
                        _ => None,
                    });
                    (0, created.unwrap_or(0))
                }
                CommandOutcome::Rejected(e) => {
                    set_error(e.to_string());
                    (e.code(), 0)
                }
            };
            if !out_law.is_null() {
                write_out(out_law, created);
            }
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Creates a draft; `out_law` receives its id.
///
/// # Safety
/// `h` live handle; `title` valid for `len`; arrays valid for their counts;
/// outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_draft(
    h: *mut KodLegislation,
    polity: u32,
    title: *const u8,
    len: usize,
    clauses: *const KodLawClause,
    count: usize,
    repeals: *const u32,
    repeal_count: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
    out_law: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let title = try_status!(unsafe { read_str(title, len) });
    // SAFETY: forwarded.
    let (clauses, repeals) =
        try_status!(unsafe { read_content(clauses, count, repeals, repeal_count) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            LegislationCommand::Draft {
                polity,
                title,
                clauses,
                repeals,
                effective: date(year, month, day),
            },
            out_code,
            out_law,
        )
    }
}

/// Replaces the content of a draft.
///
/// # Safety
/// As [`kod_legislation_draft`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_edit(
    h: *mut KodLegislation,
    law: u32,
    title: *const u8,
    len: usize,
    clauses: *const KodLawClause,
    count: usize,
    repeals: *const u32,
    repeal_count: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let title = try_status!(unsafe { read_str(title, len) });
    // SAFETY: forwarded.
    let (clauses, repeals) =
        try_status!(unsafe { read_content(clauses, count, repeals, repeal_count) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            LegislationCommand::Edit {
                law: LawId(law),
                title,
                clauses,
                repeals,
                effective: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Introduces a draft. With a constitution handle the organ `by` must hold
/// the legislate power in that year (code 1 otherwise); without one the check
/// is skipped.
///
/// # Safety
/// `h` live handle; `constitution` null or live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_introduce(
    h: *mut KodLegislation,
    constitution: *mut KodConstitution,
    law: u32,
    by: u8,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    let organ = try_status!(Holder::from_tag(by).ok_or_else(|| bad("organ must be 0..=4")));
    if !constitution.is_null() {
        let mut reject = 0u32;
        // SAFETY: caller contract.
        let status = unsafe {
            with_handle(h, |c| {
                if let Some(l) = c.sim.state().laws.get(&LawId(law)) {
                    // SAFETY: caller guarantees a live constitution handle not used concurrently.
                    let cs = (*constitution).state();
                    if cs
                        .authorize(l.polity, organ, Action::Use(Power::Legislate), year)
                        .is_err()
                    {
                        set_error("the constitution does not give this organ the legislate power");
                        reject = 1;
                    }
                }
                KodStatus::Ok
            })
        };
        if status != KodStatus::Ok {
            return status;
        }
        if reject != 0 {
            if !out_code.is_null() {
                // SAFETY: caller contract.
                unsafe { write_out(out_code, reject) };
            }
            return KodStatus::Ok;
        }
    }
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            LegislationCommand::Introduce {
                law: LawId(law),
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Records the vote (seats) on an introduced law; a majority enacts it with
/// its effective date.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_vote(
    h: *mut KodLegislation,
    law: u32,
    yes: u16,
    no: u16,
    abstain: u16,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            LegislationCommand::Vote {
                law: LawId(law),
                vote: kod_legislation::LegislativeVote {
                    yes,
                    no,
                    abstain,
                    date: date(year, month, day),
                },
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Withdraws a draft or an introduced law.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_withdraw(
    h: *mut KodLegislation,
    law: u32,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            LegislationCommand::Withdraw {
                law: LawId(law),
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sandbox only: enacts a draft or introduced law without vote; logged.
/// Code 1 in realism mode.
///
/// # Safety
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_override(
    h: *mut KodLegislation,
    law: u32,
    reason: *const u8,
    len: usize,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            LegislationCommand::Override {
                law: LawId(law),
                reason,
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
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_set_mode(
    h: *mut KodLegislation,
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
            LegislationCommand::SetMode {
                mode,
                reason,
                date: date(year, month, day),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Policy in force in a polity (province 0 = national) at a date.
///
/// # Safety
/// `h` live handle; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_policy(
    h: *mut KodLegislation,
    polity: u32,
    province: u32,
    year: i32,
    month: u8,
    day: u8,
    out: *mut KodPolicy,
) -> KodStatus {
    if out.is_null() {
        set_error("null output pointer");
        return KodStatus::NullPointer;
    }
    let scope = if province == 0 {
        Scope::National
    } else {
        Scope::Province(province)
    };
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            let p = c.sim.state().policy(polity, scope, date(year, month, day));
            write_out(
                out,
                KodPolicy {
                    income_tax: p.income_tax.map_or(-1, i32::from),
                    minimum_wage: p.minimum_wage.unwrap_or(-1),
                    schooling: p.schooling.map_or(-1, i32::from),
                    conscription: p.conscription.map_or(-1, i32::from),
                },
            )
        })
    }
}

/// Applies the laws in force at the date to the civil service of the polity
/// (F-12): a minimum wage raises the salary per post to its floor. Code 2
/// without civil service, 0 otherwise; `out_salary` receives the salary.
///
/// # Safety
/// `h`, `adm` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_sync_administration(
    h: *mut KodLegislation,
    adm: *mut KodAdministration,
    polity: u32,
    year: i32,
    month: u8,
    day: u8,
    out_code: *mut u32,
    out_salary: *mut i64,
) -> KodStatus {
    if adm.is_null() {
        set_error("null administration handle");
        return KodStatus::NullPointer;
    }
    let mut floor = None;
    // SAFETY: forwarded.
    let status = unsafe {
        with_handle(h, |c| {
            floor = c
                .sim
                .state()
                .policy(polity, Scope::National, date(year, month, day))
                .minimum_wage
                .map(salary_floor);
            KodStatus::Ok
        })
    };
    if status != KodStatus::Ok {
        return status;
    }
    // SAFETY: caller guarantees a live administration handle.
    let current = unsafe { (*adm).state() }
        .services
        .get(&polity)
        .map(|s| s.salary);
    let (code, salary) = match current {
        None => {
            set_error("polity has no civil service");
            (2, 0)
        }
        Some(salary) => match floor {
            Some(f) if f > salary => {
                let mut code = 0;
                // SAFETY: forwarded caller contract.
                let s = unsafe {
                    administration::submit(
                        adm,
                        AdministrationCommand::SetSalary { polity, salary: f },
                        &mut code,
                    )
                };
                if s != KodStatus::Ok {
                    return s;
                }
                (code, if code == 0 { f } else { salary })
            }
            _ => (0, salary),
        },
    };
    if !out_salary.is_null() {
        // SAFETY: caller contract.
        unsafe { write_out(out_salary, salary) };
    }
    if out_code.is_null() {
        KodStatus::Ok
    } else {
        // SAFETY: caller contract.
        unsafe { write_out(out_code, code) }
    }
}

/// Impact preview of a law if it were in force on its effective date, against
/// the civil service of its polity (`adm` may be null): salary floor, staff
/// cost before and after, effective tax rate and the other parameters.
pub fn preview_json(
    state: &LegislationState,
    adm: Option<&kod_administration::AdministrationState>,
    law: u32,
) -> Option<String> {
    let l = state.laws.get(&LawId(law))?;
    let mut after = state.policy(l.polity, Scope::National, l.effective);
    for c in l.clauses.iter().filter(|c| c.scope == Scope::National) {
        match c.rule {
            RuleExpression::IncomeTax(v) => after.income_tax = Some(v),
            RuleExpression::MinimumWage(v) => after.minimum_wage = Some(v),
            RuleExpression::CompulsorySchooling(v) => after.schooling = Some(v),
            RuleExpression::Conscription(v) => after.conscription = Some(v),
        }
    }
    let svc = adm.and_then(|a| a.services.get(&l.polity));
    let cap = adm.and_then(|a| a.capacity(l.polity));
    let salary = svc.map_or(0, |s| s.salary);
    let floor = after.minimum_wage.map(salary_floor);
    let salary_after = floor.map_or(salary, |f| f.max(salary));
    let staff = cap.as_ref().map_or(0, |c| c.staff) as i64;
    let enforcement = cap.as_ref().map_or(0, |c| c.tax_enforcement);
    let opt = |v: Option<i64>| v.map_or("null".to_string(), |v| v.to_string());
    Some(format!(
        "{{\"law\":{law},\"polity\":{},\"effective\":\"{:04}-{:02}-{:02}\",\"civil_service\":{},\"salary\":{salary},\"salary_floor\":{},\"salary_after\":{salary_after},\"staff\":{staff},\"cost_now\":{},\"cost_after\":{},\"income_tax\":{},\"tax_enforcement\":{enforcement},\"effective_tax\":{},\"minimum_wage\":{},\"schooling\":{},\"conscription\":{},\"conflicts\":[{}]}}",
        l.polity,
        l.effective.year,
        l.effective.month,
        l.effective.day,
        svc.is_some(),
        opt(floor),
        staff.saturating_mul(salary),
        staff.saturating_mul(salary_after),
        opt(after.income_tax.map(i64::from)),
        opt(after
            .income_tax
            .map(|t| i64::from(effective_tax(t, enforcement)))),
        opt(after.minimum_wage),
        opt(after.schooling.map(i64::from)),
        opt(after.conscription.map(i64::from)),
        state
            .conflicts(l)
            .iter()
            .map(|c| c.0.to_string())
            .collect::<Vec<_>>()
            .join(",")
    ))
}

/// Copies the impact preview of a law (two-call pattern). `adm` may be null.
///
/// # Safety
/// `h` live handle; `adm` null or live handle; `buf` null or valid for `cap`;
/// `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_preview_json(
    h: *mut KodLegislation,
    adm: *mut KodAdministration,
    law: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            // SAFETY: caller guarantees `adm` null or live.
            let a = if adm.is_null() {
                None
            } else {
                Some((*adm).state())
            };
            match preview_json(c.sim.state(), a, law) {
                Some(json) => copy_out(json.as_bytes(), buf, cap, out_len),
                None => {
                    set_error("unknown law");
                    KodStatus::InvalidArgument
                }
            }
        })
    }
}

fn date_json(o: &mut String, d: LawDate) {
    let _ = write!(o, "\"{:04}-{:02}-{:02}\"", d.year, d.month, d.day);
}

/// JSON snapshot: mode, log and the laws of one polity (0 = all) with the
/// policy in force at the date.
pub fn view_json(state: &LegislationState, polity: u32, at: LawDate) -> String {
    let mut o = format!("{{\"mode\":{},\"laws\":[", state.mode as u8);
    for (i, l) in state
        .laws
        .values()
        .filter(|l| polity == 0 || l.polity == polity)
        .enumerate()
    {
        if i > 0 {
            o.push(',');
        }
        let (status, since, until) = match l.status {
            LawStatus::Draft => ("draft", None, None),
            LawStatus::Introduced(d) => ("introduced", Some(d), None),
            LawStatus::Enacted(d) => ("enacted", Some(d), None),
            LawStatus::Rejected(d) => ("rejected", Some(d), None),
            LawStatus::Withdrawn(d) => ("withdrawn", Some(d), None),
            LawStatus::Repealed(a, b) => ("repealed", Some(a), Some(b)),
        };
        let _ = write!(o, "{{\"id\":{},\"polity\":{},\"title\":", l.id.0, l.polity);
        json_str(&mut o, &l.title);
        let _ = write!(
            o,
            ",\"status\":\"{status}\",\"in_force\":{},\"sandbox\":{},\"effective\":",
            l.in_force(at),
            l.sandbox
        );
        date_json(&mut o, l.effective);
        o.push_str(",\"since\":");
        match since {
            Some(d) => date_json(&mut o, d),
            None => o.push_str("null"),
        }
        o.push_str(",\"until\":");
        match until {
            Some(d) => date_json(&mut o, d),
            None => o.push_str("null"),
        }
        match l.vote {
            Some(v) => {
                let _ = write!(
                    o,
                    ",\"vote\":{{\"yes\":{},\"no\":{},\"abstain\":{}}}",
                    v.yes, v.no, v.abstain
                );
            }
            None => o.push_str(",\"vote\":null"),
        }
        let _ = write!(
            o,
            ",\"repeals\":[{}],\"clauses\":[",
            l.repeals
                .iter()
                .map(|r| r.0.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        for (j, c) in l.clauses.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            let (sanction, sv) = match c.enforcement.sanction {
                Sanction::None => (0, 0),
                Sanction::Fine(f) => (1, f),
                Sanction::Prison(m) => (2, i64::from(m)),
            };
            let _ = write!(
                o,
                "{{\"parameter\":{},\"value\":{},\"addressee\":{},\"province\":{},\"enforcement\":{},\"sanction\":{sanction},\"sanction_value\":{sv}}}",
                c.rule.parameter() as u8,
                c.rule.value(),
                c.addressees as u8,
                match c.scope {
                    Scope::National => 0,
                    Scope::Province(p) => p,
                },
                c.enforcement.level
            );
        }
        o.push_str("]}");
    }
    o.push_str("],\"policy\":");
    let p = state.policy(polity, Scope::National, at);
    let opt = |v: Option<i64>| v.map_or("null".to_string(), |v| v.to_string());
    let _ = write!(
        o,
        "{{\"date\":\"{:04}-{:02}-{:02}\",\"income_tax\":{},\"minimum_wage\":{},\"schooling\":{},\"conscription\":{}}},\"log\":[",
        at.year,
        at.month,
        at.day,
        opt(p.income_tax.map(i64::from)),
        opt(p.minimum_wage),
        opt(p.schooling.map(i64::from)),
        opt(p.conscription.map(i64::from))
    );
    for (i, l) in state.log.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let (kind, d, reason) = match l {
            LogEntry::Override { date, reason, .. } => ("override", *date, reason),
            LogEntry::ModeChanged { date, reason, .. } => ("mode", *date, reason),
        };
        let _ = write!(o, "{{\"kind\":\"{kind}\",\"date\":");
        date_json(&mut o, d);
        o.push_str(",\"reason\":");
        json_str(&mut o, reason);
        o.push('}');
    }
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view for one polity (0 = all) at a date (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_view_json(
    h: *mut KodLegislation,
    polity: u32,
    year: i32,
    month: u8,
    day: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, date(year, month, day)).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.legislation`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_save(
    h: *mut KodLegislation,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_legislation_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_legislation_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodLegislation,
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
        match SaveFile::load::<LegislationDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates legislation invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
