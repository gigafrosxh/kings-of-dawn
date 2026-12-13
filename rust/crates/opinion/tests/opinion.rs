//! F-24 acceptance: protests arise from modelled causes, changes are
//! explainable, no group reacts identically, escalation and de-escalation are
//! possible.

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_opinion::*;

fn run(s: &mut OpinionState, c: OpinionCommand) -> Vec<OpinionEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn rejected(s: &OpinionState, c: OpinionCommand) -> u32 {
    s.validate(&c).expect_err("command must be rejected").code()
}

const R: RegionId = RegionId(1);

/// One region of 1 000 000 people and the given groups (kind, size, organisation).
fn state(conditions: [u16; 6], groups: &[(&str, GroupKind, u16, u16)]) -> OpinionState {
    let mut s = OpinionState::new(1936);
    run(
        &mut s,
        OpinionCommand::AddRegion {
            name: "Land".into(),
            people: 1_000_000,
        },
    );
    s.conditions = conditions.to_vec();
    for (name, kind, size, organisation) in groups {
        run(
            &mut s,
            OpinionCommand::AddGroup {
                name: (*name).into(),
                kind: *kind,
                size: *size,
                organisation: *organisation,
            },
        );
    }
    s
}

fn advance(s: &mut OpinionState, years: u64, seed: u64) {
    for y in 0..years {
        run(s, OpinionCommand::AdvanceYear { seed: seed + y });
    }
}

fn sandbox(s: &mut OpinionState) {
    run(
        s,
        OpinionCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
}

#[test]
fn protests_arise_only_from_modelled_causes() {
    // Good conditions: nobody protests in 60 years (events off in sandbox).
    let mut good = state(
        [850, 850, 850, 850, 850, 850],
        &[("Arbeiter", GroupKind::Workers, 500, 600)],
    );
    sandbox(&mut good);
    advance(&mut good, 60, 1);
    assert!(good.protests.is_empty(), "content groups do not protest");
    assert!(good.demands.is_empty(), "content groups do not demand");

    // Bad living conditions for an organised group: protests follow, each
    // with its cause recorded.
    let mut bad = state(
        [150, 150, 150, 500, 500, 500],
        &[("Arbeiter", GroupKind::Workers, 500, 600)],
    );
    sandbox(&mut bad);
    advance(&mut bad, 10, 1);
    assert!(
        !bad.protests.is_empty(),
        "discontent and organisation lead to protest"
    );
    for p in bad.protests.values() {
        assert!(!p.manual);
        assert!(p.cause_pressure >= PROTEST_FROM);
        assert!(p.cause_satisfaction < 500);
        assert_eq!(p.kind, ProtestKind::Strike, "organised workers strike");
        assert!(matches!(
            p.issue,
            Issue::Wages | Issue::Prices | Issue::Work
        ));
        assert!(
            bad.notes
                .iter()
                .any(|n| n.kind == NoteKind::ProtestStarted && n.subject == p.id.0)
        );
    }
    // Same discontent without organisation or radicalism: no pressure, no protest.
    let mut quiet = state(
        [150, 150, 150, 500, 500, 500],
        &[("Arbeiter", GroupKind::Workers, 500, 0)],
    );
    sandbox(&mut quiet);
    quiet.groups.get_mut(&GroupId(1)).unwrap().radicalism = 0;
    assert_eq!(OpinionState::group_pressure(&quiet.groups[&GroupId(1)]), 0);
}

#[test]
fn changes_are_explainable() {
    let mut s = state(
        [400, 500, 500, 500, 500, 500],
        &[
            ("Arbeiter", GroupKind::Workers, 400, 200),
            ("Unternehmer", GroupKind::Entrepreneurs, 50, 400),
        ],
    );
    sandbox(&mut s);
    advance(&mut s, 3, 11);
    for g in s.groups.values() {
        let e = g.explain;
        assert_eq!(e.year, s.year);
        assert_eq!(e.target, s.target(g.kind));
        assert_eq!(e.media, s.media_effect());
        assert!(i32::from(e.swing).abs() <= i32::from(g.volatility));
        let expected = (i32::from(e.before)
            + (i32::from(e.target) + i32::from(e.media) - i32::from(e.before)) / 2
            + i32::from(e.swing))
        .clamp(0, 1000);
        assert_eq!(i32::from(e.after), expected);
        assert_eq!(e.after, g.satisfaction);
    }
    // Every event, demand and protest change is in the chronicle with its
    // issue and group.
    run(
        &mut s,
        OpinionCommand::TriggerEvent {
            kind: EventKind::PriceRise,
        },
    );
    let last = s.notes.last().unwrap();
    assert_eq!(last.kind, NoteKind::Event);
    assert_eq!(last.subject, u32::from(EventKind::PriceRise.tag()));
    run(
        &mut s,
        OpinionCommand::SetCondition {
            issue: Issue::Order,
            value: 900,
            reason: "Test".into(),
        },
    );
    let last = s.notes.last().unwrap();
    assert_eq!(
        (last.kind, last.issue, last.delta, last.reason.as_str()),
        (NoteKind::Condition, Issue::Order.tag(), 400, "Test")
    );
    // The opinion vector shows the group's view: entrepreneurs see wages the
    // other way round.
    let OpinionAnswer::Opinion(w) = s.answer(&OpinionQuery::Opinion { group: GroupId(1) }) else {
        panic!()
    };
    let OpinionAnswer::Opinion(e) = s.answer(&OpinionQuery::Opinion { group: GroupId(2) }) else {
        panic!()
    };
    assert_eq!(w[0], s.condition(Issue::Wages));
    assert_eq!(e[0], 1000 - s.condition(Issue::Wages));
}

#[test]
fn no_group_reacts_identically() {
    // Two groups of the same kind under the same conditions drift apart.
    let mut s = state(
        [500; 6],
        &[
            ("Nord", GroupKind::Workers, 300, 200),
            ("Süd", GroupKind::Workers, 300, 200),
        ],
    );
    sandbox(&mut s);
    let mut differ = 0;
    for y in 0..20 {
        run(&mut s, OpinionCommand::AdvanceYear { seed: 500 + y });
        if s.groups[&GroupId(1)].satisfaction != s.groups[&GroupId(2)].satisfaction {
            differ += 1;
        }
    }
    assert!(
        differ >= 15,
        "same kind, same conditions, different reactions: {differ}"
    );
    // The same group under the same event reacts differently in another year.
    let swings: std::collections::BTreeSet<i16> = (0..10)
        .map(|y| {
            let mut t = s.clone();
            run(&mut t, OpinionCommand::AdvanceYear { seed: 9000 + y });
            t.groups[&GroupId(1)].explain.swing
        })
        .collect();
    assert!(swings.len() >= 5);
    // Kinds weigh issues differently: a wage rise pleases workers and
    // displeases entrepreneurs.
    let before = (
        s.target(GroupKind::Workers),
        s.target(GroupKind::Entrepreneurs),
    );
    run(
        &mut s,
        OpinionCommand::TriggerEvent {
            kind: EventKind::WageRise,
        },
    );
    assert!(s.target(GroupKind::Workers) > before.0);
    assert!(s.target(GroupKind::Entrepreneurs) < before.1);
}

#[test]
fn escalation_and_de_escalation() {
    let mut s = state(
        [150, 150, 150, 300, 500, 500],
        &[("Arbeiter", GroupKind::Workers, 500, 500)],
    );
    sandbox(&mut s);
    run(
        &mut s,
        OpinionCommand::StartProtest {
            group: GroupId(1),
            region: R,
            kind: ProtestKind::Strike,
        },
    );
    let p = ProtestId(1);
    assert_eq!(s.protests[&p].level, 1);
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::StartProtest {
                group: GroupId(1),
                region: R,
                kind: ProtestKind::Strike
            }
        ),
        4
    );
    // Discontent and radicalism escalate the strike.
    s.groups.get_mut(&GroupId(1)).unwrap().radicalism = 800;
    let mut peak = 1;
    for y in 0..15 {
        run(&mut s, OpinionCommand::AdvanceYear { seed: 40 + y });
        if !s.protests[&p].active() {
            break;
        }
        peak = peak.max(s.protests[&p].level);
    }
    assert!(peak >= 3, "strike escalated to {peak}");
    assert!(s.protests[&p].active(), "still on strike after escalation");
    assert!(s.strike_days > 0 || !s.protests[&p].active());
    assert!(s.notes.iter().any(|n| n.kind == NoteKind::Escalated));
    // Revolution starts a political crisis.
    {
        s.protests.get_mut(&p).unwrap().level = MAX_LEVEL;
        run(
            &mut s,
            OpinionCommand::SetCondition {
                issue: Issue::Order,
                value: 300,
                reason: "Aufstand".into(),
            },
        );
        assert!(s.crisis);
        assert!(s.notes.iter().any(|n| n.kind == NoteKind::CrisisStarted));
    }
    // Repression lowers the level at once but radicalises and costs legitimacy.
    {
        let (level, rad, legit) = (
            s.protests[&p].level,
            s.groups[&GroupId(1)].radicalism,
            s.legitimacy,
        );
        run(&mut s, OpinionCommand::Repress { protest: p });
        assert_eq!(s.protests[&p].level, level - 1);
        assert!(s.groups[&GroupId(1)].radicalism > rad || rad >= 1000);
        assert!(s.legitimacy < legit);
        assert_eq!(rejected(&s, OpinionCommand::Repress { protest: p }), 4);
    }
    // Concessions and dialogue calm the group; the protest ends.
    for issue in [Issue::Wages, Issue::Prices, Issue::Work] {
        run(
            &mut s,
            OpinionCommand::SetCondition {
                issue,
                value: 800,
                reason: "Zugeständnis".into(),
            },
        );
    }
    let mut years = 0;
    while s.protests[&p].active() && years < 30 {
        if !s.protests[&p].dialogue {
            run(&mut s, OpinionCommand::OpenDialogue { protest: p });
        }
        run(&mut s, OpinionCommand::AdvanceYear { seed: 900 + years });
        years += 1;
    }
    assert!(
        !s.protests[&p].active(),
        "dialogue and concessions end the strike"
    );
    assert!(
        s.notes
            .iter()
            .any(|n| n.kind == NoteKind::Calmed || n.kind == NoteKind::ProtestEnded)
    );
    assert_eq!(rejected(&s, OpinionCommand::OpenDialogue { protest: p }), 4);
    advance(&mut s, 10, 3000);
    assert!(!s.crisis, "crisis ends once calm and legitimacy return");
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn demands_are_raised_granted_and_rejected() {
    let mut s = state(
        [200, 500, 500, 500, 500, 500],
        &[
            ("Arbeiter", GroupKind::Workers, 400, 100),
            ("Unternehmer", GroupKind::Entrepreneurs, 50, 100),
        ],
    );
    sandbox(&mut s);
    advance(&mut s, 1, 5);
    let demand = s
        .demands
        .values()
        .find(|d| d.group == GroupId(1))
        .expect("workers demand wages")
        .clone();
    assert_eq!(demand.issue, Issue::Wages);
    assert_eq!(demand.state, DemandState::Open);
    let (wages, boss) = (
        s.condition(Issue::Wages),
        s.target(GroupKind::Entrepreneurs),
    );
    let sat = s.groups[&GroupId(1)].satisfaction;
    run(&mut s, OpinionCommand::GrantDemand { demand: demand.id });
    assert_eq!(s.condition(Issue::Wages), wages + CONCESSION as u16);
    assert!(s.groups[&GroupId(1)].satisfaction > sat);
    assert!(
        s.target(GroupKind::Entrepreneurs) < boss,
        "concession costs the other side"
    );
    assert_eq!(
        rejected(&s, OpinionCommand::GrantDemand { demand: demand.id }),
        4
    );
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::RejectDemand {
                demand: DemandId(99)
            }
        ),
        2
    );
    // Rejecting radicalises.
    s.conditions[Issue::Wages as usize] = 100;
    advance(&mut s, 1, 6);
    let open = s
        .demands
        .values()
        .find(|d| d.state == DemandState::Open && d.group == GroupId(1))
        .expect("new demand")
        .id;
    let rad = s.groups[&GroupId(1)].radicalism;
    run(&mut s, OpinionCommand::RejectDemand { demand: open });
    assert_eq!(s.groups[&GroupId(1)].radicalism, rad + 100);
    assert_eq!(s.demands[&open].state, DemandState::Rejected);
}

#[test]
fn media_and_press_freedom() {
    let mut s = state([500; 6], &[("Bürger", GroupKind::MiddleClass, 500, 100)]);
    run(
        &mut s,
        OpinionCommand::FoundOutlet {
            name: "Kritiker".into(),
            kind: MediaKind::Newspaper,
            reach: 600,
            slant: -800,
            state_owned: false,
        },
    );
    let free = s.media_effect();
    assert!(free < 0, "critical press lowers satisfaction");
    assert_eq!(s.trust(), PressFreedom::Free.trust());
    let rights = s.condition(Issue::Rights);
    run(
        &mut s,
        OpinionCommand::SetPressFreedom {
            freedom: PressFreedom::Censored,
        },
    );
    assert_eq!(s.media_effect(), 0, "censorship silences critics");
    assert_eq!(s.trust(), PressFreedom::Censored.trust());
    assert_eq!(s.condition(Issue::Rights), rights - 300);
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::FoundOutlet {
                name: "Frei".into(),
                kind: MediaKind::Newspaper,
                reach: 100,
                slant: 0,
                state_owned: false
            }
        ),
        4
    );
    run(
        &mut s,
        OpinionCommand::FoundOutlet {
            name: "Staatsfunk".into(),
            kind: MediaKind::Radio,
            reach: 800,
            slant: 900,
            state_owned: true,
        },
    );
    assert!(s.media_effect() > 0);
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::SetPressFreedom {
                freedom: PressFreedom::Censored
            }
        ),
        4
    );
    run(
        &mut s,
        OpinionCommand::SetPressFreedom {
            freedom: PressFreedom::Free,
        },
    );
    assert_eq!(s.condition(Issue::Rights), rights);
    // Closing a private outlet costs rights.
    run(
        &mut s,
        OpinionCommand::CloseOutlet {
            outlet: OutletId(1),
        },
    );
    assert!(s.condition(Issue::Rights) < rights);
    // Scandals cost trust that returns over the years.
    sandbox(&mut s);
    run(
        &mut s,
        OpinionCommand::TriggerEvent {
            kind: EventKind::Scandal,
        },
    );
    assert_eq!(s.trust(), PressFreedom::Free.trust() - 150);
    advance(&mut s, 3, 1);
    assert_eq!(s.trust(), PressFreedom::Free.trust());
}

#[test]
fn realism_rules() {
    let mut s = state([500; 6], &[("Arbeiter", GroupKind::Workers, 300, 300)]);
    s.year = 1900;
    for (kind, code) in [(MediaKind::Radio, 4), (MediaKind::Television, 4)] {
        assert_eq!(
            rejected(
                &s,
                OpinionCommand::FoundOutlet {
                    name: "Neu".into(),
                    kind,
                    reach: 100,
                    slant: 0,
                    state_owned: true
                }
            ),
            code
        );
    }
    for c in [
        OpinionCommand::TriggerEvent {
            kind: EventKind::Recession,
        },
        OpinionCommand::SetCondition {
            issue: Issue::Wages,
            value: 10,
            reason: "x".into(),
        },
        OpinionCommand::StartProtest {
            group: GroupId(1),
            region: R,
            kind: ProtestKind::Demonstration,
        },
    ] {
        assert_eq!(rejected(&s, c), 4);
    }
    // In realism events happen by chance over the years.
    advance(&mut s, 40, 70);
    assert!(s.notes.iter().any(|n| n.kind == NoteKind::Event));
    // Validation.
    sandbox(&mut s);
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::AddGroup {
                name: "Zu groß".into(),
                kind: GroupKind::Farmers,
                size: 800,
                organisation: 0
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::AddGroup {
                name: "Arbeiter".into(),
                kind: GroupKind::Farmers,
                size: 10,
                organisation: 0
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::SetCondition {
                issue: Issue::Wages,
                value: 1001,
                reason: "x".into()
            }
        ),
        3
    );
    run(
        &mut s,
        OpinionCommand::AddGroup {
            name: "Klerus".into(),
            kind: GroupKind::Clergy,
            size: 10,
            organisation: 0,
        },
    );
    assert_eq!(
        rejected(
            &s,
            OpinionCommand::StartProtest {
                group: GroupId(2),
                region: R,
                kind: ProtestKind::Strike
            }
        ),
        4
    );
    assert_eq!(rejected(&s, OpinionCommand::SyncYear { year: s.year }), 3);
}

#[test]
fn fixture_matches_mockup_elements() {
    let s = seed_fixture();
    assert_eq!(s.year, 1936);
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.regions.len(), 4);
    assert_eq!(s.people(), 6_760_000);
    assert_eq!(s.groups.len(), 7);
    assert_eq!(s.outlets.len(), 4);
    let i = s.indicators();
    assert!((450..=750).contains(&i.satisfaction), "{i:?}");
    assert!((150..=250).contains(&i.unions), "{i:?}");
    assert!(i.business > 0 && i.legitimacy > CRISIS_BELOW && !i.crisis);
    assert!(!s.demands.is_empty());
    assert_eq!(s.history.len(), 1);
    // Epoch: no radio before 1920, no newspapers before 1605.
    assert_eq!(seed_fixture_at(1900).outlets.len(), 3);
    assert!(seed_fixture_at(1500).outlets.is_empty());
    assert!(seed_fixture_at(1500).check().is_empty());
    // Deterministic.
    assert_eq!(seed_fixture(), seed_fixture());
}

#[test]
fn save_round_trip() {
    let mut s = seed_fixture();
    sandbox(&mut s);
    run(
        &mut s,
        OpinionCommand::StartProtest {
            group: GroupId(7),
            region: R,
            kind: ProtestKind::Demonstration,
        },
    );
    advance(&mut s, 3, 44);
    let mut enc = Encoder::new();
    s.encode(&mut enc);
    let bytes = enc.finish();
    let back = OpinionState::decode(&mut Decoder::new(&bytes)).unwrap();
    assert_eq!(back, s);
    let sim = Simulation::<OpinionDomain>::new(0, SimDate::new_year(1936).unwrap(), s.clone());
    let file = SaveFile::write(&sim);
    let loaded = SaveFile::load::<OpinionDomain>(&file).unwrap();
    assert_eq!(loaded.state(), &s);
    for cmd in [
        OpinionCommand::AdvanceYear { seed: 7 },
        OpinionCommand::FoundOutlet {
            name: "Z".into(),
            kind: MediaKind::Television,
            reach: 10,
            slant: -5,
            state_owned: false,
        },
        OpinionCommand::SetCondition {
            issue: Issue::Rights,
            value: 3,
            reason: "r".into(),
        },
    ] {
        let mut enc = Encoder::new();
        cmd.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(OpinionCommand::decode(&mut Decoder::new(&b)).unwrap(), cmd);
    }
    assert_eq!(
        s.answer(&OpinionQuery::Check),
        OpinionAnswer::Check(Vec::new())
    );
}

#[test]
fn no_unions_or_strikes_before_their_time() {
    // Realism before UNIONS_SINCE: discontented organised workers demonstrate
    // but never strike, and there are no unions and no strike risk.
    let mut s = state(
        [100, 100, 150, 500, 500, 500],
        &[("Arbeiter", GroupKind::Workers, 400, 400)],
    );
    s.year = 1700;
    assert!(!s.may_strike(GroupKind::Workers));
    let i = s.indicators();
    assert_eq!((i.unions, i.strike_risk), (0, 0), "{i:?}");
    let organisation = s.groups[&GroupId(1)].organisation;
    advance(&mut s, 40, 7);
    assert!(s.year < UNIONS_SINCE);
    assert!(!s.protests.is_empty(), "discontent still leads to protests");
    assert!(
        s.protests
            .values()
            .all(|p| p.kind == ProtestKind::Demonstration)
    );
    assert!(s.groups[&GroupId(1)].organisation <= organisation);
    // From UNIONS_SINCE the same workers may organise and strike.
    s.year = UNIONS_SINCE;
    assert!(s.may_strike(GroupKind::Workers));
    assert!(s.indicators().unions > 0);
    // The sandbox ignores the threshold.
    s.year = 1700;
    sandbox(&mut s);
    assert!(s.may_strike(GroupKind::Workers));
    // The example state of antiquity has no unions.
    let old = seed_fixture_at(476);
    assert_eq!(old.indicators().unions, 0);
    assert_eq!(old.indicators().strike_risk, 0);
}
