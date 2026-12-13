//! F-13 acceptance: an unconstitutional rule can be challenged, processing
//! cases needs capacity, and crime is never attributed to a culture or a
//! religion.

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_justice::*;

fn run(s: &mut JusticeState, c: JusticeCommand) -> Vec<JusticeEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn rejected(s: &JusticeState, c: JusticeCommand) -> u32 {
    s.validate(&c).expect_err("command must be rejected").code()
}

fn court(s: &JusticeState, level: CourtLevel) -> &Court {
    s.courts.values().find(|c| c.level == level).unwrap()
}

fn group(name: &str, culture: &str, religion: &str, people: u64, f: [u16; 4]) -> GroupDraft {
    GroupDraft {
        name: name.into(),
        culture: culture.into(),
        religion: religion.into(),
        people,
        social: Social {
            unemployment: f[0],
            poverty: f[1],
            youth: f[2],
            urban: f[3],
        },
    }
}

#[test]
fn fixture_is_a_consistent_judiciary() {
    let s = seed_fixture();
    assert_eq!(s.year, 1936);
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(
        (
            s.courts.len(),
            s.rules.len(),
            s.agencies.len(),
            s.groups.len()
        ),
        (3, 3, 1, 4)
    );
    assert_eq!(s.courts.values().map(|c| c.houses).sum::<u32>(), 84);
    assert_eq!(s.people(), 6_760_000);
    assert_eq!(s.officers(), 15_800);
    assert_eq!(s.clearance(), 699);
    // One rule restricts the guaranteed freedom of assembly.
    assert_eq!(s.conflicts(), vec![(RuleId(3), vec![RightKind::Assembly])]);
    let enacted: Vec<_> = s.rules.values().map(|r| r.enacted).collect();
    assert_eq!(enacted, vec![1916, 1922, 1933]);
    let r = s.last.unwrap();
    assert_eq!(r.year, 1936);
    assert_eq!(r.filed.criminal, r.solved);
    assert_eq!(r.solved, r.offences * 699 / 1000);
    assert!(s.pending() > 0 && s.pending() < r.filed.total() / 2);
    let ind = s.indicators();
    assert_eq!((ind.rights, ind.norms, ind.clearance), (857, 667, 873));
    assert!(ind.days.unwrap() >= MIN_DAYS && ind.days.unwrap() < GOOD_DAYS);
    assert_eq!(
        ind.rule_of_law,
        (ind.rights + ind.norms + ind.speed + ind.clearance) / 4
    );
    // Before 1920 there is no constitutional court under realism.
    let old = seed_fixture_at(1850);
    assert!(old.check().is_empty());
    assert!(old.constitutional_court().is_none());
    assert_eq!(old.courts.len(), 2);
    assert!(seed_fixture_at(-4000).check().is_empty());
}

#[test]
fn cases_are_balanced_per_court() {
    let mut s = seed_fixture();
    for seed in 0..5 {
        let before: Vec<Load> = s.courts.values().map(|c| c.pending).collect();
        run(&mut s, JusticeCommand::AdvanceYear { seed });
        let r = s.last.unwrap();
        let mut filed = Load::default();
        let mut decided = Load::default();
        for (c, b) in s.courts.values().zip(&before) {
            assert_eq!(
                c.pending.criminal,
                b.criminal + c.filed.criminal - c.decided.criminal
            );
            assert_eq!(c.pending.civil, b.civil + c.filed.civil - c.decided.civil);
            assert!(c.decided.total() <= c.capacity());
            if c.level == CourtLevel::Local {
                filed.criminal += c.filed.criminal;
                filed.civil += c.filed.civil;
            }
            decided.criminal += c.decided.criminal;
            decided.civil += c.decided.civil;
        }
        assert_eq!(filed, r.filed);
        assert_eq!(decided, r.decided);
        assert_eq!(court(&s, CourtLevel::Appeal).filed.total(), r.appealed);
        assert_eq!(
            r.appealed,
            court(&s, CourtLevel::Local).decided.criminal * 80 / 1000
                + court(&s, CourtLevel::Local).decided.civil * 80 / 1000
        );
    }
}

#[test]
fn processing_needs_capacity() {
    let mut s = seed_fixture();
    let local = court(&s, CourtLevel::Local).id;
    run(
        &mut s,
        JusticeCommand::SetJudges {
            court: local,
            judges: 0,
        },
    );
    assert_eq!(s.indicators().days, None);
    assert_eq!(s.indicators().speed, 0);
    let before = s.pending();
    run(&mut s, JusticeCommand::AdvanceYear { seed: 1 });
    let r = s.last.unwrap();
    assert_eq!(court(&s, CourtLevel::Local).decided, Load::default());
    assert_eq!(r.appealed, 0);
    assert_eq!(s.pending(), before + r.filed.total() - r.decided.total());
    // A few judges decide at most their capacity; the backlog lengthens proceedings.
    run(
        &mut s,
        JusticeCommand::SetJudges {
            court: local,
            judges: 100,
        },
    );
    run(&mut s, JusticeCommand::AdvanceYear { seed: 2 });
    let c = court(&s, CourtLevel::Local);
    assert_eq!(c.decided.total(), 100 * cases_per_judge(CourtLevel::Local));
    assert!(s.indicators().days.unwrap() > BAD_DAYS);
    assert_eq!(s.indicators().speed, 0);
    // Enough judges clear the backlog again.
    run(
        &mut s,
        JusticeCommand::SetJudges {
            court: local,
            judges: 2000,
        },
    );
    for seed in 3..6 {
        run(&mut s, JusticeCommand::AdvanceYear { seed });
    }
    assert!(s.indicators().days.unwrap() < GOOD_DAYS);
    // Without any local court, cases stay unheard until one exists.
    let mut t = seed_fixture();
    let mut u = JusticeState::new(1936);
    for g in t.groups.values() {
        run(
            &mut u,
            JusticeCommand::AddGroup {
                group: g.data.clone(),
            },
        );
    }
    run(&mut u, JusticeCommand::AdvanceYear { seed: 1 });
    assert!(u.unheard > 0);
    assert_eq!(u.pending(), u.unheard);
    assert_eq!(u.indicators().days, None);
    let unheard = u.unheard;
    run(
        &mut u,
        JusticeCommand::AddCourt {
            name: "Amtsgericht".into(),
            level: CourtLevel::Local,
            houses: 1,
            judges: 1000,
        },
    );
    run(&mut u, JusticeCommand::AdvanceYear { seed: 2 });
    assert_eq!(u.unheard, 0);
    assert_eq!(
        court(&u, CourtLevel::Local).filed.criminal,
        unheard + u.last.unwrap().filed.criminal
    );
    assert!(u.check().is_empty());
    t.apply(&JusticeCommand::AdvanceYear { seed: 9 });
    assert!(t.check().is_empty());
}

#[test]
fn unconstitutional_rule_can_be_challenged() {
    let mut s = seed_fixture();
    let ev = run(&mut s, JusticeCommand::Challenge { rule: RuleId(3) });
    assert!(ev.contains(&JusticeEvent::CaseDecided {
        case: CaseId(1),
        verdict: Verdict::Annulled
    }));
    let r = &s.rules[&RuleId(3)];
    assert_eq!((r.status, r.ended), (RuleStatus::Annulled, Some(1936)));
    let d = s.decisions.last().unwrap();
    assert_eq!(
        (d.case, d.rule, d.verdict, d.violated.clone()),
        (
            CaseId(1),
            RuleId(3),
            Verdict::Annulled,
            vec![RightKind::Assembly]
        )
    );
    assert!(s.conflicts().is_empty());
    assert_eq!(s.indicators().norms, 1000);
    // A rule restricting a restrictable right is upheld and stays in force.
    run(&mut s, JusticeCommand::Challenge { rule: RuleId(2) });
    assert_eq!(s.cases[&CaseId(2)].verdict, Verdict::Upheld);
    assert_eq!(s.rules[&RuleId(2)].status, RuleStatus::InForce);
    // An annulled rule cannot be challenged again.
    assert_eq!(
        rejected(&s, JusticeCommand::Challenge { rule: RuleId(3) }),
        4
    );
    // Guaranteeing the freedom of the press turns the press law into a conflict.
    run(
        &mut s,
        JusticeCommand::SetRight {
            right: RightKind::Speech,
            status: RightStatus::Guaranteed,
        },
    );
    assert_eq!(s.conflicts(), vec![(RuleId(2), vec![RightKind::Speech])]);
    run(&mut s, JusticeCommand::Challenge { rule: RuleId(2) });
    assert_eq!(s.rules[&RuleId(2)].status, RuleStatus::Annulled);
    assert!(s.check().is_empty(), "{:?}", s.check());
    // Without a constitutional court there is no challenge.
    let old = seed_fixture_at(1900);
    assert_eq!(old.conflicts().len(), 1);
    assert_eq!(
        rejected(&old, JusticeCommand::Challenge { rule: RuleId(3) }),
        4
    );
}

#[test]
fn constitutional_review_needs_capacity() {
    let mut s = seed_fixture();
    let vfgh = s.constitutional_court().unwrap();
    run(
        &mut s,
        JusticeCommand::SetJudges {
            court: vfgh,
            judges: 0,
        },
    );
    run(&mut s, JusticeCommand::Challenge { rule: RuleId(3) });
    assert_eq!(s.cases[&CaseId(1)].verdict, Verdict::Pending);
    assert_eq!(s.pending_cases(), 1);
    assert_eq!(s.rules[&RuleId(3)].status, RuleStatus::InForce);
    assert_eq!(
        rejected(&s, JusticeCommand::Challenge { rule: RuleId(3) }),
        4
    );
    run(&mut s, JusticeCommand::AdvanceYear { seed: 1 });
    assert_eq!(s.cases[&CaseId(1)].verdict, Verdict::Pending);
    // One judge decides 20 cases a year: the case is decided at once.
    run(
        &mut s,
        JusticeCommand::SetJudges {
            court: vfgh,
            judges: 1,
        },
    );
    let c = &s.cases[&CaseId(1)];
    assert_eq!(
        (c.verdict, c.filed, c.decided),
        (Verdict::Annulled, 1936, Some(1937))
    );
    // The capacity of a year is used up, then cases wait for the next year.
    for i in 0..25 {
        run(
            &mut s,
            JusticeCommand::EnactRule {
                name: format!("R{i}"),
                restricts: vec![RightKind::Property],
            },
        );
    }
    for i in 0..25 {
        run(
            &mut s,
            JusticeCommand::Challenge {
                rule: RuleId(4 + i),
            },
        );
    }
    assert_eq!(s.pending_cases(), 6);
    assert_eq!(s.courts[&vfgh].used, 20);
    run(&mut s, JusticeCommand::AdvanceYear { seed: 2 });
    assert_eq!(s.pending_cases(), 0);
    assert!(s.conflicts().is_empty());
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn crime_is_never_attributed_to_culture_or_religion() {
    let base = seed_fixture_at(1935);
    let mut swapped = base.clone();
    for g in swapped.groups.values_mut() {
        g.data.culture = if g.data.culture == "Aurelisch" {
            "Vargisch".into()
        } else {
            "Aurelisch".into()
        };
        g.data.religion = "Mondgemeinde".into();
    }
    let mut a = base.clone();
    let mut b = swapped.clone();
    for seed in 0..5 {
        run(&mut a, JusticeCommand::AdvanceYear { seed });
        run(&mut b, JusticeCommand::AdvanceYear { seed });
        let offences_a: Vec<u64> = a.groups.values().map(|g| g.offences).collect();
        let offences_b: Vec<u64> = b.groups.values().map(|g| g.offences).collect();
        assert_eq!(offences_a, offences_b);
        assert_eq!(a.last, b.last);
    }
    // Two groups that differ only in culture and religion have the same rate.
    let mut s = JusticeState::new(1936);
    run(
        &mut s,
        JusticeCommand::AddGroup {
            group: group(
                "A",
                "Aurelisch",
                "Sonnenkirche",
                1_000_000,
                [100, 150, 250, 500],
            ),
        },
    );
    run(
        &mut s,
        JusticeCommand::AddGroup {
            group: group(
                "B",
                "Vargisch",
                "Mondgemeinde",
                1_000_000,
                [100, 150, 250, 500],
            ),
        },
    );
    let rates: Vec<u64> = s
        .groups
        .values()
        .map(|g| crime_rate(&g.data.social, s.clearance(), 500))
        .collect();
    assert_eq!(rates[0], rates[1]);
}

#[test]
fn crime_follows_social_and_legal_factors() {
    let social = Social {
        unemployment: 100,
        poverty: 150,
        youth: 250,
        urban: 500,
    };
    let rate = crime_rate(&social, 600, 800);
    for worse in [
        Social {
            unemployment: 300,
            ..social
        },
        Social {
            poverty: 400,
            ..social
        },
        Social {
            youth: 350,
            ..social
        },
        Social {
            urban: 1000,
            ..social
        },
    ] {
        assert!(crime_rate(&worse, 600, 800) > rate);
    }
    assert!(crime_rate(&social, 800, 800) < rate);
    assert!(crime_rate(&social, 600, 1000) < rate);
    // A neutral group without police and rule of law: the base rate.
    let neutral = Social {
        unemployment: 0,
        poverty: 0,
        youth: 200,
        urban: 0,
    };
    assert_eq!(crime_rate(&neutral, 0, 0), BASE_OFFENCES);
    // More officers raise the clearance rate up to its maximum.
    assert_eq!(clearance(0, 1_000_000), 0);
    assert_eq!(clearance(2_000, 1_000_000), 600);
    assert_eq!(clearance(100_000, 1_000_000), MAX_CLEARANCE);
    assert_eq!(clearance(10, 0), 0);
    let mut s = seed_fixture();
    let mut t = s.clone();
    run(
        &mut t,
        JusticeCommand::SetOfficers {
            agency: AgencyId(1),
            officers: 25_000,
        },
    );
    run(&mut s, JusticeCommand::AdvanceYear { seed: 4 });
    run(&mut t, JusticeCommand::AdvanceYear { seed: 4 });
    assert!(t.last.unwrap().offences < s.last.unwrap().offences);
    assert!(t.last.unwrap().clearance > s.last.unwrap().clearance);
    // Suspending rights lowers the rule of law, which raises crime.
    let mut u = seed_fixture();
    for right in RightKind::ALL {
        run(
            &mut u,
            JusticeCommand::SetRight {
                right: *right,
                status: RightStatus::Suspended,
            },
        );
    }
    assert_eq!(u.indicators().rights, 0);
    run(&mut u, JusticeCommand::AdvanceYear { seed: 4 });
    assert!(u.last.unwrap().offences > s.last.unwrap().offences);
}

#[test]
fn appeals_need_an_appeal_court() {
    let mut s = seed_fixture();
    run(&mut s, JusticeCommand::SetAppealRate { permille: 0 });
    run(&mut s, JusticeCommand::AdvanceYear { seed: 1 });
    assert_eq!(s.last.unwrap().appealed, 0);
    run(&mut s, JusticeCommand::SetAppealRate { permille: 300 });
    run(&mut s, JusticeCommand::AdvanceYear { seed: 2 });
    assert!(s.last.unwrap().appealed > 0);
    let mut old = JusticeState::new(1936);
    run(
        &mut old,
        JusticeCommand::AddCourt {
            name: "Amtsgericht".into(),
            level: CourtLevel::Local,
            houses: 1,
            judges: 10,
        },
    );
    run(
        &mut old,
        JusticeCommand::AddGroup {
            group: group("G", "", "", 100_000, [0, 0, 200, 0]),
        },
    );
    run(
        &mut old,
        JusticeCommand::AddAgency {
            name: "P".into(),
            officers: 300,
        },
    );
    run(&mut old, JusticeCommand::SetAppealRate { permille: 500 });
    run(&mut old, JusticeCommand::AdvanceYear { seed: 1 });
    assert!(old.last.unwrap().decided.total() > 0);
    assert_eq!(old.last.unwrap().appealed, 0);
    assert!(old.check().is_empty());
}

#[test]
fn epoch_rules_and_sandbox() {
    let mut s = JusticeState::new(1900);
    let vfgh = JusticeCommand::AddCourt {
        name: "Verfassungsgericht".into(),
        level: CourtLevel::Constitutional,
        houses: 1,
        judges: 12,
    };
    assert_eq!(rejected(&s, vfgh.clone()), 4);
    run(
        &mut s,
        JusticeCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    run(&mut s, vfgh.clone());
    let mut t = JusticeState::new(1920);
    run(&mut t, vfgh);
    assert!(t.constitutional_court().is_some());
}

#[test]
fn validation() {
    let s = seed_fixture();
    let long = "x".repeat(121);
    for c in [
        JusticeCommand::AddCourt {
            name: " ".into(),
            level: CourtLevel::Local,
            houses: 1,
            judges: 1,
        },
        JusticeCommand::AddCourt {
            name: long.clone(),
            level: CourtLevel::Local,
            houses: 1,
            judges: 1,
        },
        JusticeCommand::AddCourt {
            name: "C".into(),
            level: CourtLevel::Local,
            houses: 0,
            judges: 1,
        },
        JusticeCommand::AddCourt {
            name: "C".into(),
            level: CourtLevel::Local,
            houses: 1,
            judges: MAX_JUDGES + 1,
        },
        JusticeCommand::SetJudges {
            court: CourtId(1),
            judges: MAX_JUDGES + 1,
        },
        JusticeCommand::EnactRule {
            name: "R".into(),
            restricts: vec![],
        },
        JusticeCommand::EnactRule {
            name: "R".into(),
            restricts: vec![RightKind::Speech, RightKind::Speech],
        },
        JusticeCommand::AddAgency {
            name: "P".into(),
            officers: MAX_OFFICERS + 1,
        },
        JusticeCommand::SetOfficers {
            agency: AgencyId(1),
            officers: MAX_OFFICERS + 1,
        },
        JusticeCommand::AddGroup {
            group: group("G", "", "", MAX_PEOPLE + 1, [0, 0, 0, 0]),
        },
        JusticeCommand::AddGroup {
            group: group("G", "a\nb", "", 1, [0, 0, 0, 0]),
        },
        JusticeCommand::AddGroup {
            group: group("G", "", "", 1, [1001, 0, 0, 0]),
        },
        JusticeCommand::SetSocial {
            group: GroupId(1),
            social: Social {
                unemployment: 0,
                poverty: 0,
                youth: 0,
                urban: 1001,
            },
        },
        JusticeCommand::SetAppealRate {
            permille: MAX_APPEAL_RATE + 1,
        },
        JusticeCommand::SyncYear { year: 5001 },
    ] {
        assert_eq!(rejected(&s, c), 3);
    }
    for c in [
        JusticeCommand::SetJudges {
            court: CourtId(9),
            judges: 1,
        },
        JusticeCommand::RepealRule { rule: RuleId(9) },
        JusticeCommand::Challenge { rule: RuleId(9) },
        JusticeCommand::SetOfficers {
            agency: AgencyId(9),
            officers: 1,
        },
        JusticeCommand::SetSocial {
            group: GroupId(9),
            social: Social {
                unemployment: 0,
                poverty: 0,
                youth: 0,
                urban: 0,
            },
        },
    ] {
        assert_eq!(rejected(&s, c), 2);
    }
    let mut t = s.clone();
    run(&mut t, JusticeCommand::RepealRule { rule: RuleId(1) });
    assert_eq!(t.rules[&RuleId(1)].ended, Some(1936));
    assert_eq!(
        rejected(&t, JusticeCommand::RepealRule { rule: RuleId(1) }),
        4
    );
    let end = JusticeState::new(5000);
    assert_eq!(rejected(&end, JusticeCommand::AdvanceYear { seed: 0 }), 3);
}

#[test]
fn sync_year_moves_without_simulation() {
    let mut s = seed_fixture();
    let last = s.last;
    run(&mut s, JusticeCommand::SyncYear { year: 1950 });
    assert_eq!(s.year, 1950);
    assert_eq!(s.last, last);
    assert!(s.check().is_empty());
}

#[test]
fn round_trip_and_save_file() {
    let mut s = seed_fixture();
    run(&mut s, JusticeCommand::Challenge { rule: RuleId(3) });
    let mut e = Encoder::new();
    s.encode(&mut e);
    let b = e.finish();
    assert_eq!(JusticeState::decode(&mut Decoder::new(&b)).unwrap(), s);
    let cmds = vec![
        JusticeCommand::SetMode {
            mode: Mode::Sandbox,
        },
        JusticeCommand::AddCourt {
            name: "C".into(),
            level: CourtLevel::Appeal,
            houses: 2,
            judges: 3,
        },
        JusticeCommand::SetJudges {
            court: CourtId(1),
            judges: 4,
        },
        JusticeCommand::SetRight {
            right: RightKind::Equality,
            status: RightStatus::Suspended,
        },
        JusticeCommand::EnactRule {
            name: "R".into(),
            restricts: vec![RightKind::Privacy, RightKind::Religion],
        },
        JusticeCommand::RepealRule { rule: RuleId(1) },
        JusticeCommand::Challenge { rule: RuleId(2) },
        JusticeCommand::AddAgency {
            name: "P".into(),
            officers: 5,
        },
        JusticeCommand::SetOfficers {
            agency: AgencyId(1),
            officers: 6,
        },
        JusticeCommand::AddGroup {
            group: group("G", "c", "r", 7, [1, 2, 3, 4]),
        },
        JusticeCommand::SetSocial {
            group: GroupId(1),
            social: Social {
                unemployment: 5,
                poverty: 6,
                youth: 7,
                urban: 8,
            },
        },
        JusticeCommand::SetAppealRate { permille: 9 },
        JusticeCommand::SyncYear { year: 1950 },
        JusticeCommand::AdvanceYear { seed: 10 },
    ];
    for c in cmds {
        let mut e = Encoder::new();
        c.encode(&mut e);
        let b = e.finish();
        assert_eq!(JusticeCommand::decode(&mut Decoder::new(&b)).unwrap(), c);
    }
    let events = vec![
        JusticeEvent::ModeChanged {
            mode: Mode::Realism,
        },
        JusticeEvent::CaseDecided {
            case: CaseId(1),
            verdict: Verdict::Upheld,
        },
        JusticeEvent::LawChanged {},
        JusticeEvent::YearSimulated { year: 1937 },
    ];
    for ev in events {
        let mut e = Encoder::new();
        ev.encode(&mut e);
        let b = e.finish();
        assert_eq!(JusticeEvent::decode(&mut Decoder::new(&b)).unwrap(), ev);
    }
    let sim = Simulation::<JusticeDomain>::new(1, SimDate::new_year(1936).unwrap(), s.clone());
    let save = SaveFile::write(&sim);
    let loaded = SaveFile::load::<JusticeDomain>(&save).unwrap();
    assert_eq!(loaded.state(), &s);
}
