use kod_constitution::*;
use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};

use ConstitutionCommand as C;

fn state_with(polity: PolityRef, t: Template, year: Year) -> ConstitutionState {
    let mut s = ConstitutionState::new();
    s.execute(&C::Establish {
        polity,
        template: t,
        year,
    })
    .unwrap();
    s
}

fn exercise(
    s: &ConstitutionState,
    by: Holder,
    action: Action,
    year: Year,
) -> Result<(), CommandError> {
    s.validate(&C::Exercise {
        polity: 1,
        by,
        action,
        year,
    })
}

fn propose(s: &mut ConstitutionState, by: Holder, change: Change, year: Year) -> AmendmentId {
    match s
        .execute(&C::Propose {
            polity: 1,
            by,
            change,
            year,
        })
        .unwrap()[..]
    {
        [ConstitutionEvent::Amendment(id)] => id,
        ref e => panic!("{e:?}"),
    }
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
fn templates_are_valid_in_their_epoch() {
    for t in Template::ALL {
        for year in [1000, 1800, 1936] {
            let c = template(*t, year, Mode::Realism);
            validate_constitution(&c, Some(year)).unwrap_or_else(|e| panic!("{t:?} {year}: {e}"));
            assert!(!c.articles.is_empty());
        }
    }
    let early = template(Template::FederalRepublic, 1700, Mode::Realism);
    assert_eq!(early.procedure, Procedure::Legislature(67));
    assert!(
        !early
            .powers_of(Holder::Court)
            .contains(&Power::JudicialReview)
    );
    let late = template(Template::FederalRepublic, 1936, Mode::Realism);
    assert_eq!(late.name, "Bundesstaat");
    assert_eq!(late.offices[&Holder::HeadOfState].term, 6);
    assert!(late.procedure.referendum().is_some());
    assert!(
        late.powers_of(Holder::Court)
            .contains(&Power::JudicialReview)
    );
}

#[test]
fn an_office_performs_only_allowed_actions() {
    let s = state_with(1, Template::ParliamentaryRepublic, 1936);
    // Legislature declares war; head of state and court may not.
    exercise(
        &s,
        Holder::Legislature,
        Action::Use(Power::DeclareWar),
        1936,
    )
    .unwrap();
    assert_eq!(
        exercise(
            &s,
            Holder::HeadOfState,
            Action::Use(Power::DeclareWar),
            1936
        ),
        Err(CommandError::Unauthorized)
    );
    assert_eq!(
        exercise(&s, Holder::Court, Action::Use(Power::Legislate), 1936),
        Err(CommandError::Unauthorized)
    );
    exercise(&s, Holder::Court, Action::Use(Power::JudicialReview), 1936).unwrap();
    // Appointments follow the rules: the people elect the legislature,
    // the legislature elects the head of state and the court.
    exercise(
        &s,
        Holder::People,
        Action::Appoint(Holder::Legislature),
        1936,
    )
    .unwrap();
    exercise(
        &s,
        Holder::Legislature,
        Action::Appoint(Holder::HeadOfState),
        1936,
    )
    .unwrap();
    exercise(
        &s,
        Holder::HeadOfState,
        Action::Appoint(Holder::Government),
        1936,
    )
    .unwrap();
    assert_eq!(
        exercise(
            &s,
            Holder::HeadOfState,
            Action::Appoint(Holder::Court),
            1936
        ),
        Err(CommandError::Unauthorized)
    );
    // An independent court is removed only by the legislature.
    assert_eq!(
        exercise(&s, Holder::Government, Action::Dismiss(Holder::Court), 1936),
        Err(CommandError::Unauthorized)
    );
    exercise(
        &s,
        Holder::Legislature,
        Action::Dismiss(Holder::Court),
        1936,
    )
    .unwrap();
    // A missing constitution or organ is reported.
    assert!(matches!(
        s.validate(&C::Exercise {
            polity: 9,
            by: Holder::People,
            action: Action::Use(Power::Legislate),
            year: 1936
        }),
        Err(CommandError::UnknownTarget(_))
    ));
    let abs = state_with(1, Template::AbsoluteMonarchy, 1700);
    assert!(matches!(
        exercise(
            &abs,
            Holder::Legislature,
            Action::Use(Power::Legislate),
            1700
        ),
        Err(CommandError::UnknownTarget(_))
    ));
    // A hereditary crown is never appointed.
    assert_eq!(
        exercise(
            &abs,
            Holder::HeadOfState,
            Action::Appoint(Holder::HeadOfState),
            1700
        ),
        Err(CommandError::Unauthorized)
    );
    exercise(
        &abs,
        Holder::HeadOfState,
        Action::Dismiss(Holder::Court),
        1700,
    )
    .unwrap();
}

#[test]
fn reforms_follow_the_procedure_in_force() {
    let mut s = state_with(1, Template::ParliamentaryRepublic, 1936);
    // Only organs with the amend power may propose.
    assert_eq!(
        s.validate(&C::Propose {
            polity: 1,
            by: Holder::HeadOfState,
            change: Change::Grant(Holder::HeadOfState, Power::DeclareWar),
            year: 1936
        }),
        Err(CommandError::Unauthorized)
    );
    let a = propose(
        &mut s,
        Holder::Legislature,
        Change::Grant(Holder::HeadOfState, Power::DeclareWar),
        1936,
    );
    // Votes must match the procedure (legislature 67 %).
    assert!(matches!(
        s.validate(&C::Decide {
            amendment: a,
            legislature_yes: Some(80),
            referendum_yes: Some(80),
            year: 1936
        }),
        Err(CommandError::InvalidArgument(_))
    ));
    // Proposed later, the procedure changes to a simple majority; the first
    // amendment keeps the procedure frozen at its proposal.
    let b = propose(
        &mut s,
        Holder::Government,
        Change::SetProcedure(Procedure::Legislature(51)),
        1936,
    );
    s.execute(&C::Decide {
        amendment: b,
        legislature_yes: Some(70),
        referendum_yes: None,
        year: 1937,
    })
    .unwrap();
    assert_eq!(
        s.polities[&1].constitution.procedure,
        Procedure::Legislature(51)
    );
    s.execute(&C::Decide {
        amendment: a,
        legislature_yes: Some(60),
        referendum_yes: None,
        year: 1937,
    })
    .unwrap();
    assert_eq!(s.amendments[&a].status, AmendmentStatus::Rejected(1937));
    assert!(
        !s.polities[&1]
            .constitution
            .powers_of(Holder::HeadOfState)
            .contains(&Power::DeclareWar)
    );
    // Decided amendments cannot be decided again or withdrawn.
    assert!(matches!(
        s.validate(&C::Withdraw {
            amendment: a,
            year: 1938
        }),
        Err(CommandError::Conflict(_))
    ));
    // A new proposal uses the new procedure and passes with 60 %.
    let c = propose(
        &mut s,
        Holder::Legislature,
        Change::Grant(Holder::HeadOfState, Power::DeclareWar),
        1938,
    );
    assert_eq!(s.amendments[&c].procedure, Procedure::Legislature(51));
    s.execute(&C::Decide {
        amendment: c,
        legislature_yes: Some(60),
        referendum_yes: None,
        year: 1938,
    })
    .unwrap();
    exercise(
        &s,
        Holder::HeadOfState,
        Action::Use(Power::DeclareWar),
        1938,
    )
    .unwrap();
    assert_eq!(s.polities[&1].constitution.enacted, 1938);
    assert!(s.check().is_empty());
}

#[test]
fn invalid_reforms_are_rejected_at_proposal_and_decision() {
    let mut s = state_with(1, Template::ParliamentaryRepublic, 1936);
    let hereditary = Change::SetOffice(Office {
        holder: Holder::HeadOfState,
        title: "König".into(),
        term: 0,
        appointment: AppointmentRule::Hereditary,
    });
    // A republic has no hereditary head of state.
    assert!(matches!(
        s.validate(&C::Propose {
            polity: 1,
            by: Holder::Legislature,
            change: hereditary.clone(),
            year: 1936
        }),
        Err(CommandError::InvalidArgument(_))
    ));
    // Revoking the only legislative power is invalid.
    assert!(
        s.validate(&C::Propose {
            polity: 1,
            by: Holder::Legislature,
            change: Change::Revoke(Holder::Legislature, Power::Legislate),
            year: 1936
        })
        .is_err()
    );
    // Two amendments that each fit alone: the second must still fit at its decision.
    let to_monarchy = propose(
        &mut s,
        Holder::Legislature,
        Change::SetForm(GovForm::Monarchy, "Königreich".into()),
        1936,
    );
    let crown = {
        s.execute(&C::Decide {
            amendment: to_monarchy,
            legislature_yes: Some(90),
            referendum_yes: None,
            year: 1936,
        })
        .unwrap();
        propose(&mut s, Holder::Legislature, hereditary, 1937)
    };
    let back = propose(
        &mut s,
        Holder::Legislature,
        Change::SetForm(GovForm::Republic, "Republik".into()),
        1937,
    );
    s.execute(&C::Decide {
        amendment: crown,
        legislature_yes: Some(90),
        referendum_yes: None,
        year: 1937,
    })
    .unwrap();
    assert!(matches!(
        s.validate(&C::Decide {
            amendment: back,
            legislature_yes: Some(90),
            referendum_yes: None,
            year: 1937
        }),
        Err(CommandError::Conflict(_))
    ));
    // A rejecting vote is always possible.
    s.execute(&C::Decide {
        amendment: back,
        legislature_yes: Some(10),
        referendum_yes: None,
        year: 1937,
    })
    .unwrap();
    assert_eq!(s.amendments[&back].status, AmendmentStatus::Rejected(1937));
}

#[test]
fn referendum_procedure_needs_both_votes() {
    let mut s = state_with(1, Template::FederalRepublic, 1936);
    let a = propose(
        &mut s,
        Holder::Legislature,
        Change::AddArticle(Article {
            title: "Amtssprache".into(),
            text: "Die Amtssprache bestimmt ein Gesetz.".into(),
        }),
        1936,
    );
    s.execute(&C::Decide {
        amendment: a,
        legislature_yes: Some(80),
        referendum_yes: Some(49),
        year: 1936,
    })
    .unwrap();
    assert_eq!(s.amendments[&a].status, AmendmentStatus::Rejected(1936));
    assert_eq!(s.polities[&1].constitution.articles.len(), 2);
    let b = propose(
        &mut s,
        Holder::Legislature,
        Change::AddArticle(Article {
            title: "Amtssprache".into(),
            text: "Die Amtssprache bestimmt ein Gesetz.".into(),
        }),
        1936,
    );
    s.execute(&C::Decide {
        amendment: b,
        legislature_yes: Some(67),
        referendum_yes: Some(51),
        year: 1936,
    })
    .unwrap();
    assert_eq!(s.polities[&1].constitution.articles.len(), 3);
    assert!(s.check().is_empty());
}

#[test]
fn epoch_rules_apply_in_realism_only_and_overrides_are_logged() {
    let mut s = state_with(1, Template::AbsoluteMonarchy, 1700);
    // No referendum before 1793 in realism mode.
    assert!(matches!(
        s.validate(&C::Propose {
            polity: 1,
            by: Holder::HeadOfState,
            change: Change::SetProcedure(Procedure::Referendum(51)),
            year: 1700
        }),
        Err(CommandError::Conflict(_))
    ));
    // Overrides are rejected in realism mode.
    let ov = C::Override {
        polity: 1,
        change: Change::SetProcedure(Procedure::Referendum(51)),
        reason: "Test".into(),
        year: 1700,
    };
    assert_eq!(s.validate(&ov), Err(CommandError::Unauthorized));
    s.execute(&C::SetMode {
        mode: Mode::Sandbox,
        reason: "Sandbox".into(),
        year: 1700,
    })
    .unwrap();
    s.execute(&ov).unwrap();
    assert_eq!(
        s.polities[&1].constitution.procedure,
        Procedure::Referendum(51)
    );
    // Overrides can also establish a constitution for a new polity.
    s.execute(&C::Override {
        polity: 2,
        change: Change::Adopt(Template::PresidentialRepublic),
        reason: "Neuer Staat".into(),
        year: 1700,
    })
    .unwrap();
    assert_eq!(s.log.len(), 3);
    assert!(matches!(
        &s.log[0],
        LogEntry::ModeChanged {
            mode: Mode::Sandbox,
            ..
        }
    ));
    assert!(
        matches!(&s.log[1], LogEntry::Override { polity: 1, year: 1700, reason, .. } if reason == "Test")
    );
    // Back to realism is refused while a constitution breaks the epoch rules.
    assert!(matches!(
        s.validate(&C::SetMode {
            mode: Mode::Realism,
            reason: "Zurück".into(),
            year: 1700
        }),
        Err(CommandError::Conflict(_))
    ));
    s.execute(&C::SetMode {
        mode: Mode::Realism,
        reason: "Zurück".into(),
        year: 1900,
    })
    .unwrap();
    assert_eq!(s.log.len(), 4);
    assert!(s.check().is_empty());
}

#[test]
fn emergency_moves_suspended_powers_for_its_duration() {
    let mut s = state_with(1, Template::ParliamentaryRepublic, 1936);
    assert_eq!(
        s.validate(&C::DeclareEmergency {
            polity: 1,
            by: Holder::Legislature,
            year: 1936,
            years: 1
        }),
        Err(CommandError::Unauthorized)
    );
    assert!(matches!(
        s.validate(&C::DeclareEmergency {
            polity: 1,
            by: Holder::Government,
            year: 1936,
            years: 2
        }),
        Err(CommandError::InvalidArgument(_))
    ));
    s.execute(&C::DeclareEmergency {
        polity: 1,
        by: Holder::Government,
        year: 1936,
        years: 1,
    })
    .unwrap();
    assert!(
        s.powers(1, Holder::Government, 1936)
            .contains(&Power::Legislate)
    );
    assert!(
        !s.powers(1, Holder::Legislature, 1936)
            .contains(&Power::Legislate)
    );
    assert!(
        s.powers(1, Holder::Legislature, 1937)
            .contains(&Power::Legislate)
    );
    assert!(matches!(
        s.validate(&C::DeclareEmergency {
            polity: 1,
            by: Holder::Government,
            year: 1936,
            years: 1
        }),
        Err(CommandError::Conflict(_))
    ));
    s.execute(&C::EndEmergency {
        polity: 1,
        year: 1936,
    })
    .unwrap();
    assert!(
        s.powers(1, Holder::Legislature, 1936)
            .contains(&Power::Legislate)
    );
    // Absolute monarchy has no emergency rule.
    let abs = state_with(1, Template::AbsoluteMonarchy, 1700);
    assert!(matches!(
        abs.validate(&C::DeclareEmergency {
            polity: 1,
            by: Holder::HeadOfState,
            year: 1700,
            years: 1
        }),
        Err(CommandError::Conflict(_))
    ));
}

#[test]
fn establish_and_abolish() {
    let mut s = state_with(1, Template::ConstitutionalMonarchy, 1900);
    assert!(matches!(
        s.validate(&C::Establish {
            polity: 1,
            template: Template::AbsoluteMonarchy,
            year: 1900
        }),
        Err(CommandError::Conflict(_))
    ));
    s.execute(&C::Establish {
        polity: 2,
        template: Template::AbsoluteMonarchy,
        year: 1900,
    })
    .unwrap();
    // Article ids are global and never shared.
    let a1: Vec<_> = s.polities[&1]
        .constitution
        .articles
        .keys()
        .copied()
        .collect();
    let a2: Vec<_> = s.polities[&2]
        .constitution
        .articles
        .keys()
        .copied()
        .collect();
    assert!(a1.iter().all(|a| !a2.contains(a)));
    let p = propose(
        &mut s,
        Holder::Government,
        Change::RemoveArticle(a1[0]),
        1901,
    );
    s.execute(&C::Abolish(1)).unwrap();
    assert!(!s.polities.contains_key(&1));
    assert_eq!(s.amendments[&p].status, AmendmentStatus::Withdrawn(1901));
    assert!(s.check().is_empty());
}

#[test]
fn seed_fixture_is_deterministic_and_roundtrips() {
    let a = seed_fixture();
    let b = seed_fixture();
    assert_eq!(a, b);
    assert!(a.check().is_empty(), "{:?}", a.check());
    assert_eq!(a.polities.len(), 3);
    assert_eq!(
        a.amendments[&AmendmentId(1)].status,
        AmendmentStatus::Adopted(1936)
    );
    assert_eq!(
        a.amendments[&AmendmentId(2)].status,
        AmendmentStatus::Rejected(1911)
    );
    assert_eq!(a.polities[&2].constitution.form, GovForm::Free);
    assert_eq!(a.log.len(), 2);
    roundtrip(&a);
    let mut enc = Encoder::new();
    enc.put(&a);
    let mut enc2 = Encoder::new();
    enc2.put(&b);
    assert_eq!(enc.finish(), enc2.finish());
}

#[test]
fn commands_and_events_roundtrip() {
    let art = Article {
        title: "T".into(),
        text: "X".into(),
    };
    let changes = vec![
        Change::SetForm(GovForm::Free, "F".into()),
        Change::SetOffice(Office {
            holder: Holder::Court,
            title: "G".into(),
            term: 9,
            appointment: AppointmentRule::Cooptation,
        }),
        Change::RemoveOffice(Holder::Government),
        Change::SetLegislature(LegislatureKind::Bicameral, 300),
        Change::SetCourtIndependent(true),
        Change::Grant(Holder::People, Power::Amend),
        Change::Revoke(Holder::Court, Power::JudicialReview),
        Change::SetEmergency(EmergencyRule {
            max_years: 2,
            transfers_to: Holder::HeadOfState,
            suspends: [Power::Legislate, Power::Budget].into(),
        }),
        Change::SetProcedure(Procedure::Both {
            legislature: 60,
            referendum: 55,
        }),
        Change::AddArticle(art.clone()),
        Change::EditArticle(ArticleId(3), art),
        Change::RemoveArticle(ArticleId(4)),
        Change::Adopt(Template::FederalRepublic),
    ];
    for c in &changes {
        roundtrip(c);
        roundtrip(&C::Propose {
            polity: 5,
            by: Holder::Legislature,
            change: c.clone(),
            year: -50,
        });
    }
    for c in [
        C::Establish {
            polity: 1,
            template: Template::AbsoluteMonarchy,
            year: 1,
        },
        C::Decide {
            amendment: AmendmentId(2),
            legislature_yes: Some(3),
            referendum_yes: None,
            year: 4,
        },
        C::Withdraw {
            amendment: AmendmentId(1),
            year: 2,
        },
        C::DeclareEmergency {
            polity: 1,
            by: Holder::Government,
            year: 3,
            years: 2,
        },
        C::EndEmergency { polity: 1, year: 4 },
        C::Exercise {
            polity: 1,
            by: Holder::Court,
            action: Action::Dismiss(Holder::Government),
            year: 5,
        },
        C::Override {
            polity: 1,
            change: Change::Adopt(Template::PresidentialRepublic),
            reason: "R".into(),
            year: 6,
        },
        C::Abolish(7),
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "M".into(),
            year: 8,
        },
    ] {
        roundtrip(&c);
    }
    for e in [
        ConstitutionEvent::Changed(1),
        ConstitutionEvent::Amendment(AmendmentId(2)),
        ConstitutionEvent::Emergency(3),
        ConstitutionEvent::Exercised {
            polity: 1,
            by: Holder::People,
            action: Action::Appoint(Holder::Legislature),
        },
        ConstitutionEvent::Logged(4),
    ] {
        roundtrip(&e);
    }
    let mut dec = Decoder::new(&[99]);
    assert!(dec.get::<ConstitutionCommand>().is_err());
}
