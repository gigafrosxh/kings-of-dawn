//! F-27 relations, recognition and negotiations through the C ABI.

use std::ptr;

use kod_ffi::diplomacy::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus, kod_last_error};

struct Dip(*mut KodDiplomacy);

impl Drop for Dip {
    fn drop(&mut self) {
        unsafe { kod_diplomacy_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    assert_eq!(buf.len(), len);
    buf
}

fn last_error() -> String {
    String::from_utf8(bytes(|buf, cap, len| unsafe {
        kod_last_error(buf, cap, len)
    }))
    .unwrap()
}

impl Dip {
    fn seed() -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_diplomacy_create_fixture(KOD_ABI_VERSION, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn create(mode: u8, year: i32) -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_diplomacy_create(KOD_ABI_VERSION, mode, year, 1, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn view(&self, polity: u32) -> String {
        String::from_utf8(bytes(|buf, cap, len| unsafe {
            kod_diplomacy_view_json(self.0, polity, buf, cap, len)
        }))
        .unwrap()
    }

    /// Terms as `(kind, side, region)`.
    fn propose(&self, by: u32, to: u32, terms: &[(u8, u8, u32)], counters: u32) -> (u32, u32) {
        let kinds: Vec<u8> = terms.iter().map(|t| t.0).collect();
        let sides: Vec<u8> = terms.iter().map(|t| t.1).collect();
        let regions: Vec<u32> = terms.iter().map(|t| t.2).collect();
        let (mut id, mut code) = (0, u32::MAX);
        assert_eq!(
            unsafe {
                kod_diplomacy_propose(
                    self.0,
                    by,
                    to,
                    kinds.as_ptr(),
                    sides.as_ptr(),
                    regions.as_ptr(),
                    terms.len(),
                    counters,
                    &mut id,
                    &mut code,
                )
            },
            KodStatus::Ok
        );
        (id, code)
    }

    fn respond(&self, by: u32, proposal: u32, accept: u8) -> u32 {
        let mut code = u32::MAX;
        assert_eq!(
            unsafe { kod_diplomacy_respond(self.0, by, proposal, accept, &mut code) },
            KodStatus::Ok
        );
        code
    }

    fn save(&self) -> Vec<u8> {
        bytes(|buf, cap, len| unsafe { kod_diplomacy_save(self.0, buf, cap, len) })
    }
}

const MUTUAL: [(u8, u8, u32); 3] = [(1, 0, 0), (0, 0, 0), (0, 1, 0)];

#[test]
fn fixture_view_reports_status_trade_and_treaties() {
    let d = Dip::seed();
    let v = d.view(1);
    assert!(
        v.starts_with(r#"{"mode":"realism","period":[1936,1],"embassies_available":true,"embassy_year":1500,"polity":1"#),
        "{v}"
    );
    assert!(
        v.contains(r#"{"partner":2,"opinion":"#)
            && v.contains(r#""relations":true,"trade_agreement":true,"status":"cordial","trade_factor":1300,"trade_interest":"high","treaty_block":"""#),
        "{v}"
    );
    assert!(
        v.contains(r#""embassy_out":{"envoy":101,"since":[1936,1]}"#),
        "{v}"
    );
    assert!(
        v.contains(r#""status":"no_relations","trade_factor":0,"trade_interest":"none","treaty_block":"no_relations","recognizes":false,"recognized_by":true"#),
        "{v}"
    );
    assert!(
        v.contains(r#""claim_in":{"regions":[7,8],"tension":50}"#),
        "{v}"
    );
    assert!(
        v.contains(r#""from":3,"to":1,"negotiation":3,"counters":0,"created":[1936,1],"status":"open","demand":false,"terms":[{"kind":"recognize","side":"addressee"},{"kind":"relations"}]"#),
        "{v}"
    );
}

#[test]
fn offers_bind_only_on_acceptance_by_the_addressee() {
    let d = Dip::create(0, 1936);
    let (id, code) = d.propose(1, 2, &MUTUAL, 0);
    assert_eq!((id, code), (1, 0));
    let v = d.view(1);
    assert!(v.contains(r#""status":"no_relations""#), "{v}");
    assert!(
        v.contains(r#""recognizes":false,"recognized_by":false"#),
        "{v}"
    );

    // Neither the proposer nor a third polity may accept.
    assert_eq!(d.respond(1, id, 1), 1);
    assert!(last_error().contains("unauthorized"), "{}", last_error());
    assert_eq!(d.respond(3, id, 1), 1);
    assert_eq!(d.respond(2, id, 1), 0);
    let v = d.view(1);
    assert!(
        v.contains(
            r#""opinion":25,"trust":55,"relations":true,"trade_agreement":false,"status":"cordial""#
        ),
        "{v}"
    );
    assert!(
        v.contains(r#""recognizes":true,"recognized_by":true"#),
        "{v}"
    );
    assert!(
        v.contains(r#"{"type":"proposal_closed","proposal":1,"status":"accepted"}"#),
        "{v}"
    );
}

#[test]
fn counter_offer_and_trade_agreement() {
    let d = Dip::create(0, 1936);
    let (first, _) = d.propose(1, 2, &[(1, 0, 0), (3, 0, 0)], 0);
    // Trade needs mutual recognition: acceptance is refused as a whole.
    assert_eq!(d.respond(2, first, 1), 4);
    assert!(
        last_error().contains("mutual recognition"),
        "{}",
        last_error()
    );
    assert!(d.view(1).contains(r#""relations":false"#));

    let mut terms = MUTUAL.to_vec();
    terms.push((3, 0, 0));
    let (counter, code) = d.propose(2, 1, &terms, first);
    assert_eq!((counter, code), (2, 0));
    let v = d.view(1);
    assert!(
        v.contains(r#"{"id":1,"from":1,"to":2,"negotiation":1,"counters":0,"created":[1936,1],"status":"countered""#),
        "{v}"
    );
    assert!(
        v.contains(r#""id":2,"from":2,"to":1,"negotiation":1,"counters":1"#),
        "{v}"
    );
    assert_eq!(d.respond(1, counter, 1), 0);
    assert!(
        d.view(2)
            .contains(r#""trade_agreement":true,"status":"cordial","trade_factor":1300"#)
    );
}

#[test]
fn embassies_disputes_and_month_close() {
    let d = Dip::create(1, 1450);
    let mut terms = MUTUAL.to_vec();
    terms.push((2, 0, 0));
    let (id, _) = d.propose(1, 2, &terms, 0);
    assert_eq!(d.respond(2, id, 1), 0);
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_diplomacy_open_embassy(d.0, 1, 2, 42, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(
        d.view(1)
            .contains(r#""embassy_out":{"envoy":42,"since":[1450,1]}"#)
    );
    // Expulsion by the host.
    assert_eq!(
        unsafe { kod_diplomacy_close_embassy(d.0, 2, 1, 2, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(d.view(1).contains(r#""accredited_out":false"#));

    for region in [5, 6] {
        assert_eq!(
            unsafe { kod_diplomacy_raise_dispute(d.0, 2, 1, region, &mut code) },
            KodStatus::Ok
        );
        assert_eq!(code, 0);
    }
    assert!(d.view(1).contains(r#""status":"crisis""#));
    assert_eq!(
        unsafe { kod_diplomacy_advance_month(d.0, 1450, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = d.view(1);
    assert!(v.contains(r#""period":[1450,2]"#), "{v}");
    assert!(
        v.contains(r#""claim_in":{"regions":[5,6],"tension":45}"#),
        "{v}"
    );
    assert!(
        v.contains(r#"{"type":"month_closed","period":[1450,1]}"#),
        "{v}"
    );

    // Realism before 1500: no permanent embassies.
    let r = Dip::create(0, 1450);
    let (id, _) = r.propose(1, 2, &terms, 0);
    assert_eq!(r.respond(2, id, 1), 4);
    assert!(r.view(1).contains(r#""embassies_available":false"#));
}

#[test]
fn demands_are_marked_in_the_view() {
    // #260: only terms of the addressee (polity 4: 3 already recognizes
    // 1, which cannot be demanded again, #338).
    let d = Dip::seed();
    let (id, code) = d.propose(1, 4, &[(4, 1, 7), (0, 1, 0)], 0);
    assert_eq!(code, 0);
    let v = d.view(1);
    assert!(
        v.contains(&format!(r#""id":{id},"from":1,"to":4,"negotiation":{id},"counters":0,"created":[1936,1],"status":"open","demand":true"#)),
        "{v}"
    );
}

#[test]
fn invalid_input_is_reported() {
    let d = Dip::create(0, 1936);
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_diplomacy_set_recognition(d.0, 1, 2, 2, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_diplomacy_set_recognition(d.0, 1, 1, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
    assert_eq!(
        unsafe { kod_diplomacy_sever_relations(d.0, 1, 2, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    let kinds = [9u8];
    let zero = [0u8];
    let regions = [0u32];
    assert_eq!(
        unsafe {
            kod_diplomacy_propose(
                d.0,
                1,
                2,
                kinds.as_ptr(),
                zero.as_ptr(),
                regions.as_ptr(),
                1,
                0,
                ptr::null_mut(),
                &mut code,
            )
        },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe {
            kod_diplomacy_propose(
                d.0,
                1,
                2,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                1,
                0,
                ptr::null_mut(),
                &mut code,
            )
        },
        KodStatus::NullPointer
    );
    assert_eq!(
        unsafe { kod_diplomacy_advance_month(d.0, 1936, 13, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_diplomacy_withdraw(ptr::null_mut(), 1, 1, &mut code) },
        KodStatus::NullPointer
    );
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_diplomacy_create(KOD_ABI_VERSION, 2, 1936, 1, &mut h) },
        KodStatus::InvalidArgument
    );
}

#[test]
fn a_rejected_command_without_out_code_is_an_error() {
    // #317: without an output parameter the status reports the rejection.
    let d = Dip::create(0, 1936);
    assert_eq!(
        unsafe { kod_diplomacy_sever_relations(d.0, 1, 2, std::ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    assert!(!last_error().is_empty());
    assert_eq!(
        unsafe { kod_diplomacy_set_recognition(d.0, 1, 2, 1, std::ptr::null_mut()) },
        KodStatus::Ok
    );
}

#[test]
fn save_round_trips_and_rejects_corruption() {
    let d = Dip::seed();
    let save = d.save();
    let mut loaded = Dip(ptr::null_mut());
    assert_eq!(
        unsafe { kod_diplomacy_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut loaded.0) },
        KodStatus::Ok
    );
    // Events start empty after a load; the rest is identical.
    assert_eq!(loaded.view(1), d.view(1));
    assert_eq!(loaded.save(), save);

    let mut broken = save.clone();
    let last = broken.len() - 40;
    broken[last] ^= 0xff;
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_diplomacy_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut h) },
        KodStatus::InvalidSave
    );
    assert!(h.is_null());
}

#[test]
fn side_is_ignored_for_relations_and_trade() {
    // #267: the header documents `side` as ignored by kinds 1 and 3.
    let d = Dip::create(0, 1936);
    let (id, code) = d.propose(1, 2, &[(1, 255, 0), (3, 255, 0)], 0);
    assert_eq!(code, 0);
    assert!(id > 0);
    assert!(d.view(1).contains(r#"{"kind":"relations"}"#));
    // Kinds that use `side` still reject values other than 0 and 1.
    let kinds = [0u8];
    let sides = [255u8];
    let regions = [0u32];
    let mut code = u32::MAX;
    assert_eq!(
        unsafe {
            kod_diplomacy_propose(
                d.0,
                1,
                2,
                kinds.as_ptr(),
                sides.as_ptr(),
                regions.as_ptr(),
                1,
                0,
                ptr::null_mut(),
                &mut code,
            )
        },
        KodStatus::InvalidArgument
    );
}
