//! F-25 environment, climate and agriculture over the C ABI
//! (`kod_environment_*`, #35).
//!
//! Ids are `u32`. Commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-environment`: climates
//! 0 oceanic, 1 continental, 2 mediterranean, 3 alpine, 4 arid; crops
//! 0 wheat, 1 rye, 2 barley, 3 potato, 4 maize, 5 sugar beet; resources
//! 0 coal, 1 iron ore, 2 copper, 3 oil, 4 gas; disasters 0 drought, 1 flood,
//! 2 storm, 3 wildfire, 4 pest; goods 0 grain, 1 potatoes; modes 0 realism,
//! 1 sandbox.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_environment::{
    Climate, CropKind, DepositId, DisasterKind, EnvironmentCommand, EnvironmentDomain,
    EnvironmentState, FERTILISER_SINCE, FILTERS_SINCE, Good, MEASURED_SINCE, METEOROLOGY_SINCE,
    Mode, RESERVOIR_SINCE, ROTATION_SINCE, RegionId, ResourceKind, seed_fixture_at,
};

use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most yearly records in the JSON view (the newest).
pub const VIEW_HISTORY: usize = 60;
/// Most disasters in the JSON view (the newest).
pub const VIEW_DISASTERS: usize = 30;
/// Most log entries in the JSON view (the newest).
pub const VIEW_LOG: usize = 20;

/// Opaque handle of the environment registry.
pub struct KodEnvironment {
    state: EnvironmentState,
    poisoned: bool,
}

unsafe fn with_env(
    h: *mut KodEnvironment,
    body: impl FnOnce(&mut KodEnvironment) -> KodStatus,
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

fn new_handle(state: EnvironmentState) -> *mut KodEnvironment {
    Box::into_raw(Box::new(KodEnvironment {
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
    h: *mut KodEnvironment,
    command: EnvironmentCommand,
    out_code: *mut u32,
    out_id: *mut u32,
    next_id: fn(&EnvironmentState) -> u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_env(h, |d| {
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

fn no_id(_: &EnvironmentState) -> u32 {
    0
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn submit(
    h: *mut KodEnvironment,
    command: EnvironmentCommand,
    out_code: *mut u32,
) -> KodStatus {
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

fn check_year(year: i32) -> Result<(), KodStatus> {
    if kod_environment::YEAR_RANGE.contains(&year) {
        Ok(())
    } else {
        Err(bad("year out of range"))
    }
}

/// Creates an empty registry starting in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_create(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodEnvironment,
) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version).and_then(|()| check_year(year)) {
            return s;
        }
        // SAFETY: forwarded.
        unsafe { write_out(out, new_handle(EnvironmentState::new(year))) }
    })
}

/// Creates a registry with the fictional example state in `year`.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_create_fixture(
    abi_version: u32,
    year: i32,
    out: *mut *mut KodEnvironment,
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
pub unsafe extern "C" fn kod_environment_destroy(h: *mut KodEnvironment) {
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
pub unsafe extern "C" fn kod_environment_set_mode(
    h: *mut KodEnvironment,
    mode: u8,
    out_code: *mut u32,
) -> KodStatus {
    let Some(mode) = Mode::from_tag(mode) else {
        return bad("mode: 0 realism, 1 sandbox");
    };
    // SAFETY: forwarded.
    unsafe { submit(h, EnvironmentCommand::SetMode { mode }, out_code) }
}

/// Adds a region (climate 0..=4, area and forest in hectares, fertility ‰,
/// water capacity in thousand m³); `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_add_region(
    h: *mut KodEnvironment,
    name: *const u8,
    name_len: usize,
    climate: u8,
    area: u64,
    forest: u64,
    fertility: u16,
    capacity: u64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(climate) = Climate::from_tag(climate) else {
        return bad("climate: 0 oceanic .. 4 arid");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = EnvironmentCommand::AddRegion {
        name,
        climate,
        area,
        forest,
        fertility,
        capacity,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_region) }
}

/// Plants crop `kind` (0..=5) on `area` hectares (0 removes it).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_crop(
    h: *mut KodEnvironment,
    region: u32,
    kind: u8,
    area: u64,
    out_code: *mut u32,
) -> KodStatus {
    let Some(kind) = CropKind::from_tag(kind) else {
        return bad("crop: 0 wheat .. 5 sugar beet");
    };
    let c = EnvironmentCommand::SetCrop {
        region: RegionId(region),
        kind,
        area,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the irrigated share of the fields (‰).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_irrigation(
    h: *mut KodEnvironment,
    region: u32,
    value: u16,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetIrrigation {
        region: RegionId(region),
        share: value,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the fertiliser level (‰; realism from 1913).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_fertiliser(
    h: *mut KodEnvironment,
    region: u32,
    value: u16,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetFertiliser {
        region: RegionId(region),
        level: value,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the protected share of the forest (‰; logging is cut to the rest).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_protected(
    h: *mut KodEnvironment,
    region: u32,
    value: u16,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetProtected {
        region: RegionId(region),
        share: value,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Practises crop rotation (1) or not (0; realism from 1730).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_rotation(
    h: *mut KodEnvironment,
    region: u32,
    on: u8,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetRotation {
        region: RegionId(region),
        on: on != 0,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Fits (1) or removes (0) emission filters (realism from 1960).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_filters(
    h: *mut KodEnvironment,
    region: u32,
    on: u8,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetFilters {
        region: RegionId(region),
        on: on != 0,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the logging per year (hectares, at most the unprotected forest).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_logging(
    h: *mut KodEnvironment,
    region: u32,
    value: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetLogging {
        region: RegionId(region),
        hectares: value,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Sets the planting per year (hectares).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_planting(
    h: *mut KodEnvironment,
    region: u32,
    value: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetPlanting {
        region: RegionId(region),
        hectares: value,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Builds a reservoir of `value` thousand m³ (realism from 1900).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_build_reservoir(
    h: *mut KodEnvironment,
    region: u32,
    value: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::BuildReservoir {
        region: RegionId(region),
        capacity: value,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Adds a deposit of resource `kind` (0..=4) with `reserve` kt and
/// `extraction` kt per year; `out_id` receives its id.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_add_deposit(
    h: *mut KodEnvironment,
    region: u32,
    name: *const u8,
    name_len: usize,
    kind: u8,
    reserve: u64,
    extraction: u64,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = ResourceKind::from_tag(kind) else {
        return bad("resource: 0 coal .. 4 gas");
    };
    // SAFETY: forwarded.
    let name = try_status!(unsafe { read_str(name, name_len) });
    let c = EnvironmentCommand::AddDeposit {
        region: RegionId(region),
        name,
        kind,
        reserve,
        extraction,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_deposit) }
}

/// Sets the extraction per year of a deposit (kt).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_set_extraction(
    h: *mut KodEnvironment,
    deposit: u32,
    extraction: u64,
    out_code: *mut u32,
) -> KodStatus {
    let c = EnvironmentCommand::SetExtraction {
        deposit: DepositId(deposit),
        extraction,
    };
    // SAFETY: forwarded.
    unsafe { submit(h, c, out_code) }
}

/// Triggers a disaster `kind` (0..=4) with a harvest loss (‰, 1..=1000) in
/// sandbox, logged with `reason`; it hits the next harvest. `out_id`
/// receives its id.
///
/// # Safety
/// `h` live handle; `reason` valid for `reason_len`; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_trigger_disaster(
    h: *mut KodEnvironment,
    region: u32,
    kind: u8,
    loss: u16,
    reason: *const u8,
    reason_len: usize,
    out_code: *mut u32,
    out_id: *mut u32,
) -> KodStatus {
    let Some(kind) = DisasterKind::from_tag(kind) else {
        return bad("disaster: 0 drought .. 4 pest");
    };
    // SAFETY: forwarded.
    let reason = try_status!(unsafe { read_str(reason, reason_len) });
    let c = EnvironmentCommand::TriggerDisaster {
        region: RegionId(region),
        kind,
        loss,
        reason,
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code, out_id, |s| s.next_disaster) }
}

/// Moves to a later year without simulating the years between.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_sync_year(
    h: *mut KodEnvironment,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, EnvironmentCommand::SyncYear { year }, out_code) }
}

/// Simulates one year: deposits, weather month by month, soil, water,
/// harvest, forest, pollution and disasters.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_advance_year(
    h: *mut KodEnvironment,
    seed: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { submit(h, EnvironmentCommand::AdvanceYear { seed }, out_code) }
}

/// Market supply per month of `good` (0 grain, 1 potatoes) from the last
/// harvest, tonnes.
///
/// # Safety
/// `h` live handle; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_monthly_supply(
    h: *mut KodEnvironment,
    good: u8,
    out: *mut u64,
) -> KodStatus {
    let Some(good) = Good::from_tag(good) else {
        return bad("good: 0 grain, 1 potatoes");
    };
    // SAFETY: forwarded.
    unsafe { with_env(h, |d| write_out(out, d.state.monthly_supply(good))) }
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

/// JSON snapshot of the registry.
pub fn view_json(s: &EnvironmentState) -> String {
    let ind = s.indicators();
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"year\":{},\"mode\":{},\"warming\":{},\"cumulative\":{},\"spread\":{},\"meteorology_since\":{METEOROLOGY_SINCE},\"measured_since\":{MEASURED_SINCE},\"since\":{{\"fertiliser\":{FERTILISER_SINCE},\"rotation\":{ROTATION_SINCE},\"reservoir\":{RESERVOIR_SINCE},\"filters\":{FILTERS_SINCE}}},",
        s.year,
        s.mode.tag(),
        s.warming,
        s.cumulative,
        s.spread()
    );
    let _ = write!(
        o,
        "\"indicators\":{{\"harvest\":{},\"forecast\":{},\"forecast_low\":{},\"forecast_high\":{},\"moisture\":{},\"water\":{},\"drought_risk\":{},\"emissions\":{},\"air\":{},\"water_pollution\":{},\"forest\":{},\"forest_share\":{},\"protected\":{},\"fertility\":{},\"cropland\":{},\"deposits\":{},\"exhausted\":{}}},\"supply\":{{\"grain\":{},\"potatoes\":{}}},\"crop_kinds\":[",
        ind.harvest,
        ind.forecast,
        ind.forecast_low,
        ind.forecast_high,
        ind.moisture,
        ind.water,
        ind.drought_risk,
        ind.emissions,
        ind.air,
        ind.water_pollution,
        ind.forest,
        ind.forest_share,
        ind.protected,
        ind.fertility,
        ind.cropland,
        ind.deposits,
        ind.exhausted,
        s.monthly_supply(Good::Grain),
        s.monthly_supply(Good::Potatoes)
    );
    list(&mut o, CropKind::ALL, |o, k| {
        let _ = write!(
            o,
            "{{\"kind\":{},\"since\":{},\"yield\":{}}}",
            k.tag(),
            k.since(),
            k.yield_kg()
        );
    });
    o.push_str("],\"resource_kinds\":[");
    list(&mut o, ResourceKind::ALL, |o, k| {
        let _ = write!(o, "{{\"kind\":{},\"since\":{}}}", k.tag(), k.since());
    });
    o.push_str("],\"regions\":[");
    let regions: Vec<_> = s.regions.values().collect();
    list(&mut o, &regions, |o, r| {
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id.0);
        json_str(o, &r.name);
        let _ = write!(
            o,
            ",\"climate\":{},\"area\":{},\"cropland\":{},\"free\":{},\"fertility\":{},\"moisture\":{},\"water\":{},\"capacity\":{},\"water_share\":{},\"irrigation\":{},\"fertiliser\":{},\"rotation\":{},\"forest\":{},\"unprotected\":{},\"logging\":{},\"planting\":{},\"protected\":{},\"filters\":{},\"air\":{},\"water_pollution\":{},\"pending_loss\":{},\"harvest\":{},\"potential\":{},\"forecast\":{},\"spread\":{},\"drought_risk\":{},\"weather\":{},\"emissions\":{},\"crops\":[",
            r.climate.tag(),
            r.area,
            r.cropland(),
            r.free(),
            r.fertility,
            r.moisture,
            r.water,
            r.capacity,
            r.water_share(),
            r.irrigation,
            r.fertiliser,
            r.rotation,
            r.forest,
            r.unprotected(),
            r.logging,
            r.planting,
            r.protected,
            r.filters,
            r.air,
            r.water_pollution,
            r.pending_loss,
            r.harvest,
            r.potential,
            r.forecast(),
            r.spread(s.year),
            r.drought_risk(),
            r.weather,
            r.emissions
        );
        list(o, &r.crops, |o, c| {
            let _ = write!(
                o,
                "{{\"kind\":{},\"area\":{},\"harvest\":{}}}",
                c.kind.tag(),
                c.area,
                c.harvest
            );
        });
        o.push_str("],\"months\":[");
        list(o, &r.months, |o, m| {
            let _ = write!(
                o,
                "{{\"temperature\":{},\"precipitation\":{},\"moisture\":{},\"water\":{},\"forecast\":{}}}",
                m.temperature, m.precipitation, m.moisture, m.water, m.forecast
            );
        });
        o.push_str("]}");
    });
    o.push_str("],\"deposits\":[");
    let deposits: Vec<_> = s.deposits.values().collect();
    list(&mut o, &deposits, |o, d| {
        let _ = write!(o, "{{\"id\":{},\"region\":{},\"name\":", d.id.0, d.region.0);
        json_str(o, &d.name);
        let _ = write!(
            o,
            ",\"kind\":{},\"reserve\":{},\"initial\":{},\"extraction\":{},\"extracted\":{},\"years_left\":",
            d.kind.tag(),
            d.reserve,
            d.initial,
            d.extraction,
            d.extracted
        );
        opt(o, d.years_left());
        o.push_str(",\"exhausted\":");
        opt(o, d.exhausted);
        o.push('}');
    });
    o.push_str("],\"disasters\":[");
    let first = s.disasters.len().saturating_sub(VIEW_DISASTERS);
    list(&mut o, &s.disasters[first..], |o, d| {
        let _ = write!(
            o,
            "{{\"id\":{},\"region\":{},\"kind\":{},\"year\":{},\"loss\":{},\"manual\":{}}}",
            d.id.0,
            d.region.0,
            d.kind.tag(),
            d.year,
            d.loss,
            d.manual
        );
    });
    o.push_str("],\"history\":[");
    let first = s.history.len().saturating_sub(VIEW_HISTORY);
    list(&mut o, &s.history[first..], |o, h| {
        let _ = write!(
            o,
            "{{\"year\":{},\"harvest\":{},\"potential\":{},\"weather\":{},\"emissions\":{},\"forest\":{},\"water\":{},\"fertility\":{},\"warming\":{},\"disasters\":{}}}",
            h.year,
            h.harvest,
            h.potential,
            h.weather,
            h.emissions,
            h.forest,
            h.water,
            h.fertility,
            h.warming,
            h.disasters
        );
    });
    o.push_str("],\"log\":[");
    let first = s.log.len().saturating_sub(VIEW_LOG);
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
pub unsafe extern "C" fn kod_environment_view_json(
    h: *mut KodEnvironment,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_env(h, |d| {
            copy_out(view_json(&d.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: EnvironmentState) -> Simulation<EnvironmentDomain> {
    Simulation::new(0, SimDate::new_year(1800).expect("valid"), state)
}

/// Writes the state (schema `kod.environment` 1, checksummed save file).
///
/// # Safety
/// As [`kod_environment_view_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_save(
    h: *mut KodEnvironment,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_env(h, |d| {
            copy_out(&SaveFile::write(&sim(d.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_environment_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_environment_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodEnvironment,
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
        match SaveFile::load::<EnvironmentDomain>(bytes) {
            Ok(sim) if sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save violates environment invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
