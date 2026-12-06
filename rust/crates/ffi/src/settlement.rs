//! F-21 city building, housing and buildings over the C ABI
//! (`kod_settlement_*`, #31). Every command runs as one simulation tick; the
//! validation result comes back through `out_code` (0 = applied, otherwise
//! `CommandError::code()`: 1 unauthorized, 2 unknown target, 3 invalid
//! argument, 4 conflict). `kod_settlement_view_json` is the read-only
//! snapshot for the city building panel.
//!
//! Stable tags: terrains 0..=8 (plains, hills, mountains, forest, desert,
//! marsh, coast, ocean, ice; terrain masks use bit `1 << tag`); categories
//! 0..=6 (housing, industry, administration, school, hospital, market,
//! monument); kinds 0..=2 (village, town, city); availability 0..=5
//! (available, terrain, epoch, land, funds, goods); modes 0..=1 (realism,
//! sandbox).
//!
//! Links:
//! - F-19 `kod_settlement_sync_population`: the inhabitants of a population
//!   region go to the polity's settlements in that region, split by their
//!   current population (equal split if all are empty), deterministic
//!   rounding.
//! - F-15 `kod_settlement_sync_budget`: the funds of a polity are the cash of
//!   its treasury in one currency.
//! - F-16 `kod_settlement_sync_market`: the goods of a polity are the stocks
//!   of its markets, summed per commodity.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_settlement::{
    BuildingType, CATEGORIES, Category, Land, Mode, Period, SettlementCommand, SettlementDomain,
    SettlementId, SettlementState, Terrain,
};

use super::budget::{self, KodBudget};
use super::geography::{self, KodGeo};
use super::market::{self, KodMarket};
use super::polity::json_str;
use super::population::{self, KodPopulation};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque settlement registry handle.
pub struct KodSettlement {
    sim: Simulation<SettlementDomain>,
    sequence: u64,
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

fn terrain(tag: u8) -> Result<Terrain, KodStatus> {
    Terrain::from_tag(tag).ok_or_else(|| bad("unknown terrain"))
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodSettlement,
    body: impl FnOnce(&mut KodSettlement) -> KodStatus,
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

/// Reads the state of a live settlement handle (for links from other modules).
///
/// # Safety
/// `h` null or live handle.
pub(crate) unsafe fn read_state<R>(
    h: *mut KodSettlement,
    body: impl FnOnce(&SettlementState) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        set_error("null settlement handle");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees a live handle; read only.
    let handle = unsafe { &*h };
    if handle.poisoned {
        set_error("settlement handle poisoned by an earlier panic");
        return Err(KodStatus::Poisoned);
    }
    Ok(body(handle.sim.state()))
}

fn new_handle(sim: Simulation<SettlementDomain>) -> *mut KodSettlement {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodSettlement {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Applies one command in one tick; returns the validation code (0 applied).
fn submit(c: &mut KodSettlement, command: SettlementCommand) -> Result<u32, KodStatus> {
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

/// Runs a list of commands; reports the first rejection (0 if all applied).
fn submit_all(c: &mut KodSettlement, commands: Vec<SettlementCommand>) -> Result<u32, KodStatus> {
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
unsafe fn run(h: *mut KodSettlement, command: SettlementCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let code = try_status!(submit(c, command));
            finish(out_code, code)
        })
    }
}

/// Creates an empty settlement registry (first period January 1936).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_create(
    abi_version: u32,
    out: *mut *mut KodSettlement,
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
            SettlementState::new(),
        );
        // SAFETY: checked non-null.
        unsafe { write_out(out, new_handle(sim)) }
    })
}

/// Creates a registry with the seed fixture of `kod-settlement` (game test
/// data: catalogue, three settlements, a running build queue).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_create_fixture(
    abi_version: u32,
    out: *mut *mut KodSettlement,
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
            kod_settlement::seed_fixture(),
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
pub unsafe extern "C" fn kod_settlement_destroy(h: *mut KodSettlement) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Sets the first period (only while no settlement exists).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_set_start(
    h: *mut KodSettlement,
    year: i32,
    month: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, SettlementCommand::SetStart((year, month)), out_code) }
}

/// Adds a building type. Goods inputs are `input_count` pairs of
/// `input_commodities` and `input_units`; `terrains` is a terrain bit mask.
///
/// # Safety
/// `h` live handle; strings and arrays valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_add_building_type(
    h: *mut KodSettlement,
    id: u32,
    name: *const u8,
    name_len: usize,
    category: u8,
    cost: i64,
    input_commodities: *const u32,
    input_units: *const u64,
    input_count: usize,
    months: u16,
    land_ha: u64,
    capacity: u64,
    terrains: u16,
    from_year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let name = try_status!(read_str(name, name_len));
            let Some(category) = Category::from_tag(category) else {
                return bad("unknown category");
            };
            let commodities = try_status!(read_slice(input_commodities, input_count));
            let units = try_status!(read_slice(input_units, input_count));
            let inputs = commodities
                .iter()
                .copied()
                .zip(units.iter().copied())
                .collect();
            let code = try_status!(submit(
                c,
                SettlementCommand::AddBuildingType(BuildingType {
                    id,
                    name,
                    category,
                    cost,
                    inputs,
                    months,
                    land_ha,
                    capacity,
                    terrains,
                    from_year,
                })
            ));
            finish(out_code, code)
        })
    }
}

/// Founds a settlement with `land_count` pairs of `land_terrains` (tags) and
/// `land_hectares`.
///
/// # Safety
/// `h` live handle; strings and arrays valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_found(
    h: *mut KodSettlement,
    id: u32,
    name: *const u8,
    name_len: usize,
    polity: u32,
    region: u32,
    population: u64,
    land_terrains: *const u8,
    land_hectares: *const u64,
    land_count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let name = try_status!(read_str(name, name_len));
            let tags = try_status!(read_slice(land_terrains, land_count));
            let hectares = try_status!(read_slice(land_hectares, land_count));
            let mut land = Vec::with_capacity(land_count);
            for (t, ha) in tags.iter().zip(hectares) {
                land.push((try_status!(terrain(*t)), *ha));
            }
            let code = try_status!(submit(
                c,
                SettlementCommand::Found {
                    id,
                    name,
                    polity,
                    region,
                    population,
                    land,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Founds a settlement in a map unit (province) of the geography `geo`: its
/// land follows the terrain of the unit's cells (`kod_settlement::land_from_cells`;
/// ocean and ice are not buildable). `geo` may be null or the unit may have no
/// cells: then the game's default land applies. The region of the settlement
/// is `unit`.
///
/// # Safety
/// `h` live handle; `geo` null or a live handle that no other thread uses
/// during the call (it is read); `name` valid for `name_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_found_in_unit(
    h: *mut KodSettlement,
    geo: *mut KodGeo,
    unit: u32,
    id: u32,
    name: *const u8,
    name_len: usize,
    polity: u32,
    population: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let name = try_status!(read_str(name, name_len));
            let cells = if geo.is_null() {
                Vec::new()
            } else {
                try_status!(geography::read_state(geo, |g| {
                    // Cells belong to leaf units: count the whole subtree of `unit`.
                    let units = g.subtree(kod_geography::UnitId(unit));
                    let mut counts: BTreeMap<u8, u64> = BTreeMap::new();
                    for cell in g
                        .cells
                        .iter()
                        .filter(|x| x.land && x.owner.is_some_and(|u| units.contains(&u)))
                    {
                        *counts.entry(cell.terrain as u8).or_default() += 1;
                    }
                    counts
                }))
                .into_iter()
                .map(|(t, n)| (terrain_of_geo(t), n))
                .collect()
            };
            let code = try_status!(submit(
                c,
                SettlementCommand::Found {
                    id,
                    name,
                    polity,
                    region: unit,
                    population,
                    land: kod_settlement::land_from_cells(&cells),
                }
            ));
            finish(out_code, code)
        })
    }
}

/// F-04 terrain class (tag of `kod_geography::Terrain`) to settlement terrain.
/// Unclassified land counts as plains; wetland is marsh; tundra is ice.
fn terrain_of_geo(tag: u8) -> Terrain {
    match tag {
        2 => Terrain::Hills,
        3 => Terrain::Mountains,
        4 => Terrain::Forest,
        5 => Terrain::Desert,
        6 => Terrain::Marsh,
        7 => Terrain::Ice,
        _ => Terrain::Plains,
    }
}

/// Adds land of a terrain to a settlement.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_add_land(
    h: *mut KodSettlement,
    settlement: u32,
    terrain_tag: u8,
    hectares: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let terrain = try_status!(terrain(terrain_tag));
            let code = try_status!(submit(
                c,
                SettlementCommand::AddLand {
                    settlement,
                    terrain,
                    hectares,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Hands a settlement to another polity (its province changed owner); its
/// buildings, land and open orders go with it.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_transfer(
    h: *mut KodSettlement,
    settlement: u32,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            SettlementCommand::Transfer { settlement, polity },
            out_code,
        )
    }
}

/// Sets the inhabitants of a settlement.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_set_population(
    h: *mut KodSettlement,
    settlement: u32,
    population: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            SettlementCommand::SetPopulation {
                settlement,
                population,
            },
            out_code,
        )
    }
}

/// Sets the construction funds of a polity.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_set_funds(
    h: *mut KodSettlement,
    polity: u32,
    funds: i64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, SettlementCommand::SetFunds { polity, funds }, out_code) }
}

/// Sets the goods of a polity for one commodity.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_set_goods(
    h: *mut KodSettlement,
    polity: u32,
    commodity: u32,
    units: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            SettlementCommand::SetGoods {
                polity,
                commodity,
                units,
            },
            out_code,
        )
    }
}

/// Orders a building on a terrain (pays at once, queues the order).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_build(
    h: *mut KodSettlement,
    settlement: u32,
    building: u32,
    terrain_tag: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let terrain = try_status!(terrain(terrain_tag));
            let code = try_status!(submit(
                c,
                SettlementCommand::Build {
                    settlement,
                    building,
                    terrain,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Cancels an open order (refunds the money of the remaining months).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_cancel(
    h: *mut KodSettlement,
    order: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, SettlementCommand::Cancel(order), out_code) }
}

/// Moves an open order to the front of its queue.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_prioritise(
    h: *mut KodSettlement,
    order: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, SettlementCommand::Prioritise(order), out_code) }
}

/// Tears down one completed building.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_demolish(
    h: *mut KodSettlement,
    settlement: u32,
    building: u32,
    terrain_tag: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let terrain = try_status!(terrain(terrain_tag));
            let code = try_status!(submit(
                c,
                SettlementCommand::Demolish {
                    settlement,
                    building,
                    terrain,
                }
            ));
            finish(out_code, code)
        })
    }
}

/// Builds for one month, moves people and starts the next month.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_advance_month(
    h: *mut KodSettlement,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, SettlementCommand::AdvanceMonth, out_code) }
}

/// Switches realism (0) and sandbox (1) with a reason.
///
/// # Safety
/// `h` live handle; `reason` valid for `reason_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_set_mode(
    h: *mut KodSettlement,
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
            let code = try_status!(submit(c, SettlementCommand::SetMode { mode, reason }));
            finish(out_code, code)
        })
    }
}

/// Splits `total` by `weights` (equal split if all are 0) with deterministic
/// rounding: floors, then the rest to the largest fractions, ties to the
/// lower index.
/// Inhabitants of the settlements of one region: the F-19 region total plus
/// the net movement of its settlements (moves between regions are unknown to
/// F-19, #172), split by the current population and limited to `MAX_PEOPLE`.
/// Repeating it with the same inputs changes nothing.
fn region_split(
    members: &[(SettlementId, u64)],
    total: u64,
    moved: &BTreeMap<SettlementId, i128>,
) -> Vec<(SettlementId, u64)> {
    let net: i128 = members
        .iter()
        .map(|(id, _)| moved.get(id).copied().unwrap_or(0))
        .sum();
    let target = (i128::from(total) + net).clamp(0, i128::from(u64::MAX)) as u64;
    let weights: Vec<u64> = members.iter().map(|(_, n)| *n).collect();
    members
        .iter()
        .zip(split(target, &weights))
        .map(|((id, _), n)| (*id, n.min(kod_settlement::MAX_PEOPLE)))
        .collect()
}

#[cfg(test)]
mod region_tests {
    use super::*;

    #[test]
    fn region_split_keeps_movement() {
        // 50 moved from 1 to 2 inside one region of 200: shares stay.
        let moved = BTreeMap::from([(1, -50), (2, 50)]);
        assert_eq!(
            region_split(&[(1, 50), (2, 150)], 200, &moved),
            vec![(1, 50), (2, 150)]
        );
        // The region shrinks to 80: split by shares, then stable when repeated.
        let once = region_split(&[(1, 50), (2, 150)], 80, &moved);
        assert_eq!(once, vec![(1, 20), (2, 60)]);
        assert_eq!(region_split(&once, 80, &moved), once);
        // Movement across regions: F-19 totals do not know it.
        let moved = BTreeMap::from([(1, -50)]);
        assert_eq!(region_split(&[(1, 50)], 100, &moved), vec![(1, 50)]);
        // Limited to MAX_PEOPLE.
        let max = kod_settlement::MAX_PEOPLE;
        assert_eq!(
            region_split(&[(1, 1)], max + 5, &BTreeMap::new()),
            vec![(1, max)]
        );
    }
}

fn split(total: u64, weights: &[u64]) -> Vec<u64> {
    let equal = vec![1u64; weights.len()];
    let weights = if weights.iter().all(|w| *w == 0) {
        &equal[..]
    } else {
        weights
    };
    let sum: u128 = weights.iter().map(|w| u128::from(*w)).sum();
    let mut out = vec![0u64; weights.len()];
    if sum == 0 {
        return out;
    }
    let mut rest = u128::from(total);
    let mut fractions = Vec::with_capacity(weights.len());
    for (i, w) in weights.iter().enumerate() {
        let exact = u128::from(total) * u128::from(*w);
        out[i] = (exact / sum) as u64;
        rest -= exact / sum;
        fractions.push((exact % sum, i));
    }
    fractions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in fractions.into_iter().take(rest as usize) {
        out[i] += 1;
    }
    out
}

/// F-19: sets the inhabitants of the polity's settlements from the
/// population of their regions (split by current population), plus the net
/// movement of each settlement (F-21 movement is not known to F-19, #172),
/// limited to `MAX_PEOPLE`. `out_count` receives the number of settlements
/// set; `out_code` the first rejection.
///
/// # Safety
/// `h`, `pop` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_sync_population(
    h: *mut KodSettlement,
    pop: *mut KodPopulation,
    polity: u32,
    out_code: *mut u32,
    out_count: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            // Queued commands of a loaded save (e.g. a month) run first (#185).
            let mut by_region: BTreeMap<u32, Vec<(SettlementId, u64)>> = BTreeMap::new();
            for s in c
                .sim
                .state()
                .settlements
                .values()
                .filter(|s| s.polity == polity)
            {
                by_region
                    .entry(s.region)
                    .or_default()
                    .push((s.id, s.population));
            }
            let people = try_status!(population::read_state(pop, |p| {
                by_region
                    .keys()
                    .filter(|r| p.regions.contains_key(r))
                    .map(|r| (*r, p.region_population(*r)))
                    .collect::<Vec<_>>()
            }));
            let mut moved: BTreeMap<SettlementId, i128> = BTreeMap::new();
            for m in &c.sim.state().movements {
                *moved.entry(m.from).or_default() -= i128::from(m.people);
                *moved.entry(m.to).or_default() += i128::from(m.people);
            }
            let mut commands = Vec::new();
            for (region, total) in people {
                for (settlement, population) in region_split(&by_region[&region], total, &moved) {
                    commands.push(SettlementCommand::SetPopulation {
                        settlement,
                        population,
                    });
                }
            }
            // #173: all or nothing; count only what was applied.
            for command in &commands {
                if let Err(e) = c.sim.state().validate(command) {
                    set_error(e.to_string());
                    if !out_count.is_null() {
                        write_out(out_count, 0u32);
                    }
                    return finish(out_code, e.code());
                }
            }
            let mut count = 0u32;
            let mut code = 0;
            for command in commands {
                let one = try_status!(submit(c, command));
                if one == 0 {
                    count += 1;
                } else if code == 0 {
                    code = one;
                }
            }
            if !out_count.is_null() {
                write_out(out_count, count);
            }
            finish(out_code, code)
        })
    }
}

/// F-15: takes over the cash of the polity's treasury in the currency
/// `currency` (three upper-case letters, e.g. `DEM`) minus the net
/// construction payments, so construction costs stay paid.
///
/// # Safety
/// `h`, `budget` live handles; `currency` valid for `currency_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_sync_budget(
    h: *mut KodSettlement,
    budget: *mut KodBudget,
    polity: u32,
    currency: *const u8,
    currency_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let code = try_status!(read_str(currency, currency_len));
            let Some(currency) = kod_budget::Currency::parse(&code) else {
                return bad("currency must be three upper-case letters");
            };
            let funds = try_status!(budget::read_state(budget, |b| b.cash(polity, currency)));
            let code = try_status!(submit(
                c,
                SettlementCommand::SyncFunds {
                    polity,
                    source: funds.clamp(0, kod_settlement::MAX_MONEY),
                }
            ));
            finish(out_code, code)
        })
    }
}

/// F-16: takes over the stocks of the polity's markets, summed per commodity,
/// minus the units used by construction orders.
///
/// # Safety
/// `h`, `market` live handles; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_sync_market(
    h: *mut KodSettlement,
    market: *mut KodMarket,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |c| {
            let stocks = try_status!(market::read_state(market, |m| {
                let markets = m.markets_of(polity);
                m.commodities
                    .keys()
                    .map(|commodity| {
                        let units: u128 = markets
                            .iter()
                            .map(|x| u128::from(m.stock(*x, *commodity)))
                            .sum();
                        (
                            *commodity,
                            units.min(u128::from(kod_settlement::MAX_UNITS)) as u64,
                        )
                    })
                    .collect::<Vec<_>>()
            }));
            let commands = stocks
                .into_iter()
                .map(|(commodity, source)| SettlementCommand::SyncGoods {
                    polity,
                    commodity,
                    source,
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

fn land_json(o: &mut String, t: Terrain, l: &Land) {
    let _ = write!(
        o,
        "{{\"terrain\":{},\"total_ha\":{},\"used_ha\":{},\"free_ha\":{}}}",
        t as u8,
        l.total_ha,
        l.used_ha,
        l.free_ha()
    );
}

/// JSON snapshot for the panel: period, mode, categories, building
/// catalogue, the polity's account and settlements (summary), the selected
/// settlement (`settlement` 0: first of the polity) with housing, capacities,
/// buildings, land use, build queue and palette, recent bookings and
/// movements, and the invariant error count.
pub fn view_json(state: &SettlementState, polity: u32, settlement: u32) -> String {
    let members: Vec<SettlementId> = state
        .settlements
        .values()
        .filter(|s| s.polity == polity)
        .map(|s| s.id)
        .collect();
    let selected = if settlement == 0 {
        members.first().copied().unwrap_or(0)
    } else {
        settlement
    };
    let mut o = format!(
        "{{\"period\":{},\"mode\":{},\"polity\":{polity},\"settlement\":{selected},\"categories\":{CATEGORIES},\"types\":[",
        period_json(state.period),
        state.mode as u8
    );
    for (i, t) in state.types.values().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", t.id);
        json_str(&mut o, &t.name);
        let inputs: Vec<String> = t
            .inputs
            .iter()
            .map(|(c, n)| format!("{{\"commodity\":{c},\"units\":{n}}}"))
            .collect();
        let _ = write!(
            o,
            ",\"category\":{},\"cost\":{},\"inputs\":[{}],\"months\":{},\"land_ha\":{},\"capacity\":{},\"terrains\":{},\"from_year\":{}}}",
            t.category as u8,
            t.cost,
            inputs.join(","),
            t.months,
            t.land_ha,
            t.capacity,
            t.terrains,
            t.from_year
        );
    }
    let goods: Vec<String> = state
        .accounts
        .get(&polity)
        .map(|a| {
            a.goods
                .iter()
                .map(|(c, n)| format!("{{\"commodity\":{c},\"units\":{n}}}"))
                .collect()
        })
        .unwrap_or_default();
    let _ = write!(
        o,
        "],\"account\":{{\"funds\":{},\"goods\":[{}]}},\"settlements\":[",
        state.funds(polity),
        goods.join(",")
    );
    for (i, id) in members.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let v = state.view(*id).expect("member");
        let _ = write!(o, "{{\"id\":{id},\"name\":");
        json_str(&mut o, &v.settlement.name);
        let _ = write!(
            o,
            ",\"region\":{},\"kind\":{},\"population\":{},\"housing\":{},\"homeless\":{},\"queue\":{}}}",
            v.settlement.region,
            v.kind as u8,
            v.settlement.population,
            v.housing.capacity,
            v.housing.homeless,
            v.queue.len()
        );
    }
    o.push_str("],\"selected\":");
    match state
        .view(selected)
        .filter(|v| v.settlement.polity == polity)
    {
        None => o.push_str("null"),
        Some(v) => {
            let _ = write!(o, "{{\"id\":{},\"name\":", v.settlement.id);
            json_str(&mut o, &v.settlement.name);
            let capacity: Vec<String> = v.capacity.iter().map(u64::to_string).collect();
            let _ = write!(
                o,
                ",\"region\":{},\"founded\":{},\"kind\":{},\"slots\":{},\"population\":{},\"housing\":{{\"capacity\":{},\"housed\":{},\"homeless\":{},\"vacant\":{}}},\"capacity\":[{}],\"buildings\":[",
                v.settlement.region,
                period_json(v.settlement.founded),
                v.kind as u8,
                v.slots,
                v.settlement.population,
                v.housing.capacity,
                v.housing.housed,
                v.housing.homeless,
                v.housing.vacant,
                capacity.join(",")
            );
            let buildings: Vec<String> = v
                .buildings
                .iter()
                .map(|(b, t, n)| format!("{{\"type\":{b},\"terrain\":{},\"count\":{n}}}", *t as u8))
                .collect();
            o.push_str(&buildings.join(","));
            o.push_str("],\"land\":[");
            for (i, (t, l)) in v.land.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                land_json(&mut o, *t, l);
            }
            o.push_str("],\"queue\":[");
            for (i, q) in v.queue.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let months = state.types.get(&q.building).map_or(0, |t| t.months);
                let _ = write!(
                    o,
                    "{{\"order\":{},\"type\":{},\"terrain\":{},\"months\":{months},\"months_left\":{},\"paid\":{},\"placed\":{},\"active\":{}}}",
                    q.id,
                    q.building,
                    q.terrain as u8,
                    q.months_left,
                    q.paid,
                    period_json(q.placed),
                    i < usize::from(v.slots)
                );
            }
            o.push_str("],\"palette\":[");
            for (i, p) in state.palette(v.settlement.id).iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(
                    o,
                    "{{\"type\":{},\"availability\":{},\"terrain\":{}}}",
                    p.building,
                    p.availability as u8,
                    p.terrain
                        .map_or("null".to_string(), |t| (t as u8).to_string())
                );
            }
            o.push_str("]}");
        }
    }
    o.push_str(",\"bookings\":[");
    let bookings: Vec<String> = state
        .ledger
        .iter()
        .filter(|b| b.polity == polity)
        .rev()
        .take(10)
        .map(|b| {
            format!(
                "{{\"period\":{},\"order\":{},\"amount\":{}}}",
                period_json(b.period),
                b.order,
                b.amount
            )
        })
        .collect();
    o.push_str(&bookings.join(","));
    o.push_str("],\"movements\":[");
    let moves: Vec<String> = state
        .movements
        .iter()
        .filter(|m| members.contains(&m.from) || members.contains(&m.to))
        .rev()
        .take(10)
        .map(|m| {
            format!(
                "{{\"period\":{},\"from\":{},\"to\":{},\"people\":{}}}",
                period_json(m.period),
                m.from,
                m.to,
                m.people
            )
        })
        .collect();
    o.push_str(&moves.join(","));
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view of a polity and settlement (`settlement` 0: first of
/// the polity) (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_view_json(
    h: *mut KodSettlement,
    polity: u32,
    settlement: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, settlement).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.settlement`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_save(
    h: *mut KodSettlement,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_settlement_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_settlement_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodSettlement,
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
        match SaveFile::load::<SettlementDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates settlement invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn split_is_exact_and_deterministic() {
        assert_eq!(split(10, &[1, 1, 1]), vec![4, 3, 3]);
        assert_eq!(split(100, &[0, 0]), vec![50, 50]);
        assert_eq!(split(7, &[3, 1]), vec![5, 2]);
        assert_eq!(split(0, &[5]), vec![0]);
        assert!(split(5, &[]).is_empty());
    }
}
