use std::collections::BTreeMap;

use kod_budget::*;
use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};

use BudgetCommand as C;

const CUR: Currency = Currency(*b"KDS");
const GLD: Currency = Currency(*b"GLD");
const JAN: FiscalDate = FiscalDate::new(1936, 1, 1);
const JULY: FiscalDate = FiscalDate::new(1936, 7, 1);

fn ok(s: &mut BudgetState, c: C) -> Vec<BudgetEvent> {
    let ev = s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
    assert!(s.check().is_empty(), "{:?}", s.check());
    ev
}

fn err(s: &BudgetState, c: C) -> CommandError {
    s.validate(&c).expect_err("command must be rejected")
}

fn open(s: &mut BudgetState, polity: PolityRef, currency: Currency, cash: Money) {
    ok(
        s,
        C::OpenTreasury {
            polity,
            currency,
            opening: cash,
            date: JAN,
        },
    );
}

fn budget(s: &mut BudgetState, spending: &[(Category, Money)], revenue: Money, borrowing: Money) {
    ok(
        s,
        C::PlanBudget {
            polity: 1,
            currency: CUR,
            year: 1936,
            spending: spending.iter().copied().collect(),
            revenue,
            borrowing,
        },
    );
    ok(
        s,
        C::ReleaseBudget {
            polity: 1,
            currency: CUR,
            year: 1936,
        },
    );
}

fn spend(category: Category, amount: Money, date: FiscalDate) -> C {
    C::Spend {
        polity: 1,
        currency: CUR,
        category,
        amount,
        date,
        memo: "Test".into(),
    }
}

fn issue(principal: Money, coupon_bp: u16, years: u8, date: FiscalDate) -> C {
    C::IssueBond {
        polity: 1,
        currency: CUR,
        principal,
        coupon_bp,
        years,
        date,
    }
}

fn service(date: FiscalDate) -> C {
    C::ServiceDebt {
        polity: 1,
        currency: CUR,
        date,
    }
}

fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(v: &T) {
    let mut e = Encoder::new();
    e.put(v);
    let bytes = e.finish();
    let back: T = Decoder::new(&bytes).get().expect("decode");
    assert_eq!(&back, v);
}

#[test]
fn every_entry_balances_and_currencies_stay_apart() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 1_000);
    open(&mut s, 1, GLD, 50);
    assert!(matches!(
        err(
            &s,
            C::OpenTreasury {
                polity: 1,
                currency: CUR,
                opening: 0,
                date: JAN
            }
        ),
        CommandError::Conflict(_)
    ));
    assert_eq!(Currency::parse("kds"), None);
    assert_eq!(Currency::parse("KDS"), Some(CUR));
    assert!(matches!(
        err(
            &s,
            C::OpenTreasury {
                polity: 2,
                currency: Currency(*b"k1s"),
                opening: 0,
                date: JAN
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    budget(&mut s, &[(Category::Military, 400)], 0, 0);
    ok(&mut s, spend(Category::Military, 400, JULY));
    assert_eq!(s.cash(1, CUR), 600);
    assert_eq!(s.cash(1, GLD), 50, "other currency untouched");
    for e in &s.journal {
        let (d, c) = e.totals();
        assert_eq!(d, c, "entry {:?}", e.id);
    }
    // Opening balance: debit cash, credit equity.
    assert_eq!(s.balance(1, CUR, AccountKind::Equity), -1_000);
}

#[test]
fn no_unfunded_spending() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 1_000);
    // Without a released budget (realism).
    assert!(matches!(
        err(&s, spend(Category::Health, 10, JULY)),
        CommandError::Conflict(_)
    ));
    // A budget that cash, revenue and borrowing do not cover is not released.
    ok(
        &mut s,
        C::PlanBudget {
            polity: 1,
            currency: CUR,
            year: 1936,
            spending: BTreeMap::from([(Category::Health, 5_000)]),
            revenue: 2_000,
            borrowing: 1_000,
        },
    );
    assert!(matches!(
        err(
            &s,
            C::ReleaseBudget {
                polity: 1,
                currency: CUR,
                year: 1936
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut s,
        C::PlanBudget {
            polity: 1,
            currency: CUR,
            year: 1936,
            spending: BTreeMap::from([(Category::Health, 4_000)]),
            revenue: 2_000,
            borrowing: 1_000,
        },
    );
    ok(
        &mut s,
        C::ReleaseBudget {
            polity: 1,
            currency: CUR,
            year: 1936,
        },
    );
    assert!(matches!(
        err(
            &s,
            C::PlanBudget {
                polity: 1,
                currency: CUR,
                year: 1936,
                spending: BTreeMap::new(),
                revenue: 0,
                borrowing: 0
            }
        ),
        CommandError::Conflict(_)
    ));
    // Line covers 4000, but cash is only 1000: spending needs cash.
    assert!(matches!(
        err(&s, spend(Category::Health, 1_500, JULY)),
        CommandError::Conflict(_)
    ));
    ok(&mut s, spend(Category::Health, 1_000, JULY));
    assert_eq!(s.cash(1, CUR), 0);
    // Borrowing finances the rest, but only within the authorisation.
    assert!(matches!(
        err(&s, issue(1_500, 500, 5, JULY)),
        CommandError::Conflict(_)
    ));
    ok(&mut s, issue(1_000, 500, 5, JULY));
    ok(&mut s, spend(Category::Health, 1_000, JULY));
    assert_eq!(s.available(1, CUR, Category::Health, 1936), 2_000);
    // Other lines and years are not covered.
    assert!(matches!(
        err(&s, spend(Category::Military, 1, JULY)),
        CommandError::Conflict(_)
    ));
    // Sandbox allows spending without a line, never without cash.
    ok(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Test".into(),
            date: JULY,
        },
    );
    assert!(matches!(
        err(&s, spend(Category::Military, 1, JULY)),
        CommandError::Conflict(_)
    ));
    let sum = s.summary(1, CUR, 1936);
    assert_eq!(sum.spending, 2_000);
    assert_eq!(sum.borrowed, 1_000);
    assert_eq!(sum.balance, -2_000, "deficit");
    // The deficit is financed: opening cash 1000 plus borrowing 1000.
    assert_eq!(sum.cash, 0);
    assert_eq!(sum.debt, 1_000);
}

#[test]
fn reversal_instead_of_deletion() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 1_000);
    budget(&mut s, &[(Category::Education, 600)], 0, 0);
    ok(&mut s, spend(Category::Education, 600, JULY));
    let entry = s.journal.last().unwrap().id;
    let len = s.journal.len();
    ok(
        &mut s,
        C::Reverse {
            entry,
            memo: "Fehlbuchung".into(),
            date: JULY,
        },
    );
    assert_eq!(s.journal.len(), len + 1, "nothing deleted");
    assert_eq!(s.cash(1, CUR), 1_000);
    assert_eq!(
        s.available(1, CUR, Category::Education, 1936),
        600,
        "line free again"
    );
    assert_eq!(s.journal.last().unwrap().reverses, Some(entry));
    assert!(matches!(
        err(
            &s,
            C::Reverse {
                entry,
                memo: "Nochmal".into(),
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    let reversal = s.journal.last().unwrap().id;
    assert!(matches!(
        err(
            &s,
            C::Reverse {
                entry: reversal,
                memo: "x".into(),
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    // System entries (opening, taxes, bonds) are not reversed.
    assert!(matches!(
        err(
            &s,
            C::Reverse {
                entry: EntryId(1),
                memo: "x".into(),
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
}

#[test]
fn progressive_taxes_are_collected_once_with_enforcement() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 0);
    let rule = vec![
        Bracket {
            from: 0,
            rate_bp: 0,
        },
        Bracket {
            from: 1_000,
            rate_bp: 1_000,
        },
        Bracket {
            from: 5_000,
            rate_bp: 4_000,
        },
    ];
    assert_eq!(
        TaxRule {
            brackets: rule.clone()
        }
        .due(500),
        0
    );
    assert_eq!(
        TaxRule {
            brackets: rule.clone()
        }
        .due(3_000),
        200
    );
    assert_eq!(
        TaxRule {
            brackets: rule.clone()
        }
        .due(10_000),
        400 + 2_000
    );
    // Invalid rules.
    for bad in [
        vec![Bracket {
            from: 10,
            rate_bp: 100,
        }],
        vec![Bracket {
            from: 0,
            rate_bp: 10_001,
        }],
        vec![
            Bracket {
                from: 0,
                rate_bp: 1,
            },
            Bracket {
                from: 0,
                rate_bp: 2,
            },
        ],
    ] {
        assert!(matches!(
            err(
                &s,
                C::SetTaxRule {
                    polity: 1,
                    kind: TaxKind::Land,
                    brackets: bad,
                    date: JAN
                }
            ),
            CommandError::InvalidArgument(_)
        ));
    }
    // Epoch: income tax from 1799 in realism mode.
    assert!(matches!(
        err(
            &s,
            C::SetTaxRule {
                polity: 1,
                kind: TaxKind::Income,
                brackets: rule.clone(),
                date: FiscalDate::new(1700, 1, 1)
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut s,
        C::SetTaxRule {
            polity: 1,
            kind: TaxKind::Income,
            brackets: rule,
            date: JAN,
        },
    );
    ok(
        &mut s,
        C::SetTaxBase {
            polity: 1,
            kind: TaxKind::Income,
            year: 1936,
            base: 10_000,
        },
    );
    assert!(matches!(
        err(
            &s,
            C::CollectTaxes {
                polity: 1,
                currency: CUR,
                year: 1936,
                enforcement: 101,
                date: JULY
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::CollectTaxes {
                polity: 1,
                currency: CUR,
                year: 1937,
                enforcement: 50,
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut s,
        C::CollectTaxes {
            polity: 1,
            currency: CUR,
            year: 1936,
            enforcement: 50,
            date: JULY,
        },
    );
    assert_eq!(s.cash(1, CUR), 1_200, "2400 due x 50 % enforcement");
    assert_eq!(s.summary(1, CUR, 1936).revenue, 1_200);
    assert!(matches!(
        err(
            &s,
            C::CollectTaxes {
                polity: 1,
                currency: CUR,
                year: 1936,
                enforcement: 50,
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
}

#[test]
fn interest_is_paid_when_due() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 1_000);
    budget(&mut s, &[], 0, 10_000);
    for bad in [
        issue(1_000, 5_001, 5, JULY),
        issue(1_000, 500, 0, JULY),
        issue(0, 500, 5, JULY),
    ] {
        assert!(matches!(err(&s, bad), CommandError::InvalidArgument(_)));
    }
    ok(&mut s, issue(10_000, 500, 2, JULY));
    let schedule = s.schedule(1, CUR);
    assert_eq!(
        schedule,
        vec![
            Payment {
                date: FiscalDate::new(1937, 7, 1),
                bond: BondId(1),
                interest: 500,
                principal: 0
            },
            Payment {
                date: FiscalDate::new(1938, 7, 1),
                bond: BondId(1),
                interest: 500,
                principal: 10_000
            },
        ]
    );
    assert_eq!(s.debt_service(1, CUR, 1938), 10_500);
    // Nothing is due before the date.
    ok(&mut s, service(FiscalDate::new(1937, 6, 30)));
    assert_eq!(s.cash(1, CUR), 11_000);
    ok(&mut s, service(FiscalDate::new(1937, 7, 1)));
    assert_eq!(s.cash(1, CUR), 10_500);
    assert_eq!(s.summary(1, CUR, 1937).interest, 500);
    assert_eq!(s.journal.last().unwrap().date, FiscalDate::new(1937, 7, 1));
    // Servicing again does not pay twice; at maturity interest and principal are paid.
    ok(&mut s, service(FiscalDate::new(1937, 12, 31)));
    assert_eq!(s.cash(1, CUR), 10_500);
    ok(&mut s, service(FiscalDate::new(1940, 1, 1)));
    assert_eq!(s.cash(1, CUR), 0);
    assert_eq!(s.bonds[&BondId(1)].status, BondStatus::Repaid);
    assert_eq!(s.summary(1, CUR, 1938).debt, 0);
    assert!(s.schedule(1, CUR).is_empty());
}

#[test]
fn shortfalls_become_arrears_and_bonds_can_be_restructured() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 0);
    budget(&mut s, &[(Category::Military, 10_000)], 0, 10_000);
    ok(&mut s, issue(10_000, 1_000, 1, JAN));
    ok(&mut s, spend(Category::Military, 9_500, JULY));
    let ev = ok(&mut s, service(FiscalDate::new(1937, 1, 1)));
    assert!(ev.contains(&BudgetEvent::Default(BondId(1))));
    let b = &s.bonds[&BondId(1)];
    // Cash 500: interest 1000 → 500 paid, 500 arrears; principal 10000 all in arrears.
    assert_eq!(
        (b.status, b.arrears, b.outstanding),
        (BondStatus::Defaulted, 10_500, 0)
    );
    assert_eq!(s.cash(1, CUR), 0);
    let sum = s.summary(1, CUR, 1937);
    assert!(sum.defaulted);
    assert_eq!((sum.arrears, sum.debt), (10_500, 0));
    // Arrears are paid from cash only.
    assert!(matches!(
        err(
            &s,
            C::PayArrears {
                bond: BondId(1),
                amount: 1,
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    // Restructuring with a 20 % haircut replaces the claim by a new bond.
    assert!(matches!(
        err(
            &s,
            C::Restructure {
                bond: BondId(1),
                coupon_bp: 300,
                years: 10,
                haircut_bp: 9_500,
                date: FiscalDate::new(1937, 2, 1)
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    ok(
        &mut s,
        C::Restructure {
            bond: BondId(1),
            coupon_bp: 300,
            years: 10,
            haircut_bp: 2_000,
            date: FiscalDate::new(1937, 2, 1),
        },
    );
    assert_eq!(s.bonds[&BondId(1)].status, BondStatus::Restructured);
    let n = &s.bonds[&BondId(2)];
    assert_eq!(
        (n.principal, n.replaces, n.status),
        (8_400, Some(BondId(1)), BondStatus::Active)
    );
    let sum = s.summary(1, CUR, 1937);
    assert_eq!((sum.arrears, sum.debt, sum.defaulted), (0, 8_400, false));
    assert_eq!(
        s.balance(1, CUR, AccountKind::Equity),
        -2_100,
        "haircut gain"
    );
    assert!(matches!(
        err(
            &s,
            C::Restructure {
                bond: BondId(1),
                coupon_bp: 300,
                years: 10,
                haircut_bp: 0,
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
}

#[test]
fn early_repayment_and_arrears_payment_cure_a_bond() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 100);
    budget(&mut s, &[], 0, 1_000);
    ok(&mut s, issue(1_000, 1_000, 3, JAN));
    ok(
        &mut s,
        C::Repay {
            bond: BondId(1),
            amount: 400,
            date: JULY,
        },
    );
    assert_eq!(s.bonds[&BondId(1)].outstanding, 600);
    assert!(matches!(
        err(
            &s,
            C::Repay {
                bond: BondId(1),
                amount: 601,
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    // Coupon on 600 = 60 is paid, cash 700 - 60.
    ok(&mut s, service(FiscalDate::new(1937, 1, 1)));
    assert_eq!(s.cash(1, CUR), 640);
    ok(
        &mut s,
        C::Repay {
            bond: BondId(1),
            amount: 600,
            date: JULY,
        },
    );
    assert_eq!(s.bonds[&BondId(1)].status, BondStatus::Repaid);
    assert!(
        s.schedule(1, CUR).is_empty(),
        "no coupons after full repayment"
    );
}

#[test]
fn sandbox_bookings_are_logged_and_avoid_debt_accounts() {
    let mut s = BudgetState::new();
    open(&mut s, 1, CUR, 100);
    let lines = vec![
        Line::debit(AccountKind::Cash, 50),
        Line::credit(AccountKind::Equity, 50),
    ];
    assert!(matches!(
        err(
            &s,
            C::Book {
                polity: 1,
                currency: CUR,
                lines: lines.clone(),
                memo: "Zuschuss".into(),
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Test".into(),
            date: JULY,
        },
    );
    let unbalanced = vec![
        Line::debit(AccountKind::Cash, 50),
        Line::credit(AccountKind::Equity, 40),
    ];
    assert!(matches!(
        err(
            &s,
            C::Book {
                polity: 1,
                currency: CUR,
                lines: unbalanced,
                memo: "x".into(),
                date: JULY
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    let debt = vec![
        Line::debit(AccountKind::Cash, 50),
        Line::credit(AccountKind::Debt, 50),
    ];
    assert!(matches!(
        err(
            &s,
            C::Book {
                polity: 1,
                currency: CUR,
                lines: debt,
                memo: "x".into(),
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    let overdraw = vec![
        Line::debit(AccountKind::Expense(Category::Other), 500),
        Line::credit(AccountKind::Cash, 500),
    ];
    assert!(matches!(
        err(
            &s,
            C::Book {
                polity: 1,
                currency: CUR,
                lines: overdraw,
                memo: "x".into(),
                date: JULY
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut s,
        C::Book {
            polity: 1,
            currency: CUR,
            lines,
            memo: "Zuschuss".into(),
            date: JULY,
        },
    );
    assert_eq!(s.cash(1, CUR), 150);
    assert_eq!(s.log.len(), 2);
    assert_eq!(s.log[1].kind, LogKind::ManualBooking);
    // Sandbox removes the epoch limit of tax kinds.
    ok(
        &mut s,
        C::SetTaxRule {
            polity: 1,
            kind: TaxKind::Income,
            brackets: TaxRule::flat(500).brackets,
            date: FiscalDate::new(1700, 1, 1),
        },
    );
}

#[test]
fn seed_fixture_is_consistent() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    let cur = SEED_CURRENCY;
    let y36 = s.summary(1, cur, 1936);
    // Income: 800M x 15 % + 400M x 30 % = 240M; customs 40M; enforcement 80 %.
    assert_eq!(y36.revenue, 224_000_000);
    assert_eq!(y36.spending, 235_000_000);
    assert_eq!(y36.borrowed, 50_000_000);
    assert_eq!(y36.balance, -11_000_000);
    let y37 = s.summary(1, cur, 1937);
    assert_eq!(y37.interest, 2_250_000);
    assert_eq!(
        y37.cash,
        100_000_000 + 50_000_000 + 224_000_000 - 235_000_000 - 2_250_000
    );
    assert_eq!(y37.debt, 50_000_000);
    assert_eq!(s.schedule(1, cur).len(), 4);
    let p2 = s.summary(2, cur, 1937);
    assert_eq!(s.bonds[&BondId(2)].status, BondStatus::Restructured);
    assert_eq!(p2.debt, 6_860_000, "claim 9.8M minus 30 %");
    assert!(!p2.defaulted);
}

#[test]
fn canonical_roundtrip_and_determinism() {
    let s = seed_fixture();
    roundtrip(&s);
    roundtrip(&C::Book {
        polity: 1,
        currency: CUR,
        lines: vec![
            Line::debit(AccountKind::Tax(TaxKind::Land), 1),
            Line::credit(AccountKind::Expense(Category::Health), 1),
        ],
        memo: "x".into(),
        date: JAN,
    });
    roundtrip(&C::PlanBudget {
        polity: 1,
        currency: CUR,
        year: 1936,
        spending: BTreeMap::from([(Category::Transfers, 5)]),
        revenue: 1,
        borrowing: 2,
    });
    roundtrip(&BudgetEvent::Budget(1, GLD, 1937));
    roundtrip(&s.summary(1, SEED_CURRENCY, 1936));
    let enc = |s: &BudgetState| {
        let mut e = Encoder::new();
        e.put(s);
        e.finish()
    };
    assert_eq!(enc(&seed_fixture()), enc(&seed_fixture()));
    // Lower-case currency codes do not decode.
    let bytes = *b"kds";
    assert!(Decoder::new(&bytes).get::<Currency>().is_err());
}
