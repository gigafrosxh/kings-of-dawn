//! F-02 acceptance check: reference years of the century matrix
//! (`docs/HISTORICAL_ATLAS.md`) plus the current year.

use std::fmt;

use crate::atlas::{Atlas, Coverage};
use crate::raster::{CellGrid, rasterize};

/// Reference years (astronomical): 100 BC (= -99), AD 1, 101, ..., 2001, plus 2024.
pub fn reference_years(current_year: i32) -> Vec<i32> {
    let mut years = vec![-99];
    years.extend((0..21).map(|c| 1 + 100 * c));
    years.push(2024);
    if !years.contains(&current_year) {
        years.push(current_year);
    }
    years
}

/// Result for one year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearCheck {
    /// Year (astronomical).
    pub year: i32,
    /// Polity assertions valid in the year.
    pub polities: usize,
    /// De facto border versions valid in the year.
    pub borders: usize,
    /// Polities valid in the year without territory (explicitly missing).
    pub without_territory: usize,
    /// Coverage classification.
    pub coverage: String,
    /// Grid cells with a de facto owner.
    pub owned_cells: usize,
    /// Grid cells claimed de facto by more than one polity (reported overlaps).
    pub conflict_cells: usize,
    /// Failed rules; empty means the year passes.
    pub failures: Vec<String>,
}

impl fmt::Display for YearCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:>5} | {:>4} polities | {:>4} borders | {:>3} w/o territory | {:<10} | {:>5} cells | {:>4} conflicts | {}",
            self.year,
            self.polities,
            self.borders,
            self.without_territory,
            self.coverage,
            self.owned_cells,
            self.conflict_cells,
            if self.failures.is_empty() {
                "PASS".to_string()
            } else {
                format!("FAIL: {}", self.failures.join("; "))
            }
        )
    }
}

/// Checks one year:
/// - every returned object is valid in exactly that year (no interpolation);
/// - every border traces back to a source record and a shippable license;
/// - the year is either covered or a declared gap (missing data is explicit);
/// - polities without territory are counted, never filled in.
pub fn check_year(atlas: &Atlas, year: i32, grid: CellGrid) -> YearCheck {
    let state = atlas.state_at(year);
    let mut failures = Vec::new();
    for p in &state.polities {
        if !p.interval.contains(year) {
            failures.push(format!("{} returned outside its interval", p.polity));
        }
    }
    for b in &state.borders {
        if !b.interval.contains(year) {
            failures.push(format!("{} returned outside its interval", b.id));
        }
        let traced = atlas.provenance(b.id).is_some_and(|r| {
            !r.record.is_empty()
                && atlas
                    .manifest()
                    .get(&r.source)
                    .is_some_and(|s| s.shippable_licenses.contains(&r.license))
        });
        if !traced {
            failures.push(format!("{} has no traceable provenance", b.id));
        }
    }
    let coverage = match state.coverage {
        Coverage::Covered => "covered".to_string(),
        Coverage::Gap(_) => "gap".to_string(),
        Coverage::Undeclared => {
            failures.push("no data and no declared gap".into());
            "UNDECLARED".to_string()
        }
    };
    let without_territory = state
        .polities
        .iter()
        .filter(|p| !state.borders.iter().any(|b| b.polity == p.polity))
        .count();
    let raster = rasterize(&state, grid);
    YearCheck {
        year,
        polities: state.polities.len(),
        borders: state.borders.len(),
        without_territory,
        coverage,
        owned_cells: raster.cells.iter().filter(|c| c.de_facto.is_some()).count(),
        conflict_cells: raster.report.de_facto_conflicts.len(),
        failures,
    }
}

/// Checks all reference years.
pub fn check(atlas: &Atlas, current_year: i32, grid: CellGrid) -> Vec<YearCheck> {
    reference_years(current_year)
        .into_iter()
        .map(|y| check_year(atlas, y, grid))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_two_centuries_plus_current_year() {
        let y = reference_years(2026);
        assert_eq!(y.len(), 24, "22 century years + 2024 + current year");
        assert_eq!(
            (y[0], y[1], y[21], y[22], y[23]),
            (-99, 1, 2001, 2024, 2026)
        );
        assert_eq!(reference_years(2024).len(), 23);
    }
}
