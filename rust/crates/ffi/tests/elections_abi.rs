//! F-11 parties, ideologies and elections through the C ABI.

use std::ptr;

use kod_ffi::elections::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct E(*mut KodElections);

impl Drop for E {
    fn drop(&mut self) {
        unsafe { kod_elections_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    buf.truncate(len);
    buf
}

fn view(e: &E) -> String {
    String::from_utf8(bytes(|b, c, l| unsafe {
        kod_elections_view_json(e.0, b, c, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> E {
    let mut h = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_elections_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

#[test]
fn fixture_view_and_coalition() {
    let e = fixture(1936);
    let v = view(&e);
    assert!(v.starts_with("{\"year\":1936,\"mode\":0,\"law\":{\"system\":0,\"threshold\":4,\"min_age\":21,\"women\":true,\"census\":false}"), "{v}");
    assert!(v.contains("\"seats\":165,"), "{v}");
    assert!(
        v.contains("\"total_seats\":165,\"majority\":83,\"filled\":165"),
        "{v}"
    );
    assert!(v.contains("\"name\":\"Volkspartei\""));
    assert!(v.contains("\"coalition\":null"));
    assert!(v.ends_with("\"errors\":0}"), "{v}");
    // Consent: Volkspartei, Bauernbund, Nationale Sammlung.
    let mut code = 9;
    let parties = [2u32, 4, 5];
    assert_eq!(
        unsafe { kod_elections_propose_coalition(e.0, parties.as_ptr(), 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&e);
    assert!(
        v.contains("\"coalition\":{\"parties\":[2,4,5],\"formed\":1936,"),
        "{v}"
    );
    assert!(v.contains("\"opposition\":[1,3]"), "{v}");
    assert!(
        v.contains("\"formed\":true,\"answers\":[{\"party\":2,\"accept\":true,\"reason\":0}"),
        "{v}"
    );
    // Refusal for distance is reported, not formed.
    let parties = [1u32, 2];
    assert_eq!(
        unsafe { kod_elections_propose_coalition(e.0, parties.as_ptr(), 2, &mut code) },
        KodStatus::Ok
    );
    let v = view(&e);
    assert!(v.contains("\"formed\":false"), "{v}");
    assert!(
        v.contains("{\"party\":2,\"accept\":false,\"reason\":1}"),
        "{v}"
    );
    // The government stays until dissolved.
    assert!(v.contains("\"coalition\":{\"parties\":[2,4,5]"));
    assert_eq!(
        unsafe { kod_elections_dissolve_coalition(e.0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_elections_dissolve_coalition(e.0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
}

#[test]
fn law_election_and_poll() {
    let e = fixture(1936);
    let mut code = 9;
    // Census suffrage, men from 30, Sainte-Laguë.
    assert_eq!(
        unsafe { kod_elections_set_law(e.0, 1, 0, 30, 0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_elections_hold(e.0, 5, &mut code) },
        KodStatus::Ok
    );
    let v = view(&e);
    assert!(v.contains("\"elections\":2,"), "{v}");
    assert!(v.contains("\"law\":{\"system\":1,\"threshold\":0,\"min_age\":30,\"women\":false,\"census\":true},\"total_seats\":165"), "{v}");
    // Realism rejects plurality with a threshold and bad tags.
    assert_eq!(
        unsafe { kod_elections_set_law(e.0, 2, 5, 21, 1, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
    assert_eq!(
        unsafe { kod_elections_set_law(e.0, 7, 0, 21, 1, 0, &mut code) },
        KodStatus::InvalidArgument
    );
    // Poll in per mille.
    let p = String::from_utf8(bytes(|b, c, l| unsafe {
        kod_elections_poll_json(e.0, 3, b, c, l)
    }))
    .unwrap();
    assert!(p.starts_with("[[1,"), "{p}");
    let sum: u32 = p
        .trim_matches(|c| c == '[' || c == ']')
        .split("],[")
        .map(|x| x.split(',').nth(1).unwrap().parse::<u32>().unwrap())
        .sum();
    assert_eq!(sum, 1000);
    // Schedule, term, years.
    assert_eq!(
        unsafe { kod_elections_set_term(e.0, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_elections_schedule(e.0, 1937, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_elections_advance_year(e.0, 1, &mut code) },
        KodStatus::Ok
    );
    let v = view(&e);
    assert!(v.contains("\"year\":1937,"));
    assert!(v.contains("\"term\":5,\"election_date\":1942,"), "{v}");
    assert!(v.contains("\"elections\":3,"));
    assert_eq!(
        unsafe { kod_elections_sync_year(e.0, 1900, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
}

#[test]
fn build_from_scratch() {
    let mut h = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_elections_create(KOD_ABI_VERSION, 1950, &mut h.0) },
        KodStatus::Ok
    );
    let (mut code, mut id) = (9, 0);
    let name = "Mitte";
    let prof = [0i8, 0, 0, 0];
    assert_eq!(
        unsafe {
            kod_elections_create_ideology(
                h.0,
                name.as_ptr(),
                name.len(),
                prof.as_ptr(),
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let name = "Zentrum";
    let prog = [10i8, -10, 0, 5];
    assert_eq!(
        unsafe {
            kod_elections_found_party(
                h.0,
                name.as_ptr(),
                name.len(),
                1,
                prog.as_ptr(),
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let far = [90i8, 0, 0, 0];
    assert_eq!(
        unsafe { kod_elections_set_program(h.0, 1, far.as_ptr(), &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_elections_campaign(h.0, 1, 60, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let name = "Stadt";
    assert_eq!(
        unsafe {
            kod_elections_add_district(h.0, name.as_ptr(), name.len(), 10, &mut code, &mut id)
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let g = KodElectionsGroup {
        district: 1,
        class_tag: 1,
        sex: 0,
        turnout: 50,
        values: [0, 0, 0, 0],
        ages: [0, 0, 0, 1000],
    };
    assert_eq!(
        unsafe { kod_elections_add_group(h.0, &g, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let bad = KodElectionsGroup { class_tag: 9, ..g };
    assert_eq!(
        unsafe { kod_elections_add_group(h.0, &bad, &mut code, &mut id) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_elections_hold(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    let v = view(&h);
    assert!(
        v.contains("\"votes\":500,\"abstained\":500,\"seats\":[[1,10]]"),
        "{v}"
    );
    assert_eq!(
        unsafe { kod_elections_set_mode(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert!(view(&h).contains("\"mode\":1,"));
    assert_eq!(
        unsafe { kod_elections_set_mode(h.0, 2, &mut code) },
        KodStatus::InvalidArgument
    );
    // Without out_code a rejection is SubmitRejected.
    assert_eq!(
        unsafe { kod_elections_set_term(h.0, 0, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
}

#[test]
fn save_and_load() {
    let e = fixture(1936);
    let parties = [2u32, 4, 5];
    let mut code = 9;
    unsafe { kod_elections_propose_coalition(e.0, parties.as_ptr(), 3, &mut code) };
    let save = bytes(|b, c, l| unsafe { kod_elections_save(e.0, b, c, l) });
    let mut back = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_elections_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&e));
    let mut broken = save.clone();
    let n = broken.len();
    broken[n / 2] ^= 0xFF;
    let mut x = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_elections_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut x.0) },
        KodStatus::InvalidSave
    );
    assert_eq!(
        unsafe { kod_elections_create_fixture(KOD_ABI_VERSION, 9000, &mut x.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_elections_view_json(ptr::null_mut(), ptr::null_mut(), 0, &mut 0) },
        KodStatus::NullPointer
    );
}
