//! F-22 transport, energy and water networks through the C ABI.

use std::ptr;

use kod_ffi::network::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus, kod_last_error};

struct Net(*mut KodNetwork);

impl Drop for Net {
    fn drop(&mut self) {
        unsafe { kod_network_destroy(self.0) };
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

impl Net {
    fn seed() -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_network_create_fixture(KOD_ABI_VERSION, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn create(mode: u8, year: i32) -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_network_create(KOD_ABI_VERSION, mode, year, 1, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn view(&self) -> String {
        String::from_utf8(bytes(|buf, cap, len| unsafe {
            kod_network_view_json(self.0, 1, buf, cap, len)
        }))
        .unwrap()
    }

    fn reachable(&self, node: u32, network: u8) -> String {
        String::from_utf8(bytes(|buf, cap, len| unsafe {
            kod_network_reachable_json(self.0, node, network, buf, cap, len)
        }))
        .unwrap()
    }

    fn add_node(&self, kind: u8, name: &str) -> (u32, u32) {
        let (mut id, mut code) = (0, u32::MAX);
        assert_eq!(
            unsafe {
                kod_network_add_node(
                    self.0,
                    kind,
                    1,
                    0,
                    name.as_ptr(),
                    name.len(),
                    &mut id,
                    &mut code,
                )
            },
            KodStatus::Ok
        );
        (id, code)
    }

    fn build(&self, kind: u8, from: u32, to: u32, capacity: u64) -> (u32, u32) {
        let (mut id, mut code) = (0, u32::MAX);
        assert_eq!(
            unsafe { kod_network_build(self.0, kind, from, to, capacity, &mut id, &mut code) },
            KodStatus::Ok
        );
        (id, code)
    }

    fn save(&self) -> Vec<u8> {
        bytes(|buf, cap, len| unsafe { kod_network_save(self.0, buf, cap, len) })
    }
}

#[test]
fn fixture_view_reports_flows_within_capacity() {
    let net = Net::seed();
    let v = net.view();
    assert!(
        v.starts_with(r#"{"mode":"realism","period":[1936,1]"#),
        "{v}"
    );
    assert!(v.contains(r#""key":"air_route","network":"transport","available":true"#));
    assert!(v.contains(r#""name":"Hauptstadt""#));
    assert!(
        v.contains(r#"{"from":1,"to":2,"amount":1500,"served":1500}"#),
        "{v}"
    );
    assert!(
        v.contains(r#""power_demand":220,"power_served":200"#),
        "{v}"
    );
    // Power line 5→2 (edge 6) is saturated.
    assert!(
        v.contains(r#""id":6,"kind":"power_line","network":"power","from":5,"to":2,"capacity":200,"effective_capacity":200"#),
        "{v}"
    );
    assert!(
        v.contains(r#""flow":200,"utilisation":1000,"bottleneck":true"#),
        "{v}"
    );
    assert!(v.ends_with(r#""events":[]}"#));
}

#[test]
fn interruption_changes_reachability() {
    let net = Net::seed();
    assert_eq!(net.reachable(1, 0), "[1,2,3,4]");
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_network_set_open(net.0, 3, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(net.reachable(1, 0), "[1,2]");
    assert!(
        net.view()
            .contains(r#"{"type":"open_changed","edge":3,"open":false}"#)
    );
    assert!(
        net.view()
            .contains(r#"{"from":2,"to":4,"amount":600,"served":0}"#)
    );
    // A rejected command keeps the events of the latest success (#246).
    assert_eq!(
        unsafe { kod_network_expand(net.0, 99, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 2);
    assert!(
        net.view()
            .contains(r#"{"type":"open_changed","edge":3,"open":false}"#)
    );
    assert_eq!(net.reachable(1, 1), "[1,2,5]");
    assert_eq!(net.reachable(99, 0), "[]");
    assert_eq!(
        unsafe { kod_network_set_open(net.0, 3, 2, &mut code) },
        KodStatus::InvalidArgument
    );
}

#[test]
fn technology_gates_modern_networks_in_realism() {
    let net = Net::create(0, 1800);
    let (a, code) = net.add_node(1, "A");
    assert_eq!((a, code), (1, 0));
    let (b, _) = net.add_node(1, "B");
    let (_, code) = net.build(1, a, b, 100);
    assert_eq!(code, 4, "rail before 1825");
    assert!(last_error().contains("technology not yet available"));
    let (_, code) = net.add_node(4, "Kraftwerk");
    assert_eq!(code, 4, "power plant before 1882");
    let (edge, code) = net.build(2, a, b, 100);
    assert_eq!((edge, code), (1, 0), "canal is available");
    assert!(
        net.view()
            .contains(r#""key":"rail","network":"transport","available":false,"from_year":1825"#)
    );

    let sandbox = Net::create(1, 1800);
    let (a, _) = sandbox.add_node(1, "A");
    let (b, _) = sandbox.add_node(1, "B");
    assert_eq!(sandbox.build(1, a, b, 100), (1, 0));
}

#[test]
fn commands_validate_and_month_closes() {
    let net = Net::seed();
    let mut code = u32::MAX;
    // Unknown kinds and networks are rejected before the domain.
    assert_eq!(
        unsafe { kod_network_build(net.0, 9, 1, 2, 5, ptr::null_mut(), &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_network_set_utility(net.0, 5, 7, 1, 0, &mut code) },
        KodStatus::InvalidArgument
    );
    // Domain rejections return the error code.
    assert_eq!(net.build(3, 1, 3, 5).1, 3, "sea lane needs two ports");
    assert_eq!(
        unsafe { kod_network_expand(net.0, 99, 5, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 2);
    assert!(net.view().ends_with(r#""events":[]}"#));
    assert_eq!(
        unsafe { kod_network_expand(net.0, 2, 300, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(
        net.view()
            .contains(r#"{"type":"expanded","edge":2,"capacity":1500,"cost":1800}"#)
    );
    assert_eq!(
        unsafe { kod_network_set_maintenance(net.0, 1, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_network_set_demand(net.0, 1, 2, 100, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_network_set_utility(net.0, 2, 1, 0, 100, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_network_advance_month(net.0, 1936, 2, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4, "only the open month closes");
    assert_eq!(
        unsafe { kod_network_advance_month(net.0, 1936, 13, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_network_advance_month(net.0, 1936, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = net.view();
    assert!(v.contains(r#""period":[1936,2]"#), "{v}");
    assert!(
        v.contains(r#""type":"month_closed","period":[1936,1]"#),
        "{v}"
    );
    assert!(v.contains(r#""id":1,"kind":"road","network":"transport","from":1,"to":2,"capacity":400,"effective_capacity":396,"condition":990,"open":true,"maintained":false"#), "{v}");
}

#[test]
fn save_round_trips_and_rejects_garbage() {
    let net = Net::seed();
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_network_set_open(net.0, 2, 0, &mut code) },
        KodStatus::Ok
    );
    let save = net.save();
    let mut h = Net(ptr::null_mut());
    assert_eq!(
        unsafe { kod_network_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut h.0) },
        KodStatus::Ok
    );
    let original = net
        .view()
        .replace(r#"{"type":"open_changed","edge":2,"open":false}"#, "");
    assert_eq!(h.view(), original);
    assert_eq!(h.save(), save);

    let mut bad = save.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    let mut g = Net(ptr::null_mut());
    assert_eq!(
        unsafe { kod_network_load(KOD_ABI_VERSION, bad.as_ptr(), bad.len(), &mut g.0) },
        KodStatus::InvalidSave
    );
    assert_eq!(
        unsafe { kod_network_load(KOD_ABI_VERSION + 1, save.as_ptr(), save.len(), &mut g.0) },
        KodStatus::AbiMismatch
    );
}

#[test]
fn null_handles_are_rejected() {
    let mut code = 0;
    assert_eq!(
        unsafe { kod_network_set_open(ptr::null_mut(), 1, 1, &mut code) },
        KodStatus::NullPointer
    );
    let mut len = 0;
    assert_eq!(
        unsafe { kod_network_view_json(ptr::null_mut(), 1, ptr::null_mut(), 0, &mut len) },
        KodStatus::NullPointer
    );
    unsafe { kod_network_destroy(ptr::null_mut()) };
    let mut out = ptr::null_mut();
    assert_eq!(
        unsafe { kod_network_create(KOD_ABI_VERSION, 5, 1936, 1, &mut out) },
        KodStatus::InvalidArgument
    );
}
