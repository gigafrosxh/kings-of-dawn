use kod_core::{Decode, Decoder, Encode, Encoder};
use kod_polity::*;

fn found(s: &mut PolityState, name: &str, territory: Vec<TerritoryId>) -> PolityId {
    match s
        .execute(&PolityCommand::Found {
            name: name.into(),
            form: GovernmentForm::Republic,
            color: 0x3366AA,
            territory,
            exile: false,
        })
        .unwrap()[0]
    {
        PolityEvent::Founded(id) => id,
        ref e => panic!("{e:?}"),
    }
}

#[test]
fn founding_needs_territory_or_explicit_exile() {
    let mut s = PolityState::new(1..=10);
    let base = |territory: Vec<TerritoryId>, exile| PolityCommand::Found {
        name: "Nordland".into(),
        form: GovernmentForm::Monarchy,
        color: 0xAA0000,
        territory,
        exile,
    };
    assert!(s.execute(&base(vec![], false)).is_err());
    assert!(s.execute(&base(vec![1], true)).is_err());
    assert!(s.execute(&base(vec![99], false)).is_err());
    let exile = match s.execute(&base(vec![], true)).unwrap()[0] {
        PolityEvent::Founded(id) => id,
        _ => unreachable!(),
    };
    assert_eq!(s.polities[&exile].status, Status::Exile);
    let a = found(&mut s, "Westmark", vec![1, 2]);
    assert!(
        s.execute(&base(vec![2, 3], false)).is_err(),
        "owned territory"
    );
    assert_eq!(s.polities[&a].status, Status::Sovereign);
    assert!(s.check().is_empty());
}

#[test]
fn founding_and_secession_cannot_allocate_the_reserved_polity_id() {
    let mut s = PolityState::new(1..=3);
    s.next_id = u32::MAX - 1;
    let from = found(&mut s, "Nordland", vec![1, 2]);
    assert_eq!(from.0, u32::MAX - 1);
    let before = s.clone();
    for command in [
        PolityCommand::Found {
            name: "Westmark".into(),
            form: GovernmentForm::Republic,
            color: 0,
            territory: vec![3],
            exile: false,
        },
        PolityCommand::Secede {
            from,
            territory: vec![1],
            name: "Südmark".into(),
            form: GovernmentForm::Republic,
            color: 0,
        },
    ] {
        assert_eq!(
            s.execute(&command),
            Err(kod_core::CommandError::Conflict(
                "no polity ids left".into()
            ))
        );
        assert_eq!(s, before);
    }
}

#[test]
fn merge_balances_assets_and_debts() {
    let mut s = PolityState::new(1..=10);
    let a = found(&mut s, "Alpha", vec![1, 2]);
    let b = found(&mut s, "Beta", vec![3]);
    let c = found(&mut s, "Gamma", vec![4]);
    s.execute(&PolityCommand::SetFinances(a, 1_000, 400))
        .unwrap();
    s.execute(&PolityCommand::SetFinances(b, 250, 900)).unwrap();
    s.execute(&PolityCommand::SetRelation {
        subject: c,
        overlord: b,
        kind: RelationKind::Vassal,
    })
    .unwrap();
    let (net_before, assets_before) = (1_000 - 400 + 250 - 900, 1_250);
    s.execute(&PolityCommand::Merge { from: b, into: a })
        .unwrap();
    let pa = &s.polities[&a];
    assert_eq!((pa.assets, pa.debts), (assets_before, 1_300));
    assert_eq!(pa.assets - pa.debts, net_before);
    assert_eq!(s.polities[&b].status, Status::Dissolved);
    assert_eq!((s.polities[&b].assets, s.polities[&b].debts), (0, 0));
    assert_eq!(s.territory_of(a), vec![1, 2, 3]);
    assert_eq!(
        s.relations[&c],
        (a, RelationKind::Vassal),
        "subjects move to the receiver"
    );
    s.execute(&PolityCommand::SetFinances(a, i64::MAX, 0))
        .unwrap();
    s.execute(&PolityCommand::SetFinances(c, 1, 0)).unwrap();
    assert!(
        s.execute(&PolityCommand::Merge { from: c, into: a })
            .is_err(),
        "overflow is rejected"
    );
    assert!(s.check().is_empty());
}

#[test]
fn possession_and_recognition_are_independent() {
    let mut s = PolityState::new(1..=10);
    let a = found(&mut s, "Alpha", vec![1, 2]);
    let b = found(&mut s, "Beta", vec![3]);
    s.execute(&PolityCommand::Recognize {
        by: a,
        of: b,
        recognized: true,
    })
    .unwrap();
    s.execute(&PolityCommand::Transfer {
        territory: vec![2],
        to: b,
    })
    .unwrap();
    assert!(
        s.recognitions.contains(&(a, b)),
        "transfer keeps recognition"
    );
    s.execute(&PolityCommand::Recognize {
        by: a,
        of: b,
        recognized: false,
    })
    .unwrap();
    assert_eq!(
        s.territory_of(b),
        vec![2, 3],
        "withdrawing recognition keeps possession"
    );
    // Losing all territory turns a polity into an exile polity.
    s.execute(&PolityCommand::Transfer {
        territory: vec![1],
        to: b,
    })
    .unwrap();
    assert_eq!(s.polities[&a].status, Status::Exile);
    assert!(s.check().is_empty());
}

#[test]
fn secession_seats_identity_and_relations() {
    let mut s = PolityState::new(1..=10);
    let a = found(&mut s, "Alpha", vec![1, 2, 3]);
    s.execute(&PolityCommand::SetSeats {
        polity: a,
        capital: Some(3),
        seat: Some(1),
    })
    .unwrap();
    assert!(
        s.execute(&PolityCommand::SetSeats {
            polity: a,
            capital: Some(9),
            seat: None
        })
        .is_err()
    );
    assert!(
        s.execute(&PolityCommand::Secede {
            from: a,
            territory: vec![1, 2, 3],
            name: "Neu".into(),
            form: GovernmentForm::Republic,
            color: 1
        })
        .is_err()
    );
    let n = match s
        .execute(&PolityCommand::Secede {
            from: a,
            territory: vec![3],
            name: "Ostland".into(),
            form: GovernmentForm::Republic,
            color: 0x00AA00,
        })
        .unwrap()[0]
    {
        PolityEvent::Founded(id) => id,
        _ => unreachable!(),
    };
    assert_eq!(
        s.polities[&a].capital, None,
        "capital seceded with its territory"
    );
    assert_eq!(s.polities[&a].seat, Some(1));
    s.execute(&PolityCommand::SetRelation {
        subject: n,
        overlord: a,
        kind: RelationKind::Protectorate,
    })
    .unwrap();
    assert!(
        s.execute(&PolityCommand::SetRelation {
            subject: a,
            overlord: n,
            kind: RelationKind::Colony
        })
        .is_err(),
        "cycle"
    );
    assert!(
        s.execute(&PolityCommand::Dissolve(a)).is_err(),
        "release subjects first"
    );
    let identity = NationalIdentity {
        languages: vec!["Deutsch".into()],
        holidays: vec![Holiday {
            month: 5,
            day: 1,
            name: "Tag der Arbeit".into(),
        }],
        anthem: Some("Hymne".into()),
    };
    s.execute(&PolityCommand::SetIdentity(n, identity.clone()))
        .unwrap();
    let bad = NationalIdentity {
        holidays: vec![Holiday {
            month: 2,
            day: 30,
            name: "X".into(),
        }],
        ..identity
    };
    assert!(s.execute(&PolityCommand::SetIdentity(n, bad)).is_err());
    s.execute(&PolityCommand::ClearRelation(n)).unwrap();
    s.execute(&PolityCommand::Dissolve(a)).unwrap();
    assert!(s.territory_of(a).is_empty());
    assert!(
        s.execute(&PolityCommand::Rename(a, "Zombie".into()))
            .is_err(),
        "dissolved"
    );
    assert!(s.check().is_empty());
}

#[test]
fn rejected_commands_leave_state_unchanged_and_encoding_roundtrips() {
    let mut s = PolityState::new(1..=4);
    let a = found(&mut s, "Alpha", vec![1]);
    s.execute(&PolityCommand::RegisterTerritories(vec![4, 5]))
        .unwrap();
    assert!(s.territories.contains(&5));
    let before = s.clone();
    for c in [
        PolityCommand::Rename(a, " ".into()),
        PolityCommand::SetForm(a, GovernmentForm::Monarchy, 0x1_000_000),
        PolityCommand::Recognize {
            by: a,
            of: a,
            recognized: true,
        },
        PolityCommand::SetFinances(a, -1, 0),
        PolityCommand::Transfer {
            territory: vec![],
            to: a,
        },
    ] {
        assert!(s.execute(&c).is_err(), "{c:?}");
    }
    assert_eq!(s, before);
    let mut e = Encoder::new();
    s.encode(&mut e);
    let raw = e.finish();
    let mut d = Decoder::new(&raw);
    assert_eq!(PolityState::decode(&mut d).unwrap(), s);
    let c = PolityCommand::SetFinances(a, 5, 6);
    let mut e = Encoder::new();
    c.encode(&mut e);
    let raw = e.finish();
    assert_eq!(PolityCommand::decode(&mut Decoder::new(&raw)).unwrap(), c);
}
