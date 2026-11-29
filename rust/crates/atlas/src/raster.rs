//! Rasterisation of a year state onto the map's spatial cells.
//!
//! The grid is equirectangular over lon `[-180°, 180°)` and lat `[-90°, 90°)`.
//! Cell ids are row-major like the map prototype (#9/#60):
//! `id = row * cols + col`, column 0 at -180° (west), row 0 at -90° (south).
//! A cell belongs to a border version when its centre lies strictly inside
//! the territory. Everything that cannot be decided cleanly is reported in
//! [`RasterReport`] instead of being resolved silently.

use kod_scenario::atlas::PolityId;

use crate::atlas::{Coverage, YearState};
use crate::geometry::{MAX_LAT, MAX_LON, MultiPolygon, Point};
use crate::model::{BorderId, Certainty, Layer};

/// An equirectangular cell grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellGrid {
    cols: u32,
    rows: u32,
}

impl CellGrid {
    /// Creates a grid; `None` unless both sides are in `1..=36_000` and divide
    /// 360° / 180° into whole micro-degree cells.
    pub fn new(cols: u32, rows: u32) -> Option<Self> {
        let ok = |n: u32, span: i32| (1..=36_000).contains(&n) && (span * 2) % n as i32 == 0;
        (ok(cols, MAX_LON) && ok(rows, MAX_LAT)).then_some(Self { cols, rows })
    }

    /// Number of columns.
    pub const fn cols(self) -> u32 {
        self.cols
    }

    /// Number of rows.
    pub const fn rows(self) -> u32 {
        self.rows
    }

    /// Number of cells.
    pub const fn len(self) -> u32 {
        self.cols * self.rows
    }

    /// Always `false`; a grid has at least one cell.
    pub const fn is_empty(self) -> bool {
        false
    }

    fn cell_lon(self) -> i32 {
        2 * MAX_LON / self.cols as i32
    }

    fn cell_lat(self) -> i32 {
        2 * MAX_LAT / self.rows as i32
    }

    /// Centre of cell `id` (rounded down to whole micro-degrees).
    pub fn center(self, id: u32) -> Option<Point> {
        if id >= self.len() {
            return None;
        }
        let (col, row) = ((id % self.cols) as i32, (id / self.cols) as i32);
        Some(Point::new(
            -MAX_LON + col * self.cell_lon() + self.cell_lon() / 2,
            -MAX_LAT + row * self.cell_lat() + self.cell_lat() / 2,
        ))
    }

    /// Cell containing `p`; the east (180°) and north (90°) edges belong to the last cell.
    pub fn cell_at(self, p: Point) -> Option<u32> {
        if p.lon.abs() > MAX_LON || p.lat.abs() > MAX_LAT {
            return None;
        }
        let col = ((p.lon + MAX_LON) / self.cell_lon()).min(self.cols as i32 - 1) as u32;
        let row = ((p.lat + MAX_LAT) / self.cell_lat()).min(self.rows as i32 - 1) as u32;
        Some(row * self.cols + col)
    }
}

/// Owner of one cell in one year.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpatialCell {
    /// Cell id in the grid.
    pub id: u32,
    /// De facto ruler (Herrschaft), if any.
    pub de_facto: Option<PolityId>,
    /// De jure claimants (Anspruch), sorted; claims may overlap.
    pub de_jure: Vec<PolityId>,
    /// At least one contributing border is uncertain (render hatched).
    pub uncertain: bool,
    /// Border version that set `de_facto` (provenance).
    pub de_facto_border: Option<BorderId>,
}

/// Everything rasterisation could not decide cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RasterReport {
    /// Cells claimed de facto by more than one border version (all ids listed);
    /// the lowest polity id is kept so the result stays deterministic.
    pub de_facto_conflicts: Vec<(u32, Vec<BorderId>)>,
    /// Whether the year itself lies in a declared gap or has no data.
    pub year_gap: bool,
}

/// Raster of one year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearRaster {
    /// Year (astronomical).
    pub year: i32,
    /// One entry per cell id, `cells[i].id == i`.
    pub cells: Vec<SpatialCell>,
    /// Unresolved findings.
    pub report: RasterReport,
}

struct Bbox {
    min: Point,
    max: Point,
}

fn bbox(g: &MultiPolygon) -> Bbox {
    let mut min = Point::new(i32::MAX, i32::MAX);
    let mut max = Point::new(i32::MIN, i32::MIN);
    for p in g.0.iter().flat_map(|poly| poly.exterior.0.iter()) {
        min = Point::new(min.lon.min(p.lon), min.lat.min(p.lat));
        max = Point::new(max.lon.max(p.lon), max.lat.max(p.lat));
    }
    Bbox { min, max }
}

fn contains(g: &MultiPolygon, p: Point) -> bool {
    g.0.iter().any(|poly| {
        poly.exterior.contains_strictly(p)
            && !poly
                .holes
                .iter()
                .any(|h| h.contains_strictly(p) || h.0.contains(&p))
    })
}

/// Rasterises `state` onto `grid`.
pub fn rasterize(state: &YearState<'_>, grid: CellGrid) -> YearRaster {
    let mut cells: Vec<SpatialCell> = (0..grid.len())
        .map(|id| SpatialCell {
            id,
            ..SpatialCell::default()
        })
        .collect();
    let mut claims: Vec<Vec<(PolityId, BorderId)>> = vec![Vec::new(); grid.len() as usize];
    for b in &state.borders {
        let bb = bbox(&b.geometry);
        let (Some(lo), Some(hi)) = (grid.cell_at(bb.min), grid.cell_at(bb.max)) else {
            continue;
        };
        let (c0, c1) = (lo % grid.cols(), hi % grid.cols());
        let (r0, r1) = (lo / grid.cols(), hi / grid.cols());
        for row in r0..=r1 {
            for col in c0..=c1 {
                let id = row * grid.cols() + col;
                let Some(center) = grid.center(id) else {
                    continue;
                };
                if !contains(&b.geometry, center) {
                    continue;
                }
                let cell = &mut cells[id as usize];
                cell.uncertain |= b.certainty == Certainty::Uncertain;
                match b.layer {
                    Layer::DeFacto => claims[id as usize].push((b.polity, b.id)),
                    Layer::DeJure => {
                        if let Err(pos) = cell.de_jure.binary_search(&b.polity) {
                            cell.de_jure.insert(pos, b.polity);
                        }
                    }
                }
            }
        }
    }
    let mut report = RasterReport {
        de_facto_conflicts: Vec::new(),
        year_gap: !matches!(state.coverage, Coverage::Covered),
    };
    for (id, mut c) in claims.into_iter().enumerate() {
        c.sort();
        if let Some(&(polity, border)) = c.first() {
            cells[id].de_facto = Some(polity);
            cells[id].de_facto_border = Some(border);
        }
        if c.len() > 1 {
            report
                .de_facto_conflicts
                .push((id as u32, c.into_iter().map(|(_, b)| b).collect()));
        }
    }
    YearRaster {
        year: state.year,
        cells,
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_ids_are_row_major_from_south_west() {
        let g = CellGrid::new(100, 100).unwrap();
        assert_eq!(g.len(), 10_000);
        assert_eq!(g.cell_at(Point::new(-MAX_LON, -MAX_LAT)), Some(0));
        assert_eq!(g.cell_at(Point::new(MAX_LON, MAX_LAT)), Some(9_999));
        assert_eq!(
            g.cell_at(Point::new(-MAX_LON + 3_600_000, -MAX_LAT)),
            Some(1)
        );
        assert_eq!(
            g.cell_at(Point::new(-MAX_LON, -MAX_LAT + 1_800_000)),
            Some(100)
        );
        for id in [0, 1, 99, 100, 5_050, 9_999] {
            assert_eq!(g.cell_at(g.center(id).unwrap()), Some(id));
        }
        assert_eq!(g.center(10_000), None);
    }

    #[test]
    fn grid_rejects_uneven_sizes() {
        assert!(CellGrid::new(0, 10).is_none());
        assert!(
            CellGrid::new(7, 10).is_none(),
            "360° / 7 is not whole micro-degrees"
        );
        assert!(CellGrid::new(360, 180).is_some());
    }
}
