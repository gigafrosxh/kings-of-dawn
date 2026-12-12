//! F-39 game session over the C ABI (`kod_game_*`, #49): clock, rules,
//! observer mode, autosaves, manual saves, fork and replay.
//!
//! A game is the same [`KodAi`] handle the `kod_ai_*` functions use: the AI
//! panel and the game controls see one world. Commands report rejections
//! through `out_code` (0 = applied, otherwise `CommandError::code()`) and
//! the message through `kod_last_error`. Stable tags: mode 0..=1 (realism,
//! sandbox); complexity 0..=2 (simple 8, standard 20, full 64 states);
//! autosave 0..=2 (off, monthly, yearly); save kind 0..=2 (manual, auto,
//! fork). Save files are written atomically (temporary file, sync, rename).

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use kod_ai::Mode;
use kod_core::SimDate;
use kod_core::time::Era;
use kod_game::save::{self, SaveKind, SaveManifest};
use kod_game::{Autosave, Complexity, Game, GameCommand, GameEvent, RuleSet};

use super::ai::{KodAi, bad, new_handle, with_handle};
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

fn era_key(date: SimDate) -> (&'static str, u32) {
    match date.era_year() {
        (Era::Bc, y) => ("bc", y),
        (Era::Ad, y) => ("ad", y),
    }
}

fn mode_key(m: Mode) -> &'static str {
    match m {
        Mode::Realism => "realism",
        Mode::Sandbox => "sandbox",
    }
}

fn complexity_key(c: Complexity) -> &'static str {
    match c {
        Complexity::Simple => "simple",
        Complexity::Standard => "standard",
        Complexity::Full => "full",
    }
}

fn kind_key(k: SaveKind) -> &'static str {
    match k {
        SaveKind::Manual => "manual",
        SaveKind::Auto => "auto",
        SaveKind::Fork => "fork",
    }
}

fn json_str(o: &mut String, s: &str) {
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
}

fn date_json(o: &mut String, date: SimDate) {
    let (era, era_year) = era_key(date);
    let _ = write!(
        o,
        "\"year\":{},\"month\":{},\"day\":{},\"era\":\"{era}\",\"era_year\":{era_year}",
        date.year(),
        date.month(),
        date.day()
    );
}

fn view_json(handle: &KodAi) -> String {
    let g = &handle.game;
    let c = g.clock();
    let mut o = String::from("{");
    date_json(&mut o, c.date);
    let _ = write!(
        o,
        ",\"paused\":{},\"speed\":{},\"mode\":\"{}\",\"complexity\":\"{}\",\"states\":{},\"autosave\":{},\"player\":{},\"commands\":{},\"months\":{},\"hash\":\"{:032x}\",\"save\":",
        c.paused,
        c.speed,
        mode_key(g.rules().mode),
        complexity_key(g.rules().complexity),
        g.world().agents().len(),
        match g.autosave() {
            Autosave::Off => 0,
            Autosave::Monthly => 1,
            Autosave::Yearly => 2,
        },
        g.player().unwrap_or(0),
        handle.commands.len(),
        g.world().months(),
        g.state_hash().0,
    );
    match &handle.save_name {
        Some(n) => json_str(&mut o, n),
        None => o.push_str("null"),
    }
    o.push('}');
    o
}

fn manifest_json(m: &SaveManifest) -> String {
    let mut o = String::from("{\"name\":");
    json_str(&mut o, &m.name);
    let _ = write!(o, ",\"kind\":\"{}\",\"parent\":", kind_key(m.kind));
    match &m.parent {
        Some(p) => json_str(&mut o, p),
        None => o.push_str("null"),
    }
    o.push(',');
    date_json(&mut o, m.date);
    let _ = write!(
        o,
        ",\"mode\":\"{}\",\"complexity\":\"{}\",\"commands\":{},\"hash\":\"{:032x}\"}}",
        mode_key(m.rules.mode),
        complexity_key(m.rules.complexity),
        m.commands,
        m.hash.0
    );
    o
}

/// Applies one command; reports the code and the autosave slot due (0 none).
///
/// # Safety
/// `h` live handle; `out_code`, `out_autosave` null or valid.
unsafe fn command(
    h: *mut KodAi,
    out_code: *mut u32,
    out_autosave: *mut u8,
    build: impl FnOnce(&Game) -> Result<GameCommand, KodStatus>,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let c = try_status!(build(&handle.game));
            let (code, slot) = match handle.apply(c) {
                Ok(events) => (
                    0,
                    events
                        .iter()
                        .find_map(|e| match e {
                            GameEvent::AutosaveDue(s) => Some(*s),
                            _ => None,
                        })
                        .unwrap_or(0),
                ),
                Err(error) => {
                    set_error(error.to_string());
                    (error.code(), 0)
                }
            };
            if !out_autosave.is_null() {
                write_out(out_autosave, slot);
            }
            if out_code.is_null() {
                // Without `out_code` a rejection must not look like success (#303).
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
/// `ptr` valid for `len` bytes (or null with `len` 0).
unsafe fn utf8<'a>(ptr: *const u8, len: usize) -> Result<&'a str, KodStatus> {
    if ptr.is_null() {
        return if len == 0 {
            Ok("")
        } else {
            set_error("null pointer");
            Err(KodStatus::NullPointer)
        };
    }
    // SAFETY: caller guarantees `len` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).map_err(|_| bad("text must be UTF-8"))
}

/// Writes `bytes` to `path` atomically: temporary file, sync, rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = Path::new(&tmp);
    let result = (|| {
        let mut f = fs::File::create(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// New game: mode (0 realism, 1 sandbox), complexity (0..=2), start date and
/// `play` (1: the player runs state 1; 0: observer mode). Paused, speed 1,
/// monthly autosaves.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kod_game_create(
    abi_version: u32,
    mode: u8,
    complexity: u8,
    year: i32,
    month: u8,
    day: u8,
    play: u8,
    out: *mut *mut KodAi,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        let mode = match mode {
            0 => Mode::Realism,
            1 => Mode::Sandbox,
            _ => return bad("mode must be 0 or 1"),
        };
        let Some(complexity) = Complexity::from_tag(complexity) else {
            return bad("complexity must be 0-2");
        };
        if play > 1 {
            return bad("play must be 0 or 1");
        }
        let Some(start) = SimDate::new(year, month, day) else {
            return bad("invalid start date");
        };
        let game = match Game::new(RuleSet { mode, complexity }, start, play == 1) {
            Ok(g) => g,
            Err(e) => return bad(&e.to_string()),
        };
        // SAFETY: checked non-null; caller guarantees validity.
        unsafe { write_out(out, new_handle(game.clone(), Vec::new(), game, None)) }
    })
}

/// Pauses (1) or resumes (0).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_set_paused(
    h: *mut KodAi,
    paused: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        command(h, out_code, std::ptr::null_mut(), |_| match paused {
            0 => Ok(GameCommand::SetPaused(false)),
            1 => Ok(GameCommand::SetPaused(true)),
            _ => Err(bad("paused must be 0 or 1")),
        })
    }
}

/// Speed 1..=5.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_set_speed(
    h: *mut KodAi,
    speed: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        command(h, out_code, std::ptr::null_mut(), |_| {
            Ok(GameCommand::SetSpeed(speed))
        })
    }
}

/// Lets `days` (1..=3660) pass. `out_autosave` receives the autosave slot
/// due (1..=3) or 0.
///
/// # Safety
/// `h` live handle; `out_code`, `out_autosave` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_advance_days(
    h: *mut KodAi,
    days: u32,
    out_code: *mut u32,
    out_autosave: *mut u8,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        command(h, out_code, out_autosave, |_| {
            Ok(GameCommand::Advance { days })
        })
    }
}

/// Sandbox only: jumps to a later date (at most 100 years). The year is an
/// era year: `bc` 1 = 1 BC, 0 = AD; year zero does not exist.
///
/// # Safety
/// `h` live handle; `out_code`, `out_autosave` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_jump_to(
    h: *mut KodAi,
    bc: u8,
    era_year: u32,
    month: u8,
    day: u8,
    out_code: *mut u32,
    out_autosave: *mut u8,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        command(h, out_code, out_autosave, |_| {
            if era_year == 0 {
                return Err(bad("there is no year zero"));
            }
            let Ok(y) = i32::try_from(era_year) else {
                return Err(bad("invalid year"));
            };
            let year = match bc {
                0 => y,
                1 => 1 - y,
                _ => return Err(bad("bc must be 0 or 1")),
            };
            SimDate::new(year, month, day)
                .map(|date| GameCommand::JumpTo { date })
                .ok_or_else(|| bad("invalid date"))
        })
    }
}

/// Observer mode (`polity` 0: every state is run by the AI) or play `polity`.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_set_observer(
    h: *mut KodAi,
    polity: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        command(h, out_code, std::ptr::null_mut(), |_| {
            Ok(GameCommand::SetObserver {
                polity: (polity != 0).then_some(polity),
            })
        })
    }
}

/// Autosave policy (0 off, 1 monthly, 2 yearly).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_set_autosave(
    h: *mut KodAi,
    policy: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        command(h, out_code, std::ptr::null_mut(), |_| {
            Autosave::from_tag(policy)
                .map(GameCommand::SetAutosave)
                .ok_or_else(|| bad("autosave must be 0-2"))
        })
    }
}

/// JSON view: date (with era), pause, speed, rules, autosave, player state
/// (0 observer), logged commands, closed months, state hash, save name.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_view_json(
    h: *mut KodAi,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            copy_out(view_json(handle).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Saves the game to `path` (UTF-8) atomically under `name` (1..=64 bytes)
/// as kind 0 manual, 1 auto or 2 fork. A fork names the current save as its
/// parent and becomes the current save; so does a manual save.
///
/// # Safety
/// `h` live handle; `path`/`name` valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_save_file(
    h: *mut KodAi,
    path: *const u8,
    path_len: usize,
    name: *const u8,
    name_len: usize,
    kind: u8,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let path = try_status!(utf8(path, path_len));
            let name = try_status!(utf8(name, name_len));
            let Some(kind) = SaveKind::from_tag(kind) else {
                return bad("kind must be 0-2");
            };
            if path.is_empty() {
                return bad("empty path");
            }
            let parent = match kind {
                SaveKind::Fork | SaveKind::Auto => handle.save_name.clone(),
                SaveKind::Manual => None,
            };
            let bytes = match save::write(
                name,
                kind,
                parent.as_deref(),
                &handle.base,
                &handle.commands,
                &handle.game,
                &handle.modules,
            ) {
                Ok(b) => b,
                Err(e) => return bad(&e.to_string()),
            };
            if let Err(e) = write_atomic(Path::new(path), &bytes) {
                set_error(format!("write failed: {e}"));
                return KodStatus::InvalidArgument;
            }
            if kind != SaveKind::Auto {
                handle.save_name = Some(name.to_owned());
            }
            KodStatus::Ok
        })
    }
}

fn read_file(path: &str) -> Result<Vec<u8>, KodStatus> {
    fs::read(path).map_err(|e| {
        set_error(format!("read failed: {e}"));
        KodStatus::InvalidArgument
    })
}

/// Loads and verifies a save (checksum, replay, state hash) into a new
/// handle that continues exactly. A damaged file yields `InvalidSave`.
///
/// # Safety
/// `path` valid for `path_len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_load_file(
    abi_version: u32,
    path: *const u8,
    path_len: usize,
    out: *mut *mut KodAi,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: caller guarantees `path_len` readable bytes.
        let path = try_status!(unsafe { utf8(path, path_len) });
        let bytes = try_status!(read_file(path));
        match save::read(&bytes) {
            Ok(l) => {
                let handle = new_handle(l.base, l.log, l.game, Some(l.manifest.name));
                // SAFETY: freshly allocated, not yet shared.
                unsafe { (*handle).modules = l.modules };
                // SAFETY: checked non-null; caller guarantees validity.
                unsafe { write_out(out, handle) }
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}

/// Writes the manifest of the save at `path` as JSON (name, kind, parent,
/// date, rules, commands, hash). Checks magic, schema and checksum; a
/// damaged file yields `InvalidSave`.
///
/// # Safety
/// `path` valid for `path_len`; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_read_manifest(
    path: *const u8,
    path_len: usize,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    guard(|| {
        // SAFETY: caller guarantees `path_len` readable bytes.
        let path = try_status!(unsafe { utf8(path, path_len) });
        let bytes = try_status!(read_file(path));
        match save::read_manifest(&bytes) {
            // SAFETY: forwarded caller contract.
            Ok(m) => unsafe { copy_out(manifest_json(&m).as_bytes(), buf, cap, out_len) },
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}

/// Sets the state of host module `key` (1–32 bytes of `a-z`, `0-9`, `_`)
/// for every later save of this session: `data` is that module's own save
/// (e.g. `kod_settlement_save`), at least one byte, stored unchanged under
/// the save checksum (#167). A save holds at most 32 modules.
///
/// # Safety
/// `h` a live handle; `key` valid for `key_len` bytes; `data` valid for
/// `data_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_set_module(
    h: *mut KodAi,
    key: *const u8,
    key_len: usize,
    data: *const u8,
    data_len: usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let key = try_status!(utf8(key, key_len));
            if !save::valid_module_key(key) {
                return bad("module key: 1 to 32 bytes of a-z, 0-9, _");
            }
            if data.is_null() || data_len == 0 {
                return bad("module data must not be empty");
            }
            if !handle.modules.contains_key(key) && handle.modules.len() >= save::MAX_MODULES {
                return bad("at most 32 modules");
            }
            // SAFETY: caller guarantees `data_len` readable bytes.
            let bytes = std::slice::from_raw_parts(data, data_len).to_vec();
            handle.modules.insert(key.to_owned(), bytes);
            KodStatus::Ok
        })
    }
}

/// Removes every host module state (a new game keeps none).
///
/// # Safety
/// `h` a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_clear_modules(h: *mut KodAi) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            handle.modules.clear();
            KodStatus::Ok
        })
    }
}

/// Copies the state of host module `key` (two-call pattern). `out_found`
/// is 1 when the session holds it (after a load: when the save held it),
/// else 0 with `out_len` 0 and status Ok.
///
/// # Safety
/// `h` a live handle; `key` valid for `key_len` bytes; `buf` valid for
/// `cap` bytes or null; `out_len` and `out_found` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_game_module(
    h: *mut KodAi,
    key: *const u8,
    key_len: usize,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
    out_found: *mut u8,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let key = try_status!(utf8(key, key_len));
            if out_len.is_null() || out_found.is_null() {
                set_error("null output pointer");
                return KodStatus::NullPointer;
            }
            match handle.modules.get(key) {
                Some(bytes) => {
                    write_out(out_found, 1u8);
                    copy_out(bytes, buf, cap, out_len)
                }
                None => {
                    write_out(out_found, 0u8);
                    write_out(out_len, 0usize)
                }
            }
        })
    }
}
