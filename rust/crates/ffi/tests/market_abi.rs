//! F-16 markets through the C ABI, with its link to F-19.

use std::ptr;

use kod_ffi::market::*;
use kod_ffi::population::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn create() -> *mut KodMarket {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_market_create(KOD_ABI_VERSION, &mut h) },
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

fn view(h: *mut KodMarket, polity: u32, market: u32) -> String {
    text(|b, c, l| unsafe { kod_market_view_json(h, polity, market, b, c, l) })
}

fn commodity(h: *mut KodMarket, id: u32, name: &str, price: i64, weight: u64) {
    let unit = "t";
    assert_eq!(
        code_of(|c| unsafe {
            kod_market_add_commodity(
                h,
                id,
                name.as_ptr(),
                name.len(),
                1,
                unit.as_ptr(),
                unit.len(),
                price,
                weight,
                c,
            )
        }),
        0
    );
}

fn market(h: *mut KodMarket, id: u32, polity: u32, money: bool) -> u32 {
    let n = format!("Markt {id}");
    code_of(|c| unsafe { kod_market_add_market(h, id, n.as_ptr(), n.len(), polity, money, c) })
}

#[test]
fn markets_clear_through_the_abi() {
    let h = create();
    assert_eq!(
        code_of(|c| unsafe { kod_market_set_start(h, 1936, 3, c) }),
        0
    );
    commodity(h, 1, "Getreide", 48, 15);
    commodity(h, 2, "Kartoffeln", 20, 8);
    assert_eq!(
        code_of(|c| unsafe { kod_market_set_substitute(h, 1, 2, 5_000, c) }),
        0
    );
    assert_eq!(market(h, 10, 7, true), 0);
    assert_eq!(market(h, 11, 7, true), 0);
    assert_eq!(market(h, 10, 7, true), 4, "duplicate market");
    assert_eq!(
        code_of(|c| unsafe { kod_market_set_access(h, 10, 11, true, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_seed(h, 10, 1, 1_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_seed(h, 11, 2, 5_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_ship(h, 11, 10, 2, 2_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_ship(h, 11, 10, 2, 9_000, c) }),
        4,
        "more than the stock"
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_supply(h, 10, 1, 500, 0, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_demand(h, 10, 1, 4_000, 0, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_demand(h, 10, 2, 100, 1, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_demand(h, 99, 1, 1, 0, c) }),
        2
    );
    assert_eq!(
        unsafe { kod_market_demand(h, 10, 1, 1, 9, ptr::null_mut()) },
        KodStatus::InvalidArgument
    );
    assert_eq!(code_of(|c| unsafe { kod_market_clear_period(h, c) }), 0);
    let v = view(h, 7, 10);
    assert!(v.contains("\"period\":[1936,4]"), "{v}");
    assert!(v.contains("\"last_period\":[1936,3]"), "{v}");
    // Grain: 1 500 available, 4 000 demanded → 2 500 short, 1 250 move to potatoes.
    assert!(
        v.contains("\"commodity\":1,\"stock\":0,\"price\":52,\"previous_price\":48"),
        "{v}"
    );
    assert!(v.contains("\"demanded\":4000,\"substituted\":-1250"), "{v}");
    assert!(v.contains("\"unmet\":1250,\"closing\":0"), "{v}");
    assert!(v.contains("\"errors\":0"), "{v}");
    let p = view(h, 7, 0);
    assert!(
        p.contains("\"markets\":[{\"id\":10,\"name\":\"Markt 10\",\"money\":true,\"access\":[11]"),
        "{p}"
    );
    assert!(
        p.contains("\"history\":[{\"period\":[1936,3],\"index\":"),
        "{p}"
    );
    // Epoch rule: barter before 650 BC in realism mode.
    let b = create();
    assert_eq!(
        code_of(|c| unsafe { kod_market_set_start(b, -1000, 1, c) }),
        0
    );
    assert_eq!(market(b, 1, 1, true), 4);
    assert_eq!(market(b, 1, 1, false), 0);
    let why = "Test";
    assert_eq!(
        code_of(|c| unsafe { kod_market_set_mode(b, 1, why.as_ptr(), why.len(), c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_market_set_money(b, 1, true, c) }),
        0
    );
    // Save and load keep the state.
    let mut len = 0;
    unsafe { kod_market_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_market_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut h2 = ptr::null_mut();
    assert_eq!(
        unsafe { kod_market_load(KOD_ABI_VERSION, buf.as_ptr(), buf.len(), &mut h2) },
        KodStatus::Ok
    );
    assert_eq!(view(h2, 7, 0), view(h, 7, 0));
    unsafe {
        kod_market_destroy(h2);
        kod_market_destroy(b);
        kod_market_destroy(h);
    }
}

#[test]
fn households_demand_follows_the_population() {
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
    commodity(h, 1, "Getreide", 48, 15);
    commodity(h, 2, "Stahl", 216, 0);
    assert_eq!(market(h, 10, 7, true), 0);
    assert_eq!(
        market(h, 12, 7, true),
        0,
        "market without population region"
    );
    let mut orders = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_market_sync_population(h, pop, 7, c, &mut orders) }),
        0
    );
    // 14 200 inhabitants × 15 t / 1 000 = 213 t grain; steel is not in the basket.
    assert_eq!(orders, 1);
    let v = view(h, 7, 10);
    assert!(v.contains("\"commodity\":1,\"stock\":0,\"price\":48,\"previous_price\":48,\"supply\":0,\"demand\":213"), "{v}");
    assert_eq!(
        unsafe {
            kod_market_sync_population(h, ptr::null_mut(), 7, ptr::null_mut(), ptr::null_mut())
        },
        KodStatus::NullPointer
    );
    unsafe {
        kod_market_destroy(h);
        kod_population_destroy(pop);
    }
}
