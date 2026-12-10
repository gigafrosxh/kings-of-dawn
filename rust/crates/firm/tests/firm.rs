use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};
use kod_firm::fixture_goods::{COAL, GRAIN, STEEL, WOOD};
use kod_firm::*;

use FirmCommand as C;

fn ok(s: &mut FirmState, c: C) -> Vec<FirmEvent> {
    let ev = s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
    assert!(s.check().is_empty(), "{:?}", s.check());
    ev
}

fn err(s: &FirmState, c: C) -> CommandError {
    s.validate(&c).expect_err("must be rejected")
}

fn conflict(s: &FirmState, c: C) {
    assert!(matches!(err(s, c), CommandError::Conflict(_)));
}

fn invalid(s: &FirmState, c: C) {
    assert!(matches!(err(s, c), CommandError::InvalidArgument(_)));
}

fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(v: &T) {
    let mut enc = Encoder::new();
    enc.put(v);
    let bytes = enc.finish();
    let mut dec = Decoder::new(&bytes);
    let back: T = dec.get().expect("decode");
    dec.finish().expect("no trailing bytes");
    assert_eq!(&back, v);
}

/// Recipes, prices, a site with 1 000 workers and firm 1 (polity 1, 10 000 cash).
fn base() -> FirmState {
    base_at((1936, 1))
}

fn base_at(start: Period) -> FirmState {
    let mut s = FirmState::new();
    ok(&mut s, C::SetStart(start));
    for r in seed_recipes() {
        ok(&mut s, C::AddRecipe(r));
    }
    for (commodity, price) in [(GRAIN, 48), (COAL, 32), (STEEL, 216), (WOOD, 20)] {
        ok(
            &mut s,
            C::SetPrice {
                polity: 1,
                commodity,
                price,
            },
        );
    }
    ok(
        &mut s,
        C::SetSite {
            settlement: 1,
            labour: 5_000,
            jobs: 1_000,
        },
    );
    ok(
        &mut s,
        C::Found {
            id: 1,
            name: "Werk".into(),
            polity: 1,
            owners: vec![(Party::polity(1), 10_000)],
            wage: 4,
        },
    );
    s
}

fn build(s: &mut FirmState, firm: FirmId, recipe: RecipeId, machines: u32) -> FacilityId {
    ok(
        s,
        C::BuildFacility {
            firm,
            settlement: 1,
            recipe,
            machines,
        },
    );
    s.next_facility - 1
}

fn produced(ev: &[FirmEvent], id: FacilityId) -> (u64, Limit) {
    ev.iter()
        .find_map(|e| match e {
            FirmEvent::Produced(x, b, l) if *x == id => Some((*b, *l)),
            _ => None,
        })
        .expect("produced")
}

fn sum(s: &FirmState, firm: FirmId, kind: BookingKind) -> Money {
    s.ledger
        .iter()
        .filter(|b| b.firm == firm && b.kind == kind)
        .map(|b| b.amount)
        .sum()
}

#[test]
fn seed_fixture_is_consistent_and_roundtrips() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.period, (1936, 4));
    assert_eq!(s.firms.len(), 4);
    let kinds: Vec<FirmKind> = (1..=4).map(|f| s.view(f).unwrap().kind).collect();
    assert_eq!(
        kinds,
        [
            FirmKind::Mixed,
            FirmKind::Private,
            FirmKind::Cooperative,
            FirmKind::Private
        ]
    );
    for f in 1..=4 {
        assert!(s.view(f).unwrap().statement.revenue > 0, "firm {f} sells");
        assert_eq!(s.firms[&f].status, FirmStatus::Active);
    }
    roundtrip(&s);
    let mut again = seed_fixture();
    assert_eq!(again, s, "deterministic");
    again.execute(&C::AdvanceMonth).unwrap();
    assert_ne!(again, s);
}

#[test]
fn production_is_limited_by_capacity() {
    let mut s = base();
    let x = build(&mut s, 1, 1, 2); // coal mine: 20 batches, 1 000 jobs
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, x), (20, Limit::Capacity));
    let st = s.view(1).unwrap().statement;
    assert_eq!(st.revenue, 20 * 10 * 32);
    assert_eq!(st.wages, 1_000 * 4);
    assert_eq!(st.profit, 6_400 - 4_000);
    assert!(s.firms[&1].stock.is_empty(), "all output sold");
}

/// #200: the capacity of the last month stays when machines are added.
#[test]
fn month_capacity_survives_expanding() {
    let mut s = base();
    let x = build(&mut s, 1, 1, 2);
    assert_eq!(s.facilities[&x].capacity, 0, "no month yet");
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, x), (20, Limit::Capacity));
    ok(
        &mut s,
        C::Invest {
            facility: x,
            machines: 2,
        },
    );
    let v = s.view(1).unwrap();
    let f = v.facilities.iter().find(|f| f.facility.id == x).unwrap();
    assert_eq!(f.capacity, 40, "current capacity");
    assert_eq!(f.facility.capacity, 20, "capacity of the last month");
    assert_eq!(f.facility.batches, f.facility.capacity);
    roundtrip(&s);
}

/// #200: saves of schema 2 load with the current machine capacity.
#[test]
fn schema_2_migrates_facilities() {
    use kod_core::Domain;
    let mut s = base();
    let x = build(&mut s, 1, 1, 2);
    ok(&mut s, C::AdvanceMonth);
    // Built after the month: no month capacity yet.
    let y = build(&mut s, 1, 2, 1);
    let mut enc = Encoder::new();
    enc.put(&s.period);
    enc.put(&s.mode);
    enc.put(&s.recipes);
    enc.put(&s.firms);
    let v2: std::collections::BTreeMap<u32, _> = s
        .facilities
        .iter()
        .map(|(k, f)| {
            let tail = (f.workers, (f.built, (f.batches, f.limit)));
            (
                *k,
                (
                    f.id,
                    (
                        f.firm,
                        (f.settlement, (f.recipe, (f.machines, (f.hired, tail)))),
                    ),
                ),
            )
        })
        .collect();
    enc.put(&v2);
    enc.put(&s.loans);
    enc.put(&s.sites);
    enc.put(&s.prices);
    enc.put(&s.ledger);
    enc.put(&s.ownership_log);
    enc.put(&s.statements);
    enc.put(&s.next_facility);
    enc.put(&s.next_loan);
    enc.put(&s.mode_log);
    let back = FirmDomain::migrate(2, &enc.finish()).expect("migrate");
    assert_eq!(back, s);
    assert_eq!(back.facilities[&x].capacity, 20);
    assert_eq!(back.facilities[&y].capacity, 0);
    assert!(back.check().is_empty());
    // More batches than the month's capacity fail the check.
    let mut bad = back.clone();
    bad.facilities.get_mut(&x).unwrap().capacity = 10;
    assert!(bad.check().iter().any(|e| e.contains("month's capacity")));
}

#[test]
fn production_is_limited_by_labour() {
    let mut s = base();
    let x = build(&mut s, 1, 1, 4); // 2 000 jobs, the site offers 1 000
    assert_eq!(s.facilities[&x].hired, 2_000);
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, x), (20, Limit::Labour));
    assert_eq!(s.facilities[&x].workers, 1_000);
    // A second facility in the same settlement gets no workers.
    let y = build(&mut s, 1, 2, 1);
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, y), (0, Limit::Labour));
    // Less labour than jobs: labour binds.
    ok(
        &mut s,
        C::SetSite {
            settlement: 1,
            labour: 120,
            jobs: 1_000,
        },
    );
    ok(
        &mut s,
        C::Hire {
            facility: x,
            workers: 0,
        },
    );
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, y), (6, Limit::Labour));
}

#[test]
fn production_is_limited_by_inputs_and_funds() {
    let mut s = base();
    let x = build(&mut s, 1, 4, 1); // steelworks: 5 batches, 200 jobs, 5 000
    // Coal without price: only the stock (none) can be used.
    ok(
        &mut s,
        C::SetPrice {
            polity: 1,
            commodity: COAL,
            price: 0,
        },
    );
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, x), (0, Limit::Inputs));
    // With a price, cash limits the purchases: one batch costs 30×32 + 10×20.
    ok(
        &mut s,
        C::SetPrice {
            polity: 1,
            commodity: COAL,
            price: 32,
        },
    );
    let cash = s.firms[&1].cash;
    assert!((1_160..5 * 1_160).contains(&cash), "{cash}");
    let ev = ok(&mut s, C::AdvanceMonth);
    let (b, limit) = produced(&ev, x);
    assert_eq!((b, limit), (cash as u64 / 1_160, Limit::Funds));
    let st = s.view(1).unwrap().statement;
    assert_eq!(st.inputs, b as Money * 1_160);
    assert_eq!(st.revenue, b as Money * 10 * 216);
    assert_eq!(sum(&s, 1, BookingKind::Purchase), -st.inputs);
}

#[test]
fn cash_always_matches_the_ledger() {
    let mut s = seed_fixture();
    for _ in 0..24 {
        ok(&mut s, C::AdvanceMonth);
    }
    for (id, f) in &s.firms {
        let booked: Money = s
            .ledger
            .iter()
            .filter(|b| b.firm == *id && b.kind != BookingKind::WriteOff)
            .map(|b| b.amount)
            .sum();
        assert_eq!(f.cash, booked);
    }
    let FirmAnswer::Ledger(l) = s.answer(&FirmQuery::Ledger(2)) else {
        panic!()
    };
    assert!(
        l.iter()
            .any(|b| b.kind == BookingKind::Interest && b.party == Party::bank(1))
    );
}

#[test]
fn insolvency_books_every_unpaid_claim() {
    let mut s = base();
    let x = build(&mut s, 1, 1, 2);
    ok(
        &mut s,
        C::Borrow {
            firm: 1,
            creditor: Party::bank(7),
            amount: 20_000,
            rate_bp: 1_200,
        },
    );
    ok(
        &mut s,
        C::Borrow {
            firm: 1,
            creditor: Party::polity(1),
            amount: 10_000,
            rate_bp: 0,
        },
    );
    // Wages far above revenue: the firm cannot pay after some months.
    ok(&mut s, C::SetWage { firm: 1, wage: 60 });
    let mut lost = None;
    for _ in 0..12 {
        let ev = ok(&mut s, C::AdvanceMonth);
        if let Some(l) = ev.iter().find_map(|e| match e {
            FirmEvent::Insolvent(1, l) => Some(*l),
            _ => None,
        }) {
            lost = Some(l);
            break;
        }
    }
    let lost = lost.expect("insolvent");
    let f = &s.firms[&1];
    assert_eq!(f.status, FirmStatus::Insolvent);
    assert_eq!(f.cash, 0);
    assert!(f.owners.is_empty());
    assert!(s.loans.is_empty() && !s.facilities.contains_key(&x));
    // Every claim is either paid or written off, with a booking.
    let wo = sum(&s, 1, BookingKind::WriteOff);
    assert_eq!(wo, lost);
    assert!(wo > 0);
    let creditor = |p: Party| -> Money {
        s.ledger
            .iter()
            .filter(|b| b.firm == 1 && b.party == p)
            .filter(|b| matches!(b.kind, BookingKind::Settlement | BookingKind::WriteOff))
            .map(|b| b.amount.abs())
            .sum()
    };
    assert_eq!(creditor(Party::bank(7)), 20_000 + 200);
    assert_eq!(creditor(Party::polity(1)), 10_000);
    // Machines were sold at half their cost.
    assert!(s.ledger.iter().any(|b| b.firm == 1
        && b.kind == BookingKind::Liquidation
        && b.units == 2
        && b.amount == 2_000));
    // The owner's shares are extinguished with a log entry.
    let last = s.ownership_log.last().unwrap();
    assert_eq!(
        (last.firm, last.from, last.to, last.share_bp),
        (1, Party::polity(1), Party::MARKET, FULL_SHARE)
    );
    // An insolvent firm accepts nothing.
    conflict(&s, C::SetWage { firm: 1, wage: 1 });
    conflict(&s, C::Liquidate(1));
    roundtrip(&s);
}

#[test]
fn voluntary_liquidation_pays_owners_pro_rata() {
    let mut s = base();
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Teilhaber".into(),
            polity: 1,
            owners: vec![(Party::person(1), 2_000), (Party::person(2), 1_001)],
            wage: 1,
        },
    );
    assert_eq!(
        s.firms[&2].owners,
        vec![
            Ownership {
                owner: Party::person(1),
                share_bp: 6_664
            },
            Ownership {
                owner: Party::person(2),
                share_bp: 3_336
            },
        ]
    );
    let ev = ok(&mut s, C::Liquidate(2));
    assert!(ev.contains(&FirmEvent::Insolvent(2, 0)));
    let payouts: Vec<(Party, Money)> = s
        .ledger
        .iter()
        .filter(|b| b.firm == 2 && b.kind == BookingKind::Payout)
        .map(|b| (b.party, b.amount))
        .collect();
    assert_eq!(
        payouts,
        [(Party::person(1), -2_000), (Party::person(2), -1_001)]
    );
}

#[test]
fn ownership_changes_are_traceable() {
    let mut s = base();
    assert_eq!(s.view(1).unwrap().kind, FirmKind::State);
    ok(
        &mut s,
        C::TransferShares {
            firm: 1,
            from: Party::polity(1),
            to: Party::polity(2),
            share_bp: 4_000,
            price: 0,
        },
    );
    ok(
        &mut s,
        C::TransferShares {
            firm: 1,
            from: Party::polity(1),
            to: Party::WORKERS,
            share_bp: 1_000,
            price: 500,
        },
    );
    assert_eq!(s.view(1).unwrap().kind, FirmKind::Mixed);
    ok(
        &mut s,
        C::Privatise {
            firm: 1,
            buyer: Party::person(9),
            price: 9_001,
        },
    );
    let v = s.view(1).unwrap();
    assert_eq!(
        v.firm.owners,
        vec![
            Ownership {
                owner: Party::person(9),
                share_bp: 9_000
            },
            Ownership {
                owner: Party::WORKERS,
                share_bp: 1_000
            },
        ]
    );
    let sales: Vec<(Party, Party, u16, Money)> = v
        .ownership
        .iter()
        .skip(3)
        .map(|c| (c.from, c.to, c.share_bp, c.price))
        .collect();
    // 5 000 + 4 000 bp: the price is split 5 001 / 4 000 (largest remainder).
    assert_eq!(
        sales,
        [
            (Party::polity(1), Party::person(9), 5_000, 5_001),
            (Party::polity(2), Party::person(9), 4_000, 4_000),
        ]
    );
    assert_eq!(v.ownership[0].from, Party::MARKET, "founding is logged");
    conflict(
        &s,
        C::Privatise {
            firm: 1,
            buyer: Party::person(9),
            price: 1,
        },
    );
    conflict(
        &s,
        C::TransferShares {
            firm: 1,
            from: Party::WORKERS,
            to: Party::person(1),
            share_bp: 1_001,
            price: 0,
        },
    );
    invalid(
        &s,
        C::Privatise {
            firm: 1,
            buyer: Party::polity(3),
            price: 1,
        },
    );
    // Nationalisation takes persons and workers back: 9 000 / 1 000 bp.
    ok(
        &mut s,
        C::Nationalise {
            firm: 1,
            polity: 1,
            price: 1_000,
        },
    );
    let v = s.view(1).unwrap();
    assert_eq!(v.kind, FirmKind::State);
    let last: Vec<(Party, u16, Money)> = v
        .ownership
        .iter()
        .skip(5)
        .map(|c| (c.from, c.share_bp, c.price))
        .collect();
    assert_eq!(
        last,
        [(Party::person(9), 9_000, 900), (Party::WORKERS, 1_000, 100)]
    );
    conflict(
        &s,
        C::Nationalise {
            firm: 1,
            polity: 1,
            price: 0,
        },
    );
}

#[test]
fn epoch_rules_and_sandbox() {
    let mut s = base_at((1700, 1));
    let palette = s.palette(1);
    assert_eq!(palette[3].availability, Availability::Epoch);
    assert_eq!(palette[0].availability, Availability::Available);
    conflict(
        &s,
        C::BuildFacility {
            firm: 1,
            settlement: 1,
            recipe: 4,
            machines: 1,
        },
    );
    ok(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Test".into(),
        },
    );
    assert_eq!(s.palette(1)[3].availability, Availability::Available);
    build(&mut s, 1, 4, 2);
    assert_eq!(s.palette(1)[3].availability, Availability::Funds);
}

/// #197: a facility built in the sandbox before its epoch cannot be expanded
/// once realism is back.
#[test]
fn realism_blocks_expanding_an_early_facility() {
    let mut s = base_at((1700, 1));
    let sandbox = |m| C::SetMode {
        mode: m,
        reason: "Test".into(),
    };
    ok(&mut s, sandbox(Mode::Sandbox));
    let x = build(&mut s, 1, 4, 1);
    ok(
        &mut s,
        C::Borrow {
            firm: 1,
            creditor: Party::bank(1),
            amount: 100_000,
            rate_bp: 500,
        },
    );
    let invest = C::Invest {
        facility: x,
        machines: 1,
    };
    ok(&mut s, sandbox(Mode::Realism));
    conflict(&s, invest.clone());
    ok(&mut s, sandbox(Mode::Sandbox));
    ok(&mut s, invest);
}

#[test]
fn invest_rejects_a_site_transferred_to_another_polity() {
    let mut s = base();
    let facility = build(&mut s, 1, 1, 1);
    let transfer = |polity| C::SetSiteOf {
        settlement: 1,
        polity,
        labour: 100,
        jobs: 100,
    };
    ok(&mut s, transfer(2));
    let before = s.clone();
    let invest = C::Invest {
        facility,
        machines: 1,
    };
    assert_eq!(
        s.execute(&invest),
        Err(CommandError::Conflict(
            "settlement belongs to another polity".into()
        )),
    );
    assert_eq!(s, before);
    ok(&mut s, transfer(1));
    ok(&mut s, invest);
    assert_eq!(s.facilities[&facility].machines, 2);
}

#[test]
fn realism_stops_early_production_and_replays_across_the_epoch() {
    use kod_core::{SaveFile, SimDate, Simulation};

    let mut s = base_at((1759, 11));
    let set_mode = |mode| C::SetMode {
        mode,
        reason: "Test".into(),
    };
    ok(&mut s, set_mode(Mode::Sandbox));
    let facility = build(&mut s, 1, 4, 1);
    assert!(produced(&ok(&mut s, C::AdvanceMonth), facility).0 > 0);
    assert!(sum(&s, 1, BookingKind::Purchase) < 0);
    assert!(sum(&s, 1, BookingKind::Sale) > 0);
    ok(&mut s, set_mode(Mode::Realism));

    let sim = Simulation::<FirmDomain>::new(0, SimDate::new(1759, 12, 1).unwrap(), s.clone());
    let mut restored = SaveFile::load::<FirmDomain>(&SaveFile::write(&sim))
        .unwrap()
        .state()
        .clone();
    let before = s.ledger.len();
    let stock = s.firms[&1].stock.clone();
    let stopped = ok(&mut s, C::AdvanceMonth);
    assert_eq!(stopped, ok(&mut restored, C::AdvanceMonth));
    assert_eq!(s, restored);
    assert_eq!(s.facilities[&facility].batches, 0);
    assert_eq!(s.facilities[&facility].limit, Some(Limit::Epoch));
    assert_eq!(s.firms[&1].stock, stock);
    assert!(
        s.ledger[before..]
            .iter()
            .all(|b| { !matches!(b.kind, BookingKind::Purchase | BookingKind::Sale) })
    );

    assert_eq!(s.period, (1760, 1));
    let blocked = Simulation::<FirmDomain>::new(0, SimDate::new(1760, 1, 1).unwrap(), s.clone());
    let blocked_save = SaveFile::write(&blocked);
    let restored_blocked = SaveFile::load::<FirmDomain>(&blocked_save).unwrap();
    assert_eq!(restored_blocked.state(), &s);
    let file = SaveFile::parse(&blocked_save).unwrap();
    assert_eq!(file.schema_version, 4);
    // v0.16.1 and v0.16.2 already wrote the same Epoch tag under schema 3.
    let legacy_blocked = Simulation::<FirmDomain>::decode_state(&file.payload, 3).unwrap();
    assert_eq!(legacy_blocked.state(), &s);
    let resumed = ok(&mut s, C::AdvanceMonth);
    assert!(produced(&resumed, facility).0 > 0);
    assert_ne!(s.facilities[&facility].limit, Some(Limit::Epoch));
    assert_eq!(resumed, ok(&mut restored, C::AdvanceMonth));
    assert_eq!(s, restored);
}

/// #221: an epoch-locked facility leaves the local workforce available.
#[test]
fn realism_epoch_locked_facility_leaves_workers_and_pays_no_wages() {
    use kod_core::{ActorId, CommandEnvelope, CommandOutcome, Replay, SimDate, Simulation, Tick};

    let mut s = base_at((1759, 12));
    ok(
        &mut s,
        C::SetSite {
            settlement: 1,
            labour: 50,
            jobs: 50,
        },
    );
    ok(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Test".into(),
        },
    );
    let steelworks = build(&mut s, 1, 4, 1);
    ok(
        &mut s,
        C::SetMode {
            mode: Mode::Realism,
            reason: "Test".into(),
        },
    );
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Kohlezeche".into(),
            polity: 1,
            owners: vec![(Party::polity(1), 10_000)],
            wage: 3,
        },
    );
    let mine = build(&mut s, 2, 1, 1);

    let sim = Simulation::<FirmDomain>::new(0, SimDate::new(1759, 12, 1).unwrap(), s);
    let mut replay = Replay::new(sim, 1);
    let actor = ActorId::new(1);
    replay
        .submit(CommandEnvelope {
            actor,
            sequence: 1,
            execute_at: Tick(0),
            command: C::AdvanceMonth,
        })
        .unwrap();
    let report = replay.step();
    assert_eq!(report.commands, [(actor, 1, CommandOutcome::Applied)]);
    let (sim, log) = replay.finish();
    let s = sim.state();
    assert_eq!(s.facilities[&steelworks].workers, 0);
    assert_eq!(s.facilities[&steelworks].batches, 0);
    assert_eq!(s.facilities[&steelworks].limit, Some(Limit::Epoch));
    assert_eq!(s.facilities[&mine].workers, 50);
    assert_eq!(produced(&report.events, mine), (1, Limit::Labour));
    assert_eq!(s.view(1).unwrap().statement.wages, 0);
    assert_eq!(s.view(2).unwrap().statement.wages, 150);
    let wages: Vec<_> = s
        .ledger
        .iter()
        .filter(|b| b.kind == BookingKind::Wages)
        .map(|b| (b.firm, b.units, b.amount))
        .collect();
    assert_eq!(wages, [(2, 50, -150)]);
    assert!(s.check().is_empty(), "{:?}", s.check());

    let replayed = log.verify::<FirmDomain>().unwrap();
    assert_eq!(replayed.state(), s);
    assert_eq!(replayed.state_hash(), sim.state_hash());
}

#[test]
fn epoch_locked_recipes_do_not_reserve_output_for_inputs_in_realism() {
    use kod_core::{ActorId, CommandEnvelope, CommandOutcome, Replay, SimDate, Simulation, Tick};

    let mut sandbox = base_at((1759, 12));
    ok(
        &mut sandbox,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Test".into(),
        },
    );
    build(&mut sandbox, 1, 1, 1);
    let steelworks = build(&mut sandbox, 1, 4, 1);
    ok(
        &mut sandbox,
        C::Hire {
            facility: steelworks,
            workers: 0,
        },
    );
    let mut realism = sandbox.clone();
    ok(
        &mut realism,
        C::SetMode {
            mode: Mode::Realism,
            reason: "Test".into(),
        },
    );

    let sim = Simulation::<FirmDomain>::new(0, SimDate::new(1759, 12, 1).unwrap(), realism);
    let mut replay = Replay::new(sim, 1);
    let actor = ActorId::new(1);
    replay
        .submit(CommandEnvelope {
            actor,
            sequence: 1,
            execute_at: Tick(0),
            command: C::AdvanceMonth,
        })
        .unwrap();
    assert_eq!(
        replay.step().commands,
        [(actor, 1, CommandOutcome::Applied)]
    );
    let (sim, log) = replay.finish();
    let realism = sim.state();
    assert_eq!(
        log.verify::<FirmDomain>().unwrap().state_hash(),
        sim.state_hash()
    );
    assert_eq!(realism.facilities[&steelworks].limit, Some(Limit::Epoch));
    assert!(!realism.firms[&1].stock.contains_key(&COAL));
    assert_eq!(realism.view(1).unwrap().statement.revenue, 3_200);
    assert!(realism.ledger.iter().any(|entry| {
        entry.kind == BookingKind::Sale && entry.commodity == COAL && entry.units == 100
    }));

    ok(&mut sandbox, C::AdvanceMonth);
    assert_eq!(sandbox.firms[&1].stock[&COAL], 100);
    assert_eq!(sandbox.view(1).unwrap().statement.revenue, 0);
}

#[test]
fn construction_rejects_missing_settlement_but_allows_empty_sites() {
    let mut s = base();
    let facility = build(&mut s, 1, 1, 1);
    let invest = C::Invest {
        facility,
        machines: 1,
    };
    ok(
        &mut s,
        C::SetSite {
            settlement: 1,
            labour: 0,
            jobs: 0,
        },
    );
    ok(&mut s, invest.clone());

    let site_of = |polity, labour| C::SetSiteOf {
        settlement: 1,
        polity,
        labour,
        jobs: 0,
    };
    invalid(&s, site_of(0, 0));
    invalid(&s, site_of(MISSING_SETTLEMENT_POLITY, 1));
    invalid(
        &s,
        C::Found {
            id: 2,
            name: "Werk".into(),
            polity: MISSING_SETTLEMENT_POLITY,
            owners: vec![(Party::polity(1), 10_000)],
            wage: 4,
        },
    );
    ok(&mut s, site_of(1, 0));
    ok(&mut s, invest.clone());
    ok(&mut s, site_of(MISSING_SETTLEMENT_POLITY, 0));
    assert!(!s.sites[&1].open_to(MISSING_SETTLEMENT_POLITY));
    roundtrip(&s);

    let before = s.clone();
    for command in [
        C::BuildFacility {
            firm: 1,
            settlement: 1,
            recipe: 1,
            machines: 1,
        },
        invest,
    ] {
        assert_eq!(
            s.execute(&command),
            Err(CommandError::Conflict("settlement no longer exists".into()))
        );
        assert_eq!(s, before);
    }
}

/// #198: closing is refused when the sale cannot be booked in full.
#[test]
fn closing_needs_room_for_the_sale() {
    let mut s = base();
    let x = build(&mut s, 1, 1, 2);
    let cash = s.firms[&1].cash;
    s.firms.get_mut(&1).unwrap().cash = MAX_MONEY - 1;
    conflict(&s, C::CloseFacility(x));
    s.firms.get_mut(&1).unwrap().cash = cash;
    ok(&mut s, C::CloseFacility(x));
    assert!(sum(&s, 1, BookingKind::Liquidation) > 0);
}

#[test]
fn loans_interest_and_repayment() {
    let mut s = base();
    ok(
        &mut s,
        C::Borrow {
            firm: 1,
            creditor: Party::bank(1),
            amount: 12_000,
            rate_bp: 1_000,
        },
    );
    assert_eq!(s.balance(1).debt, 12_000);
    assert_eq!(s.balance(1).cash, 22_000);
    ok(&mut s, C::AdvanceMonth);
    assert_eq!(s.view(1).unwrap().statement.interest, 100);
    ok(
        &mut s,
        C::Repay {
            loan: 1,
            amount: 2_000,
        },
    );
    assert_eq!(s.loans[&1].principal, 10_000);
    ok(
        &mut s,
        C::Repay {
            loan: 1,
            amount: 10_000,
        },
    );
    assert!(s.loans.is_empty());
    assert!(matches!(
        err(&s, C::Repay { loan: 1, amount: 1 }),
        CommandError::UnknownTarget(_)
    ));
}

#[test]
fn facilities_invest_hire_close() {
    let mut s = base();
    let x = build(&mut s, 1, 2, 1); // sawmill: 200 jobs, 500 per machine
    assert_eq!(s.balance(1).machines, 500);
    ok(
        &mut s,
        C::Invest {
            facility: x,
            machines: 2,
        },
    );
    assert_eq!(s.facilities[&x].hired, 600);
    invalid(
        &s,
        C::Hire {
            facility: x,
            workers: 601,
        },
    );
    ok(
        &mut s,
        C::Hire {
            facility: x,
            workers: 100,
        },
    );
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, x), (5, Limit::Labour));
    let cash = s.firms[&1].cash;
    let ev = ok(&mut s, C::CloseFacility(x));
    assert!(ev.contains(&FirmEvent::Closed(x)));
    assert_eq!(s.firms[&1].cash, cash + 750);
    assert_eq!(s.balance(1).machines, 0);
}

#[test]
fn validation_rejects_bad_input() {
    let s = base();
    let mut r = seed_recipes()[3].clone();
    r.id = 9;
    r.outputs.push((COAL, 1));
    invalid(&s, C::AddRecipe(r));
    invalid(
        &s,
        C::Found {
            id: 2,
            name: "X".into(),
            polity: 1,
            owners: vec![(Party::person(1), 1), (Party::person(1), 2)],
            wage: 0,
        },
    );
    invalid(
        &s,
        C::Found {
            id: 2,
            name: "X".into(),
            polity: 1,
            owners: vec![(Party::bank(1), 1)],
            wage: 0,
        },
    );
    invalid(
        &s,
        C::Borrow {
            firm: 1,
            creditor: Party::WORKERS,
            amount: 1,
            rate_bp: 0,
        },
    );
    conflict(
        &s,
        C::BuildFacility {
            firm: 1,
            settlement: 1,
            recipe: 4,
            machines: 3,
        },
    );
    conflict(&s, C::SetStart((1800, 1)));
    assert!(matches!(
        err(&s, C::Liquidate(5)),
        CommandError::UnknownTarget(_)
    ));
}

#[test]
fn commands_and_events_roundtrip() {
    let cmds = vec![
        C::AddRecipe(seed_recipes()[3].clone()),
        C::Found {
            id: 1,
            name: "A".into(),
            polity: 2,
            owners: vec![(Party::WORKERS, 5)],
            wage: 3,
        },
        C::SetSite {
            settlement: 1,
            labour: 2,
            jobs: 3,
        },
        C::SetPrice {
            polity: 1,
            commodity: 1,
            price: 2,
        },
        C::BuildFacility {
            firm: 1,
            settlement: 2,
            recipe: 3,
            machines: 4,
        },
        C::Invest {
            facility: 1,
            machines: 2,
        },
        C::CloseFacility(3),
        C::Hire {
            facility: 1,
            workers: 9,
        },
        C::SetWage { firm: 1, wage: 2 },
        C::Borrow {
            firm: 1,
            creditor: Party::bank(2),
            amount: 3,
            rate_bp: 4,
        },
        C::Repay { loan: 1, amount: 2 },
        C::TransferShares {
            firm: 1,
            from: Party::person(1),
            to: Party::polity(2),
            share_bp: 3,
            price: 4,
        },
        C::Privatise {
            firm: 1,
            buyer: Party::person(2),
            price: 3,
        },
        C::Liquidate(4),
        C::Nationalise {
            firm: 1,
            polity: 2,
            price: 3,
        },
        C::AdvanceMonth,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "x".into(),
        },
        C::SetStart((1900, 2)),
    ];
    for c in &cmds {
        roundtrip(c);
    }
    use FirmEvent as E;
    for e in [
        E::Recipe(1),
        E::Firm(2),
        E::Facility(3),
        E::Closed(4),
        E::Loan(5),
        E::Owners(6),
        E::Site(7),
        E::Price(8),
        E::Produced(1, 2, Limit::Funds),
        E::Insolvent(1, 9),
        E::Month((1, 2)),
        E::Mode(Mode::Realism),
    ] {
        roundtrip(&e);
    }
}

#[test]
fn insolvency_during_the_month_keeps_other_firms_running() {
    let mut s = base();
    build(&mut s, 1, 2, 1);
    ok(
        &mut s,
        C::SetWage {
            firm: 1,
            wage: 1_000,
        },
    );
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Zweite".into(),
            polity: 1,
            owners: vec![(Party::person(1), 5_000)],
            wage: 1,
        },
    );
    ok(
        &mut s,
        C::SetSite {
            settlement: 2,
            labour: 1_000,
            jobs: 1_000,
        },
    );
    ok(
        &mut s,
        C::BuildFacility {
            firm: 2,
            settlement: 2,
            recipe: 2,
            machines: 1,
        },
    );
    let ev = ok(&mut s, C::AdvanceMonth);
    assert!(ev.iter().any(|e| matches!(e, FirmEvent::Insolvent(1, _))));
    assert_eq!(produced(&ev, 2), (10, Limit::Capacity));
}

#[test]
fn unpaid_interest_is_shared_pro_rata() {
    let mut s = base();
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Schuldner".into(),
            polity: 1,
            owners: vec![(Party::person(1), 30)],
            wage: 0,
        },
    );
    for creditor in [Party::bank(1), Party::bank(2)] {
        ok(
            &mut s,
            C::Borrow {
                firm: 2,
                creditor,
                amount: 1_200,
                rate_bp: 5_000,
            },
        );
    }
    // 2 430 cash, 2 400 on machines: 30 left, interest 2 × 50 is due.
    for (recipe, machines) in [(2, 3), (3, 3)] {
        ok(
            &mut s,
            C::BuildFacility {
                firm: 2,
                settlement: 1,
                recipe,
                machines,
            },
        );
        let x = s.next_facility - 1;
        ok(
            &mut s,
            C::Hire {
                facility: x,
                workers: 0,
            },
        );
    }
    assert_eq!(s.firms[&2].cash, 30);
    let ev = ok(&mut s, C::AdvanceMonth);
    assert!(ev.iter().any(|e| matches!(e, FirmEvent::Insolvent(2, _))));
    assert_eq!(
        sum(&s, 2, BookingKind::Interest),
        0,
        "no creditor preferred"
    );
    // Estate 30 + 750 + 450 = 1 230 for two claims of 1 250 each.
    let paid = |p: Party| -> Money {
        s.ledger
            .iter()
            .filter(|b| b.party == p && b.kind == BookingKind::Settlement)
            .map(|b| -b.amount)
            .sum()
    };
    assert_eq!((paid(Party::bank(1)), paid(Party::bank(2))), (615, 615));
    assert_eq!(sum(&s, 2, BookingKind::WriteOff), 2 * 635);
}

#[test]
fn founders_need_a_share_and_stock_stays_saleable() {
    let s = base();
    invalid(
        &s,
        C::Found {
            id: 2,
            name: "Klein".into(),
            polity: 1,
            owners: vec![(Party::person(1), 1), (Party::person(2), 1_000_000)],
            wage: 0,
        },
    );
    // Coal without price stays in stock; after closing the mine and setting
    // a price it is sold.
    let mut s = base();
    ok(
        &mut s,
        C::SetPrice {
            polity: 1,
            commodity: COAL,
            price: 0,
        },
    );
    let x = build(&mut s, 1, 1, 1);
    ok(&mut s, C::AdvanceMonth);
    assert_eq!(s.firms[&1].stock.get(&COAL), Some(&100));
    ok(&mut s, C::CloseFacility(x));
    ok(
        &mut s,
        C::SetPrice {
            polity: 1,
            commodity: COAL,
            price: 32,
        },
    );
    ok(&mut s, C::AdvanceMonth);
    assert!(s.firms[&1].stock.is_empty());
    assert_eq!(s.view(1).unwrap().statement.revenue, 3_200);
}

/// #193: the share split is checked in the order in which it is applied, so a
/// founder never pays capital for zero shares, whatever the input order.
#[test]
fn founder_without_a_share_is_rejected_in_any_order() {
    let s = base();
    for owners in [
        vec![(Party::person(2), 1), (Party::person(1), 19_999)],
        vec![(Party::person(1), 19_999), (Party::person(2), 1)],
    ] {
        invalid(
            &s,
            C::Found {
                id: 2,
                name: "Rundung".into(),
                polity: 1,
                owners,
                wage: 2,
            },
        );
    }
    // A share that rounds to at least one basis point is accepted in any order.
    let mut s = base();
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Zwei".into(),
            polity: 1,
            owners: vec![(Party::person(2), 2), (Party::person(1), 19_998)],
            wage: 2,
        },
    );
    assert!(s.firms[&2].owners.iter().all(|o| o.share_bp >= 1));
}

/// #194: a settlement taken over by another polity offers its workers only to
/// that polity's firms, whatever the order in which polities synchronise.
#[test]
fn a_settlement_of_another_polity_offers_no_workers() {
    let mut s = base();
    let x = build(&mut s, 1, 1, 1);
    ok(
        &mut s,
        C::Found {
            id: 2,
            name: "Nachbar".into(),
            polity: 2,
            owners: vec![(Party::polity(2), 10_000)],
            wage: 4,
        },
    );
    // The settlement now belongs to polity 2.
    ok(
        &mut s,
        C::SetSiteOf {
            settlement: 1,
            polity: 2,
            labour: 5_000,
            jobs: 1_000,
        },
    );
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, x), (0, Limit::Labour));
    assert_eq!(s.facilities[&x].workers, 0);
    // Polity 1 cannot build there any more, polity 2 can and gets the workers.
    conflict(
        &s,
        C::BuildFacility {
            firm: 1,
            settlement: 1,
            recipe: 2,
            machines: 1,
        },
    );
    let y = build(&mut s, 2, 2, 1);
    let ev = ok(&mut s, C::AdvanceMonth);
    assert_eq!(produced(&ev, y), (10, Limit::Capacity));
    assert_eq!(produced(&ev, x).0, 0);
    // The legacy command keeps the owner.
    ok(
        &mut s,
        C::SetSite {
            settlement: 1,
            labour: 4_000,
            jobs: 1_000,
        },
    );
    assert_eq!(s.sites[&1].polity, 2);
    roundtrip(&C::SetSiteOf {
        settlement: 1,
        polity: 2,
        labour: 3,
        jobs: 4,
    });
}

/// #194: saves of schema 1 load with unassigned sites (open to every polity).
#[test]
fn schema_1_migrates_sites_without_owner() {
    use kod_core::Domain;
    let s = base();
    let mut enc = Encoder::new();
    enc.put(&s.period);
    enc.put(&s.mode);
    enc.put(&s.recipes);
    enc.put(&s.firms);
    enc.put(&s.facilities);
    enc.put(&s.loans);
    let v1: std::collections::BTreeMap<u32, (u64, u64)> = s
        .sites
        .iter()
        .map(|(k, x)| (*k, (x.labour, x.jobs)))
        .collect();
    enc.put(&v1);
    enc.put(&s.prices);
    enc.put(&s.ledger);
    enc.put(&s.ownership_log);
    enc.put(&s.statements);
    enc.put(&s.next_facility);
    enc.put(&s.next_loan);
    enc.put(&s.mode_log);
    let back = FirmDomain::migrate(1, &enc.finish()).expect("migrate");
    assert_eq!(back, s);
    assert_eq!(back.sites[&1].polity, 0);
    assert!(back.sites[&1].open_to(7));
    assert!(FirmDomain::migrate(4, &[]).is_err());
}

/// #195: loading rejects loans outside the bounds of Borrow.
#[test]
fn check_rejects_loans_out_of_range() {
    let mut s = base();
    ok(
        &mut s,
        C::Borrow {
            firm: 1,
            creditor: Party::bank(1),
            amount: 1_000,
            rate_bp: 500,
        },
    );
    assert!(s.check().is_empty());
    for (principal, rate_bp) in [
        (Money::MAX, 500),
        (MAX_MONEY + 1, 500),
        (1_000, MAX_RATE_BP + 1),
    ] {
        let mut bad = s.clone();
        let loan = bad.loans.values_mut().next().expect("loan");
        loan.principal = principal;
        loan.rate_bp = rate_bp;
        assert!(!bad.check().is_empty(), "{principal} {rate_bp}");
    }
    // More loans per firm than Borrow allows.
    let mut many = s.clone();
    let first = many.loans.values().next().cloned().expect("loan");
    for id in 2..=(MAX_LOANS as u32 + 1) {
        many.loans.insert(
            id,
            Loan {
                id,
                ..first.clone()
            },
        );
    }
    many.next_loan = MAX_LOANS as u32 + 2;
    assert!(
        many.check().iter().any(|e| e.contains("more than")),
        "{:?}",
        many.check()
    );

    // #206: loans are counted once per firm; 50 000 loans check quickly
    // (counting per loan took 2.5 · 10⁹ steps).
    const N: u32 = 50_000;
    for id in 2..=N {
        many.loans.insert(
            id,
            Loan {
                id,
                ..first.clone()
            },
        );
    }
    many.next_loan = N + 1;
    let start = std::time::Instant::now();
    let errors = many.check();
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(
        errors.iter().filter(|e| e.contains("more than")).count(),
        N as usize
    );
}
