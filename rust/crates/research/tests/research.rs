//! F-26 research, inventions and knowledge transfer (#36).

use std::collections::BTreeMap;

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_research::*;

fn run(s: &mut ResearchState, c: ResearchCommand) -> Vec<ResearchEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
    s.apply(&c)
}

fn refused(s: &ResearchState, c: ResearchCommand) {
    assert!(s.validate(&c).is_err(), "{c:?} should be refused");
}

fn id(s: &ResearchState, key: &str) -> TechId {
    s.by_key(key).unwrap_or_else(|| panic!("{key}"))
}

fn advance(s: &mut ResearchState, years: u32) {
    for _ in 0..years {
        let seed = 0xA11 ^ s.year as u64;
        run(s, ResearchCommand::AdvanceYear { seed });
    }
}

fn institution(s: &mut ResearchState, name: &str, kind: InstitutionKind) -> InstitutionId {
    run(
        s,
        ResearchCommand::FoundInstitution {
            name: name.into(),
            kind,
        },
    );
    InstitutionId(s.next_institution - 1)
}

/// Knows `key` and everything it needs (as at the start of a game).
fn know(s: &mut ResearchState, key: &str) {
    let t = id(s, key);
    let pre = s.technologies[&t].prerequisites.clone();
    for p in pre {
        let k = s.technologies[&p].key.clone();
        know(s, &k);
    }
    s.known.insert(
        t,
        Known {
            year: s.year,
            source: Source::Start,
        },
    );
}

fn clean(s: &ResearchState) {
    assert_eq!(s.check(), Vec::<String>::new());
}

#[test]
fn catalogue_graph_has_no_cycles_and_follows_history() {
    let s = with_catalogue(1936);
    let order = check_graph(&s.technologies).expect("acyclic");
    assert_eq!(order.len(), s.technologies.len());
    assert_eq!(s.technologies.len(), CATALOGUE.len());
    let pos: BTreeMap<TechId, usize> = order.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    for t in s.technologies.values() {
        for p in &t.prerequisites {
            assert!(pos[p] < pos[&t.id], "{} after its prerequisite", t.key);
            // The historical path never needs a later invention.
            assert!(
                s.technologies[p].year <= t.year,
                "{} before {}",
                t.key,
                s.technologies[p].key
            );
        }
    }
    // From antiquity to the future, in all four fields.
    assert!(s.technologies.values().any(|t| t.year < -3000));
    assert!(s.technologies.values().any(|t| t.year > 2050));
    for f in Field::ALL {
        assert!(s.technologies.values().filter(|t| t.field == *f).count() >= 6);
    }
    // The mockup's technologies exist.
    assert!(s.by_key("ironworking").is_some() && s.by_key("steam_engine").is_some());
    clean(&s);
}

#[test]
fn cycles_and_unknown_prerequisites_are_refused() {
    let mut s = with_catalogue(1900);
    let writing = id(&s, "writing");
    let maths = id(&s, "mathematics");
    let printing = id(&s, "printing");
    // A hand-made cyclic graph is detected.
    let mut graph = s.technologies.clone();
    graph.get_mut(&writing).unwrap().prerequisites = vec![printing];
    match check_graph(&graph) {
        Err(GraphError::Cycle(c)) => assert!(c.contains(&writing) && c.contains(&printing)),
        other => panic!("{other:?}"),
    }
    graph.get_mut(&writing).unwrap().prerequisites = vec![TechId(999)];
    assert!(matches!(
        check_graph(&graph),
        Err(GraphError::UnknownPrerequisite {
            missing: TechId(999),
            ..
        })
    ));
    // Commands keep the graph acyclic.
    run(
        &mut s,
        ResearchCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    refused(
        &s,
        ResearchCommand::SetPrerequisites {
            tech: writing,
            prerequisites: vec![printing],
        },
    );
    refused(
        &s,
        ResearchCommand::SetPrerequisites {
            tech: writing,
            prerequisites: vec![writing],
        },
    );
    refused(
        &s,
        ResearchCommand::SetPrerequisites {
            tech: printing,
            prerequisites: vec![maths, maths],
        },
    );
    let add = |pre: Vec<TechId>| ResearchCommand::AddTechnology {
        key: "telescope".into(),
        name: "Fernrohr".into(),
        field: Field::Basics,
        year: 1608,
        cost: 500,
        prerequisites: pre,
        institution: None,
        patentable: true,
    };
    refused(&s, add(vec![TechId(999)]));
    run(&mut s, add(vec![maths]));
    refused(&s, add(vec![maths]));
    let telescope = id(&s, "telescope");
    // A new edge that closes no cycle is fine; the reverse edge is not.
    run(
        &mut s,
        ResearchCommand::SetPrerequisites {
            tech: telescope,
            prerequisites: vec![maths, printing],
        },
    );
    refused(
        &s,
        ResearchCommand::SetPrerequisites {
            tech: printing,
            prerequisites: vec![telescope],
        },
    );
    // Only in the sandbox.
    run(
        &mut s,
        ResearchCommand::SetMode {
            mode: Mode::Realism,
        },
    );
    refused(
        &s,
        ResearchCommand::SetPrerequisites {
            tech: telescope,
            prerequisites: vec![maths],
        },
    );
    clean(&s);
}

#[test]
fn unlock_only_with_prerequisites() {
    let mut s = with_catalogue(1900);
    know(&mut s, "steam_engine");
    let lab = institution(&mut s, "Labor", InstitutionKind::Workshop);
    let railway = id(&s, "railway");
    let automobile = id(&s, "automobile");
    assert_eq!(s.status(railway), Some(Status::Available));
    assert_eq!(s.status(automobile), Some(Status::Locked));
    assert!(!s.missing(automobile).is_empty());
    refused(
        &s,
        ResearchCommand::StartResearch {
            institution: lab,
            tech: automobile,
        },
    );
    // The sandbox grant and a licence need the prerequisites too.
    run(
        &mut s,
        ResearchCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    refused(&s, ResearchCommand::GrantTechnology { tech: automobile });
    run(&mut s, ResearchCommand::GrantTechnology { tech: railway });
    assert_eq!(s.known[&railway].source, Source::Grant);
    // Knowledge abroad does not spread over missing prerequisites.
    run(
        &mut s,
        ResearchCommand::AddForeign {
            name: "Ausland".into(),
            lead: 0,
        },
    );
    let f = ForeignId(1);
    let keys = [
        "writing",
        "wheel",
        "ironworking",
        "mathematics",
        "watermill",
        "paper",
        "blast_furnace",
        "printing",
        "science",
        "steam_engine",
        "steel",
        "chemistry",
        "automobile",
    ];
    for k in keys {
        let t = id(&s, k);
        if !s.foreign[&f].known.contains(&t) {
            run(
                &mut s,
                ResearchCommand::ForeignLearns {
                    foreign: f,
                    tech: t,
                },
            );
        }
    }
    refused(
        &s,
        ResearchCommand::ForeignLearns {
            foreign: f,
            tech: id(&s, "jet"),
        },
    );
    run(
        &mut s,
        ResearchCommand::SetMode {
            mode: Mode::Realism,
        },
    );
    advance(&mut s, 80);
    // Steel and chemistry come in first; the automobile only after them.
    let steel = s.known[&id(&s, "steel")].year;
    let chemistry = s.known[&id(&s, "chemistry")].year;
    let car = s.known[&automobile].year;
    assert!(car > steel && car > chemistry, "{steel} {chemistry} {car}");
    clean(&s);
}

#[test]
fn research_completes_and_is_patented() {
    let mut s = with_catalogue(1700);
    know(&mut s, "science");
    know(&mut s, "blast_furnace");
    let uni = institution(&mut s, "Universität", InstitutionKind::University);
    let steam = id(&s, "steam_engine");
    // Not early in 1712 or later; in 1700 it is 12 years early.
    assert_eq!(s.years_early(steam), 12);
    run(
        &mut s,
        ResearchCommand::StartResearch {
            institution: uni,
            tech: steam,
        },
    );
    assert_eq!(s.status(steam), Some(Status::Researching));
    let days = s.days_left(uni).unwrap();
    assert!(days > 365);
    // Another institution cannot research the same technology.
    let other = institution(&mut s, "Werkstatt", InstitutionKind::Workshop);
    refused(
        &s,
        ResearchCommand::StartResearch {
            institution: other,
            tech: steam,
        },
    );
    let mut years = 0;
    while !s.knows(steam) {
        advance(&mut s, 1);
        years += 1;
        assert!(years < 100);
        clean(&s);
    }
    assert_eq!(s.known[&steam].source, Source::Research);
    // Patented for 20 years.
    let p = s.patent_on(steam).cloned().expect("patent");
    assert_eq!(p.holder, None);
    assert_eq!(p.expires - p.granted + 1, PATENT_YEARS);
    assert!(s.institutions[&uni].project.is_none());
    advance(&mut s, PATENT_YEARS as u32);
    assert!(s.patent_on(steam).is_none());
    // A small institution cannot research what needs a larger one.
    let lab = id(&s, "chemistry");
    know(&mut s, "steel");
    assert_eq!(
        s.research_blocker(other, lab).as_deref(),
        Some("institution too small")
    );
    clean(&s);
}

#[test]
fn no_patents_before_1474_in_realism() {
    let mut s = with_catalogue(1300);
    know(&mut s, "paper");
    know(&mut s, "ironworking");
    let w = institution(&mut s, "Werkstatt", InstitutionKind::Workshop);
    let printing = id(&s, "printing");
    run(
        &mut s,
        ResearchCommand::StartResearch {
            institution: w,
            tech: printing,
        },
    );
    while !s.knows(printing) {
        advance(&mut s, 1);
    }
    assert!(s.year < PATENT_SINCE);
    assert!(s.patents.is_empty());
    clean(&s);
}

#[test]
fn alternative_history_allows_early_invention() {
    // The steam engine in 1400: prerequisites and a university exist.
    let mut s = with_catalogue(1400);
    know(&mut s, "science");
    know(&mut s, "blast_furnace");
    let uni = institution(&mut s, "Universität", InstitutionKind::University);
    let steam = id(&s, "steam_engine");
    assert_eq!(s.years_early(steam), 312);
    let normal = s.technologies[&steam].cost;
    let cost = s.cost_now(steam);
    assert!(cost > normal * 2 && cost <= normal * 4, "{cost}");
    run(
        &mut s,
        ResearchCommand::StartResearch {
            institution: uni,
            tech: steam,
        },
    );
    while !s.knows(steam) {
        advance(&mut s, 1);
        assert!(s.year < 1712, "invented early");
    }
    assert!(s.log.iter().any(|l| l.text.contains("vor der Geschichte")));
    // Without the conditions it stays locked even in the sandbox.
    let mut t = with_catalogue(1400);
    run(
        &mut t,
        ResearchCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    refused(
        &t,
        ResearchCommand::GrantTechnology {
            tech: id(&t, "steam_engine"),
        },
    );
    // The sandbox has no early surcharge.
    know(&mut t, "science");
    know(&mut t, "blast_furnace");
    assert_eq!(t.cost_now(steam), t.technologies[&steam].cost);
    clean(&s);
    clean(&t);
}

#[test]
fn institutions_follow_knowledge() {
    let mut s = with_catalogue(1000);
    refused(
        &s,
        ResearchCommand::FoundInstitution {
            name: "Universität".into(),
            kind: InstitutionKind::University,
        },
    );
    know(&mut s, "writing");
    let uni = institution(&mut s, "Universität", InstitutionKind::University);
    refused(
        &s,
        ResearchCommand::FoundInstitution {
            name: "Labor".into(),
            kind: InstitutionKind::IndustrialLab,
        },
    );
    // An academy only with printing, a lab only with electricity.
    know(&mut s, "electricity");
    institution(&mut s, "Labor", InstitutionKind::IndustrialLab);
    // More points with a larger institution, budget and education.
    let low = s.points_of(InstitutionKind::University);
    run(&mut s, ResearchCommand::SetBudget { level: 1500 });
    run(&mut s, ResearchCommand::SetEducation { level: 900 });
    assert!(s.points_of(InstitutionKind::University) > low);
    assert!(s.points_of(InstitutionKind::IndustrialLab) > s.points_of(InstitutionKind::University));
    refused(&s, ResearchCommand::SetBudget { level: 2001 });
    refused(&s, ResearchCommand::SetEducation { level: 1001 });
    run(
        &mut s,
        ResearchCommand::CloseInstitution { institution: uni },
    );
    refused(&s, ResearchCommand::CancelResearch { institution: uni });
    // The sandbox may found anything.
    let mut t = with_catalogue(1000);
    run(
        &mut t,
        ResearchCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    institution(&mut t, "Zentrum", InstitutionKind::ResearchCentre);
    clean(&s);
    clean(&t);
}

#[test]
fn knowledge_spreads_and_patents_slow_it() {
    let base = || {
        let mut s = with_catalogue(1850);
        know(&mut s, "steam_engine");
        for (name, lead) in [("A", 0), ("B", 0)] {
            run(
                &mut s,
                ResearchCommand::AddForeign {
                    name: name.into(),
                    lead,
                },
            );
        }
        s
    };
    let railway = |s: &ResearchState| id(s, "railway");
    let teach = |s: &mut ResearchState, f: u32| {
        let t = railway(s);
        let pre: Vec<TechId> = [
            "writing",
            "wheel",
            "ironworking",
            "mathematics",
            "watermill",
            "paper",
            "blast_furnace",
            "printing",
            "science",
            "steam_engine",
        ]
        .iter()
        .map(|k| id(s, k))
        .collect();
        let known = &mut s.foreign.get_mut(&ForeignId(f)).unwrap().known;
        known.extend(pre);
        run(
            s,
            ResearchCommand::ForeignLearns {
                foreign: ForeignId(f),
                tech: t,
            },
        );
    };
    // Free knowledge from two states.
    let mut open = base();
    open.patents.clear();
    teach(&mut open, 1);
    open.patents.clear();
    teach(&mut open, 2);
    open.patents.clear();
    // Patented by the first state that learned it.
    let mut patented = base();
    teach(&mut patented, 1);
    teach(&mut patented, 2);
    let p = patented
        .patent_on(railway(&patented))
        .cloned()
        .expect("foreign patent");
    assert_eq!(p.holder, Some(ForeignId(1)));
    let years = |s: &mut ResearchState| {
        let t = railway(s);
        let mut n = 0;
        while !s.knows(t) {
            run(s, ResearchCommand::AdvanceYear { seed: n });
            n += 1;
            assert!(n < 50);
        }
        assert_eq!(s.known[&t].source, Source::Transfer);
        n
    };
    let fast = years(&mut open);
    let slow = years(&mut patented);
    assert!(slow > fast, "{fast} {slow}");
    // A licence gives it at once.
    let mut licence = base();
    teach(&mut licence, 1);
    let t = railway(&licence);
    run(&mut licence, ResearchCommand::BuyLicence { tech: t });
    assert_eq!(licence.known[&t].source, Source::Licence);
    assert!(licence.licences > 0);
    refused(
        &licence,
        ResearchCommand::BuyLicence {
            tech: id(&licence, "steel"),
        },
    );
    // Knowledge abroad makes own research cheaper.
    let mut cheap = base();
    let before = cheap.cost_now(railway(&cheap));
    teach(&mut cheap, 1);
    assert!(cheap.cost_now(railway(&cheap)) < before);
    clean(&open);
    clean(&patented);
}

#[test]
fn own_patents_earn_licence_fees() {
    let mut s = with_catalogue(1830);
    know(&mut s, "railway");
    let t = id(&s, "railway");
    s.patents.push(Patent {
        id: PatentId(1),
        tech: t,
        holder: None,
        granted: 1825,
        expires: 1825 + PATENT_YEARS - 1,
    });
    s.next_patent = 2;
    run(
        &mut s,
        ResearchCommand::AddForeign {
            name: "Nachbar".into(),
            lead: 0,
        },
    );
    // A new state catches up a few technologies a year.
    advance(&mut s, 8);
    assert!(s.foreign[&ForeignId(1)].known.contains(&t));
    assert!(s.royalties > 0);
    clean(&s);
}

#[test]
fn fixture_is_consistent_in_every_epoch() {
    for year in [-3000, 476, 1000, 1500, 1830, 1936, 2000, 2100] {
        let s = seed_fixture_at(year);
        assert_eq!(s.year, year);
        clean(&s);
        assert_eq!(s.institutions.len(), 3, "{year}");
        assert_eq!(s.foreign.len(), 3);
        let i = s.indicators();
        // Every institution is busy unless nothing is left to research.
        assert!(i.active >= 1 || i.known == i.total, "{year}: no project");
        assert!(i.known >= 1 || year < -3000);
        // The historical path is known up to the year before.
        for t in s.technologies.values() {
            if t.year < year - 1 {
                assert!(s.knows(t.id), "{year}: {}", t.key);
            }
        }
    }
    let s = seed_fixture();
    // Mockup: three research slots, an active industrial project.
    let i = s.indicators();
    assert_eq!(i.slots, 3);
    assert!(i.own_patents > 0 && i.foreign_patents > 0, "{i:?}");
    assert!(s.institutions.values().any(|i| {
        i.project
            .is_some_and(|p| s.technologies[&p.tech].field == Field::Industry)
    }));
    // In 476 the projects are early inventions.
    let early = seed_fixture_at(476);
    assert!(
        early
            .institutions
            .values()
            .filter_map(|i| i.project)
            .all(|p| early.years_early(p.tech) > 0)
    );
    assert_eq!(seed_fixture_at(1936), seed_fixture_at(1936));
}

#[test]
fn long_run_keeps_invariants() {
    let mut s = seed_fixture_at(1800);
    for _ in 0..150 {
        // Keep every institution busy.
        let idle: Vec<InstitutionId> = s
            .institutions
            .values()
            .filter(|i| i.project.is_none())
            .map(|i| i.id)
            .collect();
        for inst in idle {
            let next = s
                .technologies
                .keys()
                .copied()
                .find(|t| s.research_blocker(inst, *t).is_none());
            if let Some(tech) = next {
                run(
                    &mut s,
                    ResearchCommand::StartResearch {
                        institution: inst,
                        tech,
                    },
                );
            }
        }
        advance(&mut s, 1);
        clean(&s);
    }
    assert!(s.known.len() > seed_fixture_at(1800).known.len() + 10);
    assert!(s.history.len() > 100);
    assert!(s.patents.iter().any(|p| !p.active(s.year)));
}

#[test]
fn simulation_is_deterministic() {
    let mut a = seed_fixture();
    let mut b = seed_fixture();
    advance(&mut a, 10);
    advance(&mut b, 10);
    assert_eq!(a, b);
    let mut c = seed_fixture();
    for n in 0..10 {
        run(&mut c, ResearchCommand::AdvanceYear { seed: 99 + n });
    }
    assert_eq!(c.check(), Vec::<String>::new());
}

#[test]
fn validation_and_save() {
    let mut s = seed_fixture();
    refused(
        &s,
        ResearchCommand::SetMode {
            mode: Mode::Realism,
        },
    );
    refused(
        &s,
        ResearchCommand::FoundInstitution {
            name: " ".into(),
            kind: InstitutionKind::Workshop,
        },
    );
    refused(
        &s,
        ResearchCommand::StartResearch {
            institution: InstitutionId(99),
            tech: TechId(1),
        },
    );
    refused(&s, ResearchCommand::GrantTechnology { tech: TechId(1) });
    refused(&s, ResearchCommand::SyncYear { year: 1900 });
    refused(
        &s,
        ResearchCommand::AddForeign {
            name: "X".into(),
            lead: 900,
        },
    );
    while s.institutions.len() < MAX_INSTITUTIONS {
        institution(&mut s, "Werkstatt", InstitutionKind::Workshop);
    }
    refused(
        &s,
        ResearchCommand::FoundInstitution {
            name: "Zu viel".into(),
            kind: InstitutionKind::Workshop,
        },
    );
    advance(&mut s, 2);
    run(&mut s, ResearchCommand::SyncYear { year: 1950 });
    let mut enc = Encoder::new();
    s.encode(&mut enc);
    let bytes = enc.finish();
    assert_eq!(ResearchState::decode(&mut Decoder::new(&bytes)).unwrap(), s);
    let sim = Simulation::<ResearchDomain>::new(0, SimDate::new_year(1936).unwrap(), s.clone());
    let file = SaveFile::write(&sim);
    assert_eq!(SaveFile::load::<ResearchDomain>(&file).unwrap().state(), &s);
    for cmd in [
        ResearchCommand::AdvanceYear { seed: 7 },
        ResearchCommand::AddTechnology {
            key: "k".into(),
            name: "n".into(),
            field: Field::Medicine,
            year: -40,
            cost: 9,
            prerequisites: vec![TechId(1), TechId(2)],
            institution: Some(InstitutionKind::Academy),
            patentable: true,
        },
        ResearchCommand::SetPrerequisites {
            tech: TechId(3),
            prerequisites: vec![],
        },
    ] {
        let mut enc = Encoder::new();
        cmd.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(ResearchCommand::decode(&mut Decoder::new(&b)).unwrap(), cmd);
    }
    for e in [
        ResearchEvent::SettingsChanged,
        ResearchEvent::TechnologyLearned {
            tech: TechId(4),
            source: Source::Licence,
        },
    ] {
        let mut enc = Encoder::new();
        e.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(ResearchEvent::decode(&mut Decoder::new(&b)).unwrap(), e);
    }
    assert_eq!(
        s.answer(&ResearchQuery::Check),
        ResearchAnswer::Check(Vec::new())
    );
    assert!(matches!(
        s.answer(&ResearchQuery::Status { tech: TechId(1) }),
        ResearchAnswer::Status(Some(Status::Known))
    ));
}
