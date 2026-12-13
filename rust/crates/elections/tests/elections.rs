//! F-11 acceptance: seats follow the chosen method, votes are balanced,
//! eligibility follows the electoral law, coalitions need consent.

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_elections::*;

fn run(s: &mut ElectionsState, c: ElectionsCommand) -> Vec<ElectionsEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn rejected(s: &ElectionsState, c: ElectionsCommand) -> u32 {
    s.validate(&c).expect_err("command must be rejected").code()
}

fn p(ids: &[u32]) -> Vec<PartyId> {
    ids.iter().map(|i| PartyId(*i)).collect()
}

fn balanced(e: &Election) {
    for r in &e.results {
        let votes: u64 = r.votes.iter().map(|(_, v)| *v).sum();
        assert_eq!(votes + r.abstained, r.eligible, "district {}", r.district.0);
    }
    assert_eq!(e.votes() + e.abstained(), e.eligible());
}

fn law(
    system: ElectoralSystem,
    threshold: u8,
    min_age: u8,
    women: bool,
    census: bool,
) -> ElectoralLaw {
    ElectoralLaw {
        system,
        threshold,
        suffrage: Suffrage {
            min_age,
            women,
            census,
        },
    }
}

#[test]
fn fixture_is_a_consistent_parliament() {
    let s = seed_fixture();
    assert_eq!(s.year, 1936);
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(
        (
            s.ideologies.len(),
            s.parties.len(),
            s.districts.len(),
            s.groups.len()
        ),
        (6, 5, 4, 32)
    );
    let e = s.last().unwrap();
    assert_eq!(e.total_seats(), 165);
    assert_eq!(e.majority(), 83);
    assert_eq!(e.filled(), 165);
    assert_eq!(e.seats.len(), 5);
    assert_eq!(e.law.system, ElectoralSystem::DHondt);
    assert_eq!(s.election_date, 1940);
    balanced(e);
    let (adults, eligible) = s.electorate();
    assert_eq!(adults, 5_520_000);
    assert_eq!(eligible, e.eligible());
    assert!(s.coalition.is_none());
    // The example parties were founded before the start (#397 pattern).
    let founded: Vec<_> = s.parties.values().map(|p| p.founded).collect();
    assert_eq!(founded, vec![1899, 1894, 1886, 1912, 1924]);
    // Earlier epochs fall back to the methods of their time.
    let old = seed_fixture_at(1850);
    assert_eq!(old.law.system, ElectoralSystem::Plurality);
    assert!(!old.law.suffrage.women);
    assert!(old.check().is_empty());
    assert!(seed_fixture_at(-4000).check().is_empty());
}

#[test]
fn seats_follow_the_method() {
    let v = [
        (PartyId(1), 53_000),
        (PartyId(2), 24_000),
        (PartyId(3), 23_000),
    ];
    assert_eq!(
        allocate(ElectoralSystem::DHondt, 7, &v),
        vec![(PartyId(1), 4), (PartyId(2), 2), (PartyId(3), 1)]
    );
    assert_eq!(
        allocate(ElectoralSystem::SainteLague, 7, &v),
        vec![(PartyId(1), 3), (PartyId(2), 2), (PartyId(3), 2)]
    );
    assert_eq!(
        allocate(ElectoralSystem::Plurality, 7, &v),
        vec![(PartyId(1), 7)]
    );
    // Ties go to more votes, then the lower id; no votes, no seats.
    assert_eq!(
        allocate(
            ElectoralSystem::DHondt,
            1,
            &[(PartyId(2), 10), (PartyId(1), 10)]
        ),
        vec![(PartyId(1), 1)]
    );
    assert!(allocate(ElectoralSystem::DHondt, 5, &[(PartyId(1), 0)]).is_empty());

    // In the fixture every district gives all its seats, by the law's method.
    let mut s = seed_fixture();
    for (system, threshold) in [
        (ElectoralSystem::SainteLague, 0),
        (ElectoralSystem::Plurality, 0),
        (ElectoralSystem::DHondt, 20),
    ] {
        run(
            &mut s,
            ElectionsCommand::SetLaw(law(system, threshold, 21, true, false)),
        );
        run(&mut s, ElectionsCommand::HoldElection { seed: 3 });
        let e = s.last().unwrap().clone();
        assert_eq!(e.law.system, system);
        balanced(&e);
        let national = e.national_votes();
        let total: u64 = national.iter().map(|(_, v)| *v).sum();
        for r in &e.results {
            let filled: u16 = r.seats.iter().map(|(_, s)| *s).sum();
            assert_eq!(filled, r.seats_total);
            let qualified: Vec<(PartyId, u64)> = r
                .votes
                .iter()
                .copied()
                .filter(|(p, _)| {
                    let v = national.iter().find(|(q, _)| q == p).unwrap().1;
                    u128::from(v) * 100 >= u128::from(total) * u128::from(threshold)
                })
                .collect();
            assert_eq!(r.seats, allocate(system, r.seats_total, &qualified));
        }
        if system == ElectoralSystem::Plurality {
            assert!(e.results.iter().all(|r| r.seats.len() == 1));
        }
        if threshold == 20 {
            // Only the three parties above 20 % win seats.
            assert_eq!(e.seats.len(), 3);
        }
        assert!(s.check().is_empty());
    }
}

#[test]
fn threshold_excludes_small_parties() {
    let mut s = seed_fixture();
    run(
        &mut s,
        ElectionsCommand::CreateIdeology {
            name: "Monarchismus".into(),
            profile: Profile([40, 90, 90, 60]),
        },
    );
    run(
        &mut s,
        ElectionsCommand::FoundParty {
            name: "Königstreue".into(),
            ideology: IdeologyId(7),
            program: Profile([40, 90, 90, 60]),
        },
    );
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 0, 21, true, false)),
    );
    let free = s.tally(None);
    let share = free.party_votes(PartyId(6)) * 1000 / free.votes();
    assert!(share > 0 && share < 150, "share {share}");
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 16, 21, true, false)),
    );
    let bar = s.tally(None);
    assert_eq!(bar.party_seats(PartyId(6)), 0);
    assert_eq!(bar.filled(), 165);
}

#[test]
fn eligibility_follows_the_law() {
    let mut s = seed_fixture();
    let all = |s: &ElectionsState| s.electorate().1;
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 4, 18, true, false)),
    );
    assert_eq!(all(&s), 5_520_000);
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 4, 18, false, false)),
    );
    assert_eq!(all(&s), 2_760_000);
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 4, 30, false, false)),
    );
    assert_eq!(all(&s), 2_760_000 * 70 / 100);
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 4, 30, false, true)),
    );
    // Only middle and upper class men from 30.
    let propertied: u64 = s
        .groups
        .values()
        .filter(|g| g.data.class.propertied() && g.data.sex == Sex::Male)
        .map(|g| g.data.ages.0[3])
        .sum();
    assert_eq!(all(&s), propertied);
    run(&mut s, ElectionsCommand::HoldElection { seed: 1 });
    let e = s.last().unwrap();
    assert_eq!(e.eligible(), propertied);
    balanced(e);
    for g in s.groups.values() {
        assert_eq!(
            e.law.suffrage.eligible(&g.data) > 0,
            g.data.class.propertied() && g.data.sex == Sex::Male
        );
    }
}

#[test]
fn epoch_rules_in_realism_only() {
    let mut s = ElectionsState::new(1850);
    let women = ElectionsCommand::SetLaw(law(ElectoralSystem::Plurality, 0, 21, true, false));
    let dhondt = ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 0, 21, false, false));
    assert_eq!(rejected(&s, women.clone()), 4);
    assert_eq!(rejected(&s, dhondt.clone()), 4);
    let mut s1900 = ElectionsState::new(1900);
    run(&mut s1900, dhondt.clone());
    run(&mut s1900, women.clone());
    assert_eq!(
        rejected(
            &s1900,
            ElectionsCommand::SetLaw(law(ElectoralSystem::SainteLague, 0, 21, true, false))
        ),
        4
    );
    run(&mut s, ElectionsCommand::SetMode(Mode::Sandbox));
    run(&mut s, women);
    run(&mut s, dhondt);
    // Invalid in every mode.
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 21, 21, true, false))
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::SetLaw(law(ElectoralSystem::Plurality, 5, 21, true, false))
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::SetLaw(law(ElectoralSystem::DHondt, 5, 19, true, false))
        ),
        3
    );
}

#[test]
fn coalition_requires_consent() {
    let mut s = seed_fixture();
    // Leader 1 (Arbeiterpartei) and 2 (Volkspartei): too far apart, no majority.
    let ev = run(&mut s, ElectionsCommand::ProposeCoalition(p(&[1, 2])));
    assert_eq!(ev, vec![ElectionsEvent::CoalitionRefused]);
    assert!(s.coalition.is_none());
    let pr = s.proposal.clone().unwrap();
    assert!(!pr.formed);
    assert!(pr.answers[0].accept || pr.answers[0].reason == Refusal::NoMajority);
    assert_eq!(pr.answers[1].reason, Refusal::Distance);
    // Two parties without a majority both refuse.
    run(&mut s, ElectionsCommand::ProposeCoalition(p(&[2, 4])));
    assert!(s.coalition.is_none());
    assert!(
        s.proposal
            .as_ref()
            .unwrap()
            .answers
            .iter()
            .all(|a| a.reason == Refusal::NoMajority)
    );
    // Volkspartei, Bauernbund and Nationale Sammlung agree and hold a majority.
    let ev = run(&mut s, ElectionsCommand::ProposeCoalition(p(&[2, 4, 5])));
    assert_eq!(ev, vec![ElectionsEvent::CoalitionFormed]);
    let c = s.coalition.clone().unwrap();
    assert_eq!(c.parties, p(&[2, 4, 5]));
    let pl = s.parliament().unwrap();
    assert!(pl.government >= pl.majority);
    assert_eq!(pl.opposition, p(&[1, 3]));
    // An election ends the government.
    let ev = run(&mut s, ElectionsCommand::HoldElection { seed: 5 });
    assert!(ev.contains(&ElectionsEvent::CoalitionDissolved));
    assert!(s.coalition.is_none() && s.proposal.is_none());
    // A party without seats refuses.
    run(
        &mut s,
        ElectionsCommand::SetLaw(law(ElectoralSystem::Plurality, 0, 21, true, false)),
    );
    run(&mut s, ElectionsCommand::HoldElection { seed: 5 });
    let outside = s
        .parties
        .keys()
        .copied()
        .find(|q| s.last().unwrap().party_seats(*q) == 0)
        .unwrap();
    let inside = s.last().unwrap().seats[0].0;
    run(
        &mut s,
        ElectionsCommand::ProposeCoalition(vec![inside, outside]),
    );
    assert_eq!(
        s.proposal.as_ref().unwrap().answers[1].reason,
        Refusal::NotInParliament
    );
    // Validation.
    assert_eq!(rejected(&s, ElectionsCommand::ProposeCoalition(vec![])), 3);
    assert_eq!(
        rejected(&s, ElectionsCommand::ProposeCoalition(p(&[2, 2]))),
        3
    );
    assert_eq!(rejected(&s, ElectionsCommand::ProposeCoalition(p(&[9]))), 2);
    assert_eq!(rejected(&s, ElectionsCommand::DissolveCoalition), 4);
    assert_eq!(
        rejected(
            &ElectionsState::new(1936),
            ElectionsCommand::ProposeCoalition(p(&[1]))
        ),
        4
    );
}

#[test]
fn programmes_campaigns_and_polls() {
    let mut s = seed_fixture();
    // Programme within 40 of the ideology per axis.
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::SetProgram {
                party: PartyId(1),
                program: Profile([10, -30, -30, -20]),
            }
        ),
        4
    );
    run(
        &mut s,
        ElectionsCommand::SetProgram {
            party: PartyId(1),
            program: Profile([-20, -10, -30, -20]),
        },
    );
    let before = s.tally(None).party_votes(PartyId(3));
    run(
        &mut s,
        ElectionsCommand::Campaign {
            party: PartyId(3),
            intensity: 100,
        },
    );
    let after = s.tally(None).party_votes(PartyId(3));
    assert!(after > before, "{after} > {before}");
    // Polls sum to 1000 ‰, are reproducible and change nothing.
    let copy = s.clone();
    let a = s.poll(11);
    assert_eq!(a.iter().map(|(_, v)| u32::from(*v)).sum::<u32>(), 1000);
    assert_eq!(a, s.poll(11));
    assert_eq!(s, copy);
    // Holding the election resets campaigns.
    run(&mut s, ElectionsCommand::HoldElection { seed: 2 });
    assert!(s.parties.values().all(|p| p.campaign == 0));
    // Same seed, same result.
    let mut t = copy.clone();
    run(&mut t, ElectionsCommand::HoldElection { seed: 2 });
    assert_eq!(t.last(), s.last());
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::Campaign {
                party: PartyId(1),
                intensity: 101
            }
        ),
        3
    );
}

#[test]
fn election_dates_and_years() {
    let mut s = seed_fixture();
    assert_eq!(s.elections.len(), 1);
    run(&mut s, ElectionsCommand::AdvanceYear { seed: 1 });
    run(&mut s, ElectionsCommand::AdvanceYear { seed: 1 });
    assert_eq!((s.year, s.elections.len()), (1938, 1));
    // Early election by date.
    run(&mut s, ElectionsCommand::Schedule(1939));
    let ev = run(&mut s, ElectionsCommand::AdvanceYear { seed: 1 });
    assert!(
        ev.iter()
            .any(|e| matches!(e, ElectionsEvent::ElectionHeld(_)))
    );
    assert_eq!((s.elections.len(), s.election_date), (2, 1943));
    // A jump holds one election at most.
    run(&mut s, ElectionsCommand::SetTerm(2));
    run(&mut s, ElectionsCommand::SyncYear(1960));
    assert_eq!(
        (s.elections.len(), s.last().unwrap().year, s.election_date),
        (3, 1960, 1962)
    );
    assert!(s.check().is_empty());
    assert_eq!(rejected(&s, ElectionsCommand::Schedule(1959)), 4);
    assert_eq!(rejected(&s, ElectionsCommand::Schedule(1971)), 4);
    assert_eq!(rejected(&s, ElectionsCommand::SetTerm(0)), 3);
    assert_eq!(rejected(&s, ElectionsCommand::SyncYear(1959)), 4);
    assert_eq!(
        rejected(
            &ElectionsState::new(1936),
            ElectionsCommand::HoldElection { seed: 0 }
        ),
        4
    );
}

#[test]
fn validation_of_parties_districts_and_groups() {
    let mut s = seed_fixture();
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::CreateIdeology {
                name: " ".into(),
                profile: Profile::default()
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::CreateIdeology {
                name: "Sozialismus".into(),
                profile: Profile::default()
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::CreateIdeology {
                name: "X".into(),
                profile: Profile([101, 0, 0, 0])
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::FoundParty {
                name: "Y".into(),
                ideology: IdeologyId(99),
                program: Profile::default()
            }
        ),
        2
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::FoundParty {
                name: "Volkspartei".into(),
                ideology: IdeologyId(4),
                program: Profile([30, 50, 10, 30]),
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::AddDistrict {
                name: "West".into(),
                seats: 0
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::AddDistrict {
                name: "Nord".into(),
                seats: 5
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::AddDistrict {
                name: "West".into(),
                seats: 501
            }
        ),
        3
    );
    let mut big = ElectionsState::new(1936);
    run(
        &mut big,
        ElectionsCommand::AddDistrict {
            name: "A".into(),
            seats: 500,
        },
    );
    run(
        &mut big,
        ElectionsCommand::AddDistrict {
            name: "B".into(),
            seats: 500,
        },
    );
    assert_eq!(
        rejected(
            &big,
            ElectionsCommand::AddDistrict {
                name: "C".into(),
                seats: 1
            }
        ),
        4
    );
    run(
        &mut s,
        ElectionsCommand::AddDistrict {
            name: "West".into(),
            seats: 35,
        },
    );
    let g = GroupDraft {
        district: DistrictId(5),
        class: Class::Workers,
        sex: Sex::Male,
        values: Profile([-50, 0, 0, 0]),
        ages: Ages([0, 0, 0, 100_000]),
        turnout: 70,
    };
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::AddGroup(GroupDraft {
                turnout: 0,
                ..g.clone()
            })
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            ElectionsCommand::AddGroup(GroupDraft {
                district: DistrictId(9),
                ..g.clone()
            })
        ),
        2
    );
    run(&mut s, ElectionsCommand::AddGroup(g));
    run(&mut s, ElectionsCommand::HoldElection { seed: 4 });
    let e = s.last().unwrap();
    assert_eq!(e.total_seats(), 200);
    assert_eq!(e.majority(), 101);
    assert!(s.check().is_empty());
    // A district nobody may vote in keeps its seats vacant.
    run(
        &mut s,
        ElectionsCommand::AddDistrict {
            name: "Leer".into(),
            seats: 10,
        },
    );
    run(&mut s, ElectionsCommand::HoldElection { seed: 4 });
    let e = s.last().unwrap();
    assert_eq!((e.total_seats(), e.filled()), (210, 200));
    assert!(s.check().is_empty());
}

#[test]
fn round_trip_and_save_file() {
    let mut s = seed_fixture();
    run(&mut s, ElectionsCommand::ProposeCoalition(p(&[2, 4, 5])));
    let mut e = Encoder::new();
    s.encode(&mut e);
    let b = e.finish();
    assert_eq!(ElectionsState::decode(&mut Decoder::new(&b)).unwrap(), s);
    let cmds = vec![
        ElectionsCommand::SetMode(Mode::Sandbox),
        ElectionsCommand::CreateIdeology {
            name: "I".into(),
            profile: Profile([1, -2, 3, -4]),
        },
        ElectionsCommand::FoundParty {
            name: "P".into(),
            ideology: IdeologyId(1),
            program: Profile([5, 6, 7, 8]),
        },
        ElectionsCommand::SetProgram {
            party: PartyId(1),
            program: Profile([0, 0, 0, 1]),
        },
        ElectionsCommand::Campaign {
            party: PartyId(1),
            intensity: 50,
        },
        ElectionsCommand::AddDistrict {
            name: "D".into(),
            seats: 7,
        },
        ElectionsCommand::AddGroup(GroupDraft {
            district: DistrictId(1),
            class: Class::Upper,
            sex: Sex::Female,
            values: Profile([1, 1, 1, 1]),
            ages: Ages([1, 2, 3, 4]),
            turnout: 9,
        }),
        ElectionsCommand::SetLaw(law(ElectoralSystem::SainteLague, 3, 25, true, true)),
        ElectionsCommand::SetTerm(5),
        ElectionsCommand::Schedule(1940),
        ElectionsCommand::HoldElection { seed: 77 },
        ElectionsCommand::ProposeCoalition(p(&[3, 1])),
        ElectionsCommand::DissolveCoalition,
        ElectionsCommand::SyncYear(1950),
        ElectionsCommand::AdvanceYear { seed: 9 },
    ];
    for c in cmds {
        let mut e = Encoder::new();
        c.encode(&mut e);
        let b = e.finish();
        assert_eq!(ElectionsCommand::decode(&mut Decoder::new(&b)).unwrap(), c);
    }
    let sim = Simulation::<ElectionsDomain>::new(1, SimDate::new_year(1936).unwrap(), s.clone());
    let save = SaveFile::write(&sim);
    let loaded = SaveFile::load::<ElectionsDomain>(&save).unwrap();
    assert_eq!(loaded.state(), &s);
}
