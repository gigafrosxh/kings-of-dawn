use std::collections::BTreeSet;

use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};
use kod_person::*;

fn draft(name: &str, birth: Year) -> PersonDraft {
    PersonDraft {
        name: name.into(),
        birth,
        origin: Some(1),
        portrait: 7,
        education: Education::University,
        profession: Profession::Politician,
        skills: Skills {
            administration: 60,
            diplomacy: 50,
            military: 20,
            economy: 40,
            science: 30,
        },
        charisma: 64,
        loyalty: 78,
        traits: [Trait::Honest, Trait::Cautious].into(),
        beliefs: [Belief::Republican].into(),
        source: SourceStatus::Fictional,
    }
}

fn create(s: &mut PersonState, name: &str, birth: Year) -> PersonId {
    match &s
        .execute(&PersonCommand::Create(draft(name, birth)))
        .unwrap()[0]
    {
        PersonEvent::Created(ids) => ids[0],
        e => panic!("{e:?}"),
    }
}

fn office(s: &mut PersonState, polity: PolityRef, kind: OfficeKind, seats: u8) -> OfficeId {
    match s
        .execute(&PersonCommand::CreateOffice {
            polity,
            kind,
            title: format!("{kind:?}"),
            seats,
        })
        .unwrap()[0]
    {
        PersonEvent::OfficeCreated(id) => id,
        ref e => panic!("{e:?}"),
    }
}

fn appoint(
    s: &mut PersonState,
    office: OfficeId,
    person: PersonId,
    year: Year,
) -> Result<(), CommandError> {
    s.execute(&PersonCommand::Appoint {
        office,
        person,
        year,
    })
    .map(|_| ())
}

#[test]
fn dead_persons_cannot_take_office() {
    let mut s = PersonState::new();
    let p = create(&mut s, "Alma Steiner", 1872);
    let ruler = office(&mut s, 1, OfficeKind::Ruler, 1);
    let minister = office(&mut s, 1, OfficeKind::Minister, 5);
    appoint(&mut s, ruler, p, 1928).unwrap();
    s.execute(&PersonCommand::Die(p, 1956)).unwrap();
    // Death ends every office and closes the career.
    assert!(s.holders(ruler).is_empty());
    assert_eq!(s.careers[&p][0].to, Some(1956));
    assert!(matches!(
        appoint(&mut s, minister, p, 1960),
        Err(CommandError::Conflict(_))
    ));
    assert!(
        matches!(
            appoint(&mut s, minister, p, 1950),
            Err(CommandError::Conflict(_))
        ),
        "dead person, even before death year"
    );
    assert!(
        s.execute(&PersonCommand::Die(p, 1957)).is_err(),
        "already dead"
    );
    assert!(s.check().is_empty());
}

#[test]
fn unborn_and_underage_persons_cannot_take_office() {
    let mut s = PersonState::new();
    let p = create(&mut s, "Jorin Feldner", 1920);
    let o = office(&mut s, 1, OfficeKind::Official, 3);
    assert!(appoint(&mut s, o, p, 1910).is_err(), "not born");
    assert!(appoint(&mut s, o, p, 1935).is_err(), "15 years old");
    appoint(&mut s, o, p, 1936).unwrap();
    // Moving the birth so the appointment becomes invalid is rejected.
    assert!(
        s.execute(&PersonCommand::Edit(p, draft("Jorin Feldner", 1925)))
            .is_err()
    );
    s.execute(&PersonCommand::Edit(p, draft("Jorin Feldner-Rau", 1919)))
        .unwrap();
    assert!(s.check().is_empty());
}

#[test]
fn appointment_respects_seats_and_office_rules() {
    let mut s = PersonState::new();
    let a = create(&mut s, "Alma Steiner", 1872);
    let b = create(&mut s, "Bern Holzer", 1880);
    let c = create(&mut s, "Cleora Lindau", 1890);
    let ruler = office(&mut s, 1, OfficeKind::Ruler, 1);
    let ruler2 = office(&mut s, 2, OfficeKind::Ruler, 1);
    let court = office(&mut s, 1, OfficeKind::Judge, 2);
    let cabinet = office(&mut s, 1, OfficeKind::Minister, 1);

    // One ruler office per polity, with exactly one seat.
    assert!(
        s.execute(&PersonCommand::CreateOffice {
            polity: 1,
            kind: OfficeKind::Ruler,
            title: "Zweiter".into(),
            seats: 1
        })
        .is_err()
    );
    assert!(
        s.execute(&PersonCommand::CreateOffice {
            polity: 3,
            kind: OfficeKind::Ruler,
            title: "Doppelspitze".into(),
            seats: 2
        })
        .is_err()
    );

    appoint(&mut s, ruler, a, 1928).unwrap();
    assert!(appoint(&mut s, ruler, b, 1928).is_err(), "seat taken");
    assert!(appoint(&mut s, ruler, a, 1929).is_err(), "already holds it");
    assert!(
        appoint(&mut s, ruler2, a, 1930).is_err(),
        "rules one polity only"
    );
    assert!(
        appoint(&mut s, court, a, 1930).is_err(),
        "ruler may not be judge"
    );

    appoint(&mut s, cabinet, b, 1930).unwrap();
    assert!(appoint(&mut s, cabinet, c, 1930).is_err(), "one seat");
    assert!(
        appoint(&mut s, court, b, 1931).is_err(),
        "minister may not be judge"
    );
    appoint(&mut s, court, c, 1931).unwrap();
    assert!(
        appoint(&mut s, ruler2, c, 1932).is_ok(),
        "judge of polity 1 may rule polity 2"
    );

    s.execute(&PersonCommand::Dismiss {
        office: cabinet,
        person: b,
        year: 1932,
    })
    .unwrap();
    assert!(
        s.execute(&PersonCommand::Dismiss {
            office: cabinet,
            person: b,
            year: 1933
        })
        .is_err()
    );
    appoint(&mut s, court, b, 1933).unwrap();
    assert!(
        s.execute(&PersonCommand::RemoveOffice(court)).is_err(),
        "occupied"
    );
    assert!(
        s.execute(&PersonCommand::Remove(b)).is_err(),
        "holds office"
    );
    assert_eq!(s.careers[&b].len(), 2);
    assert_eq!(s.careers[&b][0].to, Some(1932));
    assert!(s.check().is_empty());
}

#[test]
fn historical_persons_carry_their_source() {
    let mut s = PersonState::new();
    let mut d = draft("Historische Person", 1872);
    d.source = SourceStatus::Historical {
        source: String::new(),
        record: "x".into(),
    };
    assert!(matches!(
        s.execute(&PersonCommand::Create(d.clone())),
        Err(CommandError::InvalidArgument(_))
    ));
    d.source = SourceStatus::Historical {
        source: "Quelle".into(),
        record: " ".into(),
    };
    assert!(s.execute(&PersonCommand::Create(d.clone())).is_err());
    d.source = SourceStatus::Historical {
        source: "Beispielquelle, Band 1".into(),
        record: "S. 12".into(),
    };
    s.execute(&PersonCommand::Create(d)).unwrap();
    assert!(s.check().is_empty());
}

#[test]
fn attributes_are_validated() {
    let mut s = PersonState::new();
    let mut d = draft("Name", 1900);
    d.charisma = 101;
    assert!(s.execute(&PersonCommand::Create(d)).is_err());
    let mut d = draft("Name", 1900);
    d.traits = [Trait::Honest, Trait::Corrupt].into();
    assert!(s.execute(&PersonCommand::Create(d)).is_err());
    let mut d = draft("Name", 1900);
    d.beliefs = [Belief::Monarchist, Belief::Republican].into();
    assert!(s.execute(&PersonCommand::Create(d)).is_err());
    assert!(
        s.execute(&PersonCommand::Create(draft(" Name", 1900)))
            .is_err()
    );
    assert!(
        s.execute(&PersonCommand::Create(draft("Name", 9000)))
            .is_err()
    );
}

#[test]
fn relationships_have_no_cycles() {
    let mut s = PersonState::new();
    let g = create(&mut s, "Großmutter", 1850);
    let m = create(&mut s, "Mutter", 1875);
    let k = create(&mut s, "Kind", 1900);
    let rel = |a, b, kind| PersonCommand::Relate(Relationship { a, b, kind });
    s.execute(&rel(g, m, RelationKind::Parent)).unwrap();
    s.execute(&rel(m, k, RelationKind::Parent)).unwrap();
    assert!(
        s.execute(&rel(k, g, RelationKind::Parent)).is_err(),
        "younger"
    );
    assert!(s.execute(&rel(k, k, RelationKind::Friend)).is_err(), "self");
    s.execute(&rel(k, g, RelationKind::Rival)).unwrap();
    assert!(
        s.relations.contains_key(&(g, k)),
        "symmetric kinds normalised"
    );
    // Birth edit that would make the child older than its parent is rejected.
    assert!(
        s.execute(&PersonCommand::Edit(m, draft("Mutter", 1905)))
            .is_err()
    );
    s.execute(&PersonCommand::Unrelate(k, g)).unwrap();
    s.execute(&PersonCommand::Remove(k)).unwrap();
    assert!(!s.relations.keys().any(|(a, b)| *a == k || *b == k));
    assert!(s.check().is_empty());
}

#[test]
fn parent_cycle_rejected_even_with_valid_birth_order() {
    let mut s = PersonState::new();
    let a = create(&mut s, "A", 1800);
    let b = create(&mut s, "B", 1820);
    s.execute(&PersonCommand::Relate(Relationship {
        a,
        b,
        kind: RelationKind::Parent,
    }))
    .unwrap();
    // b -> a would be younger-to-older and is rejected by the birth rule;
    // the ancestor walk covers the remaining case of a corrupt state.
    assert!(
        s.execute(&PersonCommand::Relate(Relationship {
            a: b,
            b: a,
            kind: RelationKind::Parent
        }))
        .is_err()
    );
}

#[test]
fn generator_is_deterministic_and_fictional() {
    let cmd = PersonCommand::Generate {
        seed: 42,
        origin: Some(3),
        year: 1936,
        count: 20,
    };
    let mut a = PersonState::new();
    let mut b = PersonState::new();
    a.execute(&cmd).unwrap();
    b.execute(&cmd).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.persons.len(), 20);
    let names: BTreeSet<_> = a.persons.values().map(|p| p.data.name.clone()).collect();
    assert!(names.len() > 10, "varied names");
    for p in a.persons.values() {
        assert_eq!(p.data.source, SourceStatus::Fictional);
        assert!(p.alive_in(1936) && p.age_in(1936) >= 20);
        assert_eq!(p.data.origin, Some(3));
    }
    assert!(a.check().is_empty());
    assert!(
        a.execute(&PersonCommand::Generate {
            seed: 1,
            origin: None,
            year: 1936,
            count: 0
        })
        .is_err()
    );
    assert!(
        a.execute(&PersonCommand::Generate {
            seed: 1,
            origin: None,
            year: 1936,
            count: 51
        })
        .is_err()
    );
}

#[test]
fn state_and_commands_round_trip() {
    let mut s = PersonState::new();
    let p = create(&mut s, "Alma Steiner", 1872);
    let q = create(&mut s, "Bern Holzer", 1880);
    let o = office(&mut s, 1, OfficeKind::Ruler, 1);
    appoint(&mut s, o, p, 1928).unwrap();
    s.execute(&PersonCommand::Relate(Relationship {
        a: q,
        b: p,
        kind: RelationKind::Spouse,
    }))
    .unwrap();
    s.execute(&PersonCommand::Generate {
        seed: 9,
        origin: None,
        year: 1900,
        count: 3,
    })
    .unwrap();
    let mut e = Encoder::new();
    e.put(&s);
    let raw = e.finish();
    let mut d = Decoder::new(&raw);
    assert_eq!(PersonState::decode(&mut d).unwrap(), s);
    d.finish().unwrap();

    let cmds = vec![
        PersonCommand::Create(draft("X", 1)),
        PersonCommand::Edit(p, draft("Y", -50)),
        PersonCommand::Die(p, 1956),
        PersonCommand::Remove(q),
        PersonCommand::Generate {
            seed: 5,
            origin: Some(2),
            year: 1500,
            count: 4,
        },
        PersonCommand::CreateOffice {
            polity: 4,
            kind: OfficeKind::Researcher,
            title: "Akademie".into(),
            seats: 9,
        },
        PersonCommand::RemoveOffice(o),
        PersonCommand::Appoint {
            office: o,
            person: p,
            year: 3,
        },
        PersonCommand::Dismiss {
            office: o,
            person: p,
            year: 4,
        },
        PersonCommand::Relate(Relationship {
            a: p,
            b: q,
            kind: RelationKind::Mentor,
        }),
        PersonCommand::Unrelate(p, q),
    ];
    for c in cmds {
        let mut e = Encoder::new();
        c.encode(&mut e);
        let raw = e.finish();
        assert_eq!(PersonCommand::decode(&mut Decoder::new(&raw)).unwrap(), c);
    }
}

#[test]
fn portraits_are_deterministic_and_varied() {
    let a = render_portrait(7, 64, 80).unwrap();
    assert_eq!(a.len(), 64 * 80 * 4);
    assert_eq!(a, render_portrait(7, 64, 80).unwrap());
    let distinct: BTreeSet<Vec<u8>> = (0..12)
        .map(|s| render_portrait(s, 32, 40).unwrap())
        .collect();
    assert!(distinct.len() >= 10, "seeds give different faces");
    assert!(render_portrait(1, 0, 10).is_none());
    assert!(render_portrait(1, 10, MAX_PORTRAIT_EDGE + 1).is_none());
    if let Ok(dir) = std::env::var("KOD_PORTRAIT_DUMP") {
        for s in 0..8u32 {
            let px = render_portrait(s, 120, 150).unwrap();
            let mut ppm = b"P6 120 150 255\n".to_vec();
            for c in px.chunks(4) {
                ppm.extend_from_slice(&c[..3]);
            }
            std::fs::write(format!("{dir}/p{s}.ppm"), ppm).unwrap();
        }
    }
}
