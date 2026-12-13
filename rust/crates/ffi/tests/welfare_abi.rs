//! F-23 education, health and welfare state through the C ABI.

use std::ptr;

use kod_ffi::welfare::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct W(*mut KodWelfare);

impl Drop for W {
    fn drop(&mut self) {
        unsafe { kod_welfare_destroy(self.0) };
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

fn view(w: &W) -> String {
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_welfare_view_json(w.0, b, cap, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> W {
    let mut h = W(ptr::null_mut());
    assert_eq!(
        unsafe { kod_welfare_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

#[test]
fn fixture_view() {
    let w = fixture(1936);
    let v = view(&w);
    assert!(
        v.starts_with("{\"year\":1936,\"mode\":0,\"people\":6760000,\"treasury\":"),
        "{v}"
    );
    assert!(v.contains("\"delay\":10,"), "{v}");
    assert!(v.contains("\"beds\":18400,"), "{v}");
    assert!(
        v.contains("\"pension\":{\"age\":65,\"amount\":40,\"retirees\":540800,\"since\":1889}"),
        "{v}"
    );
    assert!(
        v.contains("{\"id\":1,\"name\":\"Sozialhilfe\",\"kind\":0,\"share\":50,\"amount\":40,\"recipients\":338000,\"cost\":13520000,"),
        "{v}"
    );
    assert!(v.contains("\"name\":\"Hauptstadt\""), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn commands() {
    let w = fixture(1936);
    let mut code = 9;
    let mut id = 0;
    // A benefit needs funding first.
    let name = "Kindergeld";
    let enact = |code: &mut u32, id: &mut u32| unsafe {
        kod_welfare_enact_benefit(w.0, name.as_ptr(), name.len(), 3, 1000, 10, code, id)
    };
    assert_eq!(enact(&mut code, &mut id), KodStatus::Ok);
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_welfare_set_allocation(w.0, 3, 45_000_000, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(enact(&mut code, &mut id), KodStatus::Ok);
    assert_eq!((code, id), (0, 3));
    // Below the commitments: refused.
    assert_eq!(
        unsafe { kod_welfare_set_allocation(w.0, 3, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_welfare_change_benefit(w.0, 3, 500, 10, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_welfare_repeal_benefit(w.0, 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    // Schools, staff and beds.
    assert_eq!(
        unsafe { kod_welfare_change_places(w.0, 4, 0, 30_000, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_welfare_change_staff(w.0, 4, 0, 1_000, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_welfare_change_beds(w.0, 4, 2_000, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_welfare_change_beds(w.0, 4, -100_000, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    // Pension: a lower age needs more money than allocated.
    assert_eq!(
        unsafe { kod_welfare_set_pension(w.0, 60, 40, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    // Overrides only in sandbox.
    let reason = "Test";
    assert_eq!(
        unsafe { kod_welfare_deposit(w.0, 1_000, reason.as_ptr(), reason.len(), &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_welfare_set_mode(w.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_welfare_set_access(w.0, 4, 900, reason.as_ptr(), reason.len(), &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let flu = "Grippe";
    assert_eq!(
        unsafe {
            kod_welfare_start_epidemic(
                w.0,
                2,
                flu.as_ptr(),
                flu.len(),
                25,
                20,
                500,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    assert_eq!(
        unsafe { kod_welfare_advance_year(w.0, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&w);
    assert!(v.contains("\"year\":1937,"), "{v}");
    assert!(v.contains("\"name\":\"Grippe\",\"region\":2,"), "{v}");
    assert!(v.contains("Zugang Ostprovinz: 725"), "{v}");
    assert_eq!(
        unsafe { kod_welfare_sync_year(w.0, 1940, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_welfare_sync_year(w.0, 1939, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    assert!(view(&w).ends_with("\"errors\":0}"));
}

#[test]
fn add_region_and_empty_registry() {
    let mut h = W(ptr::null_mut());
    assert_eq!(
        unsafe { kod_welfare_create(KOD_ABI_VERSION, 1900, &mut h.0) },
        KodStatus::Ok
    );
    let mut code = 9;
    let mut id = 0;
    let n = "Insel";
    let edu = [300u16, 700, 0, 0];
    assert_eq!(
        unsafe {
            kod_welfare_add_region(
                h.0,
                n.as_ptr(),
                n.len(),
                1000,
                100,
                50,
                edu.as_ptr(),
                500,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let bad = [300u16, 600, 0, 0];
    let n = "Riff";
    assert_eq!(
        unsafe {
            kod_welfare_add_region(
                h.0,
                n.as_ptr(),
                n.len(),
                1000,
                100,
                50,
                bad.as_ptr(),
                500,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
    let v = view(&h);
    assert!(v.contains("\"literacy\":700"), "{v}");
    assert!(v.contains("\"benefits\":[]"), "{v}");
}

#[test]
fn save_and_load() {
    let w = fixture(1936);
    let mut code = 0;
    assert_eq!(
        unsafe { kod_welfare_advance_year(w.0, 3, &mut code) },
        KodStatus::Ok
    );
    let save = bytes(|b, cap, l| unsafe { kod_welfare_save(w.0, b, cap, l) });
    let mut back = W(ptr::null_mut());
    assert_eq!(
        unsafe { kod_welfare_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&w));
    let mut bad = save.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    let mut none = W(ptr::null_mut());
    assert_eq!(
        unsafe { kod_welfare_load(KOD_ABI_VERSION, bad.as_ptr(), bad.len(), &mut none.0) },
        KodStatus::InvalidSave
    );
}

#[test]
fn null_and_range_errors() {
    let mut h = W(ptr::null_mut());
    assert_eq!(
        unsafe { kod_welfare_create(KOD_ABI_VERSION, 9000, &mut h.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_welfare_create(KOD_ABI_VERSION + 1, 1900, &mut h.0) },
        KodStatus::AbiMismatch
    );
    let mut code = 0;
    assert_eq!(
        unsafe { kod_welfare_advance_year(ptr::null_mut(), 1, &mut code) },
        KodStatus::NullPointer
    );
    let w = fixture(1900);
    assert_eq!(
        unsafe { kod_welfare_set_allocation(w.0, 9, 1, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_welfare_change_places(w.0, 1, 7, 1, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe {
            kod_welfare_enact_benefit(w.0, ptr::null(), 0, 9, 1, 1, &mut code, ptr::null_mut())
        },
        KodStatus::InvalidArgument
    );
    let n = "X";
    assert_eq!(
        unsafe {
            kod_welfare_add_region(
                w.0,
                n.as_ptr(),
                n.len(),
                1,
                0,
                0,
                ptr::null(),
                0,
                &mut code,
                ptr::null_mut(),
            )
        },
        KodStatus::NullPointer
    );
    unsafe { kod_welfare_destroy(ptr::null_mut()) };
}
