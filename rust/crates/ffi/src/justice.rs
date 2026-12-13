//! F-13 justice, security and civil rights over the C ABI (`kod_justice_*`,
//! #23).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-justice`: court levels
//! 0 local, 1 appeal, 2 constitutional; rights 0 speech, 1 assembly,
//! 2 religion, 3 fair trial, 4 privacy, 5 equality, 6 property; right status
//! 0 guaranteed, 1 restricted, 2 suspended; rule status 0 in force,
//! 1 annulled, 2 repealed; verdicts 0 pending, 1 annulled, 2 upheld.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_justice::{
    AgencyId, CourtId, CourtLevel, GroupDraft, GroupId, JusticeCommand, JusticeDomain,
    JusticeState, Load, Mode, RightKind, RightStatus, RuleId, Social, seed_fixture_at,
};

use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque handle of the justice registry.
pub struct KodJustice {
    state: JusticeState,
    poisoned: bool,
}

unsafe fn with_justice(
    h: *mut KodJustice,
    body: impl FnOnce(&mut KodJustice) -> KodStatus,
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

fn new_handle(state: JusticeState) -> *mut KodJustice {
    Box::into_raw(Box::new(KodJustice {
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
    h: *mut KodJustice,
    command: JusticeCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&JusticeState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_justice(h, |d| {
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

fn no_id(_: &JusticeState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodJustice, command: JusticeCommand, out_code: *mut u32) -> KodStatus {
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

/// Attributes of a new population group. Culture and religion are display
/// labels; the simulation never reads them.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KodJusticeGroup {
    /// Name (UTF-8, not terminated).
    pub name: *const u8,
    /// Bytes of `name`.
    pub name_len: usize,
    /// Culture label (may be empty).
    pub culture: *const u8,
    /// Bytes of `culture`.
    pub culture_len: usize,
    /// Religion label (may be empty).
    pub religion: *const u8,
    /// Bytes of `religion`.
    pub religion_len: usize,
    /// People.
    pub people: u64,
    /// Unemployment, poverty, young adults, urban share in per mille.
    pub social: [u16; 4],
}

fn social(v: [u16; 4]) -> Social {
    Social {
        unemployment: v[0],
        poverty: v[1],
        youth: v[2],
        urban: v[3],
    }
}

fn check_year(year: i32) -> Result<(), KodStatus> {
    if kod_justice::YEAR_RANGE.contains(&year) {
        Ok(())
    } else {
        Err(bad("year out of range"))
    }
}

/// Creates an empty registry starting in `year` (every right guaranteed).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodJustice,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(JusticeState::new(year))) }
    })
}

/// Creates a registry with the fictional example judiciary in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodJustice,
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
pub unsafe extern "C" fn kod_justice_destroy(h: *mut KodJustice) {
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
pub unsafe extern "C" fn kod_justice_set_mode(
    h: *mut KodJustice,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, JusticeCommand::SetMode { mode }, out_code) }
}

/// Adds a court level entry; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_add_court(
    h: *mut KodJustice,
    name: *const u8,
    name_len: usize,
    level: u8,
    houses: u32,
    judges: u32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(level) = CourtLevel::from_tag(level) else {
        return bad("level: 0 local, 1 appeal, 2 constitutional");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = JusticeCommand::AddCourt {
        name,
        level,
        houses,
        judges,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_court) }
}

/// Changes the judges of a court (pending constitutional cases are decided
/// as far as the new capacity allows).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_set_judges(
    h: *mut KodJustice,
    court: u32,
    judges: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = JusticeCommand::SetJudges {
        court: CourtId(court),
        judges,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the status of a right.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_set_right(
    h: *mut KodJustice,
    right: u8,
    status: u8,
    out_code: *mut u32,
) -> KodStatus {
    let (Some(right), Some(status)) = (RightKind::from_tag(right), RightStatus::from_tag(status))
    else {
        return bad("right 0..=6, status 0..=2");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, JusticeCommand::SetRight { right, status }, out_code) }
}

/// Enacts a rule restricting `rights` (tags); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `rights` valid for
/// `rights_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_enact_rule(
    h: *mut KodJustice,
    name: *const u8,
    name_len: usize,
    rights: *const u8,
    rights_len: usize,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    if rights_len > RightKind::ALL.len() * 2 {
        return bad("too many rights");
    }
    let tags: &[u8] = if rights_len == 0 {
        &[]
    } else if rights.is_null() {
        set_error("null rights");
        return KodStatus::NullPointer;
    } else {
        // SAFETY: caller guarantees `rights_len` readable values.
        unsafe { std::slice::from_raw_parts(rights, rights_len) }
    };
    let Some(restricts) = tags.iter().map(|t| RightKind::from_tag(*t)).collect() else {
        return bad("right tags are 0..=6");
    };
    let c = JusticeCommand::EnactRule { name, restricts };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_rule) }
}

/// Repeals a rule in force.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_repeal_rule(
    h: *mut KodJustice,
    rule: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        submit(
            h,
            JusticeCommand::RepealRule { rule: RuleId(rule) },
            out_code,
        )
    }
}

/// Challenges a rule before the constitutional court; `out_id` receives the
/// case id. The court decides at once if it has capacity left this year.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_challenge(
    h: *mut KodJustice,
    rule: u32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let c = JusticeCommand::Challenge { rule: RuleId(rule) };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_case) }
}

/// Adds a police agency; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_add_agency(
    h: *mut KodJustice,
    name: *const u8,
    name_len: usize,
    officers: u64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = JusticeCommand::AddAgency { name, officers };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_agency) }
}

/// Changes the officers of an agency.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_set_officers(
    h: *mut KodJustice,
    agency: u32,
    officers: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = JusticeCommand::SetOfficers {
        agency: AgencyId(agency),
        officers,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds a population group; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `group` valid, its strings valid for their lengths;
/// outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_add_group(
    h: *mut KodJustice,
    group: *const KodJusticeGroup,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    if group.is_null() {
        set_error("null group");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a valid struct.
    let g = unsafe { *group };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(g.name, g.name_len) });
    // SAFETY: forwarded.
    let culture = try_status!(unsafe { read_str(g.culture, g.culture_len) });
    // SAFETY: forwarded.
    let religion = try_status!(unsafe { read_str(g.religion, g.religion_len) });
    let c = JusticeCommand::AddGroup {
        group: GroupDraft {
            name,
            culture,
            religion,
            people: g.people,
            social: social(g.social),
        },
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_group) }
}

/// Changes the social factors of a group (4 values in per mille).
///
/// # Safety
/// `h` live handle; `values` valid for 4 values; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_set_social(
    h: *mut KodJustice,
    group: u32,
    values: *const u16,
    out_code: *mut u32,
) -> KodStatus {
    if values.is_null() {
        set_error("null values");
        return KodStatus::NullPointer;
    }
    let mut v = [0u16; 4];
    // SAFETY: caller guarantees 4 readable values.
    v.copy_from_slice(unsafe { std::slice::from_raw_parts(values, 4) });
    let c = JusticeCommand::SetSocial {
        group: GroupId(group),
        social: social(v),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the appeal rate in per mille (0..=500).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_set_appeal_rate(
    h: *mut KodJustice,
    permille: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, JusticeCommand::SetAppealRate { permille }, out_code) }
}

/// Moves to `year` without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_sync_year(
    h: *mut KodJustice,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, JusticeCommand::SyncYear { year }, out_code) }
}

/// Simulates one year (crime, filings, decisions, appeals, challenges).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_advance_year(
    h: *mut KodJustice,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, JusticeCommand::AdvanceYear { seed }, out_code) }
}

fn load(o: &mut String, prefix: &str, l: &Load) {
    let _ = write!(
        o,
        "\"{prefix}_criminal\":{},\"{prefix}_civil\":{}",
        l.criminal, l.civil
    );
}

fn tags(list: &[RightKind]) -> String {
    ids(list.iter().map(|k| u32::from(k.tag())))
}

fn opt_year(o: &mut String, y: Option<i32>) {
    match y {
        Some(y) => {
            let _ = write!(o, "{y}");
        }
        None => o.push_str("null"),
    }
}

/// JSON snapshot of the registry.
pub fn view_json(s: &JusticeState) -> String {
    let ind = s.indicators();
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"appeal_rate\":{},\"unheard\":{},\"people\":{},\"officers\":{},\"clearance\":{},\"pending\":{},\"pending_cases\":{},\"constitutional_court\":{},",
        s.year,
        s.mode.tag(),
        s.appeal_rate,
        s.unheard,
        s.people(),
        s.officers(),
        s.clearance(),
        s.pending(),
        s.pending_cases(),
        s.constitutional_court().map_or(0, |c| c.0)
    );
    let _ = write!(
        o,
        "\"indicators\":{{\"rights\":{},\"norms\":{},\"speed\":{},\"clearance\":{},\"rule_of_law\":{},\"days\":",
        ind.rights, ind.norms, ind.speed, ind.clearance, ind.rule_of_law
    );
    match ind.days {
        Some(d) => {
            let _ = write!(o, "{d}");
        }
        None => o.push_str("null"),
    }
    o.push_str("},\"courts\":[");
    for (i, c) in s.courts.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", c.id.0);
        json_str(&mut o, &c.name);
        let _ = write!(
            o,
            ",\"level\":{},\"houses\":{},\"judges\":{},\"capacity\":{},\"used\":{},",
            c.level.tag(),
            c.houses,
            c.judges,
            c.capacity(),
            c.used
        );
        load(&mut o, "pending", &c.pending);
        o.push(',');
        load(&mut o, "filed", &c.filed);
        o.push(',');
        load(&mut o, "decided", &c.decided);
        o.push('}');
    }
    o.push_str("],\"rights\":[");
    for (i, r) in s.rights.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"kind\":{},\"status\":{},\"since\":{}}}",
            r.kind.tag(),
            r.status.tag(),
            r.since
        );
    }
    o.push_str("],\"rules\":[");
    for (i, r) in s.rules.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id.0);
        json_str(&mut o, &r.name);
        let violations = if r.status == kod_justice::RuleStatus::InForce {
            s.violations(r)
        } else {
            Vec::new()
        };
        let _ = write!(
            o,
            ",\"restricts\":[{}],\"enacted\":{},\"status\":{},\"violations\":[{}],\"ended\":",
            tags(&r.restricts),
            r.enacted,
            r.status.tag(),
            tags(&violations)
        );
        opt_year(&mut o, r.ended);
        o.push('}');
    }
    o.push_str("],\"cases\":[");
    for (i, c) in s.cases.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"id\":{},\"rule\":{},\"court\":{},\"filed\":{},\"verdict\":{},\"decided\":",
            c.id.0,
            c.rule.0,
            c.court.0,
            c.filed,
            c.verdict.tag()
        );
        opt_year(&mut o, c.decided);
        o.push('}');
    }
    o.push_str("],\"decisions\":[");
    for (i, d) in s.decisions.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"case\":{},\"rule\":{},\"court\":{},\"year\":{},\"verdict\":{},\"violated\":[{}]}}",
            d.case.0,
            d.rule.0,
            d.court.0,
            d.year,
            d.verdict.tag(),
            tags(&d.violated)
        );
    }
    o.push_str("],\"agencies\":[");
    for (i, a) in s.agencies.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", a.id.0);
        json_str(&mut o, &a.name);
        let _ = write!(o, ",\"officers\":{}}}", a.officers);
    }
    o.push_str("],\"groups\":[");
    for (i, g) in s.groups.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", g.id.0);
        json_str(&mut o, &g.data.name);
        o.push_str(",\"culture\":");
        json_str(&mut o, &g.data.culture);
        o.push_str(",\"religion\":");
        json_str(&mut o, &g.data.religion);
        let f = &g.data.social;
        let _ = write!(
            o,
            ",\"people\":{},\"unemployment\":{},\"poverty\":{},\"youth\":{},\"urban\":{},\"offences\":{}}}",
            g.data.people, f.unemployment, f.poverty, f.youth, f.urban, g.offences
        );
    }
    o.push_str("],\"last\":");
    match &s.last {
        Some(r) => {
            let _ = write!(
                o,
                "{{\"year\":{},\"offences\":{},\"solved\":{},",
                r.year, r.offences, r.solved
            );
            load(&mut o, "filed", &r.filed);
            o.push(',');
            load(&mut o, "decided", &r.decided);
            let _ = write!(
                o,
                ",\"appealed\":{},\"unheard\":{},\"clearance\":{}}}",
                r.appealed, r.unheard, r.clearance
            );
        }
        None => o.push_str("null"),
    }
    let _ = write!(o, ",\"errors\":{}}}", s.check().len());
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_view_json(
    h: *mut KodJustice,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_justice(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: JusticeState) -> Simulation<JusticeDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.justice` 1, checksummed save file).
///
/// # Safety
/// As [`kod_justice_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_save(
    h: *mut KodJustice,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_justice(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_justice_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_justice_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodJustice,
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
        match SaveFile::load::<JusticeDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates justice invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
