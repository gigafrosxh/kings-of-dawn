//! F-07 constitutions through the C ABI.

use std::ptr;

use kod_ffi::constitution::*;
use kod_ffi::person::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn view(h: *mut KodConstitution, polity: u32, year: i32) -> String {
    let mut len = 0;
    assert_eq!(
        unsafe { kod_constitution_view_json(h, polity, year, ptr::null_mut(), 0, &mut len) },
        KodStatus::BufferTooSmall
    );
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_constitution_view_json(h, polity, year, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    String::from_utf8(buf).unwrap()
}

fn change(
    kind: u8,
    holder: u8,
    value: u8,
    term: u8,
    number: u32,
    text: &str,
    body: &str,
) -> KodConstitutionChange {
    KodConstitutionChange {
        kind,
        holder,
        value,
        term,
        number,
        text: text.as_ptr(),
        text_len: text.len(),
        body: body.as_ptr(),
        body_len: body.len(),
    }
}

fn create() -> *mut KodConstitution {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_constitution_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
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
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0 && !in_str
}

#[test]
fn reform_and_authorization_over_the_abi() {
    let h = create();
    // Federal republic (4) for polity 7 in 1936.
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_establish(h, 7, 4, 1936, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_establish(h, 7, 0, 1936, c) }),
        4
    );
    let v = view(h, 7, 1936);
    assert!(balanced(&v), "{v}");
    assert!(v.contains("\"name\":\"Bundesstaat\""));
    assert!(v.contains("\"procedure\":{\"kind\":3,\"legislature\":67,\"referendum\":51}"));
    // Head of state (0) may not declare war (2); the legislature (2) may.
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_exercise(h, 7, 0, 0, 2, 1936, c) }),
        1
    );
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_exercise(h, 7, 2, 0, 2, 1936, c) }),
        0
    );
    // Proposal by the head of state is refused; by the legislature accepted.
    let art = change(9, 0, 0, 0, 0, "Neutralität", "Der Staat bleibt neutral.");
    let (mut code, mut id) = (u32::MAX, 0);
    unsafe { kod_constitution_propose(h, 7, 0, &art, 1936, &mut code, &mut id) };
    assert_eq!((code, id), (1, 0));
    unsafe { kod_constitution_propose(h, 7, 2, &art, 1936, &mut code, &mut id) };
    assert_eq!(code, 0);
    assert!(id > 0);
    // Votes must match the procedure (both needed).
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_decide(h, id, 80, -1, 1936, c) }),
        3
    );
    assert_eq!(
        unsafe { kod_constitution_decide(h, id, 80, 101, 1936, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_decide(h, id, 80, 60, 1936, c) }),
        0
    );
    let v = view(h, 7, 1936);
    assert!(v.contains("\"status\":\"adopted\""));
    assert!(v.contains("\"title\":\"Neutralität\""));
    // Override is refused in realism mode, then logged in sandbox mode.
    let form = change(0, 0, 2, 0, 0, "Freistaat", "");
    let reason = "Test";
    assert_eq!(
        code_of(|c| unsafe {
            kod_constitution_override(h, 7, &form, reason.as_ptr(), reason.len(), 1936, c)
        }),
        1
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_constitution_set_mode(h, 1, reason.as_ptr(), reason.len(), 1936, c)
        }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_constitution_override(h, 7, &form, reason.as_ptr(), reason.len(), 1936, c)
        }),
        0
    );
    let v = view(h, 0, 1936);
    assert!(balanced(&v), "{v}");
    assert!(v.contains("\"kind\":\"override\",\"polity\":7,\"year\":1936,\"reason\":\"Test\""));
    assert!(v.contains("\"kind\":\"mode\",\"mode\":1"));
    // Emergency: government (1) declares; legislate (0) moves to the government.
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_declare_emergency(h, 7, 1, 1936, 1, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_exercise(h, 7, 1, 0, 0, 1936, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_exercise(h, 7, 2, 0, 0, 1936, c) }),
        1
    );
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_end_emergency(h, 7, 1936, c) }),
        0
    );
    // Bad tags are rejected before the simulation.
    assert_eq!(
        unsafe { kod_constitution_exercise(h, 7, 9, 0, 0, 1936, &mut code) },
        KodStatus::InvalidArgument
    );
    // Save and load keep the state.
    let mut len = 0;
    unsafe { kod_constitution_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_constitution_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut h2 = ptr::null_mut();
    assert_eq!(
        unsafe { kod_constitution_load(KOD_ABI_VERSION, buf.as_ptr(), len, &mut h2) },
        KodStatus::Ok
    );
    assert_eq!(view(h2, 0, 1936), view(h, 0, 1936));
    assert_eq!(
        unsafe { kod_constitution_load(KOD_ABI_VERSION, buf.as_ptr(), len - 1, &mut h2) },
        KodStatus::InvalidSave
    );
    unsafe {
        kod_constitution_destroy(h2);
        kod_constitution_destroy(h);
    }
}

#[test]
fn persons_act_through_their_offices() {
    let h = create();
    // Parliamentary republic (3).
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_establish(h, 1, 3, 1936, c) }),
        0
    );
    let mut p = ptr::null_mut();
    assert_eq!(
        unsafe { kod_person_create(KOD_ABI_VERSION, &mut p) },
        KodStatus::Ok
    );
    let mut code = u32::MAX;
    unsafe { kod_person_generate(p, 5, 1, 1936, 3, &mut code, ptr::null_mut()) };
    assert_eq!(code, 0);
    let (mut ruler, mut judge) = (0, 0);
    let t = "Präsident";
    unsafe { kod_person_create_office(p, 1, 0, t.as_ptr(), t.len(), 1, &mut code, &mut ruler) };
    let t = "Richter";
    unsafe { kod_person_create_office(p, 1, 2, t.as_ptr(), t.len(), 5, &mut code, &mut judge) };
    unsafe { kod_person_appoint(p, ruler, 1, 1936, &mut code) };
    assert_eq!(code, 0);
    unsafe { kod_person_appoint(p, judge, 2, 1936, &mut code) };
    assert_eq!(code, 0);
    let check = |person: u32, action: u8, arg: u8| {
        let (mut code, mut organ) = (u32::MAX, 0u8);
        assert_eq!(
            unsafe {
                kod_constitution_authorize_person(
                    h, p, person, 1, action, arg, 1936, &mut code, &mut organ,
                )
            },
            KodStatus::Ok
        );
        (code, organ)
    };
    // The president (head of state) appoints the government but may not legislate.
    assert_eq!(check(1, 1, 1), (0, 0));
    assert_eq!(check(1, 0, 0), (1, 255));
    // The judge reviews laws as the court.
    assert_eq!(check(2, 0, 6), (0, 3));
    // A person without office has no powers; unknown persons are reported.
    assert_eq!(check(3, 0, 6), (1, 255));
    assert_eq!(check(99, 0, 6), (2, 255));
    unsafe {
        kod_person_destroy(p);
        kod_constitution_destroy(h);
    }
}
