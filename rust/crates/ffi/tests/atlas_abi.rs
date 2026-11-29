//! `kod_atlas_*` ABI tests (#12) against a small synthetic atlas.

use std::ptr;

use kod_atlas::{
    Atlas, BorderId, BorderVersion, Certainty, Layer, MultiPolygon, Point, PolityAssertion,
    Polygon, Precision, Ring, SourceDecision, SourceEntry, SourceManifest, SourceRef,
    ValidityInterval,
};
use kod_core::codec::Encode;
use kod_ffi::atlas::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};
use kod_scenario::atlas::{CoverageGap, DataQuality, PolityId};

const M: i32 = 1_000_000;

fn square(x0: i32, y0: i32, s: i32) -> MultiPolygon {
    let p = |x: i32, y: i32| Point::new(x * M, y * M);
    MultiPolygon(vec![Polygon {
        exterior: Ring(vec![
            p(x0, y0),
            p(x0 + s, y0),
            p(x0 + s, y0 + s),
            p(x0, y0 + s),
            p(x0, y0),
        ]),
        holes: vec![],
    }])
}

fn sref(record: &str) -> SourceRef {
    SourceRef {
        source: "A".into(),
        record: record.into(),
        license: "CC-BY-4.0".into(),
    }
}

fn atlas_bytes() -> Vec<u8> {
    let iv = |a, b| ValidityInterval::new(a, b).unwrap();
    let border = |id: u32, pol: u32, layer, g| BorderVersion {
        id: BorderId::new(id),
        polity: PolityId::new(pol),
        layer,
        interval: iv(0, 1000),
        certainty: if id == 2 {
            Certainty::Uncertain
        } else {
            Certainty::Certain
        },
        precision: Precision::Year,
        geometry: g,
        source: sref(&format!("b{id}")),
    };
    Atlas::new(
        "kod.atlas.test".into(),
        "1".into(),
        SourceManifest {
            sources: vec![SourceEntry {
                id: "A".into(),
                name: "Test \"Quelle\"".into(),
                version: "1".into(),
                decision: SourceDecision::Bundle,
                commercial_use: true,
                shippable_licenses: vec!["CC-BY-4.0".into()],
                attribution: "© Test".into(),
            }],
        },
        vec![
            PolityAssertion {
                polity: PolityId::new(1),
                name: "Testreich".into(),
                interval: iv(0, 1000),
                quality: DataQuality::Synthetic,
                source: sref("p1"),
            },
            PolityAssertion {
                polity: PolityId::new(2),
                name: "(Testbund)".into(),
                interval: iv(0, 1000),
                quality: DataQuality::Synthetic,
                source: sref("p2"),
            },
        ],
        vec![
            border(1, 1, Layer::DeFacto, square(0, 0, 20)),
            border(2, 2, Layer::DeJure, square(0, 0, 40)),
        ],
        vec![CoverageGap {
            from: 1000,
            to: 2000,
            reason: "Testlücke".into(),
        }],
    )
    .unwrap()
    .to_canonical_bytes()
}

fn open() -> *mut KodAtlas {
    let bytes = atlas_bytes();
    let mut h = ptr::null_mut();
    let s = unsafe { kod_atlas_open(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut h) };
    assert_eq!(s, KodStatus::Ok);
    h
}

#[test]
fn open_info_destroy() {
    let h = open();
    let mut info = KodAtlasInfo::default();
    assert_eq!(unsafe { kod_atlas_info(h, &mut info) }, KodStatus::Ok);
    assert_eq!((info.assertions, info.borders, info.sources), (2, 2, 1));
    assert_ne!(info.checksum.lo | info.checksum.hi, 0);
    unsafe { kod_atlas_destroy(h) };
    unsafe { kod_atlas_destroy(ptr::null_mut()) };
}

#[test]
fn rejects_bad_input() {
    let mut h = ptr::null_mut();
    let junk = [1u8, 2, 3];
    assert_eq!(
        unsafe { kod_atlas_open(KOD_ABI_VERSION, junk.as_ptr(), 3, &mut h) },
        KodStatus::InvalidSave
    );
    assert_eq!(
        unsafe { kod_atlas_open(KOD_ABI_VERSION + 1, junk.as_ptr(), 3, &mut h) },
        KodStatus::AbiMismatch
    );
    assert_eq!(
        unsafe { kod_atlas_open(KOD_ABI_VERSION, ptr::null(), 0, &mut h) },
        KodStatus::NullPointer
    );
    assert!(h.is_null());
    let mut info = KodAtlasInfo::default();
    assert_eq!(
        unsafe { kod_atlas_info(ptr::null(), &mut info) },
        KodStatus::NullPointer
    );
}

#[test]
fn raster_two_call_and_flags() {
    let h = open();
    let (mut n, mut year) = (0usize, KodAtlasYear::default());
    let s = unsafe { kod_atlas_raster(h, 500, 36, 18, ptr::null_mut(), 0, &mut n, &mut year) };
    assert_eq!((s, n), (KodStatus::BufferTooSmall, 36 * 18));
    let mut cells = vec![KodAtlasCell::default(); n];
    let s = unsafe { kod_atlas_raster(h, 500, 36, 18, cells.as_mut_ptr(), n, &mut n, &mut year) };
    assert_eq!(s, KodStatus::Ok);
    assert_eq!((year.coverage, year.polities), (KOD_ATLAS_COVERED, 2));
    // 10° cells: centre (5, 5) is at row 9 (lat -90 + 95), col 18 (lon -180 + 185).
    let c = cells[9 * 36 + 18];
    assert_eq!((c.de_facto, c.de_jure), (1, 2));
    assert_eq!(c.flags & KOD_ATLAS_CELL_UNCERTAIN, KOD_ATLAS_CELL_UNCERTAIN);
    assert_eq!(c.flags & KOD_ATLAS_CELL_CLAIMED, KOD_ATLAS_CELL_CLAIMED);
    assert_eq!(year.owned_cells, 4);
    assert_eq!(year.conflict_cells, 0);
    // Declared gap: nothing returned, coverage says so.
    let s = unsafe { kod_atlas_raster(h, 1500, 36, 18, cells.as_mut_ptr(), n, &mut n, &mut year) };
    assert_eq!(
        (s, year.coverage, year.owned_cells),
        (KodStatus::Ok, KOD_ATLAS_GAP, 0)
    );
    let s = unsafe { kod_atlas_raster(h, 500, 7, 18, cells.as_mut_ptr(), n, &mut n, &mut year) };
    assert_eq!(s, KodStatus::InvalidArgument);
    unsafe { kod_atlas_destroy(h) };
}

#[test]
fn year_json_lists_polities_and_credits() {
    let h = open();
    let mut len = 0usize;
    assert_eq!(
        unsafe { kod_atlas_year_json(h, 500, ptr::null_mut(), 0, &mut len) },
        KodStatus::BufferTooSmall
    );
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_atlas_year_json(h, 500, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let json = String::from_utf8(buf).unwrap();
    assert!(
        json.starts_with("{\"year\":500,\"coverage\":\"covered\",\"gap\":null,"),
        "{json}"
    );
    assert!(json.contains("{\"id\":1,\"name\":\"Testreich\",\"layer\":\"de_facto\",\"source\":\"A\",\"record\":\"p1\",\"license\":\"CC-BY-4.0\"}"), "{json}");
    assert!(json.contains("\"layer\":\"de_jure\""));
    assert!(
        json.contains("\"name\":\"Test \\\"Quelle\\\"\""),
        "quotes are escaped: {json}"
    );
    assert!(json.contains("\"attribution\":\"© Test\""));
    let mut len = 0usize;
    unsafe { kod_atlas_year_json(h, 1500, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    unsafe { kod_atlas_year_json(h, 1500, buf.as_mut_ptr(), len, &mut len) };
    assert!(
        String::from_utf8(buf)
            .unwrap()
            .contains("\"coverage\":\"gap\",\"gap\":\"Testlücke\"")
    );
    unsafe { kod_atlas_destroy(h) };
}

mod scenario_with_atlas {
    use super::*;
    use kod_ffi::scenario::*;

    fn view_json(h: *mut KodScenario) -> String {
        let mut len = 0usize;
        unsafe { kod_scenario_view_json(h, ptr::null_mut(), 0, &mut len) };
        let mut buf = vec![0u8; len];
        assert_eq!(
            unsafe { kod_scenario_view_json(h, buf.as_mut_ptr(), len, &mut len) },
            KodStatus::Ok
        );
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn setup_uses_atlas_polities_and_roundtrips_saves() {
        let atlas = open();
        let mut h = ptr::null_mut();
        assert_eq!(
            unsafe { kod_scenario_create_with_atlas(KOD_ABI_VERSION, 2026, atlas, &mut h) },
            KodStatus::Ok
        );
        let mut code = 99u32;
        assert_eq!(
            unsafe { kod_scenario_select_year(h, 500, &mut code) },
            KodStatus::Ok
        );
        assert_eq!(code, 0);
        let json = view_json(h);
        assert!(json.contains("Testreich"), "{json}");
        assert!(
            json.contains("kod.atlas.test"),
            "dataset is the atlas: {json}"
        );
        assert!(
            !json.contains("(Testbund)"),
            "de jure only composites are not countries: {json}"
        );
        assert!(!json.contains("kod.fixture.m0"), "{json}");
        assert_eq!(
            unsafe { kod_scenario_select_polity(h, 1, &mut code) },
            KodStatus::Ok
        );
        assert_eq!(code, 0);

        let mut len = 0usize;
        unsafe { kod_scenario_save(h, ptr::null_mut(), 0, &mut len) };
        let mut save = vec![0u8; len];
        assert_eq!(
            unsafe { kod_scenario_save(h, save.as_mut_ptr(), len, &mut len) },
            KodStatus::Ok
        );
        let mut loaded = ptr::null_mut();
        assert_eq!(
            unsafe {
                kod_scenario_load_with_atlas(
                    KOD_ABI_VERSION,
                    save.as_ptr(),
                    len,
                    atlas,
                    &mut loaded,
                )
            },
            KodStatus::Ok
        );
        // The same save does not load against the fixture: datasets differ.
        let mut wrong = ptr::null_mut();
        assert_eq!(
            unsafe { kod_scenario_load(KOD_ABI_VERSION, save.as_ptr(), len, &mut wrong) },
            KodStatus::InvalidSave
        );
        assert!(wrong.is_null());
        unsafe {
            kod_scenario_destroy(loaded);
            kod_scenario_destroy(h);
            kod_atlas_destroy(atlas);
        }
    }

    #[test]
    fn null_atlas_is_rejected() {
        let mut h = ptr::null_mut();
        assert_eq!(
            unsafe { kod_scenario_create_with_atlas(KOD_ABI_VERSION, 2026, ptr::null(), &mut h) },
            KodStatus::NullPointer
        );
        assert_eq!(KOD_SCENARIO_RUN_ID_STRIDE, 0x0100_0000);
    }
}

#[test]
fn high_resolution_render_and_land() {
    let h = open();
    let (w, hh) = (720u32, 360u32);
    let mut n = 0usize;
    assert_eq!(
        unsafe {
            kod_atlas_render(
                h,
                500,
                KOD_ATLAS_LAYER_DE_FACTO,
                w,
                hh,
                ptr::null_mut(),
                0,
                &mut n,
            )
        },
        KodStatus::BufferTooSmall
    );
    let mut ids = vec![0u32; n];
    assert_eq!(
        unsafe {
            kod_atlas_render(
                h,
                500,
                KOD_ATLAS_LAYER_DE_FACTO,
                w,
                hh,
                ids.as_mut_ptr(),
                n,
                &mut n,
            )
        },
        KodStatus::Ok
    );
    // Testreich square 0..20 E, 0..20 N: pixel at 10 E, 10 N (2 px per degree).
    let px =
        |lon: u32, lat: u32| ((90 - lat) * 2) as usize * w as usize + ((180 + lon) * 2) as usize;
    assert_eq!(ids[px(10, 10)], 1);
    assert_eq!(ids[px(30, 10)], 0);
    assert_eq!(
        ids.iter().filter(|&&v| v == 1).count(),
        40 * 40,
        "20 x 20 degrees at 2 px/degree"
    );
    let mut jure = vec![0u32; n];
    assert_eq!(
        unsafe {
            kod_atlas_render(
                h,
                500,
                KOD_ATLAS_LAYER_DE_JURE,
                w,
                hh,
                jure.as_mut_ptr(),
                n,
                &mut n,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(jure[px(30, 30)], 2, "de jure composite");
    assert_eq!(
        unsafe { kod_atlas_render(h, 500, 7, w, hh, ids.as_mut_ptr(), n, &mut n) },
        KodStatus::InvalidArgument
    );
    // No basemap in this atlas: land mask is all sea.
    let mut mask = vec![9u8; n];
    assert_eq!(
        unsafe { kod_atlas_render_land(h, w, hh, mask.as_mut_ptr(), n, &mut n) },
        KodStatus::Ok
    );
    assert!(mask.iter().all(|&m| m == 0));

    // Zoom LOD: a window of the 4x image equals the matching pixels of a full
    // render at that size (antimeridian wrap: kod_atlas::render unit tests).
    let (fw, fh) = (w * 4, hh * 4);
    let (x0, y0, ww, wh) = (fw / 2 - 40, 4 * 2 * 60, 200u32, 160u32);
    let mut win = vec![0u32; (ww * wh) as usize];
    let mut wn = 0usize;
    assert_eq!(
        unsafe {
            kod_atlas_render_window(
                h,
                500,
                KOD_ATLAS_LAYER_DE_FACTO,
                fw,
                fh,
                x0,
                y0,
                ww,
                wh,
                std::ptr::null_mut(),
                0,
                &mut wn,
            )
        },
        KodStatus::BufferTooSmall
    );
    assert_eq!(wn, win.len());
    assert_eq!(
        unsafe {
            kod_atlas_render_window(
                h,
                500,
                KOD_ATLAS_LAYER_DE_FACTO,
                fw,
                fh,
                x0,
                y0,
                ww,
                wh,
                win.as_mut_ptr(),
                wn,
                &mut wn,
            )
        },
        KodStatus::Ok
    );
    let mut big = vec![0u32; (fw * fh) as usize];
    let mut bn = big.len();
    assert_eq!(
        unsafe {
            kod_atlas_render(
                h,
                500,
                KOD_ATLAS_LAYER_DE_FACTO,
                fw,
                fh,
                big.as_mut_ptr(),
                bn,
                &mut bn,
            )
        },
        KodStatus::Ok
    );
    for y in 0..wh {
        for i in 0..ww {
            let x = (x0 + i) % fw;
            assert_eq!(
                win[(y * ww + i) as usize],
                big[((y0 + y) * fw + x) as usize]
            );
        }
    }
    assert!(win.contains(&1), "Testreich visible in the cut");
    assert_eq!(
        unsafe {
            kod_atlas_render_window(
                h,
                500,
                KOD_ATLAS_LAYER_DE_FACTO,
                fw,
                fh,
                fw,
                0,
                ww,
                wh,
                win.as_mut_ptr(),
                wn,
                &mut wn,
            )
        },
        KodStatus::InvalidArgument
    );
    let mut lw = vec![9u8; (ww * wh) as usize];
    let mut ln = lw.len();
    assert_eq!(
        unsafe {
            kod_atlas_render_land_window(h, fw, fh, x0, y0, ww, wh, lw.as_mut_ptr(), ln, &mut ln)
        },
        KodStatus::Ok
    );
    assert!(lw.iter().all(|&m| m == 0));
    unsafe { kod_atlas_destroy(h) };
}
