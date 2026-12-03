//! F-19 population through the C ABI, with its link to F-15.

use std::ptr;

use kod_ffi::budget::*;
use kod_ffi::population::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

const MALES: [u64; 7] = [1_500, 1_000, 1_000, 1_000, 1_000, 1_000, 500];
const FEMALES: [u64; 7] = [1_500, 1_000, 1_000, 1_000, 1_000, 1_000, 700];
const SECTORS: [u16; 3] = [4_000, 3_000, 3_000];

fn create() -> *mut KodPopulation {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_population_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
}

fn text(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> String {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0u8; len];
    assert_eq!(f(buf.as_mut_ptr(), len, &mut len), KodStatus::Ok);
    String::from_utf8(buf).unwrap()
}

fn view(h: *mut KodPopulation, polity: u32, region: u32) -> String {
    text(|b, c, l| unsafe { kod_population_view_json(h, polity, region, b, c, l) })
}

fn region(h: *mut KodPopulation, id: u32, polity: u32, provenance: u8) {
    let n = format!("Region {id}");
    assert_eq!(
        code_of(|c| unsafe { kod_population_add_region(h, id, polity, n.as_ptr(), n.len(), c) }),
        0
    );
    let src = "Testdaten";
    assert_eq!(
        code_of(|c| unsafe {
            kod_population_seed_pyramid(
                h,
                id,
                MALES.as_ptr(),
                FEMALES.as_ptr(),
                5_000,
                SECTORS.as_ptr(),
                1,
                1,
                1,
                provenance,
                src.as_ptr(),
                src.len(),
                c,
            )
        }),
        0
    );
}

#[test]
fn population_moves_and_ages_through_the_abi() {
    let h = create();
    assert_eq!(
        code_of(|c| unsafe { kod_population_set_start_year(h, 1938, c) }),
        0
    );
    region(h, 1, 7, 1);
    region(h, 2, 7, 1);
    region(h, 3, 8, 1);
    assert_eq!(
        code_of(|c| unsafe { kod_population_set_start_year(h, 1936, c) }),
        4,
        "fixed once regions exist"
    );
    // Invalid input.
    let bad = [5_000u16, 5_000, 1];
    let src = "x";
    assert_eq!(
        unsafe {
            kod_population_seed_pyramid(
                h,
                1,
                MALES.as_ptr(),
                FEMALES.as_ptr(),
                0,
                bad.as_ptr(),
                1,
                1,
                1,
                0,
                src.as_ptr(),
                1,
                ptr::null_mut(),
            )
        },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        code_of(|c| unsafe { kod_population_migrate(h, 1, 1, 5, 0, 0, c) }),
        3
    );
    assert_eq!(
        code_of(|c| unsafe { kod_population_migrate(h, 1, 9, 5, 0, 0, c) }),
        2
    );
    assert_eq!(
        code_of(|c| unsafe { kod_population_migrate(h, 1, 2, 1_000_000, 0, 0, c) }),
        4
    );
    // Surveyed before the first year, estimated after.
    let v = view(h, 7, 0);
    assert!(
        v.contains("\"year\":1938,\"polity\":7,\"region\":0,\"population\":28400"),
        "{v}"
    );
    assert!(v.contains("\"estimated\":false"), "{v}");
    assert!(v.contains("\"urban_bp\":5000"), "{v}");
    let mortality = [10u16, 2, 3, 4, 8, 16, 80];
    for r in 1..=3 {
        assert_eq!(
            code_of(|c| unsafe { kod_population_set_rates(h, r, 20, mortality.as_ptr(), 20, c) }),
            0
        );
    }
    assert_eq!(
        code_of(|c| unsafe { kod_population_migrate(h, 1, 2, 500, 0, 0, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_population_migrate(h, 3, 1, 200, 0, 0, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_population_migrate(h, 0, 2, 100, 4, 4, c) }),
        0
    );
    assert_eq!(code_of(|c| unsafe { kod_population_advance_year(h, c) }), 0);
    let v = view(h, 7, 0);
    assert!(v.contains("\"year\":1939"), "{v}");
    assert!(v.contains("\"estimated\":true"), "{v}");
    assert!(v.contains("\"in_internal\":500,\"out_internal\":500,\"in_external\":300,\"out_external\":0,\"net_migration\":300"), "{v}");
    assert!(v.contains("\"errors\":0"), "{v}");
    // Crude rates of the seeding year relate to the seeded persons, not to a start of 0.
    let rate = |key: &str| -> u64 {
        let at = v.find(key).expect(key) + key.len();
        v[at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|d| d.parse().ok())
            .expect(key)
    };
    let birth_rate = rate("\"birth_rate\":");
    assert!((10..=30).contains(&birth_rate), "{v}");
    assert!(rate("\"death_rate\":") < 100, "{v}");
    assert!(
        v.contains("\"sources\":[\"Testdaten\",\"Testdaten\",\"Testdaten\"]"),
        "{v}"
    );
    let r2 = view(h, 7, 2);
    assert!(r2.contains("\"region\":2,"), "{r2}");
    // Save and load keep the state.
    let mut len = 0;
    unsafe { kod_population_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_population_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut h2 = ptr::null_mut();
    assert_eq!(
        unsafe { kod_population_load(KOD_ABI_VERSION, buf.as_ptr(), buf.len(), &mut h2) },
        KodStatus::Ok
    );
    assert_eq!(view(h2, 7, 0), view(h, 7, 0));
    unsafe {
        kod_population_destroy(h2);
        kod_population_destroy(h);
    }
}

#[test]
fn household_income_becomes_the_income_tax_base() {
    let h = create();
    region(h, 1, 1, 0);
    let wages = [100i64, 200, 300];
    assert_eq!(
        code_of(|c| unsafe {
            kod_population_set_economy(h, 1, SECTORS.as_ptr(), 1, wages.as_ptr(), 50, 40, c)
        }),
        0
    );
    let v = view(h, 1, 0);
    // Workers: 10 000 adults 15–64 split 40/30/30 → 4000×100 + 3000×200 + 3000×300.
    assert!(v.contains("\"income\":1900000"), "{v}");
    let mut bud = ptr::null_mut();
    assert_eq!(
        unsafe { kod_budget_create(KOD_ABI_VERSION, &mut bud) },
        KodStatus::Ok
    );
    let mut base = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_population_sync_budget(h, bud, 1, c, &mut base) }),
        0
    );
    assert_eq!(base, 1_900_000);
    let cur = "KDS";
    let b = text(|buf, cap, l| unsafe {
        kod_budget_view_json(bud, 1, cur.as_ptr(), 3, 1936, buf, cap, l)
    });
    assert!(b.contains("\"bases\":[1900000,"), "{b}");
    unsafe {
        kod_budget_destroy(bud);
        kod_population_destroy(h);
    }
}
