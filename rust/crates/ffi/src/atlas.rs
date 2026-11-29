//! F-02 historical atlas over the C ABI (`kod_atlas_*`, #12).
//!
//! The game loads the shipped atlas file (`Content/Atlas/*.koda`) once,
//! then asks for the raster of a year. Cells are returned as a flat array of
//! [`KodAtlasCell`] in grid order (`id = row * cols + col`, row 0 = south),
//! polity names and provenance as a JSON snapshot. Nothing is interpolated:
//! years without data come back with `coverage != KOD_ATLAS_COVERED`.

use std::fmt::Write as _;

use kod_atlas::raster::{CellGrid, rasterize};
use kod_atlas::{Atlas, Coverage, Layer};
use kod_core::codec::Decode;

use super::{KodHash128, KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque atlas handle (immutable after loading; may be shared read-only).
pub struct KodAtlas {
    pub(crate) atlas: Atlas,
}

/// Coverage: at least one de facto border, no declared gap.
pub const KOD_ATLAS_COVERED: u32 = 0;
/// Coverage: a gap is declared for the year.
pub const KOD_ATLAS_GAP: u32 = 1;
/// Coverage: no data and no declared gap.
pub const KOD_ATLAS_UNDECLARED: u32 = 2;

/// Cell flag: at least one contributing border is uncertain (hatched).
pub const KOD_ATLAS_CELL_UNCERTAIN: u8 = 1;
/// Cell flag: the cell has at least one de jure claimant.
pub const KOD_ATLAS_CELL_CLAIMED: u8 = 2;
/// Cell flag: several de facto borders overlap here (reported conflict).
pub const KOD_ATLAS_CELL_CONFLICT: u8 = 4;

/// Summary of an atlas file.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KodAtlasInfo {
    /// Content checksum.
    pub checksum: KodHash128,
    /// Polity assertions.
    pub assertions: u32,
    /// Border versions.
    pub borders: u32,
    /// Sources in the manifest.
    pub sources: u32,
}

/// One raster cell of a year.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KodAtlasCell {
    /// De facto ruler (polity id), 0 = none.
    pub de_facto: u32,
    /// First de jure claimant (lowest polity id), 0 = none.
    pub de_jure: u32,
    /// `KOD_ATLAS_CELL_*` flags.
    pub flags: u8,
}

/// Summary of one rasterised year.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KodAtlasYear {
    /// `KOD_ATLAS_COVERED`, `KOD_ATLAS_GAP` or `KOD_ATLAS_UNDECLARED`.
    pub coverage: u32,
    /// Polities valid in the year.
    pub polities: u32,
    /// Cells with a de facto ruler.
    pub owned_cells: u32,
    /// Cells with overlapping de facto borders.
    pub conflict_cells: u32,
}

/// # Safety
/// `h` null or live handle.
unsafe fn with_atlas(h: *const KodAtlas, body: impl FnOnce(&Atlas) -> KodStatus) -> KodStatus {
    if h.is_null() {
        set_error("null atlas handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a live handle; the atlas is never mutated.
    let atlas = unsafe { &(*h).atlas };
    guard(|| body(atlas))
}

fn grid(cols: u32, rows: u32) -> Result<CellGrid, KodStatus> {
    CellGrid::new(cols, rows).ok_or_else(|| {
        set_error(format!("invalid grid {cols}x{rows}"));
        KodStatus::InvalidArgument
    })
}

/// Loads an atlas file (canonical `KODA` encoding). All invariants,
/// including the license rules of #57, are verified while loading.
///
/// # Safety
/// `data` valid for `len` bytes; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_open(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodAtlas,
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
        match Atlas::from_canonical_bytes(bytes) {
            Ok(atlas) => {
                let h = Box::into_raw(Box::new(KodAtlas { atlas }));
                // SAFETY: checked non-null.
                unsafe { write_out(out, h) }
            }
            Err(e) => {
                set_error(format!("invalid atlas: {e}"));
                KodStatus::InvalidSave
            }
        }
    })
}

/// Releases an atlas handle. Null is ignored.
///
/// # Safety
/// `h` null or a live handle not used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_destroy(h: *mut KodAtlas) {
    if !h.is_null() {
        // SAFETY: handle created by `kod_atlas_open`, released once.
        drop(unsafe { Box::from_raw(h) });
    }
}

/// Summary of the loaded atlas.
///
/// # Safety
/// `h` live handle; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_info(h: *const KodAtlas, out: *mut KodAtlasInfo) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            let v = a.checksum().0;
            let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
            write_out(
                out,
                KodAtlasInfo {
                    checksum: KodHash128 {
                        lo: v as u64,
                        hi: (v >> 64) as u64,
                    },
                    assertions: count(a.polities().len()),
                    borders: count(a.borders().len()),
                    sources: count(a.manifest().sources.len()),
                },
            )
        })
    }
}

/// Rasterises `year` onto a `cols` x `rows` grid. `cells` must hold
/// `cols * rows` entries (two-call pattern: `out_count` receives the size).
///
/// # Safety
/// `h` live handle; `cells` null or valid for `cap` entries; `out_count` and
/// `out_year` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_raster(
    h: *const KodAtlas,
    year: i32,
    cols: u32,
    rows: u32,
    cells: *mut KodAtlasCell,
    cap: usize,
    out_count: *mut usize,
    out_year: *mut KodAtlasYear,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            let g = match grid(cols, rows) {
                Ok(g) => g,
                Err(s) => return s,
            };
            if out_count.is_null() || out_year.is_null() {
                set_error("null output pointer");
                return KodStatus::NullPointer;
            }
            let n = g.len() as usize;
            out_count.write(n);
            if cells.is_null() || cap < n {
                set_error(format!("buffer too small: need {n} cells"));
                return KodStatus::BufferTooSmall;
            }
            let state = a.state_at(year);
            let raster = rasterize(&state, g);
            let out = std::slice::from_raw_parts_mut(cells, n);
            let mut conflict = vec![false; n];
            for (id, _) in &raster.report.de_facto_conflicts {
                conflict[*id as usize] = true;
            }
            for (dst, c) in out.iter_mut().zip(&raster.cells) {
                let mut flags = 0;
                if c.uncertain {
                    flags |= KOD_ATLAS_CELL_UNCERTAIN;
                }
                if !c.de_jure.is_empty() {
                    flags |= KOD_ATLAS_CELL_CLAIMED;
                }
                if conflict[c.id as usize] {
                    flags |= KOD_ATLAS_CELL_CONFLICT;
                }
                *dst = KodAtlasCell {
                    de_facto: c.de_facto.map_or(0, |p| p.get()),
                    de_jure: c.de_jure.first().map_or(0, |p| p.get()),
                    flags,
                };
            }
            let coverage = match state.coverage {
                Coverage::Covered => KOD_ATLAS_COVERED,
                Coverage::Gap(_) => KOD_ATLAS_GAP,
                Coverage::Undeclared => KOD_ATLAS_UNDECLARED,
            };
            out_year.write(KodAtlasYear {
                coverage,
                polities: state.polities.len() as u32,
                owned_cells: raster.cells.iter().filter(|c| c.de_facto.is_some()).count() as u32,
                conflict_cells: raster.report.de_facto_conflicts.len() as u32,
            });
            KodStatus::Ok
        })
    }
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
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

/// JSON snapshot of `year` for the UI: coverage, gap reason, polities with
/// name, layer and provenance, and the source credits (attribution).
///
/// ```json
/// {"year":476,"coverage":"covered","gap":null,
///  "polities":[{"id":1,"name":"…","layer":"de_facto","source":"A","record":"feature-12","license":"CC-BY-4.0"}],
///  "sources":[{"id":"A","name":"…","version":"…","attribution":"…"}]}
/// ```
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap` bytes; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_year_json(
    h: *const KodAtlas,
    year: i32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            let state = a.state_at(year);
            let mut j = String::new();
            let _ = write!(j, "{{\"year\":{year},\"coverage\":");
            match state.coverage {
                Coverage::Covered => j.push_str("\"covered\",\"gap\":null"),
                Coverage::Gap(g) => {
                    j.push_str("\"gap\",\"gap\":");
                    json_str(&mut j, &g.reason);
                }
                Coverage::Undeclared => j.push_str("\"undeclared\",\"gap\":null"),
            }
            j.push_str(",\"polities\":[");
            for (i, p) in state.polities.iter().enumerate() {
                if i > 0 {
                    j.push(',');
                }
                let layer =
                    state
                        .borders
                        .iter()
                        .find(|b| b.polity == p.polity)
                        .map_or("none", |b| match b.layer {
                            Layer::DeFacto => "de_facto",
                            Layer::DeJure => "de_jure",
                        });
                let _ = write!(j, "{{\"id\":{},\"name\":", p.polity.get());
                json_str(&mut j, &p.name);
                let _ = write!(j, ",\"layer\":\"{layer}\",\"source\":");
                json_str(&mut j, &p.source.source);
                j.push_str(",\"record\":");
                json_str(&mut j, &p.source.record);
                j.push_str(",\"license\":");
                json_str(&mut j, &p.source.license);
                j.push('}');
            }
            j.push_str("],\"sources\":[");
            for (i, s) in a.manifest().sources.iter().enumerate() {
                if i > 0 {
                    j.push(',');
                }
                j.push_str("{\"id\":");
                json_str(&mut j, &s.id);
                j.push_str(",\"name\":");
                json_str(&mut j, &s.name);
                j.push_str(",\"version\":");
                json_str(&mut j, &s.version);
                j.push_str(",\"attribution\":");
                json_str(&mut j, &s.attribution);
                j.push('}');
            }
            j.push_str("]}");
            copy_out(j.as_bytes(), buf, cap, out_len)
        })
    }
}

/// Layer selector for [`kod_atlas_render`]: de facto (Herrschaft).
pub const KOD_ATLAS_LAYER_DE_FACTO: u32 = 0;
/// Layer selector for [`kod_atlas_render`]: de jure (Anspruch).
pub const KOD_ATLAS_LAYER_DE_JURE: u32 = 1;

/// High-resolution map image of `year` straight from the border polygons
/// (#86): `width` × `height` polity ids (u32, 0 = none), row-major, row 0 at
/// 90° N, column 0 at 180° W; pixel centres are sampled. Two-call pattern.
///
/// # Safety
/// `h` live handle; `ids` null or valid for `cap` entries; `out_count` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_render(
    h: *const KodAtlas,
    year: i32,
    layer: u32,
    width: u32,
    height: u32,
    ids: *mut u32,
    cap: usize,
    out_count: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            let layer = match layer {
                KOD_ATLAS_LAYER_DE_FACTO => Layer::DeFacto,
                KOD_ATLAS_LAYER_DE_JURE => Layer::DeJure,
                _ => {
                    set_error("unknown layer");
                    return KodStatus::InvalidArgument;
                }
            };
            if out_count.is_null() {
                set_error("null out_count");
                return KodStatus::NullPointer;
            }
            if width == 0
                || height == 0
                || width > kod_atlas::render::MAX_SIDE
                || height > kod_atlas::render::MAX_SIDE
            {
                set_error(format!("invalid image size {width}x{height}"));
                return KodStatus::InvalidArgument;
            }
            let n = width as usize * height as usize;
            out_count.write(n);
            if ids.is_null() || cap < n {
                set_error(format!("buffer too small: need {n} pixels"));
                return KodStatus::BufferTooSmall;
            }
            let state = a.state_at(year);
            let img = kod_atlas::render::render_layer(&state, layer, width, height)
                .expect("size checked");
            std::ptr::copy_nonoverlapping(img.as_ptr(), ids, n);
            KodStatus::Ok
        })
    }
}

/// Zoom LOD (F-03): a `width` × `height` cut of the [`kod_atlas_render`]
/// image a virtual `full_width` × `full_height` world image would give,
/// starting at pixel (`x0`, `y0`). Columns wrap around the antimeridian when
/// `x0 + width > full_width`; rows never wrap. `full_*` up to 2^20, the cut up
/// to 16384 per side. Pixels are identical to the full image. Two-call pattern.
///
/// # Safety
/// `h` live handle; `ids` null or valid for `cap` entries; `out_count` valid.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kod_atlas_render_window(
    h: *const KodAtlas,
    year: i32,
    layer: u32,
    full_width: u32,
    full_height: u32,
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
    ids: *mut u32,
    cap: usize,
    out_count: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            let layer = match layer {
                KOD_ATLAS_LAYER_DE_FACTO => Layer::DeFacto,
                KOD_ATLAS_LAYER_DE_JURE => Layer::DeJure,
                _ => {
                    set_error("unknown layer");
                    return KodStatus::InvalidArgument;
                }
            };
            if out_count.is_null() {
                set_error("null out_count");
                return KodStatus::NullPointer;
            }
            let win = kod_atlas::render::Window {
                full_w: full_width,
                full_h: full_height,
                x0,
                y0,
                w: width,
                h: height,
            };
            if !win.is_valid() {
                set_error(format!("invalid window {win:?}"));
                return KodStatus::InvalidArgument;
            }
            let n = width as usize * height as usize;
            out_count.write(n);
            if ids.is_null() || cap < n {
                set_error(format!("buffer too small: need {n} pixels"));
                return KodStatus::BufferTooSmall;
            }
            let state = a.state_at(year);
            let img =
                kod_atlas::render::render_layer_window(&state, layer, win).expect("window checked");
            std::ptr::copy_nonoverlapping(img.as_ptr(), ids, n);
            KodStatus::Ok
        })
    }
}

/// Land mask cut for zoom LOD, same window rules as [`kod_atlas_render_window`]
/// and same values as [`kod_atlas_render_land`]. Two-call pattern.
///
/// # Safety
/// `h` live handle; `mask` null or valid for `cap` bytes; `out_count` valid.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kod_atlas_render_land_window(
    h: *const KodAtlas,
    full_width: u32,
    full_height: u32,
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
    mask: *mut u8,
    cap: usize,
    out_count: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            if out_count.is_null() {
                set_error("null out_count");
                return KodStatus::NullPointer;
            }
            let win = kod_atlas::render::Window {
                full_w: full_width,
                full_h: full_height,
                x0,
                y0,
                w: width,
                h: height,
            };
            let Some(img) =
                kod_atlas::render::render_mask_window(a.basemap().iter().map(|f| &f.geometry), win)
            else {
                set_error(format!("invalid window {win:?}"));
                return KodStatus::InvalidArgument;
            };
            out_count.write(img.len());
            if mask.is_null() || cap < img.len() {
                set_error(format!("buffer too small: need {} bytes", img.len()));
                return KodStatus::BufferTooSmall;
            }
            std::ptr::copy_nonoverlapping(img.as_ptr(), mask, img.len());
            KodStatus::Ok
        })
    }
}

/// Land mask of the basemap (#87): `width` × `height` bytes, 1 = land,
/// 0 = sea, same layout as [`kod_atlas_render`]. All zero when the atlas has
/// no basemap. Two-call pattern.
///
/// # Safety
/// `h` live handle; `mask` null or valid for `cap` bytes; `out_count` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_atlas_render_land(
    h: *const KodAtlas,
    width: u32,
    height: u32,
    mask: *mut u8,
    cap: usize,
    out_count: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_atlas(h, |a| {
            if out_count.is_null() {
                set_error("null out_count");
                return KodStatus::NullPointer;
            }
            let polys: Vec<kod_atlas::MultiPolygon> =
                a.basemap().iter().map(|f| f.geometry.clone()).collect();
            let Some(img) = kod_atlas::render::render_mask(&polys, width, height) else {
                set_error(format!("invalid image size {width}x{height}"));
                return KodStatus::InvalidArgument;
            };
            out_count.write(img.len());
            if mask.is_null() || cap < img.len() {
                set_error(format!("buffer too small: need {} bytes", img.len()));
                return KodStatus::BufferTooSmall;
            }
            std::ptr::copy_nonoverlapping(img.as_ptr(), mask, img.len());
            KodStatus::Ok
        })
    }
}
