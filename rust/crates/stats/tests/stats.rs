use kod_ai::{AiCommand, AiWorld};
use kod_budget::{AccountKind, Category};
use kod_core::{ActorId, CommandError, Decode, Decoder, Encode, SaveFile, SimDate, Simulation};
use kod_market::MarketState;
use kod_population::PopulationState;
use kod_stats::*;

fn advance(w: &mut AiWorld, months: u32) {
    for _ in 0..months {
        let period = w.period();
        w.execute(&AiCommand::AdvanceMonth { period }).unwrap();
    }
}

fn sample(s: &mut StatsState, src: &Sources<'_>, period: Period) -> Vec<StatsEvent> {
    let (polities, observations) = observe(src, period);
    s.execute(&StatsCommand::Sample {
        period,
        polities,
        observations,
    })
    .unwrap()
}

fn value_of(obs: &[Observation], polity: PolityRef, metric: Metric) -> Option<i64> {
    obs.iter()
        .find(|o| o.polity == polity && o.metric == metric)
        .unwrap_or_else(|| panic!("no observation of {metric:?} for {polity}"))
        .value
}

#[test]
fn every_dashboard_has_defined_metrics() {
    for d in Dashboard::ALL {
        assert!(!Metric::of(*d).is_empty(), "{d:?}");
    }
    for m in Metric::ALL {
        let def = m.definition();
        assert_eq!(def.metric, *m);
        assert_eq!(Metric::from_tag(m.tag()), Some(*m));
        // Only monetary amounts have real and per-capita views.
        assert_eq!(def.monetary, def.unit == Unit::Money, "{m:?}");
    }
    assert_eq!(Metric::Emissions.definition().source, Source::None);
    assert_eq!(Metric::ALL.len(), 24);
}

#[test]
fn world_metrics_come_from_the_domain_and_missing_ones_stay_unknown() {
    let mut w = kod_ai::seed_fixture();
    advance(&mut w, 13);
    let period = w.period();
    let (polities, obs) = observe(
        &Sources {
            world: Some(&w),
            ..Sources::default()
        },
        period,
    );
    assert_eq!(polities.len(), 20);
    // Every state reports every sent metric (known or unknown), no derived ones.
    let sent = Metric::ALL
        .iter()
        .filter(|m| !matches!(m.definition().source, Source::Derived | Source::None))
        .count();
    assert_eq!(obs.len(), 20 * sent);
    for p in polities {
        assert_eq!(
            value_of(&obs, p, Metric::Gdp),
            Some(w.economy(p).unwrap().output)
        );
        let fs = w.budget().summary(p, kod_ai::CURRENCY, period.0);
        assert_eq!(value_of(&obs, p, Metric::Revenue), Some(fs.revenue));
        assert_eq!(value_of(&obs, p, Metric::Balance), Some(fs.balance));
        assert_eq!(value_of(&obs, p, Metric::Debt), Some(fs.debt));
        let mil = w.budget().flow(
            p,
            kod_ai::CURRENCY,
            AccountKind::Expense(Category::Military),
            period.0,
        );
        assert_eq!(value_of(&obs, p, Metric::MilitarySpending), Some(mil));
        let partners = w
            .diplomacy()
            .relations()
            .iter()
            .filter(|((a, b), r)| r.trade_agreement && (*a == p || *b == p))
            .count() as i64;
        assert_eq!(value_of(&obs, p, Metric::TradePartners), Some(partners));
        // No population or market in the world: unknown, not zero.
        for m in [
            Metric::Population,
            Metric::PriceIndex,
            Metric::Exports,
            Metric::DeathRate,
        ] {
            assert_eq!(value_of(&obs, p, m), None, "{m:?}");
        }
    }
}

#[test]
fn population_and_market_sums_add_up() {
    let pop: PopulationState = kod_population::seed_fixture();
    let market: MarketState = kod_market::seed_fixture();
    let period = (1937, 1);
    let src = Sources {
        population: Some(&pop),
        market: Some(&market),
        ..Sources::default()
    };
    let (polities, obs) = observe(&src, period);
    assert_eq!(polities, vec![1, 2]);
    for p in [1u32, 2] {
        let regions: u64 = pop
            .regions
            .values()
            .filter(|r| r.polity == p)
            .map(|r| pop.region_population(r.id))
            .sum();
        assert_eq!(value_of(&obs, p, Metric::Population), Some(regions as i64));
        let s = pop.polity_summary(p);
        assert_eq!(
            value_of(&obs, p, Metric::LabourForce),
            Some(s.labour_force as i64)
        );
        let urban = value_of(&obs, p, Metric::Urban).unwrap();
        assert!((0..=BP).contains(&urban));
        // Without a world the GDP is the household income (income approach).
        assert_eq!(value_of(&obs, p, Metric::Gdp), Some(s.income));
    }
    // Production of polity 1 = sum over its markets of produced × price in the closed month.
    let mut produced = 0i128;
    let mut imported = 0i128;
    for ((_, (mk, _)), b) in &market.balances {
        if market.markets[mk].polity == 1 && b.closing.is_some() {
            produced += i128::from(b.produced) * i128::from(b.price);
            imported += i128::from(b.imported) * i128::from(b.price);
        }
    }
    assert_eq!(
        value_of(&obs, 1, Metric::ProductionValue),
        Some(produced as i64)
    );
    assert_eq!(value_of(&obs, 1, Metric::Imports), Some(imported as i64));
    assert!(produced > 0);
    let index = market.latest_index(0, 1).unwrap().index;
    assert_eq!(value_of(&obs, 1, Metric::PriceIndex), Some(index));
}

#[test]
fn derived_metrics_views_and_rankings() {
    let mut s = StatsState::new();
    let obs = |p, m, v| Observation {
        polity: p,
        metric: m,
        value: v,
    };
    let send = |s: &mut StatsState, period, list: Vec<Observation>| {
        s.execute(&StatsCommand::Sample {
            period,
            polities: vec![1, 2, 3],
            observations: list,
        })
    };
    send(
        &mut s,
        (1936, 1),
        vec![
            obs(1, Metric::Gdp, Some(1_000_000)),
            obs(1, Metric::PriceIndex, Some(10_000)),
            obs(1, Metric::Population, Some(1_000)),
            obs(2, Metric::Gdp, Some(3_000_000)),
            obs(3, Metric::Gdp, None),
        ],
    )
    .unwrap();
    // No month a year earlier: growth and inflation unknown.
    assert_eq!(s.raw(1, Metric::GdpGrowth, (1936, 1)), None);
    assert_eq!(s.raw(1, Metric::Inflation, (1936, 1)), None);
    for m in 2..=12u8 {
        send(&mut s, (1936, m), vec![]).unwrap();
    }
    send(
        &mut s,
        (1937, 1),
        vec![
            obs(1, Metric::Gdp, Some(1_050_000)),
            obs(1, Metric::PriceIndex, Some(10_300)),
            obs(1, Metric::Population, Some(1_000)),
            obs(1, Metric::Debt, Some(525_000)),
            obs(1, Metric::MilitarySpending, Some(31_500)),
            obs(2, Metric::Gdp, Some(2_000_000)),
        ],
    )
    .unwrap();
    let p = (1937, 1);
    assert_eq!(s.raw(1, Metric::GdpGrowth, p), Some(500));
    assert_eq!(s.raw(1, Metric::Inflation, p), Some(300));
    assert_eq!(s.raw(1, Metric::DebtRatio, p), Some(5_000));
    assert_eq!(s.raw(1, Metric::MilitaryShare, p), Some(300));
    assert_eq!(s.raw(2, Metric::GdpGrowth, p), Some(-3_333));
    assert_eq!(s.raw(2, Metric::DebtRatio, p), None);
    // Views: real divides by the index, per capita by the population.
    assert_eq!(s.value(1, Metric::Gdp, View::Nominal, p), Some(1_050_000));
    assert_eq!(s.value(1, Metric::Gdp, View::Real, p), Some(1_019_417));
    assert_eq!(s.value(1, Metric::Gdp, View::PerCapita, p), Some(1_050));
    assert_eq!(s.value(1, Metric::Gdp, View::RealPerCapita, p), Some(1_019));
    assert_eq!(s.value(2, Metric::Gdp, View::Real, p), None);
    assert_eq!(s.value(1, Metric::Inflation, View::Real, p), Some(300));
    // Months without data are unknown, not zero.
    assert_eq!(s.value(1, Metric::Gdp, View::Nominal, (1936, 6)), None);
    // Ranking: known values descending, unknown last.
    assert_eq!(
        s.ranking(Metric::Gdp, View::Nominal, p),
        vec![(2, Some(2_000_000)), (1, Some(1_050_000)), (3, None)]
    );
    // Series over the range: one entry per sampled month.
    let series = s.series_of(1, Metric::Gdp, View::Nominal, (1936, 1), (1937, 1));
    assert_eq!(series.len(), 13);
    assert_eq!(series[0], ((1936, 1), Some(1_000_000)));
    assert_eq!(series[5], ((1936, 6), None));
    // Comparison.
    assert!(s.execute(&StatsCommand::SetComparison(vec![2, 3])).is_ok());
    assert!(matches!(
        s.execute(&StatsCommand::SetComparison(vec![2, 2])),
        Err(CommandError::InvalidArgument(_))
    ));
    assert!(matches!(
        s.execute(&StatsCommand::SetComparison(vec![9])),
        Err(CommandError::UnknownTarget(_))
    ));
    assert!(
        s.execute(&StatsCommand::SetComparison(vec![1, 2, 3, 1, 2, 3]))
            .is_err()
    );
    s.check().unwrap();
}

#[test]
fn samples_are_validated() {
    let mut s = StatsState::new();
    let one = |m, v| StatsCommand::Sample {
        period: (1936, 2),
        polities: vec![1],
        observations: vec![Observation {
            polity: 1,
            metric: m,
            value: v,
        }],
    };
    assert!(s.validate(&one(Metric::GdpGrowth, Some(1))).is_err());
    assert!(s.validate(&one(Metric::Emissions, None)).is_err());
    assert!(s.validate(&one(Metric::Gdp, Some(-1))).is_err());
    assert!(s.validate(&one(Metric::Balance, Some(-1))).is_ok());
    assert!(s.validate(&one(Metric::Urban, Some(BP + 1))).is_err());
    assert!(s.validate(&one(Metric::PriceIndex, Some(0))).is_err());
    let outside = StatsCommand::Sample {
        period: (1936, 2),
        polities: vec![1],
        observations: vec![Observation {
            polity: 2,
            metric: Metric::Gdp,
            value: Some(1),
        }],
    };
    assert!(s.validate(&outside).is_err());
    assert!(
        s.validate(&StatsCommand::Sample {
            period: (1936, 13),
            polities: vec![],
            observations: vec![]
        })
        .is_err()
    );
    s.execute(&one(Metric::Gdp, Some(5))).unwrap();
    // The same or an earlier month again is a conflict.
    assert!(matches!(
        s.validate(&one(Metric::Gdp, Some(5))),
        Err(CommandError::Conflict(_))
    ));
    // Sampling and clearing are system commands.
    let mut sim =
        Simulation::<StatsDomain>::new(0, SimDate::new_year(1936).unwrap(), StatsState::new());
    let cmd = one(Metric::Gdp, Some(5));
    assert_eq!(
        <StatsDomain as kod_core::Domain>::validate(sim.state(), ActorId::new(1), &cmd),
        Err(CommandError::Unauthorized)
    );
    assert!(
        <StatsDomain as kod_core::Domain>::validate(sim.state(), ActorId::SYSTEM, &cmd).is_ok()
    );
    let _ = &mut sim;
}

#[test]
fn export_rows_equal_the_series() {
    let mut w = kod_ai::seed_fixture();
    let pop = kod_population::seed_fixture();
    let market = kod_market::seed_fixture();
    let mut s = StatsState::new();
    for _ in 0..14 {
        let period = w.period();
        let src = Sources {
            world: Some(&w),
            population: Some(&pop),
            market: Some(&market),
        };
        sample(&mut s, &src, period);
        advance(&mut w, 1);
    }
    s.check().unwrap();
    for view in View::ALL {
        let job = ExportJob {
            polities: vec![1, 2, 5],
            metrics: Metric::ALL.to_vec(),
            view: *view,
            from: (1936, 1),
            to: (1937, 2),
        };
        let rows = parse_csv(&s.export(&job)).unwrap();
        assert_eq!(rows.len(), 14 * 3 * Metric::ALL.len());
        let mut i = 0;
        for p in s.periods_in(job.from, job.to).collect::<Vec<_>>() {
            for pol in &job.polities {
                for m in &job.metrics {
                    let series = s.series_of(*pol, *m, *view, p, p);
                    assert_eq!(rows[i], (p, *pol, *m, *view, series[0].1));
                    i += 1;
                }
            }
        }
    }
    // Polity 1 has world, population and market data: real GDP per capita is known.
    assert!(
        s.value(1, Metric::Gdp, View::RealPerCapita, (1937, 2))
            .is_some()
    );
    // Growth needs twelve months of history.
    assert!(s.raw(1, Metric::GdpGrowth, (1937, 1)).is_some());
    assert!(s.raw(1, Metric::GdpGrowth, (1936, 12)).is_none());
}

#[test]
fn old_months_drop_and_the_state_saves_and_loads() {
    let mut s = StatsState::new();
    let mut period = (1900, 1);
    for i in 0..(MAX_PERIODS as i64 + 5) {
        let ev = s
            .execute(&StatsCommand::Sample {
                period,
                polities: vec![7],
                observations: vec![Observation {
                    polity: 7,
                    metric: Metric::Gdp,
                    value: Some(100 + i),
                }],
            })
            .unwrap();
        // GDP, and from the 13th month also its growth.
        assert_eq!(
            ev[0],
            StatsEvent::Sampled(period, if i < 12 { 1 } else { 2 })
        );
        period = if period.1 == 12 {
            (period.0 + 1, 1)
        } else {
            (period.0, period.1 + 1)
        };
    }
    assert_eq!(s.periods.len(), MAX_PERIODS);
    assert_eq!(s.periods[0], (1900, 6));
    assert_eq!(s.series[&(7, Metric::Gdp)].len(), MAX_PERIODS);
    s.execute(&StatsCommand::SetComparison(vec![7])).unwrap();
    let sim = Simulation::<StatsDomain>::new(0, SimDate::new_year(1936).unwrap(), s.clone());
    let back = SaveFile::load::<StatsDomain>(&SaveFile::write(&sim)).unwrap();
    assert_eq!(back.state(), &s);
    // Damaged data is rejected on load.
    let mut bad = s.clone();
    bad.compare = vec![8];
    assert!(StatsState::decode(&mut Decoder::new(&bad.to_canonical_bytes())).is_err());
    let mut bad = s.clone();
    bad.periods.swap(0, 1);
    assert!(StatsState::decode(&mut Decoder::new(&bad.to_canonical_bytes())).is_err());
    // Commands and events round-trip.
    for c in [
        StatsCommand::Clear,
        StatsCommand::SetComparison(vec![1, 2]),
        StatsCommand::Sample {
            period: (-50, 3),
            polities: vec![4],
            observations: vec![Observation {
                polity: 4,
                metric: Metric::Balance,
                value: None,
            }],
        },
    ] {
        assert_eq!(
            StatsCommand::decode(&mut Decoder::new(&c.to_canonical_bytes())).unwrap(),
            c
        );
    }
    assert_eq!(
        s.execute(&StatsCommand::Clear).unwrap(),
        vec![StatsEvent::Cleared]
    );
    assert_eq!(s, StatsState::new());
}

#[test]
fn months_and_ratios() {
    assert_eq!(months_before((1937, 1), 12), (1936, 1));
    assert_eq!(months_before((1, 1), 1), (0, 12));
    assert_eq!(months_before((1936, 5), 0), (1936, 5));
    assert_eq!(ratio(1, 1, 2), Some(1));
    assert_eq!(ratio(-1, 1, 2), Some(-1));
    assert_eq!(ratio(1, 1, 3), Some(0));
    assert_eq!(ratio(5, 1, 0), None);
    assert_eq!(ratio(i64::MAX, 10, 1), None);
}

#[test]
fn the_seed_fixture_is_valid_and_reproducible() {
    let s = seed_fixture();
    s.check().unwrap();
    assert_eq!(s.periods.len(), 14);
    assert_eq!(s.periods[0], (1936, 1));
    assert_eq!(s.periods[13], (1937, 2));
    assert_eq!(s.polities.len(), 20);
    assert_eq!(seed_fixture(), s);
    // State 1 has world, population and market data; state 3 only the world.
    assert!(s.raw(1, Metric::Population, (1937, 2)).is_some());
    assert!(s.raw(3, Metric::Population, (1937, 2)).is_none());
    assert!(s.raw(3, Metric::Gdp, (1937, 2)).is_some());
}
