//! Import: `kod-atlas-import <config.json> <manifest.json> <input.geojson> <output.koda> [report.txt]`
//!
//! Writes the canonical atlas file and prints the import report; the atlas is
//! only written when it passes all invariants.
//!
//! Acceptance: `kod-atlas-import check <atlas.koda> <current-year>` prints the
//! F-02 reference-year check (100x100 grid) and exits 1 if a year fails.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use kod_atlas::Atlas;
use kod_atlas::raster::CellGrid;
use kod_core::codec::{Decode, Encode};

fn import(args: &[String]) -> Result<bool, String> {
    let [config, manifest, input, output, rest @ ..] = args else {
        return Err("usage: kod-atlas-import <config.json> <manifest.json> <input.geojson> <output.koda> [report.txt]\n       kod-atlas-import check <atlas.koda> <current-year>".into());
    };
    let read = |p: &String| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let cfg = kod_atlas_import::config::parse_config(&read(config)?, &read(manifest)?)?;
    let (atlas, report) =
        kod_atlas_import::import::import_geojson(&read(input)?, &cfg).map_err(|e| e.to_string())?;
    std::fs::write(output, atlas.to_canonical_bytes()).map_err(|e| format!("{output}: {e}"))?;
    let text = format!("{report}checksum: {}\n", atlas.checksum());
    if let Some(path) = rest.first() {
        std::fs::write(path, &text).map_err(|e| format!("{path}: {e}"))?;
    }
    print!("{text}");
    Ok(true)
}

fn check(args: &[String]) -> Result<bool, String> {
    let [path, year] = args else {
        return Err("usage: kod-atlas-import check <atlas.koda> <current-year>".into());
    };
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let atlas = Atlas::from_canonical_bytes(&bytes).map_err(|e| format!("{path}: {e}"))?;
    let year: i32 = year.parse().map_err(|_| format!("invalid year {year}"))?;
    let grid = CellGrid::new(100, 100).expect("100x100 grid is valid");
    println!(
        "dataset {} {} checksum {}",
        atlas.dataset_id(),
        atlas.dataset_version(),
        atlas.checksum()
    );
    let results = kod_atlas::acceptance::check(&atlas, year, grid);
    for r in &results {
        println!("{r}");
    }
    let failed = results.iter().filter(|r| !r.failures.is_empty()).count();
    println!("{} years, {} failed", results.len(), failed);
    Ok(failed == 0)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("check") => check(&args[1..]),
        _ => import(&args),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
