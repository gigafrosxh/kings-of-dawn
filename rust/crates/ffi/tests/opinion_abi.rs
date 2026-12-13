//! F-24 public opinion, media and unrest through the C ABI.

use std::ptr;

use kod_ffi::opinion::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct O(*mut KodOpinion);

impl Drop for O {
    fn drop(&mut self) {
        unsafe { kod_opinion_destroy(self.0) };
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

fn view(o: &O) -> String {
    String::from_utf8(bytes(|b, cap, l| unsafe {
        kod_opinion_view_json(o.0, b, cap, l)
    }))
    .unwrap()
}

fn fixture(year: i32) -> O {
    let mut h = O(ptr::null_mut());
    assert_eq!(
        unsafe { kod_opinion_create_fixture(KOD_ABI_VERSION, year, &mut h.0) },
        KodStatus::Ok
    );
    h
}

#[test]
fn fixture_view() {
    let o = fixture(1936);
    let v = view(&o);
    assert!(
        v.starts_with("{\"year\":1936,\"mode\":0,\"people\":6760000,\"freedom\":0,"),
        "{v}"
    );
    assert!(
        v.contains("\"name\":\"Arbeiterschaft\",\"kind\":0,\"size\":380,\"members\":2568800,"),
        "{v}"
    );
    assert!(v.contains("\"name\":\"Staatsrundfunk\",\"kind\":1,\"reach\":400,\"slant\":300,\"effective\":300,\"state\":true,"), "{v}");
    assert!(v.contains("\"explain\":{\"year\":1936,"), "{v}");
    assert!(v.contains("\"media_since\":[{\"kind\":0,\"since\":1605},{\"kind\":1,\"since\":1920},{\"kind\":2,\"since\":1936}]"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
}

#[test]
fn commands() {
    let o = fixture(1936);
    let mut code = 9;
    let mut id = 0;
    // Sandbox overrides are refused in realism.
    assert_eq!(
        unsafe { kod_opinion_trigger_event(o.0, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_opinion_set_mode(o.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_opinion_start_protest(o.0, 1, 1, 1, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert!(code == 0 || code == 4, "{code}");
    let protest = if code == 0 {
        id
    } else {
        // The workers already protest; take the active protest from the view.
        let v = view(&o);
        let key = "\"protests\":[{\"id\":";
        let at = v.find(key).expect("active protest") + key.len();
        v[at..].split(',').next().unwrap().parse().unwrap()
    };
    assert_eq!(
        unsafe { kod_opinion_open_dialogue(o.0, protest, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_opinion_open_dialogue(o.0, protest, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    let reason = "Test";
    assert_eq!(
        unsafe { kod_opinion_set_condition(o.0, 0, 100, reason.as_ptr(), reason.len(), &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(view(&o).contains("\"conditions\":[100,"));
    assert_eq!(
        unsafe { kod_opinion_set_press_freedom(o.0, 2, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let name = "Freie Stimme";
    assert_eq!(
        unsafe {
            kod_opinion_found_outlet(
                o.0,
                name.as_ptr(),
                name.len(),
                0,
                100,
                -500,
                0,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 4, "censorship allows only state outlets");
    assert_eq!(
        unsafe {
            kod_opinion_found_outlet(
                o.0,
                name.as_ptr(),
                name.len(),
                0,
                100,
                -500,
                1,
                &mut code,
                &mut id,
            )
        },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 5));
    assert!(view(&o).contains("\"slant\":-500,\"effective\":0,"));
    assert_eq!(
        unsafe { kod_opinion_close_outlet(o.0, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_opinion_advance_year(o.0, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(view(&o).starts_with("{\"year\":1937,"));
    // Demands: decide the first open one.
    let v = view(&o);
    let key = "\"demands\":[{\"id\":";
    let at = v.find(key).expect("open demand") + key.len();
    let demand: u32 = v[at..].split(',').next().unwrap().parse().unwrap();
    assert_eq!(
        unsafe { kod_opinion_grant_demand(o.0, demand, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_opinion_reject_demand(o.0, demand, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_opinion_reject_demand(o.0, 999, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 2);
    assert_eq!(
        unsafe { kod_opinion_sync_year(o.0, 1940, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_opinion_sync_year(o.0, 1940, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    assert!(view(&o).ends_with("\"errors\":0}"));
}

#[test]
fn empty_registry() {
    let mut o = O(ptr::null_mut());
    assert_eq!(
        unsafe { kod_opinion_create(KOD_ABI_VERSION, 1900, &mut o.0) },
        KodStatus::Ok
    );
    let v = view(&o);
    assert!(
        v.contains("\"groups\":[],\"outlets\":[],\"demands\":[],\"protests\":[]"),
        "{v}"
    );
    let mut code = 9;
    let mut id = 0;
    let n = "Land";
    assert_eq!(
        unsafe { kod_opinion_add_region(o.0, n.as_ptr(), n.len(), 1000, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    let g = "Bauern";
    assert_eq!(
        unsafe { kod_opinion_add_group(o.0, g.as_ptr(), g.len(), 1, 300, 50, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!((code, id), (0, 1));
    assert_eq!(
        unsafe { kod_opinion_add_group(o.0, g.as_ptr(), g.len(), 1, 300, 50, &mut code, &mut id) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    let r = "Radio";
    assert_eq!(
        unsafe {
            kod_opinion_found_outlet(o.0, r.as_ptr(), r.len(), 1, 100, 0, 1, &mut code, &mut id)
        },
        KodStatus::Ok
    );
    assert_eq!(code, 4, "no radio in 1900");
}

#[test]
fn save_and_load() {
    let o = fixture(1936);
    let mut code = 0;
    assert_eq!(
        unsafe { kod_opinion_advance_year(o.0, 3, &mut code) },
        KodStatus::Ok
    );
    let save = bytes(|b, cap, l| unsafe { kod_opinion_save(o.0, b, cap, l) });
    let mut back = O(ptr::null_mut());
    assert_eq!(
        unsafe { kod_opinion_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(view(&back), view(&o));
    let mut bad = save.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    let mut none = O(ptr::null_mut());
    assert_eq!(
        unsafe { kod_opinion_load(KOD_ABI_VERSION, bad.as_ptr(), bad.len(), &mut none.0) },
        KodStatus::InvalidSave
    );
}

#[test]
fn null_and_range_errors() {
    let mut h = O(ptr::null_mut());
    assert_eq!(
        unsafe { kod_opinion_create(KOD_ABI_VERSION, 9000, &mut h.0) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_opinion_create(KOD_ABI_VERSION + 1, 1900, &mut h.0) },
        KodStatus::AbiMismatch
    );
    let mut code = 0;
    assert_eq!(
        unsafe { kod_opinion_advance_year(ptr::null_mut(), 1, &mut code) },
        KodStatus::NullPointer
    );
    let o = fixture(1900);
    assert_eq!(
        unsafe { kod_opinion_set_press_freedom(o.0, 3, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_opinion_trigger_event(o.0, 6, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_opinion_set_condition(o.0, 6, 1, ptr::null(), 0, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_opinion_add_group(o.0, ptr::null(), 0, 7, 1, 1, &mut code, ptr::null_mut()) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_opinion_add_region(o.0, ptr::null(), 3, 1, &mut code, ptr::null_mut()) },
        KodStatus::NullPointer
    );
    unsafe { kod_opinion_destroy(ptr::null_mut()) };
}
