//! F-28 treaties, alliances and international organizations over the C ABI
//! (`kod_treaty_*`, #38).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-treaty`: modes 0 realism,
//! 1 sandbox; clause kinds 0 trade, 1 alliance, 2 non-aggression, 3 rights,
//! 4 membership fee, 5 common currency, 6 arbitration; rights 0 transit,
//! 1 military access, 2 trading post; statuses 0 draft, 1 ratifying, 2 in
//! force, 3 expired, 4 terminated, 5 broken, 6 rejected; purposes 0 general,
//! 1 trade, 2 defence, 3 currency, 4 arbitration.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_treaty::{
    ACCEPT_THRESHOLD, ARBITRATION_SINCE, CURRENCY_SINCE, ClauseKind, MAX_TREATY_PARTIES, Mode,
    NOTICE_YEARS, ORGANIZATION_SINCE, OrganizationId, PROPOSAL_YEARS, PartyId, Purpose,
    TreatyCommand, TreatyDomain, TreatyId, TreatyState, TreatyStatus, seed_fixture_at,
};

use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most ended treaties in the JSON view (the newest).
pub const TREATY_VIEW_ENDED: usize = 30;
/// Most breaches in the JSON view (the newest).
pub const TREATY_VIEW_BREACHES: usize = 20;
/// Most log entries in the JSON view (the newest).
pub const TREATY_VIEW_LOG: usize = 20;

/// Opaque handle of the treaty registry.
pub struct KodTreaty {
    state: TreatyState,
    poisoned: bool,
}

unsafe fn with_treaty(
    h: *mut KodTreaty,
    body: impl FnOnce(&mut KodTreaty) -> KodStatus,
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

fn new_handle(state: TreatyState) -> *mut KodTreaty {
    Box::into_raw(Box::new(KodTreaty {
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
    h: *mut KodTreaty,
    command: TreatyCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&TreatyState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_treaty(h, |d| {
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

fn no_id(_: &TreatyState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodTreaty, command: TreatyCommand, out_code: *mut u32) -> KodStatus {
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
unsafe fn read_parties(ids: *const u32, count: usize) -> Result<Vec<PartyId>, KodStatus> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if ids.is_null() {
        set_error("null id list");
        return Err(KodStatus::NullPointer);
    }
    if count > MAX_TREATY_PARTIES {
        return Err(bad("at most 12 parties"));
    }
    // SAFETY: caller guarantees `count` readable values.
    Ok(unsafe { std::slice::from_raw_parts(ids, count) }
        .iter()
        .map(|i| PartyId(*i))
        .collect())
}

fn check_year(year: i32) -> Result<(), KodStatus> {
    if kod_treaty::YEAR_RANGE.contains(&year) {
        Ok(())
    } else {
        Err(bad("year out of range"))
    }
}

fn years16(years: u32) -> Result<u16, KodStatus> {
    u16::try_from(years).map_err(|_| bad("term must be 0..=99 years"))
}

/// Creates a registry with only the own country (`name`) in `year`.
///
/// # Safety
/// `name` valid for `name_len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_create(
    abi_version: u32,
    year: i32,
    name: *const u8,
    name_len: usize,
    out: *mut *mut KodTreaty,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        let name = try_status!(unsafe { read_str(name, name_len) });
        if name.trim().is_empty() || name.len() > kod_treaty::MAX_TEXT_BYTES {
            return bad("name must be 1..=120 bytes");
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(TreatyState::new(year, &name))) }
    })
}

/// Creates a registry with the fictional example world in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodTreaty,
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
pub unsafe extern "C" fn kod_treaty_destroy(h: *mut KodTreaty) {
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
pub unsafe extern "C" fn kod_treaty_set_mode(
    h: *mut KodTreaty,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, TreatyCommand::SetMode { mode }, out_code) }
}

/// Adds a state; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_add_party(
    h: *mut KodTreaty,
    name: *const u8,
    name_len: usize,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    unsafe {
        run(h, TreatyCommand::AddParty { name }, out_code, out_id, |s| {
            s.next_party
        })
    }
}

/// Sandbox: sets the relation of a pair (opinion −100..=100, trust 0..=100).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_set_relation(
    h: *mut KodTreaty,
    a: u32,
    b: u32,
    opinion: i32,
    trust: u32,
    out_code: *mut u32,
) -> KodStatus {
    let (Ok(opinion), Ok(trust)) = (i16::try_from(opinion), u8::try_from(trust)) else {
        return bad("opinion must be -100..=100 and trust 0..=100");
    };
    let c = TreatyCommand::SetRelation {
        a: PartyId(a),
        b: PartyId(b),
        opinion,
        trust,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Drafts a treaty of the own country with `count` parties and a term in
/// years (0 = indefinite); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `title` valid for `title_len`; `parties` valid for
/// `count`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_draft(
    h: *mut KodTreaty,
    title: *const u8,
    title_len: usize,
    parties: *const u32,
    count: usize,
    years: u32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let title = try_status!(unsafe { read_str(title, title_len) });
    // SAFETY: forwarded.
    let parties = try_status!(unsafe { read_parties(parties, count) });
    let years = try_status!(years16(years));
    let c = TreatyCommand::DraftTreaty {
        title,
        parties,
        years,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_treaty) }
}

/// Renames a draft.
///
/// # Safety
/// `h` live handle; `title` valid for `title_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_set_title(
    h: *mut KodTreaty,
    treaty: u32,
    title: *const u8,
    title_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let title = try_status!(unsafe { read_str(title, title_len) });
    let c = TreatyCommand::SetTitle {
        treaty: TreatyId(treaty),
        title,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds a clause (kind 0..=6, value, years 0 = the whole treaty) to a draft.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_add_clause(
    h: *mut KodTreaty,
    treaty: u32,
    kind: u8,
    value: u32,
    years: u32,
    out_code: *mut u32,
) -> KodStatus {
    let Some(kind) = ClauseKind::from_tag(kind) else {
        return bad("clause kind: 0 trade .. 6 arbitration");
    };
    let years = try_status!(years16(years));
    let c = TreatyCommand::AddClause {
        treaty: TreatyId(treaty),
        kind,
        value,
        years,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Changes value and years of clause `index` of a draft.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_set_clause(
    h: *mut KodTreaty,
    treaty: u32,
    index: u32,
    value: u32,
    years: u32,
    out_code: *mut u32,
) -> KodStatus {
    let Ok(index) = u8::try_from(index) else {
        return bad("unknown clause");
    };
    let years = try_status!(years16(years));
    let c = TreatyCommand::SetClause {
        treaty: TreatyId(treaty),
        index,
        value,
        years,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Removes clause `index` from a draft.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_remove_clause(
    h: *mut KodTreaty,
    treaty: u32,
    index: u32,
    out_code: *mut u32,
) -> KodStatus {
    let Ok(index) = u8::try_from(index) else {
        return bad("unknown clause");
    };
    let c = TreatyCommand::RemoveClause {
        treaty: TreatyId(treaty),
        index,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Invites a party to a draft.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_invite(
    h: *mut KodTreaty,
    treaty: u32,
    party: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::InviteParty {
        treaty: TreatyId(treaty),
        party: PartyId(party),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the term of a draft (0 = indefinite).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_set_term(
    h: *mut KodTreaty,
    treaty: u32,
    years: u32,
    out_code: *mut u32,
) -> KodStatus {
    let years = try_status!(years16(years));
    let c = TreatyCommand::SetTerm {
        treaty: TreatyId(treaty),
        years,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Proposes a draft; foreign parties answer at once.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_propose(
    h: *mut KodTreaty,
    treaty: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::Propose {
        treaty: TreatyId(treaty),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// A party ratifies (`approve` 1) or refuses (0) a proposal.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_ratify(
    h: *mut KodTreaty,
    treaty: u32,
    party: u32,
    approve: u8,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::Ratify {
        treaty: TreatyId(treaty),
        party: PartyId(party),
        approve: approve != 0,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// A party gives notice; it leaves after the notice period.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_withdraw(
    h: *mut KodTreaty,
    treaty: u32,
    party: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::Withdraw {
        treaty: TreatyId(treaty),
        party: PartyId(party),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// A party breaks a treaty in force (recorded; arbitration if agreed).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_breach(
    h: *mut KodTreaty,
    treaty: u32,
    party: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::Breach {
        treaty: TreatyId(treaty),
        party: PartyId(party),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Founds an organization (purpose 0..=4, yearly fee in thousand, majority
/// for accessions in per mille); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_found_organization(
    h: *mut KodTreaty,
    name: *const u8,
    name_len: usize,
    purpose: u8,
    fee: u32,
    majority: u32,
    founder: u32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(purpose) = Purpose::from_tag(purpose) else {
        return bad("purpose: 0 general .. 4 arbitration");
    };
    let Ok(majority) = u16::try_from(majority) else {
        return bad("majority must be 501..=1000 per mille");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = TreatyCommand::FoundOrganization {
        name,
        purpose,
        fee,
        majority,
        founder: PartyId(founder),
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_organization) }
}

/// A state applies to join; `out_id` receives the accession treaty.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_apply_membership(
    h: *mut KodTreaty,
    organization: u32,
    party: u32,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::ApplyMembership {
        organization: OrganizationId(organization),
        party: PartyId(party),
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_treaty) }
}

/// A member leaves an organization at once.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_leave_organization(
    h: *mut KodTreaty,
    organization: u32,
    party: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::LeaveOrganization {
        organization: OrganizationId(organization),
        party: PartyId(party),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Throws a draft away.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_discard(
    h: *mut KodTreaty,
    treaty: u32,
    out_code: *mut u32,
) -> KodStatus {
    let c = TreatyCommand::DiscardDraft {
        treaty: TreatyId(treaty),
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Simulates one year: notices, expiry, lapsed proposals, fees, trust.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_advance_year(
    h: *mut KodTreaty,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, TreatyCommand::AdvanceYear {}, out_code) }
}

/// Moves to a later year without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_sync_year(
    h: *mut KodTreaty,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, TreatyCommand::SyncYear { year }, out_code) }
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

fn ids(o: &mut String, items: &[PartyId]) {
    list(o, items, |o, p| {
        let _ = write!(o, "{}", p.0);
    });
}

/// JSON snapshot of the registry.
pub fn view_json(s: &TreatyState) -> String {
    let ind = s.indicators();
    let own = s.own;
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"own\":{},\"organization_since\":{ORGANIZATION_SINCE},\"currency_since\":{CURRENCY_SINCE},\"arbitration_since\":{ARBITRATION_SINCE},\"notice_years\":{NOTICE_YEARS},\"proposal_years\":{PROPOSAL_YEARS},\"accept\":{ACCEPT_THRESHOLD},\"fees_paid\":{},\"compensation_paid\":{},\"compensation_received\":{},\"organizations_allowed\":{},",
        s.year,
        s.mode.tag(),
        own.0,
        s.fees_paid,
        s.compensation_paid,
        s.compensation_received,
        s.organizations_allowed()
    );
    let _ = write!(
        o,
        "\"indicators\":{{\"in_force\":{},\"pending\":{},\"awaiting\":{},\"drafts\":{},\"alliances\":{},\"memberships\":{},\"partners\":{},\"fees\":{},\"breaches\":{}}},\"parties\":[",
        ind.in_force,
        ind.pending,
        ind.awaiting,
        ind.drafts,
        ind.alliances,
        ind.memberships,
        ind.partners,
        ind.fees,
        ind.breaches
    );
    let parties: Vec<_> = s.parties.values().collect();
    list(&mut o, &parties, |o, p| {
        let r = s.relation(own, p.id);
        let _ = write!(o, "{{\"id\":{},\"name\":", p.id.0);
        json_str(o, &p.name);
        let _ = write!(
            o,
            ",\"own\":{},\"opinion\":{},\"trust\":{}}}",
            p.id == own,
            if p.id == own { 0 } else { r.opinion },
            if p.id == own { 100 } else { r.trust }
        );
    });
    o.push_str("],\"clause_kinds\":[");
    list(&mut o, ClauseKind::ALL, |o, k| {
        let _ = write!(
            o,
            "{{\"kind\":{},\"allowed\":{},\"since\":",
            k.tag(),
            s.clause_allowed(*k)
        );
        opt(o, k.since());
        let values = k.values();
        let _ = write!(o, ",\"min\":{},\"max\":{}}}", values.start(), values.end());
    });
    o.push_str("],\"treaties\":[");
    let mut treaties: Vec<_> = s
        .treaties
        .values()
        .filter(|t| {
            matches!(
                t.status,
                TreatyStatus::Draft | TreatyStatus::Ratifying | TreatyStatus::InForce
            )
        })
        .collect();
    let mut ended: Vec<_> = s.treaties.values().filter(|t| t.ended.is_some()).collect();
    ended.sort_by_key(|t| std::cmp::Reverse((t.ended, t.id)));
    treaties.extend(ended.into_iter().take(TREATY_VIEW_ENDED));
    list(&mut o, &treaties, |o, t| {
        let _ = write!(o, "{{\"id\":{},\"title\":", t.id.0);
        json_str(o, &t.title);
        let _ = write!(o, ",\"proposer\":{},\"parties\":[", t.proposer.0);
        ids(o, &t.parties);
        o.push_str("],\"clauses\":[");
        list(o, &t.clauses, |o, c| {
            let _ = write!(
                o,
                "{{\"kind\":{},\"value\":{},\"years\":{},\"ends\":",
                c.kind.tag(),
                c.value,
                c.years
            );
            opt(o, c.ends);
            let _ = write!(
                o,
                ",\"ended\":{},\"active\":{}}}",
                c.ended,
                t.status == TreatyStatus::InForce && !c.ended
            );
        });
        let _ = write!(
            o,
            "],\"years\":{},\"status\":{},\"created\":{},\"proposed\":",
            t.years,
            t.status.tag(),
            t.created
        );
        opt(o, t.proposed);
        o.push_str(",\"since\":");
        opt(o, t.since);
        o.push_str(",\"until\":");
        opt(o, t.until);
        o.push_str(",\"ended\":");
        opt(o, t.ended);
        o.push_str(",\"organization\":");
        opt(o, t.organization.map(|x| x.0));
        o.push_str(",\"ratifications\":[");
        let answers: Vec<_> = t.ratifications.iter().collect();
        list(o, &answers, |o, (p, r)| {
            let _ = write!(
                o,
                "{{\"party\":{},\"approved\":{},\"year\":{}}}",
                p.0, r.approved, r.year
            );
        });
        o.push_str("],\"open\":[");
        ids(o, &s.open_answers(t));
        let _ = write!(o, "],\"needed\":{},\"leaving\":[", s.still_needed(t));
        let leaving: Vec<_> = t.leaving.iter().collect();
        list(o, &leaving, |o, (p, y)| {
            let _ = write!(o, "{{\"party\":{},\"until\":{}}}", p.0, y);
        });
        // Expected answers of foreign parties to a draft.
        o.push_str("],\"forecast\":[");
        let foreign: Vec<PartyId> = if t.status == TreatyStatus::Draft {
            t.parties.iter().copied().filter(|p| *p != own).collect()
        } else {
            Vec::new()
        };
        list(o, &foreign, |o, p| {
            let _ = write!(
                o,
                "{{\"party\":{},\"standing\":{},\"willing\":{}}}",
                p.0,
                s.standing(*p, t),
                s.willing(*p, t)
            );
        });
        o.push_str("]}");
    });
    o.push_str("],\"organizations\":[");
    let orgs: Vec<_> = s.organizations.values().collect();
    list(&mut o, &orgs, |o, g| {
        let _ = write!(o, "{{\"id\":{},\"name\":", g.id.0);
        json_str(o, &g.name);
        let pending = s.treaties.values().any(|t| {
            t.organization == Some(g.id)
                && t.status == TreatyStatus::Ratifying
                && t.parties.first() == Some(&own)
        });
        let _ = write!(
            o,
            ",\"purpose\":{},\"fee\":{},\"majority\":{},\"founded\":{},\"needed\":{},\"pending\":{pending},\"members\":[",
            g.purpose.tag(),
            g.fee,
            g.majority,
            g.founded,
            g.needed()
        );
        let members: Vec<_> = g.members.iter().collect();
        list(o, &members, |o, (p, m)| {
            let _ = write!(
                o,
                "{{\"party\":{},\"joined\":{},\"paid\":{}}}",
                p.0, m.joined, m.paid
            );
        });
        o.push_str("]}");
    });
    o.push_str("],\"alliances\":[");
    let alliances: Vec<_> = s.alliances.values().collect();
    list(&mut o, &alliances, |o, a| {
        let _ = write!(o, "{{\"id\":{},\"name\":", a.id.0);
        json_str(o, &a.name);
        let _ = write!(o, ",\"treaty\":{},\"members\":[", a.treaty.0);
        ids(o, &a.members);
        let _ = write!(o, "],\"since\":{},\"ended\":", a.since);
        opt(o, a.ended);
        o.push('}');
    });
    o.push_str("],\"breaches\":[");
    let first = s.breaches.len().saturating_sub(TREATY_VIEW_BREACHES);
    list(&mut o, &s.breaches[first..], |o, b| {
        let _ = write!(
            o,
            "{{\"treaty\":{},\"party\":{},\"kind\":{},\"year\":{},\"arbitrated\":{},\"compensation\":{}}}",
            b.treaty.0,
            b.party.0,
            b.kind.tag(),
            b.year,
            b.arbitrated,
            b.compensation
        );
    });
    o.push_str("],\"log\":[");
    let first = s.log.len().saturating_sub(TREATY_VIEW_LOG);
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
pub unsafe extern "C" fn kod_treaty_view_json(
    h: *mut KodTreaty,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_treaty(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: TreatyState) -> Simulation<TreatyDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.treaty` 1, checksummed save file).
///
/// # Safety
/// As [`kod_treaty_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_save(
    h: *mut KodTreaty,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_treaty(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_treaty_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_treaty_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodTreaty,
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
        match SaveFile::load::<TreatyDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates treaty invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
