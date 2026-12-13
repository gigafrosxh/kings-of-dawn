//! F-23 acceptance: benefits need funding, education acts with delay, and
//! health changes mortality without predicting the death of anyone.

use kod_core::{Decode, Decoder, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_welfare::*;

fn run(s: &mut WelfareState, c: WelfareCommand) -> Vec<WelfareEvent> {
    s.validate(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    s.apply(&c)
}

fn rejected(s: &WelfareState, c: WelfareCommand) -> u32 {
    s.validate(&c).expect_err("command must be rejected").code()
}

/// One region of 1 000 000 people, 150 000 children, 80 000 elderly; half
/// literate; no places, staff or beds.
fn small(year: Year) -> WelfareState {
    let mut s = WelfareState::new(year);
    run(
        &mut s,
        WelfareCommand::AddRegion {
            name: "Land".into(),
            people: 1_000_000,
            children: 150_000,
            elderly: 80_000,
            education: vec![500, 500, 0, 0],
            access: 800,
        },
    );
    s
}

const R: RegionId = RegionId(1);

fn advance(s: &mut WelfareState, years: u64) {
    for y in 0..years {
        run(s, WelfareCommand::AdvanceYear { seed: 1000 + y });
    }
}

#[test]
fn benefits_and_pensions_need_funding() {
    let mut s = small(1950);
    let enact = WelfareCommand::EnactBenefit {
        name: "Kindergeld".into(),
        kind: BenefitKind::Child,
        share: 1000,
        amount: 20,
    };
    // 150 000 children × 20 = 3 000 000 without allocation: refused.
    assert_eq!(rejected(&s, enact.clone()), 4);
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Benefits,
            amount: 2_999_999,
        },
    );
    assert_eq!(rejected(&s, enact.clone()), 4);
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Benefits,
            amount: 3_000_000,
        },
    );
    run(&mut s, enact);
    assert_eq!(s.need(Area::Benefits), 3_000_000);
    // The allocation may not fall below the commitments.
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::SetAllocation {
                area: Area::Benefits,
                amount: 2_000_000
            }
        ),
        4
    );
    // Raising the benefit needs funding too; cutting it frees the allocation.
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::ChangeBenefit {
                benefit: BenefitId(1),
                share: 1000,
                amount: 21
            }
        ),
        4
    );
    run(
        &mut s,
        WelfareCommand::ChangeBenefit {
            benefit: BenefitId(1),
            share: 500,
            amount: 20,
        },
    );
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Benefits,
            amount: 1_500_000,
        },
    );
    // Pension: 80 000 retirees × 50 = 4 000 000.
    let pension = WelfareCommand::SetPension {
        age: 65,
        amount: 50,
    };
    assert_eq!(rejected(&s, pension.clone()), 4);
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Pensions,
            amount: 4_000_000,
        },
    );
    run(&mut s, pension);
    assert_eq!(s.need(Area::Pensions), 4_000_000);
    // A lower retirement age means more retirees and needs more money.
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::SetPension {
                age: 63,
                amount: 50
            }
        ),
        4
    );
    assert_eq!(s.cover(Area::Pensions), 1000);
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn settlement_pays_from_the_treasury_and_scales_short_funding() {
    let mut s = small(1950);
    run(
        &mut s,
        WelfareCommand::ChangePlaces {
            region: R,
            kind: PlaceKind::School,
            delta: 150_000,
        },
    );
    run(
        &mut s,
        WelfareCommand::ChangeStaff {
            region: R,
            staff: Staff::Teacher,
            delta: 5_000,
        },
    );
    // Need 150 000 × 15 + 5 000 × 250 = 3 500 000; allocation covers half.
    assert_eq!(s.need(Area::Education), 3_500_000);
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Education,
            amount: 1_750_000,
        },
    );
    run(&mut s, WelfareCommand::SetRevenue { amount: 10_000_000 });
    let ev = run(&mut s, WelfareCommand::AdvanceYear { seed: 1 });
    assert!(ev.contains(&WelfareEvent::Underfunded {
        area: Area::Education,
        funded: 500
    }));
    assert_eq!(s.funding(Area::Education), 500);
    assert_eq!(s.treasury, 10_000_000 - 1_750_000);
    // Half the funding halves the enrolment of the next cohort.
    let r = &s.regions[&R];
    assert_eq!(WelfareState::enrolment(r, 1000), 1000);
    assert_eq!(WelfareState::enrolment(r, 500), 500);
    assert_eq!(r.cohorts.last().unwrap().levels, vec![500, 500, 0, 0]);
    // An empty treasury pays pro rata.
    run(&mut s, WelfareCommand::SetRevenue { amount: 0 });
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Education,
            amount: 3_500_000,
        },
    );
    run(&mut s, WelfareCommand::AdvanceYear { seed: 2 });
    assert_eq!(s.treasury, 8_250_000 - 3_500_000);
    run(&mut s, WelfareCommand::AdvanceYear { seed: 3 });
    // 4 750 000 left of a need of 3 500 000: full.
    assert_eq!(s.funding(Area::Education), 1000);
    run(&mut s, WelfareCommand::AdvanceYear { seed: 4 });
    // 1 250 000 left of 3 500 000.
    assert_eq!(s.treasury, 0);
    assert_eq!(s.funding(Area::Education), 357);
    let paid: Money = s.payments.iter().map(|p| p.paid).sum();
    assert_eq!(paid, 10_000_000);
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn education_acts_with_delay() {
    let mut s = small(1950);
    let before = s.regions[&R].literacy();
    assert_eq!(before, 500);
    run(
        &mut s,
        WelfareCommand::ChangePlaces {
            region: R,
            kind: PlaceKind::School,
            delta: 150_000,
        },
    );
    run(
        &mut s,
        WelfareCommand::ChangeStaff {
            region: R,
            staff: Staff::Teacher,
            delta: 5_000,
        },
    );
    run(
        &mut s,
        WelfareCommand::SetAllocation {
            area: Area::Education,
            amount: 3_500_000,
        },
    );
    run(&mut s, WelfareCommand::SetRevenue { amount: 3_500_000 });
    // For EDU_DELAY years only the cohorts already in school arrive.
    for _ in 0..EDU_DELAY {
        advance(&mut s, 1);
        assert_eq!(s.regions[&R].literacy(), before, "year {}", s.year);
    }
    // Then the first fully schooled cohort replaces 1/40 of the adults.
    advance(&mut s, 1);
    let first = s.regions[&R].literacy();
    assert!(first > before && first <= before + 13, "{first}");
    advance(&mut s, 30);
    let later = s.regions[&R].literacy();
    assert!(later > first + 200, "{later}");
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn vocational_and_university_places_form_levels() {
    let mut s = small(1950);
    for (kind, n) in [
        (PlaceKind::School, 150_000),
        (PlaceKind::Training, 5_000),
        (PlaceKind::University, 2_000),
    ] {
        run(
            &mut s,
            WelfareCommand::ChangePlaces {
                region: R,
                kind,
                delta: n,
            },
        );
    }
    run(
        &mut s,
        WelfareCommand::ChangeStaff {
            region: R,
            staff: Staff::Teacher,
            delta: 5_000,
        },
    );
    // Cohort 150 000 / 9 = 16 666; three training and five study years:
    // 10 % vocational, 2.4 % university.
    assert_eq!(
        WelfareState::cohort(&s.regions[&R], 1000),
        vec![0, 876, 100, 24]
    );
    // Without teachers no one is schooled.
    let mut no_teachers = s.regions[&R].clone();
    no_teachers.teachers = 0;
    assert_eq!(
        WelfareState::cohort(&no_teachers, 1000),
        vec![1000, 0, 0, 0]
    );
}

#[test]
fn health_lowers_mortality_as_an_aggregate() {
    let poor = small(1950);
    let mut good = small(1950);
    // Need: 5 000 beds and 1 000 doctors per million.
    run(
        &mut good,
        WelfareCommand::ChangeBeds {
            region: R,
            delta: 5_000,
        },
    );
    run(
        &mut good,
        WelfareCommand::ChangeStaff {
            region: R,
            staff: Staff::Doctor,
            delta: 1_000,
        },
    );
    assert_eq!(poor.regions[&R].coverage, 0);
    assert_eq!(good.regions[&R].coverage, 800);
    assert!(good.regions[&R].mortality < poor.regions[&R].mortality);
    assert!(good.regions[&R].life_expectancy > poor.regions[&R].life_expectancy);
    assert_eq!(mortality(0), 220);
    assert_eq!(mortality(1000), 100);
    // Deaths are a count per region and year within ±SWING % of the
    // expectation; there is no person whose death the model predicts.
    for seed in 0..20 {
        let mut s = good.clone();
        let need = s.need(Area::Health);
        run(
            &mut s,
            WelfareCommand::SetAllocation {
                area: Area::Health,
                amount: need,
            },
        );
        run(&mut s, WelfareCommand::SetRevenue { amount: need });
        run(&mut s, WelfareCommand::AdvanceYear { seed });
        let r = &s.regions[&R];
        let expected = r.people * u64::from(r.mortality) / 10_000;
        assert!(
            r.deaths >= expected * (100 - SWING) / 100
                && r.deaths <= expected * (100 + SWING) / 100,
            "{} vs {expected}",
            r.deaths
        );
    }
    // Same seed, same year: same aggregate (deterministic replay).
    let mut a = good.clone();
    let mut b = good.clone();
    advance(&mut a, 5);
    advance(&mut b, 5);
    assert_eq!(a, b);
    // Unfunded health care loses its effect.
    let mut unfunded = good.clone();
    advance(&mut unfunded, 1);
    assert_eq!(unfunded.funding(Area::Health), 0);
    assert_eq!(unfunded.regions[&R].coverage, 0);
}

#[test]
fn epidemics_spread_and_care_lowers_their_toll() {
    let mut s = small(1950);
    let start = WelfareCommand::StartEpidemic {
        region: R,
        name: "Grippe".into(),
        r0: 30,
        lethality: 50,
        infected: 1_000,
    };
    // Only in sandbox.
    assert_eq!(rejected(&s, start.clone()), 4);
    run(
        &mut s,
        WelfareCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    let mut cared = s.clone();
    run(
        &mut cared,
        WelfareCommand::ChangeBeds {
            region: R,
            delta: 5_000,
        },
    );
    run(
        &mut cared,
        WelfareCommand::ChangeStaff {
            region: R,
            staff: Staff::Doctor,
            delta: 1_000,
        },
    );
    for st in [&mut s, &mut cared] {
        let need = st.need(Area::Health);
        run(
            st,
            WelfareCommand::SetAllocation {
                area: Area::Health,
                amount: need,
            },
        );
        run(st, WelfareCommand::SetRevenue { amount: need });
        run(st, start.clone());
        assert_eq!(rejected(st, start.clone()), 4);
        advance(st, 40);
    }
    let e = &s.epidemics[&EpidemicId(1)];
    let c = &cared.epidemics[&EpidemicId(1)];
    assert!(e.deaths > 0 && e.recovered > 1_000, "{e:?}");
    assert!(c.deaths < e.deaths, "{} vs {}", c.deaths, e.deaths);
    assert!(e.ended.is_some() && c.ended.is_some(), "{e:?} {c:?}");
    assert_eq!(s.log.len(), 2);
    let epi: u64 = s.history.iter().map(|h| h.epidemic_deaths).sum();
    assert_eq!(epi, e.deaths);
    assert!(s.check().is_empty(), "{:?}", s.check());
}

#[test]
fn realism_follows_epochs_and_refuses_overrides() {
    let s = small(1840);
    assert_eq!(
        rejected(&s, WelfareCommand::SetPension { age: 65, amount: 1 }),
        4
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::ChangePlaces {
                region: R,
                kind: PlaceKind::Training,
                delta: 10
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::EnactBenefit {
                name: "X".into(),
                kind: BenefitKind::Unemployment,
                share: 10,
                amount: 1
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::Deposit {
                amount: 1,
                reason: "Test".into()
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::SetAccess {
                region: R,
                access: 900,
                reason: "Test".into()
            }
        ),
        4
    );
    let mut sb = s.clone();
    run(
        &mut sb,
        WelfareCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    run(
        &mut sb,
        WelfareCommand::ChangePlaces {
            region: R,
            kind: PlaceKind::Training,
            delta: 10,
        },
    );
    run(
        &mut sb,
        WelfareCommand::Deposit {
            amount: 500,
            reason: "Test".into(),
        },
    );
    run(
        &mut sb,
        WelfareCommand::SetAccess {
            region: R,
            access: 900,
            reason: "Straßenbau".into(),
        },
    );
    assert_eq!(sb.treasury, 500);
    assert_eq!(sb.log.len(), 3);
    assert!(sb.log[2].text.contains("Straßenbau"));
}

#[test]
fn validation_rejects_bad_input() {
    let s = small(1950);
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::AddRegion {
                name: "X".into(),
                people: 10,
                children: 6,
                elderly: 6,
                education: vec![1000, 0, 0, 0],
                access: 0
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::AddRegion {
                name: "X".into(),
                people: 10,
                children: 1,
                elderly: 1,
                education: vec![900, 0, 0, 0],
                access: 0
            }
        ),
        3
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::AddRegion {
                name: "Land".into(),
                people: 10,
                children: 1,
                elderly: 1,
                education: vec![1000, 0, 0, 0],
                access: 0
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::ChangeBeds {
                region: RegionId(9),
                delta: 1
            }
        ),
        2
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::ChangeBeds {
                region: R,
                delta: -1
            }
        ),
        4
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::ChangeBeds {
                region: R,
                delta: 0
            }
        ),
        3
    );
    assert_eq!(
        rejected(&s, WelfareCommand::SetPension { age: 50, amount: 0 }),
        3
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::RepealBenefit {
                benefit: BenefitId(1)
            }
        ),
        2
    );
    assert_eq!(
        rejected(
            &s,
            WelfareCommand::SetAllocation {
                area: Area::Health,
                amount: -1
            }
        ),
        3
    );
}

#[test]
fn fixture_is_consistent_and_plausible() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.year, 1936);
    assert_eq!(s.people(), 6_760_000);
    assert_eq!(s.regions.len(), 4);
    assert_eq!(s.benefits.len(), 2);
    assert_eq!(s.pension.amount, 40);
    let i = s.indicators();
    assert!((850..=950).contains(&i.literacy), "{i:?}");
    assert!((450..=750).contains(&i.coverage), "{i:?}");
    assert!((560..=650).contains(&i.life_expectancy), "{i:?}");
    assert_eq!(i.pension_funding, 1000);
    assert_eq!(i.benefit_funding, 1000);
    assert_eq!(i.beds, 18_400);
    assert!(Area::ALL.iter().all(|a| s.funding(*a) == 1000));
    assert_eq!(s.history.len(), 1);
    // The fixture keeps funded for decades without underfunding.
    let mut t = s.clone();
    for y in 0..30 {
        let ev = run(&mut t, WelfareCommand::AdvanceYear { seed: y });
        assert!(
            !ev.iter()
                .any(|e| matches!(e, WelfareEvent::Underfunded { .. })),
            "year {}",
            t.year
        );
    }
    assert!(t.check().is_empty(), "{:?}", t.check());
    // In an early epoch the fixture leaves out what the epoch does not have.
    let early = seed_fixture_at(476);
    assert!(early.check().is_empty(), "{:?}", early.check());
    assert_eq!(early.pension.amount, 0);
    assert_eq!(early.benefits.len(), 1);
    assert!(early.regions.values().all(|r| r.training_places == 0));
}

#[test]
fn encoding_and_save_round_trip() {
    let mut s = seed_fixture();
    run(
        &mut s,
        WelfareCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
    run(
        &mut s,
        WelfareCommand::StartEpidemic {
            region: R,
            name: "Grippe".into(),
            r0: 20,
            lethality: 10,
            infected: 500,
        },
    );
    advance(&mut s, 3);
    let mut enc = Encoder::new();
    s.encode(&mut enc);
    let bytes = enc.finish();
    let back = WelfareState::decode(&mut Decoder::new(&bytes)).unwrap();
    assert_eq!(back, s);
    let sim = Simulation::<WelfareDomain>::new(0, SimDate::new_year(1936).unwrap(), s.clone());
    let file = SaveFile::write(&sim);
    let loaded = SaveFile::load::<WelfareDomain>(&file).unwrap();
    assert_eq!(loaded.state(), &s);
    for cmd in [
        WelfareCommand::AdvanceYear { seed: 7 },
        WelfareCommand::EnactBenefit {
            name: "K".into(),
            kind: BenefitKind::Child,
            share: 10,
            amount: 2,
        },
        WelfareCommand::ChangePlaces {
            region: R,
            kind: PlaceKind::University,
            delta: -5,
        },
    ] {
        let mut enc = Encoder::new();
        cmd.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(WelfareCommand::decode(&mut Decoder::new(&b)).unwrap(), cmd);
    }
    assert_eq!(
        s.answer(&WelfareQuery::Check),
        WelfareAnswer::Check(Vec::new())
    );
}
