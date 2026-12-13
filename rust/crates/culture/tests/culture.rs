//! F-20 acceptance: multiple affiliation is possible, identities change only
//! through traceable processes, and no group carries a fixed performance
//! value.

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_culture::*;

fn run(s: &mut CultureState, c: CultureCommand) -> Vec<CultureEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn rejected(s: &CultureState, c: CultureCommand) -> u32 {
    s.validate(&c).expect_err("command must be rejected").code()
}

fn c(id: u32) -> Affiliation {
    Affiliation::culture(CultureId(id))
}
fn l(id: u32) -> Affiliation {
    Affiliation::language(LanguageId(id))
}
fn r(id: u32) -> Affiliation {
    Affiliation::religion(ReligionId(id))
}

fn share(of: Affiliation, permille: u16) -> AffiliationShare {
    AffiliationShare { of, permille }
}

/// Two cultures, two languages, two religions and one region of 1 000 000.
fn small() -> CultureState {
    let mut s = CultureState::new(1900);
    for n in ["A", "B"] {
        run(
            &mut s,
            CultureCommand::AddCulture {
                name: n.into(),
                traditions: vec![],
            },
        );
        run(&mut s, CultureCommand::AddLanguage { name: n.into() });
        run(&mut s, CultureCommand::AddReligion { name: n.into() });
    }
    run(
        &mut s,
        CultureCommand::AddRegion {
            name: "R".into(),
            people: 1_000_000,
            shares: vec![
                share(c(1), 600),
                share(c(2), 500),
                share(l(1), 700),
                share(l(2), 400),
                share(r(1), 500),
                share(r(2), 300),
            ],
        },
    );
    s
}

fn start(s: &mut CultureState, kind: ProcessKind, from: u32, to: u32, rate: u16) -> ProcessId {
    let id = ProcessId(s.next_process);
    run(
        s,
        CultureCommand::StartProcess {
            region: RegionId(1),
            kind,
            from,
            to,
            rate,
        },
    );
    id
}

#[test]
fn fixture_is_consistent_with_multiple_membership() {
    let s = seed_fixture();
    assert_eq!(s.year, 1936);
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(
        (s.cultures.len(), s.languages.len(), s.religions.len()),
        (3, 3, 3)
    );
    assert_eq!(s.regions.len(), 4);
    assert_eq!(s.people(), 6_760_000);
    assert_eq!(s.institutions.len(), 4);
    assert_eq!(s.holidays.len(), 6);
    assert_eq!(s.processes.len(), 4);
    assert_eq!(s.active(), 4);
    // One simulated year: one step per process.
    assert_eq!(s.steps.len(), 4);
    assert!(s.steps.iter().all(|st| st.year == 1936 && st.moved > 0));
    // Multiple membership: the capital holds more than 1000 ‰ of cultures and languages.
    let capital = &s.regions[&RegionId(1)];
    assert!(capital.sum(AffKind::Culture) > 1000);
    assert!(capital.sum(AffKind::Language) > 1000);
    assert!(capital.sum(AffKind::Religion) <= 1000);
    let ind = s.indicators();
    assert_eq!(ind.freedom, 700);
    assert!(ind.diversity > 300 && ind.diversity < 700, "{ind:?}");
    assert!(ind.multilingual > 100 && ind.multilingual < 500, "{ind:?}");
    assert!(ind.integration > 600 && ind.integration < 900, "{ind:?}");
    // National languages, largest first: Aurelisch is the majority language.
    let lang = s.national_shares(AffKind::Language);
    assert_eq!(lang[0].of, l(1));
    assert!(lang[0].permille > lang[1].permille);
    assert_eq!(s.policy.state_religion, Some(ReligionId(1)));
    assert_eq!(s.policy.official, vec![LanguageId(1)]);
}

#[test]
fn fixture_is_deterministic_per_year() {
    assert_eq!(seed_fixture_at(1936), seed_fixture_at(1936));
    assert_ne!(seed_fixture_at(1936).steps, seed_fixture_at(1937).steps);
    let early = seed_fixture_at(-5000);
    assert!(early.check().is_empty());
    assert_eq!(early.year, -5000);
    assert!(early.steps.is_empty());
}

#[test]
fn shares_change_only_through_traced_processes() {
    let mut s = small();
    let before = s.regions[&RegionId(1)].clone();
    // Defining, renaming, institutions, holidays and policy leave shares alone.
    run(
        &mut s,
        CultureCommand::Rename {
            of: c(1),
            name: "Neu-A".into(),
        },
    );
    run(
        &mut s,
        CultureCommand::FoundInstitution {
            name: "Schule".into(),
            kind: InstitutionKind::School,
            region: RegionId(1),
            of: 2,
            members: 100_000,
        },
    );
    run(
        &mut s,
        CultureCommand::SetOfficial {
            language: LanguageId(2),
            official: true,
        },
    );
    run(&mut s, CultureCommand::AdvanceYear { seed: 1 });
    assert_eq!(s.regions[&RegionId(1)].shares, before.shares);
    // Processes move shares, and every change is a step.
    let a = start(&mut s, ProcessKind::Assimilation, 1, 2, 40);
    let b = start(&mut s, ProcessKind::Acquisition, 0, 2, 40);
    let k = start(&mut s, ProcessKind::Conversion, 2, 0, 40);
    for y in 0..5 {
        run(&mut s, CultureCommand::AdvanceYear { seed: 10 + y });
    }
    assert!(s.check().is_empty(), "{:?}", s.check());
    let now = &s.regions[&RegionId(1)];
    let moved = |p: ProcessId| -> u32 {
        s.steps
            .iter()
            .filter(|st| st.process == p)
            .map(|st| u32::from(st.moved))
            .sum()
    };
    assert_eq!(moved(a), s.processes[&a].moved);
    assert_eq!(
        u32::from(before.share(c(1)) - now.share(c(1))),
        s.processes[&a].moved
    );
    assert_eq!(
        u32::from(now.share(c(2)) - before.share(c(2))),
        s.processes[&a].moved
    );
    assert_eq!(u32::from(now.share(l(2)) - before.share(l(2))), moved(b));
    assert_eq!(
        now.share(l(1)),
        before.share(l(1)),
        "acquisition adds, never removes"
    );
    assert_eq!(u32::from(before.share(r(2)) - now.share(r(2))), moved(k));
    assert_eq!(
        now.share(r(1)),
        before.share(r(1)),
        "conversion to no religion"
    );
    assert_eq!(s.steps.len(), 15);
}

#[test]
fn multiple_membership_and_multilingualism() {
    let mut s = small();
    // A region may hold more than 1000 ‰ of cultures and languages.
    run(
        &mut s,
        CultureCommand::AddRegion {
            name: "Zweisprachig".into(),
            people: 1_000_000,
            shares: vec![
                share(c(1), 1000),
                share(c(2), 1000),
                share(l(1), 1000),
                share(l(2), 900),
            ],
        },
    );
    assert!(s.check().is_empty());
    // Religions add up to at most 1000 ‰.
    assert_eq!(
        rejected(
            &s,
            CultureCommand::AddRegion {
                name: "X".into(),
                people: 1,
                shares: vec![share(r(1), 600), share(r(2), 500)],
            }
        ),
        3
    );
    // Multilingual: (700 + 400 − 1000) and (1900 − 1000) = 100 and 900, weighted.
    assert_eq!(s.indicators().multilingual, 500);
    // Acquisition raises multilingualism, the source languages stay.
    let before = s.indicators().multilingual;
    start(&mut s, ProcessKind::Acquisition, 0, 2, 50);
    run(&mut s, CultureCommand::AdvanceYear { seed: 3 });
    assert!(s.indicators().multilingual > before);
}

#[test]
fn no_fixed_value_for_any_group() {
    // The same process with the same support gives the same rate, whatever
    // culture, language or religion it concerns, and names change nothing.
    let mut s = small();
    let a = start(&mut s, ProcessKind::Assimilation, 1, 2, 30);
    let b = start(&mut s, ProcessKind::Assimilation, 2, 1, 30);
    let k1 = start(&mut s, ProcessKind::Conversion, 1, 2, 30);
    let k2 = start(&mut s, ProcessKind::Conversion, 2, 1, 30);
    let rate = |s: &CultureState, p: ProcessId| s.rate_of(&s.processes[&p]);
    assert_eq!(rate(&s, a), 30);
    assert_eq!(rate(&s, a), rate(&s, b));
    assert_eq!(rate(&s, k1), rate(&s, k2));
    run(
        &mut s,
        CultureCommand::Rename {
            of: c(2),
            name: "Ganz anders".into(),
        },
    );
    assert_eq!(rate(&s, b), 30);
    // Institutions of the target raise the rate, of the source lower it.
    run(
        &mut s,
        CultureCommand::FoundInstitution {
            name: "Verein".into(),
            kind: InstitutionKind::Association,
            region: RegionId(1),
            of: 2,
            members: 200_000,
        },
    );
    assert_eq!(rate(&s, a), 30 * 120 / 100);
    assert_eq!(rate(&s, b), 30 * 90 / 100);
    assert_eq!(effective_rate(30, 200, 0, 0), effective_rate(30, 200, 0, 0));
    assert_eq!(effective_rate(1000, 1000, 0, 100), 1000);
    assert_eq!(effective_rate(10, 0, 1000, 0), 5);
}

#[test]
fn policy_and_religious_freedom() {
    let mut s = small();
    assert_eq!(
        rejected(
            &s,
            CultureCommand::SetFreedom {
                freedom: Freedom::StateChurch
            }
        ),
        4
    );
    run(
        &mut s,
        CultureCommand::SetStateReligion {
            religion: Some(ReligionId(1)),
        },
    );
    run(
        &mut s,
        CultureCommand::SetFreedom {
            freedom: Freedom::StateChurch,
        },
    );
    assert_eq!(
        rejected(&s, CultureCommand::SetStateReligion { religion: None }),
        4
    );
    let to_state = start(&mut s, ProcessKind::Conversion, 2, 1, 20);
    assert_eq!(s.rate_of(&s.processes[&to_state]), 30);
    run(
        &mut s,
        CultureCommand::SetFreedom {
            freedom: Freedom::Suppressed,
        },
    );
    assert_eq!(s.indicators().freedom, 100);
    assert_eq!(s.rate_of(&s.processes[&to_state]), 40);
    // Under suppression, other religions may not grow or open places of worship.
    assert_eq!(
        rejected(
            &s,
            CultureCommand::StartProcess {
                region: RegionId(1),
                kind: ProcessKind::Conversion,
                from: 1,
                to: 2,
                rate: 10,
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            CultureCommand::FoundInstitution {
                name: "Tempel".into(),
                kind: InstitutionKind::Worship,
                region: RegionId(1),
                of: 2,
                members: 10,
            }
        ),
        4
    );
    run(
        &mut s,
        CultureCommand::SetFreedom {
            freedom: Freedom::Free,
        },
    );
    start(&mut s, ProcessKind::Conversion, 1, 2, 10);
    // Official languages: integration and a bonus for learning them.
    assert_eq!(s.indicators().integration, 0);
    run(
        &mut s,
        CultureCommand::SetOfficial {
            language: LanguageId(2),
            official: true,
        },
    );
    assert_eq!(s.indicators().integration, 400);
    let learn = start(&mut s, ProcessKind::Acquisition, 0, 2, 20);
    assert_eq!(s.rate_of(&s.processes[&learn]), 25);
    run(
        &mut s,
        CultureCommand::SetOfficial {
            language: LanguageId(1),
            official: true,
        },
    );
    assert_eq!(s.policy.official, vec![LanguageId(1), LanguageId(2)]);
    assert_eq!(s.indicators().integration, 700);
    assert!(s.check().is_empty());
}

#[test]
fn realism_caps_rates_sandbox_allows_more() {
    let mut s = small();
    let too_fast = CultureCommand::StartProcess {
        region: RegionId(1),
        kind: ProcessKind::Assimilation,
        from: 1,
        to: 2,
        rate: 51,
    };
    assert_eq!(rejected(&s, too_fast.clone()), 4);
    run(
        &mut s,
        CultureCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    run(&mut s, too_fast);
    run(
        &mut s,
        CultureCommand::SetRate {
            process: ProcessId(1),
            rate: 1000,
        },
    );
    run(&mut s, CultureCommand::AdvanceYear { seed: 9 });
    // A full rate empties the source in one year and completes the process.
    let p = &s.processes[&ProcessId(1)];
    assert_eq!(p.status, ProcessStatus::Completed);
    assert_eq!(p.ended, Some(1901));
    assert_eq!(s.regions[&RegionId(1)].share(c(1)), 0);
    assert_eq!(s.regions[&RegionId(1)].share(c(2)), 1000);
    assert_eq!(
        rejected(
            &s,
            CultureCommand::StopProcess {
                process: ProcessId(1)
            }
        ),
        4
    );
    assert!(s.check().is_empty());
}

#[test]
fn processes_validate_and_stop() {
    let mut s = small();
    let bad = |kind, from, to| CultureCommand::StartProcess {
        region: RegionId(1),
        kind,
        from,
        to,
        rate: 10,
    };
    assert_eq!(rejected(&s, bad(ProcessKind::Assimilation, 1, 1)), 3);
    assert_eq!(rejected(&s, bad(ProcessKind::Assimilation, 1, 9)), 2);
    assert_eq!(rejected(&s, bad(ProcessKind::Assimilation, 0, 2)), 2);
    assert_eq!(rejected(&s, bad(ProcessKind::Acquisition, 1, 2)), 3);
    assert_eq!(rejected(&s, bad(ProcessKind::Shift, 2, 0)), 2);
    assert_eq!(
        rejected(
            &s,
            CultureCommand::StartProcess {
                region: RegionId(7),
                kind: ProcessKind::Shift,
                from: 1,
                to: 2,
                rate: 10
            }
        ),
        2
    );
    assert_eq!(
        rejected(
            &s,
            CultureCommand::StartProcess {
                region: RegionId(1),
                kind: ProcessKind::Shift,
                from: 1,
                to: 2,
                rate: 0
            }
        ),
        3
    );
    let p = start(&mut s, ProcessKind::Shift, 1, 2, 10);
    assert_eq!(rejected(&s, bad(ProcessKind::Shift, 1, 2)), 4);
    let ev = run(&mut s, CultureCommand::StopProcess { process: p });
    assert_eq!(
        ev,
        vec![CultureEvent::ProcessChanged {
            process: p,
            status: ProcessStatus::Stopped
        }]
    );
    let before = s.regions[&RegionId(1)].clone();
    run(&mut s, CultureCommand::AdvanceYear { seed: 2 });
    assert_eq!(
        s.regions[&RegionId(1)],
        before,
        "a stopped process moves nothing"
    );
    // A source nobody holds cannot be the start of a process.
    run(
        &mut s,
        CultureCommand::AddCulture {
            name: "Leer".into(),
            traditions: vec![],
        },
    );
    assert_eq!(rejected(&s, bad(ProcessKind::Assimilation, 3, 1)), 4);
    // But a new culture can be the target (ethnogenesis).
    start(&mut s, ProcessKind::Assimilation, 1, 3, 10);
    run(&mut s, CultureCommand::AdvanceYear { seed: 4 });
    assert!(s.regions[&RegionId(1)].share(c(3)) > 0);
}

#[test]
fn definitions_holidays_and_institutions() {
    let mut s = small();
    assert_eq!(
        rejected(&s, CultureCommand::AddLanguage { name: "A".into() }),
        4
    );
    assert_eq!(
        rejected(&s, CultureCommand::AddReligion { name: " ".into() }),
        3
    );
    run(
        &mut s,
        CultureCommand::AddTradition {
            culture: CultureId(1),
            name: "Tanz".into(),
        },
    );
    assert_eq!(
        rejected(
            &s,
            CultureCommand::AddTradition {
                culture: CultureId(1),
                name: "Tanz".into()
            }
        ),
        4
    );
    assert_eq!(
        s.cultures[&CultureId(1)].traditions,
        vec!["Tanz".to_string()]
    );
    let h = |name: &str, month, day, of| CultureCommand::AddHoliday {
        name: name.into(),
        month,
        day,
        of,
    };
    run(&mut s, h("Schalttag", 2, 29, Some(c(1))));
    assert_eq!(rejected(&s, h("Fehler", 2, 30, None)), 3);
    assert_eq!(rejected(&s, h("Fehler", 13, 1, None)), 3);
    assert_eq!(rejected(&s, h("Sprache", 1, 1, Some(l(1)))), 3);
    assert_eq!(rejected(&s, h("Weg", 1, 1, Some(r(9)))), 2);
    assert_eq!(rejected(&s, h("Schalttag", 3, 1, Some(c(1)))), 4);
    run(
        &mut s,
        CultureCommand::RemoveHoliday {
            holiday: HolidayId(1),
        },
    );
    assert!(s.holidays.is_empty());
    assert_eq!(
        rejected(
            &s,
            CultureCommand::FoundInstitution {
                name: "Zu groß".into(),
                kind: InstitutionKind::School,
                region: RegionId(1),
                of: 1,
                members: 2_000_000,
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            CultureCommand::FoundInstitution {
                name: "Schule".into(),
                kind: InstitutionKind::School,
                region: RegionId(1),
                of: 9,
                members: 1,
            }
        ),
        2
    );
    run(
        &mut s,
        CultureCommand::FoundInstitution {
            name: "Schule".into(),
            kind: InstitutionKind::School,
            region: RegionId(1),
            of: 1,
            members: 50_000,
        },
    );
    assert_eq!(s.support(RegionId(1), l(1)), 50);
    run(
        &mut s,
        CultureCommand::CloseInstitution {
            institution: InstitutionId(1),
        },
    );
    assert_eq!(s.support(RegionId(1), l(1)), 0);
    assert_eq!(
        rejected(
            &s,
            CultureCommand::SetMembers {
                institution: InstitutionId(1),
                members: 1
            }
        ),
        4
    );
    assert!(s.check().is_empty());
}

#[test]
fn year_moves_forward_only() {
    let mut s = seed_fixture();
    assert_eq!(rejected(&s, CultureCommand::SyncYear { year: 1900 }), 4);
    assert_eq!(rejected(&s, CultureCommand::SyncYear { year: 6000 }), 3);
    let shares = s.regions.clone();
    run(&mut s, CultureCommand::SyncYear { year: 2000 });
    assert_eq!(s.year, 2000);
    assert_eq!(s.regions, shares, "a sync moves no shares");
}

#[test]
fn encoding_and_save_round_trip() {
    let mut s = seed_fixture();
    for y in 0..3 {
        run(&mut s, CultureCommand::AdvanceYear { seed: y });
    }
    let mut enc = Encoder::new();
    s.encode(&mut enc);
    let bytes = enc.finish();
    let back = CultureState::decode(&mut Decoder::new(&bytes)).unwrap();
    assert_eq!(back, s);
    let sim = Simulation::<CultureDomain>::new(0, SimDate::new_year(1800).unwrap(), s.clone());
    let file = SaveFile::write(&sim);
    let loaded = SaveFile::load::<CultureDomain>(&file).unwrap();
    assert_eq!(loaded.state(), &s);
    for cmd in [
        CultureCommand::AdvanceYear { seed: 7 },
        CultureCommand::AddHoliday {
            name: "X".into(),
            month: 1,
            day: 2,
            of: Some(r(1)),
        },
        CultureCommand::SetStateReligion { religion: None },
    ] {
        let mut enc = Encoder::new();
        cmd.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(CultureCommand::decode(&mut Decoder::new(&b)).unwrap(), cmd);
    }
    assert_eq!(
        s.answer(&CultureQuery::Check),
        CultureAnswer::Check(Vec::new())
    );
}
