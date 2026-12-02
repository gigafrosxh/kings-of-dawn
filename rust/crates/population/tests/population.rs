use kod_core::{CommandError, Decode, Decoder, Encode, Encoder};
use kod_population::*;

use PopulationCommand as C;

const PYRAMID: [(u64, u64); AGE_BANDS] = [
    (1_500, 1_500),
    (1_000, 1_000),
    (1_000, 1_000),
    (1_000, 1_000),
    (1_000, 1_000),
    (1_000, 1_000),
    (500, 700),
];

fn ok(s: &mut PopulationState, c: C) -> Vec<PopulationEvent> {
    let ev = s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
    assert!(s.check().is_empty(), "{:?}", s.check());
    ev
}

fn err(s: &PopulationState, c: C) -> CommandError {
    s.validate(&c).expect_err("must be rejected")
}

fn region(s: &mut PopulationState, id: RegionId, polity: PolityRef, provenance: Provenance) {
    ok(
        s,
        C::AddRegion {
            region: id,
            polity,
            name: format!("Region {id}"),
        },
    );
    ok(
        s,
        C::Seed {
            region: id,
            cohorts: seed_cohorts(
                id,
                &PYRAMID,
                5_000,
                [4_000, 3_000, 3_000],
                Education::Primary,
                1,
                1,
            ),
            provenance,
            source: "Testdaten".into(),
        },
    );
}

fn rates(s: &mut PopulationState, id: RegionId) {
    ok(
        s,
        C::SetRates {
            region: id,
            rates: Rates {
                birth_rate: 20,
                mortality: vec![10, 2, 3, 4, 8, 16, 80],
                urbanisation: 20,
            },
        },
    );
}

fn migrate(from: RegionId, to: RegionId, amount: u64) -> C {
    C::Migrate {
        from,
        to,
        amount,
        culture: 5,
        religion: 6,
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
fn apportion_is_exact_and_deterministic() {
    assert_eq!(apportion(10, &[1, 1, 1]), vec![4, 3, 3]);
    assert_eq!(apportion(7, &[0, 5, 5]), vec![0, 4, 3]);
    assert_eq!(apportion(5, &[0, 0]), vec![0, 0]);
    let w = [17, 3, 999, 42, 0, 8];
    let a = apportion(1_000, &w);
    assert_eq!(a.iter().sum::<u64>(), 1_000);
    assert_eq!(a, apportion(1_000, &w));
    // Never more than a cohort holds when the total fits.
    let b = apportion(1_069, &w);
    assert!(b.iter().zip(w).all(|(x, w)| *x <= w));
}

#[test]
fn invalid_input_is_rejected() {
    let mut s = PopulationState::new();
    assert!(matches!(
        err(
            &s,
            C::AddRegion {
                region: ABROAD,
                polity: 1,
                name: "x".into()
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    region(&mut s, 1, 1, Provenance::Surveyed);
    assert!(matches!(
        err(
            &s,
            C::AddRegion {
                region: 1,
                polity: 1,
                name: "x".into()
            }
        ),
        CommandError::Conflict(_)
    ));
    let bad_key = CohortKey {
        region: 1,
        settlement: Settlement::Rural,
        age: 3,
        sex: Sex::Male,
        education: Education::None,
        occupation: Occupation::Child,
        culture: 0,
        religion: 0,
    };
    for cohorts in [
        vec![SeedCohort {
            key: bad_key,
            count: 5,
        }],
        vec![SeedCohort {
            key: CohortKey {
                region: 2,
                ..bad_key
            },
            count: 5,
        }],
        vec![SeedCohort {
            key: CohortKey { age: 9, ..bad_key },
            count: 5,
        }],
        vec![SeedCohort {
            key: CohortKey {
                occupation: Occupation::Industry,
                ..bad_key
            },
            count: 0,
        }],
    ] {
        assert!(matches!(
            err(
                &s,
                C::Seed {
                    region: 1,
                    cohorts,
                    provenance: Provenance::Estimated,
                    source: "x".into()
                }
            ),
            CommandError::InvalidArgument(_)
        ));
    }
    assert!(matches!(
        err(
            &s,
            C::SetRates {
                region: 1,
                rates: Rates {
                    birth_rate: 101,
                    mortality: vec![0; 7],
                    urbanisation: 0
                }
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::SetRates {
                region: 1,
                rates: Rates {
                    birth_rate: 10,
                    mortality: vec![0; 6],
                    urbanisation: 0
                }
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(
            &s,
            C::SetEconomy {
                region: 1,
                economy: Economy {
                    sectors: vec![5_000, 5_000, 1],
                    entry_education: Education::None,
                    wages: vec![0; 3],
                    subsistence: 0,
                    household_size: 40
                }
            }
        ),
        CommandError::InvalidArgument(_)
    ));
    // Migration is validated against sender and receiver.
    assert!(matches!(
        err(&s, migrate(1, 1, 5)),
        CommandError::InvalidArgument(_)
    ));
    assert!(matches!(
        err(&s, migrate(1, 9, 5)),
        CommandError::UnknownTarget(_)
    ));
    assert!(matches!(
        err(&s, migrate(9, 1, 5)),
        CommandError::UnknownTarget(_)
    ));
    assert!(matches!(
        err(&s, migrate(1, ABROAD, 1_000_000)),
        CommandError::Conflict(_)
    ));
    assert!(matches!(
        err(&s, migrate(1, ABROAD, 0)),
        CommandError::InvalidArgument(_)
    ));
}

#[test]
fn population_balance_holds_every_year() {
    let mut s = PopulationState::new();
    region(&mut s, 1, 1, Provenance::Surveyed);
    region(&mut s, 2, 1, Provenance::Surveyed);
    rates(&mut s, 1);
    rates(&mut s, 2);
    let start = s.region_population(1);
    assert_eq!(start, 14_200);
    for year in 0..20 {
        ok(&mut s, migrate(1, 2, 37));
        ok(&mut s, migrate(ABROAD, 1, 11));
        ok(&mut s, migrate(2, ABROAD, 5));
        ok(&mut s, C::AdvanceYear);
        let f = s.flows[&(1936 + year, 1)];
        assert_eq!(u128::from(f.end.unwrap()), f.expected_end(), "year {year}");
        assert!(f.births > 0 && f.deaths > 0);
    }
    assert_eq!(s.year, 1956);
    assert!(
        s.cohorts.values().all(|c| c.count > 0),
        "no empty or negative cohorts"
    );
}

#[test]
fn internal_migration_cancels_nationally() {
    let mut s = PopulationState::new();
    region(&mut s, 1, 1, Provenance::Surveyed);
    region(&mut s, 2, 1, Provenance::Surveyed);
    region(&mut s, 3, 2, Provenance::Surveyed);
    let before = s.polity_summary(1).population;
    ok(&mut s, migrate(1, 2, 500));
    assert_eq!(
        s.polity_summary(1).population,
        before,
        "internal move keeps the national total"
    );
    ok(&mut s, migrate(3, 1, 200));
    ok(&mut s, C::AdvanceYear);
    let last = s.polity_summary(1).last_year;
    assert_eq!(last.in_internal, last.out_internal);
    assert_eq!(
        (last.in_internal, last.in_external, last.out_external),
        (500, 200, 0)
    );
    let other = s.polity_summary(2).last_year;
    assert_eq!(
        (other.out_external, other.in_internal, other.out_internal),
        (200, 0, 0)
    );
    // A region that changes polity turns later moves into external ones.
    ok(
        &mut s,
        C::SetPolity {
            region: 2,
            polity: 2,
        },
    );
    ok(&mut s, migrate(1, 2, 100));
    assert!(!s.migrations.last().unwrap().internal);
}

#[test]
fn migrants_keep_their_profile_and_immigrants_get_one() {
    let mut s = PopulationState::new();
    region(&mut s, 1, 1, Provenance::Surveyed);
    region(&mut s, 2, 1, Provenance::Surveyed);
    let pop1 = s.region_population(1);
    ok(&mut s, migrate(1, 2, 1_420));
    // A tenth of every cohort moves (exact here: all cohorts divisible by ten).
    for (k, c) in s.cohorts_of(1) {
        // Both regions started equal: region 2 = start + moved, region 1 = start − moved.
        let moved = (s.cohorts[&CohortKey { region: 2, ..*k }].count - c.count) / 2;
        assert_eq!(moved * 9, c.count, "{k:?}");
    }
    assert_eq!(s.region_population(1), pop1 - 1_420);
    ok(&mut s, migrate(ABROAD, 1, 101));
    let arrived: u64 = s
        .cohorts_of(1)
        .filter(|(k, _)| k.culture == 5 && k.religion == 6)
        .map(|(_, c)| c.count)
        .sum();
    assert_eq!(arrived, 101);
}

#[test]
fn ageing_labour_and_urbanisation() {
    let mut s = PopulationState::new();
    region(&mut s, 1, 1, Provenance::Surveyed);
    ok(
        &mut s,
        C::SetRates {
            region: 1,
            rates: Rates {
                birth_rate: 0,
                mortality: vec![0; 7],
                urbanisation: 100,
            },
        },
    );
    ok(
        &mut s,
        C::SetEconomy {
            region: 1,
            economy: Economy {
                sectors: vec![0, 10_000, 0],
                entry_education: Education::Secondary,
                wages: vec![0, 1_000, 0],
                subsistence: 500,
                household_size: 40,
            },
        },
    );
    let before = s.region_summary(1);
    ok(&mut s, C::AdvanceYear);
    let after = s.region_summary(1);
    assert_eq!(after.population, before.population, "no births, no deaths");
    // 3000 children / 15 = 200 leave school, all into industry with secondary education.
    assert_eq!(after.pyramid[0].0 + after.pyramid[0].1, 2_800);
    assert_eq!(after.education[Education::Secondary as usize], 200);
    // 2000 aged 55–64 / 10 = 200 retire.
    assert_eq!(after.occupations[Occupation::Retired as usize], 1_400);
    assert_eq!(after.labour_force, before.labour_force);
    // 10 % of rural adults move to towns.
    assert!(after.urban > before.urban);
    let urbanised = s.flows[&(1936, 1)].urbanised;
    assert_eq!(after.urban - before.urban, urbanised);
    // Income: industry workers × 1000; living standard against 500 per person.
    let industry = after.occupations[Occupation::Industry as usize] as i64;
    assert_eq!(after.income, industry * 1_000);
    assert_eq!(
        after.living_standard as i64,
        industry * 1_000 * 100 / (after.population as i64 * 500)
    );
    assert_eq!(after.households, (after.population * 10).div_ceil(40));
}

#[test]
fn provenance_is_marked() {
    let mut s = PopulationState::new();
    region(&mut s, 1, 1, Provenance::Surveyed);
    assert!(!s.region_summary(1).estimated, "surveyed seed");
    rates(&mut s, 1);
    ok(&mut s, C::AdvanceYear);
    assert!(
        s.region_summary(1).estimated,
        "derived values are estimates"
    );
    assert_eq!(s.sources, vec!["Testdaten".to_string()]);
}

#[test]
fn seed_fixture_is_consistent_and_deterministic() {
    let s = seed_fixture();
    assert!(s.check().is_empty(), "{:?}", s.check());
    assert_eq!(s.year, 1937);
    let p1 = s.polity_summary(1);
    let l = p1.last_year;
    assert_eq!(l.in_internal, 12_000);
    assert_eq!(l.out_internal, 12_000);
    assert_eq!(l.in_external, 11_000);
    assert_eq!(u128::from(l.end.unwrap()), l.expected_end());
    assert!(p1.estimated);
    assert!(p1.living_standard > 100);
    roundtrip(&s);
    roundtrip(&migrate(ABROAD, 3, 9));
    roundtrip(&PopulationEvent::Migrated(1, 2, 3));
    let enc = |s: &PopulationState| {
        let mut e = Encoder::new();
        e.put(s);
        e.finish()
    };
    assert_eq!(enc(&seed_fixture()), enc(&seed_fixture()));
}

#[test]
fn start_year_is_set_before_regions_exist() {
    let mut s = PopulationState::new();
    ok(&mut s, C::SetStartYear(1871));
    assert_eq!(s.year, 1871);
    assert!(matches!(
        err(&s, C::SetStartYear(9_999)),
        CommandError::InvalidArgument(_)
    ));
    region(&mut s, 1, 1, Provenance::Estimated);
    assert!(matches!(
        err(&s, C::SetStartYear(1900)),
        CommandError::Conflict(_)
    ));
    assert!(s.flows.contains_key(&(1871, 1)));
    roundtrip(&C::SetStartYear(-200));
}
