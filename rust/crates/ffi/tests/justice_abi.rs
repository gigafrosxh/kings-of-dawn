//! F-13 justice, security and civil rights through the C ABI.

use std::ptr;

use kod_ffi::justice::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct J(*mut KodJustice);

impl Drop for J {
    fn drop(&mut self) {
        unsafe { kod_justice_destroy(self.0) };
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

fn view(j: &J) -> String {
    String::from_utf8(bytes(|b, c, l| unsafe {
        kod_justice_view_json(j.0, b, c, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> J {
    let mut h = J(ptr::null_mut());
    assert_eq!(
        unsafe { kod_justice_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

#[test]
fn fixture_view_and_challenge() {
    let j = fixture(1936);
    let v = view(&j);
    assert!(
        v.starts_with("{\"year\":1936,\"mode\":0,\"appeal_rate\":80,"),
        "{v}"
    );
    assert!(
        v.contains("\"people\":6760000,\"officers\":15800,\"clearance\":699,"),
        "{v}"
    );
    assert!(v.contains("\"constitutional_court\":3,"), "{v}");
    assert!(v.contains("\"name\":\"Versammlungsverordnung\",\"restricts\":[1],\"enacted\":1933,\"status\":0,\"violations\":[1],\"ended\":null"), "{v}");
    assert!(
        v.contains("\"culture\":\"Aurelisch\",\"religion\":\"Sonnenkirche\""),
        "{v}"
    );
    assert!(v.contains("\"last\":{\"year\":1936,"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
    let (mut code, mut case) = (9, 0);
    assert_eq!(
        unsafe { kod_justice_challenge(j.0, 3, &mut code, &mut case) },
        KodStatus::Ok
    );
    assert_eq!((code, case), (0, 1));
    let v = view(&j);
    assert!(v.contains("\"decisions\":[{\"case\":1,\"rule\":3,\"court\":3,\"year\":1936,\"verdict\":1,\"violated\":[1]}]"), "{v}");
    assert!(
        v.contains("\"status\":1,\"violations\":[],\"ended\":1936"),
        "{v}"
    );
    // Annulled: a second challenge is a conflict.
    assert_eq!(
        unsafe { kod_justice_challenge(j.0, 3, &mut code, ptr::null_mut()) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_justice_challenge(j.0, 3, ptr::null_mut(), ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
}

#[test]
fn commands_and_capacity() {
    let mut h = J(ptr::null_mut());
    assert_eq!(
        unsafe { kod_justice_create(KOD_ABI_VERSION, 1936, &mut h.0) },
        KodStatus::Ok
    );
    let (mut code, mut id) = (9, 0);
    let name = "Amtsgericht";
    assert_eq!(
        unsafe {
            kod_justice_add_court(h.0, name.as_ptr(), name.len(), 0, 1, 0, &mut code, &mut id)
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let (g, c, r) = ("Stadt", "Kultur", "Glaube");
    let group = KodJusticeGroup {
        name: g.as_ptr(),
        name_len: g.len(),
        culture: c.as_ptr(),
        culture_len: c.len(),
        religion: r.as_ptr(),
        religion_len: r.len(),
        people: 1_000_000,
        social: [100, 100, 250, 500],
    };
    assert_eq!(
        unsafe { kod_justice_add_group(h.0, &group, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let p = "Polizei";
    assert_eq!(
        unsafe { kod_justice_add_agency(h.0, p.as_ptr(), p.len(), 2000, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_justice_advance_year(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    let v = view(&h);
    // No judges: nothing decided, days unknown.
    assert!(
        v.contains("\"decided_criminal\":0,\"decided_civil\":0"),
        "{v}"
    );
    assert!(v.contains("\"days\":null"), "{v}");
    assert_eq!(
        unsafe { kod_justice_set_judges(h.0, 1, 100, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_justice_advance_year(h.0, 2, &mut code) },
        KodStatus::Ok
    );
    assert!(view(&h).contains("\"capacity\":20000"));
    // Rights, rules, social factors, appeals, years.
    assert_eq!(
        unsafe { kod_justice_set_right(h.0, 0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_justice_set_right(h.0, 7, 1, &mut code) },
        KodStatus::InvalidArgument
    );
    let rights = [0u8, 1];
    let n = "Notverordnung";
    assert_eq!(
        unsafe {
            kod_justice_enact_rule(
                h.0,
                n.as_ptr(),
                n.len(),
                rights.as_ptr(),
                2,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    assert!(
        view(&h).contains("\"restricts\":[0,1],\"enacted\":1938,\"status\":0,\"violations\":[1]")
    );
    // No constitutional court yet: conflict.
    assert_eq!(
        unsafe { kod_justice_challenge(h.0, 1, &mut code, ptr::null_mut()) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_justice_repeal_rule(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let social = [200u16, 300, 300, 900];
    assert_eq!(
        unsafe { kod_justice_set_social(h.0, 1, social.as_ptr(), &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_justice_set_officers(h.0, 1, 3000, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_justice_set_appeal_rate(h.0, 501, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
    assert_eq!(
        unsafe { kod_justice_set_mode(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_justice_sync_year(h.0, 1950, &mut code) },
        KodStatus::Ok
    );
    assert!(view(&h).starts_with("{\"year\":1950,\"mode\":1,"));
    assert_eq!(
        unsafe { kod_justice_set_mode(h.0, 2, &mut code) },
        KodStatus::InvalidArgument
    );
}

#[test]
fn save_and_load() {
    let j = fixture(1936);
    let mut code = 9;
    assert_eq!(
        unsafe { kod_justice_challenge(j.0, 3, &mut code, ptr::null_mut()) },
        KodStatus::Ok
    );
    let save = bytes(|b, c, l| unsafe { kod_justice_save(j.0, b, c, l) });
    let mut back = J(ptr::null_mut());
    assert_eq!(
        unsafe { kod_justice_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&j));
    let mut bad = save.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xff;
    let mut none = J(ptr::null_mut());
    assert_eq!(
        unsafe { kod_justice_load(KOD_ABI_VERSION, bad.as_ptr(), bad.len(), &mut none.0) },
        KodStatus::InvalidSave
    );
}

#[test]
fn null_and_range_errors() {
    let mut h = J(ptr::null_mut());
    assert_eq!(
        unsafe { kod_justice_create(KOD_ABI_VERSION, 9999, &mut h.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_justice_create(KOD_ABI_VERSION + 1, 1936, &mut h.0) },
        KodStatus::AbiMismatch
    );
    let mut code = 0;
    assert_eq!(
        unsafe { kod_justice_set_mode(ptr::null_mut(), 0, &mut code) },
        KodStatus::NullPointer
    );
    assert_eq!(
        unsafe { kod_justice_add_group(ptr::null_mut(), ptr::null(), &mut code, ptr::null_mut()) },
        KodStatus::NullPointer
    );
    unsafe { kod_justice_destroy(ptr::null_mut()) };
}
