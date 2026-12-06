//! F-06 flags, coats of arms and anthems over the C ABI (`kod_symbol_*`, #16).
//!
//! Symbols cross the ABI in the text form of `kod_symbol::text` (one layer per
//! line). `slot`: 0 = flag, 1 = coat of arms. Commands report the
//! validation result through `out_code` (0 = applied, otherwise
//! `CommandError::code()`); the error text is available via `kod_last_error`.
//! `kod_symbol_render_text` previews an unsaved draft without a handle.

use kod_core::{ActorId, CommandEnvelope, CommandOutcome, SaveFile, SimDate, Simulation};
use kod_symbol::render::rasterize;
use kod_symbol::{
    AnthemMedia, MediaLicense, Slot, SymbolAsset, SymbolCommand, SymbolDomain, SymbolState,
};

use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque symbol-registry handle.
pub struct KodSymbol {
    sim: Simulation<SymbolDomain>,
    sequence: u64,
    poisoned: bool,
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_symbol(
    h: *mut KodSymbol,
    body: impl FnOnce(&mut KodSymbol) -> KodStatus,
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

fn new_handle(sim: Simulation<SymbolDomain>) -> *mut KodSymbol {
    let sequence = sim.last_sequence(ActorId::new(1)).unwrap_or(0);
    Box::into_raw(Box::new(KodSymbol {
        sim,
        sequence,
        poisoned: false,
    }))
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

fn slot_of(slot: u8) -> Result<Slot, KodStatus> {
    match slot {
        0 => Ok(Slot::Flag),
        1 => Ok(Slot::Arms),
        _ => {
            set_error("slot must be 0 (flag) or 1 (coat of arms)");
            Err(KodStatus::InvalidArgument)
        }
    }
}

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

/// Creates an empty registry.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_create(
    abi_version: u32,
    out: *mut *mut KodSymbol,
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
            SymbolState::default(),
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
pub unsafe extern "C" fn kod_symbol_destroy(h: *mut KodSymbol) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(h: *mut KodSymbol, command: SymbolCommand, out_code: *mut u32) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_symbol(h, |s| {
            s.sequence += 1;
            let env = CommandEnvelope {
                actor: ActorId::new(1),
                sequence: s.sequence,
                execute_at: s.sim.next_tick(),
                command,
            };
            if let Err(e) = s.sim.submit(env) {
                set_error(e.to_string());
                return KodStatus::SubmitRejected;
            }
            let report = s.sim.step();
            let code = match crate::own_outcome(&report.commands, s.sequence) {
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

/// Sets a symbol from its text form.
///
/// # Safety
/// `h` live handle; `text` valid for `len`; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_set(
    h: *mut KodSymbol,
    owner: u32,
    slot: u8,
    text: *const u8,
    len: usize,
    out_code: *mut u32,
) -> KodStatus {
    let slot = try_status!(slot_of(slot));
    // SAFETY: forwarded.
    let text = try_status!(unsafe { read_str(text, len) });
    let asset = match kod_symbol::text::parse(&text) {
        Ok(a) => a,
        Err(e) => {
            set_error(e);
            if !out_code.is_null() {
                // SAFETY: caller contract.
                unsafe { write_out(out_code, 3) };
            }
            return KodStatus::Ok;
        }
    };
    // SAFETY: forwarded.
    unsafe { run(h, SymbolCommand::Set(owner, slot, asset), out_code) }
}

/// Imports a sanitised SVG with licence (`license` id, `author`, `source` as UTF-8).
///
/// # Safety
/// Pointers valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_import_svg(
    h: *mut KodSymbol,
    owner: u32,
    slot: u8,
    svg: *const u8,
    svg_len: usize,
    license: *const u8,
    license_len: usize,
    author: *const u8,
    author_len: usize,
    source: *const u8,
    source_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    let slot = try_status!(slot_of(slot));
    // SAFETY: forwarded.
    let (svg, license, author, source) = unsafe {
        (
            try_status!(read_str(svg, svg_len)),
            try_status!(read_str(license, license_len)),
            try_status!(read_str(author, author_len)),
            try_status!(read_str(source, source_len)),
        )
    };
    let license = MediaLicense {
        source,
        author,
        license,
    };
    // SAFETY: forwarded.
    unsafe {
        run(
            h,
            SymbolCommand::ImportSvg(owner, slot, svg, license),
            out_code,
        )
    }
}

/// Sets the anthem (empty `file` clears it).
///
/// # Safety
/// Pointers valid for their lengths; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_set_anthem(
    h: *mut KodSymbol,
    owner: u32,
    title: *const u8,
    title_len: usize,
    file: *const u8,
    file_len: usize,
    license: *const u8,
    license_len: usize,
    author: *const u8,
    author_len: usize,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded.
    let (title, file, license, author) = unsafe {
        (
            try_status!(read_str(title, title_len)),
            try_status!(read_str(file, file_len)),
            try_status!(read_str(license, license_len)),
            try_status!(read_str(author, author_len)),
        )
    };
    let anthem = (!file.is_empty()).then(|| AnthemMedia {
        title,
        file,
        license: MediaLicense {
            source: "eigene Datei".into(),
            author,
            license,
        },
    });
    // SAFETY: forwarded.
    unsafe { run(h, SymbolCommand::SetAnthem(owner, anthem), out_code) }
}

fn asset_of(s: &KodSymbol, owner: u32, slot: Slot) -> Option<SymbolAsset> {
    let e = s.sim.state().emblems.get(&owner)?;
    match slot {
        Slot::Flag => Some(e.flag.clone()),
        Slot::Arms => e.arms.clone(),
    }
}

fn with_asset(
    h: *mut KodSymbol,
    owner: u32,
    slot: u8,
    body: impl FnOnce(&SymbolAsset) -> KodStatus,
) -> KodStatus {
    let slot = try_status!(slot_of(slot));
    // SAFETY: forwarded caller contract of the exported functions.
    unsafe {
        with_symbol(h, |s| match asset_of(s, owner, slot) {
            Some(a) => body(&a),
            None => {
                set_error("no such symbol");
                KodStatus::NotFound
            }
        })
    }
}

/// Text form of a stored symbol (two-call pattern; `NOT_FOUND` when unset).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_get_text(
    h: *mut KodSymbol,
    owner: u32,
    slot: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    with_asset(h, owner, slot, |a| unsafe {
        copy_out(kod_symbol::text::write(a).as_bytes(), buf, cap, out_len)
    })
}

/// SVG export of a stored symbol (two-call pattern).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_export_svg(
    h: *mut KodSymbol,
    owner: u32,
    slot: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    with_asset(h, owner, slot, |a| unsafe {
        copy_out(kod_symbol::svg::export(a).as_bytes(), buf, cap, out_len)
    })
}

/// RGBA preview of a stored symbol, `width × height` (≤ 2048), row 0 at top.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_render(
    h: *mut KodSymbol,
    owner: u32,
    slot: u8,
    width: u32,
    height: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    if width == 0 || height == 0 || width > 2048 || height > 2048 {
        set_error("size must be 1..=2048");
        return KodStatus::InvalidArgument;
    }
    // SAFETY: forwarded.
    with_asset(h, owner, slot, |a| unsafe {
        copy_out(&rasterize(a, width, height), buf, cap, out_len)
    })
}

/// RGBA preview of an unsaved draft in text form (no handle). Invalid drafts
/// return `INVALID_ARGUMENT` with the parse error in `kod_last_error`.
///
/// # Safety
/// `text` valid for `len`; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_render_text(
    text: *const u8,
    len: usize,
    width: u32,
    height: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    guard(|| {
        if width == 0 || height == 0 || width > 2048 || height > 2048 {
            set_error("size must be 1..=2048");
            return KodStatus::InvalidArgument;
        }
        // SAFETY: forwarded.
        let text = try_status!(unsafe { read_str(text, len) });
        match kod_symbol::text::parse(&text) {
            // SAFETY: forwarded.
            Ok(a) => unsafe { copy_out(&rasterize(&a, width, height), buf, cap, out_len) },
            Err(e) => {
                set_error(e);
                KodStatus::InvalidArgument
            }
        }
    })
}

/// Revision of an owner's emblems (0 = none yet); views refresh when it changes.
///
/// # Safety
/// `h` live handle; `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_revision(
    h: *mut KodSymbol,
    owner: u32,
    out: *mut u32,
) -> KodStatus {
    if out.is_null() {
        set_error("null output pointer");
        return KodStatus::NullPointer;
    }
    // SAFETY: forwarded.
    unsafe {
        with_symbol(h, |s| {
            write_out(
                out,
                s.sim.state().emblems.get(&owner).map_or(0, |e| e.revision),
            )
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.symbol`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_save(
    h: *mut KodSymbol,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded.
    unsafe { with_symbol(h, |s| copy_out(&SaveFile::write(&s.sim), buf, cap, out_len)) }
}

/// Restores a registry; every stored symbol is validated again.
///
/// # Safety
/// `data` valid for `len`; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_symbol_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodSymbol,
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
        match SaveFile::load::<SymbolDomain>(bytes).map(crate::settled) {
            Ok(sim)
                if sim.queued() == 0
                    && sim.state().emblems.values().all(|e| {
                        e.flag.validate().is_ok()
                            && e.arms.as_ref().is_none_or(|a| a.validate().is_ok())
                    }) =>
            {
                // SAFETY: checked non-null.
                unsafe { write_out(out, new_handle(sim)) }
            }
            Ok(_) => {
                set_error("save contains invalid symbols");
                KodStatus::InvalidSave
            }
            Err(e) => {
                set_error(e.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
