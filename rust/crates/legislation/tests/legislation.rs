use std::collections::BTreeSet;

use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};
use kod_legislation::*;

use LegislationCommand as C;

const JAN: LawDate = LawDate::new(1936, 1, 1);
const JULY: LawDate = LawDate::new(1936, 7, 1);

fn draft(
    s: &mut LegislationState,
    clauses: Vec<Clause>,
    repeals: &[LawId],
    effective: LawDate,
) -> LawId {
    match s
        .execute(&C::Draft {
            polity: 1,
            title: "Gesetz".into(),
            clauses,
            repeals: repeals.iter().copied().collect(),
            effective,
        })
        .unwrap()[..]
    {
        [LegislationEvent::Law(id)] => id,
        ref e => panic!("{e:?}"),
    }
}

fn vote(yes: u16, no: u16, date: LawDate) -> LegislativeVote {
    LegislativeVote {
        yes,
        no,
        abstain: 0,
        date,
    }
}

fn pass(s: &mut LegislationState, law: LawId, date: LawDate) {
    s.execute(&C::Introduce { law, date }).unwrap();
    s.execute(&C::Vote {
        law,
        vote: vote(60, 40, date),
    })
    .unwrap();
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
fn invalid_parameters_are_rejected() {
    let s = LegislationState::new();
    let try_rule = |rule: RuleExpression| {
        s.validate(&C::Draft {
            polity: 1,
            title: "Gesetz".into(),
            clauses: vec![clause(rule)],
            repeals: BTreeSet::new(),
            effective: JULY,
        })
    };
    assert!(try_rule(RuleExpression::IncomeTax(25)).is_ok());
    assert!(matches!(
        try_rule(RuleExpression::IncomeTax(91)),
        Err(CommandError::InvalidArgument(_))
    ));
    assert!(try_rule(RuleExpression::MinimumWage(-1)).is_err());
    assert!(try_rule(RuleExpression::MinimumWage(MAX_MINIMUM_WAGE + 1)).is_err());
    assert!(try_rule(RuleExpression::CompulsorySchooling(14)).is_err());
    assert!(try_rule(RuleExpression::Conscription(49)).is_err());
    assert_eq!(RuleExpression::from_parts(Parameter::IncomeTax, 300), None);
    // Empty laws, duplicate parameters, bad dates, bad sanctions.
    let base = |clauses: Vec<Clause>, effective: LawDate| C::Draft {
        polity: 1,
        title: "Gesetz".into(),
        clauses,
        repeals: BTreeSet::new(),
        effective,
    };
    assert!(s.validate(&base(vec![], JULY)).is_err());
    assert!(
        s.validate(&base(
            vec![
                clause(RuleExpression::IncomeTax(10)),
                clause(RuleExpression::IncomeTax(20))
            ],
            JULY
        ))
        .is_err()
    );
    assert!(
        s.validate(&base(
            vec![clause(RuleExpression::IncomeTax(10))],
            LawDate::new(1937, 2, 29)
        ))
        .is_err()
    );
    assert!(
        s.validate(&base(
            vec![clause(RuleExpression::IncomeTax(10))],
            LawDate::new(1936, 2, 29)
        ))
        .is_ok()
    );
    let fine = Clause {
        enforcement: Enforcement {
            level: 50,
            sanction: Sanction::Fine(0),
        },
        ..clause(RuleExpression::IncomeTax(10))
    };
    assert!(s.validate(&base(vec![fine], JULY)).is_err());
    let loud = Clause {
        enforcement: Enforcement {
            level: 101,
            sanction: Sanction::None,
        },
        ..clause(RuleExpression::IncomeTax(10))
    };
    assert!(s.validate(&base(vec![loud], JULY)).is_err());
}

#[test]
fn a_law_takes_effect_only_on_its_date() {
    let mut s = LegislationState::new();
    let law = draft(
        &mut s,
        vec![clause(RuleExpression::MinimumWage(8))],
        &[],
        JULY,
    );
    assert_eq!(
        s.policy(1, Scope::National, JULY).minimum_wage,
        None,
        "draft changes nothing"
    );
    pass(&mut s, law, JAN);
    assert_eq!(
        s.policy(1, Scope::National, LawDate::new(1936, 6, 30))
            .minimum_wage,
        None
    );
    assert_eq!(s.policy(1, Scope::National, JULY).minimum_wage, Some(8));
    assert_eq!(
        s.policy(2, Scope::National, JULY).minimum_wage,
        None,
        "other polity"
    );
    // No retroactive laws: effective date before the vote.
    let late = draft(
        &mut s,
        vec![clause(RuleExpression::Conscription(6))],
        &[],
        JAN,
    );
    s.execute(&C::Introduce {
        law: late,
        date: JAN,
    })
    .unwrap();
    assert!(matches!(
        s.validate(&C::Vote {
            law: late,
            vote: vote(60, 40, JULY)
        }),
        Err(CommandError::Conflict(_))
    ));
}

#[test]
fn votes_decide_and_drafts_freeze() {
    let mut s = LegislationState::new();
    let law = draft(
        &mut s,
        vec![clause(RuleExpression::IncomeTax(25))],
        &[],
        JULY,
    );
    assert!(
        s.validate(&C::Vote {
            law,
            vote: vote(60, 40, JAN)
        })
        .is_err(),
        "not introduced"
    );
    s.execute(&C::Introduce { law, date: JAN }).unwrap();
    assert!(
        s.validate(&C::Edit {
            law,
            title: "Neu".into(),
            clauses: vec![clause(RuleExpression::IncomeTax(30))],
            repeals: BTreeSet::new(),
            effective: JULY,
        })
        .is_err(),
        "introduced laws are frozen"
    );
    assert!(
        s.validate(&C::Vote {
            law,
            vote: vote(0, 0, JAN)
        })
        .is_err(),
        "empty vote"
    );
    s.execute(&C::Vote {
        law,
        vote: vote(40, 60, JAN),
    })
    .unwrap();
    assert_eq!(s.laws[&law].status, LawStatus::Rejected(JAN));
    assert_eq!(s.policy(1, Scope::National, JULY).income_tax, None);
    assert!(s.validate(&C::Withdraw { law, date: JAN }).is_err());
}

#[test]
fn norm_conflicts_need_a_repeal() {
    let mut s = LegislationState::new();
    let old = draft(
        &mut s,
        vec![clause(RuleExpression::IncomeTax(25))],
        &[],
        JULY,
    );
    pass(&mut s, old, JAN);
    let rival = draft(
        &mut s,
        vec![clause(RuleExpression::IncomeTax(20))],
        &[],
        LawDate::new(1937, 1, 1),
    );
    assert!(matches!(
        s.validate(&C::Introduce {
            law: rival,
            date: JAN
        }),
        Err(CommandError::Conflict(_))
    ));
    assert_eq!(s.conflicts(&s.laws[&rival]), vec![old]);
    // A province rule is a different scope and overrides the national one there.
    let tirol = draft(
        &mut s,
        vec![Clause {
            scope: Scope::Province(7),
            ..clause(RuleExpression::IncomeTax(30))
        }],
        &[],
        JULY,
    );
    pass(&mut s, tirol, JAN);
    assert_eq!(s.policy(1, Scope::Province(7), JULY).income_tax, Some(30));
    assert_eq!(s.policy(1, Scope::National, JULY).income_tax, Some(25));
    // The reform repeals the old law; the old one ends when the reform begins.
    let reform = draft(
        &mut s,
        vec![clause(RuleExpression::IncomeTax(20))],
        &[old],
        LawDate::new(1938, 1, 1),
    );
    pass(&mut s, reform, LawDate::new(1937, 6, 1));
    assert_eq!(
        s.laws[&old].status,
        LawStatus::Repealed(JULY, LawDate::new(1938, 1, 1))
    );
    assert_eq!(
        s.policy(1, Scope::National, LawDate::new(1937, 12, 31))
            .income_tax,
        Some(25)
    );
    assert_eq!(
        s.policy(1, Scope::National, LawDate::new(1938, 1, 1))
            .income_tax,
        Some(20)
    );
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn epochs_and_sandbox_overrides() {
    let mut s = LegislationState::new();
    let early = C::Draft {
        polity: 1,
        title: "Mindestlohn".into(),
        clauses: vec![clause(RuleExpression::MinimumWage(2))],
        repeals: BTreeSet::new(),
        effective: LawDate::new(1850, 1, 1),
    };
    assert!(matches!(s.validate(&early), Err(CommandError::Conflict(_))));
    let law = draft(
        &mut s,
        vec![clause(RuleExpression::Conscription(12))],
        &[],
        JULY,
    );
    let over = C::Override {
        law,
        reason: "Test".into(),
        date: JAN,
    };
    assert_eq!(s.validate(&over), Err(CommandError::Unauthorized));
    s.execute(&C::SetMode {
        mode: Mode::Sandbox,
        reason: "Test".into(),
        date: JAN,
    })
    .unwrap();
    s.execute(&early).unwrap();
    s.execute(&over).unwrap();
    assert!(s.laws[&law].sandbox);
    assert_eq!(s.policy(1, Scope::National, JULY).conscription, Some(12));
    assert_eq!(s.log.len(), 2);
    assert!(matches!(s.log[1], LogEntry::Override { .. }));
    assert!(s.check().is_empty());
}

#[test]
fn effects_change_the_models() {
    // The salary floor is what the administration (F-12) applies to its budget.
    assert_eq!(salary_floor(8), 2_000);
    assert_eq!(salary_floor(MAX_MINIMUM_WAGE), 2_500_000);
    assert_eq!(effective_tax(25, 80), 20);
    assert_eq!(effective_tax(25, 200), 25);
}

#[test]
fn seed_fixture_is_consistent() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    let p = s.policy(1, Scope::National, JULY);
    assert_eq!(
        p,
        PolicySet {
            income_tax: Some(25),
            minimum_wage: Some(8),
            schooling: Some(8),
            conscription: Some(6),
        }
    );
    assert_eq!(s.policy(1, Scope::National, JAN), PolicySet::default());
    assert_eq!(
        s.policy(1, Scope::National, LawDate::new(1938, 3, 1))
            .income_tax,
        Some(20)
    );
    assert_eq!(
        s.policy(1, Scope::Province(7), JULY).income_tax,
        Some(25),
        "rejected province law"
    );
    assert_eq!(s.policy(2, Scope::National, JAN).conscription, Some(24));
}

#[test]
fn canonical_roundtrip_and_replay() {
    let s = seed_fixture();
    roundtrip(&s);
    roundtrip(&C::Vote {
        law: LawId(3),
        vote: vote(1, 2, JAN),
    });
    roundtrip(&LegislationEvent::Repealed(LawId(1), JULY));
    let enc = |s: &LegislationState| {
        let mut e = Encoder::new();
        e.put(s);
        e.finish()
    };
    assert_eq!(enc(&seed_fixture()), enc(&seed_fixture()));
    // Out-of-range rule values do not decode.
    let mut bad = Encoder::new();
    bad.put(&0u8);
    bad.put(&200i64);
    let bytes = bad.finish();
    assert!(Decoder::new(&bytes).get::<RuleExpression>().is_err());
}
