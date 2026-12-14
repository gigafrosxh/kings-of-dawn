//! F-28 treaties, alliances and international organizations through the C ABI.

use std::ptr;

use kod_ffi::treaty::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct T(*mut KodTreaty);

impl Drop for T {
    fn drop(&mut self) {
        unsafe { kod_treaty_destroy(self.0) };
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

fn view(t: &T) -> String {
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_treaty_view_json(t.0, b, cap, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> T {
    let mut h = T(ptr::null_mut());
    assert_eq!(
        unsafe { kod_treaty_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

fn last_error() -> String {
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_ffi::kod_last_error(b, cap, l)
    }))
    .unwrap()
}

/// Id of the treaty titled `title` in a view.
fn treaty_id(v: &str, title: &str) -> u32 {
    let at = v
        .find(&format!("\"title\":\"{title}\""))
        .unwrap_or_else(|| panic!("{title}"));
    let start = v[..at].rfind("\"id\":").unwrap() + 5;
    v[start..at].trim_end_matches(',').parse().unwrap()
}

#[test]
fn fixture_view() {
    let t = fixture(1936);
    let v = view(&t);
    assert!(v.starts_with("{\"year\":1936,\"mode\":0,\"own\":1,"), "{v}");
    assert!(v.contains("\"name\":\"Westbund\",\"own\":false,"), "{v}");
    assert!(
        v.contains("\"title\":\"Handelsabkommen mit der Ostmark\""),
        "{v}"
    );
    assert!(v.contains("\"in_force\":3,"), "{v}");
    assert!(v.contains("\"awaiting\":1,"), "{v}");
    assert!(v.contains("\"name\":\"Liga der Staaten\""), "{v}");
    assert!(
        v.contains("\"name\":\"Bündnis des Südens\",\"treaty\":"),
        "{v}"
    );
    assert_eq!(v.matches("\"arbitrated\":").count(), 1, "{v}");
    assert_eq!(v.matches("\"min\":").count(), 7, "seven clause kinds");
    // The draft forecasts the answer of the Ostmark.
    assert!(v.contains("\"forecast\":[{\"party\":5,"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn draft_propose_ratify() {
    let t = fixture(1936);
    let title = "Zollabkommen";
    let parties = [1u32, 3];
    let mut code = 9;
    let mut id = 0;
    assert_eq!(
        unsafe {
            kod_treaty_draft(
                t.0,
                title.as_ptr(),
                title.len(),
                parties.as_ptr(),
                parties.len(),
                5,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(treaty_id(&view(&t), title), id);
    // Propose without a clause is refused.
    assert_eq!(
        unsafe { kod_treaty_propose(t.0, id, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert!(last_error().contains("clause"), "{}", last_error());
    assert_eq!(
        unsafe { kod_treaty_add_clause(t.0, id, 0, 8, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_treaty_add_clause(t.0, id, 9, 0, 0, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_treaty_propose(t.0, id, ptr::null_mut()) },
        KodStatus::Ok
    );
    let v = view(&t);
    assert!(
        v.contains(&format!(
            "{{\"id\":{id},\"title\":\"Zollabkommen\",\"proposer\":1,\"parties\":[1,3]"
        )),
        "{v}"
    );
    assert!(v.contains("\"status\":1,"), "{v}");
    // Not in force before the own ratification.
    assert_eq!(
        unsafe { kod_treaty_ratify(t.0, id, 1, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&t);
    assert!(v.contains("\"in_force\":4,"), "{v}");
    // Breach without arbitration: the treaty is broken and recorded.
    assert_eq!(
        unsafe { kod_treaty_breach(t.0, id, 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&t);
    assert_eq!(v.matches("\"arbitrated\":").count(), 2, "{v}");
    assert_eq!(
        unsafe { kod_treaty_withdraw(t.0, id, 1, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
}

#[test]
fn year_save_load() {
    let t = fixture(1936);
    let mut code = 9;
    for _ in 0..3 {
        assert_eq!(
            unsafe { kod_treaty_advance_year(t.0, &mut code) },
            KodStatus::Ok
        );
        assert_eq!(code, 0);
    }
    let v = view(&t);
    assert!(v.starts_with("{\"year\":1939,"), "{v}");
    // The trade agreement of 1933 ran out in 1938, the open offer lapsed.
    assert!(v.contains("\"in_force\":2,"), "{v}");
    assert!(v.contains("\"awaiting\":0,"), "{v}");
    let saved = bytes(|b, cap, l| unsafe { kod_treaty_save(t.0, b, cap, l) });
    let mut back = T(ptr::null_mut());
    assert_eq!(
        unsafe { kod_treaty_load(KOD_ABI_VERSION, saved.as_ptr(), saved.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), v);
    let mut broken = saved.clone();
    let last = broken.len() - 1;
    broken[last] ^= 0xFF;
    let mut bad = T(ptr::null_mut());
    assert_eq!(
        unsafe { kod_treaty_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut bad.0) },
        KodStatus::InvalidSave
    );
    assert_eq!(
        unsafe { kod_treaty_sync_year(t.0, 1930, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
}

#[test]
fn organizations_and_sandbox() {
    let mut h = T(ptr::null_mut());
    let name = "Eigenland";
    assert_eq!(
        unsafe { kod_treaty_create(KOD_ABI_VERSION, 1850, name.as_ptr(), name.len(), &mut h.0) },
        KodStatus::Ok
    );
    let mut code = 9;
    let mut other = 0;
    let n = "Nachbar";
    assert_eq!(
        unsafe { kod_treaty_add_party(h.0, n.as_ptr(), n.len(), &mut code, &mut other) },
        KodStatus::Ok
    );
    assert_eq!(other, 2);
    let org = "Bund";
    let mut id = 0;
    // Realism in 1850: no organizations yet.
    assert_eq!(
        unsafe {
            kod_treaty_found_organization(
                h.0,
                org.as_ptr(),
                org.len(),
                0,
                100,
                666,
                1,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert!(last_error().contains("epoch"));
    assert_eq!(
        unsafe { kod_treaty_set_relation(h.0, 1, 2, 50, 80, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_treaty_set_mode(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_treaty_set_relation(h.0, 1, 2, 50, 80, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe {
            kod_treaty_found_organization(
                h.0,
                org.as_ptr(),
                org.len(),
                3,
                100,
                666,
                1,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let mut accession = 0;
    assert_eq!(
        unsafe { kod_treaty_apply_membership(h.0, id, 2, &mut code, &mut accession) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_treaty_ratify(h.0, accession, 1, 1, &mut code) },
        KodStatus::Ok
    );
    assert!(
        view(&h).contains("\"members\":[{\"party\":1,"),
        "{}",
        view(&h)
    );
    assert!(
        view(&h).contains("{\"party\":2,\"joined\":1850,\"paid\":0}"),
        "{}",
        view(&h)
    );
    assert_eq!(
        unsafe { kod_treaty_leave_organization(h.0, id, 2, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(view(&h).contains("\"memberships\":1,"));
    assert_eq!(
        unsafe { kod_treaty_view_json(ptr::null_mut(), ptr::null_mut(), 0, ptr::null_mut()) },
        KodStatus::NullPointer
    );
}
