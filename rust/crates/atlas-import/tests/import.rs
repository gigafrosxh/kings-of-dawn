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
    assert_eq!(report.imported, 4, "s7 keeps its polity assertion");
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
    assert!(reason("s8").contains("unsupported geometry"));
    assert_eq!(report.excluded.len(), 4);
    // Invalid geometry: the polity exists, its territory is missing and reported.
    assert_eq!(report.missing_territory.len(), 1);
    assert_eq!(report.missing_territory[0].record, "s7");
    assert!(
        report.missing_territory[0]
            .reason
            .contains("invalid geometry")
    );
    assert_eq!(atlas.borders().len(), 3);
    assert_eq!(atlas.polities().len(), 4);
    // Polity ids follow the sorted keys of imported features.
    assert_eq!(report.polity_ids.get("alpha"), Some(&PolityId::new(1)));
    assert_eq!(report.polity_ids.get("beta"), Some(&PolityId::new(2)));
    assert_eq!(report.polity_ids.get("epsilon"), Some(&PolityId::new(3)));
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
    // #76: the credits show the attribution text, not the manifest's obligations.
    for part in [
        "Ed Chalstrey",
        "James Bennett",
        "Seshat",
        "10.5281/zenodo.24518977",
        "CC BY 4.0",
    ] {
        assert!(
            src.attribution.contains(part),
            "{part} missing in {}",
            src.attribution
        );
    }
    assert!(
        !src.attribution.contains("credit creators"),
        "obligation text leaked: {}",
        src.attribution
    );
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

#[test]
fn degenerate_parts_are_removed_and_reported() {
    let cfg = parse_config(CONFIG, MANIFEST).unwrap();
    let doc = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"Id":"d1","Key":"k","Name":"Testland","From":1,"To":5},
       "geometry":{"type":"MultiPolygon","coordinates":[
         [[[0,0],[10,0],[10,10],[0,10],[0,0]]],
         [[[20,20],[20.0000001,20],[20,20.0000001],[20,20]]]]}}]}"#;
    let (atlas, report) = import_geojson(doc, &cfg).unwrap();
    assert_eq!(report.repaired, vec![("d1".to_string(), 1)]);
    assert_eq!(atlas.borders()[0].geometry.0.len(), 1);
}

#[test]
fn composite_names_go_to_de_jure_and_gaps_are_declared() {
    let cfg_text = CONFIG.replace(
        "\"precision\": \"year\"",
        "\"precision\": \"year\", \"de_jure_name_prefix\": \"(\", \"gaps\": [{\"from\": 400, \"to\": 500, \"reason\": \"Testlücke\"}]",
    );
    let cfg = parse_config(&cfg_text, MANIFEST).unwrap();
    let doc = FIXTURE.replace("\"Testbund Beta\"", "\"(Testbund Beta)\"");
    let (atlas, _) = import_geojson(&doc, &cfg).unwrap();
    let beta = atlas
        .borders()
        .iter()
        .find(|b| b.source.record == "s3")
        .unwrap();
    assert_eq!(beta.layer, Layer::DeJure);
    assert!(matches!(atlas.state_at(450).coverage, Coverage::Gap(_)));
}

/// Acceptance on the real Cliopatria import. The data is not in the
/// repository (license: shipped only as built asset); run with
/// `KOD_ATLAS_KODA=<path to cliopatria.koda> cargo test -- --ignored`.
#[test]
#[ignore = "needs KOD_ATLAS_KODA (real Cliopatria import)"]
fn cliopatria_acceptance() {
    let path = std::env::var("KOD_ATLAS_KODA").expect("set KOD_ATLAS_KODA");
    let atlas = kod_atlas::Atlas::from_canonical_bytes(&std::fs::read(path).unwrap()).unwrap();
    let results = kod_atlas::acceptance::check(&atlas, 2026, CellGrid::new(100, 100).unwrap());
    assert_eq!(results.len(), 24);
    for r in &results {
        assert!(r.failures.is_empty(), "{r}");
    }
}

#[test]
fn modifications_are_marked_in_the_attribution() {
    let cfg_text = CONFIG.replace(
        "\"precision\": \"year\"",
        "\"precision\": \"year\", \"modifications\": \"Koordinaten gerundet\"",
    );
    let cfg = parse_config(&cfg_text, MANIFEST).unwrap();
    assert!(
        cfg.source
            .attribution
            .ends_with("Verändert: Koordinaten gerundet"),
        "{}",
        cfg.source.attribution
    );
}

#[test]
fn shipped_source_without_attribution_is_refused() {
    let manifest = MANIFEST.replace(
        "\"attribution\": \"Cliopatria",
        "\"attribution_missing\": \"Cliopatria",
    );
    assert!(source_from_manifest(&manifest, "A", "CC-BY-4.0").is_err());
}

#[test]
fn land_basemap_is_added_and_survives_the_codec() {
    let (atlas, _) = run();
    let manifest = MANIFEST;
    let src = source_from_manifest(manifest, "I", "Public-Domain").unwrap();
    let land = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[-10,-10],[10,-10],[10,10],[-10,10],[-10,-10]]]}},
      {"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[1,1]}}]}"#;
    let (atlas, report) =
        kod_atlas_import::import::add_land(atlas, land, src, "Public-Domain").unwrap();
    assert_eq!(
        (report.features, report.imported, report.excluded.len()),
        (2, 1, 1)
    );
    assert_eq!(atlas.basemap().len(), 1);
    assert!(
        atlas.manifest().get("I").is_some(),
        "basemap source is credited"
    );
    let back = kod_atlas::Atlas::from_canonical_bytes(&atlas.to_canonical_bytes()).unwrap();
    assert_eq!(back, atlas);
    let mask = kod_atlas::render::render_mask(back.basemap().iter().map(|f| &f.geometry), 360, 180)
        .unwrap();
    assert_eq!(mask.iter().filter(|&&m| m == 1).count(), 400);
}
