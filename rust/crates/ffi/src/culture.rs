//! F-20 culture, religion and language over the C ABI (`kod_culture_*`,
//! #30).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-culture`: affiliation
//! kinds 0 culture, 1 language, 2 religion; institution kinds 0 school,
//! 1 place of worship, 2 cultural association; freedom 0 free, 1 tolerated,
//! 2 state church, 3 suppressed; process kinds 0 assimilation,
//! 1 acquisition, 2 shift, 3 conversion; process status 0 active,
//! 1 completed, 2 stopped.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_culture::{
    AffKind, Affiliation, AffiliationShare, CultureCommand, CultureDomain, CultureId, CultureState,
    Freedom, HolidayId, InstitutionId, InstitutionKind, LanguageId, Mode, ProcessId, ProcessKind,
    RegionId, ReligionId, seed_fixture_at,
};

use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most process steps in the JSON view (the newest).
pub const VIEW_STEPS: usize = 60;

/// Opaque handle of the culture registry.
pub struct KodCulture {
    state: CultureState,
    poisoned: bool,
}

unsafe fn with_culture(
    h: *mut KodCulture,
    body: impl FnOnce(&mut KodCulture) -> KodStatus,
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

fn new_handle(state: CultureState) -> *mut KodCulture {
    Box::into_raw(Box::new(KodCulture {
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
    h: *mut KodCulture,
    command: CultureCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&CultureState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_culture(h, |d| {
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

fn no_id(_: &CultureState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodCulture, command: CultureCommand, out_code: *mut u32) -> KodStatus {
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

fn aff(kind: u8, id: u32) -> Result<Affiliation, KodStatus> {
    AffKind::from_tag(kind)
        .map(|kind| Affiliation { kind, id })
        .ok_or_else(|| bad("kind: 0 culture, 1 language, 2 religion"))
}

/// A share of a region's census.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KodCultureShare {
    /// 0 culture, 1 language, 2 religion.
    pub kind: u8,
    /// Id of the culture, language or religion.
    pub id: u32,
    /// Per mille of the people.
    pub permille: u16,
}

fn check_year(year: i32) -> Result<(), KodStatus> {
    if kod_culture::YEAR_RANGE.contains(&year) {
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
pub unsafe extern "C" fn kod_culture_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodCulture,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(CultureState::new(year))) }
    })
}

/// Creates a registry with the fictional example state in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodCulture,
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
pub unsafe extern "C" fn kod_culture_destroy(h: *mut KodCulture) {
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
pub unsafe extern "C" fn kod_culture_set_mode(
    h: *mut KodCulture,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, CultureCommand::SetMode { mode }, out_code) }
}

/// Defines a culture, a language or a religion (`kind`); `out_id` receives
/// its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_define(
    h: *mut KodCulture,
    kind: u8,
    name: *const u8,
    name_len: usize,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let (c, next): (CultureCommand, fn(&CultureState) -> u32) = match AffKind::from_tag(kind) {
        Some(AffKind::Culture) => (
            CultureCommand::AddCulture {
                name,
                traditions: Vec::new(),
            },
            |s| s.next_culture,
        ),
        Some(AffKind::Language) => (CultureCommand::AddLanguage { name }, |s| s.next_language),
        Some(AffKind::Religion) => (CultureCommand::AddReligion { name }, |s| s.next_religion),
        None => return bad("kind: 0 culture, 1 language, 2 religion"),
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, next) }
}

/// Adds a tradition to a culture.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_add_tradition(
    h: *mut KodCulture,
    culture: u32,
    name: *const u8,
    name_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = CultureCommand::AddTradition {
        culture: CultureId(culture),
        name,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Renames a culture, language or religion.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_rename(
    h: *mut KodCulture,
    kind: u8,
    id: u32,
    name: *const u8,
    name_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    let of = try_status!(aff(kind, id));
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    unsafe { submit(h, CultureCommand::Rename { of, name }, out_code) }
}

/// Adds a region with its census; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `shares` valid for
/// `shares_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_add_region(
    h: *mut KodCulture,
    name: *const u8,
    name_len: usize,
    people: u64,
    shares: *const KodCultureShare,
    shares_len: usize,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    if shares_len > 3 * kod_culture::MAX_ENTITIES {
        return bad("too many shares");
    }
    let raw: &[KodCultureShare] = if shares_len == 0 {
        &[]
    } else if shares.is_null() {
        set_error("null shares");
        return KodStatus::NullPointer;
    } else {
        // SAFETY: caller guarantees `shares_len` readable values.
        unsafe { std::slice::from_raw_parts(shares, shares_len) }
    };
    let mut list = Vec::with_capacity(raw.len());
    for s in raw {
        list.push(AffiliationShare {
            of: try_status!(aff(s.kind, s.id)),
            permille: s.permille,
        });
    }
    let c = CultureCommand::AddRegion {
        name,
        people,
        shares: list,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_region) }
}

/// Changes the people of a region (its shares stay).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_set_people(
    h: *mut KodCulture,
    region: u32,
    people: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = CultureCommand::SetPeople {
        region: RegionId(region),
        people,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Starts a process (`from` 0 for an acquisition, `to` 0 for a conversion to
/// no religion); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_start_process(
    h: *mut KodCulture,
    region: u32,
    kind: u8,
    from: u32,
    to: u32,
    rate: u16,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = ProcessKind::from_tag(kind) else {
        return bad("process: 0 assimilation, 1 acquisition, 2 shift, 3 conversion");
    };
    let c = CultureCommand::StartProcess {
        region: RegionId(region),
        kind,
        from,
        to,
        rate,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_process) }
}

/// Changes the base rate of an active process.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_set_rate(
    h: *mut KodCulture,
    process: u32,
    rate: u16,
    out_code: *mut u32,
) -> KodStatus {
    let c = CultureCommand::SetRate {
        process: ProcessId(process),
        rate,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Stops an active process.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_stop_process(
    h: *mut KodCulture,
    process: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = CultureCommand::StopProcess {
        process: ProcessId(process),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Founds an institution serving culture, language or religion `of` (by
/// `kind`); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_found_institution(
    h: *mut KodCulture,
    name: *const u8,
    name_len: usize,
    kind: u8,
    region: u32,
    of: u32,
    members: u64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = InstitutionKind::from_tag(kind) else {
        return bad("institution: 0 school, 1 place of worship, 2 association");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = CultureCommand::FoundInstitution {
        name,
        kind,
        region: RegionId(region),
        of,
        members,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_institution) }
}

/// Changes the members of an open institution.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_set_members(
    h: *mut KodCulture,
    institution: u32,
    members: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = CultureCommand::SetMembers {
        institution: InstitutionId(institution),
        members,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Closes an open institution.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_close_institution(
    h: *mut KodCulture,
    institution: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = CultureCommand::CloseInstitution {
        institution: InstitutionId(institution),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds a holiday of a culture (`of_kind` 0) or religion (2), or a state
/// holiday (`of_kind` 255); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_add_holiday(
    h: *mut KodCulture,
    name: *const u8,
    name_len: usize,
    month: u8,
    day: u8,
    of_kind: u8,
    of_id: u32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let of = if of_kind == 255 {
        None
    } else {
        Some(try_status!(aff(of_kind, of_id)))
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = CultureCommand::AddHoliday {
        name,
        month,
        day,
        of,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_holiday) }
}

/// Removes a holiday.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_remove_holiday(
    h: *mut KodCulture,
    holiday: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = CultureCommand::RemoveHoliday {
        holiday: HolidayId(holiday),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets religious freedom (0 free, 1 tolerated, 2 state church, 3 suppressed).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_set_freedom(
    h: *mut KodCulture,
    freedom: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(freedom) = Freedom::from_tag(freedom) else {
        return bad("freedom: 0 free, 1 tolerated, 2 state church, 3 suppressed");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, CultureCommand::SetFreedom { freedom }, out_code) }
}

/// Sets the state religion (0: none).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_set_state_religion(
    h: *mut KodCulture,
    religion: u32,
    out_code: *mut u32,
) -> KodStatus {
    let religion = (religion != 0).then_some(ReligionId(religion));
    // SAFETY: forwarded.
    unsafe { submit(h, CultureCommand::SetStateReligion { religion }, out_code) }
}

/// Makes a language official (`official` 1) or not (0).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_set_official(
    h: *mut KodCulture,
    language: u32,
    official: u8,
    out_code: *mut u32,
) -> KodStatus {
    if official > 1 {
        return bad("official: 0 or 1");
    }
    let c = CultureCommand::SetOfficial {
        language: LanguageId(language),
        official: official == 1,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Moves to a later year without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_sync_year(
    h: *mut KodCulture,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, CultureCommand::SyncYear { year }, out_code) }
}

/// Simulates one year: every active process moves shares and writes a step.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_advance_year(
    h: *mut KodCulture,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, CultureCommand::AdvanceYear { seed }, out_code) }
}

fn opt_year(o: &mut String, y: Option<i32>) {
    match y {
        Some(y) => {
            let _ = write!(o, "{y}");
        }
        None => o.push_str("null"),
    }
}

fn named(o: &mut String, s: &CultureState, list: &[(u32, &str, i32)], kind: AffKind) {
    for (i, (id, name, defined)) in list.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{id},\"name\":");
        json_str(o, name);
        let of = Affiliation { kind, id: *id };
        let _ = write!(
            o,
            ",\"defined\":{defined},\"national\":{}",
            s.national(of).min(1000)
        );
        if kind == AffKind::Culture {
            o.push_str(",\"traditions\":[");
            for (j, t) in s.cultures[&CultureId(*id)].traditions.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                json_str(o, t);
            }
            o.push(']');
        }
        if kind == AffKind::Language {
            let _ = write!(
                o,
                ",\"official\":{}",
                s.policy.official.contains(&LanguageId(*id))
            );
        }
        o.push('}');
    }
}

/// JSON snapshot of the registry.
pub fn view_json(s: &CultureState) -> String {
    let ind = s.indicators();
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"people\":{},\"max_rate\":{},\"indicators\":{{\"diversity\":{},\"multilingual\":{},\"freedom\":{},\"integration\":{}}},",
        s.year,
        s.mode.tag(),
        s.people(),
        s.max_rate(),
        ind.diversity,
        ind.multilingual,
        ind.freedom,
        ind.integration
    );
    let _ = write!(
        o,
        "\"policy\":{{\"freedom\":{},\"state_religion\":{},\"official\":[{}]}},\"cultures\":[",
        s.policy.freedom.tag(),
        s.policy.state_religion.map_or(0, |r| r.0),
        ids(s.policy.official.iter().map(|l| l.0))
    );
    let cultures: Vec<(u32, &str, i32)> = s
        .cultures
        .values()
        .map(|c| (c.id.0, c.name.as_str(), c.defined))
        .collect();
    named(&mut o, s, &cultures, AffKind::Culture);
    o.push_str("],\"languages\":[");
    let languages: Vec<(u32, &str, i32)> = s
        .languages
        .values()
        .map(|c| (c.id.0, c.name.as_str(), c.defined))
        .collect();
    named(&mut o, s, &languages, AffKind::Language);
    o.push_str("],\"religions\":[");
    let religions: Vec<(u32, &str, i32)> = s
        .religions
        .values()
        .map(|c| (c.id.0, c.name.as_str(), c.defined))
        .collect();
    named(&mut o, s, &religions, AffKind::Religion);
    o.push_str("],\"regions\":[");
    for (i, r) in s.regions.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id.0);
        json_str(&mut o, &r.name);
        let _ = write!(o, ",\"people\":{},\"shares\":[", r.people);
        for (j, (a, v)) in r.shares.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"kind\":{},\"id\":{},\"permille\":{v}}}",
                a.kind.tag(),
                a.id
            );
        }
        o.push_str("]}");
    }
    o.push_str("],\"institutions\":[");
    for (i, x) in s.institutions.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", x.id.0);
        json_str(&mut o, &x.name);
        let _ = write!(
            o,
            ",\"kind\":{},\"region\":{},\"of\":{},\"members\":{},\"founded\":{},\"closed\":",
            x.kind.tag(),
            x.region.0,
            x.of.id,
            x.members,
            x.founded
        );
        opt_year(&mut o, x.closed);
        o.push('}');
    }
    o.push_str("],\"holidays\":[");
    for (i, x) in s.holidays.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", x.id.0);
        json_str(&mut o, &x.name);
        let _ = write!(
            o,
            ",\"month\":{},\"day\":{},\"of_kind\":{},\"of\":{}}}",
            x.month,
            x.day,
            x.of.map_or(255, |a| a.kind.tag()),
            x.of.map_or(0, |a| a.id)
        );
    }
    o.push_str("],\"processes\":[");
    for (i, p) in s.processes.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"id\":{},\"region\":{},\"kind\":{},\"from\":{},\"to\":{},\"rate\":{},\"effective\":{},\"started\":{},\"status\":{},\"moved\":{},\"ended\":",
            p.id.0,
            p.region.0,
            p.kind.tag(),
            p.from,
            p.to,
            p.rate,
            s.rate_of(p),
            p.started,
            p.status.tag(),
            p.moved
        );
        opt_year(&mut o, p.ended);
        o.push('}');
    }
    o.push_str("],\"steps\":[");
    let first = s.steps.len().saturating_sub(VIEW_STEPS);
    for (i, st) in s.steps[first..].iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"year\":{},\"process\":{},\"rate\":{},\"moved\":{}}}",
            st.year, st.process.0, st.rate, st.moved
        );
    }
    let _ = write!(
        o,
        "],\"step_count\":{},\"errors\":{}}}",
        s.steps.len(),
        s.check().len()
    );
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_view_json(
    h: *mut KodCulture,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_culture(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: CultureState) -> Simulation<CultureDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.culture` 1, checksummed save file).
///
/// # Safety
/// As [`kod_culture_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_save(
    h: *mut KodCulture,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_culture(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_culture_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_culture_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodCulture,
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
        match SaveFile::load::<CultureDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates culture invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
