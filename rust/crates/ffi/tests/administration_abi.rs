//! F-12 administration through the C ABI.

use std::ptr;

use kod_ffi::administration::*;
use kod_ffi::person::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn view(h: *mut KodAdministration, polity: u32) -> String {
    let mut len = 0;
    assert_eq!(
        unsafe { kod_administration_view_json(h, polity, ptr::null_mut(), 0, &mut len) },
        KodStatus::BufferTooSmall
    );
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_administration_view_json(h, polity, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    String::from_utf8(buf).unwrap()
}

fn create() -> *mut KodAdministration {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_administration_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
}

fn found(h: *mut KodAdministration, portfolio: u8, name: &str, needed: u32) -> u32 {
    let (mut code, mut id) = (u32::MAX, 0);
    assert_eq!(
        unsafe {
            kod_administration_found_ministry(
                h,
                1,
                portfolio,
                name.as_ptr(),
                name.len(),
                needed,
                1936,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    id
}

/// Minimal structural JSON check: balanced brackets outside strings.
fn balanced(s: &str) -> bool {
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for ch in s.chars() {
        if in_str {
            match (esc, ch) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
        } else {
            match ch {
                '"' => in_str = true,
                '{' | '[' => depth += 1,
                '}' | ']' => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
    }
    depth == 0 && !in_str
}

#[test]
fn budgets_are_booked_over_the_abi() {
    let h = create();
    // Federal (2) with 40 % autonomy, 100 000 in the treasury, salary 10.
    assert_eq!(
        code_of(|c| unsafe { kod_administration_establish(h, 1, 100_000, 10, 10, 2, 40, 1936, c) }),
        0
    );
    let interior = found(h, 0, "Innenministerium", 1_000);
    let finance = found(h, 1, "Finanzministerium", 500);
    // Central offices are agencies 1 and 2.
    assert_eq!(
        code_of(|c| unsafe { kod_administration_set_staff(h, 1, 1_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_administration_set_staff(h, 2, 250, c) }),
        0
    );
    let (mut code, mut tax) = (u32::MAX, 0);
    let t = "Steuerverwaltung";
    unsafe {
        kod_administration_found_agency(
            h,
            finance,
            t.as_ptr(),
            t.len(),
            1,
            300,
            &mut code,
            &mut tax,
        )
    };
    assert_eq!((code, tax), (0, 3));
    // Tax agencies belong to finance (conflict 4).
    unsafe {
        kod_administration_found_agency(
            h,
            interior,
            t.as_ptr(),
            t.len(),
            1,
            3,
            &mut code,
            ptr::null_mut(),
        )
    };
    assert_eq!(code, 4);
    assert_eq!(
        code_of(|c| unsafe { kod_administration_set_staff(h, tax, 300, c) }),
        0
    );
    for (m, amount) in [(interior, 10_000), (finance, 5_500)] {
        assert_eq!(
            code_of(|c| unsafe { kod_administration_set_budget(h, m, amount, c) }),
            0
        );
    }
    let mut paid = -1i64;
    assert_eq!(
        code_of(|c| unsafe { kod_administration_settle(h, 1, 1936, c, &mut paid) }),
        0
    );
    assert_eq!(paid, 15_500);
    let v = view(h, 1);
    assert!(balanced(&v), "{v}");
    assert!(v.contains("\"treasury\":84500"), "{v}");
    assert!(v.contains("\"payments\":15500"), "{v}");
    assert!(
        v.contains("\"kind\":2,\"ministry\":1,\"amount\":10000"),
        "{v}"
    );
    assert!(
        v.contains("\"name\":\"Steuerverwaltung\",\"function\":1"),
        "{v}"
    );
    assert!(v.contains("\"errors\":0"), "{v}");
    // A year is booked once (conflict).
    assert_eq!(
        code_of(|c| unsafe { kod_administration_settle(h, 1, 1936, c, ptr::null_mut()) }),
        4
    );
    // Missing staff lowers performance: interior at 50 %.
    let before = view(h, 1);
    assert_eq!(
        code_of(|c| unsafe { kod_administration_set_staff(h, 1, 500, c) }),
        0
    );
    let after = view(h, 1);
    assert!(after.contains("\"staffing\":50"), "{after}");
    assert_ne!(before, after);
    // Deposits need sandbox mode (1 = unauthorized), then they are logged.
    let r = "Anleihe";
    assert_eq!(
        code_of(|c| unsafe {
            kod_administration_deposit(h, 1, 1_000, r.as_ptr(), r.len(), 1937, c)
        }),
        1
    );
    assert_eq!(
        code_of(|c| unsafe { kod_administration_set_mode(h, 1, r.as_ptr(), r.len(), 1937, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_administration_deposit(h, 1, 1_000, r.as_ptr(), r.len(), 1937, c)
        }),
        0
    );
    let v = view(h, 0);
    assert!(
        v.contains(
            "\"kind\":\"deposit\",\"polity\":1,\"year\":1937,\"amount\":1000,\"reason\":\"Anleihe\""
        ),
        "{v}"
    );
    // Bad tags are rejected before the simulation.
    assert_eq!(
        unsafe { kod_administration_set_federalism(h, 1, 7, 0, &mut code) },
        KodStatus::InvalidArgument
    );
    // Save and load keep the state.
    let mut len = 0;
    unsafe { kod_administration_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_administration_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut h2 = ptr::null_mut();
    assert_eq!(
        unsafe { kod_administration_load(KOD_ABI_VERSION, buf.as_ptr(), len, &mut h2) },
        KodStatus::Ok
    );
    assert_eq!(view(h2, 0), view(h, 0));
    assert_eq!(
        unsafe { kod_administration_load(KOD_ABI_VERSION, buf.as_ptr(), len - 1, &mut h2) },
        KodStatus::InvalidSave
    );
    unsafe {
        kod_administration_destroy(h2);
        kod_administration_destroy(h);
    }
}

#[test]
fn ministers_are_living_persons_of_the_polity() {
    let h = create();
    assert_eq!(
        code_of(|c| unsafe { kod_administration_establish(h, 1, 1_000, 1, 0, 0, 0, 1936, c) }),
        0
    );
    let m = found(h, 1, "Finanzministerium", 10);
    let mut p = ptr::null_mut();
    assert_eq!(
        unsafe { kod_person_create(KOD_ABI_VERSION, &mut p) },
        KodStatus::Ok
    );
    let mut code = u32::MAX;
    // Three persons of polity 1 and one of polity 2.
    unsafe { kod_person_generate(p, 5, 1, 1936, 3, &mut code, ptr::null_mut()) };
    assert_eq!(code, 0);
    unsafe { kod_person_generate(p, 6, 2, 1936, 1, &mut code, ptr::null_mut()) };
    assert_eq!(code, 0);
    let before = view(h, 1);
    let appoint = |person: u32| {
        code_of(|c| unsafe { kod_administration_appoint_minister(h, p, m, person, 1936, c) })
    };
    assert_eq!(appoint(1), 0);
    // Changing the minister changes responsibility, not money.
    let after = view(h, 1);
    assert!(after.contains("\"minister\":1"), "{after}");
    assert_eq!(before.replace("\"minister\":null", "\"minister\":1"), after);
    assert_eq!(appoint(2), 0);
    assert_eq!(appoint(4), 4, "person of another polity");
    assert_eq!(appoint(99), 2, "unknown person");
    // Persons not alive in that year (here: not yet born) cannot serve.
    assert_eq!(
        code_of(|c| unsafe { kod_administration_appoint_minister(h, p, m, 3, 1000, c) }),
        4
    );
    // Vacating the post needs no person handle.
    assert_eq!(
        code_of(|c| unsafe {
            kod_administration_appoint_minister(h, ptr::null_mut(), m, 0, 1936, c)
        }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_administration_appoint_minister(h, p, 77, 1, 1936, c) }),
        2,
        "unknown ministry"
    );
    unsafe {
        kod_person_destroy(p);
        kod_administration_destroy(h);
    }
}
