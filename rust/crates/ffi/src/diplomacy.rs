//! F-27 relations, recognition and negotiations over the C ABI
//! (`kod_diplomacy_*`, #37). Commands validate and apply directly on the
//! state; the validation result comes back through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 1 unauthorized, 2 unknown target,
//! 3 invalid argument, 4 conflict) and the message through `kod_last_error`.
//! Without `out_code` a rejected command returns `SubmitRejected`.
//!
//! Stable tags: modes 0..=1 (realism, sandbox); term kinds 0..=4 (recognize,
//! establish relations, embassy accreditation, trade agreement, drop claim);
//! sides 0..=1 (proposer, addressee). Statuses, trade interest and proposal
//! states appear as string keys in the JSON view.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_diplomacy::{
    DiplomacyCommand, DiplomacyDomain, DiplomacyEvent, DiplomacyState, DiplomaticStatus, MAX_TERMS,
    Mode, PolityRef, ProposalStatus, Side, Term, TradeInterest, TreatyBlock,
};

use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque diplomacy registry handle.
pub struct KodDiplomacy {
    state: DiplomacyState,
    events: Vec<DiplomacyEvent>,
    poisoned: bool,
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

fn flag(value: u8, what: &str) -> Result<bool, KodStatus> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(bad(what)),
    }
}

/// # Safety
/// `h` null or a live, exclusively used handle.
unsafe fn with_handle(
    h: *mut KodDiplomacy,
    body: impl FnOnce(&mut KodDiplomacy) -> KodStatus,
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
        handle.poisoned = true;
    }
    status
}

fn new_handle(state: DiplomacyState) -> *mut KodDiplomacy {
    Box::into_raw(Box::new(KodDiplomacy {
        state,
        events: Vec::new(),
        poisoned: false,
    }))
}

fn create(
    abi_version: u32,
    out: *mut *mut KodDiplomacy,
    state: impl FnOnce() -> Result<DiplomacyState, String>,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        match state() {
            // SAFETY: checked non-null; caller guarantees validity.
            Ok(state) => unsafe { write_out(out, new_handle(state)) },
            Err(error) => {
                set_error(error);
                KodStatus::InvalidArgument
            }
        }
    })
}

/// Runs one command; writes the new proposal ID to `out_id` (if non-null)
/// when the command submitted a proposal.
///
/// # Safety
/// `h` live handle; `out_code` and `out_id` null or valid.
unsafe fn run(
    h: *mut KodDiplomacy,
    out_code: *mut u32,
    out_id: *mut u32,
    command: impl FnOnce() -> Result<DiplomacyCommand, KodStatus>,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let command = try_status!(command());
            let (code, id) = match handle.state.execute(&command) {
                Ok(events) => {
                    let id = events.iter().find_map(|e| match e {
                        DiplomacyEvent::Proposed { proposal } => Some(*proposal),
                        _ => None,
                    });
                    handle.events = events;
                    (0, id)
                }
                Err(error) => {
                    // The events of the latest successful command stay.
                    set_error(error.to_string());
                    (error.code(), None)
                }
            };
            if let Some(id) = id
                && !out_id.is_null()
            {
                let status = write_out(out_id, id);
                if status != KodStatus::Ok {
                    return status;
                }
            }
            if out_code.is_null() {
                // Without `out_code` a rejection must not look like success (#317).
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

/// Creates an empty registry with mode (0 realism, 1 sandbox) and first period.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_create(
    abi_version: u32,
    mode: u8,
    year: i32,
    month: u8,
    out: *mut *mut KodDiplomacy,
) -> KodStatus {
    create(abi_version, out, || {
        let mode = match mode {
            0 => Mode::Realism,
            1 => Mode::Sandbox,
            _ => return Err("unknown mode".into()),
        };
        DiplomacyState::new(mode, (year, month)).map_err(|e| e.to_string())
    })
}

/// Creates a registry with the deterministic `kod-diplomacy` seed fixture
/// (realism, January 1936, polities 1–3).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_create_fixture(
    abi_version: u32,
    out: *mut *mut KodDiplomacy,
) -> KodStatus {
    create(abi_version, out, || Ok(kod_diplomacy::seed_fixture()))
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_destroy(h: *mut KodDiplomacy) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Grants (1) or withdraws (0) the recognition of `target` by `by`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_set_recognition(
    h: *mut KodDiplomacy,
    by: u32,
    target: u32,
    recognized: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::SetRecognition {
                by,
                target,
                recognized: flag(recognized, "recognized must be 0 or 1")?,
            })
        })
    }
}

/// Severs diplomatic relations between `by` and `partner`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_sever_relations(
    h: *mut KodDiplomacy,
    by: u32,
    partner: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::SeverRelations { by, partner })
        })
    }
}

/// Opens the embassy of `by` in `host` with an envoy (F-08 person, 0 = none).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_open_embassy(
    h: *mut KodDiplomacy,
    by: u32,
    host: u32,
    envoy: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::OpenEmbassy { by, host, envoy })
        })
    }
}

/// Closes the embassy of `sender` in `host`; `by` is the sender (closing) or
/// the host (expulsion).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_close_embassy(
    h: *mut KodDiplomacy,
    by: u32,
    sender: u32,
    host: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::CloseEmbassy { by, sender, host })
        })
    }
}

/// Raises a border dispute of `by` against `against` over an F-04 region.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_raise_dispute(
    h: *mut KodDiplomacy,
    by: u32,
    against: u32,
    region: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::RaiseDispute {
                by,
                against,
                region,
            })
        })
    }
}

/// Submits a proposal of `by` to `to` with `count` terms (1..=8): parallel
/// arrays of term kinds (0..=4), sides (0..=1, ignored by kinds 1 and 3) and
/// regions (only for kind 4). `counters` names the open proposal of `to` this
/// counters (0 = a first offer). The new ID goes to `out_id`.
///
/// # Safety
/// `h` live handle; `kinds`, `sides`, `regions` valid for `count` elements;
/// `out_id`, `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_propose(
    h: *mut KodDiplomacy,
    by: u32,
    to: u32,
    kinds: *const u8,
    sides: *const u8,
    regions: *const u32,
    count: usize,
    counters: u32,
    out_id: *mut u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, out_id, || {
            if count == 0 || count > MAX_TERMS {
                return Err(bad("a proposal needs 1 to 8 terms"));
            }
            if kinds.is_null() || sides.is_null() || regions.is_null() {
                set_error("null term array");
                return Err(KodStatus::NullPointer);
            }
            // SAFETY (outer block): caller guarantees `count` readable
            // elements each.
            let (kinds, sides, regions) = (
                std::slice::from_raw_parts(kinds, count),
                std::slice::from_raw_parts(sides, count),
                std::slice::from_raw_parts(regions, count),
            );
            let mut terms = Vec::with_capacity(count);
            for i in 0..count {
                // Kinds 1 (relations) and 3 (trade) ignore `side` (#267).
                let side = match (kinds[i], sides[i]) {
                    (1 | 3, _) | (_, 0) => Side::Proposer,
                    (_, 1) => Side::Addressee,
                    _ => return Err(bad("side must be 0 or 1")),
                };
                terms.push(match kinds[i] {
                    0 => Term::Recognize { side },
                    1 => Term::EstablishRelations,
                    2 => Term::Embassy { side },
                    3 => Term::TradeAgreement,
                    4 => Term::DropClaim {
                        side,
                        region: regions[i],
                    },
                    _ => return Err(bad("term kind must be 0..=4")),
                });
            }
            Ok(DiplomacyCommand::Propose {
                by,
                to,
                terms,
                counters: (counters != 0).then_some(counters),
            })
        })
    }
}

/// Accepts (1) or rejects (0) a proposal; only its addressee may answer.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_respond(
    h: *mut KodDiplomacy,
    by: u32,
    proposal: u32,
    accept: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::Respond {
                by,
                proposal,
                accept: flag(accept, "accept must be 0 or 1")?,
            })
        })
    }
}

/// Withdraws an open proposal; only its proposer may.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_withdraw(
    h: *mut KodDiplomacy,
    by: u32,
    proposal: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(DiplomacyCommand::Withdraw { by, proposal })
        })
    }
}

/// Closes the open month: opinion drift, tension decay, trust and expiry.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_advance_month(
    h: *mut KodDiplomacy,
    year: i32,
    month: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            if !(1..=12).contains(&month) {
                return Err(bad("month must be 1-12"));
            }
            Ok(DiplomacyCommand::AdvanceMonth {
                period: (year, month),
            })
        })
    }
}

fn status_key(s: DiplomaticStatus) -> &'static str {
    match s {
        DiplomaticStatus::NoRelations => "no_relations",
        DiplomaticStatus::Hostile => "hostile",
        DiplomaticStatus::Crisis => "crisis",
        DiplomaticStatus::Tense => "tense",
        DiplomaticStatus::Neutral => "neutral",
        DiplomaticStatus::Cordial => "cordial",
        DiplomaticStatus::Friendly => "friendly",
    }
}

fn interest_key(i: TradeInterest) -> &'static str {
    match i {
        TradeInterest::None => "none",
        TradeInterest::Low => "low",
        TradeInterest::Medium => "medium",
        TradeInterest::High => "high",
    }
}

fn block_key(b: Result<(), TreatyBlock>) -> &'static str {
    match b {
        Ok(()) => "",
        Err(TreatyBlock::NoRelations) => "no_relations",
        Err(TreatyBlock::NotRecognized) => "not_recognized",
        Err(TreatyBlock::Crisis) => "crisis",
        Err(TreatyBlock::Hostile) => "hostile",
    }
}

fn proposal_key(s: ProposalStatus) -> &'static str {
    match s {
        ProposalStatus::Open => "open",
        ProposalStatus::Accepted => "accepted",
        ProposalStatus::Rejected => "rejected",
        ProposalStatus::Withdrawn => "withdrawn",
        ProposalStatus::Countered => "countered",
        ProposalStatus::Expired => "expired",
    }
}

fn side_key(s: Side) -> &'static str {
    match s {
        Side::Proposer => "proposer",
        Side::Addressee => "addressee",
    }
}

fn term_json(o: &mut String, t: &Term) {
    let _ = match t {
        Term::Recognize { side } => {
            write!(o, r#"{{"kind":"recognize","side":"{}"}}"#, side_key(*side))
        }
        Term::EstablishRelations => write!(o, r#"{{"kind":"relations"}}"#),
        Term::Embassy { side } => {
            write!(o, r#"{{"kind":"embassy","side":"{}"}}"#, side_key(*side))
        }
        Term::TradeAgreement => write!(o, r#"{{"kind":"trade"}}"#),
        Term::DropClaim { side, region } => write!(
            o,
            r#"{{"kind":"drop_claim","side":"{}","region":{region}}}"#,
            side_key(*side)
        ),
    };
}

fn event_json(o: &mut String, e: &DiplomacyEvent) {
    let _ = match e {
        DiplomacyEvent::RecognitionChanged {
            by,
            target,
            recognized,
        } => write!(
            o,
            r#"{{"type":"recognition_changed","by":{by},"target":{target},"recognized":{recognized}}}"#
        ),
        DiplomacyEvent::RelationsChanged { a, b, established } => write!(
            o,
            r#"{{"type":"relations_changed","a":{a},"b":{b},"established":{established}}}"#
        ),
        DiplomacyEvent::EmbassyChanged { sender, host, open } => write!(
            o,
            r#"{{"type":"embassy_changed","sender":{sender},"host":{host},"open":{open}}}"#
        ),
        DiplomacyEvent::OpinionChanged { a, b, opinion } => write!(
            o,
            r#"{{"type":"opinion_changed","a":{a},"b":{b},"opinion":{opinion}}}"#
        ),
        DiplomacyEvent::DisputeChanged { a, b, tension } => write!(
            o,
            r#"{{"type":"dispute_changed","a":{a},"b":{b},"tension":{tension}}}"#
        ),
        DiplomacyEvent::TradeAgreementChanged { a, b, active } => write!(
            o,
            r#"{{"type":"trade_agreement_changed","a":{a},"b":{b},"active":{active}}}"#
        ),
        DiplomacyEvent::Proposed { proposal } => {
            write!(o, r#"{{"type":"proposed","proposal":{proposal}}}"#)
        }
        DiplomacyEvent::ProposalClosed { proposal, status } => write!(
            o,
            r#"{{"type":"proposal_closed","proposal":{proposal},"status":"{}"}}"#,
            proposal_key(*status)
        ),
        DiplomacyEvent::MonthClosed { period } => write!(
            o,
            r#"{{"type":"month_closed","period":[{},{}]}}"#,
            period.0, period.1
        ),
        DiplomacyEvent::MonthSkipped { period } => write!(
            o,
            r#"{{"type":"month_skipped","period":[{},{}]}}"#,
            period.0, period.1
        ),
    };
}

/// Every polity `polity` has any diplomatic record with, ascending.
fn partners(s: &DiplomacyState, polity: PolityRef) -> BTreeSet<PolityRef> {
    let mut out = BTreeSet::new();
    let mut add = |a: PolityRef, b: PolityRef| {
        if a == polity {
            out.insert(b);
        } else if b == polity {
            out.insert(a);
        }
    };
    s.relations().keys().for_each(|&(a, b)| add(a, b));
    s.recognitions().iter().for_each(|&(a, b)| add(a, b));
    s.accreditations().iter().for_each(|&(a, b)| add(a, b));
    s.embassies().keys().for_each(|&(a, b)| add(a, b));
    s.disputes().keys().for_each(|&(a, b)| add(a, b));
    s.proposals().values().for_each(|p| add(p.from, p.to));
    out
}

fn dispute_json(o: &mut String, s: &DiplomacyState, claimant: PolityRef, against: PolityRef) {
    match s.disputes().get(&(claimant, against)) {
        None => o.push_str("null"),
        Some(d) => {
            let regions: Vec<String> = d.regions.iter().map(u32::to_string).collect();
            let _ = write!(
                o,
                r#"{{"regions":[{}],"tension":{}}}"#,
                regions.join(","),
                d.tension
            );
        }
    }
}

fn embassy_json(o: &mut String, s: &DiplomacyState, sender: PolityRef, host: PolityRef) {
    match s.embassies().get(&(sender, host)) {
        None => o.push_str("null"),
        Some(e) => {
            let _ = write!(
                o,
                r#"{{"envoy":{},"since":[{},{}]}}"#,
                e.envoy, e.since.0, e.since.1
            );
        }
    }
}

fn view_json(handle: &KodDiplomacy, polity: PolityRef) -> String {
    let s = &handle.state;
    let mut o = String::new();
    let _ = write!(
        o,
        r#"{{"mode":"{}","period":[{},{}],"embassies_available":{},"embassy_year":{},"polity":{polity},"partners":["#,
        if s.mode() == Mode::Realism {
            "realism"
        } else {
            "sandbox"
        },
        s.period().0,
        s.period().1,
        s.embassies_available(),
        kod_diplomacy::EMBASSY_YEAR
    );
    for (i, p) in partners(s, polity).into_iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let v = s.pair(polity, p);
        let _ = write!(
            o,
            r#"{{"partner":{p},"opinion":{},"trust":{},"relations":{},"trade_agreement":{},"status":"{}","trade_factor":{},"trade_interest":"{}","treaty_block":"{}","recognizes":{},"recognized_by":{},"accredited_out":{},"accredited_in":{},"tension":{},"embassy_out":"#,
            v.relation.opinion,
            v.relation.trust,
            v.relation.relations,
            v.relation.trade_agreement,
            status_key(v.status),
            v.trade_factor,
            interest_key(TradeInterest::of(v.trade_factor)),
            block_key(v.treaty),
            s.recognizes(polity, p),
            s.recognizes(p, polity),
            s.accreditations().contains(&(polity, p)),
            s.accreditations().contains(&(p, polity)),
            s.tension(polity, p)
        );
        embassy_json(&mut o, s, polity, p);
        o.push_str(r#","embassy_in":"#);
        embassy_json(&mut o, s, p, polity);
        o.push_str(r#","claim_out":"#);
        dispute_json(&mut o, s, polity, p);
        o.push_str(r#","claim_in":"#);
        dispute_json(&mut o, s, p, polity);
        o.push('}');
    }
    o.push_str(r#"],"proposals":["#);
    let mut first = true;
    for (id, p) in s.proposals() {
        if p.from != polity && p.to != polity {
            continue;
        }
        if !first {
            o.push(',');
        }
        first = false;
        let _ = write!(
            o,
            r#"{{"id":{id},"from":{},"to":{},"negotiation":{},"counters":{},"created":[{},{}],"status":"{}","demand":{},"terms":["#,
            p.from,
            p.to,
            p.negotiation,
            p.counters.unwrap_or(0),
            p.created.0,
            p.created.1,
            proposal_key(p.status),
            p.is_demand()
        );
        for (i, t) in p.terms.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            term_json(&mut o, t);
        }
        o.push_str("]}");
    }
    o.push_str(r#"],"events":["#);
    for (i, e) in handle.events.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        event_json(&mut o, e);
    }
    o.push_str("]}");
    o
}

/// Copies the read-only JSON view for `polity` (two-call pattern): mode, open
/// period, embassy availability, every partner with relation, status, trade
/// factor and interest, treaty block, recognition both ways, accreditations,
/// embassies and claims both ways, the proposals `polity` sends or receives
/// with their terms and whether they are demands (#260), and the events of the latest successful command.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_view_json(
    h: *mut KodDiplomacy,
    polity: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            copy_out(view_json(handle, polity).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.diplomacy`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_save(
    h: *mut KodDiplomacy,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let (year, month) = handle.state.period();
            let date = SimDate::new(year, month, 1).expect("validated diplomacy period");
            let sim = Simulation::<DiplomacyDomain>::new(0, date, handle.state.clone());
            copy_out(&SaveFile::write(&sim), buf, cap, out_len)
        })
    }
}

/// Restores a validated registry from a `kod.diplomacy` save with no pending
/// commands. Events start empty.
///
/// # Safety
/// `data` valid for `len` bytes; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_diplomacy_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodDiplomacy,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if data.is_null() || out.is_null() {
            set_error("null pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: caller guarantees `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        match SaveFile::load::<DiplomacyDomain>(bytes) {
            Ok(sim) if sim.queued() == 0 => {
                // SAFETY: checked non-null; caller guarantees validity.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save contains pending diplomacy commands");
                KodStatus::InvalidSave
            }
            Err(error) => {
                set_error(error.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
