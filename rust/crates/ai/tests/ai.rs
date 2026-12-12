use std::collections::BTreeSet;

use kod_ai::*;
use kod_budget::{BudgetCommand, Category, FiscalDate, TaxKind};
use kod_core::{ActorId, CommandError, Decode, Decoder, Domain, Encode};
use kod_diplomacy::{DiplomacyCommand, ProposalStatus, Side, Term};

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
fn both_sides_learn_an_accepted_offer_at_once() {
    // #316: the proposer's knowledge follows the addressee's answer.
    let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 2,
        control: Control::Player,
    })
    .unwrap();
    assert!(w.agents()[&1].contacts.contains(&2));
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 2,
            terms: vec![Term::EstablishRelations],
            counters: None,
        }),
    ))
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    w.execute(&act(
        2,
        PolityCommand::Diplomacy(DiplomacyCommand::Respond {
            by: 2,
            proposal: id,
            accept: true,
        }),
    ))
    .unwrap();
    let seen = &w.knowledge(1).unwrap().observed[&2];
    assert!(seen.relations);
    let seen = &w.knowledge(2).unwrap().observed[&1];
    assert!(seen.relations);
}

#[test]
fn the_proposer_learns_its_partner() {
    // #319: an offer to a distant state makes it a contact of the proposer.
    let mut w = seed_world(20, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 10,
        control: Control::Player,
    })
    .unwrap();
    assert!(!w.agents()[&1].contacts.contains(&10));
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 10,
            terms: vec![Term::EstablishRelations],
            counters: None,
        }),
    ))
    .unwrap();
    assert!(w.agents()[&1].contacts.contains(&10));
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    w.execute(&act(
        10,
        PolityCommand::Diplomacy(DiplomacyCommand::Respond {
            by: 10,
            proposal: id,
            accept: true,
        }),
    ))
    .unwrap();
    assert!(w.knowledge(1).unwrap().observed[&10].relations);
    advance(&mut w, 1);
    assert!(w.knowledge(1).unwrap().observed[&10].relations);
    let bytes = w.to_canonical_bytes();
    assert_eq!(AiWorld::decode(&mut Decoder::new(&bytes)).unwrap(), w);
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

fn plan_and_release(
    w: &mut AiWorld,
    polity: PolityRef,
    year: i32,
    category: Category,
    amount: i64,
    borrowing: i64,
) {
    let mut spending = std::collections::BTreeMap::new();
    spending.insert(category, amount);
    w.execute(&act(
        polity,
        PolityCommand::Budget(BudgetCommand::PlanBudget {
            polity,
            currency: CURRENCY,
            year,
            spending,
            revenue: 0,
            borrowing,
        }),
    ))
    .unwrap();
    w.execute(&act(
        polity,
        PolityCommand::Budget(BudgetCommand::ReleaseBudget {
            polity,
            currency: CURRENCY,
            year,
        }),
    ))
    .unwrap();
}

#[test]
fn the_fiscal_review_shows_the_taxes_just_collected() {
    // #288: the January turn collects last year's taxes; the review shows them.
    let mut w = seed_world(4, Mode::Realism, (1936, 1), false);
    advance(&mut w, 12);
    let collected: i64 = TaxKind::ALL
        .iter()
        .map(|k| {
            -w.budget()
                .flow(2, CURRENCY, kod_budget::AccountKind::Tax(*k), 1937)
        })
        .sum();
    assert!(collected > 0);
    assert_eq!(w.knowledge(2).unwrap().fiscal.revenue, collected);
}

#[test]
fn the_plan_rests_on_expected_taxes_not_on_reserves() {
    // #289: the budget records the expected taxes, and spending is a share of
    // them however much cash is in reserve.
    let w = seed_world(4, Mode::Realism, (1936, 1), false);
    let budget = &w.budget().budgets[&((2, CURRENCY), 1936)];
    assert!(budget.revenue > 0);
    let planned: i64 = budget.spending.values().sum();
    assert!(planned <= budget.revenue + budget.borrowing);
    let cash = w.knowledge(2).unwrap().fiscal.cash;
    assert!(cash > 0);
}

#[test]
fn a_rejected_plan_leaves_the_existing_budget_in_view() {
    // #290: the player released next year's budget; the AI's own plan for
    // that year is rejected, and the view keeps the released one.
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    plan_and_release(&mut w, 1, 1937, Category::Health, 1_234, 0);
    w.execute(&AiCommand::SetControl {
        polity: 1,
        control: Control::Ai,
    })
    .unwrap();
    advance(&mut w, 12);
    let plan = w.plan(1).expect("plan");
    let budget = &w.budget().budgets[&((1, CURRENCY), 1937)];
    assert_eq!(plan.year, 1937);
    assert_eq!(plan.spending, budget.spending);
    assert_eq!(plan.spending.get(&Category::Health), Some(&1_234));
}

#[test]
fn extreme_infrastructure_spending_does_not_overflow_growth() {
    // #291: output 1 and the largest bond spent on infrastructure.
    let mut w = AiWorld::new(Mode::Sandbox, (1936, 1)).unwrap();
    w.add_polity(
        1,
        Agent {
            control: Control::Player,
            traits: Traits {
                thrift: 50,
                openness: 50,
                ambition: 50,
            },
            decisions: 3,
            contacts: BTreeSet::new(),
        },
        1,
    )
    .unwrap();
    let today = date(&w);
    let amount = kod_budget::MAX_AMOUNT;
    plan_and_release(&mut w, 1, 1936, Category::Infrastructure, amount, amount);
    w.execute(&act(
        1,
        PolityCommand::Budget(BudgetCommand::IssueBond {
            polity: 1,
            currency: CURRENCY,
            principal: amount,
            coupon_bp: 500,
            years: 10,
            date: today,
        }),
    ))
    .unwrap();
    w.execute(&act(
        1,
        PolityCommand::Budget(BudgetCommand::Spend {
            polity: 1,
            currency: CURRENCY,
            category: Category::Infrastructure,
            amount,
            date: today,
            memo: "Test".to_owned(),
        }),
    ))
    .unwrap();
    advance(&mut w, 12);
    // Base growth 150 bp plus at most 250 bp from infrastructure.
    assert!(w.economy(1).unwrap().output >= 1);
}

#[test]
fn the_review_counts_taxes_collected_early() {
    // #298: the player collects 1936's taxes in 1936, then hands the state
    // to the AI; the January review still shows them.
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    let today = date(&w);
    w.execute(&act(
        1,
        PolityCommand::Budget(BudgetCommand::CollectTaxes {
            polity: 1,
            currency: CURRENCY,
            year: 1936,
            enforcement: ENFORCEMENT,
            date: today,
        }),
    ))
    .unwrap();
    let collected: i64 = TaxKind::ALL
        .iter()
        .map(|k| {
            -w.budget()
                .flow(1, CURRENCY, kod_budget::AccountKind::Tax(*k), 1936)
        })
        .sum();
    assert!(collected > 0);
    w.execute(&AiCommand::SetControl {
        polity: 1,
        control: Control::Ai,
    })
    .unwrap();
    advance(&mut w, 12);
    assert_eq!(w.knowledge(1).unwrap().fiscal.revenue, collected);
}

#[test]
fn the_expected_taxes_round_per_kind_like_the_collection() {
    // #300: a tiny economy where summing before rounding would differ.
    let mut w = AiWorld::new(Mode::Sandbox, (1936, 1)).unwrap();
    w.add_polity(
        1,
        Agent {
            control: Control::Ai,
            traits: Traits {
                thrift: 50,
                openness: 50,
                ambition: 50,
            },
            decisions: 3,
            contacts: BTreeSet::new(),
        },
        56,
    )
    .unwrap();
    let b = w.budget();
    let expected: i64 = TaxKind::ALL
        .iter()
        .filter_map(|k| {
            let rule = b.rules.get(&(1, *k))?;
            let base = b.bases.get(&((1, *k), 1936))?;
            Some(rule.due(*base) * i64::from(ENFORCEMENT) / 100)
        })
        .sum();
    assert_eq!(b.budgets[&((1, CURRENCY), 1936)].revenue, expected);
}

#[test]
fn the_plan_follows_the_players_budget() {
    // #301: the player's own budget shows as the plan, and a new year
    // without a budget shows none.
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    plan_and_release(&mut w, 1, 1936, Category::Health, 1_234, 0);
    let plan = w.plan(1).expect("plan");
    assert_eq!(plan.year, 1936);
    assert_eq!(plan.spending.get(&Category::Health), Some(&1_234));
    advance(&mut w, 12);
    assert!(w.plan(1).is_none());
}

#[test]
fn setup_rejects_unknown_contacts() {
    // #302: contacts must exist; later polities join through add_contacts.
    let mut w = AiWorld::new(Mode::Realism, (1936, 1)).unwrap();
    let agent = |contacts: BTreeSet<PolityRef>| Agent {
        control: Control::Ai,
        traits: Traits {
            thrift: 50,
            openness: 50,
            ambition: 50,
        },
        decisions: 3,
        contacts,
    };
    assert!(matches!(
        w.add_polity(1, agent([2].into()), 1_000_000_000),
        Err(CommandError::UnknownTarget(_))
    ));
    w.add_polity(1, agent(BTreeSet::new()), 1_000_000_000)
        .unwrap();
    w.add_polity(2, agent([1].into()), 1_000_000_000).unwrap();
    assert!(w.add_contacts(1, &[3].into()).is_err());
    w.add_contacts(1, &[2].into()).unwrap();
    assert!(w.agents()[&1].contacts.contains(&2));
    let bytes = w.to_canonical_bytes();
    assert_eq!(AiWorld::decode(&mut Decoder::new(&bytes)).unwrap(), w);
}

#[test]
fn contacts_are_set_up_before_the_first_month() {
    // #309: add_contacts is a setup step only.
    let mut w = AiWorld::new(Mode::Realism, (1936, 1)).unwrap();
    let agent = Agent {
        control: Control::Ai,
        traits: Traits {
            thrift: 50,
            openness: 50,
            ambition: 50,
        },
        decisions: 3,
        contacts: BTreeSet::new(),
    };
    w.add_polity(1, agent.clone(), 1_000_000_000).unwrap();
    w.add_polity(2, agent, 1_000_000_000).unwrap();
    advance(&mut w, 1);
    assert!(matches!(
        w.add_contacts(1, &[2].into()),
        Err(CommandError::Conflict(_))
    ));
    assert!(w.agents()[&1].contacts.is_empty());
    // #313: so is adding a polity.
    let late = Agent {
        control: Control::Ai,
        traits: Traits {
            thrift: 50,
            openness: 50,
            ambition: 50,
        },
        decisions: 3,
        contacts: [1].into(),
    };
    assert!(matches!(
        w.add_polity(3, late, 1_000_000_000),
        Err(CommandError::Conflict(_))
    ));
    assert_eq!(w.agents().len(), 2);
}

#[test]
fn offers_to_unknown_states_are_rejected() {
    // #307: every addressed state must exist in the AI world.
    let mut w = seed_world(2, Mode::Realism, (1936, 1), true);
    let before = w.to_canonical_bytes();
    let offer = |to| {
        act(
            1,
            PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                by: 1,
                to,
                terms: vec![Term::EstablishRelations],
                counters: None,
            }),
        )
    };
    assert!(matches!(
        w.execute(&offer(999)),
        Err(CommandError::UnknownTarget(_))
    ));
    let recognize = act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 999,
            recognized: true,
        }),
    );
    assert!(matches!(
        w.execute(&recognize),
        Err(CommandError::UnknownTarget(_))
    ));
    assert_eq!(w.to_canonical_bytes(), before);
    w.execute(&offer(2)).unwrap();
}

/// Schema-1 writer for the migration test: the AI domain as v0.19.0–v0.19.8
/// saved it.
struct AiSchema1;

impl Domain for AiSchema1 {
    const SCHEMA_ID: &'static str = "kod.ai";
    const SCHEMA_VERSION: u32 = 1;
    type State = AiWorld;
    type Command = AiCommand;
    type Event = AiEvent;
    type Query = AiQuery;
    type Answer = AiAnswer;

    fn validate(state: &AiWorld, actor: ActorId, c: &AiCommand) -> Result<(), CommandError> {
        AiDomain::validate(state, actor, c)
    }

    fn apply(
        state: &mut AiWorld,
        ctx: &mut kod_core::TickContext<'_>,
        actor: ActorId,
        c: &AiCommand,
        events: &mut Vec<AiEvent>,
    ) {
        AiDomain::apply(state, ctx, actor, c, events)
    }

    fn query(state: &AiWorld, q: &AiQuery) -> AiAnswer {
        AiDomain::query(state, q)
    }
}

#[test]
fn schema_one_saves_load_and_refresh() {
    // #323: a schema-1 save whose derived data is out of date loads (no hash
    // mismatch) and is refreshed; #325: accepted offers connect both sides.
    use kod_core::{SaveFile, SimDate, Simulation};
    let mut w = seed_world(20, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 10,
        control: Control::Player,
    })
    .unwrap();
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 10,
            terms: vec![Term::EstablishRelations],
            counters: None,
        }),
    ))
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    w.execute(&act(
        10,
        PolityCommand::Diplomacy(DiplomacyCommand::Respond {
            by: 10,
            proposal: id,
            accept: true,
        }),
    ))
    .unwrap();
    let current = w.clone();
    // A v0.19.7 world: the proposer never learned state 10.
    let mut old = current.clone();
    old.forget_contact_for_test(1, 10);
    assert_ne!(old, current);
    let date = SimDate::new(1936, 1, 1).unwrap();
    let bytes = SaveFile::write(&Simulation::<AiSchema1>::new(0, date, old));
    let loaded = SaveFile::load::<AiDomain>(&bytes).unwrap();
    assert_eq!(*loaded.state(), current);
    // Saves of the current schema keep their hash.
    let bytes = SaveFile::write(&Simulation::<AiDomain>::new(0, date, current.clone()));
    assert_eq!(
        *SaveFile::load::<AiDomain>(&bytes).unwrap().state(),
        current
    );
}

#[test]
fn an_ai_offer_stays_acceptable_after_its_own_recognition() {
    // #333: the AI recognises a state and offers it relations in the same
    // turn; the offer must not ask again for the recognition just granted.
    let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 100,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 8,
    })
    .unwrap();
    advance(&mut w, 1);
    // The AI recognises 1 at once and also offers relations (#335: the
    // separate recognition is not suppressed).
    assert!(w.diplomacy().recognizes(2, 1));
    let (&id, offer) = w
        .diplomacy()
        .proposals()
        .iter()
        .find(|(_, p)| p.from == 2 && p.to == 1 && p.status == ProposalStatus::Open)
        .expect("the AI offered relations");
    assert!(offer.terms.contains(&Term::EstablishRelations));
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Respond {
            by: 1,
            proposal: id,
            accept: true,
        }),
    ))
    .unwrap();
    let seen = &w.knowledge(1).unwrap().observed[&2];
    assert!(seen.relations && seen.recognized_by);
}

#[test]
fn a_reserved_ai_still_returns_recognition() {
    // #335: without an offer (openness 0) the AI still recognises a state
    // that recognises it.
    let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 0,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 8,
    })
    .unwrap();
    advance(&mut w, 1);
    assert!(w.diplomacy().recognizes(2, 1));
}

#[test]
fn an_open_offer_does_not_block_returned_recognition() {
    // #339: the AI returns a recognition although its own offer to that
    // state is still open; the offer stays acceptable (#336).
    let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 2,
        control: Control::Player,
    })
    .unwrap();
    w.execute(&act(
        2,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 2,
            to: 1,
            terms: vec![
                Term::EstablishRelations,
                Term::Recognize {
                    side: Side::Proposer,
                },
            ],
            counters: None,
        }),
    ))
    .unwrap();
    w.execute(&AiCommand::SetControl {
        polity: 2,
        control: Control::Ai,
    })
    .unwrap();
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 8,
    })
    .unwrap();
    advance(&mut w, 1);
    assert!(w.diplomacy().recognizes(2, 1));
    let open = w
        .diplomacy()
        .proposals()
        .values()
        .any(|p| p.from == 2 && p.to == 1 && p.status == ProposalStatus::Open);
    assert!(open);
}

#[test]
fn a_moderate_ai_recognises_and_still_offers() {
    // #342: with openness 50 the recognition runs before the offer prepared
    // in the same turn; the offer drops the recognition just granted and is
    // still sent.
    let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 50,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 8,
    })
    .unwrap();
    advance(&mut w, 1);
    assert!(w.diplomacy().recognizes(2, 1));
    let offer = w
        .diplomacy()
        .proposals()
        .values()
        .find(|p| p.from == 2 && p.to == 1 && p.status == ProposalStatus::Open)
        .expect("the AI offered relations");
    assert!(offer.terms.contains(&Term::EstablishRelations));
    assert!(!offer.terms.contains(&Term::Recognize {
        side: Side::Proposer
    }));
}

#[test]
fn an_accepted_recognition_is_not_tried_again() {
    // #346: the AI accepts an offer that includes its recognition; the
    // recognition planned in the same turn is dropped, not rejected.
    let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 2,
            terms: vec![
                Term::EstablishRelations,
                Term::Recognize {
                    side: Side::Addressee,
                },
            ],
            counters: None,
        }),
    ))
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 8,
    })
    .unwrap();
    advance(&mut w, 1);
    assert!(w.diplomacy().recognizes(2, 1));
    assert!(
        w.diplomacy()
            .proposals()
            .values()
            .any(|p| p.from == 1 && p.to == 2 && p.status == ProposalStatus::Accepted)
    );
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    assert!(
        mine.iter().all(|d| d.outcome == Outcome::Executed),
        "{mine:?}"
    );
}

#[test]
fn an_offer_made_moot_uses_no_decision() {
    // #348: after accepting one offer, a second one with the same relations
    // can no longer be accepted; it uses no decision, the free one goes to
    // the offer to state 3.
    let mut w = seed_world(3, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 100,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    let recognize = |side| Term::Recognize { side };
    for terms in [
        vec![
            Term::EstablishRelations,
            recognize(Side::Proposer),
            recognize(Side::Addressee),
        ],
        vec![Term::EstablishRelations, recognize(Side::Proposer)],
    ] {
        w.execute(&act(
            1,
            PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                by: 1,
                to: 2,
                terms,
                counters: None,
            }),
        ))
        .unwrap();
    }
    advance(&mut w, 1);
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    assert!(
        mine.iter().all(|d| d.outcome == Outcome::Executed),
        "{mine:?}"
    );
    assert!(
        w.diplomacy()
            .proposals()
            .values()
            .any(|p| p.from == 2 && p.to == 3),
        "{mine:?}"
    );
}

#[test]
fn an_offer_made_possible_this_turn_is_accepted() {
    // #352: the accreditation needs the relations accepted first in the
    // same turn; the AI accepts both instead of declining the second.
    let mut w = seed_world(2, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 100,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    let recognize = |side| Term::Recognize { side };
    for terms in [
        vec![
            Term::EstablishRelations,
            recognize(Side::Proposer),
            recognize(Side::Addressee),
        ],
        vec![Term::Embassy {
            side: Side::Proposer,
        }],
    ] {
        w.execute(&act(
            1,
            PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                by: 1,
                to: 2,
                terms,
                counters: None,
            }),
        ))
        .unwrap();
    }
    advance(&mut w, 1);
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    let accepted = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1 && p.to == 2 && p.status == ProposalStatus::Accepted)
        .count();
    assert_eq!(accepted, 2, "{mine:?}");
}

#[test]
fn a_waiting_offer_is_taken_up_once_possible() {
    // #354: the higher-valued accreditation needs the relations accepted
    // later in the same turn; it waits and is accepted after them.
    let mut w = seed_world(2, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 0,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    for terms in [
        vec![Term::EstablishRelations],
        vec![
            Term::Embassy {
                side: Side::Proposer,
            },
            Term::Recognize {
                side: Side::Proposer,
            },
        ],
    ] {
        w.execute(&act(
            1,
            PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                by: 1,
                to: 2,
                terms,
                counters: None,
            }),
        ))
        .unwrap();
    }
    advance(&mut w, 1);
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    let accepted = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1 && p.to == 2 && p.status == ProposalStatus::Accepted)
        .count();
    assert_eq!(accepted, 2, "{mine:?}");
}

#[test]
fn an_offer_fulfilled_meanwhile_uses_no_decision() {
    // #357: the first offer grants the recognition; the second, asking only
    // for it, uses no decision, the accreditation is accepted instead.
    let mut w = seed_world(2, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 0,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    let ours = Term::Recognize {
        side: Side::Proposer,
    };
    for terms in [
        vec![Term::EstablishRelations, ours],
        vec![ours],
        vec![Term::Embassy {
            side: Side::Proposer,
        }],
    ] {
        w.execute(&act(
            1,
            PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                by: 1,
                to: 2,
                terms,
                counters: None,
            }),
        ))
        .unwrap();
    }
    advance(&mut w, 1);
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    let accepted: Vec<_> = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1 && p.to == 2 && p.status == ProposalStatus::Accepted)
        .map(|p| p.terms.clone())
        .collect();
    assert!(
        accepted.contains(&vec![Term::Embassy {
            side: Side::Proposer
        }]),
        "{accepted:?} {mine:?}"
    );
}

fn ai_setup(openness: u8) -> AiWorld {
    let mut w = seed_world(2, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    w
}

fn offer(w: &mut AiWorld, terms: Vec<Term>) {
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 2,
            terms,
            counters: None,
        }),
    ))
    .unwrap();
}

#[test]
fn a_fulfilled_offer_is_closed_and_does_not_block_relations() {
    // #359: the second offer only asks for a recognition the first granted;
    // it is closed, so the AI offers relations the next month.
    let mut w = ai_setup(100);
    let theirs = Term::Recognize {
        side: Side::Proposer,
    };
    let ours = Term::Recognize {
        side: Side::Addressee,
    };
    offer(&mut w, vec![theirs, ours]);
    offer(&mut w, vec![theirs]);
    advance(&mut w, 2);
    let open: Vec<_> = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1 && p.status == ProposalStatus::Open)
        .collect();
    assert!(open.is_empty(), "{open:?}");
    assert!(
        w.diplomacy()
            .proposals()
            .values()
            .any(|p| p.from == 2 && p.terms.contains(&Term::EstablishRelations)),
        "{:?}",
        w.diplomacy().proposals()
    );
}

#[test]
fn an_answer_is_judged_on_the_state_when_given() {
    // #360: the recognition asked for in the second offer is granted by the
    // first; the accreditation alone is then worth accepting.
    let mut w = ai_setup(0);
    let ours = Term::Recognize {
        side: Side::Addressee,
    };
    offer(&mut w, vec![Term::EstablishRelations, ours]);
    offer(
        &mut w,
        vec![
            Term::Embassy {
                side: Side::Proposer,
            },
            ours,
        ],
    );
    advance(&mut w, 1);
    let statuses: Vec<_> = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1)
        .map(|p| p.status)
        .collect();
    assert_eq!(
        statuses,
        vec![ProposalStatus::Accepted, ProposalStatus::Accepted]
    );
}

#[test]
fn a_fulfilled_offer_is_closed_with_the_budget_spent() {
    // #362: with one decision, the first offer uses it; the second, already
    // fulfilled, is still closed this turn.
    let mut w = ai_setup(100);
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 1,
    })
    .unwrap();
    let theirs = Term::Recognize {
        side: Side::Proposer,
    };
    let ours = Term::Recognize {
        side: Side::Addressee,
    };
    offer(&mut w, vec![theirs, ours]);
    offer(&mut w, vec![theirs]);
    advance(&mut w, 1);
    let open: Vec<_> = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1 && p.status == ProposalStatus::Open)
        .collect();
    assert!(open.is_empty(), "{open:?}");
}

#[test]
fn a_hostile_ai_closes_a_fulfilled_offer() {
    // #363: opinion below -50 does not turn a fulfilled offer into a refusal.
    let mut w = ai_setup(100);
    for region in 1..=5 {
        w.execute(&act(
            1,
            PolityCommand::Diplomacy(DiplomacyCommand::RaiseDispute {
                by: 1,
                against: 2,
                region,
            }),
        ))
        .unwrap();
    }
    offer(
        &mut w,
        vec![Term::Recognize {
            side: Side::Proposer,
        }],
    );
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    assert!(w.diplomacy().pair(2, 1).relation.opinion < -50);
    advance(&mut w, 1);
    let statuses: Vec<_> = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1)
        .map(|p| p.status)
        .collect();
    assert_eq!(statuses, vec![ProposalStatus::Accepted]);
}

#[test]
fn the_explanation_shows_the_value_judged_now() {
    // #364: the second answer is explained by the accreditation alone.
    let mut w = ai_setup(0);
    let ours = Term::Recognize {
        side: Side::Addressee,
    };
    offer(&mut w, vec![Term::EstablishRelations, ours]);
    offer(
        &mut w,
        vec![
            Term::Embassy {
                side: Side::Proposer,
            },
            ours,
        ],
    );
    advance(&mut w, 1);
    let answers: Vec<_> = w
        .log()
        .iter()
        .filter(|d| d.polity == 2 && d.action == ActionKind::Respond)
        .collect();
    assert_eq!(answers.len(), 2, "{answers:?}");
    assert_eq!(answers[1].score.fit, 52, "{answers:?}");
}

#[test]
fn the_ranking_follows_the_judgement_now() {
    // #368: after the first offer the accreditation for the AI is worth more
    // than the other one; it gets the last decision.
    let mut w = ai_setup(0);
    let theirs = Term::Recognize {
        side: Side::Proposer,
    };
    let ours = Term::Recognize {
        side: Side::Addressee,
    };
    offer(&mut w, vec![Term::EstablishRelations, theirs, ours]);
    offer(
        &mut w,
        vec![
            Term::Embassy {
                side: Side::Proposer,
            },
            theirs,
        ],
    );
    offer(
        &mut w,
        vec![Term::Embassy {
            side: Side::Addressee,
        }],
    );
    advance(&mut w, 1);
    let statuses: Vec<_> = w
        .diplomacy()
        .proposals()
        .values()
        .filter(|p| p.from == 1)
        .map(|p| p.status)
        .collect();
    assert_eq!(
        statuses,
        vec![
            ProposalStatus::Accepted,
            ProposalStatus::Open,
            ProposalStatus::Accepted
        ]
    );
}

#[test]
fn an_own_offer_follows_the_priority_now() {
    // #371: after accepting relations and recognition the recognition goal
    // matters less; the relations offer to state 3 is no longer worth it.
    let mut w = seed_world(3, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 3,
        control: Control::Player,
    })
    .unwrap();
    w.execute(&AiCommand::SetTraits {
        polity: 2,
        traits: Traits {
            thrift: 0,
            openness: 30,
            ambition: 0,
        },
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    offer(
        &mut w,
        vec![
            Term::EstablishRelations,
            Term::Recognize {
                side: Side::Proposer,
            },
            Term::Recognize {
                side: Side::Addressee,
            },
        ],
    );
    advance(&mut w, 1);
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    assert!(
        !mine
            .iter()
            .any(|d| d.action == ActionKind::OfferRelations && d.target == 3),
        "{mine:?}"
    );
}

#[test]
fn a_planned_recognition_needs_a_good_opinion_still() {
    // #373: refusing the trade offer lowers the opinion below zero; the
    // recognition planned before it is no longer returned this turn.
    let mut w = seed_world(2, Mode::Sandbox, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 2,
        control: Control::Player,
    })
    .unwrap();
    w.execute(&act(
        1,
        PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
            by: 1,
            target: 2,
            recognized: true,
        }),
    ))
    .unwrap();
    advance(&mut w, 10);
    assert_eq!(w.diplomacy().pair(2, 1).relation.opinion, 0);
    offer(&mut w, vec![Term::TradeAgreement]);
    w.execute(&AiCommand::SetControl {
        polity: 2,
        control: Control::Ai,
    })
    .unwrap();
    w.execute(&AiCommand::SetDecisionBudget {
        polity: 2,
        decisions: 2,
    })
    .unwrap();
    advance(&mut w, 1);
    let mine: Vec<_> = w.log().iter().filter(|d| d.polity == 2).collect();
    assert!(w.diplomacy().pair(2, 1).relation.opinion < 0, "{mine:?}");
    assert!(!w.diplomacy().recognizes(2, 1), "{mine:?}");
}
