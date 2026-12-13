//! F-25 environment, climate and agriculture: rules and acceptance.

use kod_core::{Decode, Decoder, DetRng, Encode, Encoder, SaveFile, SimDate, Simulation};
use kod_environment::*;
use kod_market::{Consumer, DemandOrder, MarketCommand, SupplyOrder, SupplySource};

const HAUPT: RegionId = RegionId(1);
const NORD: RegionId = RegionId(2);
const SUED: RegionId = RegionId(3);

fn run(s: &mut EnvironmentState, c: EnvironmentCommand) -> Vec<EnvironmentEvent> {
    s.execute(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"))
}

fn refused(s: &EnvironmentState, c: EnvironmentCommand) -> String {
    s.validate(&c)
        .expect_err("command should be refused")
        .to_string()
}

fn advance(s: &mut EnvironmentState, years: u64) -> Vec<EnvironmentEvent> {
    let mut ev = Vec::new();
    for i in 0..years {
        ev.extend(run(s, EnvironmentCommand::AdvanceYear { seed: 1000 + i }));
    }
    ev
}

fn sandbox(s: &mut EnvironmentState) {
    run(
        s,
        EnvironmentCommand::SetMode {
            mode: Mode::Sandbox,
        },
    );
}

fn drought(s: &mut EnvironmentState, region: RegionId, loss: u16) -> Vec<EnvironmentEvent> {
    run(
        s,
        EnvironmentCommand::TriggerDisaster {
            region,
            kind: DisasterKind::Drought,
            loss,
            reason: "Test".into(),
        },
    )
}

#[test]
fn fixture_is_consistent_in_every_epoch() {
    for year in [-500, 476, 1000, 1700, 1850, 1936, 2020] {
        let s = seed_fixture_at(year);
        assert_eq!(s.year, year);
        assert_eq!(s.check(), Vec::<String>::new(), "{year}");
        assert_eq!(s.regions.len(), 4);
        assert_eq!(s.deposits.len(), 5);
        assert_eq!(s.history.len(), 1);
        assert!(s.indicators().harvest > 0, "{year}");
        assert!(s.regions.values().all(|r| r.months.len() == MONTHS));
    }
    let s = seed_fixture();
    let ind = s.indicators();
    assert_eq!(ind.cropland, 740_000);
    assert_eq!(
        ind.emissions, 8_370,
        "model emissions from fuels and logging"
    );
    assert!(ind.forecast_low < ind.forecast && ind.forecast < ind.forecast_high);
    // No potatoes, maize or sugar beet before their epoch; no fertiliser before 1913.
    let early = seed_fixture_at(1500);
    assert!(
        early
            .regions
            .values()
            .all(|r| r.crops.iter().all(|c| c.kind.since() <= 1500))
    );
    assert!(
        seed_fixture_at(1900)
            .regions
            .values()
            .all(|r| r.fertiliser == 0)
    );
    assert!(seed_fixture_at(1700).regions.values().all(|r| !r.rotation));
}

#[test]
fn weather_is_deterministic_from_the_seed() {
    let a = weather(&mut DetRng::from_seed(42), Climate::Continental, 0);
    let b = weather(&mut DetRng::from_seed(42), Climate::Continental, 0);
    let c = weather(&mut DetRng::from_seed(43), Climate::Continental, 0);
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.len(), MONTHS);
    // The fixture and every simulated year repeat exactly.
    assert_eq!(seed_fixture_at(1936), seed_fixture_at(1936));
    let mut x = seed_fixture();
    let mut y = seed_fixture();
    advance(&mut x, 20);
    advance(&mut y, 20);
    assert_eq!(x, y);
    let mut z = seed_fixture();
    run(&mut z, EnvironmentCommand::AdvanceYear { seed: 7 });
    let mut w = seed_fixture();
    run(&mut w, EnvironmentCommand::AdvanceYear { seed: 8 });
    assert_ne!(z.regions[&NORD].months, w.regions[&NORD].months);
    // Arid summers are hotter and drier than alpine ones.
    let arid = weather(&mut DetRng::from_seed(1), Climate::Arid, 0);
    let alpine = weather(&mut DetRng::from_seed(1), Climate::Alpine, 0);
    assert!(arid[6].0 > alpine[6].0 && arid[6].1 < alpine[6].1);
}

#[test]
fn harvest_shock_lowers_market_supply() {
    let mut normal = seed_fixture();
    sandbox(&mut normal);
    let mut shocked = normal.clone();
    for id in [HAUPT, NORD, SUED, RegionId(4)] {
        let ev = drought(&mut shocked, id, 600);
        assert!(
            ev.iter()
                .any(|e| matches!(e, EnvironmentEvent::DisasterStruck { .. }))
        );
    }
    // The forecast drops at once.
    assert!(shocked.indicators().forecast < normal.indicators().forecast * 6 / 10);
    run(&mut normal, EnvironmentCommand::AdvanceYear { seed: 5 });
    let ev = run(&mut shocked, EnvironmentCommand::AdvanceYear { seed: 5 });
    assert!(
        ev.iter()
            .any(|e| matches!(e, EnvironmentEvent::HarvestShock { .. }))
    );
    let a = normal.monthly_supply(Good::Grain);
    let b = shocked.monthly_supply(Good::Grain);
    assert!(b < a * 45 / 100, "{b} < 45 % of {a}");
    assert!(shocked.monthly_supply(Good::Potatoes) < normal.monthly_supply(Good::Potatoes));
    assert_eq!(
        shocked.answer(&EnvironmentQuery::MonthlySupply { good: Good::Grain }),
        EnvironmentAnswer::MonthlySupply(b)
    );
    // The losses apply once: the year after harvests recover.
    assert!(shocked.regions.values().all(|r| r.pending_loss == 0));
    run(&mut shocked, EnvironmentCommand::AdvanceYear { seed: 6 });
    assert!(shocked.monthly_supply(Good::Grain) > b * 2);

    // Integration with the market (F-16): the same demand meets the normal and
    // the shocked grain supply; the shock lowers the stock and raises the price.
    let price_with = |supply: u64| {
        let mut m = kod_market::seed_fixture();
        let grain = 1;
        m.execute(&MarketCommand::Supply(SupplyOrder {
            market: 2,
            commodity: grain,
            amount: supply,
            source: SupplySource::Production,
        }))
        .unwrap();
        m.execute(&MarketCommand::Demand(DemandOrder {
            market: 2,
            commodity: grain,
            amount: 30_000,
            consumer: Consumer::Households,
        }))
        .unwrap();
        m.execute(&MarketCommand::ClearPeriod).unwrap();
        let inv = m.inventories[&(2, grain)];
        (inv.stock, inv.price)
    };
    let (stock_a, price_a) = price_with(a);
    let (stock_b, price_b) = price_with(b);
    assert!(stock_b < stock_a, "{stock_b} < {stock_a}");
    assert!(price_b > price_a, "{price_b} > {price_a}");
}

#[test]
fn natural_droughts_and_disasters_follow_the_weather() {
    let mut s = seed_fixture();
    let ev = advance(&mut s, 60);
    let kinds: Vec<DisasterKind> = s.disasters.iter().map(|d| d.kind).collect();
    assert!(kinds.contains(&DisasterKind::Drought), "{kinds:?}");
    assert!(s.disasters.iter().all(|d| !d.manual));
    assert!(
        ev.iter()
            .any(|e| matches!(e, EnvironmentEvent::HarvestShock { .. }))
    );
    // A drought means a weak growing season in its region and year.
    for d in s
        .disasters
        .iter()
        .filter(|d| d.kind == DisasterKind::Drought)
    {
        assert!(d.loss > 1000 - DROUGHT_BELOW as u16);
    }
    // Every harvest stays at or below its potential.
    assert!(s.history.iter().all(|h| h.harvest <= h.potential));
    assert_eq!(s.check(), Vec::<String>::new());
}

#[test]
fn deposits_run_out() {
    let s = seed_fixture();
    // The old copper mine (30 kt, 15 kt a year) is exhausted after its second year.
    let copper = s
        .deposits
        .values()
        .find(|d| d.kind == ResourceKind::Copper)
        .unwrap()
        .id;
    assert_eq!(s.deposits[&copper].reserve, 15);
    assert_eq!(s.deposits[&copper].years_left(), Some(1));
    let mut s2 = s.clone();
    let ev = run(&mut s2, EnvironmentCommand::AdvanceYear { seed: 1 });
    assert!(ev.contains(&EnvironmentEvent::DepositExhausted { deposit: copper }));
    let d = &s2.deposits[&copper];
    assert_eq!((d.reserve, d.extraction, d.exhausted), (0, 0, Some(1937)));
    assert_eq!(s2.indicators().exhausted, 1);
    assert!(
        refused(
            &s2,
            EnvironmentCommand::SetExtraction {
                deposit: copper,
                extraction: 5
            }
        )
        .contains("exhausted")
    );
    // Extraction faster than the reserve shortens its life.
    let oil = s2
        .deposits
        .values()
        .find(|d| d.kind == ResourceKind::Oil)
        .unwrap()
        .id;
    let left = s2.deposits[&oil].years_left().unwrap();
    run(
        &mut s2,
        EnvironmentCommand::SetExtraction {
            deposit: oil,
            extraction: 2_000,
        },
    );
    assert!(s2.deposits[&oil].years_left().unwrap() < left);
    advance(&mut s2, 5);
    assert!(s2.deposits[&oil].exhausted.is_some());
    assert_eq!(s2.check(), Vec::<String>::new());
}

#[test]
fn epoch_rules_in_realism() {
    let s = seed_fixture_at(1800);
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetFertiliser {
                region: HAUPT,
                level: 100
            }
        )
        .contains("epoch")
    );
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetFilters {
                region: HAUPT,
                on: true
            }
        )
        .contains("epoch")
    );
    assert!(
        refused(
            &s,
            EnvironmentCommand::BuildReservoir {
                region: HAUPT,
                capacity: 1000
            }
        )
        .contains("epoch")
    );
    let oil = s
        .deposits
        .values()
        .find(|d| d.kind == ResourceKind::Oil)
        .unwrap()
        .id;
    assert_eq!(s.deposits[&oil].extraction, 0);
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetExtraction {
                deposit: oil,
                extraction: 10
            }
        )
        .contains("epoch")
    );
    let early = seed_fixture_at(1500);
    assert!(
        refused(
            &early,
            EnvironmentCommand::SetCrop {
                region: HAUPT,
                kind: CropKind::Potato,
                area: 100
            }
        )
        .contains("epoch")
    );
    assert!(
        refused(
            &early,
            EnvironmentCommand::SetRotation {
                region: HAUPT,
                on: true
            }
        )
        .contains("epoch")
    );
    assert!(
        refused(
            &early,
            EnvironmentCommand::TriggerDisaster {
                region: HAUPT,
                kind: DisasterKind::Storm,
                loss: 100,
                reason: "x".into()
            }
        )
        .contains("sandbox")
    );
    // In sandbox the same is allowed; the mode change is logged.
    let mut sb = s.clone();
    sandbox(&mut sb);
    run(
        &mut sb,
        EnvironmentCommand::SetFertiliser {
            region: HAUPT,
            level: 100,
        },
    );
    run(
        &mut sb,
        EnvironmentCommand::SetExtraction {
            deposit: oil,
            extraction: 10,
        },
    );
    assert!(sb.log.iter().any(|l| l.text.contains("Sandbox")));
    // Modern measures are allowed later.
    let modern = seed_fixture_at(1965);
    modern
        .validate(&EnvironmentCommand::SetFilters {
            region: HAUPT,
            on: true,
        })
        .unwrap();
    modern
        .validate(&EnvironmentCommand::BuildReservoir {
            region: HAUPT,
            capacity: 1000,
        })
        .unwrap();
}

#[test]
fn emissions_are_a_model_of_activity() {
    // Before coal, oil and gas are extracted only logging emits.
    let early = seed_fixture_at(1700);
    let logging: u64 = early.regions.values().map(|r| r.logging).sum();
    assert_eq!(
        early.indicators().emissions,
        logging * LOGGING_KT_PER_1000HA / 1000
    );
    // No activity, no emissions.
    let mut quiet = seed_fixture();
    for id in quiet.deposits.keys().copied().collect::<Vec<_>>() {
        if quiet.deposits[&id].extraction > 0 {
            run(
                &mut quiet,
                EnvironmentCommand::SetExtraction {
                    deposit: id,
                    extraction: 0,
                },
            );
        }
    }
    for id in quiet.regions.keys().copied().collect::<Vec<_>>() {
        if quiet.regions[&id].logging > 0 {
            run(
                &mut quiet,
                EnvironmentCommand::SetLogging {
                    region: id,
                    hectares: 0,
                },
            );
        }
    }
    advance(&mut quiet, 1);
    assert_eq!(quiet.indicators().emissions, 0);
    assert_eq!(quiet.indicators().air, 0);
    // Filters lower emissions and air pollution (from 1960).
    let mut s = seed_fixture_at(1965);
    let mut f = s.clone();
    run(
        &mut f,
        EnvironmentCommand::SetFilters {
            region: NORD,
            on: true,
        },
    );
    run(&mut s, EnvironmentCommand::AdvanceYear { seed: 3 });
    run(&mut f, EnvironmentCommand::AdvanceYear { seed: 3 });
    assert!(f.regions[&NORD].emissions < s.regions[&NORD].emissions);
    assert!(f.regions[&NORD].air < s.regions[&NORD].air);
    // Cumulative emissions warm the model climate.
    let mut long = seed_fixture();
    advance(&mut long, 40);
    assert!(long.warming > 0 && long.cumulative > 0);
    assert_eq!(long.warming as u64, long.cumulative / KT_PER_WARMING);
}

#[test]
fn forest_logging_protection_and_planting() {
    let mut s = seed_fixture();
    let forest = s.regions[&NORD].forest;
    // Logging never touches protected forest.
    run(
        &mut s,
        EnvironmentCommand::SetProtected {
            region: NORD,
            share: 990,
        },
    );
    assert!(s.regions[&NORD].logging <= s.regions[&NORD].unprotected());
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetLogging {
                region: NORD,
                hectares: forest
            }
        )
        .contains("unprotected")
    );
    run(
        &mut s,
        EnvironmentCommand::SetProtected {
            region: NORD,
            share: 0,
        },
    );
    let mut kept = s.clone();
    run(
        &mut s,
        EnvironmentCommand::SetLogging {
            region: NORD,
            hectares: forest / 3,
        },
    );
    let ev = advance(&mut s, 4);
    assert!(ev.contains(&EnvironmentEvent::ForestDepleted { region: NORD }));
    assert!(s.regions[&NORD].forest < forest / 10);
    // Little forest means erosion: the soil stays poorer than with the forest.
    advance(&mut s, 10);
    advance(&mut kept, 14);
    assert!(s.regions[&NORD].fertility + 50 < kept.regions[&NORD].fertility);
    // Planting regrows forest on free land.
    if s.regions[&NORD].logging > 0 {
        run(
            &mut s,
            EnvironmentCommand::SetLogging {
                region: NORD,
                hectares: 0,
            },
        );
    }
    run(
        &mut s,
        EnvironmentCommand::SetPlanting {
            region: NORD,
            hectares: 20_000,
        },
    );
    let before = s.regions[&NORD].forest;
    advance(&mut s, 5);
    assert!(s.regions[&NORD].forest >= before + 100_000);
    assert_eq!(s.check(), Vec::<String>::new());
}

#[test]
fn irrigation_and_reservoirs_against_drought() {
    let mut s = seed_fixture_at(1965);
    sandbox(&mut s);
    run(
        &mut s,
        EnvironmentCommand::AddRegion {
            name: "Küste".into(),
            climate: Climate::Mediterranean,
            area: 500_000,
            forest: 50_000,
            fertility: 700,
            capacity: 300_000,
        },
    );
    let k = RegionId(5);
    run(
        &mut s,
        EnvironmentCommand::SetCrop {
            region: k,
            kind: CropKind::Wheat,
            area: 100_000,
        },
    );
    let mut wet = s.clone();
    run(
        &mut wet,
        EnvironmentCommand::SetIrrigation {
            region: k,
            share: 800,
        },
    );
    run(
        &mut wet,
        EnvironmentCommand::BuildReservoir {
            region: k,
            capacity: 500_000,
        },
    );
    let (mut dry_h, mut wet_h) = (0, 0);
    for seed in 0..5 {
        run(&mut s, EnvironmentCommand::AdvanceYear { seed });
        run(&mut wet, EnvironmentCommand::AdvanceYear { seed });
        dry_h += s.regions[&k].harvest;
        wet_h += wet.regions[&k].harvest;
    }
    assert!(wet_h > dry_h * 11 / 10, "{wet_h} > {dry_h}");
    // Irrigation draws on the water reserve.
    assert!(wet.regions[&k].water_share() < 1000);
    // And narrows the forecast and the drought risk.
    assert!(wet.regions[&k].spread(1965) < s.regions[&k].spread(1965));
    let mut unirrigated = wet.clone();
    run(
        &mut unirrigated,
        EnvironmentCommand::SetIrrigation {
            region: k,
            share: 0,
        },
    );
    assert!(wet.regions[&k].drought_risk() < unirrigated.regions[&k].drought_risk());
}

#[test]
fn soil_fertility_and_water_pollution() {
    let mut s = seed_fixture_at(1950);
    sandbox(&mut s);
    let mut heavy = s.clone();
    run(
        &mut heavy,
        EnvironmentCommand::SetFertiliser {
            region: HAUPT,
            level: 1000,
        },
    );
    run(
        &mut s,
        EnvironmentCommand::SetRotation {
            region: HAUPT,
            on: false,
        },
    );
    // Fertiliser raises the yield now.
    assert!(heavy.regions[&HAUPT].potential_now() > s.regions[&HAUPT].potential_now());
    advance(&mut heavy, 20);
    advance(&mut s, 20);
    // Without rotation the soil wears out; heavy fertiliser pollutes the water.
    assert!(s.regions[&HAUPT].fertility < 720);
    assert!(heavy.regions[&HAUPT].water_pollution > 200);
    assert!(
        heavy.regions[&HAUPT].fertility < seed_fixture_at(1950).regions[&HAUPT].fertility + 100
    );
}

#[test]
fn forecast_uncertainty_depends_on_the_epoch() {
    let old = seed_fixture_at(1800);
    let new = seed_fixture_at(1900);
    assert!(old.spread() > new.spread());
    let a = old.indicators();
    assert!(a.forecast_high - a.forecast_low > 0);
    // The monthly forecast ends at the harvest.
    let s = seed_fixture();
    for r in s.regions.values() {
        assert_eq!(r.months.last().unwrap().forecast, r.months[8].forecast);
        assert_eq!(r.months[0].forecast, r.potential);
    }
}

#[test]
fn validation_and_save() {
    let mut s = seed_fixture();
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetCrop {
                region: HAUPT,
                kind: CropKind::Wheat,
                area: 10_000_000
            }
        )
        .contains("free land")
    );
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetCrop {
                region: RegionId(99),
                kind: CropKind::Wheat,
                area: 1
            }
        )
        .contains("region")
    );
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetIrrigation {
                region: HAUPT,
                share: 1001
            }
        )
        .contains("0..=1000")
    );
    assert!(
        refused(
            &s,
            EnvironmentCommand::SetMode {
                mode: Mode::Realism
            }
        )
        .contains("already")
    );
    assert!(refused(&s, EnvironmentCommand::SyncYear { year: 1900 }).contains("later"));
    assert!(
        refused(
            &s,
            EnvironmentCommand::AddRegion {
                name: "Hauptstadt".into(),
                climate: Climate::Oceanic,
                area: 10,
                forest: 0,
                fertility: 500,
                capacity: 10
            }
        )
        .contains("taken")
    );
    // Removing a crop frees its land.
    run(
        &mut s,
        EnvironmentCommand::SetCrop {
            region: HAUPT,
            kind: CropKind::SugarBeet,
            area: 0,
        },
    );
    assert!(
        s.regions[&HAUPT]
            .crops
            .iter()
            .all(|c| c.kind != CropKind::SugarBeet)
    );
    sandbox(&mut s);
    drought(&mut s, NORD, 300);
    advance(&mut s, 3);
    run(&mut s, EnvironmentCommand::SyncYear { year: 1950 });
    assert_eq!(s.year, 1950);
    let mut enc = Encoder::new();
    s.encode(&mut enc);
    let bytes = enc.finish();
    assert_eq!(
        EnvironmentState::decode(&mut Decoder::new(&bytes)).unwrap(),
        s
    );
    let sim = Simulation::<EnvironmentDomain>::new(0, SimDate::new_year(1936).unwrap(), s.clone());
    let file = SaveFile::write(&sim);
    assert_eq!(
        SaveFile::load::<EnvironmentDomain>(&file).unwrap().state(),
        &s
    );
    for cmd in [
        EnvironmentCommand::AdvanceYear { seed: 7 },
        EnvironmentCommand::TriggerDisaster {
            region: NORD,
            kind: DisasterKind::Pest,
            loss: 50,
            reason: "r".into(),
        },
        EnvironmentCommand::SetCrop {
            region: HAUPT,
            kind: CropKind::Maize,
            area: 5,
        },
    ] {
        let mut enc = Encoder::new();
        cmd.encode(&mut enc);
        let b = enc.finish();
        assert_eq!(
            EnvironmentCommand::decode(&mut Decoder::new(&b)).unwrap(),
            cmd
        );
    }
    assert_eq!(
        s.answer(&EnvironmentQuery::Check),
        EnvironmentAnswer::Check(Vec::new())
    );
}

#[test]
fn fixture_deposits_match_the_epoch() {
    let by_name = |s: &EnvironmentState, name: &str| {
        s.deposits
            .values()
            .find(|d| d.name == name)
            .expect("fixture deposit")
            .clone()
    };
    // In 1830 the copper mine is far from exhausted and the coal field
    // still holds what was mined until 1935.
    let early = seed_fixture_at(1830);
    let late = seed_fixture_at(1936);
    let copper = by_name(&early, "Kupfergrube Alt");
    assert!(copper.reserve > 1_000, "{}", copper.reserve);
    assert!(
        by_name(&early, "Kohlerevier Nord").reserve
            > by_name(&late, "Kohlerevier Nord").reserve + 200_000
    );
    // Oil is not mined before 1859, so its reserve is the same as in 1859.
    assert_eq!(
        by_name(&early, "Ölfeld Ost").reserve,
        by_name(&seed_fixture_at(1859), "Ölfeld Ost").reserve
    );
    // Extraction grows with industrialisation, and so do the emissions.
    assert!(
        by_name(&early, "Kohlerevier Nord").extraction
            < by_name(&late, "Kohlerevier Nord").extraction
    );
    assert!(early.indicators().emissions * 2 < late.indicators().emissions);
    // After 1935 the deposits have lost their extraction, never all of it.
    let later = seed_fixture_at(1960);
    assert!(
        by_name(&later, "Kohlerevier Nord").reserve < by_name(&late, "Kohlerevier Nord").reserve
    );
    assert!(
        later
            .deposits
            .values()
            .all(|d| d.reserve > 0 || d.exhausted.is_some())
    );
}
