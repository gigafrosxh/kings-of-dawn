//! F-09 acceptance: no cyclic parents, heirs by law, death triggers
//! succession and keeps the title history intact.

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_dynasty::*;

fn run(s: &mut DynastyState, c: DynastyCommand) -> Vec<DynastyEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn rejected(s: &DynastyState, c: DynastyCommand) -> u32 {
    s.validate(&c).expect_err("command must be rejected").code()
}

fn ids(v: &[u32]) -> Vec<MemberId> {
    v.iter().copied().map(MemberId).collect()
}

const KINGDOM: TitleId = TitleId(1);
const COUNTY: TitleId = TitleId(2);
const DUCHY: TitleId = TitleId(3);

fn draft(
    name: &str,
    sex: Sex,
    birth: Year,
    father: Option<u32>,
    mother: Option<u32>,
) -> MemberDraft {
    MemberDraft {
        name: name.into(),
        sex,
        birth,
        death: None,
        dynasty: Some(DynastyId(1)),
        father: father.map(MemberId),
        mother: mother.map(MemberId),
        legitimate: true,
    }
}

#[test]
fn fixture_is_consistent() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.members.len(), 9);
    assert_eq!(s.titles[&KINGDOM].holder, Some(MemberId(1)));
    assert_eq!(s.dynasty_members(DynastyId(1)).len(), 7);
}

#[test]
fn fixture_moves_to_any_start_year() {
    let s = seed_fixture_at(1936);
    assert_eq!(s.year, 1936);
    assert!(s.check().is_empty());
    assert_eq!(s.members[&MemberId(1)].data.birth, 1871);
    assert_eq!(s.heirs(KINGDOM, 10), seed_fixture().heirs(KINGDOM, 10));
    assert!(seed_fixture_at(-4935).check().is_empty());
    // Marriages and grants keep their shifted historical years, not the start year.
    let bio = s.biography(MemberId(1));
    let married = bio.iter().find(|e| e.kind == LifeKind::Married).unwrap();
    assert_eq!((married.year, married.age), (1895, Some(24)));
    let granted = bio.iter().find(|e| e.kind == LifeKind::Granted).unwrap();
    assert_eq!(granted.year, 1897);
    assert_eq!(s.titles[&KINGDOM].history[0].from, 1897);
    assert_eq!(s.marriages[1].from, 1923);
    assert!(bio.windows(2).all(|w| w[0].year <= w[1].year));
}

#[test]
fn heirs_follow_each_law() {
    let mut s = seed_fixture();
    // Male preference: Friedrich and his line (son before elder daughter),
    // then Ludwig's line, then Margarethe.
    assert_eq!(s.heirs(KINGDOM, 10), ids(&[3, 7, 8, 5, 9, 4]));
    run(
        &mut s,
        DynastyCommand::SetRule {
            title: KINGDOM,
            rule: SuccessionRule::AbsolutePrimogeniture,
        },
    );
    assert_eq!(s.heirs(KINGDOM, 10), ids(&[4, 3, 8, 7, 5, 9]));
    run(
        &mut s,
        DynastyCommand::SetRule {
            title: KINGDOM,
            rule: SuccessionRule::AgnaticPrimogeniture,
        },
    );
    assert_eq!(s.heirs(KINGDOM, 10), ids(&[3, 7, 5, 9]));
    run(
        &mut s,
        DynastyCommand::SetRule {
            title: KINGDOM,
            rule: SuccessionRule::Seniority,
        },
    );
    assert_eq!(s.heirs(KINGDOM, 10), ids(&[3, 5, 7, 9, 4, 8]));
    run(
        &mut s,
        DynastyCommand::SetRule {
            title: KINGDOM,
            rule: SuccessionRule::Elective,
        },
    );
    assert!(s.heirs(KINGDOM, 10).is_empty());
    // Agnatic county held by Ludwig: son, then the living father, then the
    // father's other male line.
    assert_eq!(s.heirs(COUNTY, 10), ids(&[9, 1, 3, 7]));
    assert_eq!(s.heirs(COUNTY, 2), ids(&[9, 1]));
    // The rule change is part of the record.
    assert!(
        s.log
            .iter()
            .any(|e| e.kind == LifeKind::RuleChanged && e.title == Some(KINGDOM))
    );
}

#[test]
fn illegitimate_and_dead_members_never_inherit() {
    let mut s = seed_fixture();
    let mut d = draft("Bastard", Sex::Male, 1785, Some(3), None);
    d.legitimate = false;
    run(&mut s, DynastyCommand::AddMember(d)); // 10, older than Karl
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(7),
            cause: DeathCause::Accident,
        },
    );
    assert_eq!(s.heirs(KINGDOM, 3), ids(&[3, 8, 5]));
}

#[test]
fn parent_links_never_form_a_cycle() {
    let mut s = seed_fixture();
    // Konrad as child of his grandson: cycle.
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::SetParents {
                member: MemberId(1),
                father: Some(MemberId(7)),
                mother: None
            }
        ),
        4
    );
    // Self as parent.
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::SetParents {
                member: MemberId(3),
                father: Some(MemberId(3)),
                mother: None
            }
        ),
        4
    );
    // Wrong roles and impossible ages.
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::SetParents {
                member: MemberId(7),
                father: Some(MemberId(4)),
                mother: None
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::AddMember(draft("X", Sex::Male, 1775, Some(7), None))
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::AddMember(draft("X", Sex::Male, 1801, None, None))
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::AddMember(draft("X", Sex::Male, 1790, Some(99), None))
        ),
        2
    );
    // A valid re-parenting keeps the tree acyclic.
    run(
        &mut s,
        DynastyCommand::SetParents {
            member: MemberId(9),
            father: Some(MemberId(5)),
            mother: Some(MemberId(4)),
        },
    );
    assert!(s.check().is_empty());
    for m in s.members.keys() {
        assert!(!s.is_ancestor(*m, *m));
    }
}

#[test]
fn marriages_are_validated_and_end_by_death() {
    let mut s = seed_fixture();
    assert_eq!(
        rejected(&s, DynastyCommand::Marry(MemberId(4), MemberId(5))),
        4
    ); // siblings
    assert_eq!(
        rejected(&s, DynastyCommand::Marry(MemberId(1), MemberId(4))),
        4
    ); // married / parent
    assert_eq!(
        rejected(&s, DynastyCommand::Marry(MemberId(9), MemberId(8))),
        4
    ); // minor
    assert_eq!(
        rejected(&s, DynastyCommand::Marry(MemberId(5), MemberId(5))),
        3
    );
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(1),
            cause: DeathCause::Age,
        },
    );
    assert!(s.spouses(MemberId(2)).is_empty());
    let bio = s.biography(MemberId(2));
    assert!(
        bio.iter()
            .any(|e| e.kind == LifeKind::Widowed && e.other == Some(1))
    );
    assert_eq!(
        rejected(&s, DynastyCommand::Marry(MemberId(2), MemberId(5))),
        4
    ); // mother and son
    run(
        &mut s,
        DynastyCommand::AddMember(MemberDraft {
            dynasty: None,
            ..draft("Graf Bern", Sex::Male, 1750, None, None)
        }),
    );
    run(&mut s, DynastyCommand::Marry(MemberId(10), MemberId(2)));
    assert_eq!(s.spouses(MemberId(2)), ids(&[10]));
}

#[test]
fn death_triggers_succession_and_keeps_history() {
    let mut s = seed_fixture();
    run(&mut s, DynastyCommand::SyncYear(1803));
    let ev = run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(1),
            cause: DeathCause::Age,
        },
    );
    assert!(ev.contains(&DynastyEvent::TitleChanged(KINGDOM)));
    let t = &s.titles[&KINGDOM];
    assert_eq!(t.holder, Some(MemberId(3)));
    assert_eq!(t.history.len(), 2);
    assert_eq!(
        t.history[0],
        Tenure {
            member: MemberId(1),
            from: 1761,
            to: Some(1803),
            start: TenureStart::Granted,
            end: Some(TenureEnd::Died)
        }
    );
    assert_eq!(
        t.history[1],
        Tenure {
            member: MemberId(3),
            from: 1803,
            to: None,
            start: TenureStart::Inherited,
            end: None
        }
    );
    // Friedrich dies: Karl (13) inherits with his mother as regent.
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(3),
            cause: DeathCause::Battle,
        },
    );
    let t = &s.titles[&KINGDOM];
    assert_eq!(t.holder, Some(MemberId(7)));
    assert_eq!(t.regent, Some(MemberId(6)));
    assert!(!t.crisis);
    assert_eq!(t.history.len(), 3);
    assert_eq!(t.history[0].member, MemberId(1));
    assert_eq!(t.history[1].end, Some(TenureEnd::Died));
    // The duchy Friedrich held is elective: vacant in a crisis.
    let d = &s.titles[&DUCHY];
    assert_eq!(d.holder, None);
    assert!(d.crisis);
    assert_eq!(d.history.len(), 1);
    // The regent dies: the eldest adult of the dynasty takes over.
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(6),
            cause: DeathCause::Illness,
        },
    );
    assert_eq!(s.titles[&KINGDOM].regent, Some(MemberId(4)));
    // Coming of age ends the regency.
    run(&mut s, DynastyCommand::SyncYear(1806));
    assert_eq!(s.titles[&KINGDOM].regent, None);
    assert!(s.check().is_empty(), "{:?}", s.check());
    // Biographies are traceable.
    let bio = s.biography(MemberId(3));
    let kinds: Vec<LifeKind> = bio.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [
            LifeKind::Born,
            LifeKind::Granted,
            LifeKind::Married,
            LifeKind::Inherited,
            LifeKind::Died
        ]
    );
    let died = bio.last().unwrap();
    assert_eq!(
        (died.year, died.age, died.other),
        (1803, Some(41), Some(u32::from(DeathCause::Battle.tag())))
    );
}

#[test]
fn crisis_is_resolved_by_grant() {
    let mut s = seed_fixture();
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(3),
            cause: DeathCause::Murder,
        },
    );
    assert!(s.titles[&DUCHY].crisis);
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::Grant {
                title: KINGDOM,
                member: MemberId(5)
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::Grant {
                title: DUCHY,
                member: MemberId(3)
            }
        ),
        4
    );
    run(
        &mut s,
        DynastyCommand::Grant {
            title: DUCHY,
            member: MemberId(5),
        },
    );
    let d = &s.titles[&DUCHY];
    assert_eq!(d.holder, Some(MemberId(5)));
    assert!(!d.crisis);
    assert_eq!(d.history.len(), 2);
    assert_eq!(d.history[1].start, TenureStart::Granted);
}

#[test]
fn minor_without_regent_is_a_crisis() {
    let mut s = DynastyState::new(1800);
    run(
        &mut s,
        DynastyCommand::Found {
            name: "Haus Solo".into(),
        },
    );
    run(
        &mut s,
        DynastyCommand::AddMember(draft("Vater", Sex::Male, 1760, None, None)),
    );
    run(
        &mut s,
        DynastyCommand::AddMember(draft("Kind", Sex::Male, 1795, Some(1), None)),
    );
    run(
        &mut s,
        DynastyCommand::CreateTitle {
            name: "Mark".into(),
            rank: Rank::Baron,
            polity: Some(4),
            rule: SuccessionRule::AgnaticPrimogeniture,
        },
    );
    run(
        &mut s,
        DynastyCommand::Grant {
            title: TitleId(1),
            member: MemberId(1),
        },
    );
    let p = s.simulate(TitleId(1)).unwrap();
    assert_eq!(
        p,
        SuccessionPreview {
            heir: Some(MemberId(2)),
            regent: None,
            crisis: true
        }
    );
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(1),
            cause: DeathCause::Age,
        },
    );
    let t = &s.titles[&TitleId(1)];
    assert_eq!(
        (t.holder, t.regent, t.crisis),
        (Some(MemberId(2)), None, true)
    );
    assert!(s.check().is_empty());
    // An outside regent ends the crisis.
    run(
        &mut s,
        DynastyCommand::AddMember(MemberDraft {
            dynasty: None,
            ..draft("Kanzler", Sex::Male, 1750, None, None)
        }),
    );
    run(
        &mut s,
        DynastyCommand::SetRegent {
            title: TitleId(1),
            regent: MemberId(3),
        },
    );
    assert!(!s.titles[&TitleId(1)].crisis);
    // Majority ends the regency.
    run(&mut s, DynastyCommand::SyncYear(1811));
    let t = &s.titles[&TitleId(1)];
    assert_eq!((t.regent, t.crisis), (None, false));
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::SetRegent {
                title: TitleId(1),
                regent: MemberId(3)
            }
        ),
        4
    );
}

#[test]
fn abdication_passes_the_title_and_records_it() {
    let mut s = seed_fixture();
    run(&mut s, DynastyCommand::Abdicate(COUNTY));
    let t = &s.titles[&COUNTY];
    assert_eq!(t.holder, Some(MemberId(9)));
    // Otto is 5: his abdicated father becomes regent.
    assert_eq!(t.regent, Some(MemberId(5)));
    assert_eq!(t.history[0].end, Some(TenureEnd::Abdicated));
    assert!(s.members[&MemberId(5)].alive_in(s.year));
    assert!(
        s.biography(MemberId(5))
            .iter()
            .any(|e| e.kind == LifeKind::Abdicated)
    );
    // The abdicated holder is never their own heir.
    assert!(!s.heirs(COUNTY, 10).contains(&MemberId(9)));
}

#[test]
fn simulation_does_not_change_the_state() {
    let s = seed_fixture();
    let before = s.clone();
    let p = s.simulate(KINGDOM).unwrap();
    assert_eq!(
        p,
        SuccessionPreview {
            heir: Some(MemberId(3)),
            regent: None,
            crisis: false
        }
    );
    assert_eq!(s, before);
    assert_eq!(s.simulate(TitleId(42)), None);
    match s.answer(&DynastyQuery::Simulate(DUCHY)) {
        DynastyAnswer::Simulate(Some(p)) => assert!(p.crisis && p.heir.is_none()),
        a => panic!("{a:?}"),
    }
}

#[test]
fn ageing_and_death_are_reproducible() {
    let mut a = seed_fixture();
    let mut b = seed_fixture();
    for i in 0..40 {
        run(&mut a, DynastyCommand::AdvanceYear { seed: 7 + i });
        run(&mut b, DynastyCommand::AdvanceYear { seed: 7 + i });
        assert!(a.check().is_empty(), "year {}: {:?}", a.year, a.check());
    }
    assert_eq!(a, b);
    assert_eq!(a.year, 1840);
    // Every death in the log names cause and age from the table.
    for e in a.log.iter().filter(|e| e.kind == LifeKind::Died) {
        let cause = DeathCause::from_tag(e.other.unwrap() as u8).unwrap();
        let age = e.age.unwrap();
        assert_eq!(
            cause,
            if age >= 60 {
                DeathCause::Age
            } else {
                DeathCause::Illness
            }
        );
    }
    // Nobody outlives the table.
    for _ in 0..80 {
        let seed = u64::from(a.year.unsigned_abs());
        run(&mut a, DynastyCommand::AdvanceYear { seed });
    }
    assert!(a.members.values().all(|m| !m.alive_in(a.year)));
    for t in a.titles.values() {
        assert!(t.holder.is_none() && t.crisis, "{t:?}");
        assert!(t.history.iter().all(|x| x.to.is_some()));
    }
    assert!(a.check().is_empty());
    assert_eq!(mortality_permille(MAX_AGE), 1000);
}

#[test]
fn validation_rejects_bad_input() {
    let s = seed_fixture();
    assert_eq!(rejected(&s, DynastyCommand::Found { name: " ".into() }), 3);
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::Found {
                name: "Haus Aurelian".into()
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::Die {
                member: MemberId(77),
                cause: DeathCause::Age
            }
        ),
        2
    );
    assert_eq!(rejected(&s, DynastyCommand::SyncYear(1799)), 4);
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::SetRule {
                title: KINGDOM,
                rule: SuccessionRule::CognaticPrimogeniture
            }
        ),
        4
    );
    assert_eq!(rejected(&s, DynastyCommand::Abdicate(TitleId(9))), 2);
    assert_eq!(
        rejected(
            &s,
            DynastyCommand::SetRegent {
                title: KINGDOM,
                regent: MemberId(3)
            }
        ),
        4
    );
    let mut d = draft("Tot", Sex::Male, 1680, None, None);
    assert_eq!(rejected(&s, DynastyCommand::AddMember(d.clone())), 3); // 100+ years old alive
    d.death = Some(1760);
    let mut t = s.clone();
    run(&mut t, DynastyCommand::AddMember(d));
    assert!(t.check().is_empty());
}

#[test]
fn state_and_commands_round_trip() {
    let mut s = seed_fixture();
    run(
        &mut s,
        DynastyCommand::Die {
            member: MemberId(1),
            cause: DeathCause::Age,
        },
    );
    let mut e = Encoder::new();
    s.encode(&mut e);
    let bytes = e.finish();
    let mut d = Decoder::new(&bytes);
    assert_eq!(DynastyState::decode(&mut d).unwrap(), s);
    d.finish().unwrap();
    let cmds = [
        DynastyCommand::Found { name: "H".into() },
        DynastyCommand::AddMember(draft("A", Sex::Female, 1780, Some(1), None)),
        DynastyCommand::SetParents {
            member: MemberId(1),
            father: None,
            mother: Some(MemberId(2)),
        },
        DynastyCommand::Marry(MemberId(1), MemberId(2)),
        DynastyCommand::Die {
            member: MemberId(1),
            cause: DeathCause::Murder,
        },
        DynastyCommand::CreateTitle {
            name: "T".into(),
            rank: Rank::Emperor,
            polity: Some(3),
            rule: SuccessionRule::Seniority,
        },
        DynastyCommand::Grant {
            title: TitleId(1),
            member: MemberId(1),
        },
        DynastyCommand::Abdicate(TitleId(1)),
        DynastyCommand::SetRule {
            title: TitleId(1),
            rule: SuccessionRule::Elective,
        },
        DynastyCommand::SetRegent {
            title: TitleId(1),
            regent: MemberId(2),
        },
        DynastyCommand::SyncYear(1900),
        DynastyCommand::AdvanceYear { seed: 9 },
    ];
    for c in cmds {
        let mut e = Encoder::new();
        c.encode(&mut e);
        let b = e.finish();
        assert_eq!(DynastyCommand::decode(&mut Decoder::new(&b)).unwrap(), c);
    }
    // Save file through the core.
    let sim = Simulation::<DynastyDomain>::new(1, SimDate::new_year(1800).unwrap(), s.clone());
    let save = SaveFile::write(&sim);
    let loaded = SaveFile::load::<DynastyDomain>(&save).unwrap();
    assert_eq!(loaded.state(), &s);
}
