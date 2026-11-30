use kod_core::{Decode, Decoder, Encode, Encoder, StateHash};
use kod_geography::editor::MAX_HISTORY;
use kod_geography::seed::seed_state;
use kod_geography::*;

fn bytes(s: &GeoState) -> Vec<u8> {
    let mut e = Encoder::new();
    s.encode(&mut e);
    e.finish()
}

fn unit_id(events: &[GeoEvent], pos: usize) -> UnitId {
    match &events[0] {
        GeoEvent::Edited { units, .. } => units[pos],
        other => panic!("{other:?}"),
    }
}

/// Province P with districts A (cells 0,1,8,9) and B (cells 4,5,12,13,14).
fn setup() -> (GeoState, UnitId, UnitId, UnitId) {
    let mut s = seed_state(EditMode::Realism);
    let p = unit_id(
        &s.execute(&GeoCommand::CreateUnit {
            level: AdminLevel::Province,
            name: "Nordmark".into(),
            parent: None,
        })
        .unwrap(),
        0,
    );
    let a = unit_id(
        &s.execute(&GeoCommand::CreateUnit {
            level: AdminLevel::District,
            name: "Westtal".into(),
            parent: Some(p),
        })
        .unwrap(),
        0,
    );
    let b = unit_id(
        &s.execute(&GeoCommand::CreateUnit {
            level: AdminLevel::District,
            name: "Osthang".into(),
            parent: Some(p),
        })
        .unwrap(),
        0,
    );
    s.execute(&GeoCommand::AssignCells {
        unit: a,
        cells: vec![0, 1, 8, 9],
    })
    .unwrap();
    s.execute(&GeoCommand::AssignCells {
        unit: b,
        cells: vec![4, 5, 12, 13, 14],
    })
    .unwrap();
    (s, p, a, b)
}

#[test]
fn every_land_cell_has_one_owner_or_unknown() {
    let (s, ..) = setup();
    let r = s.report();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let land = s.cells.iter().filter(|c| c.land).count() as u32;
    let owned = s.cells.iter().filter(|c| c.owner.is_some()).count() as u32;
    assert_eq!(r.unknown_land_cells, land - owned);
    assert!(s.cells.iter().all(|c| c.land || c.owner.is_none()));
}

#[test]
fn split_and_merge_preserve_population_and_stocks() {
    let (mut s, p, a, _) = setup();
    let before = s.unit_totals(p);
    let a_before = s.unit_totals(a);
    let ev = s
        .execute(&GeoCommand::SplitUnit {
            unit: a,
            cells: vec![8, 9],
            name: "Südtal".into(),
        })
        .unwrap();
    let new = unit_id(&ev, 1);
    assert_eq!(s.unit_totals(p), before);
    let (ta, tn) = (s.unit_totals(a), s.unit_totals(new));
    assert_eq!(
        (
            ta.population + tn.population,
            ta.stocks + tn.stocks,
            ta.cells + tn.cells
        ),
        (a_before.population, a_before.stocks, a_before.cells)
    );
    s.execute(&GeoCommand::MergeUnits { from: new, into: a })
        .unwrap();
    assert_eq!(s.unit_totals(a), a_before);
    assert_eq!(s.unit_totals(p), before);
    assert!(s.report().errors.is_empty());
}

#[test]
fn undo_restores_state_bit_for_bit() {
    let (mut s, p, a, b) = setup();
    let snapshot = bytes(&s);
    let hash = StateHash::of(&s);
    let commands = [
        GeoCommand::SplitUnit {
            unit: b,
            cells: vec![14],
            name: "Insel".into(),
        },
        GeoCommand::RenameUnit {
            unit: a,
            name: "Westgau".into(),
        },
        GeoCommand::MergeUnits { from: a, into: b },
        GeoCommand::ClearCells { cells: vec![0, 4] },
        GeoCommand::CreateUnit {
            level: AdminLevel::Province,
            name: "Südmark".into(),
            parent: None,
        },
        GeoCommand::AssignCells {
            unit: p,
            cells: vec![30],
        },
    ];
    let mut applied = 0;
    for c in &commands {
        if s.execute(c).is_ok() {
            applied += 1;
        }
    }
    assert!(applied >= 5, "applied {applied}");
    assert_ne!(bytes(&s), snapshot);
    for _ in 0..applied {
        s.execute(&GeoCommand::Undo).unwrap();
    }
    assert_eq!(bytes(&s), snapshot);
    assert_eq!(StateHash::of(&s), hash);
}

#[test]
fn rejected_commands_change_nothing() {
    let (mut s, p, a, b) = setup();
    let snapshot = bytes(&s);
    let cases = [
        GeoCommand::AssignCells {
            unit: a,
            cells: vec![2],
        }, // sea
        GeoCommand::AssignCells {
            unit: p,
            cells: vec![30],
        }, // province has districts
        GeoCommand::AssignCells {
            unit: UnitId(99),
            cells: vec![30],
        }, // unknown unit
        GeoCommand::AssignCells {
            unit: a,
            cells: vec![30, 30],
        }, // duplicate
        GeoCommand::SplitUnit {
            unit: a,
            cells: vec![0, 1, 8, 9],
            name: "X".into(),
        }, // all cells
        GeoCommand::SplitUnit {
            unit: a,
            cells: vec![4],
            name: "X".into(),
        }, // foreign cell
        GeoCommand::CreateUnit {
            level: AdminLevel::Municipality,
            name: "X".into(),
            parent: Some(p),
        }, // wrong level
        GeoCommand::CreateUnit {
            level: AdminLevel::Municipality,
            name: "X".into(),
            parent: Some(a),
        }, // parent owns cells
        GeoCommand::RenameUnit {
            unit: a,
            name: " ".into(),
        },
        GeoCommand::MergeUnits { from: a, into: p },
        GeoCommand::SetTerrain {
            cells: vec![0],
            terrain: Terrain::Desert,
        }, // realism
        GeoCommand::AddDeposit {
            cell: 0,
            deposit: ResourceDeposit {
                kind: "iron".into(),
                amount: 5,
            },
        },
    ];
    for c in &cases {
        assert!(s.execute(c).is_err(), "accepted {c:?}");
    }
    let _ = b;
    assert_eq!(bytes(&s), snapshot);
    let mut empty = seed_state(EditMode::Realism);
    assert!(empty.execute(&GeoCommand::Undo).is_err());
}

#[test]
fn sandbox_edits_terrain_and_deposits_undoably() {
    let mut s = seed_state(EditMode::Sandbox);
    let snapshot = bytes(&s);
    s.execute(&GeoCommand::SetTerrain {
        cells: vec![0, 1],
        terrain: Terrain::Desert,
    })
    .unwrap();
    s.execute(&GeoCommand::AddDeposit {
        cell: 1,
        deposit: ResourceDeposit {
            kind: "iron".into(),
            amount: 500,
        },
    })
    .unwrap();
    assert_eq!(s.cells[0].terrain, Terrain::Desert);
    assert_eq!(s.cells[1].deposits.len(), 1);
    s.execute(&GeoCommand::Undo).unwrap();
    s.execute(&GeoCommand::Undo).unwrap();
    assert_eq!(bytes(&s), snapshot);
}

#[test]
fn report_finds_fragments_and_empty_units() {
    let (mut s, _, a, _) = setup();
    s.execute(&GeoCommand::AssignCells {
        unit: a,
        cells: vec![30],
    })
    .unwrap(); // island far away
    let r = s.report();
    assert_eq!(r.fragmented_units, vec![a]);
    let ev = s
        .execute(&GeoCommand::CreateUnit {
            level: AdminLevel::Province,
            name: "Leer".into(),
            parent: None,
        })
        .unwrap();
    assert_eq!(s.report().empty_units, vec![unit_id(&ev, 0)]);
}

#[test]
fn antimeridian_wraps_for_topology() {
    let mut s = seed_state(EditMode::Realism);
    let ev = s
        .execute(&GeoCommand::CreateUnit {
            level: AdminLevel::Province,
            name: "Ring".into(),
            parent: None,
        })
        .unwrap();
    let p = unit_id(&ev, 0);
    // Cell 8 (row 1, column 0) and cell 15 (row 1, column 7) touch across 180°.
    s.execute(&GeoCommand::AssignCells {
        unit: p,
        cells: vec![8, 15],
    })
    .unwrap();
    assert!(s.report().fragmented_units.is_empty());
}

#[test]
fn preview_and_unit_queries() {
    let (s, p, a, b) = setup();
    match s.answer(&GeoQuery::Preview(vec![8, 9, 12])) {
        GeoAnswer::Preview(t, owners) => {
            assert_eq!(t.cells, 3);
            assert_eq!(owners, vec![Some(a), Some(b)]);
        }
        other => panic!("{other:?}"),
    }
    match s.answer(&GeoQuery::Unit(p)) {
        GeoAnswer::Unit(Some((unit, totals, children))) => {
            assert_eq!(unit.name, "Nordmark");
            assert_eq!(totals.cells, 9);
            assert_eq!(children, vec![a, b]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn state_roundtrips_through_canonical_encoding() {
    let (s, ..) = setup();
    let raw = bytes(&s);
    let mut d = Decoder::new(&raw);
    let back = GeoState::decode(&mut d).unwrap();
    d.finish().unwrap();
    assert_eq!(back, s);
    for c in [
        GeoCommand::SplitUnit {
            unit: UnitId(2),
            cells: vec![8],
            name: "Südtal".into(),
        },
        GeoCommand::AddDeposit {
            cell: 1,
            deposit: ResourceDeposit {
                kind: "iron".into(),
                amount: 5,
            },
        },
        GeoCommand::Undo,
    ] {
        let mut e = Encoder::new();
        c.encode(&mut e);
        let raw = e.finish();
        let mut d = Decoder::new(&raw);
        assert_eq!(GeoCommand::decode(&mut d).unwrap(), c);
    }
}

#[test]
fn history_is_bounded() {
    let (mut s, _, a, _) = setup();
    for i in 0..(MAX_HISTORY + 10) {
        s.execute(&GeoCommand::RenameUnit {
            unit: a,
            name: format!("Name {i}"),
        })
        .unwrap();
    }
    assert_eq!(s.history.len(), MAX_HISTORY);
}
