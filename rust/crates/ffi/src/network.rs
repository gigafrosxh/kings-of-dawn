//! F-22 transport, energy and water networks over the C ABI
//! (`kod_network_*`, #32). Commands validate and apply directly on the state;
//! the validation result comes back through `out_code` (0 = applied, otherwise
//! `CommandError::code()`: 1 unauthorized, 2 unknown target, 3 invalid
//! argument, 4 conflict) and the message through `kod_last_error`.
//!
//! Stable tags: modes 0..=1 (realism, sandbox); networks 0..=2 (transport,
//! power, water); edge kinds 0..=6 (road, rail, canal, sea lane, air route,
//! power line, water main); node kinds 0..=5 (junction, settlement, port,
//! airport, power plant, waterworks). Capacities, supplies and demands are
//! units per month; money is in hundredths.

use std::fmt::Write as _;

use kod_core::{SaveFile, SimDate, Simulation};
use kod_network::{
    EdgeKind, Mode, Network, NetworkCommand, NetworkDomain, NetworkEvent, NetworkState, Node,
    NodeKind,
};

use super::polity::json_str;
use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Opaque network registry handle.
pub struct KodNetwork {
    state: NetworkState,
    events: Vec<NetworkEvent>,
    poisoned: bool,
}

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

fn bad(msg: &str) -> KodStatus {
    set_error(msg);
    KodStatus::InvalidArgument
}

/// # Safety
/// `s` valid for `len` bytes.
unsafe fn read_str(s: *const u8, len: usize) -> Result<String, KodStatus> {
    if len == 0 {
        return Ok(String::new());
    }
    if s.is_null() {
        set_error("null string");
        return Err(KodStatus::NullPointer);
    }
    // SAFETY: caller guarantees `len` readable bytes.
    String::from_utf8(unsafe { std::slice::from_raw_parts(s, len) }.to_vec()).map_err(|_| {
        set_error("string is not UTF-8");
        KodStatus::InvalidArgument
    })
}

/// # Safety
/// `h` null or a live, exclusively used handle.
unsafe fn with_handle(
    h: *mut KodNetwork,
    body: impl FnOnce(&mut KodNetwork) -> KodStatus,
) -> KodStatus {
    if h.is_null() {
        set_error("null handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a live, exclusively used handle.
    let handle = unsafe { &mut *h };
    if handle.poisoned {
        set_error("handle poisoned by an earlier panic");
        return KodStatus::Poisoned;
    }
    let status = guard(|| body(handle));
    if status == KodStatus::Panic {
        handle.poisoned = true;
    }
    status
}

fn new_handle(state: NetworkState) -> *mut KodNetwork {
    Box::into_raw(Box::new(KodNetwork {
        state,
        events: Vec::new(),
        poisoned: false,
    }))
}

fn create(
    abi_version: u32,
    out: *mut *mut KodNetwork,
    state: impl FnOnce() -> Result<NetworkState, String>,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        match state() {
            // SAFETY: checked non-null; caller guarantees validity.
            Ok(state) => unsafe { write_out(out, new_handle(state)) },
            Err(error) => {
                set_error(error);
                KodStatus::InvalidArgument
            }
        }
    })
}

/// Runs one command; writes the new ID to `out_id` (if non-null) when the
/// command created a node or edge.
///
/// # Safety
/// `h` live handle; `out_code` and `out_id` null or valid.
unsafe fn run(
    h: *mut KodNetwork,
    out_code: *mut u32,
    out_id: *mut u32,
    command: impl FnOnce() -> Result<NetworkCommand, KodStatus>,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let command = try_status!(command());
            let (code, id) = match handle.state.execute(&command) {
                Ok(events) => {
                    let id = events.iter().find_map(|e| match e {
                        NetworkEvent::NodeAdded { node } => Some(*node),
                        NetworkEvent::Built { edge, .. } => Some(*edge),
                        _ => None,
                    });
                    handle.events = events;
                    (0, id)
                }
                Err(error) => {
                    // The events of the latest successful command stay (#246).
                    set_error(error.to_string());
                    (error.code(), None)
                }
            };
            if let Some(id) = id
                && !out_id.is_null()
            {
                let status = write_out(out_id, id);
                if status != KodStatus::Ok {
                    return status;
                }
            }
            if out_code.is_null() {
                KodStatus::Ok
            } else {
                write_out(out_code, code)
            }
        })
    }
}

/// Creates an empty registry with mode (0 realism, 1 sandbox) and first period.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_create(
    abi_version: u32,
    mode: u8,
    year: i32,
    month: u8,
    out: *mut *mut KodNetwork,
) -> KodStatus {
    create(abi_version, out, || {
        let mode = match mode {
            0 => Mode::Realism,
            1 => Mode::Sandbox,
            _ => return Err("unknown mode".into()),
        };
        NetworkState::new(mode, (year, month)).map_err(|e| e.to_string())
    })
}

/// Creates a registry with the deterministic `kod-network` seed fixture
/// (realism, January 1936, polity 1).
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_create_fixture(
    abi_version: u32,
    out: *mut *mut KodNetwork,
) -> KodStatus {
    create(abi_version, out, || Ok(kod_network::seed_fixture()))
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_destroy(h: *mut KodNetwork) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Adds a node of `kind` (0..=5) owned by `polity`, optionally linked to an
/// F-21 settlement (0 = none). Utility supply and demand start at 0.
///
/// # Safety
/// `h` live handle; `name` valid for `name_len`; `out_id`, `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_add_node(
    h: *mut KodNetwork,
    kind: u8,
    polity: u32,
    settlement: u32,
    name: *const u8,
    name_len: usize,
    out_id: *mut u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, out_id, || {
            let kind = NodeKind::from_tag(kind).ok_or_else(|| bad("node kind must be 0..=5"))?;
            let name = read_str(name, name_len)?;
            Ok(NetworkCommand::AddNode {
                node: Node {
                    kind,
                    polity,
                    settlement,
                    name,
                    power_supply: 0,
                    power_demand: 0,
                    water_supply: 0,
                    water_demand: 0,
                },
            })
        })
    }
}

/// Builds an edge of `kind` (0..=6) between two nodes.
///
/// # Safety
/// `h` live handle; `out_id`, `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_build(
    h: *mut KodNetwork,
    kind: u8,
    from: u32,
    to: u32,
    capacity: u64,
    out_id: *mut u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, out_id, || {
            let kind = EdgeKind::from_tag(kind).ok_or_else(|| bad("edge kind must be 0..=6"))?;
            Ok(NetworkCommand::Build {
                kind,
                from,
                to,
                capacity,
            })
        })
    }
}

/// Adds capacity to an edge.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_expand(
    h: *mut KodNetwork,
    edge: u32,
    capacity: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(NetworkCommand::Expand { edge, capacity })
        })
    }
}

/// Interrupts (`open` = 0) or reopens (1) an edge.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_set_open(
    h: *mut KodNetwork,
    edge: u32,
    open: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            let open = match open {
                0 => false,
                1 => true,
                _ => return Err(bad("open must be 0 or 1")),
            };
            Ok(NetworkCommand::SetOpen { edge, open })
        })
    }
}

/// Funds (1) or stops (0) an edge's maintenance.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_set_maintenance(
    h: *mut KodNetwork,
    edge: u32,
    maintained: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            let maintained = match maintained {
                0 => false,
                1 => true,
                _ => return Err(bad("maintained must be 0 or 1")),
            };
            Ok(NetworkCommand::SetMaintenance { edge, maintained })
        })
    }
}

/// Sets the monthly transport demand from `from` to `to` (0 removes it).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_set_demand(
    h: *mut KodNetwork,
    from: u32,
    to: u32,
    amount: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            Ok(NetworkCommand::SetDemand { from, to, amount })
        })
    }
}

/// Sets a node's monthly supply and demand on network 1 (power) or 2 (water).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_set_utility(
    h: *mut KodNetwork,
    node: u32,
    network: u8,
    supply: u64,
    demand: u64,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            let network = Network::from_tag(network).ok_or_else(|| bad("network must be 0..=2"))?;
            Ok(NetworkCommand::SetUtility {
                node,
                network,
                supply,
                demand,
            })
        })
    }
}

/// Closes the open month: maintenance, wear and flow recomputation.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_advance_month(
    h: *mut KodNetwork,
    year: i32,
    month: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, std::ptr::null_mut(), || {
            if !(1..=12).contains(&month) {
                return Err(bad("month must be 1-12"));
            }
            Ok(NetworkCommand::AdvanceMonth {
                period: (year, month),
            })
        })
    }
}

const EDGE_KEYS: [&str; 7] = [
    "road",
    "rail",
    "canal",
    "sea_lane",
    "air_route",
    "power_line",
    "water_main",
];
const NODE_KEYS: [&str; 6] = [
    "junction",
    "settlement",
    "port",
    "airport",
    "power_plant",
    "waterworks",
];
const NETWORK_KEYS: [&str; 3] = ["transport", "power", "water"];

fn event_json(o: &mut String, e: &NetworkEvent) {
    let _ = match e {
        NetworkEvent::NodeAdded { node } => write!(o, r#"{{"type":"node_added","node":{node}}}"#),
        NetworkEvent::Built { edge, polity, cost } => write!(
            o,
            r#"{{"type":"built","edge":{edge},"polity":{polity},"cost":{cost}}}"#
        ),
        NetworkEvent::Expanded {
            edge,
            capacity,
            cost,
        } => write!(
            o,
            r#"{{"type":"expanded","edge":{edge},"capacity":{capacity},"cost":{cost}}}"#
        ),
        NetworkEvent::OpenChanged { edge, open } => {
            write!(
                o,
                r#"{{"type":"open_changed","edge":{edge},"open":{open}}}"#
            )
        }
        NetworkEvent::MaintenanceChanged { edge, maintained } => write!(
            o,
            r#"{{"type":"maintenance_changed","edge":{edge},"maintained":{maintained}}}"#
        ),
        NetworkEvent::DemandChanged { from, to, amount } => write!(
            o,
            r#"{{"type":"demand_changed","from":{from},"to":{to},"amount":{amount}}}"#
        ),
        NetworkEvent::UtilityChanged { node, network } => write!(
            o,
            r#"{{"type":"utility_changed","node":{node},"network":"{}"}}"#,
            NETWORK_KEYS[usize::from(network.tag())]
        ),
        NetworkEvent::Bottleneck { edge } => {
            write!(o, r#"{{"type":"bottleneck","edge":{edge}}}"#)
        }
        NetworkEvent::MonthClosed {
            period,
            maintenance,
        } => write!(
            o,
            r#"{{"type":"month_closed","period":[{},{}],"maintenance":{maintenance}}}"#,
            period.0, period.1
        ),
        NetworkEvent::MonthSkipped { period } => write!(
            o,
            r#"{{"type":"month_skipped","period":[{},{}]}}"#,
            period.0, period.1
        ),
    };
}

fn view_json(handle: &KodNetwork, polity: u32) -> String {
    let s = &handle.state;
    let f = s.flows();
    let mut o = String::new();
    let _ = write!(
        o,
        r#"{{"mode":"{}","period":[{},{}],"edge_kinds":["#,
        if s.mode() == Mode::Realism {
            "realism"
        } else {
            "sandbox"
        },
        s.period().0,
        s.period().1
    );
    for (i, k) in EdgeKind::ALL.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            r#"{{"tag":{},"key":"{}","network":"{}","available":{},"from_year":{},"unit_cost":{}}}"#,
            k.tag(),
            EDGE_KEYS[i],
            NETWORK_KEYS[usize::from(k.network().tag())],
            s.edge_available(*k),
            k.available_from(),
            k.unit_cost()
        );
    }
    o.push_str(r#"],"node_kinds":["#);
    for (i, k) in NodeKind::ALL.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            r#"{{"tag":{},"key":"{}","available":{},"from_year":{}}}"#,
            k.tag(),
            NODE_KEYS[i],
            s.node_available(*k),
            k.available_from()
        );
    }
    o.push_str(r#"],"nodes":["#);
    for (i, (id, n)) in s.nodes().iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            r#"{{"id":{id},"kind":"{}","polity":{},"settlement":{},"name":"#,
            NODE_KEYS[usize::from(n.kind.tag())],
            n.polity,
            n.settlement
        );
        json_str(&mut o, &n.name);
        let _ = write!(
            o,
            r#","power_supply":{},"power_demand":{},"power_served":{},"water_supply":{},"water_demand":{},"water_served":{}}}"#,
            n.power_supply,
            n.power_demand,
            f.power.get(id).copied().unwrap_or(0),
            n.water_supply,
            n.water_demand,
            f.water.get(id).copied().unwrap_or(0)
        );
    }
    o.push_str(r#"],"edges":["#);
    for (i, (id, e)) in s.edges().iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let effective = e.effective_capacity();
        let flow = f.edge_flow.get(id).copied().unwrap_or(0);
        let utilisation = if effective == 0 {
            0
        } else {
            u128::from(flow) * 1000 / u128::from(effective)
        };
        let _ = write!(
            o,
            r#"{{"id":{id},"kind":"{}","network":"{}","from":{},"to":{},"capacity":{},"effective_capacity":{effective},"condition":{},"open":{},"maintained":{},"maintenance_cost":{},"flow":{flow},"utilisation":{utilisation},"bottleneck":{}}}"#,
            EDGE_KEYS[usize::from(e.kind.tag())],
            NETWORK_KEYS[usize::from(e.kind.network().tag())],
            e.from,
            e.to,
            e.capacity,
            e.condition,
            e.open,
            e.maintained,
            e.maintenance_cost(),
            f.bottlenecks.contains(id)
        );
    }
    o.push_str(r#"],"demands":["#);
    for (i, ((from, to), amount)) in s.demands().iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            r#"{{"from":{from},"to":{to},"amount":{amount},"served":{}}}"#,
            f.transport.get(&(*from, *to)).copied().unwrap_or(0)
        );
    }
    let _ = write!(
        o,
        r#"],"spending":{},"events":["#,
        s.spending().get(&polity).copied().unwrap_or(0)
    );
    for (i, e) in handle.events.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        event_json(&mut o, e);
    }
    o.push_str("]}");
    o
}

/// Copies the read-only JSON view (two-call pattern): mode, open period, edge
/// and node kinds with their technology availability, all nodes (with served
/// power and water), edges (effective capacity, flow, utilisation in permille,
/// bottleneck flag), transport demands with served amounts, the spending of
/// `polity`, and the events of the latest successful command.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_view_json(
    h: *mut KodNetwork,
    polity: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            copy_out(view_json(handle, polity).as_bytes(), buf, cap, out_len)
        })
    }
}

/// Copies the IDs of the nodes reachable from `node` on `network` (0..=2) as a
/// JSON array (two-call pattern); empty for an unknown node.
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_reachable_json(
    h: *mut KodNetwork,
    node: u32,
    network: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let network =
                try_status!(Network::from_tag(network).ok_or_else(|| bad("network must be 0..=2")));
            let mut o = String::from("[");
            for (i, id) in handle.state.reachable(node, network).iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(o, "{id}");
            }
            o.push(']');
            copy_out(o.as_bytes(), buf, cap, out_len)
        })
    }
}

/// Serialises the registry (save container v1, schema `kod.network`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_save(
    h: *mut KodNetwork,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let (year, month) = handle.state.period();
            let date = SimDate::new(year, month, 1).expect("validated network period");
            let sim = Simulation::<NetworkDomain>::new(0, date, handle.state.clone());
            copy_out(&SaveFile::write(&sim), buf, cap, out_len)
        })
    }
}

/// Restores a validated registry from a `kod.network` save with no pending
/// commands. Events start empty.
///
/// # Safety
/// `data` valid for `len` bytes; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_network_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodNetwork,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if data.is_null() || out.is_null() {
            set_error("null pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: caller guarantees `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        match SaveFile::load::<NetworkDomain>(bytes) {
            Ok(sim) if sim.queued() == 0 => {
                // SAFETY: checked non-null; caller guarantees validity.
                unsafe { write_out(out, new_handle(sim.state().clone())) }
            }
            Ok(_) => {
                set_error("save contains pending network commands");
                KodStatus::InvalidSave
            }
            Err(error) => {
                set_error(error.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
