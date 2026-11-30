//! Deterministic seed fixture: an 8 × 4 world with one island, used by tests,
//! the FFI smoke test and the UI smoke test. Synthetic values, no real data.

use crate::model::{Cell, EditMode, GeoState, Terrain};

/// Land mask of the seed world, row 0 first (`#` = land, `.` = sea).
pub const SEED_MAP: [&str; 4] = ["##..##..", "###.####", ".##..#..", "......#."];

/// Builds the seed state: population `100 + 10 × id`, stocks `id`, terrain by column.
pub fn seed_state(mode: EditMode) -> GeoState {
    let mut cells = Vec::new();
    for (row, line) in SEED_MAP.iter().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            let id = (row * 8 + col) as u64;
            cells.push(if ch == '#' {
                let terrain = [
                    Terrain::Plains,
                    Terrain::Hills,
                    Terrain::Forest,
                    Terrain::Mountains,
                ][col % 4];
                Cell::land(100 + 10 * id, id, terrain)
            } else {
                Cell::sea()
            });
        }
    }
    GeoState::new(8, 4, mode, cells).expect("seed grid")
}
