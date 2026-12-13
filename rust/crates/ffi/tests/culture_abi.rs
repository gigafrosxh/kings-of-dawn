//! F-20 culture, religion and language through the C ABI.

use std::ptr;

use kod_ffi::culture::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct C(*mut KodCulture);

impl Drop for C {
    fn drop(&mut self) {
        unsafe { kod_culture_destroy(self.0) };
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

fn view(c: &C) -> String {
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_culture_view_json(c.0, b, cap, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> C {
    let mut h = C(ptr::null_mut());
    assert_eq!(
        unsafe { kod_culture_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

#[test]
fn fixture_view() {
    let c = fixture(1936);
    let v = view(&c);
    assert!(
        v.starts_with("{\"year\":1936,\"mode\":0,\"people\":6760000,\"max_rate\":50,\"indicators\":{\"diversity\":563,\"multilingual\":286,\"freedom\":700,\"integration\":707},"),
        "{v}"
    );
    assert!(
        v.contains("\"policy\":{\"freedom\":1,\"state_religion\":1,\"official\":[1]}"),
        "{v}"
    );
    assert!(
        v.contains("{\"id\":1,\"name\":\"Aurelisch\",\"defined\":1935,\"national\":544,\"traditions\":[\"Zunftwesen\",\"Erntedank\"]}"),
        "{v}"
    );
    assert!(
        v.contains(
            "{\"id\":1,\"name\":\"Aurelisch\",\"defined\":1935,\"national\":707,\"official\":true}"
        ),
        "{v}"
    );
    assert!(
        v.contains(
            "{\"id\":1,\"name\":\"Neujahr\",\"month\":1,\"day\":1,\"of_kind\":255,\"of\":0}"
        ),
        "{v}"
    );
    assert!(v.contains("\"step_count\":4,"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn commands() {
    let c = fixture(1936);
    let mut code = 9;
    let mut id = 0;
    let name = "Insulanisch";
    assert_eq!(
        unsafe { kod_culture_define(c.0, 0, name.as_ptr(), name.len(), &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 4));
    // A new culture spreads only through a process.
    assert_eq!(
        unsafe { kod_culture_start_process(c.0, 4, 0, 2, 4, 40, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 5));
    // Realism caps the rate.
    assert_eq!(
        unsafe { kod_culture_start_process(c.0, 4, 0, 1, 4, 60, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_culture_advance_year(c.0, 7, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&c);
    assert!(v.contains("{\"kind\":0,\"id\":4,\"permille\":"), "{v}");
    assert!(v.contains("\"step_count\":9,"), "{v}");
    // Without a state religion there is no suppression.
    assert_eq!(
        unsafe { kod_culture_set_state_religion(c.0, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_culture_set_freedom(c.0, 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    let school = "Neue Schule";
    assert_eq!(
        unsafe {
            kod_culture_found_institution(
                c.0,
                school.as_ptr(),
                school.len(),
                0,
                2,
                2,
                5000,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 5));
    let fest = "Inselfest";
    assert_eq!(
        unsafe {
            kod_culture_add_holiday(
                c.0,
                fest.as_ptr(),
                fest.len(),
                7,
                1,
                0,
                4,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 7));
    assert_eq!(
        unsafe { kod_culture_set_official(c.0, 2, 1, &mut code) },
        KodStatus::Ok
    );
    assert!(view(&c).contains("\"official\":[1,2]"));
    assert_eq!(
        unsafe { kod_culture_stop_process(c.0, 5, ptr::null_mut()) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_culture_stop_process(c.0, 5, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    assert!(view(&c).ends_with("\"errors\":0}"));
}

#[test]
fn save_and_load() {
    let c = fixture(1936);
    let mut code = 0;
    assert_eq!(
        unsafe { kod_culture_advance_year(c.0, 3, &mut code) },
        KodStatus::Ok
    );
    let save = bytes(|b, cap, l| unsafe { kod_culture_save(c.0, b, cap, l) });
    let mut back = C(ptr::null_mut());
    assert_eq!(
        unsafe { kod_culture_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&c));
    let mut bad = save.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    let mut none = C(ptr::null_mut());
    assert_eq!(
        unsafe { kod_culture_load(KOD_ABI_VERSION, bad.as_ptr(), bad.len(), &mut none.0) },
        KodStatus::InvalidSave
    );
}

#[test]
fn null_and_range_errors() {
    let mut h = C(ptr::null_mut());
    assert_eq!(
        unsafe { kod_culture_create(KOD_ABI_VERSION, 9000, &mut h.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_culture_create(KOD_ABI_VERSION + 1, 1900, &mut h.0) },
        KodStatus::AbiMismatch
    );
    let mut code = 0;
    assert_eq!(
        unsafe { kod_culture_advance_year(ptr::null_mut(), 1, &mut code) },
        KodStatus::NullPointer
    );
    let c = fixture(1900);
    assert_eq!(
        unsafe { kod_culture_set_freedom(c.0, 9, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_culture_define(c.0, 7, ptr::null(), 0, &mut code, ptr::null_mut()) },
        KodStatus::InvalidArgument
    );
    let share = KodCultureShare {
        kind: 5,
        id: 1,
        permille: 10,
    };
    let n = "X";
    assert_eq!(
        unsafe {
            kod_culture_add_region(
                c.0,
                n.as_ptr(),
                n.len(),
                1,
                &share,
                1,
                &mut code,
                ptr::null_mut(),
            )
        },
        KodStatus::InvalidArgument
    );
    unsafe { kod_culture_destroy(ptr::null_mut()) };
}
