use std::collections::BTreeSet;

use kod_ai::*;
use kod_budget::{BudgetCommand, Category, FiscalDate, TaxKind};
use kod_core::{ActorId, CommandError, Decode, Decoder, Domain, Encode};
use kod_diplomacy::{DiplomacyCommand, Term};

const PLAYER: ActorId = ActorId::new(2);

fn advance(w: &mut AiWorld, months: u32) {
    for _ in 0..months {
        let period = w.period();
        w.execute(&AiCommand::AdvanceMonth { period })
            .unwrap_or_else(|e| panic!("{period:?}: {e:?}"));
    }
}

fn act(polity: PolityRef, command: PolityCommand) -> AiCommand {
    AiCommand::Act { polity, command }
}

fn date(w: &AiWorld) -> FiscalDate {
    FiscalDate {
        year: w.period().0,
        month: w.period().1,
        day: 1,
    }
}

#[test]
fn ai_and_players_share_the_commands_and_rules() {
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    // The AI polities planned and spent their budget through the same commands.
    assert!(w.plan(2).is_some());
    assert!(w.log().iter().any(|d| d.polity == 2
        && d.action == ActionKind::Budget
        && d.outcome == Outcome::Executed));
    // A player may act only for its own polity ...
    let today = date(&w);
    let spend = |polity| {
        act(
            polity,
            PolityCommand::Budget(BudgetCommand::Spend {
                polity,
                currency: CURRENCY,
                category: Category::Military,
                amount: 1,
                date: today,
                memo: "Test".to_owned(),
            }),
        )
    };
    assert_eq!(w.validate(&spend(2)), Err(CommandError::Unauthorized));
    let foreign = act(
        1,
        PolityCommand::Budget(BudgetCommand::Spend {
            polity: 2,
            currency: CURRENCY,
            category: Category::Military,
            amount: 1,
            date: today,
            memo: "Test".to_owned(),
        }),
    );
    assert_eq!(w.validate(&foreign), Err(CommandError::Unauthorized));
    // ... and under the same resource rules as the AI: no spending without a
    // released budget, nothing dated outside the open month, no host inputs.
    assert!(matches!(
        w.validate(&spend(1)),
        Err(CommandError::Conflict(_))
    ));
    let backdated = act(
        1,
        PolityCommand::Budget(BudgetCommand::ServiceDebt {
            polity: 1,
            currency: CURRENCY,
            date: FiscalDate {
                year: 1935,
                month: 12,
                day: 1,
            },
        }),
    );
    assert!(matches!(
        w.validate(&backdated),
        Err(CommandError::Conflict(_))
    ));
    let base = act(
        1,
        PolityCommand::Budget(BudgetCommand::SetTaxBase {
            polity: 1,
            kind: TaxKind::Land,
            year: 1936,
            base: 1,
        }),
    );
    assert_eq!(w.validate(&base), Err(CommandError::Unauthorized));
    // The player plans and releases a budget like the AI did, then spends.
    let mut spending = std::collections::BTreeMap::new();
    spending.insert(Category::Military, 1_000);
    w.execute(&act(
        1,
        PolityCommand::Budget(BudgetCommand::PlanBudget {
            polity: 1,
            currency: CURRENCY,
            year: 1936,
            spending,
            revenue: 0,
            borrowing: 0,
        }),
    ))
    .unwrap();
    w.execute(&act(
        1,
        PolityCommand::Budget(BudgetCommand::ReleaseBudget {
            polity: 1,
            currency: CURRENCY,
            year: 1936,
        }),
    ))
    .unwrap();
    w.execute(&spend(1)).unwrap();
    // A player-controlled polity gets no AI decisions.
    advance(&mut w, 13);
    assert!(!w.log().iter().any(|d| d.polity == 1));
    // Handing it to the AI makes it decide at the next turn.
    w.execute(&AiCommand::SetControl {
        polity: 1,
        control: Control::Ai,
    })
    .unwrap();
    advance(&mut w, 12);
    assert!(
        w.log()
            .iter()
            .any(|d| d.polity == 1 && d.action == ActionKind::Budget)
    );
}

#[test]
fn month_close_is_system_only() {
    let w = seed_fixture();
    let c = AiCommand::AdvanceMonth { period: w.period() };
    assert_eq!(
        AiDomain::validate(&w, PLAYER, &c),
        Err(CommandError::Unauthorized)
    );
    assert_eq!(AiDomain::validate(&w, ActorId::SYSTEM, &c), Ok(()));
    let wrong = AiCommand::AdvanceMonth { period: (1936, 2) };
    assert!(matches!(w.validate(&wrong), Err(CommandError::Conflict(_))));
}

#[test]
fn decisions_are_reproducible() {
    let mut a = seed_fixture();
    let mut b = seed_fixture();
    advance(&mut a, 30);
    advance(&mut b, 30);
    assert_eq!(a.to_canonical_bytes(), b.to_canonical_bytes());
    assert_eq!(a.log(), b.log());
    assert!(!a.log().is_empty());
}

#[test]
fn decisions_respect_the_budget_and_are_explained() {
    let mut w = seed_fixture();
    advance(&mut w, 18);
    let mut per_turn = std::collections::BTreeMap::new();
    for d in w.log() {
        // Fiscal (January) and diplomatic turns have their own budget.
        let fiscal = matches!(
            d.action,
            ActionKind::Budget | ActionKind::Reform | ActionKind::PayArrears
        );
        *per_turn.entry((d.polity, d.period, fiscal)).or_insert(0u8) += 1;
        if d.action != ActionKind::Budget {
            assert!(d.score.total() > 0, "{d:?}");
        }
        assert!(d.score.priority <= 100 && d.score.fit <= 100);
    }
    for ((polity, _, _), n) in per_turn {
        assert!(n <= w.agents()[&polity].decisions, "polity {polity}: {n}");
    }
}

#[test]
fn knowledge_is_limited_to_contacts_and_offers() {
    let mut w = seed_world(10, Mode::Realism, (1936, 1), true);
    let k = w.knowledge(5).unwrap();
    let contacts: BTreeSet<PolityRef> = w.agents()[&5].contacts.clone();
    assert_eq!(
        k.observed.keys().copied().collect::<BTreeSet<_>>(),
        contacts
    );
    assert!(!contacts.contains(&1));
    // Polity 1 (player) is far away; its offer makes polity 5 aware of it.
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 5,
            terms: vec![Term::EstablishRelations],
            counters: None,
        }),
    ))
    .unwrap();
    advance(&mut w, 1);
    assert!(w.agents()[&5].contacts.contains(&1));
    assert!(
        w.log()
            .iter()
            .any(|d| d.polity == 5 && d.action == ActionKind::Respond && d.target == 1)
    );
}

#[test]
fn sandbox_controls_the_agents() {
    let w = seed_fixture();
    let traits = AiCommand::SetTraits {
        polity: 3,
        traits: Traits {
            thrift: 100,
            openness: 0,
            ambition: 0,
        },
    };
    assert!(matches!(
        w.validate(&traits),
        Err(CommandError::Conflict(_))
    ));
    let mut s = seed_world(4, Mode::Sandbox, (1450, 1), false);
    s.execute(&traits).unwrap();
    assert_eq!(s.agents()[&3].traits.thrift, 100);
    assert!(matches!(
        s.validate(&AiCommand::SetDecisionBudget {
            polity: 3,
            decisions: 9
        }),
        Err(CommandError::InvalidArgument(_))
    ));
    s.execute(&AiCommand::SetDecisionBudget {
        polity: 3,
        decisions: 1,
    })
    .unwrap();
    assert!(
        w.validate(&AiCommand::SetControl {
            polity: 99,
            control: Control::Ai
        })
        .is_err()
    );
}

#[test]
fn world_round_trips_and_rejects_corruption() {
    let mut w = seed_fixture();
    advance(&mut w, 14);
    let bytes = w.to_canonical_bytes();
    let back = AiWorld::decode(&mut Decoder::new(&bytes)).unwrap();
    assert_eq!(back, w);
    let n = bytes.len();
    let mut corrupt = bytes;
    corrupt.truncate(n - 2);
    assert!(AiWorld::decode(&mut Decoder::new(&corrupt)).is_err());
    let events = {
        let mut x = seed_fixture();
        let period = x.period();
        x.execute(&AiCommand::AdvanceMonth { period }).unwrap()
    };
    for e in &events {
        let b = e.to_canonical_bytes();
        assert_eq!(&AiEvent::decode(&mut Decoder::new(&b)).unwrap(), e);
    }
}

#[test]
fn twenty_states_run_a_century() {
    let mut w = seed_fixture();
    assert_eq!(w.agents().len(), 20);
    advance(&mut w, 1_200);
    assert_eq!(w.period(), (2036, 1));
    assert_eq!(w.months(), 1_200);
    let mut relations = 0;
    let mut trade = 0;
    for p in w.agents().keys() {
        assert!(w.budget().cash(*p, CURRENCY) >= 0);
        let e = w.economy(*p).unwrap();
        assert!(e.output > 0);
        assert_eq!(w.plan(*p).unwrap().year, 2036);
        for q in w.agents().keys() {
            if p < q {
                let r = w.diplomacy().relation(*p, *q);
                relations += usize::from(r.relations);
                trade += usize::from(r.trade_agreement);
            }
        }
    }
    assert!(relations >= 20, "relations {relations}");
    assert!(trade >= 10, "trade agreements {trade}");
    assert!(w.log().len() <= LOG_CAPACITY);
    let bytes = w.to_canonical_bytes();
    assert_eq!(AiWorld::decode(&mut Decoder::new(&bytes)).unwrap(), w);
}

#[test]
fn the_last_reachable_month_still_loads() {
    // #292: the world stops one month before the last supported month, so
    // every saved state has a successor and loads again.
    let last = *kod_budget::YEAR_RANGE.end();
    let mut w = AiWorld::new(Mode::Sandbox, (last, 10)).unwrap();
    advance(&mut w, 1);
    assert_eq!(w.period(), (last, 11));
    let period = w.period();
    assert!(w.execute(&AiCommand::AdvanceMonth { period }).is_err());
    let bytes = w.to_canonical_bytes();
    assert_eq!(AiWorld::decode(&mut Decoder::new(&bytes)).unwrap(), w);
}
