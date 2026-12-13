//! F-09 dynasties, succession and biographies over the C ABI
//! (`kod_dynasty_*`, #19).
//!
//! Ids are `u32`; `0` means "none" for optional ids (dynasty, father,
//! mother, polity). Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-dynasty`.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_dynasty::{
    DeathCause, DynastyCommand, DynastyDomain, DynastyId, DynastyState, LifeEvent, MemberDraft,
    MemberId, Rank, Sex, SuccessionRule, TitleId, seed_fixture_at,
};

use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque handle of the dynasty registry.
pub struct KodDynasty {
    state: DynastyState,
    poisoned: bool,
}

/// Attributes of a new member. Strings are UTF-8 with explicit length.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KodDynastyMember {
    /// Name bytes.
    pub name: *const u8,
    /// Name length in bytes.
    pub name_len: usize,
    /// Sex tag (0 male, 1 female).
    pub sex: u8,
    /// Year of birth.
    pub birth: i32,
    /// Non-zero: the member is already dead (historical), see `death`.
    pub has_death: u8,
    /// Year of death when `has_death` is non-zero.
    pub death: i32,
    /// Dynasty id (0: none).
    pub dynasty: u32,
    /// Father id (0: none).
    pub father: u32,
    /// Mother id (0: none).
    pub mother: u32,
    /// Non-zero: born in wedlock.
    pub legitimate: u8,
}

unsafe fn with_dynasty(
    h: *mut KodDynasty,
    body: impl FnOnce(&mut KodDynasty) -> KodStatus,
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

fn new_handle(state: DynastyState) -> *mut KodDynasty {
    Box::into_raw(Box::new(KodDynasty {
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

fn opt_id(v: u32) -> Option<u32> {
    (v != 0).then_some(v)
}

/// Runs a command; `next_id` reads the id the command creates.
///
/// # Safety
/// `h` live handle; `out_code`, `out_id` null or valid.
unsafe fn run(
    h: *mut KodDynasty,
    command: DynastyCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&DynastyState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_dynasty(h, |d| {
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

fn no_id(_: &DynastyState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodDynasty, command: DynastyCommand, out_code: *mut u32) -> KodStatus {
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

fn rule(tag: u8) -> Result<SuccessionRule, KodStatus> {
    SuccessionRule::from_tag(tag).ok_or_else(|| {
        bad("rule: 0 agnatic, 1 cognatic, 2 absolute primogeniture, 3 seniority, 4 elective")
    })
}

/// Creates an empty registry starting in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodDynasty,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if !kod_dynasty::YEAR_RANGE.contains(&year) {
            return bad("year out of range");
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(DynastyState::new(year))) }
    })
}

/// Creates a registry with the fictional seed fixture (Haus Aurelian),
/// moved to start in `year` (-4935..=5000).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodDynasty,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if !(-4935..=5000).contains(&year) {
            return bad("fixture year must be -4935..=5000");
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
pub unsafe extern "C" fn kod_dynasty_destroy(h: *mut KodDynasty) {
    if h.is_null() {
        return;
    }
    // SAFETY: caller passes a handle from this library exactly once.
    let _ = guard(|| {
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Founds a dynasty in the current year; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_found(
    h: *mut KodDynasty,
    name: *const u8,
    name_len: usize,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    unsafe {
        run(h, DynastyCommand::Found { name }, out_code, out_id, |s| {
            s.next_dynasty
        })
    }
}

/// Adds a member; `out_id` receives the new id.
///
/// # Safety
/// `h` live handle; `member` valid (its name valid for `name_len`); outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_add_member(
    h: *mut KodDynasty,
    member: *const KodDynastyMember,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    if member.is_null() {
        set_error("null member");
        return KodStatus::NullPointer;
    }
    // SAFETY: checked non-null; caller guarantees validity.
    let m = unsafe { *member };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(m.name, m.name_len) });
    let sex = try_status!(Sex::from_tag(m.sex).ok_or_else(|| bad("sex: 0 male, 1 female")));
    let draft = MemberDraft {
        name,
        sex,
        birth: m.birth,
        death: (m.has_death != 0).then_some(m.death),
        dynasty: opt_id(m.dynasty).map(DynastyId),
        father: opt_id(m.father).map(MemberId),
        mother: opt_id(m.mother).map(MemberId),
        legitimate: m.legitimate != 0,
    };
    // SAFETY: forwarded.
    unsafe {
        run(h, DynastyCommand::AddMember(draft), out_code, out_id, |s| {
            s.next_member
        })
    }
}

/// Replaces the parents of a member (0: none); cycles are rejected.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_set_parents(
    h: *mut KodDynasty,
    member: u32,
    father: u32,
    mother: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = DynastyCommand::SetParents {
        member: MemberId(member),
        father: opt_id(father).map(MemberId),
        mother: opt_id(mother).map(MemberId),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Marries two living adults.
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_marry(
    h: *mut KodDynasty,
    a: u32,
    b: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, DynastyCommand::Marry(MemberId(a), MemberId(b)), out_code) }
}

/// A member dies in the current year (cause tag 0..=5); titles pass to heirs.
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_die(
    h: *mut KodDynasty,
    member: u32,
    cause: u8,
    out_code: *mut u32,
) -> KodStatus {
    let cause = try_status!(DeathCause::from_tag(cause).ok_or_else(|| bad("cause: 0..=5")));
    let c = DynastyCommand::Die {
        member: MemberId(member),
        cause,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Creates a vacant title (rank 0..=4, rule 0..=4, polity 0: none).
///
/// # Safety
/// As [`kod_dynasty_found`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_create_title(
    h: *mut KodDynasty,
    name: *const u8,
    name_len: usize,
    rank: u8,
    polity: u32,
    rule_tag: u8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let rank = try_status!(Rank::from_tag(rank).ok_or_else(|| bad("rank: 0..=4")));
    let rule = try_status!(rule(rule_tag));
    let c = DynastyCommand::CreateTitle {
        name,
        rank,
        polity: opt_id(polity),
        rule,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_title) }
}

/// Grants a vacant title to a living member.
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_grant(
    h: *mut KodDynasty,
    title: u32,
    member: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = DynastyCommand::Grant {
        title: TitleId(title),
        member: MemberId(member),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// The holder of a title abdicates; the heir inherits.
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_abdicate(
    h: *mut KodDynasty,
    title: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, DynastyCommand::Abdicate(TitleId(title)), out_code) }
}

/// Changes the succession law of a title (rule 0..=4).
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_set_rule(
    h: *mut KodDynasty,
    title: u32,
    rule_tag: u8,
    out_code: *mut u32,
) -> KodStatus {
    let rule = try_status!(rule(rule_tag));
    let c = DynastyCommand::SetRule {
        title: TitleId(title),
        rule,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Appoints the regent of a minor holder.
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_set_regent(
    h: *mut KodDynasty,
    title: u32,
    regent: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = DynastyCommand::SetRegent {
        title: TitleId(title),
        regent: MemberId(regent),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Moves the year forward without mortality (follows the game clock).
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_sync_year(
    h: *mut KodDynasty,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, DynastyCommand::SyncYear(year), out_code) }
}

/// Ages everyone by one year with the seeded mortality table.
///
/// # Safety
/// As [`kod_dynasty_set_parents`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_advance_year(
    h: *mut KodDynasty,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, DynastyCommand::AdvanceYear { seed }, out_code) }
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or_else(|| "null".into(), |v| v.to_string())
}

/// Number of heirs listed per title in the view.
pub const KOD_DYNASTY_VIEW_HEIRS: usize = 10;

/// JSON snapshot: year, dynasties with members, members (age, kinship,
/// spouses, titles), titles (law, holder, regent, crisis, history, heirs and
/// the succession preview) and marriages. Enumerations are stable tags.
pub fn view_json(s: &DynastyState) -> String {
    let mut o = String::new();
    let _ = write!(o, "{{\"year\":{},\"dynasties\":[", s.year);
    for (i, d) in s.dynasties.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", d.id.0);
        json_str(&mut o, &d.name);
        let _ = write!(
            o,
            ",\"founded\":{},\"members\":[{}]}}",
            d.founded,
            ids(s.dynasty_members(d.id).into_iter().map(|m| m.0))
        );
    }
    o.push_str("],\"members\":[");
    for (i, m) in s.members.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let d = &m.data;
        let _ = write!(o, "{{\"id\":{},\"name\":", m.id.0);
        json_str(&mut o, &d.name);
        let _ = write!(
            o,
            ",\"sex\":{},\"birth\":{},\"death\":{},\"age\":{},\"alive\":{},\"cause\":{},\"dynasty\":{},\"father\":{},\"mother\":{},\"legitimate\":{},\"spouses\":[{}],\"children\":[{}],\"titles\":[{}]}}",
            d.sex.tag(),
            d.birth,
            opt(d.death),
            m.age_in(s.year),
            m.alive_in(s.year),
            opt(m.cause.map(|c| c.tag())),
            opt(d.dynasty.map(|x| x.0)),
            opt(d.father.map(|x| x.0)),
            opt(d.mother.map(|x| x.0)),
            d.legitimate,
            ids(s.spouses(m.id).into_iter().map(|x| x.0)),
            ids(s.children(m.id).into_iter().map(|x| x.0)),
            ids(s.titles_of(m.id).into_iter().map(|x| x.0)),
        );
    }
    o.push_str("],\"titles\":[");
    for (i, t) in s.titles.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", t.id.0);
        json_str(&mut o, &t.name);
        let _ = write!(
            o,
            ",\"rank\":{},\"polity\":{},\"rule\":{},\"holder\":{},\"regent\":{},\"crisis\":{},\"history\":[",
            t.rank.tag(),
            opt(t.polity),
            t.rule.tag(),
            opt(t.holder.map(|x| x.0)),
            opt(t.regent.map(|x| x.0)),
            t.crisis
        );
        for (j, x) in t.history.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"member\":{},\"from\":{},\"to\":{},\"start\":{},\"end\":{}}}",
                x.member.0,
                x.from,
                opt(x.to),
                x.start.tag(),
                opt(x.end.map(|e| e.tag()))
            );
        }
        let _ = write!(
            o,
            "],\"heirs\":[{}],\"preview\":",
            ids(s
                .heirs(t.id, KOD_DYNASTY_VIEW_HEIRS)
                .into_iter()
                .map(|x| x.0))
        );
        match s.simulate(t.id) {
            Some(p) => {
                let _ = write!(
                    o,
                    "{{\"heir\":{},\"regent\":{},\"crisis\":{}}}",
                    opt(p.heir.map(|x| x.0)),
                    opt(p.regent.map(|x| x.0)),
                    p.crisis
                );
            }
            None => o.push_str("null"),
        }
        o.push('}');
    }
    o.push_str("],\"marriages\":[");
    for (i, w) in s.marriages.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"a\":{},\"b\":{},\"from\":{},\"to\":{}}}",
            w.a.0,
            w.b.0,
            w.from,
            opt(w.to)
        );
    }
    let _ = write!(o, "],\"errors\":{}}}", s.check().len());
    o
}

/// JSON array of life events (`kind`, `member`, `title`, `other` as in `kod-dynasty`).
pub fn events_json(events: &[LifeEvent]) -> String {
    let mut o = String::from("[");
    for (i, e) in events.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"year\":{},\"kind\":{},\"member\":{},\"title\":{},\"other\":{},\"age\":{}}}",
            e.year,
            e.kind.tag(),
            opt(e.member.map(|x| x.0)),
            opt(e.title.map(|x| x.0)),
            opt(e.other),
            opt(e.age)
        );
    }
    o.push(']');
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_view_json(
    h: *mut KodDynasty,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_dynasty(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Copies the biography of a member as a JSON array (two-call pattern;
/// unknown members give `[]`).
///
/// # Safety
/// As [`kod_dynasty_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_biography_json(
    h: *mut KodDynasty,
    member: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_dynasty(h, |d| {
            let json = events_json(&d.state.biography(MemberId(member)));
            copy_out(json.as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: DynastyState) -> Simulation<DynastyDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.dynasty` 1, checksummed save file).
///
/// # Safety
/// As [`kod_dynasty_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_save(
    h: *mut KodDynasty,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_dynasty(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_dynasty_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_dynasty_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodDynasty,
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
        match SaveFile::load::<DynastyDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates dynasty invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
