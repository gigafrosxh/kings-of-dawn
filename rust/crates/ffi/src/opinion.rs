//! F-24 public opinion, media and unrest over the C ABI (`kod_opinion_*`,
//! #34).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-opinion`: issues 0 wages,
//! 1 prices, 2 work, 3 welfare, 4 rights, 5 order; group kinds 0 workers,
//! 1 farmers, 2 entrepreneurs, 3 middle class, 4 clergy, 5 military,
//! 6 intellectuals; media 0 newspaper, 1 radio, 2 television; press freedom
//! 0 free, 1 restricted, 2 censored; events 0 price rise, 1 recession,
//! 2 wage rise, 3 reform, 4 scandal, 5 police violence; protests
//! 0 demonstration, 1 strike; demand states 0 open, 1 granted, 2 rejected;
//! modes 0 realism, 1 sandbox.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_opinion::{
    CRISIS_BELOW, DemandId, DemandState, EventKind, GroupId, GroupKind, Issue, MAX_LEVEL,
    MediaKind, Mode, OpinionCommand, OpinionDomain, OpinionState, OutletId, PressFreedom,
    ProtestId, ProtestKind, RegionId, UNIONS_SINCE, seed_fixture_at,
};

use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most yearly records in the JSON view (the newest).
pub const VIEW_HISTORY: usize = 60;
/// Most chronicle notes in the JSON view (the newest).
pub const VIEW_NOTES: usize = 30;
/// Most decided demands and ended protests in the JSON view (the newest).
pub const VIEW_DONE: usize = 20;

/// Opaque handle of the opinion registry.
pub struct KodOpinion {
    state: OpinionState,
    poisoned: bool,
}

unsafe fn with_opinion(
    h: *mut KodOpinion,
    body: impl FnOnce(&mut KodOpinion) -> KodStatus,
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

fn new_handle(state: OpinionState) -> *mut KodOpinion {
    Box::into_raw(Box::new(KodOpinion {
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
    h: *mut KodOpinion,
    command: OpinionCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&OpinionState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_opinion(h, |d| {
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

fn no_id(_: &OpinionState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodOpinion, command: OpinionCommand, out_code: *mut u32) -> KodStatus {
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
    if kod_opinion::YEAR_RANGE.contains(&year) {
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
pub unsafe extern "C" fn kod_opinion_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodOpinion,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(OpinionState::new(year))) }
    })
}

/// Creates a registry with the fictional example state in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodOpinion,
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
pub unsafe extern "C" fn kod_opinion_destroy(h: *mut KodOpinion) {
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
pub unsafe extern "C" fn kod_opinion_set_mode(
    h: *mut KodOpinion,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, OpinionCommand::SetMode { mode }, out_code) }
}

/// Adds a region; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_add_region(
    h: *mut KodOpinion,
    name: *const u8,
    name_len: usize,
    people: u64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = OpinionCommand::AddRegion { name, people };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_region) }
}

/// Adds an interest group of `kind` with `size` (‰ of the people) and
/// `organisation` (‰); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_add_group(
    h: *mut KodOpinion,
    name: *const u8,
    name_len: usize,
    kind: u8,
    size: u16,
    organisation: u16,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let Some(kind) = GroupKind::from_tag(kind) else {
        return bad("group kind: 0..=6");
    };
    let c = OpinionCommand::AddGroup {
        name,
        kind,
        size,
        organisation,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_group) }
}

/// Founds a media outlet (0 newspaper, 1 radio, 2 television) with `reach`
/// (‰) and `slant` (-1000 critical .. 1000 friendly); `state_owned` 0 or 1;
/// `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_found_outlet(
    h: *mut KodOpinion,
    name: *const u8,
    name_len: usize,
    kind: u8,
    reach: u16,
    slant: i16,
    state_owned: u8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let Some(kind) = MediaKind::from_tag(kind) else {
        return bad("media: 0 newspaper, 1 radio, 2 television");
    };
    if state_owned > 1 {
        return bad("state_owned: 0 or 1");
    }
    let c = OpinionCommand::FoundOutlet {
        name,
        kind,
        reach,
        slant,
        state_owned: state_owned == 1,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_outlet) }
}

/// Closes a media outlet.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_close_outlet(
    h: *mut KodOpinion,
    outlet: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = OpinionCommand::CloseOutlet {
        outlet: OutletId(outlet),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets press freedom (0 free, 1 restricted, 2 censored).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_set_press_freedom(
    h: *mut KodOpinion,
    freedom: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(freedom) = PressFreedom::from_tag(freedom) else {
        return bad("press freedom: 0 free, 1 restricted, 2 censored");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, OpinionCommand::SetPressFreedom { freedom }, out_code) }
}

/// Grants an open demand.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_grant_demand(
    h: *mut KodOpinion,
    demand: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = OpinionCommand::GrantDemand {
        demand: DemandId(demand),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Rejects an open demand.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_reject_demand(
    h: *mut KodOpinion,
    demand: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = OpinionCommand::RejectDemand {
        demand: DemandId(demand),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Opens a dialogue with an active protest.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_open_dialogue(
    h: *mut KodOpinion,
    protest: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = OpinionCommand::OpenDialogue {
        protest: ProtestId(protest),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Represses an active protest.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_repress(
    h: *mut KodOpinion,
    protest: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = OpinionCommand::Repress {
        protest: ProtestId(protest),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sandbox: an event happens now (0..=5).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_trigger_event(
    h: *mut KodOpinion,
    kind: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(kind) = EventKind::from_tag(kind) else {
        return bad("event: 0..=5");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, OpinionCommand::TriggerEvent { kind }, out_code) }
}

/// Sandbox: sets the condition of an issue (‰) with a logged reason.
///
/// # Safety
/// `h` live handle; `reason` valid for `reason_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_set_condition(
    h: *mut KodOpinion,
    issue: u8,
    value: u16,
    reason: *const u8,
    reason_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, reason_len) });
    let Some(issue) = Issue::from_tag(issue) else {
        return bad("issue: 0..=5");
    };
    let c = OpinionCommand::SetCondition {
        issue,
        value,
        reason,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sandbox: starts a protest (0 demonstration, 1 strike); `out_id` receives
/// its id.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_start_protest(
    h: *mut KodOpinion,
    group: u32,
    region: u32,
    kind: u8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = ProtestKind::from_tag(kind) else {
        return bad("protest: 0 demonstration, 1 strike");
    };
    let c = OpinionCommand::StartProtest {
        group: GroupId(group),
        region: RegionId(region),
        kind,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_protest) }
}

/// Moves to a later year without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_sync_year(
    h: *mut KodOpinion,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, OpinionCommand::SyncYear { year }, out_code) }
}

/// Simulates one year: events (realism), recovery of the conditions,
/// satisfaction, radicalism, protests, demands and legitimacy.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_advance_year(
    h: *mut KodOpinion,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, OpinionCommand::AdvanceYear { seed }, out_code) }
}

fn list<T>(o: &mut String, items: &[T], mut each: impl FnMut(&mut String, &T)) {
    for (i, x) in items.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        each(o, x);
    }
}

fn nums<T: std::fmt::Display>(o: &mut String, v: &[T]) {
    o.push('[');
    list(o, v, |o, x| {
        let _ = write!(o, "{x}");
    });
    o.push(']');
}

/// JSON snapshot of the registry.
pub fn view_json(s: &OpinionState) -> String {
    let ind = s.indicators();
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"people\":{},\"freedom\":{},\"media_effect\":{},\"strike_days\":{},\"crisis_below\":{CRISIS_BELOW},\"max_level\":{MAX_LEVEL},\"unions_since\":{UNIONS_SINCE},\"indicators\":{{\"satisfaction\":{},\"legitimacy\":{},\"trust\":{},\"calm\":{},\"unions\":{},\"business\":{},\"strike_risk\":{},\"protests\":{},\"crisis\":{}}},\"conditions\":",
        s.year,
        s.mode.tag(),
        s.people(),
        s.freedom.tag(),
        s.media_effect(),
        s.strike_days,
        ind.satisfaction,
        ind.legitimacy,
        ind.trust,
        ind.calm,
        ind.unions,
        ind.business,
        ind.strike_risk,
        ind.protests,
        ind.crisis
    );
    nums(&mut o, &s.conditions);
    o.push_str(",\"media_since\":[");
    list(&mut o, MediaKind::ALL, |o, k| {
        let _ = write!(o, "{{\"kind\":{},\"since\":{}}}", k.tag(), k.since());
    });
    o.push_str("],\"regions\":[");
    let regions: Vec<_> = s.regions.values().collect();
    list(&mut o, &regions, |o, r| {
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id.0);
        json_str(o, &r.name);
        let _ = write!(o, ",\"people\":{}}}", r.people);
    });
    o.push_str("],\"groups\":[");
    let groups: Vec<_> = s.groups.values().collect();
    list(&mut o, &groups, |o, g| {
        let _ = write!(o, "{{\"id\":{},\"name\":", g.id.0);
        json_str(o, &g.name);
        let (worst, view) = s.worst(g.kind);
        let _ = write!(
            o,
            ",\"kind\":{},\"size\":{},\"members\":{},\"organisation\":{},\"satisfaction\":{},\"radicalism\":{},\"volatility\":{},\"pressure\":{},\"target\":{},\"strike\":{},\"worst\":{},\"worst_view\":{},\"opinion\":",
            g.kind.tag(),
            g.size,
            s.members(g),
            g.organisation,
            g.satisfaction,
            g.radicalism,
            g.volatility,
            OpinionState::group_pressure(g),
            s.target(g.kind),
            s.may_strike(g.kind),
            worst.tag(),
            view
        );
        nums(o, &s.opinion(g.kind));
        o.push_str(",\"weights\":");
        let weights: Vec<u16> = g.kind.stance().iter().map(|(w, _)| *w).collect();
        nums(o, &weights);
        let e = g.explain;
        let _ = write!(
            o,
            ",\"explain\":{{\"year\":{},\"before\":{},\"target\":{},\"media\":{},\"swing\":{},\"after\":{}}}}}",
            e.year, e.before, e.target, e.media, e.swing, e.after
        );
    });
    o.push_str("],\"outlets\":[");
    let outlets: Vec<_> = s.outlets.values().collect();
    list(&mut o, &outlets, |o, m| {
        let _ = write!(o, "{{\"id\":{},\"name\":", m.id.0);
        json_str(o, &m.name);
        let _ = write!(
            o,
            ",\"kind\":{},\"reach\":{},\"slant\":{},\"effective\":{},\"state\":{},\"since\":{}}}",
            m.kind.tag(),
            m.reach,
            m.slant,
            s.slant(m),
            m.state_owned,
            m.since
        );
    });
    o.push_str("],\"demands\":[");
    let mut demands: Vec<_> = s
        .demands
        .values()
        .filter(|d| d.state == DemandState::Open)
        .collect();
    let decided: Vec<_> = s
        .demands
        .values()
        .filter(|d| d.state != DemandState::Open)
        .collect();
    demands.extend(&decided[decided.len().saturating_sub(VIEW_DONE)..]);
    list(&mut o, &demands, |o, d| {
        let _ = write!(
            o,
            "{{\"id\":{},\"group\":{},\"issue\":{},\"since\":{},\"state\":{},\"decided\":{}}}",
            d.id.0,
            d.group.0,
            d.issue.tag(),
            d.since,
            d.state.tag(),
            d.decided
        );
    });
    o.push_str("],\"protests\":[");
    let mut protests: Vec<_> = s.protests.values().filter(|p| p.active()).collect();
    let ended: Vec<_> = s.protests.values().filter(|p| !p.active()).collect();
    protests.extend(&ended[ended.len().saturating_sub(VIEW_DONE)..]);
    list(&mut o, &protests, |o, p| {
        let _ = write!(
            o,
            "{{\"id\":{},\"group\":{},\"region\":{},\"kind\":{},\"issue\":{},\"level\":{},\"peak\":{},\"people\":{},\"started\":{},\"ended\":{},\"cause_satisfaction\":{},\"cause_pressure\":{},\"dialogue\":{},\"repressed\":{},\"strike_days\":{},\"manual\":{}}}",
            p.id.0,
            p.group.0,
            p.region.0,
            p.kind.tag(),
            p.issue.tag(),
            p.level,
            p.peak,
            p.people(),
            p.started,
            p.ended,
            p.cause_satisfaction,
            p.cause_pressure,
            p.dialogue,
            p.repressed,
            p.strike_days,
            p.manual
        );
    });
    o.push_str("],\"history\":[");
    let first = s.history.len().saturating_sub(VIEW_HISTORY);
    list(&mut o, &s.history[first..], |o, h| {
        let _ = write!(
            o,
            "{{\"year\":{},\"satisfaction\":{},\"legitimacy\":{},\"trust\":{},\"calm\":{},\"protests\":{},\"strike_days\":{}}}",
            h.year, h.satisfaction, h.legitimacy, h.trust, h.calm, h.protests, h.strike_days
        );
    });
    o.push_str("],\"notes\":[");
    let first = s.notes.len().saturating_sub(VIEW_NOTES);
    list(&mut o, &s.notes[first..], |o, n| {
        let _ = write!(
            o,
            "{{\"year\":{},\"kind\":{},\"subject\":{},\"group\":{},\"issue\":{},\"delta\":{},\"reason\":",
            n.year,
            n.kind.tag(),
            n.subject,
            n.group,
            n.issue,
            n.delta
        );
        json_str(o, &n.reason);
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
pub unsafe extern "C" fn kod_opinion_view_json(
    h: *mut KodOpinion,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_opinion(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: OpinionState) -> Simulation<OpinionDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.opinion` 1, checksummed save file).
///
/// # Safety
/// As [`kod_opinion_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_save(
    h: *mut KodOpinion,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_opinion(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_opinion_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_opinion_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodOpinion,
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
        match SaveFile::load::<OpinionDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates opinion invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
