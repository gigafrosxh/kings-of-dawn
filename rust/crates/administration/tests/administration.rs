use kod_administration::*;
use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};

use AdministrationCommand as C;
use AdministrationEvent as E;

fn establish(s: &mut AdministrationState, polity: PolityRef, treasury: Money, year: Year) {
    s.execute(&C::Establish {
        polity,
        treasury,
        salary: 1_000,
        corruption: 0,
        federalism: Federalism::Unitary,
        autonomy: 0,
        year,
    })
    .unwrap();
}

/// Founds a ministry and returns it with its central office.
fn found(
    s: &mut AdministrationState,
    polity: PolityRef,
    portfolio: Portfolio,
    needed: u32,
    year: Year,
) -> (MinistryId, AgencyId) {
    match s
        .execute(&C::FoundMinistry {
            polity,
            portfolio,
            name: format!("{portfolio:?}"),
            staff_needed: needed,
            year,
        })
        .unwrap()[..]
    {
        [E::Ministry(m), E::Agency(a)] => (m, a),
        ref e => panic!("{e:?}"),
    }
}

fn staff(s: &mut AdministrationState, agency: AgencyId, staff: u32) {
    s.execute(&C::SetStaff { agency, staff }).unwrap();
}

fn budget(s: &mut AdministrationState, ministry: MinistryId, amount: Money) {
    s.execute(&C::SetBudget { ministry, amount }).unwrap();
}

fn cap(s: &AdministrationState, polity: PolityRef) -> AdministrativeCapacity {
    s.capacity(polity).unwrap()
}

fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(v: &T) {
    let mut enc = Encoder::new();
    enc.put(v);
    let bytes = enc.finish();
    let mut dec = Decoder::new(&bytes);
    let back: T = dec.get().unwrap();
    dec.finish().unwrap();
    assert_eq!(&back, v);
}

#[test]
fn budget_is_booked_from_the_treasury() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 100_000, 1900);
    let (m, a) = found(&mut s, 1, Portfolio::Interior, 50, 1900);
    staff(&mut s, a, 50);
    budget(&mut s, m, 50_000);
    // Setting a budget books nothing yet.
    assert_eq!(s.services[&1].treasury, 100_000);
    let ev = s
        .execute(&C::Settle {
            polity: 1,
            year: 1900,
        })
        .unwrap();
    assert!(ev.contains(&E::Settled {
        polity: 1,
        year: 1900,
        paid: 50_000
    }));
    let svc = &s.services[&1];
    assert_eq!(svc.treasury, 50_000);
    assert_eq!(svc.payments, 50_000);
    assert_eq!(s.ministries[&m].paid, 50_000);
    let AdministrationAnswer::Journal(j) = s.answer(&AdministrationQuery::Journal(1)) else {
        unreachable!()
    };
    assert_eq!(j.len(), 2);
    assert_eq!(j[1].kind, BookingKind::Payment);
    assert_eq!(j[1].ministry, Some(m));
    assert_eq!(j[1].amount, 50_000);
    // Each year is booked once, in order.
    assert!(matches!(
        s.validate(&C::Settle {
            polity: 1,
            year: 1900
        }),
        Err(CommandError::Conflict(_))
    ));
    assert!(
        s.validate(&C::Settle {
            polity: 1,
            year: 1899
        })
        .is_err()
    );
    s.execute(&C::Settle {
        polity: 1,
        year: 1901,
    })
    .unwrap();
    assert_eq!(s.services[&1].treasury, 0);
    assert!(s.check().is_empty());
}

#[test]
fn short_treasury_pays_pro_rata_and_lowers_funding() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 30_000, 1900);
    let (m1, a1) = found(&mut s, 1, Portfolio::Interior, 40, 1900);
    let (m2, a2) = found(&mut s, 1, Portfolio::Justice, 20, 1900);
    staff(&mut s, a1, 40);
    staff(&mut s, a2, 20);
    budget(&mut s, m1, 40_000);
    budget(&mut s, m2, 20_000);
    assert_eq!(s.payments(1), vec![(m1, 20_000), (m2, 10_000)]);
    s.execute(&C::Settle {
        polity: 1,
        year: 1900,
    })
    .unwrap();
    assert_eq!(s.services[&1].treasury, 0);
    let c = cap(&s, 1);
    assert_eq!(c.funding, 50);
    assert_eq!(c.ministries[0].funding, 50);
    // Underfunding raises the corruption risk.
    assert_eq!(c.ministries[0].corruption_risk, 25);
    assert!(c.capacity < 50);
}

#[test]
fn missing_staff_lowers_performance() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 1_000_000, 1900);
    let (m, a) = found(&mut s, 1, Portfolio::Interior, 100, 1900);
    staff(&mut s, a, 100);
    budget(&mut s, m, 100_000);
    s.execute(&C::Settle {
        polity: 1,
        year: 1900,
    })
    .unwrap();
    let full = cap(&s, 1);
    assert_eq!(full.staffing, 100);
    assert_eq!(full.capacity, 100);
    staff(&mut s, a, 60);
    let short = cap(&s, 1);
    assert_eq!(short.staffing, 60);
    assert!(short.capacity < full.capacity);
    assert_eq!(short.ministries[0].performance, 60);
    // Hiring and dismissing staff does not move money.
    assert_eq!(s.services[&1].treasury, 900_000);
}

#[test]
fn appointing_a_minister_changes_responsibility_not_wealth() {
    let mut s = seed_fixture();
    let before = s.clone();
    let m = MinistryId(2);
    let ev = s
        .execute(&C::AppointMinister {
            ministry: m,
            person: Some(7),
        })
        .unwrap();
    assert_eq!(
        ev,
        vec![E::MinisterChanged {
            ministry: m,
            from: Some(1),
            to: Some(7)
        }]
    );
    assert_eq!(s.ministries[&m].minister, Some(7));
    assert_eq!(s.services, before.services);
    assert_eq!(s.journal, before.journal);
    assert_eq!(s.ministries[&m].budget, before.ministries[&m].budget);
    assert_eq!(s.ministries[&m].agencies, before.ministries[&m].agencies);
    assert_eq!(s.capacity(1), before.capacity(1));
    // Same minister again is a conflict; vacating is allowed.
    assert!(
        s.validate(&C::AppointMinister {
            ministry: m,
            person: Some(7)
        })
        .is_err()
    );
    s.execute(&C::AppointMinister {
        ministry: m,
        person: None,
    })
    .unwrap();
}

#[test]
fn tax_enforcement_needs_a_tax_agency_and_suffers_from_autonomy() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 1_000_000, 1900);
    let (fin, _) = found(&mut s, 1, Portfolio::Finance, 0, 1900);
    let (int, _) = found(&mut s, 1, Portfolio::Interior, 0, 1900);
    assert_eq!(cap(&s, 1).tax_enforcement, 0);
    // Tax agencies belong to finance.
    assert!(matches!(
        s.validate(&C::FoundAgency {
            ministry: int,
            name: "Steuer".into(),
            function: Function::Taxation,
            staff_needed: 10,
        }),
        Err(CommandError::Conflict(_))
    ));
    let ev = s
        .execute(&C::FoundAgency {
            ministry: fin,
            name: "Steuer".into(),
            function: Function::Taxation,
            staff_needed: 10,
        })
        .unwrap();
    let E::Agency(tax) = ev[0] else {
        unreachable!()
    };
    staff(&mut s, tax, 10);
    budget(&mut s, fin, 10_000);
    s.execute(&C::Settle {
        polity: 1,
        year: 1900,
    })
    .unwrap();
    assert_eq!(cap(&s, 1).tax_enforcement, 100);
    s.execute(&C::SetFederalism {
        polity: 1,
        federalism: Federalism::Federal,
        autonomy: 60,
    })
    .unwrap();
    let federal = cap(&s, 1);
    assert!(federal.tax_enforcement < 100);
    assert!(federal.corruption_risk >= 6);
    // Autonomy must fit the structure.
    assert!(
        s.validate(&C::SetFederalism {
            polity: 1,
            federalism: Federalism::Unitary,
            autonomy: 60,
        })
        .is_err()
    );
}

#[test]
fn epochs_apply_in_realism_only() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 0, 1700);
    let health = C::FoundMinistry {
        polity: 1,
        portfolio: Portfolio::Health,
        name: "Gesundheit".into(),
        staff_needed: 10,
        year: 1700,
    };
    assert!(matches!(
        s.validate(&health),
        Err(CommandError::Conflict(_))
    ));
    found(&mut s, 1, Portfolio::Finance, 10, 1700);
    s.execute(&C::SetMode {
        mode: Mode::Sandbox,
        reason: "Test".into(),
        year: 1700,
    })
    .unwrap();
    s.execute(&health).unwrap();
    // One ministry per portfolio.
    assert!(s.validate(&health).is_err());
}

#[test]
fn deposits_and_corruption_are_logged_sandbox_overrides() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 0, 1900);
    let deposit = C::Deposit {
        polity: 1,
        amount: 5_000,
        reason: "Test".into(),
        year: 1900,
    };
    assert_eq!(s.validate(&deposit), Err(CommandError::Unauthorized));
    assert!(
        s.validate(&C::SetCorruption {
            polity: 1,
            corruption: 50,
            reason: "Test".into(),
            year: 1900,
        })
        .is_err()
    );
    s.execute(&C::SetMode {
        mode: Mode::Sandbox,
        reason: "Test".into(),
        year: 1900,
    })
    .unwrap();
    s.execute(&deposit).unwrap();
    s.execute(&C::SetCorruption {
        polity: 1,
        corruption: 50,
        reason: "Test".into(),
        year: 1900,
    })
    .unwrap();
    assert_eq!(s.services[&1].treasury, 5_000);
    assert_eq!(s.services[&1].corruption, 50);
    assert_eq!(s.log.len(), 3);
    assert!(matches!(s.log[1], LogEntry::Deposit { amount: 5_000, .. }));
    assert!(s.check().is_empty());
}

#[test]
fn validation_rejects_bad_input() {
    let mut s = AdministrationState::new();
    assert!(matches!(
        s.validate(&C::Settle {
            polity: 1,
            year: 1900
        }),
        Err(CommandError::UnknownTarget(_))
    ));
    establish(&mut s, 1, 0, 1900);
    let (m, a) = found(&mut s, 1, Portfolio::Interior, 10, 1900);
    assert!(
        s.validate(&C::SetBudget {
            ministry: m,
            amount: -1
        })
        .is_err()
    );
    assert!(
        s.validate(&C::SetStaff {
            agency: a,
            staff: MAX_STAFF + 1
        })
        .is_err()
    );
    assert!(s.validate(&C::CloseAgency(a)).is_err(), "last agency");
    assert!(
        s.validate(&C::FoundMinistry {
            polity: 1,
            portfolio: Portfolio::Justice,
            name: " ".into(),
            staff_needed: 1,
            year: 1900,
        })
        .is_err()
    );
    assert!(
        s.validate(&C::Establish {
            polity: 1,
            treasury: 0,
            salary: 0,
            corruption: 0,
            federalism: Federalism::Unitary,
            autonomy: 0,
            year: 1900,
        })
        .is_err()
    );
    assert!(
        s.validate(&C::Establish {
            polity: 2,
            treasury: 0,
            salary: 0,
            corruption: 101,
            federalism: Federalism::Unitary,
            autonomy: 0,
            year: 1900,
        })
        .is_err()
    );
}

#[test]
fn empty_and_abolished_states() {
    let mut s = AdministrationState::new();
    assert_eq!(s.capacity(1), None);
    establish(&mut s, 1, 500, 1900);
    let c = cap(&s, 1);
    assert_eq!(
        (c.capacity, c.staffing, c.funding, c.tax_enforcement),
        (0, 0, 0, 0)
    );
    // Settling without ministries books nothing but marks the year.
    s.execute(&C::Settle {
        polity: 1,
        year: 1900,
    })
    .unwrap();
    assert_eq!(s.services[&1].treasury, 500);
    found(&mut s, 1, Portfolio::Interior, 5, 1901);
    s.execute(&C::Abolish(1)).unwrap();
    assert!(s.ministries.is_empty());
    assert_eq!(s.capacity(1), None);
    // A new civil service starts a new journal section.
    establish(&mut s, 1, 70, 1950);
    assert!(s.check().is_empty());
    assert_eq!(s.services[&1].treasury, 70);
}

#[test]
fn seed_fixture_is_consistent() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    let c = cap(&s, 1);
    assert_eq!(c.staff, 18_400 + 3_600 + 6_000 + 24_100);
    assert_eq!(c.funding, 100);
    assert!(c.capacity > 70 && c.capacity < 100, "{}", c.capacity);
    assert!(c.tax_enforcement > 0);
    // Underfunded state: 2 000 000 budget, 1 000 000 in the treasury.
    assert_eq!(s.ministries[&MinistryId(4)].paid, 1_000_000);
    assert_eq!(s.services[&2].treasury, 1_500_000);
    assert_eq!(cap(&s, 2).funding, 50);
}

#[test]
fn canonical_roundtrip() {
    let s = seed_fixture();
    roundtrip(&s);
    for c in [
        C::Settle {
            polity: 1,
            year: 1937,
        },
        C::AppointMinister {
            ministry: MinistryId(1),
            person: None,
        },
        C::SetFederalism {
            polity: 1,
            federalism: Federalism::Decentralized,
            autonomy: 50,
        },
        C::Deposit {
            polity: 1,
            amount: 5,
            reason: "x".into(),
            year: 1,
        },
        C::Abolish(3),
    ] {
        roundtrip(&c);
    }
    roundtrip(&E::Settled {
        polity: 1,
        year: 1936,
        paid: 9,
    });
    roundtrip(&E::MinisterChanged {
        ministry: MinistryId(1),
        from: None,
        to: Some(2),
    });
    let mut bad = Encoder::new();
    bad.put(&99u8);
    let bytes = bad.finish();
    assert!(Decoder::new(&bytes).get::<AdministrationCommand>().is_err());
}

#[test]
fn replay_gives_the_same_state() {
    let a = seed_fixture();
    let b = seed_fixture();
    let enc = |s: &AdministrationState| {
        let mut e = Encoder::new();
        e.put(s);
        e.finish()
    };
    assert_eq!(enc(&a), enc(&b));
}

#[test]
fn appropriations_from_the_state_budget_fund_the_treasury_in_realism() {
    let mut s = AdministrationState::new();
    establish(&mut s, 1, 0, 1936);
    let a = C::Appropriate {
        polity: 1,
        amount: 5_000,
        year: 1936,
    };
    s.execute(&a).expect("allowed in realism mode");
    let svc = &s.services[&1];
    assert_eq!((svc.treasury, svc.deposits), (5_000, 5_000));
    assert_eq!(s.journal.last().unwrap().kind, BookingKind::Appropriation);
    assert!(s.log.is_empty(), "not a sandbox override");
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert!(matches!(
        s.validate(&C::Appropriate {
            polity: 1,
            amount: 0,
            year: 1936
        }),
        Err(CommandError::InvalidArgument(_))
    ));
    assert!(matches!(
        s.validate(&C::Appropriate {
            polity: 9,
            amount: 1,
            year: 1936
        }),
        Err(CommandError::UnknownTarget(_))
    ));
    roundtrip(&a);
}
