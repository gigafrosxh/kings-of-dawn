//! F-11 parties, ideologies and elections over the C ABI
//! (`kod_elections_*`, #21).
//!
//! Ids are `u32`. Value profiles are four `int8_t` (economy, society,
//! authority, nation; −100..=100). Commands report through `out_code`
//! (0 = applied, otherwise `CommandError::code()`: 2 unknown target,
//! 3 invalid argument, 4 conflict) and `kod_last_error`; without `out_code`
//! a rejection returns `SubmitRejected`. Stable tags are those of
//! `kod-elections`.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_elections::{
    Ages, Class, DistrictId, Election, ElectionsCommand, ElectionsDomain, ElectionsState,
    ElectoralLaw, ElectoralSystem, GroupDraft, IdeologyId, Mode, PartyId, Profile, Sex, Suffrage,
    seed_fixture_at,
};

use super::polity::{ids, json_str};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque handle of the elections registry.
pub struct KodElections {
    state: ElectionsState,
    poisoned: bool,
}

/// Attributes of a new voter group.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KodElectionsGroup {
    /// District id.
    pub district: u32,
    /// Class tag (0 farmers, 1 workers, 2 middle, 3 upper).
    pub class_tag: u8,
    /// Sex tag (0 men, 1 women).
    pub sex: u8,
    /// Turnout of the eligible in percent (1..=100).
    pub turnout: u8,
    /// Value profile.
    pub values: [i8; 4],
    /// Adults per age band (18–20, 21–24, 25–29, 30+).
    pub ages: [u64; 4],
}

unsafe fn with_elections(
    h: *mut KodElections,
    body: impl FnOnce(&mut KodElections) -> KodStatus,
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

fn new_handle(state: ElectionsState) -> *mut KodElections {
    Box::into_raw(Box::new(KodElections {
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
    h: *mut KodElections,
    command: ElectionsCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&ElectionsState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_elections(h, |d| {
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

fn no_id(_: &ElectionsState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(h: *mut KodElections, command: ElectionsCommand, out_code: *mut u32) -> KodStatus {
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
/// `p` null or valid for 4 values.
unsafe fn read_profile(p: *const i8) -> Result<Profile, KodStatus> {
    if p.is_null() {
        set_error("null profile");
        return Err(KodStatus::NullPointer);
    }
    let mut v = [0i8; 4];
    // SAFETY: caller guarantees 4 readable values.
    v.copy_from_slice(unsafe { std::slice::from_raw_parts(p, 4) });
    Ok(Profile(v))
}

/// Creates an empty registry starting in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodElections,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if !kod_elections::YEAR_RANGE.contains(&year) {
            return bad("year out of range");
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(ElectionsState::new(year))) }
    })
}

/// Creates a registry with the fictional example parliament in `year`
/// (165 seats, laws of the epoch, first election held in `year`).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodElections,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if !kod_elections::YEAR_RANGE.contains(&year) {
            return bad("year out of range");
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
pub unsafe extern "C" fn kod_elections_destroy(h: *mut KodElections) {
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
pub unsafe extern "C" fn kod_elections_set_mode(
    h: *mut KodElections,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(m) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::SetMode(m), out_code) }
}

/// Defines an ideology; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `profile` valid for 4 values; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_create_ideology(
    h: *mut KodElections,
    name: *const u8,
    name_len: usize,
    profile: *const i8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    let profile = try_status!(unsafe { read_profile(profile) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ElectionsCommand::CreateIdeology { name, profile },
            out_code,
            out_id,
            |s| s.next_ideology,
        )
    }
}

/// Founds a party; `out_id` receives its id.
///
/// # Safety
/// As [`kod_elections_create_ideology`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_found_party(
    h: *mut KodElections,
    name: *const u8,
    name_len: usize,
    ideology: u32,
    program: *const i8,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    let program = try_status!(unsafe { read_profile(program) });
    let c = ElectionsCommand::FoundParty {
        name,
        ideology: IdeologyId(ideology),
        program,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_party) }
}

/// Changes a party's programme.
///
/// # Safety
/// `h` live handle; `program` valid for 4 values; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_set_program(
    h: *mut KodElections,
    party: u32,
    program: *const i8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let program = try_status!(unsafe { read_profile(program) });
    let c = ElectionsCommand::SetProgram {
        party: PartyId(party),
        program,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets a party's campaign intensity (0..=100 %).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_campaign(
    h: *mut KodElections,
    party: u32,
    intensity: u8,
    out_code: *mut u32,
) -> KodStatus {
    let c = ElectionsCommand::Campaign {
        party: PartyId(party),
        intensity,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds a district; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_add_district(
    h: *mut KodElections,
    name: *const u8,
    name_len: usize,
    seats: u16,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ElectionsCommand::AddDistrict { name, seats },
            out_code,
            out_id,
            |s| s.next_district,
        )
    }
}

/// Adds a voter group; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `group` valid; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_add_group(
    h: *mut KodElections,
    group: *const KodElectionsGroup,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    if group.is_null() {
        set_error("null group");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a valid group.
    let g = unsafe { *group };
    let Some(class) = Class::from_tag(g.class_tag) else {
        return bad("class: 0 farmers, 1 workers, 2 middle, 3 upper");
    };
    let Some(sex) = Sex::from_tag(g.sex) else {
        return bad("sex: 0 men, 1 women");
    };
    let draft = GroupDraft {
        district: DistrictId(g.district),
        class,
        sex,
        values: Profile(g.values),
        ages: Ages(g.ages),
        turnout: g.turnout,
    };
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            ElectionsCommand::AddGroup(draft),
            out_code,
            out_id,
            |s| s.next_group,
        )
    }
}

/// Changes the electoral law: system (0 D'Hondt, 1 Sainte-Laguë, 2 plurality),
/// threshold in percent, minimum age (18, 21, 25, 30), women and census flags.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_set_law(
    h: *mut KodElections,
    system: u8,
    threshold: u8,
    min_age: u8,
    women: u8,
    census: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(system) = ElectoralSystem::from_tag(system) else {
        return bad("system: 0 D'Hondt, 1 Sainte-Laguë, 2 plurality");
    };
    let law = ElectoralLaw {
        system,
        threshold,
        suffrage: Suffrage {
            min_age,
            women: women != 0,
            census: census != 0,
        },
    };
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::SetLaw(law), out_code) }
}

/// Changes the legislative term (1..=10 years).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_set_term(
    h: *mut KodElections,
    years: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::SetTerm(years), out_code) }
}

/// Sets the election date (this year up to 10 years ahead).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_schedule(
    h: *mut KodElections,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::Schedule(year), out_code) }
}

/// Holds an election now with a seeded swing.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_hold(
    h: *mut KodElections,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::HoldElection { seed }, out_code) }
}

/// Proposes a coalition of `len` parties (the first leads). The command
/// succeeds when the proposal is valid; whether every partner consented and
/// the coalition was formed is in the view (`proposal.formed`).
///
/// # Safety
/// `h` live handle; `parties` valid for `len` ids; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_propose_coalition(
    h: *mut KodElections,
    parties: *const u32,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    if parties.is_null() && len > 0 {
        set_error("null parties");
        return KodStatus::NullPointer;
    }
    let list: Vec<PartyId> = if len == 0 {
        Vec::new()
    } else {
        // SAFETY: caller guarantees `len` ids.
        unsafe { std::slice::from_raw_parts(parties, len) }
            .iter()
            .map(|p| PartyId(*p))
            .collect()
    };
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::ProposeCoalition(list), out_code) }
}

/// Ends the government.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_dissolve_coalition(
    h: *mut KodElections,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::DissolveCoalition, out_code) }
}

/// Moves to a later year; an election due on the way is held once.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_sync_year(
    h: *mut KodElections,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::SyncYear(year), out_code) }
}

/// Moves one year forward; a due election is held with the seed.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_advance_year(
    h: *mut KodElections,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, ElectionsCommand::AdvanceYear { seed }, out_code) }
}

fn pairs<T: std::fmt::Display>(v: &[(PartyId, T)]) -> String {
    v.iter()
        .map(|(p, n)| format!("[{},{}]", p.0, n))
        .collect::<Vec<_>>()
        .join(",")
}

fn profile(p: &Profile) -> String {
    format!("[{},{},{},{}]", p.0[0], p.0[1], p.0[2], p.0[3])
}

fn law_json(o: &mut String, l: &ElectoralLaw) {
    let _ = write!(
        o,
        "{{\"system\":{},\"threshold\":{},\"min_age\":{},\"women\":{},\"census\":{}}}",
        l.system.tag(),
        l.threshold,
        l.suffrage.min_age,
        l.suffrage.women,
        l.suffrage.census
    );
}

fn election_json(o: &mut String, e: &Election) {
    let _ = write!(o, "{{\"id\":{},\"year\":{},\"law\":", e.id.0, e.year);
    law_json(o, &e.law);
    let _ = write!(
        o,
        ",\"total_seats\":{},\"majority\":{},\"filled\":{},\"adults\":{},\"eligible\":{},\"votes\":{},\"abstained\":{},\"seats\":[{}],\"results\":[",
        e.total_seats(),
        e.majority(),
        e.filled(),
        e.adults,
        e.eligible(),
        e.votes(),
        e.abstained(),
        pairs(&e.seats)
    );
    for (i, r) in e.results.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"district\":{},\"seats_total\":{},\"eligible\":{},\"abstained\":{},\"votes\":[{}],\"seats\":[{}]}}",
            r.district.0,
            r.seats_total,
            r.eligible,
            r.abstained,
            pairs(&r.votes),
            pairs(&r.seats)
        );
    }
    o.push_str("]}");
}

/// JSON view of the registry.
pub fn view_json(s: &ElectionsState) -> String {
    let mut o = String::with_capacity(8192);
    let (adults, eligible) = s.electorate();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"law\":",
        s.year,
        s.mode.tag()
    );
    law_json(&mut o, &s.law);
    let _ = write!(
        o,
        ",\"term\":{},\"election_date\":{},\"adults\":{},\"eligible\":{},\"seats\":{},\"ideologies\":[",
        s.term,
        s.election_date,
        adults,
        eligible,
        s.seats()
    );
    for (i, x) in s.ideologies.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", x.id.0);
        json_str(&mut o, &x.name);
        let _ = write!(o, ",\"profile\":{}}}", profile(&x.profile));
    }
    o.push_str("],\"parties\":[");
    let last = s.last();
    for (i, p) in s.parties.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", p.id.0);
        json_str(&mut o, &p.name);
        let _ = write!(
            o,
            ",\"ideology\":{},\"founded\":{},\"program\":{},\"campaign\":{},\"seats\":{},\"votes\":{}}}",
            p.ideology.0,
            p.founded,
            profile(&p.program),
            p.campaign,
            last.map_or(0, |e| e.party_seats(p.id)),
            last.map_or(0, |e| e.party_votes(p.id))
        );
    }
    o.push_str("],\"districts\":[");
    for (i, d) in s.districts.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let groups = s.groups.values().filter(|g| g.data.district == d.id);
        let (a, e) = groups.fold((0u64, 0u64), |(a, e), g| {
            (
                a + g.data.ages.total(),
                e + s.law.suffrage.eligible(&g.data),
            )
        });
        let _ = write!(o, "{{\"id\":{},\"name\":", d.id.0);
        json_str(&mut o, &d.name);
        let _ = write!(
            o,
            ",\"seats\":{},\"adults\":{},\"eligible\":{}}}",
            d.seats, a, e
        );
    }
    let _ = write!(
        o,
        "],\"groups\":{},\"elections\":{},\"last\":",
        s.groups.len(),
        s.elections.len()
    );
    match last {
        Some(e) => election_json(&mut o, e),
        None => o.push_str("null"),
    }
    let _ = write!(
        o,
        ",\"projection\":[{}],\"coalition\":",
        pairs(&s.tally(None).seats)
    );
    match (&s.coalition, s.parliament()) {
        (Some(c), Some(pl)) => {
            let _ = write!(
                o,
                "{{\"parties\":[{}],\"formed\":{},\"seats\":{}}}",
                ids(c.parties.iter().map(|p| p.0)),
                c.formed,
                pl.government
            );
        }
        _ => o.push_str("null"),
    }
    let opposition = s.parliament().map(|pl| pl.opposition).unwrap_or_default();
    let _ = write!(
        o,
        ",\"opposition\":[{}],\"proposal\":",
        ids(opposition.iter().map(|p| p.0))
    );
    match &s.proposal {
        Some(p) => {
            let _ = write!(
                o,
                "{{\"year\":{},\"parties\":[{}],\"formed\":{},\"answers\":[",
                p.year,
                ids(p.parties.iter().map(|x| x.0)),
                p.formed
            );
            for (i, a) in p.answers.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(
                    o,
                    "{{\"party\":{},\"accept\":{},\"reason\":{}}}",
                    a.party.0,
                    a.accept,
                    a.reason.tag()
                );
            }
            o.push_str("]}");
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
pub unsafe extern "C" fn kod_elections_view_json(
    h: *mut KodElections,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_elections(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Copies an opinion poll as JSON `[[party, per mille], …]` (two-call pattern).
///
/// # Safety
/// As [`kod_elections_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_poll_json(
    h: *mut KodElections,
    seed: u64,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_elections(h, |d| {
            let json = format!("[{}]", pairs(&d.state.poll(seed)));
            copy_out(json.as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: ElectionsState) -> Simulation<ElectionsDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.elections` 1, checksummed save file).
///
/// # Safety
/// As [`kod_elections_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_save(
    h: *mut KodElections,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_elections(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_elections_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_elections_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodElections,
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
        match SaveFile::load::<ElectionsDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates elections invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
