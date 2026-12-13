//! F-23 education, health and welfare state over the C ABI (`kod_welfare_*`,
//! #33).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-welfare`: areas
//! 0 education, 1 health, 2 pensions, 3 benefits; levels 0 none, 1 school,
//! 2 vocational, 3 university; places 0 school, 1 training, 2 university;
//! staff 0 teacher, 1 doctor; benefits 0 assistance, 1 insurance,
//! 2 unemployment, 3 child; modes 0 realism, 1 sandbox.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_welfare::{
    Area, BenefitId, BenefitKind, EDU_DELAY, Level, Mode, PENSION_SINCE, PlaceKind, RegionId,
    Staff, WelfareCommand, WelfareDomain, WelfareState, seed_fixture_at,
};

use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most yearly records in the JSON view (the newest).
pub const VIEW_HISTORY: usize = 60;
/// Most log entries in the JSON view (the newest).
pub const VIEW_LOG: usize = 20;

/// Opaque handle of the welfare registry.
pub struct KodWelfare {
    state: WelfareState,
    poisoned: bool,
}

unsafe fn with_welfare(
    h: *mut KodWelfare,
    body: impl FnOnce(&mut KodWelfare) -> KodStatus,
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

fn new_handle(state: WelfareState) -> *mut KodWelfare {
    Box::into_raw(Box::new(KodWelfare {
        state,
        poisoned: false,
    }))
}

fn bad(what: &str) -> KodStatus {
    set_error(what);
    KodStatus::InvalidArgument
}

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

/// Runs a command; `next_id` reads the id the command creates.
///
/// # Safety
/// `h` live handle; `out_code`, `out_id` null or valid.
unsafe fn run(
    h: *mut KodWelfare,
    command: WelfareCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&WelfareState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_welfare(h, |d| {
            let code = match d.state.validate(&command) {
                Ok(()) => {
                    let id = next_id(&d.state);
                    d.state.apply(&command);
                    if !out_id.is_null() {
                        out_id.write(id);
                    }
                    0
                }
                Err(e) => {
                    set_error(e.to_string());
                    e.code()
                }
            };
            if out_code.is_null() {
                if code == 0 {
                    KodStatus::Ok
                } else {
                    KodStatus::SubmitRejected
                }
            } else {
                write_out(out_code, code)
            }
        })
    }
}

fn no_id(_: &WelfareState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodWelfare, command: WelfareCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut(), no_id) }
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

fn check_year(year: i32) -> Result<(), KodStatus> {
    if kod_welfare::YEAR_RANGE.contains(&year) {
        Ok(())
    } else {
        Err(bad("year out of range"))
    }
}

/// Creates an empty registry starting in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodWelfare,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(WelfareState::new(year))) }
    })
}

/// Creates a registry with the fictional example state in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodWelfare,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(seed_fixture_at(year))) }
    })
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_destroy(h: *mut KodWelfare) {
    if h.is_null() {
        return;
    }
    // SAFETY: caller passes a handle from this library exactly once.
    let _ = guard(|| {
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Switches realism (0) and sandbox (1).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_set_mode(
    h: *mut KodWelfare,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::SetMode { mode }, out_code) }
}

/// Adds a region; `education` points to four per-mille shares (none,
/// school, vocational, university) summing to 1000; `out_id` receives its
/// id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `education` valid for four
/// values; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_add_region(
    h: *mut KodWelfare,
    name: *const u8,
    name_len: usize,
    people: u64,
    children: u64,
    elderly: u64,
    education: *const u16,
    access: u16,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    if education.is_null() {
        set_error("null education");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees four readable values.
    let education = unsafe { std::slice::from_raw_parts(education, Level::ALL.len()) }.to_vec();
    let c = WelfareCommand::AddRegion {
        name,
        people,
        children,
        elderly,
        education,
        access,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_region) }
}

/// Builds (`delta` > 0) or closes places of `kind` (0 school, 1 training,
/// 2 university).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_change_places(
    h: *mut KodWelfare,
    region: u32,
    kind: u8,
    delta: i64,
    out_code: *mut u32,
) -> KodStatus {
    let Some(kind) = PlaceKind::from_tag(kind) else {
        return bad("place: 0 school, 1 training, 2 university");
    };
    let c = WelfareCommand::ChangePlaces {
        region: RegionId(region),
        kind,
        delta,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Hires (`delta` > 0) or dismisses staff (0 teachers, 1 doctors).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_change_staff(
    h: *mut KodWelfare,
    region: u32,
    staff: u8,
    delta: i64,
    out_code: *mut u32,
) -> KodStatus {
    let Some(staff) = Staff::from_tag(staff) else {
        return bad("staff: 0 teacher, 1 doctor");
    };
    let c = WelfareCommand::ChangeStaff {
        region: RegionId(region),
        staff,
        delta,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds (`delta` > 0) or removes hospital beds.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_change_beds(
    h: *mut KodWelfare,
    region: u32,
    delta: i64,
    out_code: *mut u32,
) -> KodStatus {
    let c = WelfareCommand::ChangeBeds {
        region: RegionId(region),
        delta,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the access to care of a region (sandbox, logged with `reason`).
///
/// # Safety
/// `h` live handle; `reason` valid for `reason_len`; `out_code` null or
/// valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_set_access(
    h: *mut KodWelfare,
    region: u32,
    access: u16,
    reason: *const u8,
    reason_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, reason_len) });
    let c = WelfareCommand::SetAccess {
        region: RegionId(region),
        access,
        reason,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the yearly allocation of an area (0 education, 1 health,
/// 2 pensions, 3 benefits).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_set_allocation(
    h: *mut KodWelfare,
    area: u8,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    let Some(area) = Area::from_tag(area) else {
        return bad("area: 0 education, 1 health, 2 pensions, 3 benefits");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::SetAllocation { area, amount }, out_code) }
}

/// Sets the yearly revenue.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_set_revenue(
    h: *mut KodWelfare,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::SetRevenue { amount }, out_code) }
}

/// Deposits into the treasury (sandbox, logged with `reason`).
///
/// # Safety
/// `h` live handle; `reason` valid for `reason_len`; `out_code` null or
/// valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_deposit(
    h: *mut KodWelfare,
    amount: i64,
    reason: *const u8,
    reason_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, reason_len) });
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::Deposit { amount, reason }, out_code) }
}

/// Sets retirement age and yearly pension per retiree (0 abolishes it).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_set_pension(
    h: *mut KodWelfare,
    age: u8,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::SetPension { age, amount }, out_code) }
}

/// Enacts a benefit of `kind` for `share` ‰ of its base; `out_id` receives
/// its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_enact_benefit(
    h: *mut KodWelfare,
    name: *const u8,
    name_len: usize,
    kind: u8,
    share: u16,
    amount: i64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = BenefitKind::from_tag(kind) else {
        return bad("benefit: 0 assistance, 1 insurance, 2 unemployment, 3 child");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = WelfareCommand::EnactBenefit {
        name,
        kind,
        share,
        amount,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_benefit) }
}

/// Changes share and amount of a benefit.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_change_benefit(
    h: *mut KodWelfare,
    benefit: u32,
    share: u16,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    let c = WelfareCommand::ChangeBenefit {
        benefit: BenefitId(benefit),
        share,
        amount,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Repeals a benefit.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_repeal_benefit(
    h: *mut KodWelfare,
    benefit: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = WelfareCommand::RepealBenefit {
        benefit: BenefitId(benefit),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Starts an epidemic (sandbox, logged); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_start_epidemic(
    h: *mut KodWelfare,
    region: u32,
    name: *const u8,
    name_len: usize,
    r0: u16,
    lethality: u16,
    infected: u64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = WelfareCommand::StartEpidemic {
        region: RegionId(region),
        name,
        r0,
        lethality,
        infected,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_epidemic) }
}

/// Moves to a later year without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_sync_year(
    h: *mut KodWelfare,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::SyncYear { year }, out_code) }
}

/// Simulates one year: settles the budget, enrols a cohort, lets cohorts
/// arrive, updates health and mortality, spreads epidemics.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_advance_year(
    h: *mut KodWelfare,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, WelfareCommand::AdvanceYear { seed }, out_code) }
}

fn opt_year(o: &mut String, y: Option<i32>) {
    match y {
        Some(y) => {
            let _ = write!(o, "{y}");
        }
        None => o.push_str("null"),
    }
}

fn list<T>(o: &mut String, items: &[T], mut each: impl FnMut(&mut String, &T)) {
    for (i, x) in items.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        each(o, x);
    }
}

/// JSON snapshot of the registry.
pub fn view_json(s: &WelfareState) -> String {
    let ind = s.indicators();
    let edu = s.funding(Area::Education);
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"people\":{},\"treasury\":{},\"revenue\":{},\"delay\":{EDU_DELAY},\"indicators\":{{\"literacy\":{},\"coverage\":{},\"pension_funding\":{},\"benefit_funding\":{},\"life_expectancy\":{},\"mortality\":{},\"enrolment\":{},\"school_places\":{},\"beds\":{},\"retirees\":{},\"epidemics\":{}}},\"areas\":[",
        s.year,
        s.mode.tag(),
        s.people(),
        s.treasury,
        s.revenue,
        ind.literacy,
        ind.coverage,
        ind.pension_funding,
        ind.benefit_funding,
        ind.life_expectancy,
        ind.mortality,
        ind.enrolment,
        ind.school_places,
        ind.beds,
        ind.retirees,
        ind.epidemics
    );
    list(&mut o, Area::ALL, |o, a| {
        let _ = write!(
            o,
            "{{\"area\":{},\"allocation\":{},\"need\":{},\"funded\":{},\"cover\":{}}}",
            a.tag(),
            s.allocated(*a),
            s.need(*a),
            s.funding(*a),
            s.cover(*a)
        );
    });
    let _ = write!(
        o,
        "],\"pension\":{{\"age\":{},\"amount\":{},\"retirees\":{},\"since\":{PENSION_SINCE}}},\"benefits\":[",
        s.pension.age,
        s.pension.amount,
        s.retirees()
    );
    let benefits: Vec<_> = s.benefits.values().collect();
    list(&mut o, &benefits, |o, b| {
        let _ = write!(o, "{{\"id\":{},\"name\":", b.id.0);
        json_str(o, &b.name);
        let _ = write!(
            o,
            ",\"kind\":{},\"share\":{},\"amount\":{},\"recipients\":{},\"cost\":{},\"since\":{},\"funded\":{}}}",
            b.kind.tag(),
            b.share,
            b.amount,
            s.recipients(b.kind, b.share),
            s.benefit_cost(b.kind, b.share, b.amount),
            b.since,
            b.funded
        );
    });
    o.push_str("],\"kinds\":[");
    list(&mut o, BenefitKind::ALL, |o, k| {
        let _ = write!(o, "{{\"kind\":{},\"since\":{}}}", k.tag(), k.since());
    });
    o.push_str("],\"places\":[");
    list(&mut o, PlaceKind::ALL, |o, k| {
        let _ = write!(
            o,
            "{{\"kind\":{},\"since\":{},\"cost\":{}}}",
            k.tag(),
            k.since(),
            k.cost()
        );
    });
    o.push_str("],\"regions\":[");
    let regions: Vec<_> = s.regions.values().collect();
    list(&mut o, &regions, |o, r| {
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id.0);
        json_str(o, &r.name);
        let cohort = WelfareState::cohort(r, edu);
        let _ = write!(
            o,
            ",\"people\":{},\"children\":{},\"elderly\":{},\"education\":[{},{},{},{}],\"cohort\":[{},{},{},{}],\"literacy\":{},\"enrolment\":{},\"school_places\":{},\"training_places\":{},\"university_places\":{},\"teachers\":{},\"beds\":{},\"doctors\":{},\"access\":{},\"coverage\":{},\"mortality\":{},\"life_expectancy\":{},\"deaths\":{}}}",
            r.people,
            r.children,
            r.elderly,
            r.education[0],
            r.education[1],
            r.education[2],
            r.education[3],
            cohort[0],
            cohort[1],
            cohort[2],
            cohort[3],
            r.literacy(),
            WelfareState::enrolment(r, edu),
            r.school_places,
            r.training_places,
            r.university_places,
            r.teachers,
            r.beds,
            r.doctors,
            r.access,
            r.coverage,
            r.mortality,
            r.life_expectancy,
            r.deaths
        );
    });
    o.push_str("],\"epidemics\":[");
    let epidemics: Vec<_> = s.epidemics.values().collect();
    list(&mut o, &epidemics, |o, e| {
        let _ = write!(o, "{{\"id\":{},\"name\":", e.id.0);
        json_str(o, &e.name);
        let _ = write!(
            o,
            ",\"region\":{},\"r0\":{},\"lethality\":{},\"infected\":{},\"recovered\":{},\"deaths\":{},\"started\":{},\"ended\":",
            e.region.0, e.r0, e.lethality, e.infected, e.recovered, e.deaths, e.started
        );
        opt_year(o, e.ended);
        o.push('}');
    });
    o.push_str("],\"history\":[");
    let first = s.history.len().saturating_sub(VIEW_HISTORY);
    list(&mut o, &s.history[first..], |o, h| {
        let _ = write!(
            o,
            "{{\"year\":{},\"literacy\":{},\"coverage\":{},\"life_expectancy\":{},\"deaths\":{},\"epidemic_deaths\":{},\"treasury\":{}}}",
            h.year,
            h.literacy,
            h.coverage,
            h.life_expectancy,
            h.deaths,
            h.epidemic_deaths,
            h.treasury
        );
    });
    o.push_str("],\"log\":[");
    let first = s.log.len().saturating_sub(VIEW_LOG);
    list(&mut o, &s.log[first..], |o, l| {
        let _ = write!(o, "{{\"year\":{},\"text\":", l.year);
        json_str(o, &l.text);
        o.push('}');
    });
    let _ = write!(o, "],\"errors\":{}}}", s.check().len());
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_view_json(
    h: *mut KodWelfare,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_welfare(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: WelfareState) -> Simulation<WelfareDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.welfare` 1, checksummed save file).
///
/// # Safety
/// As [`kod_welfare_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_save(
    h: *mut KodWelfare,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_welfare(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_welfare_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_welfare_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodWelfare,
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
        match SaveFile::load::<WelfareDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates welfare invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
