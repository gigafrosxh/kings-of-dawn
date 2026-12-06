//! F-19 population, demography and migration over the C ABI
//! (`kod_population_*`, #29). Every command runs as one simulation tick; the
//! validation result comes back through `out_code` (0 = applied, otherwise
//! `CommandError::code()`: 1 unauthorized, 2 unknown target, 3 invalid
//! argument, 4 conflict). `kod_population_view_json` is the read-only
//! snapshot for the population panel.
//!
//! Regions are F-04 unit ids; region 0 is abroad. Stable tags: age bands
//! 0..=6 (0–14, 15–24, 25–34, 35–44, 45–54, 55–64, 65+); education 0..=3
//! (none, primary, secondary, tertiary); occupations 0..=5 (child,
//! agriculture, industry, services, unemployed, retired); provenance 0..=1
//! (estimated, surveyed). Rates are per mille, shares basis points.
//!
//! Link to F-15: `kod_population_sync_budget` sets the income tax base of a
//! polity for the current year to the yearly household income.

use std::fmt::Write as _;

use kod_budget::{BudgetCommand, TaxKind};
use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_population::{
    AGE_BANDS, DemographicFlow, Economy, Education, PopulationCommand, PopulationDomain,
    PopulationState, PopulationSummary, Provenance, Rates, SECTORS, seed_cohorts,
};

use super::budget::{self, KodBudget};
use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque population registry handle.
pub struct KodPopulation {
    sim: Simulation<PopulationDomain>,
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
/// `p` valid for `n` elements.
unsafe fn read_array<T: Copy>(p: *const T, n: usize) -> Result<Vec<T>, KodStatus> {
    if p.is_null() {
        set_error("null array");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `n` readable elements.
    Ok(unsafe { std::slice::from_raw_parts(p, n) }.to_vec())
}

fn education(tag: u8) -> Result<Education, KodStatus> {
    Education::from_tag(tag).ok_or_else(|| bad("education must be 0..=3"))
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_handle(
    h: *mut KodPopulation,
    body: impl FnOnce(&mut KodPopulation) -> KodStatus,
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

/// Read access to the population state for another adapter (F-16 demand).
///
/// # Safety
/// `h` null or live handle.
pub(crate) unsafe fn read_state<R>(
    h: *mut KodPopulation,
    body: impl FnOnce(&PopulationState) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        set_error("null population handle");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees a live handle; read only.
    let handle = unsafe { &*h };
    if handle.poisoned {
        set_error("population handle poisoned by an earlier panic");
        return Err(KodStatus::Poisoned);
    }
    Ok(body(handle.sim.state()))
}

fn new_handle(sim: Simulation<PopulationDomain>) -> *mut KodPopulation {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodPopulation {
        sim,
        sequence,
        poisoned: false,
    }))
}

/// Creates an empty population registry (current year 1936).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_create(
    abi_version: u32,
    out: *mut *mut KodPopulation,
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
            PopulationState::new(),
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
pub unsafe extern "C" fn kod_population_destroy(h: *mut KodPopulation) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Runs one command.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(h: *mut KodPopulation, command: PopulationCommand, out_code: *mut u32) -> KodStatus {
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
            let code = match crate::own_outcome(&report.commands, c.sequence) {
                CommandOutcome::Applied => 0,
                CommandOutcome::Rejected(e) => {
                    set_error(e.to_string());
                    e.code()
                }
            };
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Sets the current year of a new registry (scenario start; only while no region exists).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_set_start_year(
    h: *mut KodPopulation,
    year: i32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, PopulationCommand::SetStartYear(year), out_code) }
}

/// Adds a region (F-04 unit) of a polity.
///
/// # Safety
/// `h` live handle; `name` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_add_region(
    h: *mut KodPopulation,
    region: u32,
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
            PopulationCommand::AddRegion {
                region,
                polity,
                name,
            },
            out_code,
        )
    }
}

/// Moves a region to another polity.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_set_polity(
    h: *mut KodPopulation,
    region: u32,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, PopulationCommand::SetPolity { region, polity }, out_code) }
}

/// Seeds a region from an age pyramid (7 male and 7 female counts), the
/// urban share and the sector shares of the working population, with one
/// education, culture and religion, its provenance and a source note.
///
/// # Safety
/// `h` live handle; `males`, `females` valid for 7, `sectors_bp` for 3;
/// `source` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_seed_pyramid(
    h: *mut KodPopulation,
    region: u32,
    males: *const u64,
    females: *const u64,
    urban_bp: u16,
    sectors_bp: *const u16,
    education_tag: u8,
    culture: u32,
    religion: u32,
    provenance: u8,
    source: *const u8,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let m = try_status!(unsafe { read_array(males, AGE_BANDS) });
    // SAFETY: forwarded.
    let f = try_status!(unsafe { read_array(females, AGE_BANDS) });
    // SAFETY: forwarded.
    let s = try_status!(unsafe { read_array(sectors_bp, SECTORS) });
    // SAFETY: forwarded.
    let source = try_status!(unsafe { read_str(source, len) });
    let education = try_status!(education(education_tag));
    let provenance = try_status!(
        Provenance::from_tag(provenance).ok_or_else(|| bad("provenance must be 0..=1"))
    );
    if urban_bp > 10_000 || s.iter().map(|x| u32::from(*x)).sum::<u32>() != 10_000 {
        return bad("urban share up to 10 000 bp, sector shares summing to 10 000 bp");
    }
    let mut pyramid = [(0u64, 0u64); AGE_BANDS];
    for (i, p) in pyramid.iter_mut().enumerate() {
        *p = (m[i], f[i]);
    }
    let cohorts = seed_cohorts(
        region,
        &pyramid,
        urban_bp,
        [s[0], s[1], s[2]],
        education,
        culture,
        religion,
    );
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PopulationCommand::Seed {
                region,
                cohorts,
                provenance,
                source,
            },
            out_code,
        )
    }
}

/// Sets the crude birth rate (‰), mortality per age band (7 values, ‰) and
/// the urbanisation of rural adults (‰ per year) of a region.
///
/// # Safety
/// `h` live handle; `mortality` valid for 7; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_set_rates(
    h: *mut KodPopulation,
    region: u32,
    birth_rate: u16,
    mortality: *const u16,
    urbanisation: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let mortality = try_status!(unsafe { read_array(mortality, AGE_BANDS) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PopulationCommand::SetRates {
                region,
                rates: Rates {
                    birth_rate,
                    mortality,
                    urbanisation,
                },
            },
            out_code,
        )
    }
}

/// Sets labour and income parameters of a region: sector shares of school
/// leavers (3 values, bp), their education, yearly wages per sector (3),
/// subsistence per person and household size in tenths.
///
/// # Safety
/// `h` live handle; arrays valid for 3; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_set_economy(
    h: *mut KodPopulation,
    region: u32,
    sectors_bp: *const u16,
    education_tag: u8,
    wages: *const i64,
    subsistence: i64,
    household_size: u16,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let sectors = try_status!(unsafe { read_array(sectors_bp, SECTORS) });
    // SAFETY: forwarded.
    let wages = try_status!(unsafe { read_array(wages, SECTORS) });
    let entry_education = try_status!(education(education_tag));
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PopulationCommand::SetEconomy {
                region,
                economy: Economy {
                    sectors,
                    entry_education,
                    wages,
                    subsistence,
                    household_size,
                },
            },
            out_code,
        )
    }
}

/// Moves persons between regions (0 = abroad); immigrants from abroad get the
/// culture and religion.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_migrate(
    h: *mut KodPopulation,
    from: u32,
    to: u32,
    amount: u64,
    culture: u32,
    religion: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            PopulationCommand::Migrate {
                from,
                to,
                amount,
                culture,
                religion,
            },
            out_code,
        )
    }
}

/// Closes the current year (deaths, births, ageing, urbanisation, labour status).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_advance_year(
    h: *mut KodPopulation,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, PopulationCommand::AdvanceYear, out_code) }
}

/// F-15: sets the income tax base of the polity for the current year to the
/// yearly household income. `out_base` receives the base.
///
/// # Safety
/// `h`, `bud` live handles; outputs null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_sync_budget(
    h: *mut KodPopulation,
    bud: *mut KodBudget,
    polity: u32,
    out_code: *mut u32,
    out_base: *mut i64,
) -> KodStatus {
    if bud.is_null() {
        set_error("null budget handle");
        return KodStatus::NullPointer;
    }
    let mut base = 0;
    let mut year = 0;
    // SAFETY: forwarded.
    let status = unsafe {
        with_handle(h, |c| {
            base = c.sim.state().polity_summary(polity).income.max(0);
            year = c.sim.state().year;
            KodStatus::Ok
        })
    };
    if status != KodStatus::Ok {
        return status;
    }
    if !out_base.is_null() {
        // SAFETY: caller contract.
        unsafe { write_out(out_base, base) };
    }
    // SAFETY: forwarded.
    unsafe {
        budget::submit(
            bud,
            BudgetCommand::SetTaxBase {
                polity,
                kind: TaxKind::Income,
                year,
                base,
            },
            out_code,
        )
    }
}

fn flow_json(o: &mut String, f: &DemographicFlow) {
    // Crude rates relate to the persons present in the year: those at its
    // start plus those seeded during it (a scenario's first year starts at 0).
    let start = (f.start + f.seeded).max(1);
    let _ = write!(
        o,
        "{{\"start\":{},\"seeded\":{},\"births\":{},\"deaths\":{},\"birth_rate\":{},\"death_rate\":{},\"in_internal\":{},\"out_internal\":{},\"in_external\":{},\"out_external\":{},\"net_migration\":{},\"urbanised\":{},\"end\":{}}}",
        f.start,
        f.seeded,
        f.births,
        f.deaths,
        u128::from(f.births) * 1000 / u128::from(start),
        u128::from(f.deaths) * 1000 / u128::from(start),
        f.in_internal,
        f.out_internal,
        f.in_external,
        f.out_external,
        i128::from(f.in_external) - i128::from(f.out_external),
        f.urbanised,
        f.end.map_or("null".to_string(), |v| v.to_string())
    );
}

fn summary_json(o: &mut String, s: &PopulationSummary) {
    let urban_bp = if s.population == 0 {
        0
    } else {
        u128::from(s.urban) * 10_000 / u128::from(s.population)
    };
    let list = |v: &[u64]| {
        v.iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let _ = write!(
        o,
        "\"population\":{},\"pyramid\":[{}],\"urban\":{},\"urban_bp\":{urban_bp},\"labour_force\":{},\"occupations\":[{}],\"education\":[{}],\"households\":{},\"income\":{},\"wealth\":{},\"living_standard\":{},\"estimated\":{},\"last_year\":",
        s.population,
        s.pyramid
            .iter()
            .map(|(m, f)| format!("[{m},{f}]"))
            .collect::<Vec<_>>()
            .join(","),
        s.urban,
        s.labour_force,
        list(&s.occupations),
        list(&s.education),
        s.households,
        s.income,
        s.wealth,
        s.living_standard,
        s.estimated
    );
    flow_json(o, &s.last_year);
}

/// JSON snapshot of a polity (`region` 0) or one region of it: current year,
/// totals, pyramid, labour, households, income, last year's flows, the
/// polity's regions, recent migrations and source notes.
pub fn view_json(state: &PopulationState, polity: u32, region: u32) -> String {
    let s = if region == 0 {
        state.polity_summary(polity)
    } else {
        state.region_summary(region)
    };
    let mut o = format!(
        "{{\"year\":{},\"polity\":{polity},\"region\":{region},",
        state.year
    );
    summary_json(&mut o, &s);
    o.push_str(",\"regions\":[");
    let regions: Vec<_> = state
        .regions
        .values()
        .filter(|r| r.polity == polity)
        .collect();
    for (i, r) in regions.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"id\":{},\"name\":", r.id);
        json_str(&mut o, &r.name);
        let rs = state.region_summary(r.id);
        let _ = write!(
            o,
            ",\"population\":{},\"birth_rate\":{},\"urbanisation\":{},\"living_standard\":{}}}",
            rs.population, r.birth_rate, r.urbanisation, rs.living_standard
        );
    }
    o.push_str("],\"migrations\":[");
    let mine = |r: u32| regions.iter().any(|x| x.id == r);
    let recent: Vec<_> = state
        .migrations
        .iter()
        .rev()
        .filter(|m| mine(m.from) || mine(m.to))
        .take(10)
        .collect();
    for (i, m) in recent.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"year\":{},\"from\":{},\"to\":{},\"amount\":{},\"internal\":{}}}",
            m.year, m.from, m.to, m.amount, m.internal
        );
    }
    o.push_str("],\"sources\":[");
    for (i, src) in state.sources.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        json_str(&mut o, src);
    }
    let _ = write!(o, "],\"errors\":{}}}", state.check().len());
    o
}

/// Copies the JSON view of a polity (`region` 0) or one region (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_view_json(
    h: *mut KodPopulation,
    polity: u32,
    region: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_handle(h, |c| {
            copy_out(
                view_json(c.sim.state(), polity, region).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.population`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_save(
    h: *mut KodPopulation,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_handle(h, |c| copy_out(&SaveFile::write(&c.sim), buf, cap, out_len)) }
}

/// Restores a registry from `kod_population_save` output (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_population_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodPopulation,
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
        match SaveFile::load::<PopulationDomain>(bytes).map(crate::settled) {
            Ok(sim) if sim.queued() == 0 && sim.state().check().is_empty() => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save violates population invariants");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
