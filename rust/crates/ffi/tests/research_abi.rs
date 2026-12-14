//! F-26 research, inventions and knowledge transfer through the C ABI.

use std::ptr;

use kod_ffi::research::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct R(*mut KodResearch);

impl Drop for R {
    fn drop(&mut self) {
        unsafe { kod_research_destroy(self.0) };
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

fn view(r: &R) -> String {
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_research_view_json(r.0, b, cap, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> R {
    let mut h = R(ptr::null_mut());
    assert_eq!(
        unsafe { kod_research_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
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

/// Id of the technology with `key` in a view.
fn tech_id(v: &str, key: &str) -> u32 {
    let at = v
        .find(&format!("\"key\":\"{key}\""))
        .unwrap_or_else(|| panic!("{key}"));
    let start = v[..at].rfind("\"id\":").unwrap() + 5;
    v[start..at].trim_end_matches(',').parse().unwrap()
}

#[test]
fn fixture_view() {
    let r = fixture(1936);
    let v = view(&r);
    assert!(
        v.starts_with("{\"year\":1936,\"mode\":0,\"patent_since\":1474,\"patent_years\":20,"),
        "{v}"
    );
    assert!(v.contains("\"slots\":3,"), "{v}");
    assert!(
        v.contains("\"key\":\"ironworking\",\"name\":\"Eisenverarbeitung\""),
        "{v}"
    );
    assert!(
        v.contains("\"key\":\"steam_engine\",\"name\":\"Dampfmaschine\""),
        "{v}"
    );
    assert!(v.contains("\"name\":\"Nordreich\",\"lead\":15,"), "{v}");
    assert_eq!(v.matches("\"output\":").count(), 6, "six institution kinds");
    assert!(v.contains("\"project\":{\"tech\":"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn commands_follow_the_rules() {
    let r = fixture(1936);
    let v = view(&r);
    let mut code = 9;
    let computer = tech_id(&v, "computer");
    let ai = tech_id(&v, "ai");
    // A locked technology cannot be started or granted.
    let mut id = 0;
    let name = "Rechenlabor";
    assert_eq!(
        unsafe {
            kod_research_found_institution(r.0, name.as_ptr(), name.len(), 4, &mut code, &mut id)
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(id, 4);
    assert_eq!(
        unsafe { kod_research_start(r.0, id, ai, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    // A research centre needs computers in realism.
    let centre = "Zentrum";
    assert_eq!(
        unsafe {
            kod_research_found_institution(
                r.0,
                centre.as_ptr(),
                centre.len(),
                5,
                &mut code,
                ptr::null_mut(),
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    // Computers: prerequisites known, the lab can research them.
    assert_eq!(
        unsafe { kod_research_start(r.0, id, computer, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(view(&r).contains(&format!("\"project\":{{\"tech\":{computer},")));
    assert_eq!(
        unsafe { kod_research_cancel(r.0, id, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    // A foreign patent can be bypassed with a licence.
    assert_eq!(
        unsafe { kod_research_buy_licence(r.0, computer, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&r);
    let at = v.find("\"key\":\"computer\"").unwrap();
    assert!(v[at..].contains("\"status\":0,"), "{v}");
    // Sandbox: grant, edit the graph, but never a cycle.
    assert_eq!(
        unsafe { kod_research_grant(r.0, ai, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_research_set_mode(r.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_research_grant(r.0, ai, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let writing = tech_id(&v, "writing");
    assert_eq!(
        unsafe { kod_research_set_prerequisites(r.0, writing, &ai, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4, "writing would need ai, which needs writing");
    assert!(last_error().contains("cycle"), "{}", last_error());
    // A new technology with prerequisites.
    let key = "telescope";
    let tname = "Fernrohr";
    let pre = [writing];
    let mut tid = 0;
    assert_eq!(
        unsafe {
            kod_research_add_technology(
                r.0,
                key.as_ptr(),
                key.len(),
                tname.as_ptr(),
                tname.len(),
                0,
                1608,
                500,
                pre.as_ptr(),
                pre.len(),
                -1,
                1,
                &mut code,
                &mut tid,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(tid > 0);
    let unknown = [999];
    assert_eq!(
        unsafe { kod_research_set_prerequisites(r.0, tid, unknown.as_ptr(), 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 2);
    // A second new technology on top of the first: closing the loop is a cycle.
    let key2 = "microscope";
    let mut mid = 0;
    let pre2 = [tid];
    assert_eq!(
        unsafe {
            kod_research_add_technology(
                r.0,
                key2.as_ptr(),
                key2.len(),
                key2.as_ptr(),
                key2.len(),
                2,
                1620,
                500,
                pre2.as_ptr(),
                pre2.len(),
                -1,
                0,
                &mut code,
                &mut mid,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_research_set_prerequisites(r.0, tid, &mid, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4, "cycle refused");
    assert!(last_error().contains("cycle"), "{}", last_error());
    // Budget, education, foreign states, years.
    assert_eq!(
        unsafe { kod_research_set_budget(r.0, 1500, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_research_set_education(r.0, 1001, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
    let fname = "Ostmark";
    let mut fid = 0;
    assert_eq!(
        unsafe {
            kod_research_add_foreign(r.0, fname.as_ptr(), fname.len(), 5, &mut code, &mut fid)
        },
        KodStatus::Ok
    );
    assert_eq!((code, fid), (0, 4));
    assert_eq!(
        unsafe { kod_research_foreign_learns(r.0, fid, writing, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_research_advance_year(r.0, 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_research_sync_year(r.0, 1940, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = view(&r);
    assert!(v.starts_with("{\"year\":1940,\"mode\":1,"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn save_and_load() {
    let r = fixture(1936);
    let mut code = 0;
    assert_eq!(
        unsafe { kod_research_advance_year(r.0, 1, &mut code) },
        KodStatus::Ok
    );
    let save = bytes(|b, cap, l| unsafe { kod_research_save(r.0, b, cap, l) });
    let mut back = R(ptr::null_mut());
    assert_eq!(
        unsafe { kod_research_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&r));
    let mut broken = save.clone();
    let last = broken.len() - 1;
    broken[last] ^= 0xFF;
    let mut bad = R(ptr::null_mut());
    assert_eq!(
        unsafe { kod_research_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut bad.0) },
        KodStatus::InvalidSave
    );
}

#[test]
fn null_and_bad_arguments() {
    let mut code = 0;
    assert_eq!(
        unsafe { kod_research_set_mode(ptr::null_mut(), 0, &mut code) },
        KodStatus::NullPointer
    );
    let r = fixture(1936);
    assert_eq!(
        unsafe { kod_research_set_mode(r.0, 7, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe {
            kod_research_found_institution(r.0, ptr::null(), 3, 0, &mut code, ptr::null_mut())
        },
        KodStatus::NullPointer
    );
    assert_eq!(
        unsafe {
            kod_research_found_institution(r.0, "x".as_ptr(), 1, 9, &mut code, ptr::null_mut())
        },
        KodStatus::InvalidArgument
    );
    let many = [1u32; 9];
    assert_eq!(
        unsafe { kod_research_set_prerequisites(r.0, 1, many.as_ptr(), many.len(), &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_research_set_prerequisites(r.0, 1, ptr::null(), 2, &mut code) },
        KodStatus::NullPointer
    );
    let mut h = R(ptr::null_mut());
    assert_eq!(
        unsafe { kod_research_create(KOD_ABI_VERSION, 9000, &mut h.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_research_create(KOD_ABI_VERSION + 1, 1936, &mut h.0) },
        KodStatus::AbiMismatch
    );
    // Without out_code a rejection is reported as SubmitRejected.
    assert_eq!(
        unsafe { kod_research_grant(r.0, 1, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    let mut c = R(ptr::null_mut());
    assert_eq!(
        unsafe { kod_research_create_catalogue(KOD_ABI_VERSION, 1936, &mut c.0) },
        KodStatus::Ok
    );
    assert!(view(&c).contains("\"known\":0,\"total\":43,"));
}
