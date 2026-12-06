use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};
use kod_settlement::fixture_goods::{STEEL, WOOD};
use kod_settlement::*;

use SettlementCommand as C;

fn ok(s: &mut SettlementState, c: C) -> Vec<SettlementEvent> {
    let ev = s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
    assert!(s.check().is_empty(), "{:?}", s.check());
    ev
}

fn err(s: &SettlementState, c: C) -> CommandError {
    s.validate(&c).expect_err("must be rejected")
}

fn conflict(s: &SettlementState, c: C) {
    assert!(matches!(err(s, c), CommandError::Conflict(_)));
}

fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(v: &T) {
    let mut enc = Encoder::new();
    enc.put(v);
    let bytes = enc.finish();
    let mut dec = Decoder::new(&bytes);
    let back: T = dec.get().expect("decode");
    dec.finish().expect("no trailing bytes");
    assert_eq!(&back, v);
}

/// Catalogue, one town of polity 1 on plains and marsh with money and wood.
fn base() -> SettlementState {
    let mut s = SettlementState::new();
    for t in seed_catalogue() {
        ok(&mut s, C::AddBuildingType(t));
    }
    ok(
        &mut s,
        C::Found {
            id: 1,
            name: "Stadt".into(),
            polity: 1,
            region: 7,
            population: 3_000,
            land: vec![(Terrain::Plains, 20), (Terrain::Marsh, 10)],
        },
    );
    ok(
        &mut s,
        C::SetFunds {
            polity: 1,
            funds: 50_000,
        },
    );
    ok(
        &mut s,
        C::SetGoods {
            polity: 1,
            commodity: WOOD,
            units: 5_000,
        },
    );
    s
}

fn build(s: &mut SettlementState, building: BuildingTypeId, terrain: Terrain) -> OrderId {
    let ev = ok(
        s,
        C::Build {
            settlement: 1,
            building,
            terrain,
        },
    );
    match ev[0] {
        SettlementEvent::Ordered(o) => o,
        ref e => panic!("unexpected {e:?}"),
    }
}

fn months(s: &mut SettlementState, n: u32) {
    for _ in 0..n {
        ok(s, C::AdvanceMonth);
    }
}

#[test]
fn building_costs_money_and_goods_at_once() {
    let mut s = base();
    build(&mut s, 1, Terrain::Plains);
    assert_eq!(s.funds(1), 48_000);
    assert_eq!(s.goods(1, WOOD), 4_800);
    assert_eq!(s.land_of(1, Terrain::Plains).used_ha, 2);
    assert_eq!(s.ledger.len(), 1);
    assert_eq!(s.ledger[0].amount, 2_000);
}

#[test]
fn capacity_only_after_completion() {
    let mut s = base();
    build(&mut s, 1, Terrain::Plains);
    months(&mut s, 5);
    assert_eq!(s.capacity(1)[Category::Housing as usize], 0);
    assert_eq!(s.housing(1).homeless, 3_000);
    let ev = ok(&mut s, C::AdvanceMonth);
    assert!(ev.contains(&SettlementEvent::Completed(1, 1, 1)));
    assert_eq!(s.capacity(1)[Category::Housing as usize], 500);
    assert_eq!(s.count(1, 1), 1);
    assert!(s.orders.is_empty());
    let h = s.housing(1);
    assert_eq!(
        (h.capacity, h.housed, h.homeless, h.vacant),
        (500, 500, 2_500, 0)
    );
}

#[test]
fn queue_respects_slots_and_priority() {
    let mut s = base(); // town: two slots
    let a = build(&mut s, 7, Terrain::Plains); // 3 months
    let b = build(&mut s, 7, Terrain::Plains);
    let c = build(&mut s, 1, Terrain::Plains); // 6 months, waits
    ok(&mut s, C::AdvanceMonth);
    assert_eq!(s.orders[&c].months_left, 6);
    ok(&mut s, C::Prioritise(c));
    assert_eq!(s.queues[&1], vec![c, a, b]);
    ok(&mut s, C::AdvanceMonth);
    assert_eq!(s.orders[&c].months_left, 5);
    assert_eq!(s.orders[&a].months_left, 1);
    assert_eq!(s.orders[&b].months_left, 2);
}

#[test]
fn no_buildings_on_invalid_terrain() {
    let mut s = base();
    // Housing may not stand in the marsh, a factory not on hills, nothing on ocean.
    assert!(matches!(
        err(
            &s,
            C::Build {
                settlement: 1,
                building: 1,
                terrain: Terrain::Marsh
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::Build {
                settlement: 1,
                building: 1,
                terrain: Terrain::Ocean
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    // Allowed terrain the settlement does not own: no land.
    conflict(
        &s,
        C::Build {
            settlement: 1,
            building: 1,
            terrain: Terrain::Hills,
        },
    );
    // Settlements cannot be founded on ocean or ice.
    assert!(matches!(
        err(
            &s,
            C::Found {
                id: 2,
                name: "Atlantis".into(),
                polity: 1,
                region: 1,
                population: 0,
                land: vec![(Terrain::Ocean, 10)],
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::AddLand {
                settlement: 1,
                terrain: Terrain::Ice,
                hectares: 5
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    // Land of a valid terrain can be added and then used.
    ok(
        &mut s,
        C::AddLand {
            settlement: 1,
            terrain: Terrain::Hills,
            hectares: 5,
        },
    );
    build(&mut s, 1, Terrain::Hills);
}

#[test]
fn not_enough_land_funds_or_goods_is_rejected_without_change() {
    let mut s = base();
    for _ in 0..10 {
        build(&mut s, 1, Terrain::Plains); // 2 ha each: 20 ha used
    }
    let before = s.clone();
    conflict(
        &s,
        C::Build {
            settlement: 1,
            building: 7,
            terrain: Terrain::Plains,
        },
    );
    assert_eq!(s.availability(1, 7), (Availability::Land, None));
    assert_eq!(s, before);

    let mut s = base();
    ok(
        &mut s,
        C::SetFunds {
            polity: 1,
            funds: 1_999,
        },
    );
    conflict(
        &s,
        C::Build {
            settlement: 1,
            building: 1,
            terrain: Terrain::Plains,
        },
    );
    assert_eq!(s.availability(1, 1).0, Availability::Funds);

    let mut s = base();
    ok(
        &mut s,
        C::SetGoods {
            polity: 1,
            commodity: WOOD,
            units: 199,
        },
    );
    conflict(
        &s,
        C::Build {
            settlement: 1,
            building: 1,
            terrain: Terrain::Plains,
        },
    );
    assert_eq!(s.availability(1, 1).0, Availability::Goods);
}

#[test]
fn epoch_rule_and_sandbox() {
    let mut s = base();
    ok(
        &mut s,
        C::SetGoods {
            polity: 1,
            commodity: STEEL,
            units: 500,
        },
    );
    // 1936 is after 1760: the factory is available.
    assert_eq!(s.availability(1, 3).0, Availability::Available);
    let mut early = SettlementState::new();
    ok(&mut early, C::SetStart((1700, 1)));
    for t in seed_catalogue() {
        ok(&mut early, C::AddBuildingType(t));
    }
    ok(
        &mut early,
        C::Found {
            id: 1,
            name: "Stadt".into(),
            polity: 1,
            region: 1,
            population: 100,
            land: vec![(Terrain::Plains, 50)],
        },
    );
    ok(
        &mut early,
        C::SetFunds {
            polity: 1,
            funds: 50_000,
        },
    );
    ok(
        &mut early,
        C::SetGoods {
            polity: 1,
            commodity: STEEL,
            units: 500,
        },
    );
    ok(
        &mut early,
        C::SetGoods {
            polity: 1,
            commodity: WOOD,
            units: 500,
        },
    );
    assert_eq!(early.availability(1, 3).0, Availability::Epoch);
    conflict(
        &early,
        C::Build {
            settlement: 1,
            building: 3,
            terrain: Terrain::Plains,
        },
    );
    ok(
        &mut early,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Test".into(),
        },
    );
    assert_eq!(early.availability(1, 3).0, Availability::Available);
    ok(
        &mut early,
        C::Build {
            settlement: 1,
            building: 3,
            terrain: Terrain::Plains,
        },
    );
}

#[test]
fn cancel_refunds_remaining_months_and_frees_land() {
    let mut s = base();
    let o = build(&mut s, 8, Terrain::Plains); // monument: 20,000, 24 months, 4 ha
    months(&mut s, 6);
    let ev = ok(&mut s, C::Cancel(o));
    assert!(ev.contains(&SettlementEvent::Cancelled(o, 15_000)));
    assert_eq!(s.funds(1), 50_000 - 20_000 + 15_000);
    assert_eq!(s.goods(1, WOOD), 4_500); // goods are used up
    assert_eq!(s.land_of(1, Terrain::Plains).used_ha, 0);
    assert_eq!(s.ledger.last().map(|b| b.amount), Some(-15_000));
    assert!(s.queues[&1].is_empty());
    assert_eq!(refund(20_000, 24, 18), 15_000);
    assert_eq!(refund(1_000, 3, 1), 333);
}

#[test]
fn demolish_frees_land_and_capacity() {
    let mut s = base();
    build(&mut s, 5, Terrain::Plains);
    months(&mut s, 6);
    assert_eq!(s.capacity(1)[Category::School as usize], 300);
    ok(
        &mut s,
        C::Demolish {
            settlement: 1,
            building: 5,
            terrain: Terrain::Plains,
        },
    );
    assert_eq!(s.capacity(1)[Category::School as usize], 0);
    assert_eq!(s.land_of(1, Terrain::Plains).used_ha, 0);
    conflict(
        &s,
        C::Demolish {
            settlement: 1,
            building: 5,
            terrain: Terrain::Plains,
        },
    );
}

#[test]
fn homeless_move_to_vacant_housing_of_the_same_polity() {
    let mut s = base();
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Dorf".into(),
            polity: 1,
            region: 8,
            population: 0,
            land: vec![(Terrain::Plains, 10)],
        },
    );
    ok(
        &mut s,
        C::Found {
            id: 3,
            name: "Fremd".into(),
            polity: 2,
            region: 9,
            population: 0,
            land: vec![(Terrain::Plains, 10)],
        },
    );
    ok(
        &mut s,
        C::Build {
            settlement: 2,
            building: 1,
            terrain: Terrain::Plains,
        },
    );
    // The town has two slots, the village one: housing in the village takes six months.
    let mut moved = Vec::new();
    for _ in 0..7 {
        for e in ok(&mut s, C::AdvanceMonth) {
            if let SettlementEvent::Moved(a, b, n) = e {
                moved.push((a, b, n));
            }
        }
    }
    // 3,000 homeless in the town, 10 % move per month, the village has 500 places.
    assert_eq!(moved, vec![(1, 2, 300), (1, 2, 200)]);
    assert_eq!(s.settlements[&1].population, 2_500);
    assert_eq!(s.settlements[&2].population, 500);
    assert_eq!(s.settlements[&3].population, 0);
    let total: u64 = s
        .settlements
        .values()
        .filter(|x| x.polity == 1)
        .map(|x| x.population)
        .sum();
    assert_eq!(total, 3_000);
    assert_eq!(s.movements.len(), 2);
}

#[test]
fn settlement_kind_and_slots() {
    assert_eq!(SettlementKind::of(1_999), SettlementKind::Village);
    assert_eq!(SettlementKind::of(2_000), SettlementKind::Town);
    assert_eq!(SettlementKind::of(20_000), SettlementKind::City);
    assert_eq!(SettlementKind::City.slots(), 4);
    let mut s = base();
    ok(
        &mut s,
        C::SetPopulation {
            settlement: 1,
            population: 50,
        },
    );
    assert_eq!(s.view(1).map(|v| v.slots), Some(1));
}

#[test]
fn validation_rejects_bad_input() {
    let s = base();
    let mut bad = seed_catalogue()[0].clone();
    bad.id = 99;
    bad.terrains = Terrain::Ocean.bit();
    assert!(matches!(
        err(&s, C::AddBuildingType(bad.clone())),
        CommandError::InvalidArgument(_)
    ));
    bad.terrains = ALL_LAND;
    bad.months = 0;
    assert!(matches!(
        err(&s, C::AddBuildingType(bad)),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(&s, C::Cancel(42)),
        CommandError::UnknownTarget(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::Build {
                settlement: 9,
                building: 1,
                terrain: Terrain::Plains
            }
        ),
        CommandError::UnknownTarget(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::SetFunds {
                polity: 1,
                funds: -1
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    conflict(&s, C::SetStart((1800, 1)));
}

#[test]
fn seed_fixture_is_consistent() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    let capital = s.view(1).expect("capital");
    assert_eq!(capital.kind, SettlementKind::City);
    assert_eq!(capital.housing.capacity, 8_000);
    assert_eq!(capital.queue.len(), 5);
    assert_eq!(capital.slots, 4);
    // Only the first four orders progressed.
    assert_eq!(capital.queue[4].months_left, 24);
    assert_eq!(capital.queue[0].months_left, 5);
    let village = s.view(2).expect("village");
    assert_eq!(village.housing.capacity, 3_000);
    assert!(!s.movements.is_empty());
    let palette = s.palette(3);
    assert_eq!(palette.len(), 8);
    // The mountain village has no flat land for a factory.
    assert_eq!(palette[2].availability, Availability::Terrain);
    // Population of polity 1 is unchanged by movement.
    let total: u64 = s
        .settlements
        .values()
        .filter(|x| x.polity == 1)
        .map(|x| x.population)
        .sum();
    assert_eq!(total, 26_200);
}

#[test]
fn codec_roundtrip_and_determinism() {
    let s = seed_fixture();
    roundtrip(&s);
    for c in [
        C::AddBuildingType(seed_catalogue()[2].clone()),
        C::Found {
            id: 5,
            name: "Neu".into(),
            polity: 1,
            region: 2,
            population: 10,
            land: vec![(Terrain::Coast, 3)],
        },
        C::AddLand {
            settlement: 1,
            terrain: Terrain::Desert,
            hectares: 4,
        },
        C::SetPopulation {
            settlement: 1,
            population: 9,
        },
        C::SetFunds {
            polity: 1,
            funds: 5,
        },
        C::SetGoods {
            polity: 1,
            commodity: 3,
            units: 7,
        },
        C::Build {
            settlement: 1,
            building: 2,
            terrain: Terrain::Hills,
        },
        C::Cancel(3),
        C::Prioritise(4),
        C::Demolish {
            settlement: 1,
            building: 1,
            terrain: Terrain::Plains,
        },
        C::AdvanceMonth,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "x".into(),
        },
        C::SetStart((1900, 3)),
    ] {
        roundtrip(&c);
    }
    for e in [
        SettlementEvent::Moved(1, 2, 3),
        SettlementEvent::Completed(1, 2, 3),
        SettlementEvent::Cancelled(1, -5),
        SettlementEvent::Month((1937, 2)),
    ] {
        roundtrip(&e);
    }
    assert_eq!(seed_fixture(), s);
}

/// #164: movement never lifts a settlement above `MAX_PEOPLE`; the state stays loadable.
#[test]
fn movement_respects_population_limit() {
    let mut s = base();
    // 220,000 completed houses (110 million places) on enough plains.
    s.buildings.insert((1, (1, Terrain::Plains)), 220_000);
    s.land.insert(
        (1, Terrain::Plains),
        Land {
            total_ha: 500_000,
            used_ha: 440_000,
        },
    );
    ok(
        &mut s,
        C::SetPopulation {
            settlement: 1,
            population: MAX_PEOPLE - 1,
        },
    );
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Dorf".into(),
            polity: 1,
            region: 8,
            population: 1_000,
            land: vec![(Terrain::Plains, 10)],
        },
    );
    months(&mut s, 2);
    assert_eq!(s.settlements[&1].population, MAX_PEOPLE);
    assert_eq!(s.settlements[&2].population, 999);
    roundtrip(&s);
}

/// #165: adding land never overflows; the request is rejected.
#[test]
fn add_land_rejects_overflow() {
    let s = base();
    for hectares in [u64::MAX, MAX_AREA_HA] {
        assert!(matches!(
            err(
                &s,
                C::AddLand {
                    settlement: 1,
                    terrain: Terrain::Plains,
                    hectares,
                },
            ),
            CommandError::InvalidArgument(_)
        ));
    }
}

/// #166: an order listed twice in a queue is an invariant error (a save with it is rejected).
#[test]
fn duplicate_queue_entry_is_invalid() {
    let mut s = base();
    build(&mut s, 1, Terrain::Plains);
    build(&mut s, 1, Terrain::Plains);
    s.queues.insert(1, vec![1, 1]);
    assert!(
        s.check().iter().any(|e| e.contains("listed twice")),
        "{:?}",
        s.check()
    );
}

/// #169: synchronising again keeps construction costs paid; deficits are not lost.
#[test]
fn sync_keeps_costs_paid() {
    let mut s = base();
    ok(
        &mut s,
        C::SyncFunds {
            polity: 1,
            source: 10_000,
        },
    );
    ok(
        &mut s,
        C::SyncGoods {
            polity: 1,
            commodity: WOOD,
            source: 1_000,
        },
    );
    assert_eq!((s.funds(1), s.goods(1, WOOD)), (10_000, 1_000));
    build(&mut s, 1, Terrain::Plains);
    assert_eq!((s.funds(1), s.goods(1, WOOD)), (8_000, 800));
    // Unchanged sources: costs stay paid.
    ok(
        &mut s,
        C::SyncFunds {
            polity: 1,
            source: 10_000,
        },
    );
    ok(
        &mut s,
        C::SyncGoods {
            polity: 1,
            commodity: WOOD,
            source: 1_000,
        },
    );
    assert_eq!((s.funds(1), s.goods(1, WOOD)), (8_000, 800));
    // Sources fall below the costs and recover: the deficit is kept.
    ok(
        &mut s,
        C::SyncFunds {
            polity: 1,
            source: 0,
        },
    );
    ok(
        &mut s,
        C::SyncGoods {
            polity: 1,
            commodity: WOOD,
            source: 100,
        },
    );
    assert_eq!((s.funds(1), s.goods(1, WOOD)), (0, 0));
    ok(
        &mut s,
        C::SyncFunds {
            polity: 1,
            source: 10_000,
        },
    );
    ok(
        &mut s,
        C::SyncGoods {
            polity: 1,
            commodity: WOOD,
            source: 1_000,
        },
    );
    assert_eq!((s.funds(1), s.goods(1, WOOD)), (8_000, 800));
    roundtrip(&s);
}

/// #174: a refund never lifts the funds above `MAX_MONEY`.
#[test]
fn refund_respects_money_limit() {
    let mut s = base();
    let o = build(&mut s, 1, Terrain::Plains);
    ok(
        &mut s,
        C::SetFunds {
            polity: 1,
            funds: MAX_MONEY,
        },
    );
    ok(&mut s, C::Cancel(o));
    assert_eq!(s.funds(1), MAX_MONEY);
}

/// Saves of schema version 1 (v0.14.0) still load.
#[test]
fn migrates_schema_version_1() {
    use kod_core::Domain;
    let s = seed_fixture();
    let mut enc = Encoder::new();
    enc.put(&s.period);
    enc.put(&s.mode);
    enc.put(&s.types);
    enc.put(&s.settlements);
    enc.put(&s.land);
    enc.put(&s.buildings);
    enc.put(&s.orders);
    enc.put(&s.queues);
    enc.put(&s.accounts);
    enc.put(&s.ledger);
    enc.put(&s.movements);
    enc.put(&s.next_order);
    enc.put(&s.mode_log);
    let back = SettlementDomain::migrate(1, &enc.finish()).expect("migrate");
    // Used goods are restored from buildings and open orders.
    assert!(!back.consumed.is_empty());
    assert!(back.check().is_empty(), "{:?}", back.check());
    let mut same = back.clone();
    same.consumed = s.consumed.clone();
    assert_eq!(same, s);
    assert!(SettlementDomain::migrate(3, &[]).is_err());
}

/// #168: land from map cells by share; ocean and ice are lost.
#[test]
fn land_follows_cell_terrain() {
    assert_eq!(
        land_from_cells(&[(Terrain::Plains, 1), (Terrain::Hills, 2)]),
        vec![(Terrain::Plains, 167), (Terrain::Hills, 333)]
    );
    assert_eq!(
        land_from_cells(&[(Terrain::Ice, 3), (Terrain::Forest, 1)]),
        vec![(Terrain::Forest, 125)]
    );
    assert!(land_from_cells(&[(Terrain::Ice, 4)]).is_empty());
    assert_eq!(
        land_from_cells(&[]).iter().map(|x| x.1).sum::<u64>(),
        SETTLEMENT_LAND_HA
    );
}

/// #171: a settlement changes hands with its province.
#[test]
fn transfer_hands_settlement_over() {
    let mut s = base();
    build(&mut s, 1, Terrain::Plains);
    ok(
        &mut s,
        C::Transfer {
            settlement: 1,
            polity: 2,
        },
    );
    assert_eq!(s.settlements[&1].polity, 2);
    assert_eq!(s.view(1).expect("view").queue.len(), 1);
    // A cancelled order refunds the polity that paid it.
    let before = (s.funds(1), s.funds(2));
    let order = s.view(1).expect("view").queue[0].id;
    ok(&mut s, C::Cancel(order));
    assert!(s.funds(1) > before.0);
    assert_eq!(s.funds(2), before.1);
    conflict(
        &s,
        C::Transfer {
            settlement: 1,
            polity: 2,
        },
    );
    err(
        &s,
        C::Transfer {
            settlement: 9,
            polity: 2,
        },
    );
}

/// #176: the palette shows a full build queue.
#[test]
fn palette_shows_full_queue() {
    let mut s = base();
    ok(
        &mut s,
        C::AddLand {
            settlement: 1,
            terrain: Terrain::Plains,
            hectares: 1_000,
        },
    );
    ok(
        &mut s,
        C::SetFunds {
            polity: 1,
            funds: 10_000_000,
        },
    );
    ok(
        &mut s,
        C::SetGoods {
            polity: 1,
            commodity: WOOD,
            units: 1_000_000,
        },
    );
    for _ in 0..MAX_QUEUE {
        build(&mut s, 1, Terrain::Plains);
    }
    assert_eq!(s.palette(1)[0].availability, Availability::Queue);
}
