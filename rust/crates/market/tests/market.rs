use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};
use kod_market::*;

use MarketCommand as C;

fn ok(s: &mut MarketState, c: C) -> Vec<MarketEvent> {
    let ev = s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
    assert!(s.check().is_empty(), "{:?}", s.check());
    ev
}

fn err(s: &MarketState, c: C) -> CommandError {
    s.validate(&c).expect_err("must be rejected")
}

fn commodity(s: &mut MarketState, id: CommodityId, name: &str, price: Money, weight: u64) {
    ok(
        s,
        C::AddCommodity {
            id,
            name: name.into(),
            category: Category::Food,
            unit: "t".into(),
            base_price: price,
            basket_weight: weight,
        },
    );
}

fn market(s: &mut MarketState, id: MarketId, polity: PolityRef, money: bool) {
    ok(
        s,
        C::AddMarket {
            id,
            name: format!("Markt {id}"),
            polity,
            money,
        },
    );
}

fn supply(m: MarketId, c: CommodityId, amount: u64) -> C {
    C::Supply(SupplyOrder {
        market: m,
        commodity: c,
        amount,
        source: SupplySource::Production,
    })
}

fn demand(m: MarketId, c: CommodityId, amount: u64) -> C {
    C::Demand(DemandOrder {
        market: m,
        commodity: c,
        amount,
        consumer: Consumer::Households,
    })
}

fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(v: &T) {
    let mut e = Encoder::new();
    e.put(v);
    let bytes = e.finish();
    let mut d = Decoder::new(&bytes);
    let back: T = d.get().expect("decode");
    assert_eq!(&back, v);
}

/// One grain market: steady supply 1 000 t, demand 1 000 t, stock 1 000 t.
fn grain() -> MarketState {
    let mut s = MarketState::new();
    commodity(&mut s, 1, "Getreide", 100, 10);
    market(&mut s, 1, 1, true);
    ok(
        &mut s,
        C::Seed {
            market: 1,
            commodity: 1,
            amount: 1_000,
        },
    );
    s
}

fn month(s: &mut MarketState, sup: u64, dem: u64) {
    if sup > 0 {
        ok(s, supply(1, 1, sup));
    }
    if dem > 0 {
        ok(s, demand(1, 1, dem));
    }
    ok(s, C::ClearPeriod);
}

#[test]
fn apportion_is_exact_and_deterministic() {
    assert_eq!(apportion(10, &[1, 1, 1]), vec![4, 3, 3]);
    assert_eq!(apportion(7, &[0, 0]), vec![0, 0]);
    assert_eq!(apportion(5, &[3, 1, 0, 1]).iter().sum::<u64>(), 5);
}

#[test]
fn invalid_input_is_rejected() {
    let mut s = grain();
    assert!(matches!(
        err(
            &s,
            C::AddCommodity {
                id: 1,
                name: "Getreide".into(),
                category: Category::Food,
                unit: "t".into(),
                base_price: 1,
                basket_weight: 0
            }
        ),
        CommandError::Conflict(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::AddCommodity {
                id: 2,
                name: " x".into(),
                category: Category::Raw,
                unit: "t".into(),
                base_price: 1,
                basket_weight: 0
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::AddCommodity {
                id: 2,
                name: "Kohle".into(),
                category: Category::Raw,
                unit: "t".into(),
                base_price: 0,
                basket_weight: 0
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(&s, supply(9, 1, 1)),
        CommandError::UnknownTarget(_)
    ));
    assert!(matches!(
        err(&s, demand(1, 9, 1)),
        CommandError::UnknownTarget(_)
    ));
    assert!(matches!(
        err(&s, demand(1, 1, 0)),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::SetSubstitute {
                commodity: 1,
                substitute: 1,
                share_bp: 100
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    market(&mut s, 2, 1, true);
    // Shipping needs market access and enough stock.
    let ship = |amount| C::Ship {
        from: 1,
        to: 2,
        commodity: 1,
        amount,
    };
    assert!(matches!(err(&s, ship(10)), CommandError::Conflict(_)));
    ok(
        &mut s,
        C::SetAccess {
            a: 1,
            b: 2,
            open: true,
        },
    );
    assert!(matches!(err(&s, ship(1_001)), CommandError::Conflict(_)));
    ok(&mut s, ship(400));
    assert_eq!(s.stock(1, 1), 600);
    assert_eq!(s.stock(2, 1), 400);
    ok(
        &mut s,
        C::SetAccess {
            a: 2,
            b: 1,
            open: false,
        },
    );
    assert!(matches!(err(&s, ship(1)), CommandError::Conflict(_)));
    assert!(matches!(
        err(&s, C::SetStart((1800, 1))),
        CommandError::Conflict(_)
    ));
}

#[test]
fn stocks_never_negative_and_balance_holds() {
    let mut s = grain();
    // Demand far above the stock: everything is consumed, the rest is unmet.
    month(&mut s, 200, 5_000);
    assert_eq!(s.stock(1, 1), 0);
    let b = s.balances[&((1936, 1), (1, 1))];
    assert_eq!(b.opening, 0);
    assert_eq!(b.seeded, 1_000);
    assert_eq!(b.produced, 200);
    assert_eq!(b.consumed_total(), 1_200);
    assert_eq!(b.unmet, 3_800);
    assert_eq!(b.closing, Some(0));
    assert_eq!(u128::from(b.closing.unwrap()), b.expected_closing());
    // Next period opens with the closing stock.
    assert_eq!(s.period, (1936, 2));
    assert_eq!(s.balances[&((1936, 2), (1, 1))].opening, 0);
    // Without supply nothing can be consumed.
    month(&mut s, 0, 100);
    assert_eq!(s.balances[&((1936, 2), (1, 1))].consumed_total(), 0);
    assert!(s.check().is_empty());
    // Twelve months later the year changes.
    for _ in 0..11 {
        month(&mut s, 1_000, 1_000);
    }
    assert_eq!(s.period, (1937, 2));
}

#[test]
fn prices_react_bounded_to_scarcity() {
    let mut s = grain();
    // Equilibrium: stock covers one period of demand.
    for _ in 0..6 {
        month(&mut s, 1_000, 1_000);
    }
    let p0 = s.inventories[&(1, 1)].price;
    assert!((95..=105).contains(&p0), "{p0}");
    // Supply shock: supply drops to a fifth.
    let mut prev = p0;
    let mut peak = p0;
    for _ in 0..6 {
        month(&mut s, 200, 1_000);
        let p = s.inventories[&(1, 1)].price;
        assert!(p >= prev, "price must not fall in a shortage");
        assert!(
            p - prev <= prev * MAX_STEP_BP / 10_000 + 1,
            "step limit {prev} → {p}"
        );
        prev = p;
        peak = peak.max(p);
    }
    assert!(peak > p0 * 3 / 2, "shock raises the price: {p0} → {peak}");
    assert!(peak <= 100 * 10, "band");
    // Recovery: supply returns above demand; the price falls back step by step.
    for _ in 0..60 {
        month(&mut s, 1_500, 1_000);
        let p = s.inventories[&(1, 1)].price;
        assert!(
            prev - p <= prev * MAX_STEP_BP / 10_000 + 1,
            "step limit {prev} → {p}"
        );
        prev = p;
    }
    for _ in 0..24 {
        month(&mut s, 1_000, 1_000);
    }
    let end = s.inventories[&(1, 1)].price;
    assert!(end < peak, "price recovers: {peak} → {end}");
    assert!(s.check().is_empty());
    // Price band: never below a tenth of the base price.
    for _ in 0..100 {
        month(&mut s, 100_000, 1);
    }
    assert_eq!(s.inventories[&(1, 1)].price, 10);
}

#[test]
fn next_price_is_damped_and_capped() {
    // At the stock target the price stays.
    assert_eq!(next_price(100, 100, 500, 1_000), 100);
    // Strong scarcity: +10 % at most.
    assert_eq!(next_price(100, 100, 10_000, 1_000), 110);
    // Glut: −10 % at most.
    assert_eq!(next_price(100, 100, 1, 1_000_000), 90);
    // Mild scarcity: half of the gap.
    assert_eq!(next_price(100, 100, 525, 1_000), 102);
    // No units and no demand: unchanged.
    assert_eq!(next_price(77, 100, 0, 0), 77);
    // Band.
    assert_eq!(next_price(1_000, 100, 10_000, 1), 1_000);
    assert_eq!(next_price(10, 100, 0, 1_000), 10);
}

#[test]
fn substitution_moves_part_of_a_shortage() {
    let mut s = MarketState::new();
    commodity(&mut s, 1, "Getreide", 48, 0);
    commodity(&mut s, 2, "Kartoffeln", 20, 0);
    market(&mut s, 1, 1, true);
    ok(
        &mut s,
        C::SetSubstitute {
            commodity: 1,
            substitute: 2,
            share_bp: 5_000,
        },
    );
    ok(&mut s, supply(1, 1, 1_000));
    ok(&mut s, supply(1, 2, 3_000));
    ok(&mut s, demand(1, 1, 3_000));
    ok(&mut s, demand(1, 2, 1_000));
    ok(&mut s, C::ClearPeriod);
    let g = s.balances[&((1936, 1), (1, 1))];
    let k = s.balances[&((1936, 1), (1, 2))];
    // Grain short by 2 000, half (1 000) moves to potatoes with 2 000 spare.
    assert_eq!(g.substituted, -1_000);
    assert_eq!(k.substituted, 1_000);
    assert_eq!(g.consumed_total(), 1_000);
    assert_eq!(g.unmet, 1_000);
    assert_eq!(k.consumed_total(), 2_000);
    assert_eq!(k.closing, Some(1_000));
    // Substitution is limited by the substitute's spare units.
    ok(&mut s, demand(1, 1, 5_000));
    ok(&mut s, demand(1, 2, 900));
    ok(&mut s, C::ClearPeriod);
    assert_eq!(s.balances[&((1936, 2), (1, 2))].substituted, 100);
}

#[test]
fn inflation_comes_from_the_basket() {
    let mut s = MarketState::new();
    commodity(&mut s, 1, "Getreide", 100, 3);
    commodity(&mut s, 2, "Stahl", 200, 0);
    market(&mut s, 1, 7, true);
    market(&mut s, 2, 7, true);
    ok(&mut s, C::ClearPeriod);
    let i = s.latest_index(0, 7).expect("polity index");
    assert_eq!(i.index, INDEX_BASE);
    assert_eq!(i.inflation_bp, 0);
    // Scarce grain in market 1 raises its index; steel is not in the basket.
    ok(&mut s, demand(1, 1, 1_000));
    ok(&mut s, demand(1, 2, 1_000));
    ok(&mut s, C::ClearPeriod);
    let m1 = s.latest_index(1, 7).unwrap();
    let m2 = s.latest_index(2, 7).unwrap();
    let p = s.latest_index(0, 7).unwrap();
    assert_eq!(m1.index, 11_000);
    assert_eq!(m1.inflation_bp, 1_000);
    assert_eq!(m2.index, INDEX_BASE);
    // Polity: basket cost (330 + 300) / (300 + 300).
    assert_eq!(p.index, 10_500);
    assert_eq!(p.inflation_bp, 500);
}

#[test]
fn barter_markets_follow_epoch_rules() {
    let mut s = MarketState::new();
    ok(&mut s, C::SetStart((-1200, 1)));
    commodity(&mut s, 1, "Getreide", 10, 1);
    assert!(matches!(
        err(
            &s,
            C::AddMarket {
                id: 1,
                name: "Ugarit".into(),
                polity: 1,
                money: true
            }
        ),
        CommandError::Conflict(_)
    ));
    market(&mut s, 1, 1, false);
    assert!(matches!(
        err(
            &s,
            C::SetMoney {
                market: 1,
                money: true
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Testspiel".into(),
        },
    );
    ok(
        &mut s,
        C::SetMoney {
            market: 1,
            money: true,
        },
    );
    assert!(s.markets[&1].money);
    assert_eq!(s.mode_log, vec!["Testspiel".to_string()]);
    assert_eq!(s.numeraire(), Some(1));
    // Barter markets clear like money markets (prices in numeraire terms).
    ok(
        &mut s,
        C::SetMoney {
            market: 1,
            money: false,
        },
    );
    ok(&mut s, demand(1, 1, 10));
    ok(&mut s, C::ClearPeriod);
    assert_eq!(s.period, (-1200, 2));
}

#[test]
fn seed_fixture_is_consistent_and_deterministic() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.period, (1936, 2));
    let capital = s.summarise(&[1]);
    let grain = capital.iter().find(|c| c.commodity == 1).expect("grain");
    assert_eq!(s.summarise(&s.markets_of(1)).len(), 6);
    // Capital: 20 000 + 10 000 shipped, demand 45 000 → shortage; part moves to potatoes.
    let b = s.balances[&((1936, 1), (1, 1))];
    assert_eq!(b.shipped_in, 10_000);
    assert!(b.unmet > 0);
    assert!(b.substituted < 0);
    assert_eq!(u128::from(b.closing.unwrap()), b.expected_closing());
    assert!(
        grain.price > grain.previous_price,
        "shortage raises the price"
    );
    assert!(s.latest_index(1, 1).unwrap().index > INDEX_BASE);
    assert!(s.latest_index(0, 1).is_some());
    assert!(!s.markets[&3].money);
    roundtrip(&s);
    roundtrip(&supply(1, 2, 3));
    roundtrip(&C::SetStart((1900, 4)));
    roundtrip(&MarketEvent::Shortage(1, 2, 3));
    let enc = |s: &MarketState| {
        let mut e = Encoder::new();
        e.put(s);
        e.finish()
    };
    assert_eq!(enc(&seed_fixture()), enc(&seed_fixture()));
    // Queries.
    assert_eq!(
        s.answer(&MarketQuery::Check),
        MarketAnswer::Check(Vec::new())
    );
    assert!(matches!(s.answer(&MarketQuery::Market(3)), MarketAnswer::Summary(v) if v.len() == 2));
}
