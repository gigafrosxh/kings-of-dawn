//! F-42 user experience over the C ABI (`kod_ux_*`, #52): preferences,
//! keyboard shortcuts, tutorial and notifications of the player.
//!
//! Commands validate and apply at once; the result comes back through
//! `out_code` (0 = applied, otherwise `CommandError::code()`: 2 unknown
//! target, 3 invalid argument, 4 conflict) and the message through
//! `kod_last_error`. Without `out_code` a rejection returns
//! `SubmitRejected`. Stable tags are those of `kod-ux`; modifier bits:
//! 1 Control, 2 Shift, 4 Alt. The view is JSON (`kod_ux_view_json`).

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_ux::{
    Action, Category, Channel, Chord, ColorMode, Density, Locale, MapDetail, Preferences, Step,
    UxCommand, UxDomain, UxState,
};

use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque handle of the player's UX state.
pub struct KodUx {
    state: UxState,
    poisoned: bool,
}

unsafe fn with_ux(h: *mut KodUx, body: impl FnOnce(&mut KodUx) -> KodStatus) -> KodStatus {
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

fn new_handle(state: UxState) -> *mut KodUx {
    Box::into_raw(Box::new(KodUx {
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

fn chord(key: String, mods: u8) -> Result<Chord, KodStatus> {
    if mods > 7 {
        return Err(bad("modifiers: bits 1 Control, 2 Shift, 4 Alt"));
    }
    Ok(Chord {
        key,
        ctrl: mods & 1 != 0,
        shift: mods & 2 != 0,
        alt: mods & 4 != 0,
    })
}

fn tag<T>(v: Option<T>, what: &str) -> Result<T, KodStatus> {
    v.ok_or_else(|| bad(what))
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(h: *mut KodUx, command: UxCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_ux(h, |u| {
            let code = match u.state.validate(&command) {
                Ok(()) => {
                    u.state.apply(&command);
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

/// Creates the default state (German, 1920 × 1080, 100 %, tutorial on).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_create(abi_version: u32, out: *mut *mut KodUx) -> KodStatus {
    guard(|| {
        if let Err(s) = check_abi(abi_version) {
            return s;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: checked non-null.
        unsafe { write_out(out, new_handle(UxState::default())) }
    })
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_destroy(h: *mut KodUx) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Replaces all preferences at once (rejected as a whole when one value is
/// invalid). `notify_mask`: bit per category (1 game, 2 diplomacy,
/// 4 economy, 8 construction). Locale 0 German, 1 English.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kod_ux_apply(
    h: *mut KodUx,
    locale: u8,
    width: u16,
    height: u16,
    ui_scale: u16,
    color_mode: u8,
    density: u8,
    tutorial: u8,
    tooltips: u8,
    notify_mask: u8,
    volume_master: u8,
    volume_music: u8,
    volume_effects: u8,
    frame_cap: u16,
    map_detail: u8,
    out_code: *mut u32,
) -> KodStatus {
    let prefs = || -> Result<Preferences, KodStatus> {
        if tutorial > 1 || tooltips > 1 {
            return Err(bad("switches must be 0 or 1"));
        }
        if notify_mask > 15 {
            return Err(bad("notify mask: 4 bits"));
        }
        Ok(Preferences {
            locale: tag(Locale::from_tag(locale), "locale 0 or 1")?,
            resolution: (width, height),
            ui_scale,
            color_mode: tag(ColorMode::from_tag(color_mode), "colour mode 0 to 4")?,
            density: tag(Density::from_tag(density), "density 0 to 2")?,
            tutorial: tutorial == 1,
            tooltips: tooltips == 1,
            notify: Category::ALL
                .iter()
                .map(|c| (*c, notify_mask & (1 << c.tag()) != 0))
                .collect(),
            volume: [
                (Channel::Master, volume_master),
                (Channel::Music, volume_music),
                (Channel::Effects, volume_effects),
            ]
            .into(),
            frame_cap,
            map_detail: tag(MapDetail::from_tag(map_detail), "map detail 0 to 2")?,
        })
    };
    let p = try_status!(prefs());
    // SAFETY: forwarded caller contract.
    unsafe { run(h, UxCommand::Apply(p), out_code) }
}

/// Binds an action to a key (`key` an engine key name) with modifiers.
///
/// # Safety
/// `h` live handle; `key` valid for `key_len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_bind(
    h: *mut KodUx,
    action: u8,
    key: *const u8,
    key_len: usize,
    mods: u8,
    out_code: *mut u32,
) -> KodStatus {
    let action = try_status!(tag(Action::from_tag(action), "action 0 to 7"));
    // SAFETY: forwarded.
    let key = try_status!(unsafe { read_str(key, key_len) });
    let chord = try_status!(chord(key, mods));
    // SAFETY: forwarded caller contract.
    unsafe { run(h, UxCommand::Bind(action, chord), out_code) }
}

/// Action bound to a key with modifiers; `out_action` 255 when none.
///
/// # Safety
/// `h` live handle; `key` valid for `key_len`; `out_action` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_action_for(
    h: *mut KodUx,
    key: *const u8,
    key_len: usize,
    mods: u8,
    out_action: *mut u8,
) -> KodStatus {
    // SAFETY: forwarded.
    let key = try_status!(unsafe { read_str(key, key_len) });
    let chord = try_status!(chord(key, mods));
    // SAFETY: forwarded caller contract.
    unsafe {
        with_ux(h, |u| {
            write_out(
                out_action,
                u.state.action_for(&chord).map_or(255, Action::tag),
            )
        })
    }
}

/// Restores the default shortcuts.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_reset_shortcuts(h: *mut KodUx, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, UxCommand::ResetShortcuts, out_code) }
}

/// Completes the current tutorial step (`step` must be it).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_complete_step(
    h: *mut KodUx,
    step: u8,
    out_code: *mut u32,
) -> KodStatus {
    let step = try_status!(tag(Step::from_tag(step), "step 0 to 5"));
    // SAFETY: forwarded.
    unsafe { run(h, UxCommand::CompleteStep(step), out_code) }
}

/// Skips (finishes) the tutorial.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_skip_tutorial(h: *mut KodUx, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, UxCommand::SkipTutorial, out_code) }
}

/// Starts the tutorial again.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_restart_tutorial(h: *mut KodUx, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { run(h, UxCommand::RestartTutorial, out_code) }
}

/// Adds a notification (kept only when its category is on). `date` is
/// `year * 10000 + month * 100 + day` (astronomical year).
///
/// # Safety
/// `h` live handle; `text` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_notify(
    h: *mut KodUx,
    category: u8,
    text: *const u8,
    len: usize,
    date: i64,
    out_code: *mut u32,
) -> KodStatus {
    let category = try_status!(tag(Category::from_tag(category), "category 0 to 3"));
    // SAFETY: forwarded.
    let text = try_status!(unsafe { read_str(text, len) });
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            UxCommand::Notify {
                category,
                text,
                date,
            },
            out_code,
        )
    }
}

/// Marks a notification read (`id` 0: all).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_mark_read(h: *mut KodUx, id: u32, out_code: *mut u32) -> KodStatus {
    let c = if id == 0 {
        UxCommand::MarkAllRead
    } else {
        UxCommand::MarkRead(id)
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code) }
}

/// Removes a notification (`id` 0: all).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_dismiss(h: *mut KodUx, id: u32, out_code: *mut u32) -> KodStatus {
    let c = if id == 0 {
        UxCommand::ClearNotifications
    } else {
        UxCommand::Dismiss(id)
    };
    // SAFETY: forwarded.
    unsafe { run(h, c, out_code) }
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

fn view_json(s: &UxState) -> String {
    let p = &s.prefs;
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"locale\":\"{}\",\"width\":{},\"height\":{},\"ui_scale\":{},\"color_mode\":{},\"density\":{},\"tutorial\":{},\"tooltips\":{},\"notify\":[",
        match p.locale {
            Locale::De => "de",
            Locale::En => "en",
        },
        p.resolution.0,
        p.resolution.1,
        p.ui_scale,
        p.color_mode.tag(),
        p.density.tag(),
        p.tutorial,
        p.tooltips,
    );
    for (i, c) in Category::ALL.iter().enumerate() {
        let _ = write!(
            o,
            "{}{}",
            if i > 0 { "," } else { "" },
            p.notify.get(c).copied().unwrap_or(true)
        );
    }
    o.push_str("],\"volume\":[");
    for (i, c) in Channel::ALL.iter().enumerate() {
        let _ = write!(
            o,
            "{}{}",
            if i > 0 { "," } else { "" },
            p.volume.get(c).copied().unwrap_or(0)
        );
    }
    let _ = write!(
        o,
        "],\"frame_cap\":{},\"map_detail\":{},\"shortcuts\":[",
        p.frame_cap,
        p.map_detail.tag()
    );
    for (i, (a, c)) in s.shortcuts.iter().enumerate() {
        let _ = write!(
            o,
            "{}{{\"action\":{},\"key\":",
            if i > 0 { "," } else { "" },
            a.tag()
        );
        json_str(&mut o, &c.key);
        let _ = write!(
            o,
            ",\"mods\":{}}}",
            u8::from(c.ctrl) | u8::from(c.shift) << 1 | u8::from(c.alt) << 2
        );
    }
    let _ = write!(
        o,
        "],\"step\":{},\"steps_done\":{},\"steps\":{},\"unread\":{},\"notifications\":[",
        s.current_step().map_or(-1, |st| i32::from(st.tag())),
        s.done.len(),
        Step::ALL.len(),
        s.unread()
    );
    for (i, n) in s.notifications.iter().enumerate() {
        let _ = write!(
            o,
            "{}{{\"id\":{},\"category\":{},\"date\":{},\"read\":{},\"text\":",
            if i > 0 { "," } else { "" },
            n.id,
            n.category.tag(),
            n.date,
            n.read
        );
        json_str(&mut o, &n.text);
        o.push('}');
    }
    o.push_str("]}");
    o
}

/// JSON view of the state (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_view_json(
    h: *mut KodUx,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_ux(h, |u| {
            copy_out(view_json(&u.state).as_bytes(), buf, cap, out_len)
        })
    }
}

fn sim(state: UxState) -> Simulation<UxDomain> {
    Simulation::new(0, SimDate::new_year(2026).expect("valid"), state)
}

/// Writes the state (schema `kod.ux` 1, checksummed save file).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_save(
    h: *mut KodUx,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe {
        with_ux(h, |u| {
            copy_out(&SaveFile::write(&sim(u.state.clone())), buf, cap, out_len)
        })
    }
}

/// Restores a state written by `kod_ux_save` (invariants checked).
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ux_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodUx,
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
        match SaveFile::load::<UxDomain>(bytes) {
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
