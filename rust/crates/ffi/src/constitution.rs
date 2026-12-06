//! F-07 constitutions over the C ABI (`kod_constitution_*`, #17).
//! Every command runs as one simulation tick; the validation result comes back
//! through `out_code` (0 = applied, otherwise `CommandError::code()`, 1 =
//! unauthorized). `kod_constitution_view_json` is the read-only snapshot for
//! the constitution panel. Polity ids are `kod_polity` ids.
//!
//! Stable tags: organs 0..=4 (head of state, government, legislature, court,
//! people); powers 0..=11 (legislate, budget, declare war, make peace,
//! appoint, dismiss, judicial review, veto, declare emergency, amend,
//! dissolve, pardon); templates 0..=4 (absolute monarchy, constitutional
//! monarchy, presidential, parliamentary, federal republic); forms 0..=2
//! (monarchy, republic, free); appointment 0..=5 (hereditary, popular
//! election, by head of state, by legislature, by head with consent,
//! co-optation); legislature 0..=2 (none, uni-, bicameral); modes 0..=1
//! (realism, sandbox); actions 0..=2 (use power, appoint organ, dismiss organ).

use std::fmt::Write as _;

use kod_constitution::{
    Action, AmendmentId, AmendmentStatus, AppointmentRule, Article, ArticleId, Change,
    ConstitutionCommand, ConstitutionDomain, ConstitutionEvent, ConstitutionState, EmergencyRule,
    GovForm, Holder, LegislatureKind, LogEntry, Mode, Office, Power, Procedure, Template,
};
use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_person::OfficeKind;

use super::person::KodPerson;
use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque constitution registry handle.
pub struct KodConstitution {
    sim: Simulation<ConstitutionDomain>,
    sequence: u64,
    poisoned: bool,
}

/// A change to a constitution (amendment content or sandbox override).
/// `kind` selects the meaning of the other fields:
///
/// | kind | change            | fields                                                        |
/// |------|-------------------|---------------------------------------------------------------|
/// | 0    | form              | `value` form, `text` name                                     |
/// | 1    | office            | `holder`, `text` title, `term` years (0 = life), `value` appointment |
/// | 2    | remove office     | `holder` (government or court)                                |
/// | 3    | legislature       | `value` structure, `number` seats                             |
/// | 4    | court independent | `value` 0/1                                                   |
/// | 5    | grant power       | `holder`, `value` power                                       |
/// | 6    | revoke power      | `holder`, `value` power                                       |
/// | 7    | emergency rule    | `term` max years, `holder` receiver, `number` power bit mask  |
/// | 8    | procedure         | `value` 0 decree, 1 legislature, 2 referendum, 3 both; `term` legislature %, `number` referendum % |
/// | 9    | add article       | `text` title, `body` text                                     |
/// | 10   | edit article      | `number` id, `text` title, `body` text                        |
/// | 11   | remove article    | `number` id                                                   |
/// | 12   | adopt template    | `value` template                                              |
#[repr(C)]
pub struct KodConstitutionChange {
    /// Change kind 0..=12.
    pub kind: u8,
    /// Organ tag.
    pub holder: u8,
    /// Kind-specific tag or flag.
    pub value: u8,
    /// Term, maximum years or legislature threshold.
    pub term: u8,
    /// Seats, article id, power mask or referendum threshold.
    pub number: u32,
    /// Name or title (UTF-8, explicit length).
    pub text: *const u8,
    /// Text length.
    pub text_len: usize,
    /// Article text (UTF-8, explicit length).
    pub body: *const u8,
    /// Body length.
    pub body_len: usize,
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

fn holder(tag: u8) -> Result<Holder, KodStatus> {
    Holder::from_tag(tag).ok_or_else(|| bad("organ must be 0..=4"))
}

fn power(tag: u8) -> Result<Power, KodStatus> {
    Power::from_tag(tag).ok_or_else(|| bad("power must be 0..=11"))
}

fn template(tag: u8) -> Result<Template, KodStatus> {
    Template::from_tag(tag).ok_or_else(|| bad("template must be 0..=4"))
}

fn action(kind: u8, arg: u8) -> Result<Action, KodStatus> {
    Ok(match kind {
        0 => Action::Use(power(arg)?),
        1 => Action::Appoint(holder(arg)?),
        2 => Action::Dismiss(holder(arg)?),
        _ => return Err(bad("action must be 0..=2")),
    })
}

fn percent(v: i32) -> Result<Option<u8>, KodStatus> {
    match v {
        -1 => Ok(None),
        0..=100 => Ok(Some(v as u8)),
        _ => Err(bad("votes must be -1 (none) or 0..=100")),
    }
}

/// # Safety
/// `c` null or valid; its string pointers valid for their lengths.
unsafe fn read_change(c: *const KodConstitutionChange) -> Result<Change, KodStatus> {
    if c.is_null() {
        set_error("null change");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller contract.
    let c = unsafe { &*c };
    // SAFETY: caller contract.
    let (text, body) = unsafe { (read_str(c.text, c.text_len)?, read_str(c.body, c.body_len)?) };
    let pct = |v: u32| u8::try_from(v).map_err(|_| bad("threshold must be 51..=100"));
    Ok(match c.kind {
        0 => Change::SetForm(
            GovForm::from_tag(c.value).ok_or_else(|| bad("form must be 0..=2"))?,
            text,
        ),
        1 => Change::SetOffice(Office {
            holder: holder(c.holder)?,
            title: text,
            term: c.term,
            appointment: AppointmentRule::from_tag(c.value)
                .ok_or_else(|| bad("appointment must be 0..=5"))?,
        }),
        2 => Change::RemoveOffice(holder(c.holder)?),
        3 => Change::SetLegislature(
            LegislatureKind::from_tag(c.value).ok_or_else(|| bad("legislature must be 0..=2"))?,
            u16::try_from(c.number).map_err(|_| bad("seats must be 0..=1000"))?,
        ),
        4 => Change::SetCourtIndependent(match c.value {
            0 => false,
            1 => true,
            _ => return Err(bad("flag must be 0 or 1")),
        }),
        5 => Change::Grant(holder(c.holder)?, power(c.value)?),
        6 => Change::Revoke(holder(c.holder)?, power(c.value)?),
        7 => {
            if c.number >> Power::ALL.len() != 0 {
                return Err(bad("unknown power bit"));
            }
            Change::SetEmergency(EmergencyRule {
                max_years: c.term,
                transfers_to: holder(c.holder)?,
                suspends: Power::ALL
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| c.number & (1 << i) != 0)
                    .map(|(_, p)| *p)
                    .collect(),
            })
        }
        8 => Change::SetProcedure(match c.value {
            0 => Procedure::Decree,
            1 => Procedure::Legislature(c.term),
            2 => Procedure::Referendum(pct(c.number)?),
            3 => Procedure::Both {
                legislature: c.term,
                referendum: pct(c.number)?,
            },
            _ => return Err(bad("procedure must be 0..=3")),
        }),
        9 => Change::AddArticle(Article {
            title: text,
            text: body,
        }),
        10 => Change::EditArticle(
            ArticleId(c.number),
            Article {
                title: text,
                text: body,
            },
        ),
        11 => Change::RemoveArticle(ArticleId(c.number)),
        12 => Change::Adopt(template(c.value)?),
        _ => return Err(bad("change kind must be 0..=12")),
    })
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodConstitution,
    body: impl FnOnce(&mut KodConstitution) -> KodStatus,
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

impl KodConstitution {
    /// Read-only state for other adapters (legislation checks the legislate power).
    pub(crate) fn state(&self) -> &ConstitutionState {
        self.sim.state()
    }
}

fn new_handle(sim: Simulation<ConstitutionDomain>) -> *mut KodConstitution {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodConstitution {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty constitution registry (realism mode).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_create(
    abi_version: u32,
    out: *mut *mut KodConstitution,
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
            ConstitutionState::new(),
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
pub unsafe extern "C" fn kod_constitution_destroy(h: *mut KodConstitution) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Runs one command; `out_id` receives a new amendment id (else 0).
///
/// # Safety
/// `h` live handle; `out_code`/`out_id` null or valid.
unsafe fn run(
    h: *mut KodConstitution,
    command: ConstitutionCommand,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let proposes = matches!(command, ConstitutionCommand::Propose { .. });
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
                        ConstitutionEvent::Amendment(id) if proposes => Some(id.0),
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

/// Gives a polity without constitution one from a template.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_establish(
    h: *mut KodConstitution,
    polity: u32,
    template_tag: u8,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    let template = try_status!(template(template_tag));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Establish {
                polity,
                template,
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Proposes an amendment by an organ holding the amend power;
/// `out_amendment` receives its id.
///
/// # Safety
/// `h` live handle; `change` valid; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_propose(
    h: *mut KodConstitution,
    polity: u32,
    by: u8,
    change: *const KodConstitutionChange,
    year: i32,
    out_code: *mut u32,
    out_amendment: *mut u32,
) -> KodStatus {
    let by = try_status!(holder(by));
    // SAFETY: forwarded.
    let change = try_status!(unsafe { read_change(change) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Propose {
                polity,
                by,
                change,
                year,
            },
            out_code,
            out_amendment,
        )
    }
}

/// Records the vote on a pending amendment and decides it. Votes are
/// yes-percentages 0..=100, or -1 where the procedure needs none.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_decide(
    h: *mut KodConstitution,
    amendment: u32,
    legislature_yes: i32,
    referendum_yes: i32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    let legislature_yes = try_status!(percent(legislature_yes));
    let referendum_yes = try_status!(percent(referendum_yes));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Decide {
                amendment: AmendmentId(amendment),
                legislature_yes,
                referendum_yes,
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Withdraws a pending amendment.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_withdraw(
    h: *mut KodConstitution,
    amendment: u32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Withdraw {
                amendment: AmendmentId(amendment),
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Declares a state of emergency for `years` years from `year`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_declare_emergency(
    h: *mut KodConstitution,
    polity: u32,
    by: u8,
    year: i32,
    years: u8,
    out_code: *mut u32,
) -> KodStatus {
    let by = try_status!(holder(by));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::DeclareEmergency {
                polity,
                by,
                year,
                years,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Ends the state of emergency.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_end_emergency(
    h: *mut KodConstitution,
    polity: u32,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::EndEmergency { polity, year },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// An organ performs an action (`action` 0 use power, 1 appoint organ,
/// 2 dismiss organ; `arg` the power or organ tag). Code 1 = not allowed.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_exercise(
    h: *mut KodConstitution,
    polity: u32,
    by: u8,
    action_kind: u8,
    arg: u8,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    let by = try_status!(holder(by));
    let action = try_status!(action(action_kind, arg));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Exercise {
                polity,
                by,
                action,
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

fn organ_of(kind: OfficeKind) -> Option<Holder> {
    match kind {
        OfficeKind::Ruler => Some(Holder::HeadOfState),
        OfficeKind::Minister => Some(Holder::Government),
        OfficeKind::Judge => Some(Holder::Court),
        _ => None,
    }
}

/// Checks whether a person may perform an action through the offices they
/// hold in `polity` (ruler = head of state, minister = government, judge =
/// court). Read-only: nothing is recorded. `out_code` 0 = allowed,
/// 1 = not allowed, 2 = unknown polity, person or organ; `out_organ`
/// receives the authorising organ tag (255 if none).
///
/// # Safety
/// `h`, `persons` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_authorize_person(
    h: *mut KodConstitution,
    persons: *mut KodPerson,
    person: u32,
    polity: u32,
    action_kind: u8,
    arg: u8,
    year: i32,
    out_code: *mut u32,
    out_organ: *mut u8,
) -> KodStatus {
    let action = try_status!(action(action_kind, arg));
    if persons.is_null() {
        set_error("null person handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            // SAFETY: caller guarantees a live person handle not used concurrently.
            let ps = (*persons).state();
            let organs: Vec<Holder> = ps
                .offices_of(kod_person::PersonId(person))
                .into_iter()
                .filter_map(|o| ps.offices.get(&o))
                .filter(|o| o.polity == polity)
                .filter_map(|o| organ_of(o.kind))
                .collect();
            let state = c.sim.state();
            let (code, organ) = if !state.polities.contains_key(&polity)
                || !ps.persons.contains_key(&kod_person::PersonId(person))
            {
                (2, 255)
            } else {
                match organs
                    .iter()
                    .find(|o| state.authorize(polity, **o, action, year).is_ok())
                {
                    Some(o) => (0, *o as u8),
                    None => {
                        set_error("unauthorized");
                        (1, 255)
                    }
                }
            };
            if !out_organ.is_null() {
                write_out(out_organ, organ);
            }
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Sandbox only: changes (or with kind 12 establishes) a constitution
/// directly; logged with year and reason. Code 1 in realism mode.
///
/// # Safety
/// `h` live handle; `change` valid; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_override(
    h: *mut KodConstitution,
    polity: u32,
    change: *const KodConstitutionChange,
    reason: *const u8,
    len: usize,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let change = try_status!(unsafe { read_change(change) });
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Override {
                polity,
                change,
                reason,
                year,
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Removes the constitution of a polity; pending amendments are withdrawn.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_abolish(
    h: *mut KodConstitution,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ConstitutionCommand::Abolish(polity),
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Switches between realism (0) and sandbox (1); logged with reason.
///
/// # Safety
/// `h` live handle; `reason` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_set_mode(
    h: *mut KodConstitution,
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
        run(
            h,
            ConstitutionCommand::SetMode { mode, reason, year },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

fn procedure_json(o: &mut String, p: Procedure) {
    let kind = match p {
        Procedure::Decree => 0,
        Procedure::Legislature(_) => 1,
        Procedure::Referendum(_) => 2,
        Procedure::Both { .. } => 3,
    };
    let _ = write!(
        o,
        "{{\"kind\":{kind},\"legislature\":{},\"referendum\":{}}}",
        p.legislature().unwrap_or(0),
        p.referendum().unwrap_or(0)
    );
}

fn tags<T: Copy + Into<u32>>(set: impl IntoIterator<Item = T>) -> String {
    ids(set.into_iter().map(Into::into))
}

fn change_json(o: &mut String, c: &Change) {
    // kind matches KodConstitutionChange; fields as in that table.
    let (kind, holder, value, number, text, body): (u8, i32, i32, i64, Option<&str>, Option<&str>) =
        match c {
            Change::SetForm(f, n) => (0, -1, *f as i32, 0, Some(n), None),
            Change::SetOffice(of) => (
                1,
                of.holder as i32,
                of.appointment as i32,
                i64::from(of.term),
                Some(&of.title),
                None,
            ),
            Change::RemoveOffice(h) => (2, *h as i32, -1, 0, None, None),
            Change::SetLegislature(k, s) => (3, -1, *k as i32, i64::from(*s), None, None),
            Change::SetCourtIndependent(b) => (4, -1, i32::from(*b), 0, None, None),
            Change::Grant(h, p) => (5, *h as i32, *p as i32, 0, None, None),
            Change::Revoke(h, p) => (6, *h as i32, *p as i32, 0, None, None),
            Change::SetEmergency(e) => (
                7,
                e.transfers_to as i32,
                -1,
                i64::from(e.max_years),
                None,
                None,
            ),
            Change::SetProcedure(p) => (
                8,
                -1,
                match p {
                    Procedure::Decree => 0,
                    Procedure::Legislature(_) => 1,
                    Procedure::Referendum(_) => 2,
                    Procedure::Both { .. } => 3,
                },
                0,
                None,
                None,
            ),
            Change::AddArticle(a) => (9, -1, -1, 0, Some(&a.title), Some(&a.text)),
            Change::EditArticle(id, a) => {
                (10, -1, -1, i64::from(id.0), Some(&a.title), Some(&a.text))
            }
            Change::RemoveArticle(id) => (11, -1, -1, i64::from(id.0), None, None),
            Change::Adopt(t) => (12, -1, *t as i32, 0, None, None),
        };
    let _ = write!(
        o,
        "{{\"kind\":{kind},\"holder\":{holder},\"value\":{value},\"number\":{number},\"text\":"
    );
    json_str(o, text.unwrap_or(""));
    o.push_str(",\"body\":");
    json_str(o, body.unwrap_or(""));
    if let Change::SetProcedure(p) = c {
        o.push_str(",\"procedure\":");
        procedure_json(o, *p);
    }
    o.push('}');
}

/// JSON snapshot: mode, sandbox log and, per polity (all with `polity` 0),
/// constitution, effective powers in `year`, emergency and amendments.
pub fn view_json(state: &ConstitutionState, polity: u32, year: i32) -> String {
    let mut o = format!(
        "{{\"mode\":{},\"year\":{year},\"polities\":[",
        state.mode as u8
    );
    let mut first = true;
    for (p, pc) in state
        .polities
        .iter()
        .filter(|(p, _)| polity == 0 || **p == polity)
    {
        if !first {
            o.push(',');
        }
        first = false;
        let c = &pc.constitution;
        let _ = write!(o, "{{\"polity\":{p},\"form\":{},\"name\":", c.form as u8);
        json_str(&mut o, &c.name);
        let _ = write!(
            o,
            ",\"legislature\":{},\"seats\":{},\"court_independent\":{},\"enacted\":{},\"procedure\":",
            c.legislature as u8, c.seats, c.court_independent, c.enacted
        );
        procedure_json(&mut o, c.procedure);
        o.push_str(",\"offices\":[");
        for (i, of) in c.offices.values().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(o, "{{\"holder\":{},\"title\":", of.holder as u8);
            json_str(&mut o, &of.title);
            let _ = write!(
                o,
                ",\"term\":{},\"appointment\":{}}}",
                of.term, of.appointment as u8
            );
        }
        o.push_str("],\"powers\":[");
        for (i, h) in Holder::ALL.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"holder\":{},\"base\":[{}],\"effective\":[{}]}}",
                *h as u8,
                tags(c.powers_of(*h).into_iter().map(|p| p as u8)),
                tags(state.powers(*p, *h, year).into_iter().map(|p| p as u8))
            );
        }
        let e = &c.emergency;
        let _ = write!(
            o,
            "],\"emergency_rule\":{{\"max_years\":{},\"transfers_to\":{},\"suspends\":[{}]}},\"emergency\":",
            e.max_years,
            e.transfers_to as u8,
            tags(e.suspends.iter().map(|p| *p as u8))
        );
        match pc.emergency {
            Some(em) => {
                let _ = write!(
                    o,
                    "{{\"since\":{},\"until\":{},\"active\":{}}}",
                    em.since,
                    em.until,
                    (em.since..=em.until).contains(&year)
                );
            }
            None => o.push_str("null"),
        }
        o.push_str(",\"articles\":[");
        for (i, (id, a)) in c.articles.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(o, "{{\"id\":{},\"title\":", id.0);
            json_str(&mut o, &a.title);
            o.push_str(",\"text\":");
            json_str(&mut o, &a.text);
            o.push('}');
        }
        o.push_str("],\"amendments\":[");
        for (i, a) in state
            .amendments
            .values()
            .filter(|a| a.polity == *p)
            .enumerate()
        {
            if i > 0 {
                o.push(',');
            }
            let (status, decided) = match a.status {
                AmendmentStatus::Pending => ("pending", None),
                AmendmentStatus::Adopted(y) => ("adopted", Some(y)),
                AmendmentStatus::Rejected(y) => ("rejected", Some(y)),
                AmendmentStatus::Withdrawn(y) => ("withdrawn", Some(y)),
            };
            let _ = write!(
                o,
                "{{\"id\":{},\"by\":{},\"proposed\":{},\"status\":\"{status}\",\"decided\":{},\"legislature_yes\":{},\"referendum_yes\":{},\"procedure\":",
                a.id.0,
                a.by as u8,
                a.proposed,
                decided.map_or("null".into(), |y| y.to_string()),
                a.legislature_yes.map_or("null".into(), |v| v.to_string()),
                a.referendum_yes.map_or("null".into(), |v| v.to_string()),
            );
            procedure_json(&mut o, a.procedure);
            o.push_str(",\"change\":");
            change_json(&mut o, &a.change);
            o.push('}');
        }
        o.push_str("]}");
    }
    o.push_str("],\"log\":[");
    for (i, l) in state.log.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        match l {
            LogEntry::Override {
                polity,
                year,
                reason,
                change,
            } => {
                let _ = write!(
                    o,
                    "{{\"kind\":\"override\",\"polity\":{polity},\"year\":{year},\"reason\":"
                );
                json_str(&mut o, reason);
                o.push_str(",\"change\":");
                change_json(&mut o, change);
                o.push('}');
            }
            LogEntry::ModeChanged { year, mode, reason } => {
                let _ = write!(
                    o,
                    "{{\"kind\":\"mode\",\"mode\":{},\"year\":{year},\"reason\":",
                    *mode as u8
                );
                json_str(&mut o, reason);
                o.push('}');
            }
        }
    }
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view for one polity (0 = all) in `year` (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_view_json(
    h: *mut KodConstitution,
    polity: u32,
    year: i32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, year).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.constitution`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_save(
    h: *mut KodConstitution,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_constitution_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_constitution_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodConstitution,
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
        match SaveFile::load::<ConstitutionDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates constitution invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
