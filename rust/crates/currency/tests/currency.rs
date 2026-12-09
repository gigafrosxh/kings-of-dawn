use std::collections::{BTreeMap, BTreeSet};

use CurrencyCommand as C;
use MonetaryRegime as R;
use kod_core::{
    ActorId, CommandEnvelope, CommandError, CommandOutcome, Decode, Domain, Encode, Fixed,
    SaveFile, SimDate, Simulation, Tick,
};
use kod_currency::*;

fn code(bytes: &[u8; 3]) -> CurrencyCode {
    CurrencyCode::new(*bytes).unwrap()
}

fn ikr() -> CurrencyCode {
    code(b"IKR")
}

fn slr() -> CurrencyCode {
    code(b"SLR")
}

fn unit() -> CurrencyCode {
    code(b"UNI")
}

fn rate(numerator: i64, denominator: i64) -> Fixed {
    Fixed::from_ratio(numerator, denominator).unwrap()
}

fn definition(code: CurrencyCode, regime: MonetaryRegime) -> C {
    C::Define {
        currency: Currency {
            code,
            name: format!("{} fixture", code.as_str()),
            denominations: BTreeMap::from([(100, Denomination::Coin)]),
        },
        regime,
    }
}

fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: &T) {
    let bytes = value.to_canonical_bytes();
    let decoded = T::from_canonical_bytes(&bytes).unwrap();
    assert_eq!(&decoded, value);
    assert_eq!(decoded.to_canonical_bytes(), bytes);
}

fn ok(state: &mut CurrencyState, command: C) -> Vec<CurrencyEvent> {
    roundtrip(&command);
    let events = state
        .execute(&command)
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert_eq!(state.check(), Ok(()));
    for event in &events {
        roundtrip(event);
    }
    events
}

fn fail(state: &mut CurrencyState, command: C) -> CommandError {
    let before = state.to_canonical_bytes();
    let error = state.execute(&command).expect_err("must reject");
    assert_eq!(state.validate(&command), Err(error.clone()));
    assert_eq!(
        state.to_canonical_bytes(),
        before,
        "failed command must be atomic"
    );
    error
}

fn month(state: &mut CurrencyState, flows: &[(PolityRef, Money, Money)]) -> Vec<CurrencyEvent> {
    ok(
        state,
        C::AdvanceMonth {
            period: state.period(),
            flows: flows
                .iter()
                .map(|&(polity, trade_balance, capital_flow)| {
                    (
                        polity,
                        ExternalFlows {
                            trade_balance,
                            capital_flow,
                        },
                    )
                })
                .collect(),
        },
    )
}

fn price(state: &CurrencyState, currency: CurrencyCode) -> Fixed {
    state.quote(currency).unwrap().reference_per_unit
}

fn reserve(amount: Money) -> C {
    C::SetReserve {
        currency: ikr(),
        asset: ReserveAsset::ForeignExchange { currency: slr() },
        amount,
    }
}

fn peg() -> C {
    C::SetRegime {
        currency: ikr(),
        regime: R::Peg {
            anchor: slr(),
            anchor_per_unit: rate(5, 4),
        },
    }
}

fn fund_successor(state: &mut CurrencyState, amount: Money) {
    ok(state, definition(unit(), R::Flexible));
    ok(
        state,
        C::AdjustSupply {
            currency: unit(),
            change: amount,
        },
    );
}

#[test]
fn monthly_quotes_are_endogenous_and_deterministic() {
    let mut state = seed_fixture();
    let mut replay = state.clone();
    let before = price(&state, ikr());
    let flows = [(1, 8_000, 2_000), (2, -8_000, -2_000)];
    assert_eq!(
        month(&mut state, &flows),
        month(&mut replay, &flows.into_iter().rev().collect::<Vec<_>>())
    );
    assert!(price(&state, ikr()) > before);
    assert!(price(&state, slr()) < before);
    assert_eq!(state.to_canonical_bytes(), replay.to_canonical_bytes());
}

#[test]
fn money_growth_interest_and_reserves_influence_quotes() {
    for (policy, appreciates) in [
        (
            C::AdjustSupply {
                currency: ikr(),
                change: 20_000,
            },
            false,
        ),
        (
            C::SetPolicyRate {
                currency: ikr(),
                rate_bp: 400,
            },
            true,
        ),
        (reserve(50_000), true),
    ] {
        let mut state = seed_fixture();
        let initial = price(&state, ikr());
        ok(&mut state, policy);
        assert_eq!(price(&state, ikr()), initial);
        month(&mut state, &[]);
        if appreciates {
            assert!(price(&state, ikr()) > initial);
        } else {
            assert!(price(&state, ikr()) < initial);
        }
        assert_eq!(price(&state, slr()), initial);
    }
}

#[test]
fn realism_forbids_setting_quotes_and_sandbox_permits_it() {
    let quote = FxQuote {
        currency: ikr(),
        reference_per_unit: rate(124, 100),
    };
    let command = C::SetQuote { quote };
    assert_eq!(
        fail(&mut seed_fixture(), command.clone()),
        CommandError::Unauthorized
    );
    let mut sandbox = CurrencyState::new(Mode::Sandbox, (1000, 1)).unwrap();
    ok(&mut sandbox, definition(ikr(), R::Flexible));
    assert_eq!(
        ok(&mut sandbox, command),
        vec![CurrencyEvent::QuoteChanged { quote }]
    );
    assert_eq!(sandbox.quote(ikr()), Some(quote));
}

#[test]
fn a_peg_requires_anchor_currency_reserves_and_tracks_the_anchor() {
    let mut state = seed_fixture();
    ok(
        &mut state,
        C::SetReserve {
            currency: ikr(),
            asset: ReserveAsset::Gold,
            amount: 1_000,
        },
    );
    assert!(matches!(fail(&mut state, peg()), CommandError::Conflict(_)));
    ok(&mut state, reserve(500));
    ok(&mut state, peg());
    month(&mut state, &[(1, -100, 0), (2, 1_000, 0)]);
    assert_eq!(price(&state, ikr()), price(&state, slr()));
    assert_eq!(
        state.bank(ikr()).unwrap().reserves[&ReserveAsset::ForeignExchange { currency: slr() }],
        400
    );
    assert_eq!(state.payments(1).unwrap().reserve_change, 100);
    month(&mut state, &[(1, 200, 0)]);
    assert_eq!(state.payments(1).unwrap().reserve_change, -200);
    assert_eq!(
        state.bank(ikr()).unwrap().reserves[&ReserveAsset::ForeignExchange { currency: slr() }],
        600
    );
}

#[test]
fn exhausting_reserves_breaks_the_peg_and_clears_the_remainder() {
    for deficit in [250, 400] {
        let mut state = seed_fixture();
        ok(&mut state, reserve(250));
        ok(&mut state, peg());
        let events = month(&mut state, &[(1, -deficit, 0)]);
        assert!(events.contains(&CurrencyEvent::PegBroken { currency: ikr() }));
        let bank = state.bank(ikr()).unwrap();
        assert_eq!(bank.regime, R::Flexible);
        assert!(bank.reserves.is_empty());
        let row = state.payments(1).unwrap();
        assert_eq!(row.reserve_change, 250);
        assert_eq!(row.settlement_capital, deficit - 250);
        assert_eq!(row.total(), 0);
        if deficit > 250 {
            assert!(price(&state, ikr()) < Fixed::ONE);
        }
    }
}

#[test]
fn exchange_values_both_legs_and_never_issues_money() {
    let mut state = sandbox_pair();
    ok(&mut state, reserve(1_000));
    ok(&mut state, peg());
    let events = ok(&mut state, exchange(101));
    assert!(events.contains(&CurrencyEvent::Exchanged {
        polity: 1,
        from: ikr(),
        to: slr(),
        paid: 101,
        received: 126,
    }));
    assert_eq!(state.balance(1, ikr()), 9_899);
    assert_eq!(state.balance(1, slr()), 126);
    let from = state.bank(ikr()).unwrap();
    let to = state.bank(slr()).unwrap();
    assert_eq!((from.money_supply, to.money_supply), (100_000, 100_000));
    assert_eq!(
        (from.circulation_inventory, to.circulation_inventory),
        (90_101, 89_874)
    );
    assert_eq!(
        from.reserves[&ReserveAsset::ForeignExchange { currency: slr() }],
        874
    );
    roundtrip(&state);
}

fn sandbox_pair() -> CurrencyState {
    let mut state = CurrencyState::new(Mode::Sandbox, (1950, 1)).unwrap();
    for (polity, currency) in [(1, ikr()), (2, slr())] {
        for command in [
            definition(currency, R::Flexible),
            C::Adopt { polity, currency },
            C::AdjustSupply {
                currency,
                change: 100_000,
            },
            C::Allocate {
                polity,
                amount: 10_000,
            },
        ] {
            ok(&mut state, command);
        }
    }
    state
}

fn exchange(amount: Money) -> C {
    C::Exchange {
        polity: 1,
        from: ikr(),
        to: slr(),
        amount,
    }
}

#[test]
fn pegged_exchange_checks_anchor_reserves_and_breaks_at_exact_exhaustion() {
    let mut state = sandbox_pair();
    ok(&mut state, reserve(1));
    ok(&mut state, peg());
    fail(&mut state, exchange(100));
    ok(&mut state, reserve(125));
    let events = ok(&mut state, exchange(100));
    assert!(events.contains(&CurrencyEvent::PegBroken { currency: ikr() }));
    assert_eq!(state.balance(1, slr()), 125);
    let bank = state.bank(ikr()).unwrap();
    assert!(bank.reserves.is_empty());
    assert_eq!(bank.regime, R::Flexible);
    assert_eq!(bank.quote.reference_per_unit, Fixed::ONE);
    roundtrip(&state);
}

#[test]
fn buying_pegged_currency_replenishes_its_anchor_reserves() {
    let mut state = sandbox_pair();
    ok(&mut state, reserve(10));
    ok(&mut state, peg());
    ok(
        &mut state,
        C::Exchange {
            polity: 2,
            from: slr(),
            to: ikr(),
            amount: 125,
        },
    );
    let asset = ReserveAsset::ForeignExchange { currency: slr() };
    assert_eq!(state.bank(ikr()).unwrap().reserves[&asset], 135);
    assert_eq!(state.balance(2, slr()), 9_875);
    assert_eq!(state.balance(2, ikr()), 100);
    roundtrip(&state);
}

#[test]
fn realism_derives_parity_and_keeps_a_separate_monthly_float_quote() {
    let mut state = seed_fixture();
    month(&mut state, &[(2, 8_000, 0)]);
    let anchor_price = price(&state, slr());
    assert!(anchor_price > Fixed::ONE);
    ok(&mut state, reserve(500));
    ok(&mut state, peg());
    let expected = Fixed::from_raw(Fixed::ONE.raw() * Fixed::ONE.raw() / anchor_price.raw());
    assert_eq!(
        state.bank(ikr()).unwrap().regime,
        R::Peg {
            anchor: slr(),
            anchor_per_unit: expected
        }
    );
    ok(
        &mut state,
        C::SetPolicyRate {
            currency: ikr(),
            rate_bp: 2_000,
        },
    );
    month(&mut state, &[(2, 8_000, 0)]);
    assert!(price(&state, ikr()) > rate(102, 100));
    ok(
        &mut state,
        C::SetRegime {
            currency: ikr(),
            regime: R::Flexible,
        },
    );
    assert_eq!(price(&state, ikr()), rate(101, 100));
    roundtrip(&state);
}

#[test]
fn reform_uses_the_statutory_rate_and_commits_both_legs_or_neither() {
    let mut state = seed_fixture();
    fund_successor(&mut state, 10_000);
    let reform = C::Reform {
        polity: 1,
        successor: unit(),
        successor_per_old: rate(3, 2),
    };
    assert!(matches!(
        fail(&mut state, reform.clone()),
        CommandError::Conflict(_)
    ));
    ok(
        &mut state,
        C::AdjustSupply {
            currency: unit(),
            change: 5_000,
        },
    );
    assert!(ok(&mut state, reform).contains(&CurrencyEvent::Reformed {
        polity: 1,
        from: ikr(),
        to: unit(),
        paid: 10_000,
        received: 15_000,
    }));
    assert_eq!(state.balance(1, ikr()), 0);
    assert_eq!(state.balance(1, unit()), 15_000);
    assert_eq!(state.view(1).unwrap().currency, Some(unit()));
    assert_eq!(state.bank(unit()).unwrap().money_supply, 15_000);
    assert_eq!(state.balance(2, slr()), 10_000);
}

#[test]
fn union_shares_a_central_bank_and_preserves_each_members_payments() {
    let mut state = seed_fixture();
    fund_successor(&mut state, 20_000);
    let members = BTreeSet::from([1, 2]);
    assert!(
        ok(
            &mut state,
            C::FormUnion {
                currency: unit(),
                members: members.clone()
            }
        )
        .contains(&CurrencyEvent::UnionFormed {
            currency: unit(),
            members
        })
    );
    assert_eq!(state.view(1).unwrap().currency, Some(unit()));
    assert_eq!(state.view(1).unwrap().regime, R::Union);
    assert_eq!(state.view(1).unwrap().quote, state.view(2).unwrap().quote);
    assert_eq!(state.balance(1, unit()), 10_000);
    assert_eq!(state.balance(2, unit()), 10_000);
    month(&mut state, &[(1, 4_000, 0), (2, -4_000, 0)]);
    assert_eq!(state.payments(1).unwrap().trade_balance, 4_000);
    assert_eq!(state.payments(2).unwrap().trade_balance, -4_000);
    ok(&mut state, C::AdoptBarter { polity: 2 });
    assert_eq!(state.view(1).unwrap().regime, R::Flexible);
}

#[test]
fn payments_and_every_journal_entry_balance_over_twenty_four_months() {
    let mut state = seed_fixture();
    ok(&mut state, reserve(10_000));
    ok(&mut state, peg());
    for elapsed in 0..24 {
        month(&mut state, &[(1, -800, 250), (2, 800, -250)]);
        for polity in [1, 2] {
            let row = state.payments(polity).unwrap();
            assert_eq!(row.total(), 0);
            assert_eq!(row.period, (1950 + elapsed / 12, 1 + (elapsed % 12) as u8));
        }
        let remaining = (10_000 - (elapsed + 1) * 550).max(0);
        let movement = (10_000 - elapsed * 550).clamp(0, 550);
        let asset = ReserveAsset::ForeignExchange { currency: slr() };
        assert_eq!(
            state.payments(1).unwrap().reserve_change,
            i64::from(movement)
        );
        assert_eq!(state.payments(2).unwrap().reserve_change, 0);
        assert_eq!(
            state
                .bank(ikr())
                .unwrap()
                .reserves
                .get(&asset)
                .copied()
                .unwrap_or(0),
            i64::from(remaining)
        );
        let period = state.payments(1).unwrap().period;
        let postings: Vec<_> = state
            .journal()
            .iter()
            .filter(|entry| {
                entry.period == period && matches!(entry.kind, BookingKind::Intervention { .. })
            })
            .copied()
            .collect();
        let expected = (movement > 0).then_some(Booking {
            period,
            unit: Unit::Reference,
            kind: BookingKind::Intervention { polity: 1 },
            debit: Account::ReserveCounterparty,
            credit: Account::Reserve { bank: ikr(), asset },
            amount: i64::from(movement),
        });
        assert_eq!(postings, expected.into_iter().collect::<Vec<_>>());
    }
    assert_eq!(state.period(), (1952, 1));
    assert_eq!(state.bank(ikr()).unwrap().regime, R::Flexible);
    assert_eq!(
        state
            .journal()
            .iter()
            .filter(|e| matches!(e.kind, BookingKind::Intervention { .. }))
            .count(),
        19
    );
}

#[test]
fn realism_derives_metal_and_gold_parity_even_without_reserves() {
    for (requested, derived) in [
        (
            R::Metal {
                asset: ReserveAsset::Silver,
                units_per_reserve: 9999,
            },
            R::Metal {
                asset: ReserveAsset::Silver,
                units_per_reserve: 2,
            },
        ),
        (
            R::GoldStandard {
                units_per_reserve: 9999,
            },
            R::GoldStandard {
                units_per_reserve: 2,
            },
        ),
    ] {
        let mut state = CurrencyState::new(Mode::Realism, (1936, 1)).unwrap();
        ok(&mut state, definition(slr(), requested));
        assert_eq!(price(&state, slr()), Fixed::ONE);
        ok(&mut state, definition(ikr(), R::Flexible));
        ok(
            &mut state,
            C::Adopt {
                polity: 1,
                currency: ikr(),
            },
        );
        for _ in 0..4 {
            month(&mut state, &[(1, -100, 0)]);
        }
        assert_eq!(price(&state, ikr()), rate(6561, 10_000));
        ok(
            &mut state,
            C::SetRegime {
                currency: ikr(),
                regime: requested,
            },
        );
        let bank = state.bank(ikr()).unwrap();
        assert!(bank.reserves.is_empty());
        assert_eq!(bank.money_supply, 0);
        assert_eq!(bank.regime, derived);
        assert_eq!(bank.quote.reference_per_unit, rate(1, 2));
    }
}

#[test]
fn metal_money_supply_is_backed_and_retirement_requires_inventory() {
    let regime = R::Metal {
        asset: ReserveAsset::Silver,
        units_per_reserve: 4,
    };
    let mut state = CurrencyState::new(Mode::Sandbox, (1200, 1)).unwrap();
    ok(&mut state, definition(slr(), regime));
    ok(
        &mut state,
        C::Adopt {
            polity: 2,
            currency: slr(),
        },
    );
    ok(
        &mut state,
        C::SetReserve {
            currency: slr(),
            asset: ReserveAsset::Silver,
            amount: 300,
        },
    );
    ok(
        &mut state,
        C::Allocate {
            polity: 2,
            amount: 800,
        },
    );
    assert_eq!(state.bank(slr()).unwrap().money_supply, 1_200);
    assert_eq!(price(&state, slr()), rate(1, 4));
    assert!(matches!(
        fail(
            &mut state,
            C::AdjustSupply {
                currency: slr(),
                change: 1
            }
        ),
        CommandError::Conflict(_)
    ));
    assert!(matches!(
        fail(
            &mut state,
            C::SetReserve {
                currency: slr(),
                asset: ReserveAsset::Silver,
                amount: 100
            }
        ),
        CommandError::Conflict(_)
    ));
    ok(
        &mut state,
        C::SetReserve {
            currency: slr(),
            asset: ReserveAsset::Silver,
            amount: 200,
        },
    );
    month(&mut state, &[(2, -900, 0)]);
    assert_eq!(state.bank(slr()).unwrap().money_supply, 800);
    assert_eq!(price(&state, slr()), rate(1, 4));
}

#[test]
fn barter_has_no_domestic_money_fx_quote_or_monetary_settlement() {
    let mut state = seed_fixture();
    ok(&mut state, C::AdoptBarter { polity: 1 });
    let view = state.view(1).unwrap();
    assert_eq!(
        (view.regime, view.currency, view.balance, view.quote),
        (R::Barter, None, 0, None)
    );
    fail(
        &mut state,
        C::Allocate {
            polity: 1,
            amount: 100,
        },
    );
    fail(
        &mut state,
        C::Exchange {
            polity: 1,
            from: ikr(),
            to: slr(),
            amount: 100,
        },
    );
    let period = state.period();
    fail(
        &mut state,
        C::AdvanceMonth {
            period,
            flows: BTreeMap::from([(
                1,
                ExternalFlows {
                    trade_balance: 1,
                    capital_flow: 0,
                },
            )]),
        },
    );
    month(&mut state, &[]);
    assert_eq!(state.payments(1), None);
}

#[test]
fn era_rules_gate_adoption_and_retire_the_historical_gold_standard() {
    let gold = R::GoldStandard {
        units_per_reserve: 1,
    };
    let peg_regime = R::Peg {
        anchor: slr(),
        anchor_per_unit: Fixed::ONE,
    };
    for (regime, year, expected) in [
        (R::Flexible, 1699, false),
        (R::Flexible, 1700, true),
        (peg_regime, 1943, false),
        (peg_regime, 1944, true),
        (gold, 1815, false),
        (gold, 1816, true),
        (gold, 1971, true),
        (gold, 1972, false),
        (R::Commodity { commodity: 1 }, -3000, true),
    ] {
        assert_eq!(regime.available(Mode::Realism, year), expected);
        assert!(regime.available(Mode::Sandbox, year));
    }
    let mut early = CurrencyState::new(Mode::Realism, (1699, 12)).unwrap();
    assert!(matches!(
        fail(&mut early, definition(ikr(), R::Flexible)),
        CommandError::Conflict(_)
    ));
    let mut early_peg = CurrencyState::new(Mode::Realism, (1943, 12)).unwrap();
    ok(&mut early_peg, definition(ikr(), R::Flexible));
    ok(&mut early_peg, definition(slr(), R::Flexible));
    ok(&mut early_peg, reserve(100));
    assert!(matches!(
        fail(&mut early_peg, peg()),
        CommandError::Conflict(_)
    ));
    month(&mut early_peg, &[]);
    ok(&mut early_peg, peg());

    let mut late = CurrencyState::new(Mode::Realism, (1971, 12)).unwrap();
    ok(&mut late, definition(ikr(), gold));
    assert!(
        month(&mut late, &[]).contains(&CurrencyEvent::RegimeChanged {
            currency: ikr(),
            regime: R::Flexible
        })
    );
    assert_eq!(late.bank(ikr()).unwrap().regime, R::Flexible);
    assert!(matches!(
        fail(
            &mut late,
            C::SetRegime {
                currency: ikr(),
                regime: gold
            }
        ),
        CommandError::Conflict(_)
    ));
}

#[test]
fn malformed_inputs_and_insufficient_funds_are_rejected_atomically() {
    let mut state = seed_fixture();
    assert!(CurrencyCode::new(*b"Ikr").is_err());
    assert!(CurrencyState::new(Mode::Sandbox, (1950, 13)).is_err());

    let mut malformed = definition(unit(), R::Flexible);
    let C::Define { currency, .. } = &mut malformed else {
        unreachable!()
    };
    currency.denominations.insert(0, Denomination::Coin);
    assert!(matches!(
        fail(&mut state, malformed),
        CommandError::InvalidArgument(_)
    ));
    for command in [
        definition(ikr(), R::Flexible),
        C::Adopt {
            polity: 0,
            currency: slr(),
        },
        C::Adopt {
            polity: 3,
            currency: slr(),
        },
        C::Allocate {
            polity: 1,
            amount: -1,
        },
        C::Allocate {
            polity: 1,
            amount: 90_001,
        },
        C::AdjustSupply {
            currency: slr(),
            change: Money::MIN,
        },
        C::SetPolicyRate {
            currency: ikr(),
            rate_bp: 5_001,
        },
        reserve(-1),
        C::Exchange {
            polity: 1,
            from: ikr(),
            to: slr(),
            amount: 10_001,
        },
        C::FormUnion {
            currency: ikr(),
            members: BTreeSet::from([1, 99]),
        },
    ] {
        fail(&mut state, command);
    }
}

fn replace_booking(state: &CurrencyState, old: Booking, new: Option<Booking>) -> Vec<u8> {
    let old = old.to_canonical_bytes();
    let mut bytes = state.to_canonical_bytes();
    let matches: Vec<_> = bytes
        .windows(old.len())
        .enumerate()
        .filter_map(|(offset, window)| (window == old).then_some(offset))
        .collect();
    let [offset] = matches.as_slice() else {
        panic!("expected one matching posting")
    };
    bytes.splice(
        *offset..*offset + old.len(),
        new.map(|entry| entry.to_canonical_bytes())
            .unwrap_or_default(),
    );
    bytes
}

#[test]
fn codec_rejects_missing_or_misdirected_fx_credit() {
    let mut state = seed_fixture();
    ok(&mut state, exchange(101));
    roundtrip(&state);
    let credit = *state.journal().last().unwrap();
    assert_eq!(credit.debit, Account::Wallet { polity: 1 });
    assert!(CurrencyState::from_canonical_bytes(&replace_booking(&state, credit, None)).is_err());

    let wrong_wallet = Booking {
        debit: Account::Wallet { polity: 2 },
        ..credit
    };
    assert!(
        CurrencyState::from_canonical_bytes(&replace_booking(&state, credit, Some(wrong_wallet)))
            .is_err()
    );

    // A standalone entry with only the valid debit has a complete wire
    // envelope and enough funds. Its missing credit must still be rejected.
    let debit = state.journal()[state.journal().len() - 2].to_canonical_bytes();
    let mut orphan = state.to_canonical_bytes();
    let offset = orphan
        .windows(debit.len())
        .position(|window| window == debit)
        .unwrap();
    assert_eq!(orphan[offset - 1], 1); // Transfer record
    orphan[offset - 1] = 0; // Standalone posting record
    orphan.truncate(offset + debit.len());
    assert!(CurrencyState::from_canonical_bytes(&orphan).is_err());
}

#[test]
fn codec_validates_interventions_against_the_peg_active_when_booked() {
    let mut state = seed_fixture();
    fund_successor(&mut state, 1_000);
    let wrong_asset = ReserveAsset::ForeignExchange { currency: unit() };
    ok(
        &mut state,
        C::SetReserve {
            currency: ikr(),
            asset: wrong_asset,
            amount: 1_000,
        },
    );
    ok(&mut state, reserve(500));
    ok(&mut state, peg());
    month(&mut state, &[(1, -100, 0)]);
    let intervention = *state.journal().last().unwrap();
    assert_eq!(intervention.kind, BookingKind::Intervention { polity: 1 });

    // The intervention used SLR, even though the bank now pegs to UNI.
    ok(
        &mut state,
        C::SetRegime {
            currency: ikr(),
            regime: R::Peg {
                anchor: unit(),
                anchor_per_unit: Fixed::ONE,
            },
        },
    );
    roundtrip(&state);
    let altered = Booking {
        credit: Account::Reserve {
            bank: ikr(),
            asset: wrong_asset,
        },
        ..intervention
    };
    let bytes = replace_booking(&state, intervention, Some(altered));
    assert!(CurrencyState::from_canonical_bytes(&bytes).is_err());
}

#[test]
fn reform_and_union_cannot_erase_a_positive_balance_rounded_to_zero() {
    let mut state = sandbox_pair();
    let tiny = code(b"TNY");
    for command in [
        definition(tiny, R::Flexible),
        C::Adopt {
            polity: 3,
            currency: tiny,
        },
        C::AdjustSupply {
            currency: tiny,
            change: 100,
        },
        C::Allocate {
            polity: 3,
            amount: 1,
        },
        C::SetQuote {
            quote: FxQuote {
                currency: tiny,
                reference_per_unit: rate(1, 2),
            },
        },
    ] {
        ok(&mut state, command);
    }
    fund_successor(&mut state, 100_000);
    assert!(matches!(
        fail(
            &mut state,
            C::Reform {
                polity: 3,
                successor: unit(),
                successor_per_old: rate(1, 2),
            }
        ),
        CommandError::Conflict(_)
    ));
    assert!(matches!(
        fail(
            &mut state,
            C::FormUnion {
                currency: unit(),
                members: BTreeSet::from([1, 3]),
            }
        ),
        CommandError::Conflict(_)
    ));
    assert_eq!(state.view(3).unwrap().currency, Some(tiny));
    assert_eq!(state.balance(3, tiny), 1);
    assert_eq!(state.balance(1, ikr()), 10_000);
    assert_eq!(state.bank(unit()).unwrap().regime, R::Flexible);
}

#[test]
fn schema_roundtrip_restores_state_and_rejects_bad_journal_or_payments() {
    assert_eq!(CurrencyDomain::SCHEMA_ID, "kod.currency");
    assert_eq!(CurrencyDomain::SCHEMA_VERSION, 1);
    let mut state = seed_fixture();
    ok(&mut state, reserve(1_000));
    ok(&mut state, peg());
    month(&mut state, &[(1, -200, 50)]);
    roundtrip(&state);
    let sim =
        Simulation::<CurrencyDomain>::new(123, SimDate::new(1950, 2, 1).unwrap(), state.clone());
    let save = SaveFile::write(&sim);
    let loaded = SaveFile::load::<CurrencyDomain>(&save).unwrap();
    assert_eq!(loaded.state_hash(), sim.state_hash());
    assert_eq!(
        loaded.query(&CurrencyQuery::Payments(1)),
        CurrencyAnswer::Payments(state.payments(1))
    );

    let mut bad_posting = *state.journal().last().unwrap();
    bad_posting.amount = 0;
    let bad_journal = replace_booking(&state, *state.journal().last().unwrap(), Some(bad_posting));
    assert!(CurrencyState::from_canonical_bytes(&bad_journal).is_err());

    let mut bad_payments = state.to_canonical_bytes();
    let row = state.payments(1).unwrap().to_canonical_bytes();
    let position = bad_payments
        .windows(row.len())
        .position(|window| window == row)
        .unwrap();
    bad_payments[position + row.len() - 1] ^= 1;
    assert!(CurrencyState::from_canonical_bytes(&bad_payments).is_err());
}

#[test]
fn kernel_closes_each_period_once_at_its_calendar_boundary() {
    let mut sim =
        Simulation::<CurrencyDomain>::new(123, SimDate::new(1950, 1, 31).unwrap(), seed_fixture());
    for (actor, sequence, execute_at, period) in [
        (ActorId::new(1), 1, Tick(0), (1950, 1)),
        (ActorId::SYSTEM, 1, Tick(0), (1950, 1)),
        (ActorId::SYSTEM, 2, Tick(1), (1950, 1)),
        (ActorId::SYSTEM, 3, Tick(1), (1950, 1)),
        (ActorId::SYSTEM, 4, Tick(1), (1950, 2)),
    ] {
        sim.submit(CommandEnvelope {
            actor,
            sequence,
            execute_at,
            command: C::AdvanceMonth {
                period,
                flows: BTreeMap::new(),
            },
        })
        .unwrap();
    }
    let early = sim.step();
    assert_eq!(
        early.commands[1].2,
        CommandOutcome::Rejected(CommandError::Unauthorized)
    );
    assert_eq!(
        early.events,
        [CurrencyEvent::MonthSkipped { period: (1950, 1) }]
    );
    assert_eq!(
        sim.query(&CurrencyQuery::Payments(1)),
        CurrencyAnswer::Payments(None)
    );
    let boundary = sim.step();
    assert_eq!(boundary.commands[0].2, CommandOutcome::Applied);
    assert!(matches!(
        boundary.commands[1].2,
        CommandOutcome::Rejected(CommandError::Conflict(_))
    ));
    assert!(
        boundary
            .events
            .contains(&CurrencyEvent::MonthSkipped { period: (1950, 2) })
    );
    assert_eq!(
        boundary
            .events
            .iter()
            .filter_map(|event| match event {
                CurrencyEvent::MonthClosed { period } => Some(*period),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [(1950, 1)]
    );
    let CurrencyAnswer::Payments(Some(row)) = sim.query(&CurrencyQuery::Payments(1)) else {
        panic!("one month closed");
    };
    assert_eq!(row.period, (1950, 1));
}

#[test]
fn commodity_money_is_available_before_fiat_and_can_settle_trade() {
    let mut state = CurrencyState::new(Mode::Realism, (-100, 1)).unwrap();
    let regime = R::Commodity { commodity: 7 };
    ok(&mut state, definition(ikr(), regime));
    ok(
        &mut state,
        C::Adopt {
            polity: 1,
            currency: ikr(),
        },
    );
    ok(
        &mut state,
        C::AdjustSupply {
            currency: ikr(),
            change: 100_000,
        },
    );
    month(&mut state, &[]);
    let before = price(&state, ikr());
    month(&mut state, &[(1, 8_000, 0)]);
    assert!(price(&state, ikr()) > before);
    assert_eq!(state.view(1).unwrap().regime, regime);
    assert_eq!(state.payments(1).unwrap().total(), 0);
}

#[test]
fn commodity_and_fiat_quotes_follow_the_same_monthly_formula() {
    let mut commodity = CurrencyState::new(Mode::Realism, (1936, 1)).unwrap();
    let mut fiat = commodity.clone();
    for (state, regime) in [
        (&mut commodity, R::Commodity { commodity: 1 }),
        (&mut fiat, R::Flexible),
    ] {
        ok(state, definition(ikr(), regime));
        ok(
            state,
            C::Adopt {
                polity: 1,
                currency: ikr(),
            },
        );
        ok(
            state,
            C::AdjustSupply {
                currency: ikr(),
                change: 100_000,
            },
        );
        month(state, &[]);
    }
    for flows in [[(1, 8_000, 0)], [(1, -6_000, 1_000)]] {
        let before = price(&fiat, ikr());
        month(&mut commodity, &flows);
        month(&mut fiat, &flows);
        assert_ne!(price(&fiat, ikr()), before);
        assert_eq!(commodity.quote(ikr()), fiat.quote(ikr()));
    }
}
