//! F-28 treaties, alliances and international organizations (#38).

use kod_core::{CommandError, Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_treaty::*;

fn run(s: &mut TreatyState, c: TreatyCommand) -> Vec<TreatyEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn refused(s: &TreatyState, c: TreatyCommand) -> String {
    let before = s.clone();
    let e = s.validate(&c).expect_err("must be refused");
    assert_eq!(s, &before);
    e.to_string()
}

fn advance(s: &mut TreatyState, years: u32) {
    for _ in 0..years {
        run(s, TreatyCommand::AdvanceYear {});
    }
}

const OWN: PartyId = PartyId(1);

/// The own country and two partners in `year`, cordial (opinion 40, trust 60).
fn world(year: Year) -> TreatyState {
    let mut s = TreatyState::new(year, "Eigenland");
    for name in ["Partnerland", "Drittland"] {
        run(&mut s, TreatyCommand::AddParty { name: name.into() });
    }
    run(
        &mut s,
        TreatyCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    for (a, b) in [(1, 2), (1, 3), (2, 3)] {
        run(
            &mut s,
            TreatyCommand::SetRelation {
                a: PartyId(a),
                b: PartyId(b),
                opinion: 40,
                trust: 60,
            },
        );
    }
    run(
        &mut s,
        TreatyCommand::SetMode {
            mode: Mode::Realism,
        },
    );
    s
}

fn draft(
    s: &mut TreatyState,
    parties: &[u32],
    years: u16,
    clauses: &[(ClauseKind, u32, u16)],
) -> TreatyId {
    let id = TreatyId(s.next_treaty);
    run(
        s,
        TreatyCommand::DraftTreaty {
            title: "Vertrag".into(),
            parties: parties.iter().map(|p| PartyId(*p)).collect(),
            years,
        },
    );
    for (kind, value, years) in clauses {
        run(
            s,
            TreatyCommand::AddClause {
                treaty: id,
                kind: *kind,
                value: *value,
                years: *years,
            },
        );
    }
    id
}

fn conclude(
    s: &mut TreatyState,
    parties: &[u32],
    years: u16,
    clauses: &[(ClauseKind, u32, u16)],
) -> TreatyId {
    let id = draft(s, parties, years, clauses);
    run(s, TreatyCommand::Propose { treaty: id });
    run(
        s,
        TreatyCommand::Ratify {
            treaty: id,
            party: OWN,
            approve: true,
        },
    );
    assert_eq!(s.treaties[&id].status, TreatyStatus::InForce);
    id
}

#[test]
fn treaty_needs_every_ratification() {
    let mut s = world(1900);
    let id = draft(&mut s, &[1, 2], 5, &[(ClauseKind::Trade, 8, 0)]);
    assert_eq!(s.treaties[&id].status, TreatyStatus::Draft);
    let ev = run(&mut s, TreatyCommand::Propose { treaty: id });
    // The partner ratifies at once; the own country has not answered yet.
    assert!(ev.contains(&TreatyEvent::Ratified {
        treaty: id,
        party: PartyId(2),
        approved: true
    }));
    let t = &s.treaties[&id];
    assert_eq!(t.status, TreatyStatus::Ratifying);
    assert_eq!(s.open_answers(t), vec![OWN]);
    assert_eq!(s.still_needed(t), 1);
    assert_eq!(s.indicators().awaiting, 1);
    // Not in force: no trust gained, no partner counted.
    assert_eq!(s.indicators().in_force, 0);
    let ev = run(
        &mut s,
        TreatyCommand::Ratify {
            treaty: id,
            party: OWN,
            approve: true,
        },
    );
    assert!(ev.contains(&TreatyEvent::TreatyInForce { treaty: id }));
    let t = &s.treaties[&id];
    assert_eq!((t.since, t.until), (Some(1900), Some(1905)));
    assert_eq!(s.relation(OWN, PartyId(2)).opinion, 40 + CONCLUSION_BONUS);
    assert_eq!(s.indicators().partners, 1);
    assert!(
        refused(
            &s,
            TreatyCommand::Ratify {
                treaty: id,
                party: OWN,
                approve: true
            }
        )
        .contains("not waiting")
    );
    // One refusal rejects the treaty.
    let other = draft(&mut s, &[1, 2, 3], 0, &[(ClauseKind::NonAggression, 0, 0)]);
    run(&mut s, TreatyCommand::Propose { treaty: other });
    let ev = run(
        &mut s,
        TreatyCommand::Ratify {
            treaty: other,
            party: OWN,
            approve: false,
        },
    );
    assert!(ev.contains(&TreatyEvent::TreatyEnded {
        treaty: other,
        status: TreatyStatus::Rejected
    }));
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn foreign_party_weighs_relations_against_burden() {
    let mut s = world(1950);
    // Cordial relations carry a trade agreement, not a currency union with military access.
    let light = draft(&mut s, &[1, 2], 0, &[(ClauseKind::Trade, 10, 0)]);
    assert!(s.willing(PartyId(2), &s.treaties[&light]));
    let heavy = draft(
        &mut s,
        &[1, 2],
        0,
        &[
            (ClauseKind::CommonCurrency, 0, 0),
            (ClauseKind::Rights, RIGHT_MILITARY_ACCESS, 0),
        ],
    );
    assert!(s.standing(PartyId(2), &s.treaties[&heavy]) < ACCEPT_THRESHOLD);
    run(&mut s, TreatyCommand::Propose { treaty: heavy });
    assert_eq!(s.treaties[&heavy].status, TreatyStatus::Rejected);
    assert!(!s.treaties[&heavy].ratifications[&PartyId(2)].approved);
    assert_eq!(s.indicators().in_force, 0);
}

#[test]
fn expired_clauses_end_and_the_term_runs_out() {
    let mut s = world(1900);
    let id = conclude(
        &mut s,
        &[1, 2],
        4,
        &[
            (ClauseKind::Trade, 8, 0),
            (ClauseKind::Rights, RIGHT_TRANSIT, 2),
        ],
    );
    assert_eq!(s.treaties[&id].clauses[1].ends, Some(1902));
    advance(&mut s, 1);
    assert!(s.treaties[&id].has_active(ClauseKind::Rights));
    let mut ev = Vec::new();
    ev.extend(run(&mut s, TreatyCommand::AdvanceYear {}));
    assert!(ev.contains(&TreatyEvent::ClauseExpired {
        treaty: id,
        index: 1
    }));
    assert!(!s.treaties[&id].has_active(ClauseKind::Rights));
    assert!(s.treaties[&id].has_active(ClauseKind::Trade));
    assert_eq!(s.treaties[&id].status, TreatyStatus::InForce);
    advance(&mut s, 2);
    let t = &s.treaties[&id];
    assert_eq!((t.status, t.ended), (TreatyStatus::Expired, Some(1904)));
    assert!(t.clauses.iter().all(|c| c.ended));
    // An expired alliance clause ends the alliance, the treaty goes on.
    let pact = conclude(
        &mut s,
        &[1, 2, 3],
        0,
        &[
            (ClauseKind::Alliance, 0, 3),
            (ClauseKind::NonAggression, 0, 0),
        ],
    );
    let alliance = s.alliances.values().find(|a| a.treaty == pact).unwrap().id;
    assert_eq!(s.indicators().alliances, 1);
    advance(&mut s, 3);
    assert_eq!(s.alliances[&alliance].ended, Some(1907));
    assert_eq!(s.treaties[&pact].status, TreatyStatus::InForce);
    assert_eq!(s.indicators().alliances, 0);
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn breach_is_recorded_and_hurts_relations() {
    let mut s = world(1900);
    let id = conclude(&mut s, &[1, 2], 10, &[(ClauseKind::Alliance, 0, 0)]);
    let before = s.relation(OWN, PartyId(2));
    let third = s.relation(PartyId(2), PartyId(3));
    let ev = run(
        &mut s,
        TreatyCommand::Breach {
            treaty: id,
            party: PartyId(2),
        },
    );
    assert!(ev.contains(&TreatyEvent::TreatyBreached {
        treaty: id,
        party: PartyId(2),
        arbitrated: false
    }));
    let t = &s.treaties[&id];
    assert_eq!((t.status, t.ended), (TreatyStatus::Broken, Some(1900)));
    assert_eq!(
        s.breaches,
        vec![Breach {
            treaty: id,
            party: PartyId(2),
            kind: ClauseKind::Alliance,
            year: 1900,
            arbitrated: false,
            compensation: 0
        }]
    );
    let after = s.relation(OWN, PartyId(2));
    assert_eq!(after.opinion, before.opinion - BREACH_OPINION);
    assert_eq!(
        i16::from(after.trust),
        i16::from(before.trust) - BREACH_TRUST
    );
    // Every other state trusts the breaker less.
    assert_eq!(
        i16::from(s.relation(PartyId(2), PartyId(3)).trust),
        i16::from(third.trust) - REPUTATION_TRUST
    );
    assert!(s.alliances.values().all(|a| a.ended == Some(1900)));
    // A broken treaty can be neither broken again nor left.
    assert!(
        refused(
            &s,
            TreatyCommand::Withdraw {
                treaty: id,
                party: OWN
            }
        )
        .contains("not in force")
    );
    // The breaker is less willing to be trusted with the next treaty.
    let next = draft(&mut s, &[1, 2], 0, &[(ClauseKind::Alliance, 0, 0)]);
    assert!(!s.willing(PartyId(2), &s.treaties[&next]));
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn arbitration_awards_compensation_and_keeps_the_treaty() {
    let mut s = world(1900);
    let id = conclude(
        &mut s,
        &[1, 2],
        10,
        &[(ClauseKind::Trade, 20, 0), (ClauseKind::Arbitration, 0, 0)],
    );
    let before = s.relation(OWN, PartyId(2));
    run(
        &mut s,
        TreatyCommand::Breach {
            treaty: id,
            party: PartyId(2),
        },
    );
    assert_eq!(s.treaties[&id].status, TreatyStatus::InForce);
    let b = s.breaches[0];
    assert!(b.arbitrated);
    assert_eq!(b.compensation, COMPENSATION);
    assert_eq!(b.kind, ClauseKind::Trade);
    assert_eq!(s.compensation_received, COMPENSATION);
    assert_eq!(
        s.relation(OWN, PartyId(2)).opinion,
        before.opinion - ARBITRATED_OPINION
    );
    // The own country pays when it breaks.
    run(
        &mut s,
        TreatyCommand::Breach {
            treaty: id,
            party: OWN,
        },
    );
    assert_eq!(s.compensation_paid, COMPENSATION);
    assert_eq!(s.indicators().breaches, 2);
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn withdrawal_takes_a_year_of_notice() {
    let mut s = world(1900);
    let multi = conclude(&mut s, &[1, 2, 3], 0, &[(ClauseKind::Alliance, 0, 0)]);
    let bilateral = conclude(&mut s, &[1, 2], 0, &[(ClauseKind::NonAggression, 0, 0)]);
    let ev = run(
        &mut s,
        TreatyCommand::Withdraw {
            treaty: multi,
            party: PartyId(3),
        },
    );
    assert!(ev.contains(&TreatyEvent::NoticeGiven {
        treaty: multi,
        party: PartyId(3),
        until: 1901
    }));
    assert!(
        refused(
            &s,
            TreatyCommand::Withdraw {
                treaty: multi,
                party: PartyId(3)
            }
        )
        .contains("already")
    );
    run(
        &mut s,
        TreatyCommand::Withdraw {
            treaty: bilateral,
            party: OWN,
        },
    );
    // Still bound during the notice.
    assert!(s.treaties[&multi].includes(PartyId(3)));
    let ev = run(&mut s, TreatyCommand::AdvanceYear {});
    assert!(ev.contains(&TreatyEvent::PartyLeft {
        treaty: multi,
        party: PartyId(3)
    }));
    assert_eq!(s.treaties[&multi].parties, vec![OWN, PartyId(2)]);
    assert_eq!(s.treaties[&multi].status, TreatyStatus::InForce);
    let alliance = s.alliances.values().find(|a| a.treaty == multi).unwrap();
    assert_eq!(alliance.members, vec![OWN, PartyId(2)]);
    assert_eq!(s.treaties[&bilateral].status, TreatyStatus::Terminated);
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn epoch_rules_and_sandbox() {
    let mut s = world(1800);
    let id = draft(&mut s, &[1, 2], 0, &[]);
    assert!(
        refused(
            &s,
            TreatyCommand::AddClause {
                treaty: id,
                kind: ClauseKind::CommonCurrency,
                value: 0,
                years: 0
            }
        )
        .contains("epoch")
    );
    assert!(
        refused(
            &s,
            TreatyCommand::FoundOrganization {
                name: "Liga".into(),
                purpose: Purpose::General,
                fee: 10,
                majority: 666,
                founder: OWN
            }
        )
        .contains("epoch")
    );
    run(
        &mut s,
        TreatyCommand::AddClause {
            treaty: id,
            kind: ClauseKind::Arbitration,
            value: 0,
            years: 0,
        },
    );
    let mut old = world(1700);
    let early = draft(&mut old, &[1, 2], 0, &[]);
    assert!(
        refused(
            &old,
            TreatyCommand::AddClause {
                treaty: early,
                kind: ClauseKind::Arbitration,
                value: 0,
                years: 0
            }
        )
        .contains("epoch")
    );
    assert!(
        refused(
            &old,
            TreatyCommand::SetRelation {
                a: OWN,
                b: PartyId(2),
                opinion: 0,
                trust: 0
            }
        )
        .contains("sandbox")
    );
    run(
        &mut old,
        TreatyCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    run(
        &mut old,
        TreatyCommand::AddClause {
            treaty: early,
            kind: ClauseKind::CommonCurrency,
            value: 0,
            years: 0,
        },
    );
    run(
        &mut old,
        TreatyCommand::FoundOrganization {
            name: "Liga".into(),
            purpose: Purpose::Currency,
            fee: 10,
            majority: 666,
            founder: OWN,
        },
    );
    // Back in realism, a proposal with a clause of a later epoch is refused.
    run(
        &mut old,
        TreatyCommand::SetMode {
            mode: Mode::Realism,
        },
    );
    assert!(refused(&old, TreatyCommand::Propose { treaty: early }).contains("epoch"));
}

#[test]
fn validation_of_drafts() {
    let mut s = world(1900);
    assert!(
        refused(
            &s,
            TreatyCommand::DraftTreaty {
                title: "Ohne uns".into(),
                parties: vec![PartyId(2), PartyId(3)],
                years: 0
            }
        )
        .contains("own country")
    );
    for parties in [vec![OWN], vec![OWN, OWN], vec![OWN, PartyId(9)]] {
        assert!(
            s.validate(&TreatyCommand::DraftTreaty {
                title: "x".into(),
                parties,
                years: 0
            })
            .is_err()
        );
    }
    assert!(matches!(
        s.validate(&TreatyCommand::DraftTreaty {
            title: " ".into(),
            parties: vec![OWN, PartyId(2)],
            years: 0
        }),
        Err(CommandError::InvalidArgument(_))
    ));
    let id = draft(&mut s, &[1, 2], 5, &[(ClauseKind::Trade, 8, 0)]);
    assert!(
        refused(
            &s,
            TreatyCommand::AddClause {
                treaty: id,
                kind: ClauseKind::Trade,
                value: 9,
                years: 0
            }
        )
        .contains("already")
    );
    assert!(
        refused(
            &s,
            TreatyCommand::AddClause {
                treaty: id,
                kind: ClauseKind::Rights,
                value: 0,
                years: 6
            }
        )
        .contains("longer")
    );
    assert!(
        refused(
            &s,
            TreatyCommand::AddClause {
                treaty: id,
                kind: ClauseKind::Trade,
                value: 0,
                years: 0
            }
        )
        .contains("range")
    );
    run(
        &mut s,
        TreatyCommand::InviteParty {
            treaty: id,
            party: PartyId(3),
        },
    );
    run(
        &mut s,
        TreatyCommand::SetTitle {
            treaty: id,
            title: "Dreierabkommen".into(),
        },
    );
    run(
        &mut s,
        TreatyCommand::SetTerm {
            treaty: id,
            years: 0,
        },
    );
    run(
        &mut s,
        TreatyCommand::RemoveClause {
            treaty: id,
            index: 0,
        },
    );
    assert!(refused(&s, TreatyCommand::Propose { treaty: id }).contains("clause"));
    run(
        &mut s,
        TreatyCommand::AddClause {
            treaty: id,
            kind: ClauseKind::MembershipFee,
            value: 300,
            years: 0,
        },
    );
    assert!(
        refused(
            &s,
            TreatyCommand::SetClause {
                treaty: id,
                index: 0,
                value: 0,
                years: 0
            }
        )
        .contains("range")
    );
    run(
        &mut s,
        TreatyCommand::SetClause {
            treaty: id,
            index: 0,
            value: 400,
            years: 0,
        },
    );
    run(&mut s, TreatyCommand::Propose { treaty: id });
    assert!(
        refused(
            &s,
            TreatyCommand::SetTerm {
                treaty: id,
                years: 3
            }
        )
        .contains("draft")
    );
    run(
        &mut s,
        TreatyCommand::Ratify {
            treaty: id,
            party: OWN,
            approve: true,
        },
    );
    assert_eq!(s.treaties[&id].title, "Dreierabkommen");
    assert_eq!(s.indicators().fees, 400);
    advance(&mut s, 2);
    assert_eq!(s.fees_paid, 800);
    let gone = draft(&mut s, &[1, 3], 0, &[]);
    run(&mut s, TreatyCommand::DiscardDraft { treaty: gone });
    assert!(!s.treaties.contains_key(&gone));
}

#[test]
fn proposals_lapse_after_two_years() {
    let mut s = world(1900);
    let id = draft(&mut s, &[1, 2], 0, &[(ClauseKind::NonAggression, 0, 0)]);
    run(&mut s, TreatyCommand::Propose { treaty: id });
    advance(&mut s, 1);
    assert_eq!(s.treaties[&id].status, TreatyStatus::Ratifying);
    advance(&mut s, 1);
    assert_eq!(
        (s.treaties[&id].status, s.treaties[&id].ended),
        (TreatyStatus::Rejected, Some(1902))
    );
}

#[test]
fn organizations_admit_by_majority() {
    let mut s = world(1920);
    for name in ["Viertland", "Fünftland"] {
        run(&mut s, TreatyCommand::AddParty { name: name.into() });
    }
    let org = OrganizationId(1);
    run(
        &mut s,
        TreatyCommand::FoundOrganization {
            name: "Liga".into(),
            purpose: Purpose::General,
            fee: 500,
            majority: 666,
            founder: OWN,
        },
    );
    // Partnerland joins: the own country, the only member, must ratify.
    let first = TreatyId(s.next_treaty);
    run(
        &mut s,
        TreatyCommand::ApplyMembership {
            organization: org,
            party: PartyId(2),
        },
    );
    assert_eq!(s.treaties[&first].status, TreatyStatus::Ratifying);
    assert!(
        refused(
            &s,
            TreatyCommand::ApplyMembership {
                organization: org,
                party: PartyId(2)
            }
        )
        .contains("pending")
    );
    run(
        &mut s,
        TreatyCommand::Ratify {
            treaty: first,
            party: OWN,
            approve: true,
        },
    );
    assert!(s.organizations[&org].members.contains_key(&PartyId(2)));
    run(
        &mut s,
        TreatyCommand::ApplyMembership {
            organization: org,
            party: PartyId(3),
        },
    );
    let second = TreatyId(s.next_treaty - 1);
    run(
        &mut s,
        TreatyCommand::Ratify {
            treaty: second,
            party: OWN,
            approve: true,
        },
    );
    assert!(s.organizations[&org].members.contains_key(&PartyId(3)));
    // Three members, two thirds: two must ratify. Viertland is disliked by
    // Partnerland and Drittland, so it is refused even though the own country agrees.
    run(
        &mut s,
        TreatyCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    for b in [2, 3] {
        run(
            &mut s,
            TreatyCommand::SetRelation {
                a: PartyId(4),
                b: PartyId(b),
                opinion: -60,
                trust: 10,
            },
        );
    }
    let rejected = TreatyId(s.next_treaty);
    run(
        &mut s,
        TreatyCommand::ApplyMembership {
            organization: org,
            party: PartyId(4),
        },
    );
    assert_eq!(s.organizations[&org].needed(), 2);
    assert_eq!(s.treaties[&rejected].status, TreatyStatus::Rejected);
    // Fünftland is liked by Partnerland only: with the own vote that is a majority.
    run(
        &mut s,
        TreatyCommand::SetRelation {
            a: PartyId(5),
            b: PartyId(2),
            opinion: 60,
            trust: 80,
        },
    );
    run(
        &mut s,
        TreatyCommand::SetRelation {
            a: PartyId(5),
            b: PartyId(3),
            opinion: -60,
            trust: 10,
        },
    );
    let admitted = TreatyId(s.next_treaty);
    run(
        &mut s,
        TreatyCommand::ApplyMembership {
            organization: org,
            party: PartyId(5),
        },
    );
    assert_eq!(s.treaties[&admitted].status, TreatyStatus::Ratifying);
    assert_eq!(s.still_needed(&s.treaties[&admitted]), 1);
    run(
        &mut s,
        TreatyCommand::Ratify {
            treaty: admitted,
            party: OWN,
            approve: true,
        },
    );
    assert_eq!(s.organizations[&org].members.len(), 4);
    assert_eq!(s.indicators().memberships, 1);
    advance(&mut s, 1);
    assert_eq!(s.fees_paid, 500);
    assert_eq!(s.organizations[&org].members[&PartyId(2)].paid, 500);
    run(
        &mut s,
        TreatyCommand::LeaveOrganization {
            organization: org,
            party: PartyId(2),
        },
    );
    assert!(!s.organizations[&org].members.contains_key(&PartyId(2)));
    assert_eq!(s.treaties[&first].status, TreatyStatus::Terminated);
    assert!(
        refused(
            &s,
            TreatyCommand::Withdraw {
                treaty: admitted,
                party: OWN
            }
        )
        .contains("organization")
    );
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn seed_fixture_shows_every_state() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.year, 1936);
    assert_eq!(s.parties.len(), 5);
    let by_title = |title: &str| s.treaties.values().find(|t| t.title == title).unwrap();
    let trade = by_title("Handelsabkommen mit dem Westbund");
    assert_eq!(
        (trade.status, trade.since, trade.until),
        (TreatyStatus::InForce, Some(1933), Some(1938))
    );
    assert!(by_title("Nichtangriffspakt mit dem Nordreich").has_active(ClauseKind::Arbitration));
    let south = by_title("Bündnis des Südens");
    assert!(south.has_active(ClauseKind::Alliance) && !south.has_active(ClauseKind::Rights));
    assert_eq!(
        by_title("Fischereiabkommen mit dem Nordreich").status,
        TreatyStatus::Broken
    );
    assert_eq!(s.breaches.len(), 1);
    let offer = by_title("Schiedsabkommen mit dem Westbund");
    assert_eq!(offer.status, TreatyStatus::Ratifying);
    assert_eq!(s.open_answers(offer), vec![s.own]);
    let draft = by_title("Handelsabkommen mit der Ostmark");
    assert_eq!((draft.status, draft.years), (TreatyStatus::Draft, 5));
    assert_eq!(
        (draft.clauses[0].kind, draft.clauses[0].value),
        (ClauseKind::Trade, 8)
    );
    let ind = s.indicators();
    assert_eq!(
        (
            ind.in_force,
            ind.awaiting,
            ind.drafts,
            ind.alliances,
            ind.memberships
        ),
        (3, 1, 1, 1, 1)
    );
    assert_eq!(s.organizations.len(), 2);
    let union = s
        .organizations
        .values()
        .find(|o| o.name == "Zollunion des Nordens")
        .unwrap();
    assert!(!union.members.contains_key(&s.own) && union.members.contains_key(&PartyId(5)));
    assert!(!s.log.is_empty());
}

#[test]
fn seed_fixture_follows_the_epoch() {
    for year in [-3000, 800, 1500, 1800, 1870, 1900, 2020, 5000] {
        let s = seed_fixture_at(year);
        assert!(s.check().is_empty(), "{year}: {:?}", s.check());
        assert_eq!(s.year, year);
        for t in s.treaties.values() {
            for c in &t.clauses {
                assert!(
                    c.kind.since().is_none_or(|y| y <= t.created),
                    "{year}: {} has {:?}",
                    t.title,
                    c.kind
                );
            }
        }
        assert_eq!(
            s.organizations.is_empty(),
            year - 3 < ORGANIZATION_SINCE,
            "{year}"
        );
        assert_eq!(s.indicators().in_force, 3, "{year}");
        assert_eq!(s.indicators().awaiting, 1, "{year}");
    }
}

#[test]
fn state_round_trips() {
    let mut s = seed_fixture();
    advance(&mut s, 3);
    let mut enc = Encoder::new();
    s.encode(&mut enc);
    let bytes = enc.finish();
    assert_eq!(TreatyState::decode(&mut Decoder::new(&bytes)).unwrap(), s);
    let sim = Simulation::<TreatyDomain>::new(0, SimDate::new_year(1936).unwrap(), s.clone());
    let file = SaveFile::write(&sim);
    assert_eq!(SaveFile::load::<TreatyDomain>(&file).unwrap().state(), &s);
    for cmd in [
        TreatyCommand::AdvanceYear {},
        TreatyCommand::AddClause {
            treaty: TreatyId(3),
            kind: ClauseKind::Rights,
            value: 2,
            years: 4,
        },
        TreatyCommand::DraftTreaty {
            title: "t".into(),
            parties: vec![PartyId(1), PartyId(2)],
            years: 7,
        },
        TreatyCommand::SetRelation {
            a: PartyId(1),
            b: PartyId(2),
            opinion: -7,
            trust: 9,
        },
    ] {
        let mut enc = Encoder::new();
        cmd.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(TreatyCommand::decode(&mut Decoder::new(&b)).unwrap(), cmd);
    }
    for e in [
        TreatyEvent::YearSimulated { year: -4 },
        TreatyEvent::TreatyEnded {
            treaty: TreatyId(2),
            status: TreatyStatus::Broken,
        },
    ] {
        let mut enc = Encoder::new();
        e.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(TreatyEvent::decode(&mut Decoder::new(&b)).unwrap(), e);
    }
    assert_eq!(
        s.answer(&TreatyQuery::Check),
        TreatyAnswer::Check(Vec::new())
    );
    assert!(matches!(
        s.answer(&TreatyQuery::Status {
            treaty: TreatyId(1)
        }),
        TreatyAnswer::Status(Some(TreatyStatus::Broken))
    ));
    // Years pass deterministically.
    let mut a = seed_fixture();
    let mut b = seed_fixture();
    advance(&mut a, 5);
    advance(&mut b, 5);
    assert_eq!(a, b);
}
