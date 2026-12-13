//! F-25 environment, climate and agriculture through the C ABI.

use std::ptr;

use kod_ffi::environment::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct E(*mut KodEnvironment);

impl Drop for E {
    fn drop(&mut self) {
        unsafe { kod_environment_destroy(self.0) };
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
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_environment_view_json(e.0, b, cap, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> E {
    let mut h = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_environment_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

#[test]
fn fixture_view() {
    let e = fixture(1936);
    let v = view(&e);
    assert!(
        v.starts_with("{\"year\":1936,\"mode\":0,\"warming\":0,"),
        "{v}"
    );
    assert!(v.contains("\"measured_since\":1958,"), "{v}");
    assert!(v.contains("\"emissions\":8370,"), "{v}");
    assert!(v.contains("\"cropland\":740000,"), "{v}");
    assert!(v.contains("\"name\":\"Hauptstadt\",\"climate\":1,"), "{v}");
    assert!(
        v.contains("\"name\":\"Kupfergrube Alt\",\"kind\":2,\"reserve\":15,"),
        "{v}"
    );
    assert_eq!(
        v.matches("\"temperature\":").count(),
        48,
        "twelve months per region"
    );
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn commands_and_shock() {
    let e = fixture(1936);
    let mut code = 9;
    let mut id = 0;
    // Disasters by hand only in sandbox.
    let reason = "Test";
    let trigger = |code: &mut u32, id: &mut u32| unsafe {
        kod_environment_trigger_disaster(e.0, 2, 0, 600, reason.as_ptr(), reason.len(), code, id)
    };
    assert_eq!(trigger(&mut code, &mut id), KodStatus::Ok);
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_environment_set_mode(e.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let mut before = 0;
    assert_eq!(
        unsafe { kod_environment_monthly_supply(e.0, 0, &mut before) },
        KodStatus::Ok
    );
    assert_eq!(trigger(&mut code, &mut id), KodStatus::Ok);
    assert_eq!((code, id > 0), (0, true));
    assert_eq!(
        unsafe { kod_environment_advance_year(e.0, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let mut after = 0;
    assert_eq!(
        unsafe { kod_environment_monthly_supply(e.0, 0, &mut after) },
        KodStatus::Ok
    );
    assert!(after < before, "{after} < {before}");
    // Measures (each checked on its own: the code is written per call).
    let check = |status: KodStatus, code: u32, expect: u32| {
        assert_eq!(status, KodStatus::Ok);
        assert_eq!(code, expect);
    };
    let s = unsafe { kod_environment_set_irrigation(e.0, 1, 300, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_fertiliser(e.0, 1, 2000, &mut code) };
    check(s, code, 3);
    let s = unsafe { kod_environment_set_protected(e.0, 3, 500, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_rotation(e.0, 1, 0, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_filters(e.0, 2, 1, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_logging(e.0, 2, 1000, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_planting(e.0, 2, 500, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_build_reservoir(e.0, 1, 10_000, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_crop(e.0, 1, 4, 1000, &mut code) };
    check(s, code, 0);
    let s = unsafe { kod_environment_set_crop(e.0, 99, 4, 1000, &mut code) };
    check(s, code, 2);
    let s = unsafe { kod_environment_set_extraction(e.0, 2, 5, &mut code) };
    check(s, code, 0);
    assert_eq!(
        unsafe { kod_environment_set_crop(e.0, 1, 9, 10, &mut code) },
        KodStatus::InvalidArgument
    );
    let name = "Neues Feld";
    assert_eq!(
        unsafe {
            kod_environment_add_deposit(
                e.0,
                1,
                name.as_ptr(),
                name.len(),
                0,
                100,
                10,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 6));
    let region = "Küste";
    assert_eq!(
        unsafe {
            kod_environment_add_region(
                e.0,
                region.as_ptr(),
                region.len(),
                2,
                1000,
                10,
                700,
                100,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 5));
    assert_eq!(
        unsafe { kod_environment_sync_year(e.0, 1950, &mut code) },
        KodStatus::Ok
    );
    let v = view(&e);
    assert!(v.starts_with("{\"year\":1950,\"mode\":1,"), "{v}");
    assert!(v.contains("\"manual\":true"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn save_and_load() {
    let e = fixture(1936);
    let mut code = 0;
    assert_eq!(
        unsafe { kod_environment_advance_year(e.0, 1, &mut code) },
        KodStatus::Ok
    );
    let save = bytes(|b, cap, l| unsafe { kod_environment_save(e.0, b, cap, l) });
    let mut back = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_environment_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&e));
    let mut broken = save.clone();
    let last = broken.len() - 1;
    broken[last] ^= 0xFF;
    let mut bad = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_environment_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut bad.0) },
        KodStatus::InvalidSave
    );
}

#[test]
fn null_and_bad_arguments() {
    let mut code = 0;
    assert_eq!(
        unsafe { kod_environment_set_mode(ptr::null_mut(), 1, &mut code) },
        KodStatus::NullPointer
    );
    let mut h = E(ptr::null_mut());
    assert_eq!(
        unsafe { kod_environment_create(KOD_ABI_VERSION, 99_999, &mut h.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_environment_create(KOD_ABI_VERSION + 1, 1936, &mut h.0) },
        KodStatus::AbiMismatch
    );
    assert_eq!(
        unsafe { kod_environment_create(KOD_ABI_VERSION, 1936, &mut h.0) },
        KodStatus::Ok
    );
    assert!(view(&h).contains("\"regions\":[]"));
    let mut out = 0;
    assert_eq!(
        unsafe { kod_environment_monthly_supply(h.0, 7, &mut out) },
        KodStatus::InvalidArgument
    );
    unsafe { kod_environment_destroy(ptr::null_mut()) };
}
