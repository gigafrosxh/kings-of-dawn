//! F-26 research, inventions and knowledge transfer over the C ABI
//! (`kod_research_*`, #36).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-research`: modes
//! 0 realism, 1 sandbox; fields 0 basics, 1 industry, 2 medicine,
//! 3 transport; institution kinds 0 workshop, 1 monastery school,
//! 2 university, 3 academy, 4 industrial laboratory, 5 research centre;
//! sources 0 start, 1 research, 2 transfer, 3 licence, 4 grant; status
//! 0 known, 1 researching, 2 available, 3 locked.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_research::{
    EARLY_MAX, Field, ForeignId, InstitutionId, InstitutionKind, Mode, PATENT_SINCE, PATENT_YEARS,
    ResearchCommand, ResearchDomain, ResearchState, Status, TechId, seed_fixture_at,
};

use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most yearly research records in the JSON view (the newest).
pub const RESEARCH_VIEW_HISTORY: usize = 60;
/// Most research log entries in the JSON view (the newest).
pub const RESEARCH_VIEW_LOG: usize = 20;
/// Most patents in the JSON view (those in force and the newest expired).
pub const RESEARCH_VIEW_PATENTS: usize = 30;

/// Opaque handle of the research registry.
pub struct KodResearch {
    state: ResearchState,
    poisoned: bool,
}

unsafe fn with_research(
    h: *mut KodResearch,
    body: impl FnOnce(&mut KodResearch) -> KodStatus,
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

fn new_handle(state: ResearchState) -> *mut KodResearch {
    Box::into_raw(Box::new(KodResearch {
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
    h: *mut KodResearch,
    command: ResearchCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&ResearchState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_research(h, |d| {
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

fn no_id(_: &ResearchState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodResearch, command: ResearchCommand, out_code: *mut u32) -> KodStatus {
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

/// # Safety
/// `ids` valid for `count` values.
unsafe fn read_ids(ids: *const u32, count: usize) -> Result<Vec<TechId>, KodStatus> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if ids.is_null() {
        set_error("null id list");
        return Err(KodStatus::NullPointer);
    }
    if count > kod_research::MAX_PREREQUISITES {
        return Err(bad("at most 8 prerequisites"));
    }
    // SAFETY: caller guarantees `count` readable values.
    Ok(unsafe { std::slice::from_raw_parts(ids, count) }
        .iter()
        .map(|i| TechId(*i))
        .collect())
}

fn check_year(year: i32) -> Result<(), KodStatus> {
    if kod_research::YEAR_RANGE.contains(&year) {
        Ok(())
    } else {
        Err(bad("year out of range"))
    }
}

/// Creates an empty registry (no technologies) starting in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodResearch,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(ResearchState::new(year))) }
    })
}

/// Creates a registry with the built-in technology graph and nothing known.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_create_catalogue(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodResearch,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(kod_research::with_catalogue(year))) }
    })
}

/// Creates a registry with the fictional example country in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodResearch,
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
pub unsafe extern "C" fn kod_research_destroy(h: *mut KodResearch) {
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
pub unsafe extern "C" fn kod_research_set_mode(
    h: *mut KodResearch,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, ResearchCommand::SetMode { mode }, out_code) }
}

/// Adds a technology (field 0..=3, least institution 0..=5 or -1 for none,
/// `count` prerequisite ids); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `key`, `name` valid for their lengths; `prerequisites`
/// valid for `count`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_add_technology(
    h: *mut KodResearch,
    key: *const u8,
    key_len: usize,
    name: *const u8,
    name_len: usize,
    field: u8,
    year: i32,
    cost: u64,
    prerequisites: *const u32,
    count: usize,
    institution: i32,
    patentable: u8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(field) = Field::from_tag(field) else {
        return bad("field: 0 basics .. 3 transport");
    };
    let institution = if institution < 0 {
        None
    } else {
        match u8::try_from(institution)
            .ok()
            .and_then(InstitutionKind::from_tag)
        {
            Some(k) => Some(k),
            None => return bad("institution: -1 none, 0 workshop .. 5 research centre"),
        }
    };
    // SAFETY: forwarded.
    let key = try_status!(unsafe { read_str(key, key_len) });
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    let prerequisites = try_status!(unsafe { read_ids(prerequisites, count) });
    let c = ResearchCommand::AddTechnology {
        key,
        name,
        field,
        year,
        cost,
        prerequisites,
        institution,
        patentable: patentable != 0,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_tech) }
}

/// Replaces the prerequisites of a technology (sandbox; refused with code 4
/// if they would form a cycle).
///
/// # Safety
/// `h` live handle; `prerequisites` valid for `count`; `out_code` null or
/// valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_set_prerequisites(
    h: *mut KodResearch,
    tech: u32,
    prerequisites: *const u32,
    count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let prerequisites = try_status!(unsafe { read_ids(prerequisites, count) });
    let c = ResearchCommand::SetPrerequisites {
        tech: TechId(tech),
        prerequisites,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Founds an institution of `kind` (0..=5); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_found_institution(
    h: *mut KodResearch,
    name: *const u8,
    name_len: usize,
    kind: u8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = InstitutionKind::from_tag(kind) else {
        return bad("kind: 0 workshop .. 5 research centre");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = ResearchCommand::FoundInstitution { name, kind };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_institution) }
}

/// Closes an institution (its project is lost).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_close_institution(
    h: *mut KodResearch,
    institution: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = ResearchCommand::CloseInstitution {
        institution: InstitutionId(institution),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the research budget (‰ of normal, 0..=2000).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_set_budget(
    h: *mut KodResearch,
    level: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ResearchCommand::SetBudget { level }, out_code) }
}

/// Sets the education of the population (‰, 0..=1000).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_set_education(
    h: *mut KodResearch,
    level: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ResearchCommand::SetEducation { level }, out_code) }
}

/// Starts researching `tech` at an idle `institution` (prerequisites needed).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_start(
    h: *mut KodResearch,
    institution: u32,
    tech: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = ResearchCommand::StartResearch {
        institution: InstitutionId(institution),
        tech: TechId(tech),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Cancels the project of an institution.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_cancel(
    h: *mut KodResearch,
    institution: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = ResearchCommand::CancelResearch {
        institution: InstitutionId(institution),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Grants a technology at once (sandbox; prerequisites still needed).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_grant(
    h: *mut KodResearch,
    tech: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = ResearchCommand::GrantTechnology { tech: TechId(tech) };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Buys a licence of a foreign patent (prerequisites needed).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_buy_licence(
    h: *mut KodResearch,
    tech: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = ResearchCommand::BuyLicence { tech: TechId(tech) };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds a foreign state `lead` years ahead (negative: behind) of the
/// historical path; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_add_foreign(
    h: *mut KodResearch,
    name: *const u8,
    name_len: usize,
    lead: i32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = ResearchCommand::AddForeign { name, lead };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_foreign) }
}

/// A foreign state learns a technology (its prerequisites needed there).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_foreign_learns(
    h: *mut KodResearch,
    foreign: u32,
    tech: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = ResearchCommand::ForeignLearns {
        foreign: ForeignId(foreign),
        tech: TechId(tech),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Moves to a later year without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_sync_year(
    h: *mut KodResearch,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ResearchCommand::SyncYear { year }, out_code) }
}

/// Simulates one year: research, knowledge transfer, foreign progress,
/// patents and licence fees.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_advance_year(
    h: *mut KodResearch,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ResearchCommand::AdvanceYear { seed }, out_code) }
}

fn opt<T: std::fmt::Display>(o: &mut String, v: Option<T>) {
    match v {
        Some(v) => {
            let _ = write!(o, "{v}");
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

fn status_tag(s: Status) -> u8 {
    match s {
        Status::Known => 0,
        Status::Researching => 1,
        Status::Available => 2,
        Status::Locked => 3,
    }
}

/// JSON snapshot of the registry.
pub fn view_json(s: &ResearchState) -> String {
    let ind = s.indicators();
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"patent_since\":{PATENT_SINCE},\"patent_years\":{PATENT_YEARS},\"early_max\":{EARLY_MAX},\"budget\":{},\"education\":{},\"spent\":{},\"royalties\":{},\"licences\":{},",
        s.year,
        s.mode.tag(),
        s.budget,
        s.education,
        s.spent,
        s.royalties,
        s.licences
    );
    let _ = write!(
        o,
        "\"indicators\":{{\"known\":{},\"total\":{},\"available\":{},\"slots\":{},\"active\":{},\"points\":{},\"budget_money\":{},\"own_patents\":{},\"foreign_patents\":{},\"spreading\":{}}},\"kinds\":[",
        ind.known,
        ind.total,
        ind.available,
        ind.slots,
        ind.active,
        ind.points,
        ind.budget_money,
        ind.own_patents,
        ind.foreign_patents,
        ind.spreading
    );
    list(&mut o, InstitutionKind::ALL, |o, k| {
        let requires = k.requires().and_then(|key| s.by_key(key));
        let allowed = s.mode == Mode::Sandbox || requires.is_none_or(|t| s.knows(t));
        let _ = write!(
            o,
            "{{\"kind\":{},\"output\":{},\"points\":{},\"upkeep\":{},\"requires\":",
            k.tag(),
            k.output(),
            s.points_of(*k),
            k.upkeep()
        );
        opt(o, requires.map(|t| t.0));
        let _ = write!(o, ",\"allowed\":{allowed}}}");
    });
    o.push_str("],\"technologies\":[");
    let techs: Vec<_> = s.technologies.values().collect();
    list(&mut o, &techs, |o, t| {
        let _ = write!(o, "{{\"id\":{},\"key\":", t.id.0);
        json_str(o, &t.key);
        o.push_str(",\"name\":");
        json_str(o, &t.name);
        let status = s.status(t.id).unwrap_or(Status::Locked);
        let _ = write!(
            o,
            ",\"field\":{},\"year\":{},\"cost\":{},\"cost_now\":{},\"early\":{},\"surcharge\":{},\"discount\":{},\"abroad\":{},\"patentable\":{},\"status\":{},\"institution\":",
            t.field.tag(),
            t.year,
            t.cost,
            s.cost_now(t.id),
            s.years_early(t.id),
            s.early_surcharge(t.id),
            s.abroad_discount(t.id),
            s.known_abroad(t.id),
            t.patentable,
            status_tag(status)
        );
        opt(o, t.institution.map(|k| k.tag()));
        o.push_str(",\"prerequisites\":[");
        list(o, &t.prerequisites, |o, p| {
            let _ = write!(o, "{}", p.0);
        });
        o.push_str("],\"missing\":[");
        list(o, &s.missing(t.id), |o, p| {
            let _ = write!(o, "{}", p.0);
        });
        o.push_str("],\"known_year\":");
        let known = s.known.get(&t.id);
        opt(o, known.map(|k| k.year));
        o.push_str(",\"source\":");
        opt(o, known.map(|k| k.source.tag()));
        o.push_str(",\"patent_holder\":");
        // -1 none, 0 own, otherwise the foreign id.
        let holder = s
            .patent_on(t.id)
            .map_or(-1, |p| p.holder.map_or(0, |f| i64::from(f.0)));
        let _ = write!(o, "{holder},\"diffusion\":");
        opt(o, s.diffusion.get(&t.id).map(|d| d.progress));
        o.push('}');
    });
    o.push_str("],\"institutions\":[");
    let institutions: Vec<_> = s.institutions.values().collect();
    list(&mut o, &institutions, |o, i| {
        let _ = write!(o, "{{\"id\":{},\"name\":", i.id.0);
        json_str(o, &i.name);
        let _ = write!(
            o,
            ",\"kind\":{},\"founded\":{},\"points\":{},\"upkeep\":{},\"project\":",
            i.kind.tag(),
            i.founded,
            s.points_of(i.kind),
            i.kind.upkeep() * u64::from(s.budget) / 1000
        );
        match i.project {
            Some(p) => {
                let _ = write!(
                    o,
                    "{{\"tech\":{},\"progress\":{},\"cost\":{},\"started\":{},\"days\":",
                    p.tech.0, p.progress, p.cost, p.started
                );
                opt(o, s.days_left(i.id));
                o.push('}');
            }
            None => o.push_str("null"),
        }
        o.push('}');
    });
    o.push_str("],\"foreign\":[");
    let foreign: Vec<_> = s.foreign.values().collect();
    list(&mut o, &foreign, |o, f| {
        let _ = write!(o, "{{\"id\":{},\"name\":", f.id.0);
        json_str(o, &f.name);
        let ahead = f.known.iter().filter(|t| !s.knows(**t)).count();
        let _ = write!(
            o,
            ",\"lead\":{},\"known\":{},\"ahead\":{ahead}}}",
            f.lead,
            f.known.len()
        );
    });
    o.push_str("],\"patents\":[");
    let mut patents: Vec<_> = s.patents.iter().filter(|p| p.active(s.year)).collect();
    let mut expired: Vec<_> = s.patents.iter().filter(|p| !p.active(s.year)).collect();
    expired.sort_by_key(|p| std::cmp::Reverse(p.expires));
    let room = RESEARCH_VIEW_PATENTS.saturating_sub(patents.len());
    patents.extend(expired.into_iter().take(room));
    list(&mut o, &patents, |o, p| {
        let _ = write!(o, "{{\"id\":{},\"tech\":{},\"holder\":", p.id.0, p.tech.0);
        opt(o, p.holder.map(|f| f.0));
        let _ = write!(
            o,
            ",\"granted\":{},\"expires\":{},\"active\":{}}}",
            p.granted,
            p.expires,
            p.active(s.year)
        );
    });
    o.push_str("],\"history\":[");
    let first = s.history.len().saturating_sub(RESEARCH_VIEW_HISTORY);
    list(&mut o, &s.history[first..], |o, h| {
        let _ = write!(
            o,
            "{{\"year\":{},\"known\":{},\"points\":{},\"learned\":{}}}",
            h.year, h.known, h.points, h.learned
        );
    });
    o.push_str("],\"log\":[");
    let first = s.log.len().saturating_sub(RESEARCH_VIEW_LOG);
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
pub unsafe extern "C" fn kod_research_view_json(
    h: *mut KodResearch,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_research(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: ResearchState) -> Simulation<ResearchDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.research` 1, checksummed save file).
///
/// # Safety
/// As [`kod_research_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_save(
    h: *mut KodResearch,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_research(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_research_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_research_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodResearch,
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
        match SaveFile::load::<ResearchDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates research invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
