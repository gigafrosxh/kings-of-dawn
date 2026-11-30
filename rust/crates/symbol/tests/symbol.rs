use kod_core::{Decode, Decoder, Encode, Encoder};
use kod_symbol::model::Primitive;
use kod_symbol::render::{rasterize, rasterize_primitives, shield_outline};
use kod_symbol::svg::{export, import};
use kod_symbol::*;

fn lic() -> MediaLicense {
    MediaLicense {
        source: "eigene Arbeit".into(),
        author: "Test".into(),
        license: "own-work".into(),
    }
}

fn sample_flag() -> SymbolAsset {
    SymbolAsset {
        aspect: (3, 2),
        layers: vec![
            VectorLayer::Stripes {
                horizontal: true,
                colors: vec![0xAA1122, 0xFFFFFF, 0xAA1122],
            },
            VectorLayer::Cross {
                color: 0x002266,
                width: 120,
                center_x: 360,
            },
            VectorLayer::Saltire {
                color: 0xEEDD00,
                width: 60,
            },
            VectorLayer::Circle {
                center: (500, 500),
                radius: 200,
                color: 0x116633,
            },
            VectorLayer::Star {
                center: (500, 500),
                radius: 150,
                color: 0xFFFFFF,
            },
            VectorLayer::Polygon {
                points: vec![(0, 0), (300, 500), (0, 1000)],
                color: 0x000000,
            },
        ],
        shield: None,
        license: None,
    }
}

fn sample_arms() -> SymbolAsset {
    let mut a = SymbolAsset::arms(ShieldShape::French, 0xCC0000);
    a.layers.push(VectorLayer::Stripes {
        horizontal: false,
        colors: vec![0xCC0000, 0xFFFFFF, 0xCC0000],
    });
    a.layers.push(VectorLayer::Star {
        center: (500, 400),
        radius: 250,
        color: 0xFFD700,
    });
    a
}

#[test]
fn save_and_load_keep_layers() {
    let mut s = SymbolState::default();
    s.execute(&SymbolCommand::Set(7, Slot::Flag, sample_flag()))
        .unwrap();
    s.execute(&SymbolCommand::Set(7, Slot::Arms, sample_arms()))
        .unwrap();
    let anthem = AnthemMedia {
        title: "Morgenrot".into(),
        file: "hymne.ogg".into(),
        license: lic(),
    };
    s.execute(&SymbolCommand::SetAnthem(7, Some(anthem)))
        .unwrap();
    let mut e = Encoder::new();
    s.encode(&mut e);
    let raw = e.finish();
    let mut d = Decoder::new(&raw);
    let back = SymbolState::decode(&mut d).unwrap();
    d.finish().unwrap();
    assert_eq!(back, s);
    assert_eq!(back.emblems[&7].flag.layers.len(), 6);
    assert_eq!(
        back.emblems[&7].revision, 3,
        "every change bumps the revision"
    );
}

#[test]
fn export_matches_preview() {
    for asset in [sample_flag(), sample_arms()] {
        let preview = rasterize(&asset, 240, 160);
        let svg = export(&asset);
        let imported = import(&svg).unwrap();
        assert!(imported.removed.is_empty(), "{:?}", imported.removed);
        assert_eq!(imported.aspect, asset.aspect);
        assert_eq!(imported.shield, asset.shield);
        let clip = imported.shield.map(shield_outline);
        assert_eq!(
            rasterize_primitives(&imported.primitives, clip.as_deref(), 240, 160),
            preview,
            "export differs from preview"
        );
    }
}

#[test]
fn preview_has_expected_colours_and_shield_transparency() {
    let flag = rasterize(&SymbolAsset::flag(0x123456), 30, 20);
    assert_eq!(&flag[0..4], &[0x12, 0x34, 0x56, 255]);
    let arms = rasterize(&sample_arms(), 50, 60);
    let bottom_left = ((59 * 50) * 4) as usize;
    assert_eq!(
        arms[bottom_left + 3],
        0,
        "outside the shield is transparent"
    );
    let centre = ((30 * 50 + 25) * 4) as usize;
    assert_eq!(arms[centre + 3], 255);
}

#[test]
fn unsafe_svg_content_is_removed() {
    let evil = r##"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]>
<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200" onload="alert(1)">
<script>alert("x")</script>
<foreignObject><div onclick="x()">html</div></foreignObject>
<image href="http://example.com/a.png" width="10" height="10"/>
<rect x="0" y="0" width="1000" height="1000" fill="#003399"/>
<rect x="0" y="0" width="500" height="500" fill="#ff0000" onclick="steal()"/>
<polygon points="0,0 500,0 0,500" fill="url(#grad)"/>
<path d="M 100 100 L 900 100 L 500 900 Z" fill="#fc0"/>
<path d="m 1 1 c 2 2 3 3 4 4" fill="#fff"/>
<use href="#a"/>
</svg>"##;
    let imp = import(evil).unwrap();
    assert_eq!(
        imp.primitives.len(),
        2,
        "only the plain rect and the path survive"
    );
    let removed = imp.removed.join("|");
    for part in [
        "declaration",
        "svg@onload",
        "script",
        "foreignobject",
        "image",
        "onclick",
        "polygon (attribute fill)",
        "unsupported geometry",
        "use",
    ] {
        assert!(removed.contains(part), "{part} missing in {removed}");
    }
    let mut s = SymbolState::default();
    s.execute(&SymbolCommand::ImportSvg(3, Slot::Flag, evil.into(), lic()))
        .unwrap();
    let flag = &s.emblems[&3].flag;
    assert_eq!(flag.layers.len(), 2);
    assert_eq!(flag.license.as_ref().unwrap().license, "own-work");
    let exported = export(flag);
    for bad in [
        "script",
        "onload",
        "onclick",
        "href",
        "foreignObject",
        "ENTITY",
    ] {
        assert!(!exported.contains(bad), "{bad} in export");
    }
}

#[test]
fn validation_rejects_bad_input() {
    let mut s = SymbolState::default();
    let no_license = MediaLicense {
        source: "x".into(),
        author: "y".into(),
        license: "CC-BY-NC-4.0".into(),
    };
    let svg = export(&SymbolAsset::flag(0xFFFFFF));
    assert!(
        s.execute(&SymbolCommand::ImportSvg(
            1,
            Slot::Flag,
            svg.clone(),
            no_license
        ))
        .is_err(),
        "non-commercial licence"
    );
    assert!(
        s.execute(&SymbolCommand::ImportSvg(
            1,
            Slot::Flag,
            "<svg></svg>".into(),
            lic()
        ))
        .is_err(),
        "no shapes"
    );
    assert!(
        s.execute(&SymbolCommand::Set(1, Slot::Flag, sample_arms()))
            .is_err(),
        "flag with shield"
    );
    assert!(
        s.execute(&SymbolCommand::Set(1, Slot::Arms, sample_flag()))
            .is_err(),
        "arms without shield"
    );
    let mut bad = sample_flag();
    bad.layers.push(VectorLayer::Polygon {
        points: vec![(0, 0), (1, 1)],
        color: 0,
    });
    assert!(
        s.execute(&SymbolCommand::Set(1, Slot::Flag, bad)).is_err(),
        "degenerate polygon"
    );
    let anthem = AnthemMedia {
        title: "H".into(),
        file: "../etc/passwd".into(),
        license: lic(),
    };
    assert!(
        s.execute(&SymbolCommand::SetAnthem(1, Some(anthem)))
            .is_err(),
        "path traversal"
    );
    assert!(s.emblems.is_empty());
    assert!(
        s.execute(&SymbolCommand::ImportSvg(1, Slot::Arms, svg, lic()))
            .is_ok()
    );
    assert_eq!(
        s.emblems[&1].arms.as_ref().unwrap().shield,
        Some(ShieldShape::Heater),
        "imported arms get a default shield"
    );
}

#[test]
fn primitives_stay_inside_per_mille_space() {
    for p in sample_flag().primitives() {
        if let Primitive::Polygon(pts, _) = p {
            assert!(
                pts.iter()
                    .all(|(x, y)| (-1.0..=1001.0).contains(x) && (-1.0..=1001.0).contains(y))
            );
        }
    }
}

#[test]
fn text_form_roundtrips_and_rejects_garbage() {
    for a in [sample_flag(), sample_arms()] {
        let t = kod_symbol::text::write(&a);
        assert_eq!(kod_symbol::text::parse(&t).unwrap(), a, "{t}");
    }
    for bad in [
        "field red",
        "stripes x #ffffff",
        "cross #ffffff 0 500",
        "shield kite\nfield #ffffff",
        "aspect 9 1\nfield #ffffff",
        "frobnicate",
    ] {
        assert!(kod_symbol::text::parse(bad).is_err(), "{bad}");
    }
}
