//! `kod-atlas-import <config.json> <manifest.json> <input.geojson> <output.koda> [report.txt]`
//!
//! Writes the canonical atlas file and prints the import report. Exit code 1
//! on any error; the atlas is only written when it passes all invariants.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use kod_core::codec::Encode;

fn run(args: &[String]) -> Result<(), String> {
    let [config, manifest, input, output, rest @ ..] = args else {
        return Err("usage: kod-atlas-import <config.json> <manifest.json> <input.geojson> <output.koda> [report.txt]".into());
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
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
