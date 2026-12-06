//! F-04 geography and province editor over the C ABI (`kod_geo_*`, #14).
//!
//! Every command runs as one simulation tick, so the caller gets the
//! validation result synchronously through `out_code` (0 = applied, otherwise
//! `CommandError::code()`). Read access:
//! - snapshot: `kod_geo_owners` (owner per cell, 0 = unknown or sea) and
//!   `kod_geo_view_json` (units with totals, consistency report, undo depth);
//! - delta: `kod_geo_changed_cells` (cells whose owner changed in the last
//!   applied command, including undo);
//! - preview: `kod_geo_preview_json` (totals and current owners of a selection).

use std::fmt::Write as _;

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_geography::seed::seed_state;
use kod_geography::{
    AdminLevel, Cell, EditMode, GeoCommand, GeoState, GeographyDomain, ResourceDeposit, Terrain,
    UnitId,
};

use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque geography-editor handle.
pub struct KodGeo {
    sim: Simulation<GeographyDomain>,
    sequence: u64,
    changed: Vec<u32>,
    poisoned: bool,
}

/// # Safety
/// `h` null or live handle.
/// Read-only access to the geography state for other domains (F-21).
///
/// # Safety
/// `h` null or a live handle not used concurrently.
pub(crate) unsafe fn read_state<R>(
    h: *mut KodGeo,
    body: impl FnOnce(&GeoState) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        set_error("null geography handle");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees a live handle; read only.
    let handle = unsafe { &*h };
    if handle.poisoned {
        set_error("geography handle poisoned by an earlier panic");
        return Err(KodStatus::Poisoned);
    }
    Ok(body(handle.sim.state()))
}

unsafe fn with_geo(h: *mut KodGeo, body: impl FnOnce(&mut KodGeo) -> KodStatus) -> KodStatus {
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

fn new_handle(sim: Simulation<GeographyDomain>) -> *mut KodGeo {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodGeo {
        sim,
        sequence,
        changed: Vec::new(),
        poisoned: false,
    }))
}

fn mode_of(sandbox: u8) -> EditMode {
    if sandbox != 0 {
        EditMode::Sandbox
    } else {
        EditMode::Realism
    }
}

fn start(state: GeoState, out: *mut *mut KodGeo) -> KodStatus {
    let sim = Simulation::new(0, SimDate::new_year(2026).expect("valid"), state);
    // SAFETY: caller checked `out`.
    unsafe { write_out(out, new_handle(sim)) }
}

/// Creates an editor on the synthetic 8 × 4 seed world (tests, UI smoke test).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_create_seed(
    abi_version: u32,
    sandbox: u8,
    out: *mut *mut KodGeo,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        start(seed_state(mode_of(sandbox)), out)
    })
}

/// Creates an editor over a `cols × rows` grid from a land mask (row-major,
/// row 0 north, non-zero = land). Population and stocks start at 0: no values
/// are invented before a data source provides them.
///
/// # Safety
/// `land` valid for `cols * rows` bytes; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_create(
    abi_version: u32,
    cols: u32,
    rows: u32,
    land: *const u8,
    sandbox: u8,
    out: *mut *mut KodGeo,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if land.is_null() || out.is_null() {
            set_error("null pointer");
            return KodStatus::NullPointer;
        }
        let Some(n) = (cols as usize)
            .checked_mul(rows as usize)
            .filter(|&n| n > 0 && n <= 16_777_216)
        else {
            set_error("grid must have 1..=16777216 cells");
            return KodStatus::InvalidArgument;
        };
        // SAFETY: caller guarantees `cols * rows` readable bytes.
        let mask = unsafe { std::slice::from_raw_parts(land, n) };
        let cells = mask
            .iter()
            .map(|&m| {
                if m != 0 {
                    Cell::land(0, 0, Terrain::Unknown)
                } else {
                    Cell::sea()
                }
            })
            .collect();
        start(
            GeoState::new(cols, rows, mode_of(sandbox), cells).expect("size checked"),
            out,
        )
    })
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_destroy(h: *mut KodGeo) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Runs one command; `out_unit` (optional) receives the id of a unit created by it.
///
/// # Safety
/// `h` live handle; `out_code`/`out_unit` null or valid.
unsafe fn run(
    h: *mut KodGeo,
    command: GeoCommand,
    out_code: *mut u32,
    out_unit: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_geo(h, |g| {
            let before: Vec<Option<UnitId>> = g.sim.state().cells.iter().map(|c| c.owner).collect();
            let units_before = g.sim.state().next_id;
            g.sequence += 1;
            let env = CommandEnvelope {
                actor: ActorId::new(1),
                sequence: g.sequence,
                execute_at: g.sim.next_tick(),
                command,
            };
            if let Err(e) = g.sim.submit(env) {
                set_error(e.to_string());
                return KodStatus::SubmitRejected;
            }
            let report = g.sim.step();
            let code = match crate::own_outcome(&report.commands, g.sequence) {
                CommandOutcome::Applied => {
                    let state = g.sim.state();
                    g.changed = (0..state.cells.len() as u32)
                        .filter(|&i| state.cells[i as usize].owner != before[i as usize])
                        .collect();
                    0
                }
                CommandOutcome::Rejected(e) => {
                    set_error(e.to_string());
                    e.code()
                }
            };
            if !out_unit.is_null() {
                let next = g.sim.state().next_id;
                let created = if code == 0 && next > units_before {
                    next - 1
                } else {
                    0
                };
                write_out(out_unit, created);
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
/// `name` valid for `len` bytes.
unsafe fn read_str(name: *const u8, len: usize) -> Result<String, KodStatus> {
    if len == 0 {
        return Ok(String::new());
    }
    if name.is_null() {
        set_error("null string");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `len` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(name, len) };
    String::from_utf8(bytes.to_vec()).map_err(|_| {
        set_error("string is not UTF-8");
        KodStatus::InvalidArgument
    })
}

/// # Safety
/// `cells` valid for `count` elements.
unsafe fn read_cells(cells: *const u32, count: usize) -> Result<Vec<u32>, KodStatus> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if cells.is_null() {
        set_error("null cells");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `count` readable elements.
    Ok(unsafe { std::slice::from_raw_parts(cells, count) }.to_vec())
}

fn unit_opt(id: u32) -> Option<UnitId> {
    (id != 0).then_some(UnitId(id))
}

/// Creates a unit. `level`: 1 province, 2 district, 3 municipality; `parent` 0 = none.
///
/// # Safety
/// `h` live handle; `name` valid for `len` bytes; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_create_unit(
    h: *mut KodGeo,
    level: u8,
    name: *const u8,
    len: usize,
    parent: u32,
    out_code: *mut u32,
    out_unit: *mut u32,
) -> KodStatus {
    let level = match level {
        1 => AdminLevel::Province,
        2 => AdminLevel::District,
        3 => AdminLevel::Municipality,
        _ => {
            set_error("level must be 1..=3");
            return KodStatus::InvalidArgument;
        }
    };
    // SAFETY: forwarded.
    match unsafe { read_str(name, len) } {
        Ok(name) => unsafe {
            run(
                h,
                GeoCommand::CreateUnit {
                    level,
                    name,
                    parent: unit_opt(parent),
                },
                out_code,
                out_unit,
            )
        },
        Err(s) => s,
    }
}

/// Renames a unit.
///
/// # Safety
/// `h` live handle; `name` valid for `len` bytes; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_rename_unit(
    h: *mut KodGeo,
    unit: u32,
    name: *const u8,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    match unsafe { read_str(name, len) } {
        Ok(name) => unsafe {
            run(
                h,
                GeoCommand::RenameUnit {
                    unit: UnitId(unit),
                    name,
                },
                out_code,
                std::ptr::null_mut(),
            )
        },
        Err(s) => s,
    }
}

/// Assigns cells to a leaf unit; `unit` 0 sets them to status unknown.
///
/// # Safety
/// `h` live handle; `cells` valid for `count`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_assign_cells(
    h: *mut KodGeo,
    unit: u32,
    cells: *const u32,
    count: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let cells = match unsafe { read_cells(cells, count) } {
        Ok(c) => c,
        Err(s) => return s,
    };
    let command = match unit_opt(unit) {
        Some(unit) => GeoCommand::AssignCells { unit, cells },
        None => GeoCommand::ClearCells { cells },
    };
    // SAFETY: forwarded.
    unsafe { run(h, command, out_code, std::ptr::null_mut()) }
}

/// Moves `cells` of `unit` into a new sibling named `name`.
///
/// # Safety
/// `h` live handle; `cells` valid for `count`; `name` valid for `len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_split_unit(
    h: *mut KodGeo,
    unit: u32,
    cells: *const u32,
    count: usize,
    name: *const u8,
    len: usize,
    out_code: *mut u32,
    out_unit: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let (cells, name) = match unsafe { (read_cells(cells, count), read_str(name, len)) } {
        (Ok(c), Ok(n)) => (c, n),
        (Err(s), _) | (_, Err(s)) => return s,
    };
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            GeoCommand::SplitUnit {
                unit: UnitId(unit),
                cells,
                name,
            },
            out_code,
            out_unit,
        )
    }
}

/// Merges `from` into `into`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_merge_units(
    h: *mut KodGeo,
    from: u32,
    into: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            GeoCommand::MergeUnits {
                from: UnitId(from),
                into: UnitId(into),
            },
            out_code,
            std::ptr::null_mut(),
        )
    }
}

/// Sandbox: sets the terrain (0..=7, see `Terrain`) of cells.
///
/// # Safety
/// `h` live handle; `cells` valid for `count`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_set_terrain(
    h: *mut KodGeo,
    cells: *const u32,
    count: usize,
    terrain: u8,
    out_code: *mut u32,
) -> KodStatus {
    const ALL: [Terrain; 8] = [
        Terrain::Unknown,
        Terrain::Plains,
        Terrain::Hills,
        Terrain::Mountains,
        Terrain::Forest,
        Terrain::Desert,
        Terrain::Wetland,
        Terrain::Tundra,
    ];
    let Some(&terrain) = ALL.get(terrain as usize) else {
        set_error("terrain must be 0..=7");
        return KodStatus::InvalidArgument;
    };
    // SAFETY: forwarded.
    match unsafe { read_cells(cells, count) } {
        Ok(cells) => unsafe {
            run(
                h,
                GeoCommand::SetTerrain { cells, terrain },
                out_code,
                std::ptr::null_mut(),
            )
        },
        Err(s) => s,
    }
}

/// Sandbox: adds a deposit of `amount` units of `kind` to a land cell.
///
/// # Safety
/// `h` live handle; `kind` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_add_deposit(
    h: *mut KodGeo,
    cell: u32,
    kind: *const u8,
    len: usize,
    amount: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    match unsafe { read_str(kind, len) } {
        Ok(kind) => unsafe {
            run(
                h,
                GeoCommand::AddDeposit {
                    cell,
                    deposit: ResourceDeposit { kind, amount },
                },
                out_code,
                std::ptr::null_mut(),
            )
        },
        Err(s) => s,
    }
}

/// Reverts the latest edit.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_undo(h: *mut KodGeo, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, GeoCommand::Undo, out_code, std::ptr::null_mut()) }
}

fn to_bytes(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Snapshot: owner unit id per cell as little-endian `u32` (0 = unknown or sea);
/// two-call pattern, sizes in bytes.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_owners(
    h: *mut KodGeo,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_geo(h, |g| {
            let owners: Vec<u32> = g
                .sim
                .state()
                .cells
                .iter()
                .map(|c| c.owner.map_or(0, |u| u.0))
                .collect();
            copy_out(&to_bytes(&owners), buf, cap, out_len)
        })
    }
}

/// Snapshot: land mask, one byte per cell (1 = land, 0 = sea).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_land(
    h: *mut KodGeo,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_geo(h, |g| {
            let land: Vec<u8> = g
                .sim
                .state()
                .cells
                .iter()
                .map(|c| u8::from(c.land))
                .collect();
            copy_out(&land, buf, cap, out_len)
        })
    }
}

/// Delta: cell ids (little-endian `u32`) whose owner changed in the last applied command.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_changed_cells(
    h: *mut KodGeo,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_geo(h, |g| copy_out(&to_bytes(&g.changed), buf, cap, out_len)) }
}

fn json_str(out: &mut String, s: &str) {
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

/// JSON snapshot of the editor (units with totals, report, undo depth).
pub fn view_json(state: &GeoState) -> String {
    let report = state.report();
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"cols\":{},\"rows\":{},\"sandbox\":{},\"undo_depth\":{},\"last_seq\":{},\"unknown_land_cells\":{},\"units\":[",
        state.cols,
        state.rows,
        state.mode == EditMode::Sandbox,
        state.history.len(),
        state.last_seq,
        report.unknown_land_cells
    );
    for (i, u) in state.units.values().enumerate() {
        let t = state.unit_totals(u.id);
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"id\":{},\"level\":{},\"parent\":{},\"name\":",
            u.id.0,
            u.level as u8,
            u.parent.map_or(0, |p| p.0)
        );
        json_str(&mut o, &u.name);
        let leaf = !state.units.values().any(|c| c.parent == Some(u.id));
        let _ = write!(
            o,
            ",\"leaf\":{leaf},\"cells\":{},\"population\":{},\"stocks\":{}}}",
            t.cells, t.population, t.stocks
        );
    }
    let list = |v: &[UnitId]| {
        v.iter()
            .map(|u| u.0.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let _ = write!(
        o,
        "],\"fragmented\":[{}],\"empty\":[{}],\"errors\":{}}}",
        list(&report.fragmented_units),
        list(&report.empty_units),
        report.errors.len()
    );
    o
}

/// Copies the JSON view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_view_json(
    h: *mut KodGeo,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_geo(h, |g| {
            copy_out(view_json(g.sim.state()).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Preview of a selection: `{"cells":n,"population":p,"stocks":s,"owners":[ids, 0 = unknown]}`.
///
/// # Safety
/// `h` live handle; `cells` valid for `count`; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_preview_json(
    h: *mut KodGeo,
    cells: *const u32,
    count: usize,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    let cells = match unsafe { read_cells(cells, count) } {
        Ok(c) => c,
        Err(s) => return s,
    };
    // SAFETY: forwarded.
    unsafe {
        with_geo(h, |g| {
            let state = g.sim.state();
            let t = state.totals(&cells);
            let mut owners: Vec<u32> = cells
                .iter()
                .filter_map(|&c| state.cells.get(c as usize))
                .filter(|c| c.land)
                .map(|c| c.owner.map_or(0, |u| u.0))
                .collect();
            owners.sort_unstable();
            owners.dedup();
            let ids = owners
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let json = format!(
                "{{\"cells\":{},\"population\":{},\"stocks\":{},\"owners\":[{ids}]}}",
                t.cells, t.population, t.stocks
            );
            copy_out(json.as_bytes(), buf, cap, out_len)
        })
    }
}

/// Serialises the editor (save container v1, schema `kod.geography`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_save(
    h: *mut KodGeo,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_geo(h, |g| copy_out(&SaveFile::write(&g.sim), buf, cap, out_len)) }
}

/// Restores an editor from `kod_geo_save` output.
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_geo_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodGeo,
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
        match SaveFile::load::<GeographyDomain>(bytes) {
            Ok(mut sim) => {
                // Queued commands run now (#184); their owner changes are the delta.
                let before: Vec<_> = sim.state().cells.iter().map(|c| c.owner).collect();
                crate::settle(&mut sim);
                if sim.queued() > 0 || !sim.state().report().errors.is_empty() {
                    set_error("save violates geography invariants");
                    return KodStatus::InvalidSave;
                }
                let state = sim.state();
                let changed = (0..state.cells.len() as u32)
                    .filter(|&i| state.cells[i as usize].owner != before[i as usize])
                    .collect();
                let handle = new_handle(sim);
                // SAFETY: freshly created, not yet shared.
                unsafe { (*handle).changed = changed };
                // SAFETY: checked non-null.
                unsafe { write_out(out, handle) }
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
