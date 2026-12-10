use kod_core::{
    ActorId, CommandEnvelope, CommandError, Decode, Domain, Encode, SaveFile, SimDate, Simulation,
};
use kod_network::*;

use NetworkCommand as C;

fn node(kind: NodeKind, name: &str) -> Node {
    Node {
        kind,
        polity: 1,
        settlement: 0,
        name: name.into(),
        power_supply: 0,
        power_demand: 0,
        water_supply: 0,
        water_demand: 0,
    }
}

fn run(state: &mut Simulation<NetworkDomain>, actor: u32, commands: &[C]) {
    let tick = state.next_tick();
    for (i, c) in commands.iter().enumerate() {
        state
            .submit(CommandEnvelope {
                actor: ActorId::new(actor),
                sequence: state_sequence(i),
                execute_at: tick,
                command: c.clone(),
            })
            .unwrap();
    }
}

fn state_sequence(i: usize) -> u64 {
    i as u64 + 1
}

fn check(s: &NetworkState, c: &C) -> Result<(), CommandError> {
    NetworkDomain::validate(s, ActorId::new(2), c)
}

fn apply(s: &mut NetworkState, c: &C) -> Vec<NetworkEvent> {
    check(s, c).unwrap();
    let mut sim = Simulation::<NetworkDomain>::new(1, SimDate::new(1936, 1, 2).unwrap(), s.clone());
    run(&mut sim, 2, std::slice::from_ref(c));
    let report = sim.step();
    *s = sim.state().clone();
    report.events
}

fn flows(s: &NetworkState) -> FlowReport {
    match NetworkDomain::query(s, &NetworkQuery::Flows) {
        NetworkAnswer::Flows(f) => f,
        other => panic!("{other:?}"),
    }
}

fn reachable(s: &NetworkState, from: NodeId, network: Network) -> Vec<NodeId> {
    match NetworkDomain::query(
        s,
        &NetworkQuery::Reachable {
            node: from,
            network,
        },
    ) {
        NetworkAnswer::Reachable(set) => set.into_iter().collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn flow_never_exceeds_effective_capacity() {
    let s = seed_fixture();
    let f = flows(&s);
    for (id, flow) in &f.edge_flow {
        assert!(*flow <= s.edges()[id].effective_capacity(), "edge {id}");
    }
    // 1500 from capital to industry over road 400 + rail 1200 → 1500 delivered.
    assert_eq!(f.transport[&(1, 2)], 1500);
    // 600 from industry to the east port shares the 800 road and the sea lane.
    assert_eq!(f.transport[&(2, 4)], 600);
    // Power: plant 450 over lines 300 + 200 against demand 250 + 220.
    assert_eq!(f.power[&1], 250);
    assert_eq!(f.power[&2], 200);
    assert_eq!(f.water[&1], 200);
    assert!(
        f.bottlenecks.contains(&6),
        "power line to Industriestadt is saturated"
    );
}

#[test]
fn shared_capacity_is_used_once() {
    let mut s = NetworkState::new(Mode::Sandbox, (1950, 1)).unwrap();
    for name in ["A", "B", "C"] {
        apply(
            &mut s,
            &C::AddNode {
                node: node(NodeKind::Junction, name),
            },
        );
    }
    apply(
        &mut s,
        &C::Build {
            kind: EdgeKind::Road,
            from: 1,
            to: 2,
            capacity: 100,
        },
    );
    apply(
        &mut s,
        &C::Build {
            kind: EdgeKind::Road,
            from: 2,
            to: 3,
            capacity: 100,
        },
    );
    apply(
        &mut s,
        &C::SetDemand {
            from: 1,
            to: 3,
            amount: 80,
        },
    );
    apply(
        &mut s,
        &C::SetDemand {
            from: 2,
            to: 3,
            amount: 80,
        },
    );
    let f = flows(&s);
    assert_eq!(f.transport[&(1, 3)], 80);
    assert_eq!(f.transport[&(2, 3)], 20);
    assert_eq!(f.edge_flow[&2], 100);
    assert!(f.bottlenecks.contains(&2));
}

#[test]
fn interruption_changes_reachability_and_flow() {
    let mut s = seed_fixture();
    assert_eq!(reachable(&s, 1, Network::Transport), vec![1, 2, 3, 4]);
    // Cut the road to the west port: the ports become unreachable.
    let events = apply(
        &mut s,
        &C::SetOpen {
            edge: 3,
            open: false,
        },
    );
    assert!(events.contains(&NetworkEvent::OpenChanged {
        edge: 3,
        open: false
    }));
    assert_eq!(reachable(&s, 1, Network::Transport), vec![1, 2]);
    assert_eq!(flows(&s).transport[&(2, 4)], 0);
    // Cutting the rail leaves only the road for the capital link.
    apply(
        &mut s,
        &C::SetOpen {
            edge: 2,
            open: false,
        },
    );
    assert_eq!(flows(&s).transport[&(1, 2)], 400);
    apply(
        &mut s,
        &C::SetOpen {
            edge: 3,
            open: true,
        },
    );
    assert_eq!(reachable(&s, 1, Network::Transport), vec![1, 2, 3, 4]);
    // Power and water layers are separate.
    assert_eq!(reachable(&s, 5, Network::Power), vec![1, 2, 5]);
    assert_eq!(reachable(&s, 1, Network::Water), vec![1, 6]);
}

#[test]
fn modern_networks_need_technology_in_realism() {
    let mut s = NetworkState::new(Mode::Realism, (1800, 1)).unwrap();
    apply(
        &mut s,
        &C::AddNode {
            node: node(NodeKind::Settlement, "A"),
        },
    );
    apply(
        &mut s,
        &C::AddNode {
            node: node(NodeKind::Settlement, "B"),
        },
    );
    let rail = C::Build {
        kind: EdgeKind::Rail,
        from: 1,
        to: 2,
        capacity: 10,
    };
    assert_eq!(
        check(&s, &rail),
        Err(CommandError::Conflict(
            "technology not yet available".into()
        ))
    );
    assert!(
        check(
            &s,
            &C::AddNode {
                node: node(NodeKind::Airport, "X")
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::AddNode {
                node: node(NodeKind::PowerPlant, "P")
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::Build {
                kind: EdgeKind::Canal,
                from: 1,
                to: 2,
                capacity: 10
            }
        )
        .is_ok()
    );
    assert!(!s.edge_available(EdgeKind::PowerLine));

    let later = NetworkState::new(Mode::Realism, (1890, 1)).unwrap();
    assert!(later.edge_available(EdgeKind::Rail));
    assert!(later.edge_available(EdgeKind::PowerLine));
    assert!(!later.edge_available(EdgeKind::AirRoute));

    let sandbox = NetworkState::new(Mode::Sandbox, (1800, 1)).unwrap();
    assert!(EdgeKind::ALL.iter().all(|k| sandbox.edge_available(*k)));
}

#[test]
fn validation_rejects_bad_commands() {
    let mut s = seed_fixture();
    assert!(matches!(
        check(
            &s,
            &C::Build {
                kind: EdgeKind::SeaLane,
                from: 1,
                to: 3,
                capacity: 5
            }
        ),
        Err(CommandError::InvalidArgument(_))
    ));
    assert!(
        check(
            &s,
            &C::Build {
                kind: EdgeKind::Road,
                from: 1,
                to: 1,
                capacity: 5
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::Build {
                kind: EdgeKind::Road,
                from: 1,
                to: 99,
                capacity: 5
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::Build {
                kind: EdgeKind::Road,
                from: 1,
                to: 2,
                capacity: 0
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::Expand {
                edge: 1,
                capacity: MAX_CAPACITY
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::SetUtility {
                node: 1,
                network: Network::Power,
                supply: 5,
                demand: 0
            }
        )
        .is_err()
    );
    assert!(
        check(
            &s,
            &C::SetUtility {
                node: 5,
                network: Network::Transport,
                supply: 5,
                demand: 0
            }
        )
        .is_err()
    );
    assert_eq!(
        NetworkDomain::validate(&s, ActorId::new(2), &C::AdvanceMonth { period: (1936, 1) }),
        Err(CommandError::Unauthorized)
    );
    let mut bad = node(NodeKind::Settlement, "X");
    bad.polity = 0;
    assert!(check(&s, &C::AddNode { node: bad }).is_err());
    // A valid expansion charges the first node's polity.
    let before = s.spending()[&1];
    let events = apply(
        &mut s,
        &C::Expand {
            edge: 2,
            capacity: 300,
        },
    );
    assert!(events.contains(&NetworkEvent::Expanded {
        edge: 2,
        capacity: 1500,
        cost: 1800
    }));
    assert_eq!(s.spending()[&1], before + 1800);
}

fn close_month(sim: &mut Simulation<NetworkDomain>, sequence: u64) {
    let period = sim.state().period();
    let (y, m) = if period.1 == 12 {
        (period.0 + 1, 1)
    } else {
        (period.0, period.1 + 1)
    };
    // Advance to the first day of the next month, then close the old one.
    while sim.current_date() != SimDate::new(y, m, 1).unwrap() {
        sim.step();
    }
    sim.submit(CommandEnvelope {
        actor: ActorId::SYSTEM,
        sequence,
        execute_at: sim.next_tick(),
        command: C::AdvanceMonth { period },
    })
    .unwrap();
    sim.step();
}

#[test]
fn month_end_wears_unmaintained_edges_and_charges_maintenance() {
    let mut s = seed_fixture();
    apply(
        &mut s,
        &C::SetMaintenance {
            edge: 1,
            maintained: false,
        },
    );
    let spent = s.spending()[&1];
    let mut sim = Simulation::<NetworkDomain>::new(7, SimDate::new(1936, 1, 2).unwrap(), s);
    close_month(&mut sim, 1);
    let s = sim.state();
    assert_eq!(s.period(), (1936, 2));
    assert_eq!(s.edges()[&1].condition, FULL_CONDITION - DECAY_PER_MONTH);
    assert_eq!(s.edges()[&2].condition, FULL_CONDITION);
    let maintenance: Money = s
        .edges()
        .values()
        .filter(|e| e.maintained)
        .map(Edge::maintenance_cost)
        .sum();
    assert_eq!(s.spending()[&1], spent + maintenance);
    // Worn road: effective capacity 396 of 400.
    assert_eq!(s.edges()[&1].effective_capacity(), 396);
    for (id, flow) in &s.flows().edge_flow {
        assert!(*flow <= s.edges()[id].effective_capacity());
    }
}

#[test]
fn month_close_outside_month_start_is_skipped() {
    let s = seed_fixture();
    let mut sim = Simulation::<NetworkDomain>::new(7, SimDate::new(1936, 1, 2).unwrap(), s);
    sim.submit(CommandEnvelope {
        actor: ActorId::SYSTEM,
        sequence: 1,
        execute_at: sim.next_tick(),
        command: C::AdvanceMonth { period: (1936, 1) },
    })
    .unwrap();
    let report = sim.step();
    assert!(
        report
            .events
            .contains(&NetworkEvent::MonthSkipped { period: (1936, 1) })
    );
    assert_eq!(sim.state().period(), (1936, 1));
}

#[test]
fn state_round_trips_and_hash_is_deterministic() {
    let s = seed_fixture();
    let bytes = s.to_canonical_bytes();
    let mut dec = kod_core::Decoder::new(&bytes);
    let back = NetworkState::decode(&mut dec).unwrap();
    dec.finish().unwrap();
    assert_eq!(back, s);
    assert_eq!(seed_fixture().to_canonical_bytes(), bytes);

    let sim = Simulation::<NetworkDomain>::new(3, SimDate::new(1936, 1, 2).unwrap(), s.clone());
    let bytes = SaveFile::write(&sim);
    let restored = SaveFile::load::<NetworkDomain>(&bytes).unwrap();
    assert_eq!(restored.state(), &s);
    assert_eq!(restored.state_hash(), sim.state_hash());
}

#[test]
fn tampered_report_is_rejected() {
    let mut s = seed_fixture();
    apply(
        &mut s,
        &C::SetDemand {
            from: 1,
            to: 2,
            amount: 10,
        },
    );
    let mut bytes = s.to_canonical_bytes();
    // Flip the last byte (inside the derived report).
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let mut dec = kod_core::Decoder::new(&bytes);
    assert!(NetworkState::decode(&mut dec).is_err());
}

#[test]
fn commands_and_events_round_trip() {
    let commands = [
        C::AddNode {
            node: node(NodeKind::Port, "Hafen"),
        },
        C::Build {
            kind: EdgeKind::AirRoute,
            from: 1,
            to: 2,
            capacity: 9,
        },
        C::Expand {
            edge: 1,
            capacity: 3,
        },
        C::SetOpen {
            edge: 1,
            open: false,
        },
        C::SetMaintenance {
            edge: 1,
            maintained: true,
        },
        C::SetDemand {
            from: 1,
            to: 2,
            amount: 4,
        },
        C::SetUtility {
            node: 1,
            network: Network::Water,
            supply: 1,
            demand: 2,
        },
        C::AdvanceMonth { period: (1936, 12) },
    ];
    for c in commands {
        let bytes = c.to_canonical_bytes();
        let mut dec = kod_core::Decoder::new(&bytes);
        assert_eq!(C::decode(&mut dec).unwrap(), c);
    }
    let e = NetworkEvent::MonthClosed {
        period: (1936, 1),
        maintenance: 42,
    };
    let bytes = e.to_canonical_bytes();
    assert_eq!(
        NetworkEvent::decode(&mut kod_core::Decoder::new(&bytes)).unwrap(),
        e
    );
}

#[test]
fn transport_demands_are_served_in_key_order() {
    // Documented in GEOGRAPHY_EDITOR.md (#247): (from, to) key order, not
    // input order.
    let mut s = NetworkState::new(Mode::Sandbox, (1950, 1)).unwrap();
    for name in ["A", "B"] {
        apply(
            &mut s,
            &C::AddNode {
                node: node(NodeKind::Junction, name),
            },
        );
    }
    apply(
        &mut s,
        &C::Build {
            kind: EdgeKind::Road,
            from: 1,
            to: 2,
            capacity: 100,
        },
    );
    for (from, to) in [(2, 1), (1, 2)] {
        apply(
            &mut s,
            &C::SetDemand {
                from,
                to,
                amount: 80,
            },
        );
    }
    let f = flows(&s);
    assert_eq!(f.transport[&(1, 2)], 80);
    assert_eq!(f.transport[&(2, 1)], 20);
}
