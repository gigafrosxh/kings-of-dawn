//! Raster preview (RGBA, row 0 at top) from primitives. Only `+ - * /` and
//! `sqrt` are used, which IEEE 754 defines exactly, so the preview is the same
//! on every platform.

use crate::model::{Primitive, Rgb, ShieldShape, SymbolAsset};

/// Maximum preview side in pixels.
pub const MAX_SIDE: u32 = 2048;

/// Shield outline as polygon in ‰ space (shared by raster mask and SVG clip path).
pub fn shield_outline(shape: ShieldShape) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    let arc = |pts: &mut Vec<(f64, f64)>, top: f64| {
        // Lower half-ellipse from right to left between y = top and 1000.
        for i in 0..=32 {
            let t = f64::from(i) / 32.0; // 0..1 from right edge to left edge
            let x = 1000.0 - 1000.0 * t;
            let u = (x - 500.0) / 500.0;
            pts.push((x, top + (1000.0 - top) * (1.0 - u * u).sqrt()));
        }
    };
    match shape {
        ShieldShape::Heater => pts.extend([
            (0.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 600.0),
            (500.0, 1000.0),
            (0.0, 600.0),
        ]),
        ShieldShape::French => {
            pts.extend([(0.0, 0.0), (1000.0, 0.0), (1000.0, 750.0)]);
            arc(&mut pts, 750.0);
        }
        ShieldShape::Swiss => {
            pts.extend([(0.0, 0.0), (1000.0, 0.0), (1000.0, 850.0)]);
            arc(&mut pts, 850.0);
        }
        ShieldShape::Round => {
            // Upper half left to right, then lower half right to left (sqrt only, no trig).
            for i in 0..=32 {
                let x = 1000.0 * f64::from(i) / 32.0;
                let u = (x - 500.0) / 500.0;
                pts.push((x, 500.0 - 500.0 * (1.0 - u * u).sqrt()));
            }
            arc(&mut pts, 500.0);
        }
        ShieldShape::Lozenge => {
            pts.extend([(500.0, 0.0), (1000.0, 500.0), (500.0, 1000.0), (0.0, 500.0)])
        }
    }
    pts
}

fn in_polygon(pts: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut j = pts.len().wrapping_sub(1);
    for i in 0..pts.len() {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn contains(p: &Primitive, x: f64, y: f64) -> Option<Rgb> {
    match p {
        Primitive::Polygon(pts, c) => in_polygon(pts, x, y).then_some(*c),
        Primitive::Ellipse((cx, cy), (rx, ry), c) => {
            let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
            (dx * dx + dy * dy <= 1.0).then_some(*c)
        }
    }
}

/// Rasterises primitives (top-most wins) with an optional clip outline; RGBA bytes.
pub fn rasterize_primitives(
    prims: &[Primitive],
    clip: Option<&[(f64, f64)]>,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let (w, h) = (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE));
    let mut out = vec![0u8; (w * h * 4) as usize];
    for py in 0..h {
        let y = (f64::from(py) + 0.5) * 1000.0 / f64::from(h);
        for px in 0..w {
            let x = (f64::from(px) + 0.5) * 1000.0 / f64::from(w);
            if clip.is_some_and(|c| !in_polygon(c, x, y)) {
                continue;
            }
            if let Some(c) = prims.iter().rev().find_map(|p| contains(p, x, y)) {
                let i = ((py * w + px) * 4) as usize;
                out[i..i + 4].copy_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
            }
        }
    }
    out
}

/// Preview of a symbol at `width × height` pixels (transparent outside the shield).
pub fn rasterize(asset: &SymbolAsset, width: u32, height: u32) -> Vec<u8> {
    let clip = asset.shield.map(shield_outline);
    rasterize_primitives(&asset.primitives(), clip.as_deref(), width, height)
}
