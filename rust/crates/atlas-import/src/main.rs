//! Import: `kod-atlas-import <config.json> <manifest.json> <input.geojson> <output.koda> [report.txt]`
//!
//! Writes the canonical atlas file and prints the import report; the atlas is
//! only written when it passes all invariants.
//!
//! Basemap: `kod-atlas-import land <manifest.json> <source-id> <record-license> <land.geojson> <atlas.koda>`
//! adds land polygons (e.g. Natural Earth) to an existing atlas file in place.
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

fn land(args: &[String]) -> Result<bool, String> {
    let [manifest, source_id, license, input, atlas_path] = args else {
        return Err("usage: kod-atlas-import land <manifest.json> <source-id> <record-license> <land.geojson> <atlas.koda>".into());
    };
    let read = |p: &String| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let source =
        kod_atlas_import::config::source_from_manifest(&read(manifest)?, source_id, license)?;
    let bytes = std::fs::read(atlas_path).map_err(|e| format!("{atlas_path}: {e}"))?;
    let atlas = Atlas::from_canonical_bytes(&bytes).map_err(|e| format!("{atlas_path}: {e}"))?;
    let (atlas, report) = kod_atlas_import::import::add_land(atlas, &read(input)?, source, license)
        .map_err(|e| e.to_string())?;
    std::fs::write(atlas_path, atlas.to_canonical_bytes())
        .map_err(|e| format!("{atlas_path}: {e}"))?;
    println!("{report}checksum: {}", atlas.checksum());
    Ok(true)
}

/// Debug preview: `render <atlas.koda> <year> <width> <height> <out.ppm>` (binary PPM).
fn preview(args: &[String]) -> Result<bool, String> {
    let [path, year, width, height, out] = args else {
        return Err(
            "usage: kod-atlas-import render <atlas.koda> <year> <width> <height> <out.ppm>".into(),
        );
    };
    let num = |s: &String| s.parse::<i64>().map_err(|_| format!("not a number: {s}"));
    let (year, w, h) = (num(year)? as i32, num(width)? as u32, num(height)? as u32);
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let atlas = Atlas::from_canonical_bytes(&bytes).map_err(|e| format!("{path}: {e}"))?;
    let t0 = std::time::Instant::now();
    let state = atlas.state_at(year);
    let ids = kod_atlas::render::render_layer(&state, kod_atlas::Layer::DeFacto, w, h)
        .ok_or("bad size")?;
    let land = kod_atlas::render::render_mask(atlas.basemap().iter().map(|f| &f.geometry), w, h)
        .ok_or("bad size")?;
    eprintln!("render {}x{}: {:?}", w, h, t0.elapsed());
    let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = y * w as usize + x;
            let id = ids[i];
            let edge = (x + 1 < w as usize && ids[i + 1] != id)
                || (y + 1 < h as usize && ids[i + w as usize] != id);
            let rgb: [u8; 3] = if id != 0 {
                let hsh = id.wrapping_mul(2_654_435_761);
                let c = [
                    (hsh >> 8) as u8 / 2 + 90,
                    (hsh >> 16) as u8 / 2 + 90,
                    (hsh >> 24) as u8 / 2 + 90,
                ];
                if edge {
                    [c[0] / 3, c[1] / 3, c[2] / 3]
                } else {
                    c
                }
            } else if land[i] == 1 {
                [176, 164, 132]
            } else {
                [28, 48, 70]
            };
            ppm.extend_from_slice(&rgb);
        }
    }
    std::fs::write(out, ppm).map_err(|e| format!("{out}: {e}"))?;
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("check") => check(&args[1..]),
        Some("land") => land(&args[1..]),
        Some("render") => preview(&args[1..]),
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
