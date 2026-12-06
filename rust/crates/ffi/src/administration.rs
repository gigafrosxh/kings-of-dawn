//! F-12 administration over the C ABI (`kod_administration_*`, #22).
//! Every command runs as one simulation tick; the validation result comes back
//! through `out_code` (0 = applied, otherwise `CommandError::code()`: 1
//! unauthorized, 2 unknown target, 3 invalid argument, 4 conflict).
//! `kod_administration_view_json` is the read-only snapshot for the ministries
//! panel. Polity ids are `kod_polity` ids, person ids `kod_person` ids.
//! Money is in whole currency units (`int64_t`).
//!
//! Stable tags: portfolios 0..=8 (interior, finance, justice, education,
//! health, defence, foreign, economy, infrastructure); functions 0..=7
//! (general, taxation, police, courts, schools, health, roads, statistics);
//! federalism 0..=2 (unitary, decentralised, federal); modes 0..=1 (realism,
//! sandbox); booking kinds 0..=2 (opening, deposit, payment).

use std::fmt::Write as _;

use kod_administration::{
    AdministrationCommand, AdministrationDomain, AdministrationEvent, AdministrationState,
    AgencyId, Federalism, Function, LogEntry, MinistryId, Mode, Portfolio,
};
use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};

use super::person::KodPerson;
use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque administration registry handle.
pub struct KodAdministration {
    sim: Simulation<AdministrationDomain>,
    sequence: u64,
    poisoned: bool,
}

/// Number of most recent journal entries in the JSON view.
pub const VIEW_JOURNAL: usize = 24;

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

fn portfolio(tag: u8) -> Result<Portfolio, KodStatus> {
    Portfolio::from_tag(tag).ok_or_else(|| bad("portfolio must be 0..=8"))
}

fn function(tag: u8) -> Result<Function, KodStatus> {
    Function::from_tag(tag).ok_or_else(|| bad("function must be 0..=7"))
}

fn federalism(tag: u8) -> Result<Federalism, KodStatus> {
    Federalism::from_tag(tag).ok_or_else(|| bad("federalism must be 0..=2"))
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodAdministration,
    body: impl FnOnce(&mut KodAdministration) -> KodStatus,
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

impl KodAdministration {
    /// Read-only state for other adapters (legislation previews and applies effects).
    pub(crate) fn state(&self) -> &AdministrationState {
        self.sim.state()
    }
}

/// Runs one administration command for another adapter (one tick, code out).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
pub(crate) unsafe fn submit(
    h: *mut KodAdministration,
    command: AdministrationCommand,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run_plain(h, command, out_code) }
}

fn new_handle(sim: Simulation<AdministrationDomain>) -> *mut KodAdministration {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodAdministration {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty administration registry (realism mode).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_create(
    abi_version: u32,
    out: *mut *mut KodAdministration,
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
            AdministrationState::new(),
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
pub unsafe extern "C" fn kod_administration_destroy(h: *mut KodAdministration) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// What a command reports back besides its code.
#[derive(Clone, Copy)]
enum Created {
    None,
    Ministry,
    Agency,
    Paid,
}

/// Runs one command; `out_value` receives the new ministry or agency id or
/// the amount paid by a settlement (else 0).
///
/// # Safety
/// `h` live handle; `out_code`/`out_value` null or valid.
unsafe fn run(
    h: *mut KodAdministration,
    command: AdministrationCommand,
    created: Created,
    out_code: *mut u32,
    out_value: *mut i64,
) -> KodStatus {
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
            let (code, value) = match crate::own_outcome(&report.commands, c.sequence) {
                CommandOutcome::Applied => {
                    let value = report.events.iter().find_map(|e| match (created, e) {
                        (Created::Ministry, AdministrationEvent::Ministry(m)) => {
                            Some(i64::from(m.0))
                        }
                        (Created::Agency, AdministrationEvent::Agency(a)) => Some(i64::from(a.0)),
                        (Created::Paid, AdministrationEvent::Settled { paid, .. }) => Some(*paid),
                        _ => None,
                    });
                    (0, value.unwrap_or(0))
                }
                CommandOutcome::Rejected(e) => {
                    set_error(e.to_string());
                    (e.code(), 0)
                }
            };
            if !out_value.is_null() {
                write_out(out_value, value);
            }
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// # Safety
/// As [`run`]; `out_id` null or valid.
unsafe fn run_id(
    h: *mut KodAdministration,
    command: AdministrationCommand,
    created: Created,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let mut value = 0i64;
    // SAFETY: forwarded; `value` is a local.
    let status = unsafe { run(h, command, created, out_code, &mut value) };
    if status == KodStatus::Ok && !out_id.is_null() {
        // SAFETY: caller contract; ids fit u32 by construction.
        unsafe { write_out(out_id, value as u32) };
    }
    status
}

/// # Safety
/// As [`run`] without extra output.
unsafe fn run_plain(
    h: *mut KodAdministration,
    command: AdministrationCommand,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, command, Created::None, out_code, std::ptr::null_mut()) }
}

/// Establishes the civil service of a polity: opening treasury, yearly
/// salary per post, base corruption % and federal structure with local
/// autonomy % (unitary ≤ 30, decentralised ≤ 60, federal ≥ 20).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_establish(
    h: *mut KodAdministration,
    polity: u32,
    treasury: i64,
    salary: i64,
    corruption: u8,
    federalism_tag: u8,
    autonomy: u8,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    let federalism = try_status!(federalism(federalism_tag));
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::Establish {
                polity,
                treasury,
                salary,
                corruption,
                federalism,
                autonomy,
                year,
            },
            out_code,
        )
    }
}

/// Founds a ministry with a central office whose staff target is
/// `staff_needed`; `out_ministry` receives its id. One per portfolio and
/// polity; in realism mode only from the portfolio's first year.
///
/// # Safety
/// `h` live handle; `name` valid for `len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_found_ministry(
    h: *mut KodAdministration,
    polity: u32,
    portfolio_tag: u8,
    name: *const u8,
    len: usize,
    staff_needed: u32,
    year: i32,
    out_code: *mut u32,
    out_ministry: *mut u32,
) -> KodStatus {
    let portfolio = try_status!(portfolio(portfolio_tag));
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, len) });
    // SAFETY: forwarded.
    unsafe {
        run_id(
            h,
            AdministrationCommand::FoundMinistry {
                polity,
                portfolio,
                name,
                staff_needed,
                year,
            },
            Created::Ministry,
            out_code,
            out_ministry,
        )
    }
}

/// Dissolves a ministry with its agencies.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_dissolve_ministry(
    h: *mut KodAdministration,
    ministry: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::DissolveMinistry(MinistryId(ministry)),
            out_code,
        )
    }
}

/// Adds an agency to a ministry; `out_agency` receives its id. Tax agencies
/// (function 1) belong to the finance ministry.
///
/// # Safety
/// `h` live handle; `name` valid for `len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_found_agency(
    h: *mut KodAdministration,
    ministry: u32,
    name: *const u8,
    len: usize,
    function_tag: u8,
    staff_needed: u32,
    out_code: *mut u32,
    out_agency: *mut u32,
) -> KodStatus {
    let function = try_status!(function(function_tag));
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, len) });
    // SAFETY: forwarded.
    unsafe {
        run_id(
            h,
            AdministrationCommand::FoundAgency {
                ministry: MinistryId(ministry),
                name,
                function,
                staff_needed,
            },
            Created::Agency,
            out_code,
            out_agency,
        )
    }
}

/// Closes an agency (a ministry keeps at least one).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_close_agency(
    h: *mut KodAdministration,
    agency: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::CloseAgency(AgencyId(agency)),
            out_code,
        )
    }
}

/// Hires or dismisses staff of an agency (no money moves).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_set_staff(
    h: *mut KodAdministration,
    agency: u32,
    staff: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::SetStaff {
                agency: AgencyId(agency),
                staff,
            },
            out_code,
        )
    }
}

/// Sets the yearly budget allocation of a ministry (booked by settle).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_set_budget(
    h: *mut KodAdministration,
    ministry: u32,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::SetBudget {
                ministry: MinistryId(ministry),
                amount,
            },
            out_code,
        )
    }
}

/// Appoints a minister (`person` 0 leaves the post vacant). Changes
/// responsibility only. With a person handle the person must exist (code 2),
/// live in `year` and belong to the ministry's polity by origin or by an
/// office there (code 4).
///
/// # Safety
/// `h` live handle; `persons` null or live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_appoint_minister(
    h: *mut KodAdministration,
    persons: *mut KodPerson,
    ministry: u32,
    person: u32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    if person != 0 && !persons.is_null() {
        let mut reject = 0u32;
        // SAFETY: caller contract.
        let status = unsafe {
            with_handle(h, |c| {
                // SAFETY: caller guarantees a live person handle not used concurrently.
                let ps = (*persons).state();
                let polity = c
                    .sim
                    .state()
                    .ministries
                    .get(&MinistryId(ministry))
                    .map(|m| m.polity);
                let pid = kod_person::PersonId(person);
                let code = match (polity, ps.persons.get(&pid)) {
                    (None, _) => 0, // unknown ministry: reported by the command
                    (_, None) => {
                        set_error("unknown person");
                        2
                    }
                    (Some(_), Some(p)) if !p.alive_in(year) => {
                        set_error("person does not live in that year");
                        4
                    }
                    (Some(pol), Some(p)) => {
                        let holds = ps
                            .offices_of(pid)
                            .into_iter()
                            .filter_map(|o| ps.offices.get(&o))
                            .any(|o| o.polity == pol);
                        if p.data.origin == Some(pol) || holds {
                            0
                        } else {
                            set_error("person does not belong to the ministry's polity");
                            4
                        }
                    }
                };
                reject = code;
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
        run_plain(
            h,
            AdministrationCommand::AppointMinister {
                ministry: MinistryId(ministry),
                person: (person != 0).then_some(person),
            },
            out_code,
        )
    }
}

/// Sets the yearly salary per post.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_set_salary(
    h: *mut KodAdministration,
    polity: u32,
    salary: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::SetSalary { polity, salary },
            out_code,
        )
    }
}

/// Sets the federal structure and local autonomy %.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_set_federalism(
    h: *mut KodAdministration,
    polity: u32,
    federalism_tag: u8,
    autonomy: u8,
    out_code: *mut u32,
) -> KodStatus {
    let federalism = try_status!(federalism(federalism_tag));
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::SetFederalism {
                polity,
                federalism,
                autonomy,
            },
            out_code,
        )
    }
}

/// Books the budget payments of `year` from the treasury (pro rata when it
/// does not suffice); `out_paid` receives the total paid. Each year once and
/// after every settled year.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_settle(
    h: *mut KodAdministration,
    polity: u32,
    year: i32,
    out_code: *mut u32,
    out_paid: *mut i64,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            AdministrationCommand::Settle { polity, year },
            Created::Paid,
            out_code,
            out_paid,
        )
    }
}

/// Sandbox only: deposits money into a treasury; logged with year and
/// reason. Code 1 in realism mode.
///
/// # Safety
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_deposit(
    h: *mut KodAdministration,
    polity: u32,
    amount: i64,
    reason: *const u8,
    len: usize,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::Deposit {
                polity,
                amount,
                reason,
                year,
            },
            out_code,
        )
    }
}

/// Sandbox only: sets the base corruption %; logged. Code 1 in realism mode.
///
/// # Safety
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_set_corruption(
    h: *mut KodAdministration,
    polity: u32,
    corruption: u8,
    reason: *const u8,
    len: usize,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::SetCorruption {
                polity,
                corruption,
                reason,
                year,
            },
            out_code,
        )
    }
}

/// Removes the civil service and ministries of a polity (journal stays).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_abolish(
    h: *mut KodAdministration,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run_plain(h, AdministrationCommand::Abolish(polity), out_code) }
}

/// Switches between realism (0) and sandbox (1); logged.
///
/// # Safety
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_set_mode(
    h: *mut KodAdministration,
    mode: u8,
    reason: *const u8,
    len: usize,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    let mode = try_status!(Mode::from_tag(mode).ok_or_else(|| bad("mode must be 0..=1")));
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe {
        run_plain(
            h,
            AdministrationCommand::SetMode { mode, reason, year },
            out_code,
        )
    }
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or("null".into(), |v| v.to_string())
}

/// JSON snapshot: mode, sandbox log and, per polity (all with `polity` 0),
/// civil service, capacity, ministries with agencies and the latest journal
/// entries.
pub fn view_json(state: &AdministrationState, polity: u32) -> String {
    let mut o = format!("{{\"mode\":{},\"polities\":[", state.mode as u8);
    let mut first = true;
    for (p, s) in state
        .services
        .iter()
        .filter(|(p, _)| polity == 0 || **p == polity)
    {
        if !first {
            o.push(',');
        }
        first = false;
        let _ = write!(
            o,
            "{{\"polity\":{p},\"treasury\":{},\"opening\":{},\"deposits\":{},\"payments\":{},\"salary\":{},\"corruption\":{},\"federalism\":{},\"autonomy\":{},\"settled\":[{}],",
            s.treasury,
            s.opening,
            s.deposits,
            s.payments,
            s.salary,
            s.corruption,
            s.federalism as u8,
            s.autonomy,
            s.settled
                .iter()
                .map(|y| y.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        let c = state.capacity(*p).expect("service exists");
        let _ = write!(
            o,
            "\"capacity\":{{\"capacity\":{},\"staffing\":{},\"funding\":{},\"tax_enforcement\":{},\"corruption_risk\":{},\"staff\":{},\"staff_needed\":{},\"budget\":{}}},\"ministries\":[",
            c.capacity,
            c.staffing,
            c.funding,
            c.tax_enforcement,
            c.corruption_risk,
            c.staff,
            c.staff_needed,
            c.budget
        );
        for (i, (m, mc)) in state
            .ministries
            .values()
            .filter(|m| m.polity == *p)
            .zip(&c.ministries)
            .enumerate()
        {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"id\":{},\"portfolio\":{},\"name\":",
                m.id.0, m.portfolio as u8
            );
            json_str(&mut o, &m.name);
            let _ = write!(
                o,
                ",\"minister\":{},\"budget\":{},\"founded\":{},\"paid\":{},\"paid_year\":{},\"staff\":{},\"staff_needed\":{},\"staffing\":{},\"funding\":{},\"corruption_risk\":{},\"performance\":{},\"cost\":{},\"agencies\":[",
                opt(m.minister),
                m.budget,
                m.founded,
                m.paid,
                opt(m.paid_year),
                m.staff(),
                m.staff_needed(),
                mc.staffing,
                mc.funding,
                mc.corruption_risk,
                mc.performance,
                mc.cost
            );
            for (j, a) in m.agencies.values().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                let _ = write!(o, "{{\"id\":{},\"name\":", a.id.0);
                json_str(&mut o, &a.name);
                let _ = write!(
                    o,
                    ",\"function\":{},\"staff\":{},\"staff_needed\":{}}}",
                    a.function as u8, a.staff, a.staff_needed
                );
            }
            o.push_str("]}");
        }
        o.push_str("],\"journal\":[");
        let entries: Vec<_> = state.journal.iter().filter(|b| b.polity == *p).collect();
        let skip = entries.len().saturating_sub(VIEW_JOURNAL);
        for (i, b) in entries.iter().skip(skip).enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"year\":{},\"kind\":{},\"ministry\":{},\"amount\":{}}}",
                b.year,
                b.kind as u8,
                opt(b.ministry.map(|m| m.0)),
                b.amount
            );
        }
        o.push_str("]}");
    }
    o.push_str("],\"log\":[");
    for (i, l) in state.log.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let reason = match l {
            LogEntry::Deposit {
                polity,
                year,
                amount,
                reason,
            } => {
                let _ = write!(
                    o,
                    "{{\"kind\":\"deposit\",\"polity\":{polity},\"year\":{year},\"amount\":{amount},\"reason\":"
                );
                reason
            }
            LogEntry::Corruption {
                polity,
                year,
                corruption,
                reason,
            } => {
                let _ = write!(
                    o,
                    "{{\"kind\":\"corruption\",\"polity\":{polity},\"year\":{year},\"corruption\":{corruption},\"reason\":"
                );
                reason
            }
            LogEntry::ModeChanged { year, mode, reason } => {
                let _ = write!(
                    o,
                    "{{\"kind\":\"mode\",\"mode\":{},\"year\":{year},\"reason\":",
                    *mode as u8
                );
                reason
            }
        };
        json_str(&mut o, reason);
        o.push('}');
    }
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view for one polity (0 = all) (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_view_json(
    h: *mut KodAdministration,
    polity: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.administration`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_save(
    h: *mut KodAdministration,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_administration_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_administration_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodAdministration,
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
        match SaveFile::load::<AdministrationDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates administration invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
