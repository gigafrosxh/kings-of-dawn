use kod_core::{
    ActorId, CommandEnvelope, CommandError, Decode, Domain, Encode, SaveFile, SimDate, Simulation,
};
use kod_diplomacy::*;

use DiplomacyCommand as C;

const PLAYER: ActorId = ActorId::new(2);

fn check(s: &DiplomacyState, c: &C) -> Result<(), CommandError> {
    DiplomacyDomain::validate(s, PLAYER, c)
}

fn run(s: &mut DiplomacyState, c: C) -> Vec<DiplomacyEvent> {
    s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"))
}

fn propose(s: &mut DiplomacyState, by: PolityRef, to: PolityRef, terms: Vec<Term>) -> ProposalId {
    run(
        s,
        C::Propose {
            by,
            to,
            terms,
            counters: None,
        },
    );
    *s.proposals().keys().last().unwrap()
}

fn fresh(year: i32, mode: Mode) -> DiplomacyState {
    DiplomacyState::new(mode, (year, 1)).unwrap()
}

const MUTUAL: [Term; 3] = [
    Term::EstablishRelations,
    Term::Recognize {
        side: Side::Proposer,
    },
    Term::Recognize {
        side: Side::Addressee,
    },
];

#[test]
fn unilateral_offers_are_not_binding() {
    let mut s = fresh(1936, Mode::Realism);
    let before = s.clone();
    let id = propose(&mut s, 1, 2, MUTUAL.to_vec());
    // Only the proposal record changed.
    assert_eq!(s.relations(), before.relations());
    assert_eq!(s.recognitions(), before.recognitions());
    assert_eq!(s.proposals()[&id].status, ProposalStatus::Open);
    assert_eq!(s.pair(1, 2).status, DiplomaticStatus::NoRelations);

    // The proposer cannot accept for the addressee; rejection binds nothing.
    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: id,
            accept: false,
        },
    );
    assert_eq!(s.proposals()[&id].status, ProposalStatus::Rejected);
    assert!(s.recognitions().is_empty());
    assert!(!s.relation(1, 2).relations);
}

#[test]
fn an_identical_open_offer_is_not_sent_twice() {
    // #321: the second identical offer is refused while the first is open.
    let mut s = fresh(1936, Mode::Sandbox);
    let first = propose(&mut s, 1, 2, vec![Term::EstablishRelations]);
    let again = C::Propose {
        by: 1,
        to: 2,
        terms: vec![Term::EstablishRelations],
        counters: None,
    };
    assert!(matches!(check(&s, &again), Err(CommandError::Conflict(_))));
    // Other terms or the other direction remain possible.
    propose(&mut s, 1, 2, vec![Term::TradeAgreement]);
    propose(&mut s, 2, 1, vec![Term::EstablishRelations]);
    // #324: the order of the terms does not matter.
    propose(&mut s, 3, 4, MUTUAL.to_vec());
    let mut reversed = MUTUAL.to_vec();
    reversed.reverse();
    let reordered = C::Propose {
        by: 3,
        to: 4,
        terms: reversed,
        counters: None,
    };
    assert!(matches!(
        check(&s, &reordered),
        Err(CommandError::Conflict(_))
    ));
    // An open counter-offer is not repeated as a plain offer either.
    let offer = propose(&mut s, 5, 6, vec![Term::TradeAgreement]);
    run(
        &mut s,
        C::Propose {
            by: 6,
            to: 5,
            terms: vec![Term::EstablishRelations],
            counters: Some(offer),
        },
    );
    let repeat = C::Propose {
        by: 6,
        to: 5,
        terms: vec![Term::EstablishRelations],
        counters: None,
    };
    assert!(matches!(check(&s, &repeat), Err(CommandError::Conflict(_))));
    // Once the first is answered, the same offer may be made again.
    run(
        &mut s,
        C::Withdraw {
            by: 1,
            proposal: first,
        },
    );
    assert!(check(&s, &again).is_ok());
}

#[test]
fn a_recognition_granted_meanwhile_is_fulfilled() {
    // #336: the proposer recognises the addressee after offering it; the
    // offer stays acceptable and establishes relations.
    let mut s = fresh(1936, Mode::Sandbox);
    let id = propose(&mut s, 1, 2, MUTUAL.to_vec());
    run(
        &mut s,
        C::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        },
    );
    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: id,
            accept: true,
        },
    );
    assert!(s.recognizes(1, 2) && s.recognizes(2, 1));
    assert!(s.relations().values().any(|r| r.relations));
}

#[test]
fn an_existing_recognition_is_no_gain() {
    // #338: an existing recognition cannot be offered again, and an offer
    // fulfilled meanwhile earns no repeated opinion or trust bonus.
    let mut s = fresh(1936, Mode::Sandbox);
    run(
        &mut s,
        C::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        },
    );
    let again = C::Propose {
        by: 1,
        to: 2,
        terms: vec![Term::Recognize {
            side: Side::Proposer,
        }],
        counters: None,
    };
    assert!(check(&s, &again).is_err());
    let demand = C::Propose {
        by: 2,
        to: 1,
        terms: vec![Term::Recognize {
            side: Side::Addressee,
        }],
        counters: None,
    };
    assert!(check(&s, &demand).is_err());

    let id = propose(
        &mut s,
        2,
        1,
        vec![Term::Recognize {
            side: Side::Proposer,
        }],
    );
    run(
        &mut s,
        C::SetRecognition {
            by: 2,
            target: 1,
            recognized: true,
        },
    );
    let before = s.relations().clone();
    run(
        &mut s,
        C::Respond {
            by: 1,
            proposal: id,
            accept: true,
        },
    );
    assert_eq!(s.proposals()[&id].status, ProposalStatus::Accepted);
    assert_eq!(s.relations(), &before);
}

#[test]
fn acceptance_checks_authority() {
    let mut s = fresh(1936, Mode::Realism);
    let id = propose(&mut s, 1, 2, MUTUAL.to_vec());
    for by in [1, 3] {
        assert_eq!(
            check(
                &s,
                &C::Respond {
                    by,
                    proposal: id,
                    accept: true
                }
            ),
            Err(CommandError::Unauthorized),
            "polity {by} may not answer"
        );
    }
    // Only the proposer withdraws, only the addressee counters.
    assert_eq!(
        check(
            &s,
            &C::Withdraw {
                by: 2,
                proposal: id
            }
        ),
        Err(CommandError::Unauthorized)
    );
    assert_eq!(
        check(
            &s,
            &C::Propose {
                by: 3,
                to: 1,
                terms: vec![Term::EstablishRelations],
                counters: Some(id),
            }
        ),
        Err(CommandError::Unauthorized)
    );
    // Month close is system-only.
    assert_eq!(
        check(&s, &C::AdvanceMonth { period: (1936, 1) }),
        Err(CommandError::Unauthorized)
    );

    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: id,
            accept: true,
        },
    );
    assert_eq!(s.proposals()[&id].status, ProposalStatus::Accepted);
    assert!(s.recognizes(1, 2) && s.recognizes(2, 1));
    assert!(s.relation(1, 2).relations);
    assert_eq!(s.relation(1, 2).opinion, 25, "10 + 10 + 5");
    assert_eq!(
        check(
            &s,
            &C::Respond {
                by: 2,
                proposal: id,
                accept: true
            }
        ),
        Err(CommandError::Conflict("proposal is not open".into()))
    );
}

#[test]
fn acceptance_is_one_transaction() {
    let mut s = fresh(1936, Mode::Realism);
    // A trade agreement without relations and recognition cannot apply.
    let id = propose(
        &mut s,
        1,
        2,
        vec![Term::EstablishRelations, Term::TradeAgreement],
    );
    let before = s.clone();
    assert!(matches!(
        check(
            &s,
            &C::Respond {
                by: 2,
                proposal: id,
                accept: true
            }
        ),
        Err(CommandError::Conflict(m)) if m == "treaty needs mutual recognition"
    ));
    assert_eq!(s, before, "validation leaves no partial effects");

    // The same terms work once recognition is part of the deal.
    let id = propose(
        &mut s,
        1,
        2,
        [MUTUAL.as_slice(), &[Term::TradeAgreement]].concat(),
    );
    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: id,
            accept: true,
        },
    );
    assert!(s.relation(1, 2).trade_agreement);
}

#[test]
fn status_drives_trade_and_treaties() {
    let mut s = seed_fixture();
    // 1–2: cordial, trade agreement.
    let p = s.pair(1, 2);
    assert_eq!(p.status, DiplomaticStatus::Cordial);
    assert_eq!(p.trade_factor, 1100 + TRADE_AGREEMENT_BONUS);
    assert_eq!(TradeInterest::of(p.trade_factor), TradeInterest::High);
    assert_eq!(p.treaty, Ok(()));
    // 1–3: no relations, embargo, no treaties.
    let p = s.pair(1, 3);
    assert_eq!(p.status, DiplomaticStatus::NoRelations);
    assert_eq!(p.trade_factor, 0);
    assert_eq!(p.treaty, Err(TreatyBlock::NoRelations));

    // Accepting 3's offer: relations, but the border dispute is a crisis.
    let open = *s.proposals().keys().last().unwrap();
    run(
        &mut s,
        C::Respond {
            by: 1,
            proposal: open,
            accept: true,
        },
    );
    assert_eq!(s.pair(1, 3).status, DiplomaticStatus::Crisis);
    assert_eq!(s.pair(1, 3).trade_factor, 300);
    assert_eq!(s.treaty_check(1, 3), Err(TreatyBlock::Crisis));
    let trade = propose(&mut s, 1, 3, vec![Term::TradeAgreement]);
    assert!(
        check(
            &s,
            &C::Respond {
                by: 3,
                proposal: trade,
                accept: true
            }
        )
        .is_err()
    );

    // A dispute between 1 and 2 turns into a crisis: the trade agreement ends.
    for region in [20, 21] {
        run(
            &mut s,
            C::RaiseDispute {
                by: 2,
                against: 1,
                region,
            },
        );
    }
    assert!(!s.relation(1, 2).trade_agreement);
    assert_eq!(s.pair(1, 2).status, DiplomaticStatus::Crisis);

    // Dropping the claims settles it.
    let settle = propose(
        &mut s,
        1,
        2,
        vec![
            Term::DropClaim {
                side: Side::Addressee,
                region: 20,
            },
            Term::DropClaim {
                side: Side::Addressee,
                region: 21,
            },
        ],
    );
    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: settle,
            accept: true,
        },
    );
    assert!(!s.disputes().contains_key(&(2, 1)));
    assert_eq!(s.treaty_check(1, 2), Ok(()));

    // Severing relations: embargo, embassies and accreditations close.
    run(&mut s, C::SeverRelations { by: 2, partner: 1 });
    assert_eq!(s.pair(1, 2).trade_factor, 0);
    assert!(s.embassies().is_empty());
    assert!(s.accreditations().is_empty());
}

#[test]
fn counter_offers_continue_the_negotiation() {
    let mut s = fresh(1936, Mode::Realism);
    let first = propose(&mut s, 1, 2, MUTUAL.to_vec());
    run(
        &mut s,
        C::Propose {
            by: 2,
            to: 1,
            terms: vec![
                Term::EstablishRelations,
                Term::Recognize {
                    side: Side::Proposer,
                },
            ],
            counters: Some(first),
        },
    );
    let counter = first + 1;
    assert_eq!(s.proposals()[&first].status, ProposalStatus::Countered);
    let chain = s.negotiation(counter);
    assert_eq!(chain.keys().copied().collect::<Vec<_>>(), [first, counter]);
    assert_eq!(chain[&counter].negotiation, first);
    // The original can no longer be accepted.
    assert!(
        check(
            &s,
            &C::Respond {
                by: 2,
                proposal: first,
                accept: true
            }
        )
        .is_err()
    );
    run(
        &mut s,
        C::Respond {
            by: 1,
            proposal: counter,
            accept: true,
        },
    );
    assert!(s.recognizes(2, 1) && !s.recognizes(1, 2));
}

#[test]
fn embassies_need_relations_recognition_accreditation_and_epoch() {
    let mut s = fresh(1450, Mode::Realism);
    let id = propose(
        &mut s,
        1,
        2,
        [
            MUTUAL.as_slice(),
            &[Term::Embassy {
                side: Side::Proposer,
            }],
        ]
        .concat(),
    );
    assert!(matches!(
        check(&s, &C::Respond { by: 2, proposal: id, accept: true }),
        Err(CommandError::Conflict(m)) if m == "permanent embassies not yet available"
    ));

    let mut s = fresh(1450, Mode::Sandbox);
    let embassy = C::OpenEmbassy {
        by: 1,
        host: 2,
        envoy: 7,
    };
    assert!(check(&s, &embassy).is_err(), "no relations");
    let id = propose(
        &mut s,
        1,
        2,
        [
            MUTUAL.as_slice(),
            &[Term::Embassy {
                side: Side::Proposer,
            }],
        ]
        .concat(),
    );
    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: id,
            accept: true,
        },
    );
    run(&mut s, embassy.clone());
    assert_eq!(s.embassies()[&(1, 2)].envoy, 7);
    assert!(check(&s, &embassy).is_err(), "already open");
    // Only sender or host may close it; withdrawing recognition closes it too.
    assert_eq!(
        check(
            &s,
            &C::CloseEmbassy {
                by: 3,
                sender: 1,
                host: 2
            }
        ),
        Err(CommandError::Unauthorized)
    );
    run(
        &mut s,
        C::SetRecognition {
            by: 2,
            target: 1,
            recognized: false,
        },
    );
    assert!(s.embassies().is_empty());
    assert!(
        check(
            &s,
            &C::OpenEmbassy {
                by: 1,
                host: 2,
                envoy: 0
            }
        )
        .is_err()
    );
}

#[test]
fn month_end_drifts_eases_and_expires() {
    let s = seed_fixture();
    let open = *s.proposals().keys().last().unwrap();
    let opinion = s.relation(1, 2).opinion;
    let trust = s.relation(1, 2).trust;
    let tension = s.tension(1, 3);
    let mut sim = Simulation::<DiplomacyDomain>::new(1, SimDate::new(1936, 2, 1).unwrap(), s);
    for month in 1..=6u8 {
        // Each close runs on the first day of the following month.
        while sim.current_date() != SimDate::new(1936, month + 1, 1).unwrap() {
            sim.step();
        }
        sim.submit(CommandEnvelope {
            actor: ActorId::SYSTEM,
            sequence: u64::from(month),
            execute_at: sim.next_tick(),
            command: C::AdvanceMonth {
                period: (1936, month),
            },
        })
        .unwrap();
        sim.step();
        assert_eq!(
            sim.state().period(),
            (1936, month + 1),
            "month {month} closed"
        );
    }
    let s = sim.state();
    assert_eq!(s.relation(1, 2).opinion, opinion - 6);
    assert_eq!(s.relation(1, 2).trust, trust + 6, "embassies both ways");
    assert_eq!(s.tension(1, 3), tension - 30);
    assert_eq!(s.proposals()[&open].status, ProposalStatus::Expired);
}

#[test]
fn month_close_outside_month_start_is_skipped() {
    let s = seed_fixture();
    let mut sim = Simulation::<DiplomacyDomain>::new(1, SimDate::new(1936, 1, 2).unwrap(), s);
    sim.submit(CommandEnvelope {
        actor: ActorId::SYSTEM,
        sequence: 1,
        execute_at: sim.next_tick(),
        command: C::AdvanceMonth { period: (1936, 1) },
    })
    .unwrap();
    let report = sim.step();
    assert!(
        report
            .events
            .contains(&DiplomacyEvent::MonthSkipped { period: (1936, 1) })
    );
    assert_eq!(sim.state().period(), (1936, 1));
}

#[test]
fn state_round_trips_with_hash() {
    let s = seed_fixture();
    let bytes = s.to_canonical_bytes();
    let mut dec = kod_core::Decoder::new(&bytes);
    assert_eq!(DiplomacyState::decode(&mut dec).unwrap(), s);
    dec.finish().unwrap();
    assert_eq!(seed_fixture().to_canonical_bytes(), bytes);

    let sim = Simulation::<DiplomacyDomain>::new(3, SimDate::new(1936, 1, 2).unwrap(), s.clone());
    let save = SaveFile::write(&sim);
    let restored = SaveFile::load::<DiplomacyDomain>(&save).unwrap();
    assert_eq!(restored.state(), &s);
    assert_eq!(restored.state_hash(), sim.state_hash());
}

#[test]
fn commands_and_events_round_trip() {
    let commands = [
        C::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        },
        C::SeverRelations { by: 1, partner: 2 },
        C::OpenEmbassy {
            by: 1,
            host: 2,
            envoy: 3,
        },
        C::CloseEmbassy {
            by: 2,
            sender: 1,
            host: 2,
        },
        C::RaiseDispute {
            by: 1,
            against: 2,
            region: 4,
        },
        C::Propose {
            by: 1,
            to: 2,
            terms: vec![
                Term::TradeAgreement,
                Term::DropClaim {
                    side: Side::Addressee,
                    region: 9,
                },
            ],
            counters: Some(5),
        },
        C::Respond {
            by: 2,
            proposal: 1,
            accept: true,
        },
        C::Withdraw { by: 1, proposal: 1 },
        C::AdvanceMonth { period: (1936, 3) },
    ];
    for c in commands {
        let bytes = c.to_canonical_bytes();
        assert_eq!(C::decode(&mut kod_core::Decoder::new(&bytes)).unwrap(), c);
    }
    let e = DiplomacyEvent::ProposalClosed {
        proposal: 4,
        status: ProposalStatus::Countered,
    };
    let bytes = e.to_canonical_bytes();
    assert_eq!(
        DiplomacyEvent::decode(&mut kod_core::Decoder::new(&bytes)).unwrap(),
        e
    );
}

#[test]
fn invalid_arguments_are_rejected() {
    let s = fresh(1936, Mode::Realism);
    for c in [
        C::SetRecognition {
            by: 1,
            target: 1,
            recognized: true,
        },
        C::SetRecognition {
            by: 0,
            target: 1,
            recognized: true,
        },
        C::Propose {
            by: 1,
            to: 2,
            terms: vec![],
            counters: None,
        },
        C::Propose {
            by: 1,
            to: 2,
            terms: vec![Term::TradeAgreement, Term::TradeAgreement],
            counters: None,
        },
        C::RaiseDispute {
            by: 1,
            against: 2,
            region: 0,
        },
    ] {
        assert!(
            matches!(check(&s, &c), Err(CommandError::InvalidArgument(_))),
            "{c:?}"
        );
    }
    assert!(matches!(
        check(&s, &C::SeverRelations { by: 1, partner: 2 }),
        Err(CommandError::Conflict(_))
    ));
    assert!(matches!(
        check(
            &s,
            &C::Respond {
                by: 1,
                proposal: 9,
                accept: true
            }
        ),
        Err(CommandError::UnknownTarget(_))
    ));
}

#[test]
fn term_order_does_not_matter() {
    // #259: waivers end the crisis before the trade agreement is checked.
    let mut s = seed_fixture();
    let open = *s.proposals().keys().last().unwrap();
    run(
        &mut s,
        C::Respond {
            by: 1,
            proposal: open,
            accept: true,
        },
    );
    assert_eq!(s.treaty_check(1, 3), Err(TreatyBlock::Crisis));
    let id = propose(
        &mut s,
        1,
        3,
        vec![
            Term::TradeAgreement,
            Term::DropClaim {
                side: Side::Addressee,
                region: 7,
            },
            Term::DropClaim {
                side: Side::Addressee,
                region: 8,
            },
        ],
    );
    run(
        &mut s,
        C::Respond {
            by: 3,
            proposal: id,
            accept: true,
        },
    );
    assert!(s.disputes().is_empty());
    assert!(s.relation(1, 3).trade_agreement);

    // An accreditation listed before the relations it needs.
    let mut s = fresh(1936, Mode::Sandbox);
    let id = propose(
        &mut s,
        1,
        2,
        vec![
            Term::Embassy {
                side: Side::Proposer,
            },
            Term::EstablishRelations,
        ],
    );
    run(
        &mut s,
        C::Respond {
            by: 2,
            proposal: id,
            accept: true,
        },
    );
    assert!(s.accreditations().contains(&(1, 2)));
    // The stored terms keep the proposer's order.
    assert!(matches!(s.proposals()[&id].terms[0], Term::Embassy { .. }));
}

#[test]
fn demands_ask_only_the_addressee() {
    // #260 (polity 4: 3 already recognizes 1, which cannot be
    // offered again, #338)
    let mut s = seed_fixture();
    let demand = propose(
        &mut s,
        1,
        4,
        vec![
            Term::DropClaim {
                side: Side::Addressee,
                region: 7,
            },
            Term::Recognize {
                side: Side::Addressee,
            },
        ],
    );
    assert!(s.proposals()[&demand].is_demand());
    let offer = propose(
        &mut s,
        1,
        4,
        vec![
            Term::Recognize {
                side: Side::Addressee,
            },
            Term::Recognize {
                side: Side::Proposer,
            },
        ],
    );
    assert!(!s.proposals()[&offer].is_demand());
    let open = s
        .proposals()
        .iter()
        .find(|(_, p)| p.from == 3)
        .map(|(id, _)| *id)
        .unwrap();
    // Relations and treaties bind both sides: never a demand.
    assert!(!s.proposals()[&open].is_demand());
}

#[test]
fn accreditation_is_given_by_the_host() {
    // #278: an embassy of the proposer needs the addressee's accreditation.
    assert!(
        Term::Embassy {
            side: Side::Proposer
        }
        .addressee_only()
    );
    assert!(
        !Term::Embassy {
            side: Side::Addressee
        }
        .addressee_only()
    );
}

#[test]
fn dispute_events_report_the_pair_tension() {
    // #265: the undirected event carries the same tension as the pair view.
    fn dispute_tension(events: &[DiplomacyEvent]) -> u8 {
        events
            .iter()
            .find_map(|e| match e {
                DiplomacyEvent::DisputeChanged {
                    a: 1,
                    b: 2,
                    tension,
                } => Some(*tension),
                _ => None,
            })
            .expect("dispute event")
    }
    let mut s = fresh(1936, Mode::Realism);
    for region in [1, 2] {
        run(
            &mut s,
            C::RaiseDispute {
                by: 1,
                against: 2,
                region,
            },
        );
    }
    let events = run(
        &mut s,
        C::RaiseDispute {
            by: 2,
            against: 1,
            region: 3,
        },
    );
    assert_eq!(s.tension(1, 2), 50);
    assert_eq!(dispute_tension(&events), 50);
    let id = propose(
        &mut s,
        2,
        1,
        vec![Term::DropClaim {
            side: Side::Proposer,
            region: 3,
        }],
    );
    let events = run(
        &mut s,
        C::Respond {
            by: 1,
            proposal: id,
            accept: true,
        },
    );
    assert_eq!(s.tension(1, 2), 50);
    assert_eq!(dispute_tension(&events), 50);
}
