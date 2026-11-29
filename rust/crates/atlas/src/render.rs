//! High-resolution map rendering straight from the atlas polygons (#86).
//!
//! The simulation keeps its coarse [`crate::raster`] grid; the map shown to
//! the player is drawn from the border polygons at any resolution. Pixels are
//! equirectangular, row 0 at the north (90°), column 0 at 180° W. A pixel
//! belongs to a territory when its centre lies inside it (even-odd rule over
//! the exterior and its holes). Everything is exact integer arithmetic, so the
//! image is identical on every platform.

use kod_scenario::atlas::PolityId;

use crate::atlas::YearState;
use crate::geometry::{MAX_LAT, MAX_LON, MultiPolygon, Point, Polygon};
use crate::model::{BorderVersion, Layer};

/// Largest supported image side (pixels).
pub const MAX_SIDE: u32 = 16_384;

/// Pixel x of the first pixel whose centre is `>= lon` (may be outside 0..w).
fn first_col_at_or_after(lon: i64, w: i64) -> i64 {
    // centre(x) = -MAX_LON + (2x + 1) * MAX_LON / w  >=  lon
    // <=> x >= ((lon + MAX_LON) * w - MAX_LON) / (2 * MAX_LON)
    let num = (lon + i64::from(MAX_LON)) * w - i64::from(MAX_LON);
    let den = 2 * i64::from(MAX_LON);
    num.div_euclid(den) + i64::from(num.rem_euclid(den) != 0)
}

/// Latitude of the centre of image row `y` (row 0 = north).
fn row_lat(y: i64, h: i64) -> i64 {
    i64::from(MAX_LAT) - (2 * y + 1) * i64::from(MAX_LAT) / h
}

fn bbox(poly: &Polygon) -> (Point, Point) {
    let mut lo = Point::new(i32::MAX, i32::MAX);
    let mut hi = Point::new(i32::MIN, i32::MIN);
    for p in &poly.exterior.0 {
        lo = Point::new(lo.lon.min(p.lon), lo.lat.min(p.lat));
        hi = Point::new(hi.lon.max(p.lon), hi.lat.max(p.lat));
    }
    (lo, hi)
}

/// Calls `fill(row, col_start, col_end_exclusive)` for every span of pixels
/// whose centre lies inside `poly`.
fn scan_polygon(poly: &Polygon, w: i64, h: i64, mut fill: impl FnMut(usize, usize, usize)) {
    let (lo, hi) = bbox(poly);
    // Rows whose centre latitude lies within the bbox.
    let lat_to_row_min = |lat: i64| {
        ((i64::from(MAX_LAT) - lat) * h - i64::from(MAX_LAT)).div_euclid(2 * i64::from(MAX_LAT))
    };
    let y0 = lat_to_row_min(i64::from(hi.lat)).clamp(0, h - 1);
    let y1 = (lat_to_row_min(i64::from(lo.lat)) + 1).clamp(0, h - 1);
    let mut xs: Vec<i64> = Vec::new();
    for y in y0..=y1 {
        let lat = row_lat(y, h);
        xs.clear();
        for ring in std::iter::once(&poly.exterior).chain(poly.holes.iter()) {
            for e in ring.0.windows(2) {
                let (a, b) = (e[0], e[1]);
                let (alat, blat) = (i64::from(a.lat), i64::from(b.lat));
                // Half-open rule: count edges crossing the line exactly once.
                if (alat > lat) != (blat > lat) {
                    let (alon, blon) = (i64::from(a.lon), i64::from(b.lon));
                    // lon = alon + (lat - alat) * (blon - alon) / (blat - alat), floored.
                    let num = (lat - alat) * (blon - alon);
                    let den = blat - alat;
                    xs.push(alon + num.div_euclid(den));
                }
            }
        }
        xs.sort_unstable();
        for &[x0, x1] in xs.as_chunks::<2>().0 {
            let c0 = first_col_at_or_after(x0, w).clamp(0, w);
            let c1 = first_col_at_or_after(x1, w).clamp(0, w);
            if c1 > c0 {
                fill(y as usize, c0 as usize, c1 as usize);
            }
        }
    }
}

/// Renders territories into a `width` × `height` id image (row-major, row 0
/// north). Each pixel holds the polity id (0 = none). Where territories of the
/// same layer overlap, the lowest polity id wins (as in [`crate::raster`]).
pub fn render_ids<'a>(
    borders: impl IntoIterator<Item = &'a BorderVersion>,
    width: u32,
    height: u32,
) -> Vec<u32> {
    let (w, h) = (i64::from(width), i64::from(height));
    let mut ids = vec![0u32; (width as usize) * (height as usize)];
    let mut sorted: Vec<&BorderVersion> = borders.into_iter().collect();
    sorted.sort_by_key(|b| (b.polity, b.id));
    for b in sorted {
        let id = b.polity.get();
        for poly in &b.geometry.0 {
            scan_polygon(poly, w, h, |row, c0, c1| {
                for px in &mut ids[row * width as usize + c0..row * width as usize + c1] {
                    if *px == 0 {
                        *px = id;
                    }
                }
            });
        }
    }
    ids
}

/// Renders one layer of a year state. `None` when the size is invalid.
pub fn render_layer(
    state: &YearState<'_>,
    layer: Layer,
    width: u32,
    height: u32,
) -> Option<Vec<u32>> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    Some(render_ids(
        state.borders.iter().copied().filter(|b| b.layer == layer),
        width,
        height,
    ))
}

/// Renders a plain mask (1 inside any polygon, 0 outside), e.g. a land layer.
pub fn render_mask<'a>(
    polygons: impl IntoIterator<Item = &'a MultiPolygon>,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let (w, h) = (i64::from(width), i64::from(height));
    let mut mask = vec![0u8; (width as usize) * (height as usize)];
    for poly in polygons.into_iter().flat_map(|m| m.0.iter()) {
        scan_polygon(poly, w, h, |row, c0, c1| {
            mask[row * width as usize + c0..row * width as usize + c1].fill(1);
        });
    }
    Some(mask)
}

/// Polity id at pixel (`x`, `y`) of an id image.
pub fn id_at(ids: &[u32], width: u32, x: u32, y: u32) -> Option<PolityId> {
    let v = *ids.get(y as usize * width as usize + x as usize)?;
    (v != 0).then(|| PolityId::new(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{MICRO, Ring};

    fn rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Polygon {
        let p = |x: i32, y: i32| Point::new(x * MICRO, y * MICRO);
        Polygon {
            exterior: Ring(vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1), p(x0, y0)]),
            holes: vec![],
        }
    }

    #[test]
    fn pixel_centres_and_spans() {
        // 360 x 180: one pixel per degree, centres at x.5.
        let mask = render_mask(&[MultiPolygon(vec![rect(0, 0, 10, 10)])], 360, 180).unwrap();
        let count = mask.iter().filter(|&&m| m == 1).count();
        assert_eq!(count, 100, "10 x 10 one-degree pixels");
        // Pixel for lon 0.5, lat 0.5: col 180, row 89.
        assert_eq!(mask[89 * 360 + 180], 1);
        assert_eq!(mask[89 * 360 + 179], 0);
        assert_eq!(mask[90 * 360 + 180], 0, "lat -0.5 is outside");
    }

    #[test]
    fn holes_are_left_out() {
        let mut poly = rect(0, 0, 10, 10);
        poly.holes.push(rect(4, 4, 6, 6).exterior);
        let mask = render_mask(&[MultiPolygon(vec![poly])], 360, 180).unwrap();
        assert_eq!(mask.iter().filter(|&&m| m == 1).count(), 96);
    }

    #[test]
    fn whole_world_and_bounds() {
        let mask = render_mask(&[MultiPolygon(vec![rect(-180, -90, 180, 90)])], 64, 32).unwrap();
        assert!(mask.iter().all(|&m| m == 1));
        assert!(render_mask(&[] as &[MultiPolygon], 0, 10).is_none());
        assert!(render_mask(&[] as &[MultiPolygon], MAX_SIDE + 1, 10).is_none());
    }

    #[test]
    fn rendering_is_resolution_consistent() {
        // Doubling the resolution quadruples the covered pixel count (axis-aligned shape).
        let shape = [MultiPolygon(vec![rect(-30, -20, 50, 40)])];
        let a = render_mask(&shape, 360, 180)
            .unwrap()
            .iter()
            .filter(|&&m| m == 1)
            .count();
        let b = render_mask(&shape, 720, 360)
            .unwrap()
            .iter()
            .filter(|&&m| m == 1)
            .count();
        assert_eq!(b, 4 * a);
    }
}
