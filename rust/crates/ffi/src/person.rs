//! F-08 persons, offices and careers over the C ABI (`kod_person_*`, #18).
//! Every command runs as one simulation tick; the validation result comes back
//! through `out_code` (0 = applied, otherwise `CommandError::code()`).
//! `kod_person_view_json` is the read-only snapshot for the character editor.
//! Polity ids are `kod_polity` ids; 0 means "none".

use std::collections::BTreeSet;
use std::fmt::Write as _;

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_person::{
    Belief, Education, OfficeId, OfficeKind, PersonCommand, PersonDomain, PersonDraft, PersonEvent,
    PersonId, PersonState, Profession, RelationKind, Relationship, Skills, SourceStatus, Trait,
    render_portrait,
};

use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque person registry handle.
pub struct KodPerson {
    sim: Simulation<PersonDomain>,
    sequence: u64,
    poisoned: bool,
}

/// Attributes of a person for create and edit. Strings are UTF-8 with explicit
/// length (no terminator). `traits`/`beliefs` are bit masks over the stable
/// tags (bit n = tag n). `source_len` and `record_len` both 0 means fictional;
/// otherwise the person is historical and both are required.
#[repr(C)]
pub struct KodPersonDraft {
    /// Name.
    pub name: *const u8,
    /// Name length in bytes.
    pub name_len: usize,
    /// Year of birth (astronomical).
    pub birth: i32,
    /// Polity of origin, 0 = none.
    pub origin: u32,
    /// Portrait seed.
    pub portrait: u32,
    /// Education tag 0..=5.
    pub education: u8,
    /// Profession tag 0..=9.
    pub profession: u8,
    /// Administration, diplomacy, military, economy, science (0..=100).
    pub skills: [u8; 5],
    /// Charisma 0..=100.
    pub charisma: u8,
    /// Loyalty 0..=100.
    pub loyalty: u8,
    /// Trait bit mask (tags 0..=11).
    pub traits: u32,
    /// Belief bit mask (tags 0..=8).
    pub beliefs: u32,
    /// Source citation (historical only).
    pub source: *const u8,
    /// Source length.
    pub source_len: usize,
    /// Record within the source (historical only).
    pub record: *const u8,
    /// Record length.
    pub record_len: usize,
}

impl KodPerson {
    /// Read-only state for other adapters (constitution checks).
    pub(crate) fn state(&self) -> &PersonState {
        self.sim.state()
    }
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_person(
    h: *mut KodPerson,
    body: impl FnOnce(&mut KodPerson) -> KodStatus,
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

fn new_handle(sim: Simulation<PersonDomain>) -> *mut KodPerson {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodPerson {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty person registry.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_create(
    abi_version: u32,
    out: *mut *mut KodPerson,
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
            PersonState::new(),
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
pub unsafe extern "C" fn kod_person_destroy(h: *mut KodPerson) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Runs one command; `out_id` receives the first created person or office id.
///
/// # Safety
/// `h` live handle; `out_code`/`out_id` null or valid.
unsafe fn run(
    h: *mut KodPerson,
    command: PersonCommand,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_person(h, |p| {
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
            let (code, created) = match crate::own_outcome(&report.commands, p.sequence) {
                CommandOutcome::Applied => {
                    let created = report.events.iter().find_map(|e| match e {
                        PersonEvent::Created(ids) => ids.first().map(|i| i.0),
                        PersonEvent::OfficeCreated(id) => Some(id.0),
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

fn bad(msg: &str) -> KodStatus {
    set_error(msg);
    KodStatus::InvalidArgument
}

fn mask<T: Copy + Ord>(bits: u32, all: &[T], what: &str) -> Result<BTreeSet<T>, KodStatus> {
    if all.len() < 32 && bits >> all.len() != 0 {
        return Err(bad(what));
    }
    Ok(all
        .iter()
        .enumerate()
        .filter(|(i, _)| bits & (1 << i) != 0)
        .map(|(_, t)| *t)
        .collect())
}

fn mask_of<T: Copy + Ord>(set: &BTreeSet<T>, all: &[T]) -> u32 {
    all.iter()
        .enumerate()
        .filter(|(_, t)| set.contains(t))
        .fold(0, |m, (i, _)| m | (1 << i))
}

/// # Safety
/// `d` null or valid; its string pointers valid for their lengths.
unsafe fn read_draft(d: *const KodPersonDraft) -> Result<PersonDraft, KodStatus> {
    if d.is_null() {
        set_error("null draft");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller contract.
    let d = unsafe { &*d };
    // SAFETY: caller contract.
    let (name, source, record) = unsafe {
        (
            read_str(d.name, d.name_len)?,
            read_str(d.source, d.source_len)?,
            read_str(d.record, d.record_len)?,
        )
    };
    let [administration, diplomacy, military, economy, science] = d.skills;
    Ok(PersonDraft {
        name,
        birth: d.birth,
        origin: (d.origin != 0).then_some(d.origin),
        portrait: d.portrait,
        education: Education::from_tag(d.education)
            .ok_or_else(|| bad("education must be 0..=5"))?,
        profession: Profession::from_tag(d.profession)
            .ok_or_else(|| bad("profession must be 0..=9"))?,
        skills: Skills {
            administration,
            diplomacy,
            military,
            economy,
            science,
        },
        charisma: d.charisma,
        loyalty: d.loyalty,
        traits: mask(d.traits, Trait::ALL, "unknown trait bit")?,
        beliefs: mask(d.beliefs, Belief::ALL, "unknown belief bit")?,
        source: if source.is_empty() && record.is_empty() {
            SourceStatus::Fictional
        } else {
            SourceStatus::Historical { source, record }
        },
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

/// Creates a living person; `out_person` receives the new id.
///
/// # Safety
/// `h` live handle; `draft` valid; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_add(
    h: *mut KodPerson,
    draft: *const KodPersonDraft,
    out_code: *mut u32,
    out_person: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let d = try_status!(unsafe { read_draft(draft) });
    // SAFETY: forwarded.
    unsafe { run(h, PersonCommand::Create(d), out_code, out_person) }
}

/// Replaces the attributes of a person (life dates of current offices must stay valid).
///
/// # Safety
/// As [`kod_person_add`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_edit(
    h: *mut KodPerson,
    person: u32,
    draft: *const KodPersonDraft,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let d = try_status!(unsafe { read_draft(draft) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Edit(PersonId(person), d),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Copies the attributes of a person into `out` (strings point into the
/// handle and stay valid until the next call on it).
///
/// # Safety
/// `h` live handle; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_get(
    h: *mut KodPerson,
    person: u32,
    out: *mut KodPersonDraft,
) -> KodStatus {
    if out.is_null() {
        set_error("null output pointer");
        return KodStatus::NullPointer;
    }
    // SAFETY: forwarded.
    unsafe {
        with_person(h, |p| {
            let Some(person) = p.sim.state().persons.get(&PersonId(person)) else {
                set_error("unknown person");
                return KodStatus::NotFound;
            };
            let d = &person.data;
            let (source, record) = match &d.source {
                SourceStatus::Fictional => ("", ""),
                SourceStatus::Historical { source, record } => (source.as_str(), record.as_str()),
            };
            let s = d.skills;
            write_out(
                out,
                KodPersonDraft {
                    name: d.name.as_ptr(),
                    name_len: d.name.len(),
                    birth: d.birth,
                    origin: d.origin.unwrap_or(0),
                    portrait: d.portrait,
                    education: d.education as u8,
                    profession: d.profession as u8,
                    skills: [
                        s.administration,
                        s.diplomacy,
                        s.military,
                        s.economy,
                        s.science,
                    ],
                    charisma: d.charisma,
                    loyalty: d.loyalty,
                    traits: mask_of(&d.traits, Trait::ALL),
                    beliefs: mask_of(&d.beliefs, Belief::ALL),
                    source: source.as_ptr(),
                    source_len: source.len(),
                    record: record.as_ptr(),
                    record_len: record.len(),
                },
            )
        })
    }
}

/// Records the death of a person in `year`; all offices end.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_die(
    h: *mut KodPerson,
    person: u32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Die(PersonId(person), year),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Removes a person without office (relations and career included).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_remove(
    h: *mut KodPerson,
    person: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Remove(PersonId(person)),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Generates `count` (1..=50) fictional adults alive in `year`; ids are
/// consecutive starting at `out_first`. `origin` 0 = none.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_generate(
    h: *mut KodPerson,
    seed: u64,
    origin: u32,
    year: i32,
    count: u16,
    out_code: *mut u32,
    out_first: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Generate {
                seed,
                origin: (origin != 0).then_some(origin),
                year,
                count,
            },
            out_code,
            out_first,
        )
    }
}

/// Creates an office. `kind` 0..=6 (Ruler, Minister, Judge, Official,
/// General, Entrepreneur, Researcher); rulers have exactly one seat.
///
/// # Safety
/// `h` live handle; `title` valid for `len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_create_office(
    h: *mut KodPerson,
    polity: u32,
    kind: u8,
    title: *const u8,
    len: usize,
    seats: u8,
    out_code: *mut u32,
    out_office: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let title = try_status!(unsafe { read_str(title, len) });
    let kind = try_status!(OfficeKind::from_tag(kind).ok_or_else(|| bad("kind must be 0..=6")));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::CreateOffice {
                polity,
                kind,
                title,
                seats,
            },
            out_code,
            out_office,
        )
    }
}

/// Removes a vacant office.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_remove_office(
    h: *mut KodPerson,
    office: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::RemoveOffice(OfficeId(office)),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Appoints a person (alive, at least 16, free seat, office rules).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_appoint(
    h: *mut KodPerson,
    office: u32,
    person: u32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Appoint {
                office: OfficeId(office),
                person: PersonId(person),
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Dismisses a person from an office.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_dismiss(
    h: *mut KodPerson,
    office: u32,
    person: u32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Dismiss {
                office: OfficeId(office),
                person: PersonId(person),
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sets the relationship of `a` to `b`. `kind` 0..=5 (Spouse, Parent of,
/// Sibling, Friend, Rival, Mentor of).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_relate(
    h: *mut KodPerson,
    a: u32,
    b: u32,
    kind: u8,
    out_code: *mut u32,
) -> KodStatus {
    let kind = try_status!(RelationKind::from_tag(kind).ok_or_else(|| bad("kind must be 0..=5")));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Relate(Relationship {
                a: PersonId(a),
                b: PersonId(b),
                kind,
            }),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Removes the relationship between `a` and `b`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_unrelate(
    h: *mut KodPerson,
    a: u32,
    b: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PersonCommand::Unrelate(PersonId(a), PersonId(b)),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Renders the procedural portrait of `seed` as RGBA (row-major, top row
/// first) into `buf`; `out_len` receives `width * height * 4`. Edges 1..=512.
///
/// # Safety
/// `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_render_portrait(
    seed: u32,
    width: u32,
    height: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    guard(|| match render_portrait(seed, width, height) {
        // SAFETY: forwarded caller contract.
        Some(px) => unsafe { copy_out(&px, buf, cap, out_len) },
        None => bad("portrait edges must be 1..=512"),
    })
}

fn opt(y: Option<i32>) -> String {
    y.map_or_else(|| "null".into(), |y| y.to_string())
}

/// JSON snapshot: persons (attributes, source status, offices, career),
/// offices with holders and relationships. Enumerations are stable tags.
pub fn view_json(state: &PersonState) -> String {
    let mut o = String::from("{\"persons\":[");
    for (i, p) in state.persons.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let d = &p.data;
        let _ = write!(o, "{{\"id\":{},\"name\":", p.id.0);
        json_str(&mut o, &d.name);
        let s = d.skills;
        let _ = write!(
            o,
            ",\"birth\":{},\"death\":{},\"origin\":{},\"portrait\":{},\"education\":{},\"profession\":{},\"skills\":[{},{},{},{},{}],\"charisma\":{},\"loyalty\":{},\"traits\":[{}],\"beliefs\":[{}],\"source\":",
            d.birth,
            opt(p.death),
            d.origin.unwrap_or(0),
            d.portrait,
            d.education as u8,
            d.profession as u8,
            s.administration,
            s.diplomacy,
            s.military,
            s.economy,
            s.science,
            d.charisma,
            d.loyalty,
            ids(d.traits.iter().map(|t| *t as u32)),
            ids(d.beliefs.iter().map(|b| *b as u32)),
        );
        match &d.source {
            SourceStatus::Fictional => o.push_str("{\"status\":\"fictional\"}"),
            SourceStatus::Historical { source, record } => {
                o.push_str("{\"status\":\"historical\",\"source\":");
                json_str(&mut o, source);
                o.push_str(",\"record\":");
                json_str(&mut o, record);
                o.push('}');
            }
        }
        let _ = write!(
            o,
            ",\"offices\":[{}],\"career\":[",
            ids(state.offices_of(p.id).into_iter().map(|x| x.0))
        );
        for (j, c) in state.careers.get(&p.id).into_iter().flatten().enumerate() {
            if j > 0 {
                o.push(',');
            }
            let _ = write!(o, "{{\"office\":{},\"title\":", c.office.0);
            json_str(&mut o, &c.title);
            let _ = write!(
                o,
                ",\"polity\":{},\"kind\":{},\"from\":{},\"to\":{}}}",
                c.polity,
                c.kind as u8,
                c.from,
                opt(c.to)
            );
        }
        o.push_str("]}");
    }
    o.push_str("],\"offices\":[");
    for (i, off) in state.offices.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"id\":{},\"polity\":{},\"kind\":{},\"title\":",
            off.id.0, off.polity, off.kind as u8
        );
        json_str(&mut o, &off.title);
        let _ = write!(
            o,
            ",\"seats\":{},\"holders\":[{}]}}",
            off.seats,
            ids(state.holders(off.id).into_iter().map(|p| p.0))
        );
    }
    o.push_str("],\"relations\":[");
    for (i, ((a, b), k)) in state.relations.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"a\":{},\"b\":{},\"kind\":{}}}", a.0, b.0, *k as u8);
    }
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_view_json(
    h: *mut KodPerson,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_person(h, |p| {
            copy_out(view_json(p.sim.state()).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.person`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_save(
    h: *mut KodPerson,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_person(h, |p| copy_out(&SaveFile::write(&p.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_person_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_person_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodPerson,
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
        match SaveFile::load::<PersonDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates person invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
