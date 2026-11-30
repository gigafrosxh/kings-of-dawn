//! F-05 polities through the C ABI.

use std::ptr;

use kod_ffi::polity::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn view(h: *mut KodPolity) -> String {
    let mut len = 0;
    assert_eq!(
        unsafe { kod_polity_view_json(h, ptr::null_mut(), 0, &mut len) },
        KodStatus::BufferTooSmall
    );
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_polity_view_json(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    String::from_utf8(buf).unwrap()
}

fn found(h: *mut KodPolity, name: &str, territory: &[u32], exile: u8) -> (u32, u32) {
    let (mut code, mut id) = (u32::MAX, 0);
    unsafe {
        kod_polity_found(
            h,
            name.as_ptr(),
            name.len(),
            1,
            0x3366AA,
            territory.as_ptr(),
            territory.len(),
            exile,
            &mut code,
            &mut id,
        )
    };
    (code, id)
}

#[test]
fn found_merge_recognize_identity_and_save() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_polity_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    let mut code = u32::MAX;
    unsafe { kod_polity_register_territories(h, [1u32, 2, 3, 4].as_ptr(), 4, &mut code) };
    assert_eq!(code, 0);
    assert_eq!(found(h, "Leer", &[], 0).0, 3, "territory or exile required");
    let (c, exile) = found(h, "Exilregierung", &[], 1);
    assert_eq!((c, exile > 0), (0, true));
    let (_, a) = found(h, "Alpha", &[1, 2], 0);
    let (_, b) = found(h, "Beta", &[3], 0);
    unsafe {
        kod_polity_set_finances(h, a, 100, 30, &mut code);
        kod_polity_set_finances(h, b, 5, 50, &mut code);
        kod_polity_recognize(h, a, b, 1, &mut code);
        kod_polity_set_seats(h, a, 1, 2, &mut code);
    }
    assert_eq!(code, 0);
    let langs = "Deutsch\nRätoromanisch";
    let names = "Neujahr\nNationalfeiertag";
    unsafe {
        kod_polity_set_identity(
            h,
            a,
            langs.as_ptr(),
            langs.len(),
            "Hymne".as_ptr(),
            5,
            [1u8, 8].as_ptr(),
            [1u8, 1].as_ptr(),
            names.as_ptr(),
            names.len(),
            2,
            &mut code,
        );
    }
    assert_eq!(code, 0);
    unsafe { kod_polity_set_form(h, a, 2, 0xAA0000, 1, &mut code) };
    assert_eq!(code, 0);
    let saved = {
        let mut len = 0;
        unsafe { kod_polity_save(h, ptr::null_mut(), 0, &mut len) };
        let mut buf = vec![0u8; len];
        assert_eq!(
            unsafe { kod_polity_save(h, buf.as_mut_ptr(), len, &mut len) },
            KodStatus::Ok
        );
        buf
    };
    unsafe { kod_polity_merge(h, b, a, &mut code) };
    assert_eq!(code, 0);
    let v = view(h);
    assert!(
        v.contains("\"assets\":105,\"debts\":80,\"territory\":[1,2,3]"),
        "{v}"
    );
    assert!(
        v.contains("\"Rätoromanisch\"") && v.contains("\"name\":\"Nationalfeiertag\""),
        "{v}"
    );
    assert!(
        v.contains("\"form\":2,\"color\":11141120") && v.contains("\"citizenship\":1"),
        "{v}"
    );
    assert!(v.contains("\"errors\":0"), "{v}");
    let mut loaded = ptr::null_mut();
    assert_eq!(
        unsafe { kod_polity_load(KOD_ABI_VERSION, saved.as_ptr(), saved.len(), &mut loaded) },
        KodStatus::Ok
    );
    assert!(view(loaded).contains(&format!("\"recognized_by\":[{a}]")));
    unsafe {
        kod_polity_destroy(loaded);
        kod_polity_destroy(h);
    }
}

#[test]
fn secession_relations_and_errors() {
    let mut h = ptr::null_mut();
    unsafe { kod_polity_create(KOD_ABI_VERSION, &mut h) };
    let mut code = u32::MAX;
    unsafe { kod_polity_register_territories(h, [1u32, 2].as_ptr(), 2, &mut code) };
    let (_, a) = found(h, "Alpha", &[1, 2], 0);
    let (mut new, name) = (0, "Ostland");
    unsafe {
        kod_polity_secede(
            h,
            a,
            [2u32].as_ptr(),
            1,
            name.as_ptr(),
            name.len(),
            1,
            0x00AA00,
            &mut code,
            &mut new,
        )
    };
    assert_eq!((code, new > a), (0, true));
    unsafe { kod_polity_set_relation(h, new, a, 2, &mut code) };
    assert_eq!(code, 0);
    unsafe { kod_polity_set_relation(h, a, new, 0, &mut code) };
    assert_eq!(code, 4, "cycle is a conflict");
    unsafe { kod_polity_set_relation(h, new, 0, 0, &mut code) };
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_polity_set_relation(h, new, a, 9, &mut code) },
        KodStatus::InvalidArgument
    );
    unsafe { kod_polity_transfer(h, [2u32].as_ptr(), 1, a, &mut code) };
    assert!(
        view(h).contains("\"status\":1"),
        "seceded polity without territory is in exile"
    );
    unsafe { kod_polity_destroy(h) };
}
