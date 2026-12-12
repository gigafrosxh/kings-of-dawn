//! F-38 statistics over the C ABI (`kod_stats_*`, #48): monthly samples of
//! the game world, population and markets, series, rankings and CSV export.
//!
//! `kod_stats_sample` reads the given domain handles (each may be null) and
//! records one month; commands report through `out_code` (0 = applied,
//! otherwise `CommandError::code()`: 2 unknown target, 3 invalid argument,
//! 4 conflict) and `kod_last_error`; without `out_code` a rejection returns
//! `SubmitRejected`. Unknown values are JSON `null` and empty CSV fields,
//! never 0. Stable tags are those of `kod-stats`.

use std::fmt::Write as _;

use kod_ai::AiWorld;
use kod_core::{SaveFile, SimDate, Simulation};
use kod_market::MarketState;
use kod_population::PopulationState;
use kod_stats::{
    ExportJob, Metric, Period, Sources, StatsCommand, StatsDomain, StatsState, View, observe,
};

use super::ai::{self, KodAi};
use super::market::{self, KodMarket};
use super::population::{self, KodPopulation};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque handle of the statistics.
pub struct KodStats {
    state: StatsState,
    poisoned: bool,
}

unsafe fn with_stats(h: *mut KodStats, body: impl FnOnce(&mut KodStats) -> KodStatus) -> KodStatus {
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

fn new_handle(state: StatsState) -> *mut KodStats {
    Box::into_raw(Box::new(KodStats {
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

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(h: *mut KodStats, command: StatsCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_stats(h, |s| {
            let code = match s.state.validate(&command) {
                Ok(()) => {
                    s.state.apply(&command);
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

/// # Safety
/// `ptr` null or valid for `len` items.
unsafe fn slice<'a, T>(ptr: *const T, len: usize) -> Result<&'a [T], KodStatus> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        set_error("null array");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `len` readable items.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

fn period(year: i32, month: u8) -> Result<Period, KodStatus> {
    if (1..=12).contains(&month) {
        Ok((year, month))
    } else {
        Err(bad("month must be 1..=12"))
    }
}

fn view(tag: u8) -> Result<View, KodStatus> {
    View::from_tag(tag)
        .ok_or_else(|| bad("view: 0 nominal, 1 real, 2 per capita, 3 real per capita"))
}

fn metric(tag: u8) -> Result<Metric, KodStatus> {
    Metric::from_tag(tag).ok_or_else(|| bad("metric: 0..=23"))
}

/// Reads the world of a game handle (null: none).
///
/// # Safety
/// `h` null or a live game handle not used concurrently.
unsafe fn with_world<R>(
    h: *mut KodAi,
    body: impl FnOnce(Option<&AiWorld>) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        return Ok(body(None));
    }
    let mut body = Some(body);
    let mut out = None;
    // SAFETY: forwarded; the body only reads.
    let status = unsafe {
        ai::with_handle(h, |g| {
            if let Some(b) = body.take() {
                out = Some(b(Some(g.game.world())));
            }
            KodStatus::Ok
        })
    };
    match (status, out) {
        (KodStatus::Ok, Some(r)) => Ok(r),
        (KodStatus::Ok, None) => Err(KodStatus::Panic),
        (s, _) => Err(s),
    }
}

/// # Safety
/// `h` null or a live population handle.
unsafe fn with_population<R>(
    h: *mut KodPopulation,
    body: impl FnOnce(Option<&PopulationState>) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        return Ok(body(None));
    }
    // SAFETY: forwarded.
    unsafe { population::read_state(h, |s| body(Some(s))) }
}

/// # Safety
/// `h` null or a live market handle.
unsafe fn with_market<R>(
    h: *mut KodMarket,
    body: impl FnOnce(Option<&MarketState>) -> R,
) -> Result<R, KodStatus> {
    if h.is_null() {
        return Ok(body(None));
    }
    // SAFETY: forwarded.
    unsafe { market::read_state(h, |s| body(Some(s))) }
}

/// Creates empty statistics.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_create(abi_version: u32, out: *mut *mut KodStats) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: checked non-null.
        unsafe { write_out(out, new_handle(StatsState::new())) }
    })
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_destroy(h: *mut KodStats) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Records one month from the domain handles (each null or live): the game
/// world (`kod_game_*`), the population and the markets. The month must
/// follow the last sampled one (otherwise code 4).
///
/// # Safety
/// `h` live handle; the domain handles null or live and not used
/// concurrently; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_sample(
    h: *mut KodStats,
    game: *mut KodAi,
    population: *mut KodPopulation,
    market: *mut KodMarket,
    year: i32,
    month: u8,
    out_code: *mut u32,
) -> KodStatus {
    guard(|| {
        let p = try_status!(period(year, month));
        // SAFETY: forwarded caller contract.
        let observed = unsafe {
            with_world(game, |w| {
                with_population(population, |pop| {
                    with_market(market, |m| {
                        observe(
                            &Sources {
                                world: w,
                                population: pop,
                                market: m,
                            },
                            p,
                        )
                    })
                })
            })
        };
        let (polities, observations) = match observed {
            Ok(Ok(Ok(x))) => x,
            Ok(Ok(Err(s))) | Ok(Err(s)) | Err(s) => return s,
        };
        // SAFETY: forwarded.
        unsafe {
            run(
                h,
                StatsCommand::Sample {
                    period: p,
                    polities,
                    observations,
                },
                out_code,
            )
        }
    })
}

/// Sets the comparison states (at most 5, unique, sampled before).
///
/// # Safety
/// `h` live handle; `polities` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_set_comparison(
    h: *mut KodStats,
    polities: *const u32,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let list = try_status!(unsafe { slice(polities, len) }).to_vec();
    // SAFETY: forwarded.
    unsafe { run(h, StatsCommand::SetComparison(list), out_code) }
}

/// Forgets all series (new game).
///
/// # Safety
/// `h` live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_clear(h: *mut KodStats) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, StatsCommand::Clear, std::ptr::null_mut()) }
}

fn opt(o: &mut String, v: Option<i64>) {
    match v {
        Some(v) => {
            let _ = write!(o, "{v}");
        }
        None => o.push_str("null"),
    }
}

fn list(o: &mut String, items: impl Iterator<Item = u32>) {
    o.push('[');
    for (i, v) in items.enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{v}");
    }
    o.push(']');
}

fn view_json(s: &StatsState, polity: u32, v: View) -> String {
    let mut o = String::from("{\"periods\":[");
    for (i, p) in s.periods.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "[{},{}]", p.0, p.1);
    }
    o.push_str("],\"polities\":");
    list(&mut o, s.polities.iter().copied());
    o.push_str(",\"compare\":");
    list(&mut o, s.compare.iter().copied());
    let _ = write!(o, ",\"polity\":{polity},\"view\":{},\"metrics\":[", v.tag());
    for (i, m) in Metric::ALL.iter().enumerate() {
        let d = m.definition();
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"metric\":{},\"dashboard\":{},\"unit\":{},\"source\":{},\"monetary\":{},\"values\":[",
            m.tag(),
            d.dashboard.tag(),
            d.unit.tag(),
            d.source.tag(),
            d.monetary
        );
        for (j, p) in s.periods.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            opt(&mut o, s.value(polity, *m, v, *p));
        }
        o.push_str("]}");
    }
    o.push_str("]}");
    o
}

/// JSON of all sampled months, states, the comparison and every metric of
/// one state in a view (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_view_json(
    h: *mut KodStats,
    polity: u32,
    view_tag: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    let v = try_status!(view(view_tag));
    // SAFETY: forwarded.
    unsafe {
        with_stats(h, |s| {
            copy_out(view_json(&s.state, polity, v).as_bytes(), buf, cap, out_len)
        })
    }
}

/// JSON ranking `[{"polity":1,"value":…}]` of a metric in a month, best
/// first, unknown values (`null`) last (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kod_stats_ranking_json(
    h: *mut KodStats,
    metric_tag: u8,
    view_tag: u8,
    year: i32,
    month: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    let m = try_status!(metric(metric_tag));
    let v = try_status!(view(view_tag));
    let p = try_status!(period(year, month));
    // SAFETY: forwarded.
    unsafe {
        with_stats(h, |s| {
            let mut o = String::from("[");
            for (i, (pol, val)) in s.state.ranking(m, v, p).into_iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(o, "{{\"polity\":{pol},\"value\":");
                opt(&mut o, val);
                o.push('}');
            }
            o.push(']');
            copy_out(o.as_bytes(), buf, cap, out_len)
        })
    }
}

/// CSV export (`period,polity,metric,view,value`; unknown = empty field) of
/// states and metrics over a month range (two-call pattern).
///
/// # Safety
/// `h` live handle; `polities`/`metrics` valid for their lengths; `buf`
/// null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kod_stats_export_csv(
    h: *mut KodStats,
    polities: *const u32,
    polities_len: usize,
    metrics: *const u8,
    metrics_len: usize,
    view_tag: u8,
    from_year: i32,
    from_month: u8,
    to_year: i32,
    to_month: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    let pols = try_status!(unsafe { slice(polities, polities_len) }).to_vec();
    // SAFETY: forwarded.
    let tags = try_status!(unsafe { slice(metrics, metrics_len) });
    let mut ms = Vec::with_capacity(tags.len());
    for t in tags {
        ms.push(try_status!(metric(*t)));
    }
    if pols.is_empty() || ms.is_empty() {
        return bad("an export needs at least one state and one metric");
    }
    let job = ExportJob {
        polities: pols,
        metrics: ms,
        view: try_status!(view(view_tag)),
        from: try_status!(period(from_year, from_month)),
        to: try_status!(period(to_year, to_month)),
    };
    // SAFETY: forwarded.
    unsafe {
        with_stats(h, |s| {
            copy_out(s.state.export(&job).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: StatsState) -> Simulation<StatsDomain> {
    Simulation::new(0, SimDate::new_year(1936).expect("valid"), state)
}

/// Writes the state (schema `kod.stats` 1, checksummed save file).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_save(
    h: *mut KodStats,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_stats(h, |s| {
            copy_out(&SaveFile::write(&sim(s.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_stats_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_stats_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodStats,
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
        match SaveFile::load::<StatsDomain>(bytes) {
            Ok(sim) => {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
