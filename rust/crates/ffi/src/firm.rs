//! F-17 firms, production and supply chains over the C ABI (`kod_firm_*`,
//! #27). Every command runs as one simulation tick; the validation result
//! comes back through `out_code` (0 = applied, otherwise
//! `CommandError::code()`: 1 unauthorized, 2 unknown target, 3 invalid
//! argument, 4 conflict). `kod_firm_view_json` is the read-only snapshot for
//! the firms panel.
//!
//! Stable tags: party kinds 0..=4 (polity, person, workers, market, bank;
//! workers and market use id 0); firm kinds 0..=3 (state, private,
//! cooperative, mixed); status 0..=1 (active, insolvent); limits 0..=4
//! (capacity, labour, inputs, funds, epoch); booking kinds 0..=11 (capital,
//! purchase, sale, wages, interest, loan, repayment, investment, liquidation,
//! settlement, write-off, payout); availability 0..=3 (available, epoch,
//! funds, insolvent); modes 0..=1 (realism, sandbox).
//!
//! Links:
//! - F-21/F-19 `kod_firm_sync_settlement`: every settlement of a polity
//!   offers [`LABOUR_FORCE_BP`] of its inhabitants as labour and its
//!   completed industry capacity as jobs.
//! - F-16 `kod_firm_sync_market`: the prices are the commodity prices of the
//!   polity's markets (weighted by stock).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_firm::{
    FirmCommand, FirmDomain, FirmId, FirmState, MISSING_SETTLEMENT_POLITY, Mode, Party, PartyKind,
    Period, Recipe, kind_of,
};

use super::market::{self, KodMarket};
use super::polity::json_str;
use super::settlement::{self, KodSettlement};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Share of the inhabitants of a settlement who work, basis points (game rule).
pub const LABOUR_FORCE_BP: u64 = 4_000;

/// Opaque firm registry handle.
pub struct KodFirm {
    sim: Simulation<FirmDomain>,
    sequence: u64,
    // Runtime F-21 link, refreshed by the caller after loading a firm save.
    synced_settlements: Option<BTreeSet<u32>>,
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
/// `p` valid for `n` elements (or `n` 0).
unsafe fn read_slice<'a, T>(p: *const T, n: usize) -> Result<&'a [T], KodStatus> {
    if n == 0 {
        return Ok(&[]);
    }
    if p.is_null() {
        set_error("null array");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `n` readable elements.
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}

fn party(kind: u8, id: u32) -> Result<Party, KodStatus> {
    let kind = PartyKind::from_tag(kind).ok_or_else(|| bad("unknown party kind"))?;
    Ok(Party { kind, id })
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(h: *mut KodFirm, body: impl FnOnce(&mut KodFirm) -> KodStatus) -> KodStatus {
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

fn new_handle(sim: Simulation<FirmDomain>) -> *mut KodFirm {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodFirm {
        sim,
        sequence,
        synced_settlements: None,
        poisoned: false,
    }))
}

/// Applies one command in one tick; returns the validation code (0 applied).
fn submit(c: &mut KodFirm, command: FirmCommand) -> Result<u32, KodStatus> {
    let site = match &command {
        FirmCommand::BuildFacility { settlement, .. } => Some(*settlement),
        FirmCommand::Invest { facility, .. } => c
            .sim
            .state()
            .facilities
            .get(facility)
            .map(|facility| facility.settlement),
        _ => None,
    };
    if let Some(site) = site
        && c.synced_settlements
            .as_ref()
            .is_some_and(|ids| !ids.contains(&site))
    {
        let error = kod_core::CommandError::Conflict("settlement no longer exists".into());
        set_error(error.to_string());
        return Ok(error.code());
    }
    c.sequence += 1;
    let env = CommandEnvelope {
        actor: ActorId::new(1),
        sequence: c.sequence,
        execute_at: c.sim.next_tick(),
        command,
    };
    if let Err(e) = c.sim.submit(env) {
        set_error(e.to_string());
        return Err(KodStatus::SubmitRejected);
    }
    let report = c.sim.step();
    Ok(match crate::own_outcome(&report.commands, c.sequence) {
        CommandOutcome::Applied => 0,
        CommandOutcome::Rejected(e) => {
            set_error(e.to_string());
            e.code()
        }
    })
}

fn finish(out_code: *mut u32, code: u32) -> KodStatus {
    if out_code.is_null() {
        KodStatus::Ok
    } else {
        // SAFETY: caller contract of the exported function.
        unsafe { write_out(out_code, code) }
    }
}

/// Runs commands that were all validated against the current state; reports
/// the first rejection (0 if all applied).
fn submit_all(c: &mut KodFirm, commands: Vec<FirmCommand>) -> Result<u32, KodStatus> {
    let mut first = 0;
    for command in commands {
        let code = submit(c, command)?;
        if first == 0 {
            first = code;
        }
    }
    Ok(first)
}

/// Runs one command.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(h: *mut KodFirm, command: FirmCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let code = try_status!(submit(c, command));
            finish(out_code, code)
        })
    }
}

fn create(
    abi_version: u32,
    out: *mut *mut KodFirm,
    state: impl FnOnce() -> FirmState,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        let sim = Simulation::new(0, SimDate::new_year(2026).expect("valid"), state());
        // SAFETY: checked non-null.
        unsafe { write_out(out, new_handle(sim)) }
    })
}

/// Creates an empty firm registry (first period January 1936).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_create(abi_version: u32, out: *mut *mut KodFirm) -> KodStatus {
    create(abi_version, out, FirmState::new)
}

/// Creates a registry with the seed fixture of `kod-firm` (game test data:
/// four recipes, four firms, three months of production).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_create_fixture(
    abi_version: u32,
    out: *mut *mut KodFirm,
) -> KodStatus {
    create(abi_version, out, kod_firm::seed_fixture)
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_destroy(h: *mut KodFirm) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Sets the first period (only while no firm exists).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_set_start(
    h: *mut KodFirm,
    year: i32,
    month: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::SetStart((year, month)), out_code) }
}

/// Adds a recipe: `input_count` pairs of `input_commodities`/`input_units`
/// and `output_count` pairs of `output_commodities`/`output_units` per batch.
///
/// # Safety
/// `h` live handle; strings and arrays valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_add_recipe(
    h: *mut KodFirm,
    id: u32,
    name: *const u8,
    name_len: usize,
    input_commodities: *const u32,
    input_units: *const u64,
    input_count: usize,
    output_commodities: *const u32,
    output_units: *const u64,
    output_count: usize,
    workers: u64,
    batches_per_machine: u64,
    machine_cost: i64,
    from_year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let name = try_status!(read_str(name, name_len));
            let ic = try_status!(read_slice(input_commodities, input_count));
            let iu = try_status!(read_slice(input_units, input_count));
            let oc = try_status!(read_slice(output_commodities, output_count));
            let ou = try_status!(read_slice(output_units, output_count));
            let code = try_status!(submit(
                c,
                FirmCommand::AddRecipe(Recipe {
                    id,
                    name,
                    inputs: ic.iter().copied().zip(iu.iter().copied()).collect(),
                    outputs: oc.iter().copied().zip(ou.iter().copied()).collect(),
                    workers,
                    batches_per_machine,
                    machine_cost,
                    from_year,
                })
            ));
            finish(out_code, code)
        })
    }
}

/// Founds a firm with `owner_count` owners (`owner_kinds` party tags,
/// `owner_ids`, `capitals` paid in); shares follow the capital.
///
/// # Safety
/// `h` live handle; strings and arrays valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_found(
    h: *mut KodFirm,
    id: u32,
    name: *const u8,
    name_len: usize,
    polity: u32,
    owner_kinds: *const u8,
    owner_ids: *const u32,
    capitals: *const i64,
    owner_count: usize,
    wage: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let name = try_status!(read_str(name, name_len));
            let kinds = try_status!(read_slice(owner_kinds, owner_count));
            let ids = try_status!(read_slice(owner_ids, owner_count));
            let capitals = try_status!(read_slice(capitals, owner_count));
            let mut owners = Vec::with_capacity(owner_count);
            for ((k, i), m) in kinds.iter().zip(ids).zip(capitals) {
                owners.push((try_status!(party(*k, *i)), *m));
            }
            let code = try_status!(submit(
                c,
                FirmCommand::Found {
                    id,
                    name,
                    polity,
                    owners,
                    wage,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Sets labour and industry jobs of a settlement.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_set_site(
    h: *mut KodFirm,
    settlement: u32,
    labour: u64,
    jobs: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            FirmCommand::SetSite {
                settlement,
                labour,
                jobs,
            },
            out_code,
        )
    }
}

/// Sets the price of a commodity in the markets of `polity` (0 removes it).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_set_price(
    h: *mut KodFirm,
    polity: u32,
    commodity: u32,
    price: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            FirmCommand::SetPrice {
                polity,
                commodity,
                price,
            },
            out_code,
        )
    }
}

/// Builds a facility ("Fabrik bauen"); `out_facility` (null allowed)
/// receives its id, 0 if rejected.
///
/// # Safety
/// `h` live handle; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_build_facility(
    h: *mut KodFirm,
    firm: u32,
    settlement: u32,
    recipe: u32,
    machines: u32,
    out_code: *mut u32,
    out_facility: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let id = c.sim.state().next_facility;
            let code = try_status!(submit(
                c,
                FirmCommand::BuildFacility {
                    firm,
                    settlement,
                    recipe,
                    machines,
                }
            ));
            // The code first: the id wins if both outputs share an address.
            let status = finish(out_code, code);
            if !out_facility.is_null() {
                write_out(out_facility, if code == 0 { id } else { 0 });
            }
            status
        })
    }
}

/// Buys more machines for a facility.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_invest(
    h: *mut KodFirm,
    facility: u32,
    machines: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::Invest { facility, machines }, out_code) }
}

/// Closes a facility (machines sold at half their cost).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_close_facility(
    h: *mut KodFirm,
    facility: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::CloseFacility(facility), out_code) }
}

/// Sets the workers a facility wants.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_hire(
    h: *mut KodFirm,
    facility: u32,
    workers: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::Hire { facility, workers }, out_code) }
}

/// Sets the wage per worker and month.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_set_wage(
    h: *mut KodFirm,
    firm: u32,
    wage: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::SetWage { firm, wage }, out_code) }
}

/// Takes up a loan from a polity, person or bank.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_borrow(
    h: *mut KodFirm,
    firm: u32,
    creditor_kind: u8,
    creditor_id: u32,
    amount: i64,
    rate_bp: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let creditor = try_status!(party(creditor_kind, creditor_id));
            let code = try_status!(submit(
                c,
                FirmCommand::Borrow {
                    firm,
                    creditor,
                    amount,
                    rate_bp,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Repays part or all of a loan.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_repay(
    h: *mut KodFirm,
    loan: u32,
    amount: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::Repay { loan, amount }, out_code) }
}

/// Sells `share_bp` of a firm from one party to another for `price`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_transfer_shares(
    h: *mut KodFirm,
    firm: u32,
    from_kind: u8,
    from_id: u32,
    to_kind: u8,
    to_id: u32,
    share_bp: u16,
    price: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let from = try_status!(party(from_kind, from_id));
            let to = try_status!(party(to_kind, to_id));
            let code = try_status!(submit(
                c,
                FirmCommand::TransferShares {
                    firm,
                    from,
                    to,
                    share_bp,
                    price,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Sells all state shares to a person or the workers for `price`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_privatise(
    h: *mut KodFirm,
    firm: u32,
    buyer_kind: u8,
    buyer_id: u32,
    price: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let buyer = try_status!(party(buyer_kind, buyer_id));
            let code = try_status!(submit(c, FirmCommand::Privatise { firm, buyer, price }));
            finish(out_code, code)
        })
    }
}

/// Takes all shares of persons and workers into state ownership of `polity`
/// for `price` (compensation, split by share).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_nationalise(
    h: *mut KodFirm,
    firm: u32,
    polity: u32,
    price: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            FirmCommand::Nationalise {
                firm,
                polity,
                price,
            },
            out_code,
        )
    }
}

/// Declares insolvency and winds the firm up.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_liquidate(
    h: *mut KodFirm,
    firm: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::Liquidate(firm), out_code) }
}

/// Produces, trades and pays for one month and starts the next.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_advance_month(h: *mut KodFirm, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, FirmCommand::AdvanceMonth, out_code) }
}

/// Switches realism (0) and sandbox (1) with a reason.
///
/// # Safety
/// `h` live handle; `reason` valid for `reason_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_set_mode(
    h: *mut KodFirm,
    mode: u8,
    reason: *const u8,
    reason_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let reason = try_status!(read_str(reason, reason_len));
            let Some(mode) = Mode::from_tag(mode) else {
                return bad("unknown mode");
            };
            let code = try_status!(submit(c, FirmCommand::SetMode { mode, reason }));
            finish(out_code, code)
        })
    }
}

/// Labour force of a settlement: [`LABOUR_FORCE_BP`] of its inhabitants.
fn labour_of(population: u64) -> u64 {
    ((u128::from(population) * u128::from(LABOUR_FORCE_BP) / 10_000) as u64)
        .min(kod_firm::MAX_PEOPLE)
}

/// Industry jobs of a settlement: its completed industry capacity.
fn industry_jobs(s: &kod_settlement::SettlementState, id: u32) -> u64 {
    s.capacity(id)[kod_settlement::Category::Industry as usize].min(kod_firm::MAX_PEOPLE)
}

/// F-21/F-19: every settlement of `polity` offers [`LABOUR_FORCE_BP`] of its
/// inhabitants as labour and its completed industry capacity as jobs; sites the
/// polity used outside its settlements go to their current owner (#194).
/// All known sites without a matching settlement are marked unavailable.
/// After a successful sync, construction requires a settlement from that
/// snapshot. Loaders should sync again to restore the runtime link.
/// `out_count` receives the number of sites set; `out_code` the first
/// rejection.
///
/// # Safety
/// `h`, `settlements` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_sync_settlement(
    h: *mut KodFirm,
    settlements: *mut KodSettlement,
    polity: u32,
    out_code: *mut u32,
    out_count: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let state = c.sim.state();
            let snapshot = settlement::read_state(settlements, |s| {
                let site_of = |x: &kod_settlement::Settlement| FirmCommand::SetSiteOf {
                    settlement: x.id,
                    polity: x.polity,
                    labour: labour_of(x.population),
                    jobs: industry_jobs(s, x.id),
                };
                let mut commands: Vec<_> = s
                    .settlements
                    .values()
                    .filter(|x| x.polity == polity)
                    .map(site_of)
                    .collect();
                let count = commands.len() as u32;

                // Follow transferred sites and mark missing settlements,
                // including unassigned sites from schema 1 saves.
                let gone: BTreeSet<_> = state
                    .facilities
                    .values()
                    .filter(|x| {
                        !s.settlements.contains_key(&x.settlement)
                            || state.firms.get(&x.firm).is_some_and(|f| f.polity == polity)
                    })
                    .map(|x| x.settlement)
                    .chain(
                        state
                            .sites
                            .iter()
                            .filter(|(id, x)| x.polity == polity || !s.settlements.contains_key(id))
                            .map(|(id, _)| *id),
                    )
                    .filter(|id| s.settlements.get(id).is_none_or(|x| x.polity != polity))
                    .collect();
                commands.extend(gone.iter().map(|id| match s.settlements.get(id) {
                    Some(x) => site_of(x),
                    None => FirmCommand::SetSiteOf {
                        settlement: *id,
                        polity: MISSING_SETTLEMENT_POLITY,
                        labour: 0,
                        jobs: 0,
                    },
                }));

                // Assign legacy open sites (#208) and restored sites to their actual owner.
                commands.extend(
                    s.settlements
                        .values()
                        .filter(|x| {
                            x.polity != polity
                                && x.polity != 0
                                && !gone.contains(&x.id)
                                && state.sites.get(&x.id).is_some_and(|site| {
                                    matches!(site.polity, 0 | MISSING_SETTLEMENT_POLITY)
                                })
                        })
                        .map(site_of),
                );
                (count, commands, s.settlements.keys().copied().collect())
            });
            let (count, commands, settlement_ids) = try_status!(snapshot);
            let code = try_status!(submit_all(c, commands));
            if code == 0 {
                c.synced_settlements = Some(settlement_ids);
            }
            let status = finish(out_code, code);
            if !out_count.is_null() {
                write_out(out_count, if code == 0 { count } else { 0 });
            }
            status
        })
    }
}

/// F-16: takes over the commodity prices of the polity's markets (weighted by
/// stock, limited to `MAX_PRICE`); commodities without price there lose it.
///
/// # Safety
/// `h`, `market` live handles; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_sync_market(
    h: *mut KodFirm,
    market: *mut KodMarket,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let prices = try_status!(market::read_state(market, |m| {
                m.summarise(&m.markets_of(polity))
                    .into_iter()
                    .map(|s| (s.commodity, s.price.clamp(0, kod_firm::MAX_PRICE)))
                    .collect::<Vec<_>>()
            }));
            // Commodities no longer priced in the polity's markets lose their price.
            let stale: Vec<u32> = c
                .sim
                .state()
                .prices
                .keys()
                .filter(|(p, x)| *p == polity && !prices.iter().any(|(y, _)| y == x))
                .map(|(_, x)| *x)
                .collect();
            let commands = prices
                .into_iter()
                .chain(stale.into_iter().map(|x| (x, 0)))
                .map(|(commodity, price)| FirmCommand::SetPrice {
                    polity,
                    commodity,
                    price,
                })
                .collect();
            let code = try_status!(submit_all(c, commands));
            finish(out_code, code)
        })
    }
}

fn period_json(p: Period) -> String {
    format!("[{},{}]", p.0, p.1)
}

fn party_json(p: Party) -> String {
    format!("{{\"kind\":{},\"id\":{}}}", p.kind as u8, p.id)
}

fn goods_json(goods: &[(u32, u64)]) -> String {
    let v: Vec<String> = goods
        .iter()
        .map(|(c, n)| format!("{{\"commodity\":{c},\"units\":{n}}}"))
        .collect();
    format!("[{}]", v.join(","))
}

/// JSON snapshot for the panel: period, mode, recipes, prices, sites, the polity's
/// firms (summary), the selected firm (`firm` 0: first of the polity) with
/// owners, facilities, workforce, stock, loans, balance sheet, income
/// statement, build palette, ownership history and recent bookings, and the
/// invariant error count.
pub fn view_json(state: &FirmState, polity: u32, firm: FirmId) -> String {
    let members: Vec<FirmId> = state
        .firms
        .values()
        .filter(|f| f.polity == polity)
        .map(|f| f.id)
        .collect();
    let selected = if firm == 0 {
        members.first().copied().unwrap_or(0)
    } else {
        firm
    };
    let mut o = format!(
        "{{\"period\":{},\"mode\":{},\"polity\":{polity},\"firm\":{selected},\"recipes\":[",
        period_json(state.period),
        state.mode as u8
    );
    for (i, r) in state.recipes.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id);
        json_str(&mut o, &r.name);
        let _ = write!(
            o,
            ",\"inputs\":{},\"outputs\":{},\"workers\":{},\"batches_per_machine\":{},\"machine_cost\":{},\"from_year\":{}}}",
            goods_json(&r.inputs),
            goods_json(&r.outputs),
            r.workers,
            r.batches_per_machine,
            r.machine_cost,
            r.from_year
        );
    }
    let prices: Vec<String> = state
        .prices
        .iter()
        .filter(|((p, _), _)| *p == polity)
        .map(|((_, c), p)| format!("{{\"commodity\":{c},\"price\":{p}}}"))
        .collect();
    // Sites the polity's firms may use (its own and unassigned ones, #194).
    let sites: Vec<String> = state
        .sites
        .iter()
        .filter(|(_, x)| x.open_to(polity))
        .map(|(id, x)| {
            format!(
                "{{\"settlement\":{id},\"labour\":{},\"jobs\":{},\"workforce\":{}}}",
                x.labour,
                x.jobs,
                x.workforce()
            )
        })
        .collect();
    let _ = write!(
        o,
        "],\"prices\":[{}],\"sites\":[{}],\"firms\":[",
        prices.join(","),
        sites.join(",")
    );
    for (i, id) in members.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let f = &state.firms[id];
        let b = state.balance(*id);
        let st = state.statements.get(id).copied().unwrap_or_default();
        let _ = write!(o, "{{\"id\":{id},\"name\":");
        json_str(&mut o, &f.name);
        let _ = write!(
            o,
            ",\"kind\":{},\"status\":{},\"cash\":{},\"equity\":{},\"profit\":{},\"facilities\":{}}}",
            kind_of(&f.owners) as u8,
            f.status as u8,
            f.cash,
            b.equity,
            st.profit,
            state.facilities.values().filter(|x| x.firm == *id).count()
        );
    }
    o.push_str("],\"selected\":");
    match state.view(selected).filter(|v| v.firm.polity == polity) {
        None => o.push_str("null"),
        Some(v) => {
            let f = &v.firm;
            let _ = write!(o, "{{\"id\":{},\"name\":", f.id);
            json_str(&mut o, &f.name);
            let owners: Vec<String> = f
                .owners
                .iter()
                .map(|x| {
                    format!(
                        "{{\"party\":{},\"share_bp\":{}}}",
                        party_json(x.owner),
                        x.share_bp
                    )
                })
                .collect();
            let stock: Vec<(u32, u64)> = f.stock.iter().map(|(c, n)| (*c, *n)).collect();
            let _ = write!(
                o,
                ",\"founded\":{},\"kind\":{},\"status\":{},\"wage\":{},\"owners\":[{}],\"stock\":{},\"facilities\":[",
                period_json(f.founded),
                v.kind as u8,
                f.status as u8,
                f.wage,
                owners.join(","),
                goods_json(&stock)
            );
            for (i, x) in v.facilities.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let y = &x.facility;
                let _ = write!(
                    o,
                    "{{\"id\":{},\"settlement\":{},\"recipe\":{},\"machines\":{},\"capacity\":{},\"jobs\":{},\"hired\":{},\"workers\":{},\"batches\":{},\"month_capacity\":{},\"limit\":{},\"built\":{}}}",
                    y.id,
                    y.settlement,
                    y.recipe,
                    y.machines,
                    x.capacity,
                    x.jobs,
                    y.hired,
                    y.workers,
                    y.batches,
                    y.capacity,
                    y.limit
                        .map_or("null".to_string(), |l| (l as u8).to_string()),
                    period_json(y.built)
                );
            }
            o.push_str("],\"loans\":[");
            for (i, l) in v.loans.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(
                    o,
                    "{{\"id\":{},\"creditor\":{},\"principal\":{},\"rate_bp\":{},\"interest\":{}}}",
                    l.id,
                    party_json(l.creditor),
                    l.principal,
                    l.rate_bp,
                    l.monthly_interest()
                );
            }
            let b = v.balance;
            let s = v.statement;
            let _ = write!(
                o,
                "],\"balance\":{{\"cash\":{},\"inventory\":{},\"machines\":{},\"assets\":{},\"debt\":{},\"equity\":{}}},\"statement\":{{\"revenue\":{},\"inputs\":{},\"wages\":{},\"interest\":{},\"profit\":{}}},\"palette\":[",
                b.cash,
                b.inventory,
                b.machines,
                b.assets,
                b.debt,
                b.equity,
                s.revenue,
                s.inputs,
                s.wages,
                s.interest,
                s.profit
            );
            let palette: Vec<String> = state
                .palette(f.id)
                .iter()
                .map(|p| {
                    format!(
                        "{{\"recipe\":{},\"availability\":{}}}",
                        p.recipe, p.availability as u8
                    )
                })
                .collect();
            o.push_str(&palette.join(","));
            o.push_str("],\"ownership\":[");
            let changes: Vec<String> = v
                .ownership
                .iter()
                .map(|c| {
                    format!(
                        "{{\"period\":{},\"from\":{},\"to\":{},\"share_bp\":{},\"price\":{}}}",
                        period_json(c.period),
                        party_json(c.from),
                        party_json(c.to),
                        c.share_bp,
                        c.price
                    )
                })
                .collect();
            o.push_str(&changes.join(","));
            o.push_str("],\"bookings\":[");
            let bookings: Vec<String> = state
                .ledger
                .iter()
                .filter(|b| b.firm == f.id)
                .rev()
                .take(12)
                .map(|b| {
                    format!(
                        "{{\"period\":{},\"kind\":{},\"party\":{},\"commodity\":{},\"units\":{},\"amount\":{}}}",
                        period_json(b.period),
                        b.kind as u8,
                        party_json(b.party),
                        b.commodity,
                        b.units,
                        b.amount
                    )
                })
                .collect();
            o.push_str(&bookings.join(","));
            o.push_str("]}");
        }
    }
    let _ = write!(o, ",\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view of a polity and firm (`firm` 0: first of the
/// polity) (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_view_json(
    h: *mut KodFirm,
    polity: u32,
    firm: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, firm).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.firm`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_save(
    h: *mut KodFirm,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_firm_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_firm_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodFirm,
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
        // #195: the saved state is checked before queued commands run (they
        // could remove an invalid entry) and again afterwards.
        // #207: queued commands never run on a state that failed the check.
        let loaded = SaveFile::load::<FirmDomain>(bytes).map(|sim| {
            if sim.state().check().is_empty() {
                Some(crate::settled(sim))
            } else {
                None
            }
        });
        match loaded {
            Ok(Some(sim)) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates firm invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
