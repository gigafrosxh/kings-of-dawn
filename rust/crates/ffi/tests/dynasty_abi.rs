//! F-09 dynasties through the C ABI.

use std::ptr;

use kod_ffi::dynasty::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct D(*mut KodDynasty);

impl Drop for D {
    fn drop(&mut self) {
        unsafe { kod_dynasty_destroy(self.0) };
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

fn view(d: &D) -> String {
    String::from_utf8(bytes(|b, c, l| unsafe {
        kod_dynasty_view_json(d.0, b, c, l)
    }))
    .unwrap()
}

fn fixture() -> D {
    let mut h = D(ptr::null_mut());
    assert_eq!(
        unsafe { kod_dynasty_create_fixture(KOD_ABI_VERSION, 1800, &mut h.0) },
        KodStatus::Ok
    );
    h
}

fn member(
    name: &str,
    sex: u8,
    birth: i32,
    dynasty: u32,
    father: u32,
    mother: u32,
) -> KodDynastyMember {
    KodDynastyMember {
        name: name.as_ptr(),
        name_len: name.len(),
        sex,
        birth,
        has_death: 0,
        death: 0,
        dynasty,
        father,
        mother,
        legitimate: 1,
    }
}

#[test]
fn fixture_view_lists_heirs_and_preview() {
    let d = fixture();
    let v = view(&d);
    assert!(v.starts_with("{\"year\":1800,"), "{v}");
    assert!(v.contains("\"name\":\"Haus Aurelian\""));
    assert!(v.contains("\"name\":\"Königreich Aurelien\",\"rank\":3,\"polity\":null,\"rule\":1,\"holder\":1,\"regent\":null,\"crisis\":false"));
    assert!(
        v.contains(
            "\"heirs\":[3,7,8,5,9,4],\"preview\":{\"heir\":3,\"regent\":null,\"crisis\":false}"
        ),
        "{v}"
    );
    assert!(v.ends_with("\"errors\":0}"));
}

#[test]
fn fixture_moves_to_the_game_year() {
    let mut h = D(ptr::null_mut());
    assert_eq!(
        unsafe { kod_dynasty_create_fixture(KOD_ABI_VERSION, 1936, &mut h.0) },
        KodStatus::Ok
    );
    let v = view(&h);
    assert!(v.starts_with("{\"year\":1936,"), "{v}");
    assert!(
        v.contains("\"name\":\"Konrad I. Aurelian\",\"sex\":0,\"birth\":1871,"),
        "{v}"
    );
    let mut none = D(ptr::null_mut());
    assert_eq!(
        unsafe { kod_dynasty_create_fixture(KOD_ABI_VERSION, -6000, &mut none.0) },
        KodStatus::InvalidArgument
    );
}

#[test]
fn commands_report_codes_and_ids() {
    let mut h = D(ptr::null_mut());
    assert_eq!(
        unsafe { kod_dynasty_create(KOD_ABI_VERSION, 1820, &mut h.0) },
        KodStatus::Ok
    );
    let (mut code, mut id) = (99, 0);
    let name = "Haus Test";
    unsafe { kod_dynasty_found(h.0, name.as_ptr(), name.len(), &mut code, &mut id) };
    assert_eq!((code, id), (0, 1));
    let father = member("Vater", 0, 1780, 1, 0, 0);
    unsafe { kod_dynasty_add_member(h.0, &father, &mut code, &mut id) };
    assert_eq!((code, id), (0, 1));
    let son = member("Sohn", 0, 1810, 1, 1, 0);
    unsafe { kod_dynasty_add_member(h.0, &son, &mut code, &mut id) };
    assert_eq!((code, id), (0, 2));
    // Cycle and wrong sex are rejected.
    unsafe { kod_dynasty_set_parents(h.0, 1, 2, 0, &mut code) };
    assert_eq!(code, 4);
    let bad = member("X", 7, 1800, 0, 0, 0);
    assert_eq!(
        unsafe { kod_dynasty_add_member(h.0, &bad, &mut code, &mut id) },
        KodStatus::InvalidArgument
    );
    let t = "Baronie";
    unsafe { kod_dynasty_create_title(h.0, t.as_ptr(), t.len(), 0, 0, 0, &mut code, &mut id) };
    assert_eq!((code, id), (0, 1));
    unsafe { kod_dynasty_grant(h.0, 1, 1, &mut code) };
    assert_eq!(code, 0);
    unsafe { kod_dynasty_die(h.0, 1, 2, &mut code) };
    assert_eq!(code, 0);
    let v = view(&h);
    // The 10-year-old son inherits; nobody can be regent: crisis.
    assert!(
        v.contains("\"holder\":2,\"regent\":null,\"crisis\":true"),
        "{v}"
    );
    assert!(v.contains("{\"member\":1,\"from\":1820,\"to\":1820,\"start\":0,\"end\":0}"));
    // Without out_code a rejection is SubmitRejected.
    assert_eq!(
        unsafe { kod_dynasty_die(h.0, 1, 0, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    unsafe { kod_dynasty_sync_year(h.0, 1826, &mut code) };
    assert!(view(&h).contains("\"holder\":2,\"regent\":null,\"crisis\":false"));
    unsafe { kod_dynasty_advance_year(h.0, 5, &mut code) };
    assert_eq!(code, 0);
    let bio = String::from_utf8(bytes(|b, c, l| unsafe {
        kod_dynasty_biography_json(h.0, 1, b, c, l)
    }))
    .unwrap();
    assert!(
        bio.starts_with("[{\"year\":1780,\"kind\":0,\"member\":1"),
        "{bio}"
    );
    assert!(
        bio.contains(
            "{\"year\":1820,\"kind\":3,\"member\":1,\"title\":null,\"other\":2,\"age\":40}"
        ),
        "{bio}"
    );
}

#[test]
fn save_round_trip_and_rule_change() {
    let d = fixture();
    let mut code = 99;
    unsafe { kod_dynasty_set_rule(d.0, 1, 2, &mut code) };
    assert_eq!(code, 0);
    unsafe { kod_dynasty_abdicate(d.0, 2, &mut code) };
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_dynasty_set_rule(d.0, 1, 9, &mut code) },
        KodStatus::InvalidArgument
    );
    let before = view(&d);
    let save = bytes(|b, c, l| unsafe { kod_dynasty_save(d.0, b, c, l) });
    let mut back = D(ptr::null_mut());
    assert_eq!(
        unsafe { kod_dynasty_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), before);
    let mut broken = save.clone();
    let n = broken.len();
    broken[n - 1] ^= 0xFF;
    let mut none = D(ptr::null_mut());
    assert_eq!(
        unsafe { kod_dynasty_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut none.0) },
        KodStatus::InvalidSave
    );
}
