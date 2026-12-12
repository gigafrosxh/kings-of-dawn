//! F-38 statistics, rankings and analysis (#48).
//!
//! Every value comes from domain data: [`observe`] reads the game world (F-35:
//! output, public finances and trade agreements per state), the population
//! (F-19) and the markets (F-16) and returns [`Observation`]s; the host sends
//! them with [`StatsCommand::Sample`] once per month. The statistics never
//! invent a value: what a source does not hold stays **unknown** (`None`),
//! never zero, and every derived figure (growth, inflation, ratios, per
//! capita, real values) is unknown as soon as one input is unknown.
//!
//! - **Metrics** ([`Metric`], [`MetricDefinition`]): eight dashboards
//!   (population, production, budget, trade, health, education, military,
//!   environment) with unit and source.
//! - **Series**: one value per sampled month, state and metric; at most
//!   [`MAX_PERIODS`] months are kept, the oldest go first.
//! - **Views** ([`View`]): nominal, real (deflated by the state's consumer
//!   price index, base [`INDEX_BASE`]), per capita and real per capita, for
//!   monetary metrics; other metrics show the same value in every view.
//! - **Comparison**: up to [`MAX_COMPARE`] states next to the focus state.
//! - **Export** ([`ExportJob`]): CSV whose rows are exactly the series the
//!   queries return ([`parse_csv`] reads them back).
//!
//! Stable tags (C ABI and saves): dashboards 0..=7, units 0..=5, metrics
//! 0..=23, views 0..=3 (see the enums).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use kod_ai::AiWorld;
use kod_budget::{AccountKind, Category};
use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};
use kod_market::{Consumer, INDEX_BASE as MARKET_INDEX_BASE, MarketState};
use kod_population::{Education, PopulationState};

/// Polity identifier.
pub type PolityRef = u32;
/// Year and month (1..=12).
pub type Period = (i32, u8);

/// Most months kept per series (20 years).
pub const MAX_PERIODS: usize = 240;
/// Most comparison states.
pub const MAX_COMPARE: usize = 5;
/// Most states in one sample.
pub const MAX_POLITIES: usize = 512;
/// Price index base (same as the markets').
pub const INDEX_BASE: i64 = MARKET_INDEX_BASE;
/// Basis points of one whole.
pub const BP: i64 = 10_000;

fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.to_owned())
}

fn conflict(what: &str) -> CommandError {
    CommandError::Conflict(what.to_owned())
}

macro_rules! tagged {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $t:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($(#[$vm])* $v),+ }
        impl $name {
            /// Every value in tag order.
            pub const ALL: &'static [Self] = &[$(Self::$v),+];
            /// Stable tag.
            pub fn tag(self) -> u8 { match self { $(Self::$v => $t),+ } }
            /// Value of a stable tag.
            pub fn from_tag(tag: u8) -> Option<Self> { match tag { $($t => Some(Self::$v),)+ _ => None } }
        }
        impl Encode for $name { fn encode(&self, enc: &mut Encoder) { enc.put(&self.tag()); } }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Self::from_tag(dec.get()?).ok_or(DecodeError::Invalid(stringify!($name)))
            }
        }
    };
}

tagged!(
    /// Dashboard a metric belongs to.
    Dashboard { /// Inhabitants and labour.
    Population = 0, /// Output.
    Production = 1, /// Public finances.
    Budget = 2, /// Trade and prices.
    Trade = 3, /// Health.
    Health = 4, /// Education.
    Education = 5, /// Armed forces.
    Military = 6, /// Environment.
    Environment = 7 }
);
tagged!(
    /// Unit of a metric's values.
    Unit { /// Persons.
    Persons = 0, /// Whole currency units.
    Money = 1, /// Basis points (1 % = 100).
    BasisPoints = 2, /// Per mille per year.
    PerMille = 3, /// Count.
    Count = 4, /// Index, [`INDEX_BASE`] = base.
    Index = 5 }
);
tagged!(
    /// Value transformation of a query.
    View { /// As observed.
    Nominal = 0, /// Deflated by the consumer price index.
    Real = 1, /// Divided by the population.
    PerCapita = 2, /// Deflated and divided by the population.
    RealPerCapita = 3 }
);
tagged!(
    /// Source of a metric.
    Source { /// Game world (F-35/F-39).
    World = 0, /// Population (F-19).
    Population = 1, /// Markets (F-16).
    Market = 2, /// Computed from other metrics.
    Derived = 3, /// No domain holds it yet (always unknown).
    None = 4 }
);
tagged!(
    /// Metric.
    Metric { /// Inhabitants.
    Population = 0, /// Urban share.
    Urban = 1, /// Labour force.
    LabourForce = 2, /// Gross domestic product (yearly output).
    Gdp = 3, /// GDP change against twelve months earlier.
    GdpGrowth = 4, /// Market production of the last closed month at market prices.
    ProductionValue = 5, /// Tax revenue of the current year.
    Revenue = 6, /// Spending of the current year (without interest).
    Spending = 7, /// Revenue minus spending and interest, current year.
    Balance = 8, /// Outstanding bond principal.
    Debt = 9, /// Debt in relation to GDP.
    DebtRatio = 10, /// States with a trade agreement.
    TradePartners = 11, /// Exports of the last closed month at market prices.
    Exports = 12, /// Imports of the last closed month at market prices.
    Imports = 13, /// Consumer price index.
    PriceIndex = 14, /// Price index change against twelve months earlier.
    Inflation = 15, /// Health spending, current year.
    HealthSpending = 16, /// Deaths per mille of the previous year.
    DeathRate = 17, /// Births per mille of the previous year.
    BirthRate = 18, /// Education spending, current year.
    EducationSpending = 19, /// Share with schooling.
    Schooled = 20, /// Military spending, current year.
    MilitarySpending = 21, /// Military spending in relation to GDP.
    MilitaryShare = 22, /// Environmental burden (no domain yet).
    Emissions = 23 }
);

/// Definition of a metric.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricDefinition {
    /// Metric.
    pub metric: Metric,
    /// Dashboard.
    pub dashboard: Dashboard,
    /// Unit.
    pub unit: Unit,
    /// Where the values come from.
    pub source: Source,
    /// Whether real and per-capita views apply (monetary amounts).
    pub monetary: bool,
}

impl Metric {
    /// Definition.
    pub fn definition(self) -> MetricDefinition {
        use Dashboard as D;
        use Source as S;
        use Unit as U;
        let (dashboard, unit, source, monetary) = match self {
            Self::Population => (D::Population, U::Persons, S::Population, false),
            Self::Urban => (D::Population, U::BasisPoints, S::Population, false),
            Self::LabourForce => (D::Population, U::Persons, S::Population, false),
            Self::Gdp => (D::Production, U::Money, S::World, true),
            Self::GdpGrowth => (D::Production, U::BasisPoints, S::Derived, false),
            Self::ProductionValue => (D::Production, U::Money, S::Market, true),
            Self::Revenue => (D::Budget, U::Money, S::World, true),
            Self::Spending => (D::Budget, U::Money, S::World, true),
            Self::Balance => (D::Budget, U::Money, S::World, true),
            Self::Debt => (D::Budget, U::Money, S::World, true),
            Self::DebtRatio => (D::Budget, U::BasisPoints, S::Derived, false),
            Self::TradePartners => (D::Trade, U::Count, S::World, false),
            Self::Exports => (D::Trade, U::Money, S::Market, true),
            Self::Imports => (D::Trade, U::Money, S::Market, true),
            Self::PriceIndex => (D::Trade, U::Index, S::Market, false),
            Self::Inflation => (D::Trade, U::BasisPoints, S::Derived, false),
            Self::HealthSpending => (D::Health, U::Money, S::World, true),
            Self::DeathRate => (D::Health, U::PerMille, S::Population, false),
            Self::BirthRate => (D::Health, U::PerMille, S::Population, false),
            Self::EducationSpending => (D::Education, U::Money, S::World, true),
            Self::Schooled => (D::Education, U::BasisPoints, S::Population, false),
            Self::MilitarySpending => (D::Military, U::Money, S::World, true),
            Self::MilitaryShare => (D::Military, U::BasisPoints, S::Derived, false),
            Self::Emissions => (D::Environment, U::Count, S::None, false),
        };
        MetricDefinition {
            metric: self,
            dashboard,
            unit,
            source,
            monetary,
        }
    }

    /// Metrics of a dashboard in tag order.
    pub fn of(dashboard: Dashboard) -> Vec<Metric> {
        Self::ALL
            .iter()
            .copied()
            .filter(|m| m.definition().dashboard == dashboard)
            .collect()
    }
}

/// One observed value; `None` = unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observation {
    /// State.
    pub polity: PolityRef,
    /// Metric.
    pub metric: Metric,
    /// Value in the metric's unit.
    pub value: Option<i64>,
}

/// CSV export of series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportJob {
    /// States (at least one).
    pub polities: Vec<PolityRef>,
    /// Metrics (at least one).
    pub metrics: Vec<Metric>,
    /// View.
    pub view: View,
    /// First month.
    pub from: Period,
    /// Last month.
    pub to: Period,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatsState {
    /// Sampled months, ascending (at most [`MAX_PERIODS`]).
    pub periods: Vec<Period>,
    /// States seen in any sample.
    pub polities: BTreeSet<PolityRef>,
    /// Known values per state and metric (unknown months are absent).
    pub series: BTreeMap<(PolityRef, Metric), BTreeMap<Period, i64>>,
    /// Comparison states (at most [`MAX_COMPARE`]).
    pub compare: Vec<PolityRef>,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatsCommand {
    /// Records the observations of a month (system only); derived metrics
    /// are computed here and may not be sent.
    Sample {
        /// Month, after the last sampled one.
        period: Period,
        /// States of the world in this month.
        polities: Vec<PolityRef>,
        /// Observations of these states.
        observations: Vec<Observation>,
    },
    /// Sets the comparison states.
    SetComparison(Vec<PolityRef>),
    /// Forgets all series (new game).
    Clear,
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatsEvent {
    /// A month was recorded with this many known values.
    Sampled(Period, u32),
    /// The oldest month was dropped.
    Dropped(Period),
    /// The comparison changed.
    ComparisonChanged,
    /// All series were cleared.
    Cleared,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatsQuery {
    /// Values of the sampled months in a range.
    Series {
        /// State.
        polity: PolityRef,
        /// Metric.
        metric: Metric,
        /// View.
        view: View,
        /// First month.
        from: Period,
        /// Last month.
        to: Period,
    },
    /// States ranked by a metric in a month (unknown last).
    Ranking {
        /// Metric.
        metric: Metric,
        /// View.
        view: View,
        /// Month.
        period: Period,
    },
    /// CSV export.
    Export(ExportJob),
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatsAnswer {
    /// Month and value.
    Series(Vec<(Period, Option<i64>)>),
    /// State and value, best first.
    Ranking(Vec<(PolityRef, Option<i64>)>),
    /// CSV text.
    Csv(String),
}

fn valid_period(p: Period) -> bool {
    (1..=12).contains(&p.1) && (-100_000..=100_000).contains(&p.0)
}

/// Month `n` months before `p`.
pub fn months_before(p: Period, n: u32) -> Period {
    let total = i64::from(p.0) * 12 + i64::from(p.1) - 1 - i64::from(n);
    (
        total.div_euclid(12) as i32,
        (total.rem_euclid(12) + 1) as u8,
    )
}

/// `num * scale / den`, rounded half away from zero; `None` for `den == 0`
/// or a result outside `i64`.
pub fn ratio(num: i64, scale: i64, den: i64) -> Option<i64> {
    if den == 0 {
        return None;
    }
    let n = i128::from(num) * i128::from(scale);
    let d = i128::from(den);
    let q = (2 * n + d.signum() * n.signum() * d.abs()) / (2 * d);
    i64::try_from(q).ok()
}

impl StatsState {
    /// Empty statistics.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stored value (nominal).
    pub fn raw(&self, polity: PolityRef, metric: Metric, period: Period) -> Option<i64> {
        self.series
            .get(&(polity, metric))
            .and_then(|s| s.get(&period))
            .copied()
    }

    /// Value in a view: real values divide by the price index of the same
    /// state and month, per-capita values by its population; unknown when
    /// an input is unknown or zero.
    pub fn value(
        &self,
        polity: PolityRef,
        metric: Metric,
        view: View,
        period: Period,
    ) -> Option<i64> {
        let v = self.raw(polity, metric, period)?;
        if !metric.definition().monetary {
            return Some(v);
        }
        let real = matches!(view, View::Real | View::RealPerCapita);
        let per_capita = matches!(view, View::PerCapita | View::RealPerCapita);
        let v = if real {
            let index = self.raw(polity, Metric::PriceIndex, period)?;
            ratio(v, INDEX_BASE, index)?
        } else {
            v
        };
        if per_capita {
            let pop = self.raw(polity, Metric::Population, period)?;
            ratio(v, 1, pop)
        } else {
            Some(v)
        }
    }

    /// Sampled months within `from..=to`.
    pub fn periods_in(&self, from: Period, to: Period) -> impl Iterator<Item = Period> + '_ {
        self.periods
            .iter()
            .copied()
            .filter(move |p| *p >= from && *p <= to)
    }

    /// Series in a view.
    pub fn series_of(
        &self,
        polity: PolityRef,
        metric: Metric,
        view: View,
        from: Period,
        to: Period,
    ) -> Vec<(Period, Option<i64>)> {
        self.periods_in(from, to)
            .map(|p| (p, self.value(polity, metric, view, p)))
            .collect()
    }

    /// Ranking: known values descending (ties by state id), then unknown.
    pub fn ranking(
        &self,
        metric: Metric,
        view: View,
        period: Period,
    ) -> Vec<(PolityRef, Option<i64>)> {
        let mut v: Vec<(PolityRef, Option<i64>)> = self
            .polities
            .iter()
            .map(|p| (*p, self.value(*p, metric, view, period)))
            .collect();
        v.sort_by(|a, b| match (a.1, b.1) {
            (Some(x), Some(y)) => y.cmp(&x).then(a.0.cmp(&b.0)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.0.cmp(&b.0),
        });
        v
    }

    /// CSV of an export job: header, then one row per month, state and
    /// metric (in job order); an unknown value is an empty field.
    pub fn export(&self, job: &ExportJob) -> String {
        let mut o = String::from("period,polity,metric,view,value\n");
        for p in self.periods_in(job.from, job.to) {
            for polity in &job.polities {
                for metric in &job.metrics {
                    let _ = write!(
                        o,
                        "{:04}-{:02},{},{},{},",
                        p.0,
                        p.1,
                        polity,
                        metric.tag(),
                        job.view.tag()
                    );
                    if let Some(v) = self.value(*polity, *metric, job.view, p) {
                        let _ = write!(o, "{v}");
                    }
                    o.push('\n');
                }
            }
        }
        o
    }

    /// Checks a command.
    pub fn validate(&self, c: &StatsCommand) -> Result<(), CommandError> {
        match c {
            StatsCommand::Sample {
                period,
                polities,
                observations,
            } => {
                if !valid_period(*period) {
                    return Err(invalid("period"));
                }
                if self.periods.last().is_some_and(|last| last >= period) {
                    return Err(conflict("month already sampled"));
                }
                if polities.len() > MAX_POLITIES {
                    return Err(invalid("too many states"));
                }
                let set: BTreeSet<PolityRef> = polities.iter().copied().collect();
                if set.len() != polities.len() || set.contains(&0) {
                    return Err(invalid("states must be unique and non-zero"));
                }
                let mut seen = BTreeSet::new();
                for o in observations {
                    if !set.contains(&o.polity) {
                        return Err(invalid("observation of a state outside the sample"));
                    }
                    let d = o.metric.definition();
                    if matches!(d.source, Source::Derived | Source::None) {
                        return Err(invalid("derived metrics are computed, not sent"));
                    }
                    if !seen.insert((o.polity, o.metric)) {
                        return Err(invalid("duplicate observation"));
                    }
                    if let Some(v) = o.value {
                        let non_negative = !matches!(o.metric, Metric::Balance);
                        if non_negative && v < 0 {
                            return Err(invalid("negative value"));
                        }
                        if o.metric == Metric::PriceIndex && v == 0 {
                            return Err(invalid("price index must be positive"));
                        }
                        if matches!(d.unit, Unit::BasisPoints) && v > BP {
                            return Err(invalid("share above 100 %"));
                        }
                    }
                }
                Ok(())
            }
            StatsCommand::SetComparison(list) => {
                if list.len() > MAX_COMPARE {
                    return Err(invalid("too many comparison states"));
                }
                let set: BTreeSet<PolityRef> = list.iter().copied().collect();
                if set.len() != list.len() {
                    return Err(invalid("comparison states must be unique"));
                }
                if list.iter().any(|p| !self.polities.contains(p)) {
                    return Err(CommandError::UnknownTarget("state".to_owned()));
                }
                Ok(())
            }
            StatsCommand::Clear => Ok(()),
        }
    }

    fn set(&mut self, polity: PolityRef, metric: Metric, period: Period, v: Option<i64>) -> u32 {
        match v {
            Some(v) => {
                self.series
                    .entry((polity, metric))
                    .or_default()
                    .insert(period, v);
                1
            }
            None => 0,
        }
    }

    /// Applies a validated command.
    pub fn apply(&mut self, c: &StatsCommand) -> Vec<StatsEvent> {
        let mut events = Vec::new();
        match c {
            StatsCommand::Sample {
                period,
                polities,
                observations,
            } => {
                let p = *period;
                self.periods.push(p);
                let mut known = 0;
                for pol in polities {
                    self.polities.insert(*pol);
                }
                for o in observations {
                    known += self.set(o.polity, o.metric, p, o.value);
                }
                // Derived metrics: unknown as soon as one input is unknown.
                let year_ago = months_before(p, 12);
                for pol in polities {
                    let get = |m| self.raw(*pol, m, p);
                    let gdp = get(Metric::Gdp).filter(|v| *v > 0);
                    let growth = match (get(Metric::Gdp), self.raw(*pol, Metric::Gdp, year_ago)) {
                        (Some(now), Some(then)) if then > 0 => ratio(now - then, BP, then),
                        _ => None,
                    };
                    let inflation = match (
                        get(Metric::PriceIndex),
                        self.raw(*pol, Metric::PriceIndex, year_ago),
                    ) {
                        (Some(now), Some(then)) if then > 0 => ratio(now - then, BP, then),
                        _ => None,
                    };
                    let debt_ratio = gdp.and_then(|g| ratio(get(Metric::Debt)?, BP, g));
                    let military = gdp.and_then(|g| ratio(get(Metric::MilitarySpending)?, BP, g));
                    known += self.set(*pol, Metric::GdpGrowth, p, growth);
                    known += self.set(*pol, Metric::Inflation, p, inflation);
                    known += self.set(*pol, Metric::DebtRatio, p, debt_ratio);
                    known += self.set(*pol, Metric::MilitaryShare, p, military);
                }
                events.push(StatsEvent::Sampled(p, known));
                while self.periods.len() > MAX_PERIODS {
                    let old = self.periods.remove(0);
                    for s in self.series.values_mut() {
                        s.remove(&old);
                    }
                    events.push(StatsEvent::Dropped(old));
                }
                self.series.retain(|_, s| !s.is_empty());
            }
            StatsCommand::SetComparison(list) => {
                self.compare = list.clone();
                events.push(StatsEvent::ComparisonChanged);
            }
            StatsCommand::Clear => {
                *self = Self::default();
                events.push(StatsEvent::Cleared);
            }
        }
        events
    }

    /// Validates and applies.
    pub fn execute(&mut self, c: &StatsCommand) -> Result<Vec<StatsEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariants (checked on load).
    pub fn check(&self) -> Result<(), &'static str> {
        if self.periods.len() > MAX_PERIODS {
            return Err("too many months");
        }
        if self.periods.windows(2).any(|w| w[0] >= w[1])
            || !self.periods.iter().all(|p| valid_period(*p))
        {
            return Err("months must ascend");
        }
        let months: BTreeSet<Period> = self.periods.iter().copied().collect();
        for ((pol, _), s) in &self.series {
            if s.is_empty() || !self.polities.contains(pol) || s.keys().any(|p| !months.contains(p))
            {
                return Err("series outside the sampled months or states");
            }
        }
        if self.polities.contains(&0) {
            return Err("state 0");
        }
        let set: BTreeSet<PolityRef> = self.compare.iter().copied().collect();
        if self.compare.len() > MAX_COMPARE
            || set.len() != self.compare.len()
            || !set.is_subset(&self.polities)
        {
            return Err("comparison states");
        }
        Ok(())
    }
}

/// One export row: month, state, metric, view and value.
pub type CsvRow = (Period, PolityRef, Metric, View, Option<i64>);

/// Parses an export back into its rows.
pub fn parse_csv(csv: &str) -> Option<Vec<CsvRow>> {
    let mut lines = csv.lines();
    if lines.next()? != "period,polity,metric,view,value" {
        return None;
    }
    lines
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            if f.len() != 5 {
                return None;
            }
            let (y, m) = f[0].rsplit_once('-')?;
            let period = (y.parse().ok()?, m.parse().ok()?);
            let value = if f[4].is_empty() {
                None
            } else {
                Some(f[4].parse().ok()?)
            };
            Some((
                period,
                f[1].parse().ok()?,
                Metric::from_tag(f[2].parse().ok()?)?,
                View::from_tag(f[3].parse().ok()?)?,
                value,
            ))
        })
        .collect()
}

/// Domain sources for one month; each may be absent.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sources<'a> {
    /// Game world (output, finances, trade agreements).
    pub world: Option<&'a AiWorld>,
    /// Population.
    pub population: Option<&'a PopulationState>,
    /// Markets.
    pub market: Option<&'a MarketState>,
}

/// States and observations of one month from the domain data. A metric no
/// source holds for a state is reported as unknown.
pub fn observe(src: &Sources<'_>, period: Period) -> (Vec<PolityRef>, Vec<Observation>) {
    let mut polities = BTreeSet::new();
    if let Some(w) = src.world {
        polities.extend(w.agents().keys().copied());
    }
    if let Some(pop) = src.population {
        polities.extend(pop.regions.values().map(|r| r.polity));
    }
    if let Some(m) = src.market {
        polities.extend(m.markets.values().map(|mk| mk.polity));
    }
    polities.remove(&0);
    let mut out = Vec::new();
    for &p in &polities {
        let mut put = |metric, value| {
            out.push(Observation {
                polity: p,
                metric,
                value,
            })
        };
        // World: output, public finances of the current year, trade agreements.
        let world = src.world.filter(|w| w.agents().contains_key(&p));
        let fiscal = world.map(|w| {
            let b = w.budget();
            let year = period.0;
            let spent = |c| b.flow(p, kod_ai::CURRENCY, AccountKind::Expense(c), year);
            (
                b.summary(p, kod_ai::CURRENCY, year),
                spent(Category::Health),
                spent(Category::Education),
                spent(Category::Military),
            )
        });
        let gdp_world = world.and_then(|w| w.economy(p)).map(|e| e.output);
        // Population: inhabitants, urban share, labour force, vital rates, schooling.
        let regions = src
            .population
            .map(|pop| pop.regions.values().any(|r| r.polity == p))
            .unwrap_or(false);
        let summary = if regions {
            src.population.map(|pop| pop.polity_summary(p))
        } else {
            None
        };
        let people = summary.as_ref().map(|s| s.population).filter(|v| *v > 0);
        put(
            Metric::Population,
            people.and_then(|v| i64::try_from(v).ok()),
        );
        put(
            Metric::Urban,
            people.and_then(|n| {
                ratio(
                    i64::try_from(summary.as_ref()?.urban).ok()?,
                    BP,
                    i64::try_from(n).ok()?,
                )
            }),
        );
        put(
            Metric::LabourForce,
            summary
                .as_ref()
                .filter(|_| people.is_some())
                .and_then(|s| i64::try_from(s.labour_force).ok()),
        );
        // GDP: world output; without a world entry the household income
        // (income approach) of the population.
        let gdp = gdp_world.or_else(|| {
            summary
                .as_ref()
                .filter(|_| people.is_some())
                .map(|s| s.income)
        });
        put(Metric::Gdp, gdp.filter(|v| *v >= 0));
        let (fs, health, education, military) = match fiscal {
            Some((s, h, e, m)) => (Some(s), Some(h), Some(e), Some(m)),
            None => (None, None, None, None),
        };
        put(Metric::Revenue, fs.map(|s| s.revenue.max(0)));
        put(Metric::Spending, fs.map(|s| s.spending.max(0)));
        put(Metric::Balance, fs.map(|s| s.balance));
        put(Metric::Debt, fs.map(|s| s.debt.max(0)));
        put(Metric::HealthSpending, health.map(|v| v.max(0)));
        put(Metric::EducationSpending, education.map(|v| v.max(0)));
        put(Metric::MilitarySpending, military.map(|v| v.max(0)));
        put(
            Metric::TradePartners,
            world.map(|w| {
                w.diplomacy()
                    .relations()
                    .iter()
                    .filter(|((a, b), r)| r.trade_agreement && (*a == p || *b == p))
                    .count() as i64
            }),
        );
        let flow = summary.as_ref().map(|s| s.last_year);
        let start = flow.map(|f| f.start + f.seeded).filter(|v| *v > 0);
        put(
            Metric::DeathRate,
            start.and_then(|n| {
                ratio(
                    i64::try_from(flow?.deaths).ok()?,
                    1000,
                    i64::try_from(n).ok()?,
                )
            }),
        );
        put(
            Metric::BirthRate,
            start.and_then(|n| {
                ratio(
                    i64::try_from(flow?.births).ok()?,
                    1000,
                    i64::try_from(n).ok()?,
                )
            }),
        );
        put(
            Metric::Schooled,
            people.and_then(|_| {
                let s = summary.as_ref()?;
                let none = s
                    .education
                    .get(Education::None as usize)
                    .copied()
                    .unwrap_or(0);
                let counted: u64 = s.education.iter().sum();
                if counted == 0 {
                    return None;
                }
                ratio(
                    i64::try_from(counted - none).ok()?,
                    BP,
                    i64::try_from(counted).ok()?,
                )
            }),
        );
        // Markets: the last closed month of the state's markets.
        let (index, production, exports, imports) = src
            .market
            .map(|m| market_values(m, p, period))
            .unwrap_or((None, None, None, None));
        put(Metric::PriceIndex, index);
        put(Metric::ProductionValue, production);
        put(Metric::Exports, exports);
        put(Metric::Imports, imports);
    }
    (polities.into_iter().collect(), out)
}

type MarketValues = (Option<i64>, Option<i64>, Option<i64>, Option<i64>);

/// Price index (polity aggregate, latest at or before `period`) and the
/// production, export and import values of the state's markets in their
/// latest closed month at or before `period`.
fn market_values(m: &MarketState, p: PolityRef, period: Period) -> MarketValues {
    let index = m
        .indices
        .iter()
        .filter(|i| i.market == 0 && i.polity == p && i.period <= period)
        .max_by_key(|i| i.period)
        .map(|i| i.index)
        .filter(|v| *v > 0);
    let ids: BTreeSet<u32> = m
        .markets
        .values()
        .filter(|mk| mk.polity == p)
        .map(|mk| mk.id)
        .collect();
    let closed = m
        .balances
        .iter()
        .filter(|((per, (mk, _)), b)| ids.contains(mk) && *per <= period && b.closing.is_some())
        .map(|((per, _), _)| *per)
        .max();
    let Some(last) = closed else {
        return (index, None, None, None);
    };
    let (mut prod, mut exp, mut imp) = (0i128, 0i128, 0i128);
    for ((per, (mk, _)), b) in &m.balances {
        if *per != last || !ids.contains(mk) || b.closing.is_none() {
            continue;
        }
        let price = i128::from(b.price.max(0));
        prod += i128::from(b.produced) * price;
        exp += i128::from(b.consumed[Consumer::Export as usize]) * price;
        imp += i128::from(b.imported) * price;
    }
    let fit = |v: i128| i64::try_from(v).ok();
    (index, fit(prod), fit(exp), fit(imp))
}

/// Seed fixture: fourteen months (January 1936 to February 1937) of the
/// game world fixture (20 states) with the population and market fixtures
/// (states 1 and 2), sampled month by month.
pub fn seed_fixture() -> StatsState {
    let mut world = kod_ai::seed_fixture();
    let population = kod_population::seed_fixture();
    let market = kod_market::seed_fixture();
    let mut s = StatsState::new();
    for _ in 0..14 {
        let period = world.period();
        let (polities, observations) = observe(
            &Sources {
                world: Some(&world),
                population: Some(&population),
                market: Some(&market),
            },
            period,
        );
        s.execute(&StatsCommand::Sample {
            period,
            polities,
            observations,
        })
        .expect("seed sample");
        world
            .execute(&kod_ai::AiCommand::AdvanceMonth { period })
            .expect("seed month");
    }
    s
}

/// Kernel domain.
pub struct StatsDomain;

impl Domain for StatsDomain {
    const SCHEMA_ID: &'static str = "kod.stats";
    const SCHEMA_VERSION: u32 = 1;
    type State = StatsState;
    type Command = StatsCommand;
    type Event = StatsEvent;
    type Query = StatsQuery;
    type Answer = StatsAnswer;

    fn validate(state: &StatsState, actor: ActorId, c: &StatsCommand) -> Result<(), CommandError> {
        if actor != ActorId::SYSTEM
            && matches!(c, StatsCommand::Sample { .. } | StatsCommand::Clear)
        {
            return Err(CommandError::Unauthorized);
        }
        state.validate(c)
    }

    fn apply(
        state: &mut StatsState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &StatsCommand,
        events: &mut Vec<StatsEvent>,
    ) {
        events.extend(state.apply(c));
    }

    fn query(state: &StatsState, q: &StatsQuery) -> StatsAnswer {
        match q {
            StatsQuery::Series {
                polity,
                metric,
                view,
                from,
                to,
            } => StatsAnswer::Series(state.series_of(*polity, *metric, *view, *from, *to)),
            StatsQuery::Ranking {
                metric,
                view,
                period,
            } => StatsAnswer::Ranking(state.ranking(*metric, *view, *period)),
            StatsQuery::Export(job) => StatsAnswer::Csv(state.export(job)),
        }
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for Observation {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.polity);
        enc.put(&self.metric);
        enc.put(&self.value);
    }
}
impl Decode for Observation {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            polity: dec.get()?,
            metric: dec.get()?,
            value: dec.get()?,
        })
    }
}

impl Encode for StatsState {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.periods);
        enc.put(&self.polities);
        enc.put(&self.series);
        enc.put(&self.compare);
    }
}
impl Decode for StatsState {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let s = Self {
            periods: dec.get()?,
            polities: dec.get()?,
            series: dec.get()?,
            compare: dec.get()?,
        };
        s.check().map_err(DecodeError::Invalid)?;
        Ok(s)
    }
}

impl Encode for StatsCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Sample {
                period,
                polities,
                observations,
            } => {
                enc.put(&0u8);
                enc.put(period);
                enc.put(polities);
                enc.put(observations);
            }
            Self::SetComparison(list) => {
                enc.put(&1u8);
                enc.put(list);
            }
            Self::Clear => enc.put(&2u8),
        }
    }
}
impl Decode for StatsCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match dec.get::<u8>()? {
            0 => Self::Sample {
                period: dec.get()?,
                polities: dec.get()?,
                observations: dec.get()?,
            },
            1 => Self::SetComparison(dec.get()?),
            2 => Self::Clear,
            _ => return Err(DecodeError::Invalid("stats command")),
        })
    }
}

impl Encode for StatsEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Sampled(p, n) => {
                enc.put(&0u8);
                enc.put(p);
                enc.put(n);
            }
            Self::Dropped(p) => {
                enc.put(&1u8);
                enc.put(p);
            }
            Self::ComparisonChanged => enc.put(&2u8),
            Self::Cleared => enc.put(&3u8),
        }
    }
}
impl Decode for StatsEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match dec.get::<u8>()? {
            0 => Self::Sampled(dec.get()?, dec.get()?),
            1 => Self::Dropped(dec.get()?),
            2 => Self::ComparisonChanged,
            3 => Self::Cleared,
            _ => return Err(DecodeError::Invalid("stats event")),
        })
    }
}
