//! F-21 settlements through the C ABI, with links to F-19, F-15 and F-16.

use std::ptr;

use kod_ffi::budget::*;
use kod_ffi::geography::*;
use kod_ffi::market::*;
use kod_ffi::population::*;
use kod_ffi::settlement::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

const PLAINS: u8 = 0;
const MARSH: u8 = 5;
const OCEAN: u8 = 7;

fn create() -> *mut KodSettlement {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0u8; len];
    assert_eq!(f(buf.as_mut_ptr(), len, &mut len), KodStatus::Ok);
    buf
}

fn text(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> String {
    String::from_utf8(bytes(f)).unwrap()
}

fn view(h: *mut KodSettlement, polity: u32, settlement: u32) -> String {
    text(|b, c, l| unsafe { kod_settlement_view_json(h, polity, settlement, b, c, l) })
}

/// Housing: 2 000, 200 wood, 6 months, 2 ha, 500 places, all land but marsh.
fn housing(h: *mut KodSettlement) {
    let name = "Wohnhäuser";
    let commodities = [5u32];
    let units = [200u64];
    let mask: u16 = 0x7f & !(1 << MARSH);
    assert_eq!(
        code_of(|c| unsafe {
            kod_settlement_add_building_type(
                h,
                1,
                name.as_ptr(),
                name.len(),
                0,
                2_000,
                commodities.as_ptr(),
                units.as_ptr(),
                1,
                6,
                2,
                500,
                mask,
                -5000,
                c,
            )
        }),
        0
    );
}

fn found(
    h: *mut KodSettlement,
    id: u32,
    polity: u32,
    region: u32,
    population: u64,
    terrains: &[u8],
) -> u32 {
    let name = format!("Ort {id}");
    let hectares = vec![20u64; terrains.len()];
    code_of(|c| unsafe {
        kod_settlement_found(
            h,
            id,
            name.as_ptr(),
            name.len(),
            polity,
            region,
            population,
            terrains.as_ptr(),
            hectares.as_ptr(),
            terrains.len(),
            c,
        )
    })
}

#[test]
fn build_queue_and_capacity_after_completion() {
    let h = create();
    housing(h);
    assert_eq!(found(h, 1, 7, 10, 3_000, &[PLAINS, MARSH]), 0);
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_set_funds(h, 7, 10_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_set_goods(h, 7, 5, 1_000, c) }),
        0
    );
    // No housing in the marsh (invalid argument), none on the ocean (bad tag is fine: valid tag).
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_build(h, 1, 1, MARSH, c) }),
        3
    );
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_build(h, 1, 1, OCEAN, c) }),
        3
    );
    assert_eq!(
        unsafe { kod_settlement_build(h, 1, 1, 42, ptr::null_mut()) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_build(h, 1, 1, PLAINS, c) }),
        0
    );
    let v = view(h, 7, 0);
    assert!(
        v.contains("\"account\":{\"funds\":8000,\"goods\":[{\"commodity\":5,\"units\":800}]}"),
        "{v}"
    );
    assert!(
        v.contains("\"housing\":{\"capacity\":0,\"housed\":0,\"homeless\":3000,\"vacant\":0}"),
        "{v}"
    );
    assert!(
        v.contains(
            "\"queue\":[{\"order\":1,\"type\":1,\"terrain\":0,\"months\":6,\"months_left\":6"
        ),
        "{v}"
    );
    assert!(
        v.contains("\"palette\":[{\"type\":1,\"availability\":0,\"terrain\":0}]"),
        "{v}"
    );
    for _ in 0..6 {
        assert_eq!(
            code_of(|c| unsafe { kod_settlement_advance_month(h, c) }),
            0
        );
    }
    let v = view(h, 7, 1);
    assert!(v.contains("\"capacity\":[500,0,0,0,0,0,0]"), "{v}");
    assert!(
        v.contains("\"buildings\":[{\"type\":1,\"terrain\":0,\"count\":1}]"),
        "{v}"
    );
    assert!(v.contains("\"period\":[1936,7]"), "{v}");
    assert!(v.contains("\"errors\":0"), "{v}");
    // Cancel and demolish codes.
    assert_eq!(code_of(|c| unsafe { kod_settlement_cancel(h, 99, c) }), 2);
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_demolish(h, 1, 1, PLAINS, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_demolish(h, 1, 1, PLAINS, c) }),
        4
    );
    unsafe { kod_settlement_destroy(h) };
}

#[test]
fn save_load_roundtrip_and_fixture() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_create_fixture(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    let before = view(h, 1, 0);
    assert!(before.contains("\"errors\":0"), "{before}");
    assert!(before.contains("\"name\":\"Hauptstadt\""), "{before}");
    let bytes = bytes(|b, c, l| unsafe { kod_settlement_save(h, b, c, l) });
    let mut back = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut back) },
        KodStatus::Ok
    );
    assert_eq!(view(back, 1, 0), before);
    let mut broken = bytes.clone();
    broken.truncate(bytes.len() / 2);
    let mut none = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut none) },
        KodStatus::InvalidSave
    );
    unsafe {
        kod_settlement_destroy(h);
        kod_settlement_destroy(back);
    }
}

#[test]
fn links_to_population_budget_and_market() {
    // F-19: region 10 of polity 7 with 14 200 inhabitants.
    let mut pop = ptr::null_mut();
    assert_eq!(
        unsafe { kod_population_create(KOD_ABI_VERSION, &mut pop) },
        KodStatus::Ok
    );
    let males = [1_500u64, 1_000, 1_000, 1_000, 1_000, 1_000, 500];
    let females = [1_500u64, 1_000, 1_000, 1_000, 1_000, 1_000, 700];
    let sectors = [4_000u16, 3_000, 3_000];
    let name = "Region";
    let src = "Testdaten";
    assert_eq!(
        code_of(|c| unsafe { kod_population_add_region(pop, 10, 7, name.as_ptr(), name.len(), c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_population_seed_pyramid(
                pop,
                10,
                males.as_ptr(),
                females.as_ptr(),
                5_000,
                sectors.as_ptr(),
                1,
                1,
                1,
                0,
                src.as_ptr(),
                src.len(),
                c,
            )
        }),
        0
    );
    let h = create();
    housing(h);
    assert_eq!(found(h, 1, 7, 10, 3_000, &[PLAINS]), 0);
    assert_eq!(found(h, 2, 7, 10, 1_000, &[PLAINS]), 0);
    assert_eq!(found(h, 3, 7, 11, 500, &[PLAINS]), 0);
    let mut count = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_sync_population(h, pop, 7, c, &mut count) }),
        0
    );
    assert_eq!(count, 2);
    let v = view(h, 7, 0);
    // 14 200 split 3:1; region 11 has no population data and stays.
    assert!(
        v.contains("\"id\":1,\"name\":\"Ort 1\",\"region\":10,\"kind\":1,\"population\":10650"),
        "{v}"
    );
    assert!(
        v.contains("\"id\":2,\"name\":\"Ort 2\",\"region\":10,\"kind\":1,\"population\":3550"),
        "{v}"
    );
    assert!(
        v.contains("\"id\":3,\"name\":\"Ort 3\",\"region\":11,\"kind\":0,\"population\":500"),
        "{v}"
    );

    // F-15: cash of the treasury in DEM.
    let mut budget = ptr::null_mut();
    assert_eq!(
        unsafe { kod_budget_create(KOD_ABI_VERSION, &mut budget) },
        KodStatus::Ok
    );
    let dem = "DEM";
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_open_treasury(budget, 7, dem.as_ptr(), dem.len(), 123_456, 1936, 1, 1, c)
        }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_settlement_sync_budget(h, budget, 7, dem.as_ptr(), dem.len(), c)
        }),
        0
    );
    assert!(view(h, 7, 0).contains("\"funds\":123456"));
    let bad = "dm";
    assert_eq!(
        unsafe {
            kod_settlement_sync_budget(h, budget, 7, bad.as_ptr(), bad.len(), ptr::null_mut())
        },
        KodStatus::InvalidArgument
    );

    // F-16: goods are the stocks of the polity's markets.
    let mut m = ptr::null_mut();
    assert_eq!(
        unsafe { kod_market_create(KOD_ABI_VERSION, &mut m) },
        KodStatus::Ok
    );
    let wood = "Holz";
    let unit = "fm";
    assert_eq!(
        code_of(|c| unsafe {
            kod_market_add_commodity(
                m,
                5,
                wood.as_ptr(),
                wood.len(),
                0,
                unit.as_ptr(),
                unit.len(),
                20,
                0,
                c,
            )
        }),
        0
    );
    for id in [1u32, 2] {
        let n = format!("Markt {id}");
        assert_eq!(
            code_of(|c| unsafe { kod_market_add_market(m, id, n.as_ptr(), n.len(), 7, true, c) }),
            0
        );
        assert_eq!(code_of(|c| unsafe { kod_market_seed(m, id, 5, 300, c) }), 0);
    }
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_sync_market(h, m, 7, c) }),
        0
    );
    assert!(view(h, 7, 0).contains("\"goods\":[{\"commodity\":5,\"units\":600}]"));
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_build(h, 1, 1, PLAINS, c) }),
        0
    );
    // #169: synchronising again with unchanged sources keeps the costs paid.
    let account = |v: &str| {
        let at = v.find("\"account\":").expect("account");
        v[at..at + v[at..].find('}').expect("end") + 1].to_string()
    };
    let paid = account(&view(h, 7, 0));
    assert!(!paid.contains("\"funds\":123456"), "{paid}");
    assert_eq!(
        code_of(|c| unsafe {
            kod_settlement_sync_budget(h, budget, 7, dem.as_ptr(), dem.len(), c)
        }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_sync_market(h, m, 7, c) }),
        0
    );
    assert_eq!(account(&view(h, 7, 0)), paid);

    assert_eq!(
        unsafe { kod_settlement_sync_market(h, ptr::null_mut(), 7, ptr::null_mut()) },
        KodStatus::NullPointer
    );
    unsafe {
        kod_settlement_destroy(h);
        kod_population_destroy(pop);
        kod_budget_destroy(budget);
        kod_market_destroy(m);
    }
}

#[test]
fn null_and_abi_checks() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_create(KOD_ABI_VERSION + 1, &mut h) },
        KodStatus::AbiMismatch
    );
    assert_eq!(
        unsafe { kod_settlement_advance_month(ptr::null_mut(), ptr::null_mut()) },
        KodStatus::NullPointer
    );
    unsafe { kod_settlement_destroy(ptr::null_mut()) };
}

fn geo_unit(g: *mut KodGeo, name: &str, cells: &[u32]) -> (u32, u32) {
    let (mut code, mut province) = (u32::MAX, 0);
    let p = "Provinz";
    assert_eq!(
        unsafe { kod_geo_create_unit(g, 1, p.as_ptr(), p.len(), 0, &mut code, &mut province) },
        KodStatus::Ok
    );
    let mut unit = 0;
    assert_eq!(
        unsafe {
            kod_geo_create_unit(
                g,
                2,
                name.as_ptr(),
                name.len(),
                province,
                &mut code,
                &mut unit,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(
        code_of(|c| unsafe { kod_geo_assign_cells(g, unit, cells.as_ptr(), cells.len(), c) }),
        0
    );
    (province, unit)
}

/// #168: land of a settlement follows the terrain of its map unit.
#[test]
fn found_in_unit_uses_map_terrain() {
    let h = create();
    let mut g = ptr::null_mut();
    assert_eq!(
        unsafe { kod_geo_create_seed(KOD_ABI_VERSION, 1, &mut g) },
        KodStatus::Ok
    );
    // Seed cells 0, 8 are plains, 1, 9 hills.
    let (west_province, west) = geo_unit(g, "Westtal", &[0, 1, 8, 9]);
    let name = "Weststadt";
    assert_eq!(
        code_of(|c| unsafe {
            kod_settlement_found_in_unit(h, g, west, 1, name.as_ptr(), name.len(), 7, 100, c)
        }),
        0
    );
    let v = view(h, 7, 1);
    assert!(
        v.contains("{\"terrain\":0,\"total_ha\":250,")
            && v.contains("{\"terrain\":1,\"total_ha\":250,"),
        "{v}"
    );
    assert!(v.contains("\"region\":"), "{v}");
    // A unit of tundra only (ice) has no buildable land: founding is rejected.
    let tundra = [4u32, 5];
    assert_eq!(
        code_of(|c| unsafe { kod_geo_set_terrain(g, tundra.as_ptr(), tundra.len(), 7, c) }),
        0
    );
    let (north, _) = geo_unit(g, "Eisland", &tundra);
    let ice = "Eisdorf";
    assert_ne!(
        code_of(|c| unsafe {
            kod_settlement_found_in_unit(h, g, north, 2, ice.as_ptr(), ice.len(), 7, 100, c)
        }),
        0
    );
    // A province counts the cells of its districts.
    let prov = "Provinzstadt";
    assert_eq!(
        code_of(|c| unsafe {
            kod_settlement_found_in_unit(
                h,
                g,
                west_province,
                4,
                prov.as_ptr(),
                prov.len(),
                7,
                100,
                c,
            )
        }),
        0
    );
    assert!(view(h, 7, 4).contains("{\"terrain\":1,\"total_ha\":250,"));
    // Without a geography the game's default land applies.
    let free = "Freistadt";
    assert_eq!(
        code_of(|c| unsafe {
            kod_settlement_found_in_unit(
                h,
                ptr::null_mut(),
                99,
                3,
                free.as_ptr(),
                free.len(),
                7,
                100,
                c,
            )
        }),
        0
    );
    assert!(view(h, 7, 3).contains("{\"terrain\":0,\"total_ha\":300,"));
    unsafe {
        kod_settlement_destroy(h);
        kod_geo_destroy(g);
    }
}

/// #175: after loading a save with a queued command, a call reports its own outcome.
#[test]
fn reports_own_outcome_after_load() {
    use kod_core::{ActorId, CommandEnvelope, SaveFile, SimDate, Simulation};
    use kod_settlement::{SettlementCommand, SettlementDomain};
    let mut sim: Simulation<SettlementDomain> = Simulation::new(
        0,
        SimDate::new_year(2026).expect("valid"),
        kod_settlement::seed_fixture(),
    );
    sim.submit(CommandEnvelope {
        actor: ActorId::new(1),
        sequence: 1,
        execute_at: sim.next_tick(),
        command: SettlementCommand::AdvanceMonth,
    })
    .expect("queued");
    let bytes = SaveFile::write(&sim);
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut h) },
        KodStatus::Ok
    );
    // Ocean (tag 7) is not buildable: rejected although the queued month runs first.
    assert_ne!(
        code_of(|c| unsafe { kod_settlement_build(h, 1, 1, 7, c) }),
        0
    );
    unsafe { kod_settlement_destroy(h) };
}

/// F-19 handle with region 10 of polity 7 (14 200 inhabitants, test data).
fn population_region_10() -> *mut KodPopulation {
    let mut pop = ptr::null_mut();
    assert_eq!(
        unsafe { kod_population_create(KOD_ABI_VERSION, &mut pop) },
        KodStatus::Ok
    );
    let males = [1_500u64, 1_000, 1_000, 1_000, 1_000, 1_000, 500];
    let females = [1_500u64, 1_000, 1_000, 1_000, 1_000, 1_000, 700];
    let sectors = [4_000u16, 3_000, 3_000];
    let (name, src) = ("Region", "Testdaten");
    assert_eq!(
        code_of(|c| unsafe { kod_population_add_region(pop, 10, 7, name.as_ptr(), name.len(), c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_population_seed_pyramid(
                pop,
                10,
                males.as_ptr(),
                females.as_ptr(),
                5_000,
                sectors.as_ptr(),
                1,
                1,
                1,
                0,
                src.as_ptr(),
                src.len(),
                c,
            )
        }),
        0
    );
    pop
}

/// #185: a month queued in a loaded save (due now or one tick later) runs
/// before the population sync reads the state, so its movement is kept.
#[test]
fn sync_population_runs_queued_month_first() {
    for later in [false, true] {
        sync_after_queued_month(later);
    }
}

fn sync_after_queued_month(later: bool) {
    use kod_core::{ActorId, CommandEnvelope, SaveFile, SimDate, Simulation};
    use kod_settlement::{SettlementCommand as C, SettlementDomain, SettlementState, Terrain};
    let mut s = SettlementState::new();
    s.execute(&C::AddBuildingType(
        kod_settlement::seed_catalogue()[0].clone(),
    ))
    .expect("type");
    // A (region 11, unknown to F-19) has one finished house; B (region 10) is homeless.
    for (id, region, people) in [(1u32, 11u32, 0u64), (2, 10, 1_000)] {
        s.execute(&C::Found {
            id,
            name: format!("Ort {id}"),
            polity: 7,
            region,
            population: people,
            land: vec![(Terrain::Plains, 20)],
        })
        .expect("found");
    }
    s.buildings.insert((1, (1, Terrain::Plains)), 1);
    s.land.get_mut(&(1, Terrain::Plains)).expect("land").used_ha = 2;
    assert!(s.check().is_empty(), "{:?}", s.check());
    let mut sim: Simulation<SettlementDomain> =
        Simulation::new(0, SimDate::new_year(2026).expect("valid"), s);
    sim.submit(CommandEnvelope {
        actor: ActorId::new(1),
        sequence: 1,
        execute_at: if later {
            sim.next_tick().next()
        } else {
            sim.next_tick()
        },
        command: C::AdvanceMonth,
    })
    .expect("queued");
    let bytes = SaveFile::write(&sim);
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut h) },
        KodStatus::Ok
    );
    let pop = population_region_10();
    let mut count = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_sync_population(h, pop, 7, c, &mut count) }),
        0
    );
    let v = view(h, 7, 0);
    // The queued month moved 100 of B's homeless to A; the sync keeps it: 14 200 − 100.
    assert!(
        v.contains("\"id\":1,\"name\":\"Ort 1\",\"region\":11,\"kind\":0,\"population\":100"),
        "{v}"
    );
    assert!(
        v.contains("\"id\":2,\"name\":\"Ort 2\",\"region\":10,\"kind\":1,\"population\":14100"),
        "{v}"
    );
    unsafe {
        kod_settlement_destroy(h);
        kod_population_destroy(pop);
    }
}
