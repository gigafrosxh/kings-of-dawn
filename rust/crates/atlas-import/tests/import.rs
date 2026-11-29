//! Import pipeline against a small synthetic GeoJSON fixture (no real data).

use kod_atlas::{
    Coverage, Layer, Point,
    raster::{CellGrid, rasterize},
};
use kod_atlas_import::config::{parse_config, source_from_manifest};
use kod_atlas_import::import::{ImportError, import_geojson};
use kod_core::codec::{Decode, Encode};
use kod_scenario::atlas::PolityId;

const FIXTURE: &str = include_str!("fixtures/synthetic.geojson");
const CONFIG: &str = include_str!("fixtures/config.json");
const MANIFEST: &str = include_str!("../../../../data/sources/manifest.json");

fn run() -> (kod_atlas::Atlas, kod_atlas_import::import::ImportReport) {
    let cfg = parse_config(CONFIG, MANIFEST).unwrap();
    import_geojson(FIXTURE, &cfg).unwrap()
}

#[test]
fn imports_valid_features_and_reports_the_rest() {
    let (atlas, report) = run();
    assert_eq!(report.features, 8);
    assert_eq!(report.imported, 3);
    let excluded: Vec<(&str, &str)> = report
        .excluded
        .iter()
        .map(|e| (e.record.as_str(), e.reason.as_str()))
        .collect();
    let reason = |id: &str| {
        excluded
            .iter()
            .find(|(r, _)| *r == id)
            .map(|(_, why)| *why)
            .unwrap_or_else(|| panic!("{id} not excluded"))
    };
    assert!(
        reason("s4").contains("overlaps record s2"),
        "{}",
        reason("s4")
    );
    assert!(reason("s5").contains("missing Name"));
    assert!(reason("s6").contains("year 0"));
    assert!(reason("s7").contains("invalid geometry"));
    assert!(reason("s8").contains("unsupported geometry"));
    assert_eq!(report.excluded.len(), 5);
    assert_eq!(atlas.borders().len(), 3);
    // Polity ids follow the sorted keys of imported features.
    assert_eq!(report.polity_ids.get("alpha"), Some(&PolityId::new(1)));
    assert_eq!(report.polity_ids.get("beta"), Some(&PolityId::new(2)));
}

#[test]
fn historical_years_become_astronomical() {
    let (atlas, _) = run();
    let alpha: Vec<(i32, i32)> = atlas
        .polities()
        .iter()
        .filter(|p| p.polity == PolityId::new(1))
        .map(|p| (p.interval.from(), p.interval.to()))
        .collect();
    // 100 BC..1 BC inclusive -> [-99, 1); AD 1..200 inclusive -> [1, 201).
    assert_eq!(alpha, vec![(-99, 1), (1, 201)]);
    assert_eq!(atlas.state_at(0).borders.len(), 1, "1 BC is covered");
    assert_eq!(
        atlas.state_at(201).coverage,
        Coverage::Covered,
        "beta still there"
    );
    assert_eq!(atlas.state_at(301).coverage, Coverage::Undeclared);
}

#[test]
fn provenance_and_license_are_recorded() {
    let (atlas, _) = run();
    for b in atlas.borders() {
        assert_eq!(b.source.source, "A");
        assert_eq!(b.source.license, "CC-BY-4.0");
        assert_eq!(b.layer, Layer::DeFacto);
    }
    let src = atlas.manifest().get("A").unwrap();
    assert!(src.commercial_use);
    assert!(src.attribution.contains("credit creators"));
}

#[test]
fn rounding_dedupes_points_and_keeps_holes() {
    let (atlas, _) = run();
    let s2 = atlas
        .borders()
        .iter()
        .find(|b| b.source.record == "s2")
        .unwrap();
    let poly = &s2.geometry.0[0];
    assert_eq!(
        poly.exterior.0.len(),
        5,
        "20.0000001 and 20.0000002 round to one point"
    );
    assert_eq!(poly.exterior.0[1], Point::new(20_000_000, 0));
    assert_eq!(poly.holes.len(), 1);
    let r = rasterize(&atlas.state_at(50), CellGrid::new(360, 180).unwrap());
    let in_hole = CellGrid::new(360, 180)
        .unwrap()
        .cell_at(Point::new(5_500_000, 5_500_000))
        .unwrap();
    assert_eq!(r.cells[in_hole as usize].de_facto, None);
}

#[test]
fn output_roundtrips_and_is_deterministic() {
    let (a, _) = run();
    let (b, _) = run();
    let bytes = a.to_canonical_bytes();
    assert_eq!(bytes, b.to_canonical_bytes());
    assert_eq!(kod_atlas::Atlas::from_canonical_bytes(&bytes).unwrap(), a);
}

#[test]
fn license_rules_come_from_the_manifest() {
    // Tooling-only and excluded sources cannot produce a shippable atlas.
    for (id, lic) in [("B", "GPL-3.0"), ("D", "CC-BY-NC-SA-4.0")] {
        let cfg_text = CONFIG
            .replace("\"A\"", &format!("\"{id}\""))
            .replace("CC-BY-4.0", lic);
        let cfg = parse_config(&cfg_text, MANIFEST).unwrap();
        assert!(
            matches!(import_geojson(FIXTURE, &cfg), Err(ImportError::Atlas(_))),
            "{id}"
        );
    }
    // A record license the manifest does not list is refused up front.
    assert!(source_from_manifest(MANIFEST, "A", "CC0-1.0").is_err());
}

#[test]
fn rejects_non_geojson() {
    let cfg = parse_config(CONFIG, MANIFEST).unwrap();
    assert!(matches!(
        import_geojson("{\"type\":\"Feature\"}", &cfg),
        Err(ImportError::NotFeatureCollection)
    ));
    assert!(matches!(
        import_geojson("{", &cfg),
        Err(ImportError::Json(_))
    ));
}
