//! F-05 polities, territories and national identity over the C ABI
//! (`kod_polity_*`, #15). Every command runs as one simulation tick; the
//! validation result comes back through `out_code` (0 = applied, otherwise
//! `CommandError::code()`). `kod_polity_view_json` is the read-only snapshot.
//! Territory ids are F-04 province ids; register them before founding.

use std::fmt::Write as _;

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_polity::{
    Citizenship, GovernmentForm, Holiday, NationalIdentity, PolityCommand, PolityDomain,
    PolityEvent, PolityId, PolityState, RelationKind,
};

use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque polity handle.
pub struct KodPolity {
    sim: Simulation<PolityDomain>,
    sequence: u64,
    poisoned: bool,
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_polity(
    h: *mut KodPolity,
    body: impl FnOnce(&mut KodPolity) -> KodStatus,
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

fn new_handle(sim: Simulation<PolityDomain>) -> *mut KodPolity {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodPolity {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty polity registry (no territories, no polities).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_create(
    abi_version: u32,
    out: *mut *mut KodPolity,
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
            PolityState::new([]),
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
pub unsafe extern "C" fn kod_polity_destroy(h: *mut KodPolity) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// # Safety
/// `h` live handle; `out_code`/`out_polity` null or valid.
unsafe fn run(
    h: *mut KodPolity,
    command: PolityCommand,
    out_code: *mut u32,
    out_polity: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_polity(h, |p| {
            p.sequence += 1;
            let env = CommandEnvelope {
                actor: ActorId::new(1),
                sequence: p.sequence,
                execute_at: p.sim.next_tick(),
                command,
            };
            if let Err(e) = p.sim.submit(env) {
                set_error(e.to_string());
                return KodStatus::SubmitRejected;
            }
            let report = p.sim.step();
            let (code, founded) = match crate::own_outcome(&report.commands, p.sequence) {
                CommandOutcome::Applied => {
                    let founded = report.events.iter().find_map(|e| match e {
                        PolityEvent::Founded(id) => Some(id.0),
                        PolityEvent::Changed(_) => None,
                    });
                    (0, founded.unwrap_or(0))
                }
                CommandOutcome::Rejected(e) => {
                    set_error(e.to_string());
                    (e.code(), 0)
                }
            };
            if !out_polity.is_null() {
                write_out(out_polity, founded);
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
/// `ids` valid for `count` elements.
unsafe fn read_ids(ids: *const u32, count: usize) -> Result<Vec<u32>, KodStatus> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if ids.is_null() {
        set_error("null ids");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `count` elements.
    Ok(unsafe { std::slice::from_raw_parts(ids, count) }.to_vec())
}

fn form_of(tag: u8) -> Result<GovernmentForm, KodStatus> {
    GovernmentForm::from_tag(tag).ok_or_else(|| {
        set_error("form must be 0..=5");
        KodStatus::InvalidArgument
    })
}

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

/// Registers territories (F-04 province ids); idempotent.
///
/// # Safety
/// `h` live handle; `ids` valid for `count`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_register_territories(
    h: *mut KodPolity,
    ids: *const u32,
    count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let ids = try_status!(unsafe { read_ids(ids, count) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::RegisterTerritories(ids),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Founds a polity. `form` 0..=5 (Monarchy, Republic, Federation, Theocracy,
/// Confederation, Other); `color` 0xRRGGBB; `exile` 1 with no territory.
/// `out_polity` receives the new id.
///
/// # Safety
/// `h` live handle; pointers valid for their lengths; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_found(
    h: *mut KodPolity,
    name: *const u8,
    len: usize,
    form: u8,
    color: u32,
    territory: *const u32,
    count: usize,
    exile: u8,
    out_code: *mut u32,
    out_polity: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let (name, territory) = unsafe {
        (
            try_status!(read_str(name, len)),
            try_status!(read_ids(territory, count)),
        )
    };
    let form = try_status!(form_of(form));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::Found {
                name,
                form,
                color,
                territory,
                exile: exile != 0,
            },
            out_code,
            out_polity,
        )
    }
}

/// Secedes `territory` of `from` into a new polity (`out_polity`).
///
/// # Safety
/// As [`kod_polity_found`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_secede(
    h: *mut KodPolity,
    from: u32,
    territory: *const u32,
    count: usize,
    name: *const u8,
    len: usize,
    form: u8,
    color: u32,
    out_code: *mut u32,
    out_polity: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let (name, territory) = unsafe {
        (
            try_status!(read_str(name, len)),
            try_status!(read_ids(territory, count)),
        )
    };
    let form = try_status!(form_of(form));
    let command = PolityCommand::Secede {
        from: PolityId(from),
        territory,
        name,
        form,
        color,
    };
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, out_polity) }
}

/// Renames a polity.
///
/// # Safety
/// `h` live handle; `name` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_rename(
    h: *mut KodPolity,
    polity: u32,
    name: *const u8,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::Rename(PolityId(polity), name),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Dissolves a polity.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_dissolve(
    h: *mut KodPolity,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::Dissolve(PolityId(polity)),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Merges `from` into `into`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_merge(
    h: *mut KodPolity,
    from: u32,
    into: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::Merge {
                from: PolityId(from),
                into: PolityId(into),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Transfers possession of territories to `to` (recognition unaffected).
///
/// # Safety
/// `h` live handle; `territory` valid for `count`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_transfer(
    h: *mut KodPolity,
    territory: *const u32,
    count: usize,
    to: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let territory = try_status!(unsafe { read_ids(territory, count) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::Transfer {
                territory,
                to: PolityId(to),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sets capital and seat of government (0 = none).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_set_seats(
    h: *mut KodPolity,
    polity: u32,
    capital: u32,
    seat: u32,
    out_code: *mut u32,
) -> KodStatus {
    let command = PolityCommand::SetSeats {
        polity: PolityId(polity),
        capital: (capital != 0).then_some(capital),
        seat: (seat != 0).then_some(seat),
    };
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut()) }
}

/// Sets form of state (0..=5), colour and citizenship (0 descent, 1 birthplace, 2 mixed).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_set_form(
    h: *mut KodPolity,
    polity: u32,
    form: u8,
    color: u32,
    citizenship: u8,
    out_code: *mut u32,
) -> KodStatus {
    let form = try_status!(form_of(form));
    let Some(rule) = Citizenship::from_tag(citizenship) else {
        set_error("citizenship must be 0..=2");
        return KodStatus::InvalidArgument;
    };
    // SAFETY: forwarded.
    let status = unsafe {
        run(
            h,
            PolityCommand::SetForm(PolityId(polity), form, color),
            out_code,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: `out_code` null or valid by contract.
    if status != KodStatus::Ok || (!out_code.is_null() && unsafe { *out_code } != 0) {
        return status;
    }
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::SetCitizenship(PolityId(polity), rule),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Replaces the national identity. `languages` and `holiday_names` are
/// newline-separated UTF-8; `months`/`days` hold `holiday_count` entries;
/// empty `anthem` = none.
///
/// # Safety
/// All pointers valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_set_identity(
    h: *mut KodPolity,
    polity: u32,
    languages: *const u8,
    languages_len: usize,
    anthem: *const u8,
    anthem_len: usize,
    months: *const u8,
    days: *const u8,
    holiday_names: *const u8,
    holiday_names_len: usize,
    holiday_count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let (languages, anthem, names) = unsafe {
        (
            try_status!(read_str(languages, languages_len)),
            try_status!(read_str(anthem, anthem_len)),
            try_status!(read_str(holiday_names, holiday_names_len)),
        )
    };
    let names: Vec<&str> = if holiday_count == 0 {
        Vec::new()
    } else {
        names.split('\n').collect()
    };
    if names.len() != holiday_count || (holiday_count > 0 && (months.is_null() || days.is_null())) {
        set_error("holiday arrays and names must have holiday_count entries");
        return KodStatus::InvalidArgument;
    }
    let holidays = (0..holiday_count)
        // SAFETY: caller guarantees `holiday_count` entries.
        .map(|i| Holiday {
            month: unsafe { *months.add(i) },
            day: unsafe { *days.add(i) },
            name: names[i].to_owned(),
        })
        .collect();
    let identity = NationalIdentity {
        languages: languages
            .split('\n')
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        holidays,
        anthem: (!anthem.is_empty()).then_some(anthem),
    };
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::SetIdentity(PolityId(polity), identity),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sets assets and debts (until the budget feature owns them).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_set_finances(
    h: *mut KodPolity,
    polity: u32,
    assets: i64,
    debts: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PolityCommand::SetFinances(PolityId(polity), assets, debts),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Makes `subject` a colony (0), protectorate (1) or vassal (2) of `overlord`;
/// `overlord` 0 ends the dependency.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_set_relation(
    h: *mut KodPolity,
    subject: u32,
    overlord: u32,
    kind: u8,
    out_code: *mut u32,
) -> KodStatus {
    let command = if overlord == 0 {
        PolityCommand::ClearRelation(PolityId(subject))
    } else {
        let Some(kind) = RelationKind::from_tag(kind) else {
            set_error("kind must be 0..=2");
            return KodStatus::InvalidArgument;
        };
        PolityCommand::SetRelation {
            subject: PolityId(subject),
            overlord: PolityId(overlord),
            kind,
        }
    };
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut()) }
}

/// `by` recognises (1) or withdraws recognition (0) of `of`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_recognize(
    h: *mut KodPolity,
    by: u32,
    of: u32,
    recognized: u8,
    out_code: *mut u32,
) -> KodStatus {
    let command = PolityCommand::Recognize {
        by: PolityId(by),
        of: PolityId(of),
        recognized: recognized != 0,
    };
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut()) }
}

pub(crate) fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub(crate) fn ids(list: impl IntoIterator<Item = u32>) -> String {
    list.into_iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// JSON snapshot: polities with territory, identity, finances, relations and recognitions.
pub fn view_json(state: &PolityState) -> String {
    let mut o = String::from("{\"polities\":[");
    for (i, p) in state.polities.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", p.id.0);
        json_str(&mut o, &p.name);
        let _ = write!(
            o,
            ",\"form\":{},\"color\":{},\"status\":{},\"capital\":{},\"seat\":{},\"citizenship\":{},\"assets\":{},\"debts\":{},\"territory\":[{}],\"languages\":[",
            p.form as u8,
            p.color,
            p.status as u8,
            p.capital.unwrap_or(0),
            p.seat.unwrap_or(0),
            p.citizenship as u8,
            p.assets,
            p.debts,
            ids(state.territory_of(p.id))
        );
        for (j, l) in p.identity.languages.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            json_str(&mut o, l);
        }
        o.push_str("],\"holidays\":[");
        for (j, h) in p.identity.holidays.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            let _ = write!(o, "{{\"month\":{},\"day\":{},\"name\":", h.month, h.day);
            json_str(&mut o, &h.name);
            o.push('}');
        }
        o.push_str("],\"anthem\":");
        match &p.identity.anthem {
            Some(a) => json_str(&mut o, a),
            None => o.push_str("null"),
        }
        let (overlord, kind) = state
            .relations
            .get(&p.id)
            .map_or((0, 0), |(ov, k)| (ov.0, *k as u8 + 1));
        let recognized_by = ids(state
            .recognitions
            .iter()
            .filter(|(_, of)| *of == p.id)
            .map(|(by, _)| by.0));
        let _ = write!(
            o,
            ",\"overlord\":{overlord},\"relation\":{kind},\"recognized_by\":[{recognized_by}]}}"
        );
    }
    let _ = write!(
        o,
        "],\"territories\":[{}],\"errors\":{}}}",
        ids(state.territories.iter().copied()),
        state.check().len()
    );
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_view_json(
    h: *mut KodPolity,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_polity(h, |p| {
            copy_out(view_json(p.sim.state()).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.polity`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_save(
    h: *mut KodPolity,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_polity(h, |p| copy_out(&SaveFile::write(&p.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_polity_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_polity_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodPolity,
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
        match SaveFile::load::<PolityDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates polity invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
