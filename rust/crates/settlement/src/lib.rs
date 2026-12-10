//! F-21 city building, housing and buildings (#31).
//!
//! A [`Settlement`] (village, town or city) belongs to a polity and a region
//! and owns land per [`Terrain`] ([`Land`]: total and used hectares). The
//! [`BuildingType`] catalogue defines housing, industry, administration,
//! schools, hospitals, markets and monuments with money and goods costs, a
//! build time in months, land use, capacity, the terrains it may stand on
//! and the first year it may be built in realism mode.
//!
//! [`SettlementCommand::Build`] checks terrain, epoch, free land, funds and
//! goods of the polity's [`Account`], pays the full cost at once, reserves the
//! land and places a [`ConstructionOrder`] at the end of the settlement's
//! build queue. [`SettlementCommand::AdvanceMonth`] settles one month:
//!
//! 1. every settlement (id order) works on the first [`SettlementKind::slots`]
//!    orders of its queue; an order whose last month passes is completed and
//!    only then adds its building and its capacity;
//! 2. population movement per polity ([`MOVE_SHARE_BP`]): people without a
//!    home move to settlements of the same polity with vacant housing (source
//!    and target in id order, each target up to its vacancy);
//! 3. the next month starts.
//!
//! Rules:
//! - Building costs money and goods and takes time; capacity exists only
//!   after completion ([`SettlementState::capacity`]).
//! - No settlement and no building on invalid terrain: ocean and ice are never
//!   buildable, and a building only stands on the terrains of its type.
//! - Land balance: used land per settlement and terrain equals the land of
//!   its completed buildings plus its open orders, never more than the total.
//! - Cancelling an order refunds the money share of the remaining months
//!   (floored); goods are used up. Every payment and refund is booked
//!   ([`Booking`]) for the budget (F-15).
//! - Population movement keeps the population of a polity unchanged.
//! - In realism mode a building type is available from its `from_year`
//!   (game rule); sandbox lifts only that rule.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Region (province) identifier (from F-04).
pub type RegionRef = u32;
/// Commodity identifier (from `kod-market`).
pub type CommodityRef = u32;
/// Settlement identifier (> 0).
pub type SettlementId = u32;
/// Building type identifier (> 0).
pub type BuildingTypeId = u32;
/// Construction order identifier (> 0, assigned in placement order).
pub type OrderId = u32;
/// Money in whole currency units.
pub type Money = i64;
/// Period: year and month (1..=12).
pub type Period = (i32, u8);

/// Largest population of a settlement.
pub const MAX_PEOPLE: u64 = 100_000_000;
/// Largest land area of a settlement and terrain in hectares.
pub const MAX_AREA_HA: u64 = 100_000_000;
/// Largest amount of money in an account or a cost.
pub const MAX_MONEY: Money = 1_000_000_000_000_000;
/// Largest stock of goods or goods cost in units.
pub const MAX_UNITS: u64 = 1_000_000_000_000_000;
/// Largest capacity of one building.
pub const MAX_CAPACITY: u64 = 10_000_000;
/// Longest build time in months.
pub const MAX_MONTHS: u16 = 600;
/// Most goods inputs of a building type.
pub const MAX_INPUTS: usize = 8;
/// Most orders in the build queue of a settlement.
pub const MAX_QUEUE: usize = 32;
/// Longest text in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Population from which a settlement is a town (game rule).
pub const TOWN_FROM: u64 = 2_000;
/// Population from which a settlement is a city (game rule).
pub const CITY_FROM: u64 = 20_000;
/// Share of the people without a home who move per month, basis points.
pub const MOVE_SHARE_BP: u64 = 1_000;
/// Supported years.
pub const YEAR_RANGE: std::ops::RangeInclusive<i32> = -5000..=5000;

macro_rules! tagged_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($(#[$vm])* $v = $n),+ }
        impl $name {
            /// All values in tag order.
            pub const ALL: &'static [Self] = &[$(Self::$v),+];
            /// Value from its stable tag.
            pub fn from_tag(tag: u8) -> Option<Self> {
                match tag { $($n => Some(Self::$v),)+ _ => None }
            }
        }
        impl Encode for $name {
            fn encode(&self, enc: &mut Encoder) { enc.put(&(*self as u8)); }
        }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                let tag: u8 = dec.get()?;
                Self::from_tag(tag).ok_or(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(tag) })
            }
        }
    };
}

macro_rules! struct_codec {
    ($name:ident { $($f:ident),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, enc: &mut Encoder) { $(enc.put(&self.$f);)+ }
        }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Ok(Self { $($f: dec.get()?,)+ })
            }
        }
    };
}

tagged_enum!(
    /// Terrain of a piece of land (F-04 terrain classes).
    Terrain {
        /// Plains.
        Plains = 0,
        /// Hills.
        Hills = 1,
        /// Mountains.
        Mountains = 2,
        /// Forest.
        Forest = 3,
        /// Desert.
        Desert = 4,
        /// Marsh.
        Marsh = 5,
        /// Coast.
        Coast = 6,
        /// Open water: never buildable.
        Ocean = 7,
        /// Ice: never buildable.
        Ice = 8,
    }
);

impl Terrain {
    /// Whether settlements and buildings may use this terrain at all.
    pub fn buildable(self) -> bool {
        !matches!(self, Self::Ocean | Self::Ice)
    }

    /// Bit of this terrain in a terrain mask.
    pub fn bit(self) -> u16 {
        1 << (self as u8)
    }
}

/// Mask of every buildable terrain.
pub const ALL_LAND: u16 = (1 << 7) - 1;

tagged_enum!(
    /// Kind of building and what its capacity means.
    Category {
        /// Housing: residents.
        Housing = 0,
        /// Industry: jobs.
        Industry = 1,
        /// Administration: officials.
        Administration = 2,
        /// School: pupils.
        School = 3,
        /// Hospital: beds.
        Hospital = 4,
        /// Market: traded units per month.
        Market = 5,
        /// Monument: prestige points.
        Monument = 6,
    }
);

/// Number of building categories.
pub const CATEGORIES: usize = 7;

tagged_enum!(
    /// Size class of a settlement (from its population).
    SettlementKind {
        /// Village (below [`TOWN_FROM`]).
        Village = 0,
        /// Town (below [`CITY_FROM`]).
        Town = 1,
        /// City.
        City = 2,
    }
);

impl SettlementKind {
    /// Size class of a population.
    pub fn of(population: u64) -> Self {
        if population >= CITY_FROM {
            Self::City
        } else if population >= TOWN_FROM {
            Self::Town
        } else {
            Self::Village
        }
    }

    /// Orders built at the same time.
    pub fn slots(self) -> usize {
        match self {
            Self::Village => 1,
            Self::Town => 2,
            Self::City => 4,
        }
    }
}

tagged_enum!(
    /// Rules mode.
    Mode {
        /// Epoch rules apply.
        Realism = 0,
        /// Epoch rules are lifted.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Whether a building type can be ordered in a settlement now, or the
    /// first reason why not (checked in this order).
    Availability {
        /// Can be built.
        Available = 0,
        /// The settlement has no land of an allowed terrain.
        Terrain = 1,
        /// Not yet available in this year (realism mode).
        Epoch = 2,
        /// Not enough free land of an allowed terrain.
        Land = 3,
        /// Not enough money.
        Funds = 4,
        /// Not enough goods.
        Goods = 5,
        /// The build queue of the settlement is full (`MAX_QUEUE`).
        Queue = 6,
    }
);

/// A building type of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildingType {
    /// Id.
    pub id: BuildingTypeId,
    /// Name.
    pub name: String,
    /// Category.
    pub category: Category,
    /// Money cost.
    pub cost: Money,
    /// Goods cost: commodity and units.
    pub inputs: Vec<(CommodityRef, u64)>,
    /// Build time in months (≥ 1).
    pub months: u16,
    /// Land use in hectares.
    pub land_ha: u64,
    /// Capacity after completion (meaning by category).
    pub capacity: u64,
    /// Allowed terrains ([`Terrain::bit`] mask).
    pub terrains: u16,
    /// First year in realism mode (game rule).
    pub from_year: i32,
}

/// A village, town or city.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    /// Id.
    pub id: SettlementId,
    /// Name.
    pub name: String,
    /// Polity.
    pub polity: PolityRef,
    /// Region.
    pub region: RegionRef,
    /// Founding period.
    pub founded: Period,
    /// Inhabitants (synchronised with F-19, changed by movement).
    pub population: u64,
}

/// Land of one terrain in a settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Land {
    /// Total hectares.
    pub total_ha: u64,
    /// Hectares used by buildings and open orders.
    pub used_ha: u64,
}

impl Land {
    /// Free hectares.
    pub fn free_ha(&self) -> u64 {
        self.total_ha.saturating_sub(self.used_ha)
    }
}

/// A construction order in a build queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstructionOrder {
    /// Id.
    pub id: OrderId,
    /// Settlement.
    pub settlement: SettlementId,
    /// Building type.
    pub building: BuildingTypeId,
    /// Terrain the building stands on.
    pub terrain: Terrain,
    /// Months still to build (≥ 1).
    pub months_left: u16,
    /// Money paid.
    pub paid: Money,
    /// Period of placement.
    pub placed: Period,
}

/// Funds and goods a polity can spend on construction (synchronised with
/// F-15 and F-16 by the host).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Account {
    /// Money.
    pub funds: Money,
    /// Goods by commodity.
    pub goods: BTreeMap<CommodityRef, u64>,
}

/// A payment (positive) or refund (negative) for the budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booking {
    /// Period.
    pub period: Period,
    /// Polity.
    pub polity: PolityRef,
    /// Order.
    pub order: OrderId,
    /// Amount (refund negative).
    pub amount: Money,
}

/// People who moved between two settlements in one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    /// Period.
    pub period: Period,
    /// Source settlement.
    pub from: SettlementId,
    /// Target settlement.
    pub to: SettlementId,
    /// People.
    pub people: u64,
}

/// Housing stock of a settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HousingStock {
    /// Places in completed housing.
    pub capacity: u64,
    /// Inhabitants with a home.
    pub housed: u64,
    /// Inhabitants without a home.
    pub homeless: u64,
    /// Vacant places.
    pub vacant: u64,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettlementState {
    /// Current period.
    pub period: Period,
    /// Rules mode.
    pub mode: Mode,
    /// Building catalogue.
    pub types: BTreeMap<BuildingTypeId, BuildingType>,
    /// Settlements.
    pub settlements: BTreeMap<SettlementId, Settlement>,
    /// Land per settlement and terrain.
    pub land: BTreeMap<(SettlementId, Terrain), Land>,
    /// Completed buildings: count per settlement, type and terrain.
    pub buildings: BTreeMap<(SettlementId, (BuildingTypeId, Terrain)), u32>,
    /// Open orders.
    pub orders: BTreeMap<OrderId, ConstructionOrder>,
    /// Build queue per settlement (order ids, first = highest priority).
    pub queues: BTreeMap<SettlementId, Vec<OrderId>>,
    /// Accounts per polity.
    pub accounts: BTreeMap<PolityRef, Account>,
    /// Payments and refunds (append only).
    pub ledger: Vec<Booking>,
    /// Population movements (append only).
    pub movements: Vec<Movement>,
    /// Next order id.
    pub next_order: OrderId,
    /// Reasons of mode changes (append only).
    pub mode_log: Vec<String>,
    /// Goods used by construction orders per polity and commodity (never refunded).
    pub consumed: BTreeMap<(PolityRef, CommodityRef), u64>,
}

impl Default for SettlementState {
    fn default() -> Self {
        Self {
            period: (1936, 1),
            mode: Mode::Realism,
            types: BTreeMap::new(),
            settlements: BTreeMap::new(),
            land: BTreeMap::new(),
            buildings: BTreeMap::new(),
            orders: BTreeMap::new(),
            queues: BTreeMap::new(),
            accounts: BTreeMap::new(),
            ledger: Vec::new(),
            movements: Vec::new(),
            next_order: 1,
            mode_log: Vec::new(),
            consumed: BTreeMap::new(),
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementCommand {
    /// Add a building type to the catalogue (id > 0, not yet used).
    AddBuildingType(BuildingType),
    /// Found a settlement on buildable land.
    Found {
        /// Id.
        id: SettlementId,
        /// Name.
        name: String,
        /// Polity (> 0).
        polity: PolityRef,
        /// Region.
        region: RegionRef,
        /// Inhabitants.
        population: u64,
        /// Land per terrain (buildable terrains, each once).
        land: Vec<(Terrain, u64)>,
    },
    /// Add land of a buildable terrain to a settlement (land use).
    AddLand {
        /// Settlement.
        settlement: SettlementId,
        /// Terrain.
        terrain: Terrain,
        /// Hectares.
        hectares: u64,
    },
    /// Set the inhabitants (synchronisation with F-19).
    SetPopulation {
        /// Settlement.
        settlement: SettlementId,
        /// Inhabitants.
        population: u64,
    },
    /// Set the funds of a polity (synchronisation with F-15).
    SetFunds {
        /// Polity.
        polity: PolityRef,
        /// Money (≥ 0).
        funds: Money,
    },
    /// Set the goods of a polity (synchronisation with F-16).
    SetGoods {
        /// Polity.
        polity: PolityRef,
        /// Commodity.
        commodity: CommodityRef,
        /// Units.
        units: u64,
    },
    /// Order a building: pays the cost and queues the order.
    Build {
        /// Settlement.
        settlement: SettlementId,
        /// Building type.
        building: BuildingTypeId,
        /// Terrain to build on.
        terrain: Terrain,
    },
    /// Cancel an open order (refunds the money of the remaining months).
    Cancel(OrderId),
    /// Move an open order to the front of its queue.
    Prioritise(OrderId),
    /// Tear down a completed building (frees its land, no refund).
    Demolish {
        /// Settlement.
        settlement: SettlementId,
        /// Building type.
        building: BuildingTypeId,
        /// Terrain.
        terrain: Terrain,
    },
    /// Build for one month, move people and start the next month.
    AdvanceMonth,
    /// Switch realism and sandbox with a reason.
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
    },
    /// Set the first period (only while no settlement exists).
    SetStart(Period),
    /// Take over the treasury cash of a polity (F-15): the funds become
    /// `source` minus the net construction payments of the ledger, so
    /// construction costs stay paid however often it is synchronised.
    SyncFunds {
        /// Polity.
        polity: PolityRef,
        /// Cash of the source.
        source: Money,
    },
    /// Take over the market stock of a commodity (F-16): the goods become
    /// `source` minus the units used by construction orders.
    SyncGoods {
        /// Polity.
        polity: PolityRef,
        /// Commodity.
        commodity: CommodityRef,
        /// Stock of the source.
        source: u64,
    },
    /// Hand a settlement to another polity (its province changed owner).
    /// Buildings, land and open orders go with it.
    Transfer {
        /// Settlement.
        settlement: SettlementId,
        /// New polity (> 0, not the current one).
        polity: PolityRef,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementEvent {
    /// A building type was added.
    BuildingType(BuildingTypeId),
    /// A settlement was founded or changed.
    Settlement(SettlementId),
    /// An account changed.
    Account(PolityRef),
    /// An order was placed.
    Ordered(OrderId),
    /// An order was cancelled; refund.
    Cancelled(OrderId, Money),
    /// An order was completed: settlement and building type.
    Completed(OrderId, SettlementId, BuildingTypeId),
    /// A building was torn down.
    Demolished(SettlementId, BuildingTypeId),
    /// People moved: from, to, people.
    Moved(SettlementId, SettlementId, u64),
    /// A month was settled; the new current period.
    Month(Period),
    /// The rules mode changed.
    Mode(Mode),
}

/// Full view of a settlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettlementView {
    /// Settlement.
    pub settlement: Settlement,
    /// Size class.
    pub kind: SettlementKind,
    /// Housing stock.
    pub housing: HousingStock,
    /// Capacity of completed buildings per category (tag order).
    pub capacity: [u64; CATEGORIES],
    /// Completed buildings: type, terrain, count.
    pub buildings: Vec<(BuildingTypeId, Terrain, u32)>,
    /// Land per terrain.
    pub land: Vec<(Terrain, Land)>,
    /// Build queue in priority order.
    pub queue: Vec<ConstructionOrder>,
    /// Orders built at the same time.
    pub slots: u8,
}

/// One entry of the build palette of a settlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    /// Building type.
    pub building: BuildingTypeId,
    /// Availability.
    pub availability: Availability,
    /// Terrain the building would use (first allowed terrain with free land).
    pub terrain: Option<Terrain>,
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementQuery {
    /// View of a settlement.
    Settlement(SettlementId),
    /// Views of all settlements of a polity in id order.
    Polity(PolityRef),
    /// Build palette of a settlement in building type order.
    Palette(SettlementId),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementAnswer {
    /// Settlement views.
    Settlements(Vec<SettlementView>),
    /// Palette.
    Palette(Vec<PaletteEntry>),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}

fn conflict(msg: &str) -> CommandError {
    CommandError::Conflict(msg.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.trim().len() != s.len() {
        return Err(invalid(
            "text must be non-empty, without outer spaces and not too long",
        ));
    }
    Ok(())
}

fn check_period((year, month): Period) -> Result<(), CommandError> {
    if !YEAR_RANGE.contains(&year) || !(1..=12).contains(&month) {
        return Err(invalid("period out of range"));
    }
    Ok(())
}

fn next_period((year, month): Period) -> Period {
    if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

/// Refund of a cancelled order: the money share of the remaining months, floored.
pub fn refund(paid: Money, months: u16, months_left: u16) -> Money {
    if months == 0 {
        return 0;
    }
    (i128::from(paid) * i128::from(months_left) / i128::from(months)) as Money
}

impl SettlementState {
    /// Empty state starting in January 1936.
    pub fn new() -> Self {
        Self::default()
    }

    fn settlement(&self, id: SettlementId) -> Result<&Settlement, CommandError> {
        self.settlements
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("settlement {id}")))
    }

    fn building_type(&self, id: BuildingTypeId) -> Result<&BuildingType, CommandError> {
        self.types
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("building type {id}")))
    }

    fn order(&self, id: OrderId) -> Result<&ConstructionOrder, CommandError> {
        self.orders
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("order {id}")))
    }

    /// Land of a settlement and terrain (empty if none).
    pub fn land_of(&self, settlement: SettlementId, terrain: Terrain) -> Land {
        self.land
            .get(&(settlement, terrain))
            .copied()
            .unwrap_or_default()
    }

    /// Completed buildings of a type in a settlement (all terrains).
    pub fn count(&self, settlement: SettlementId, building: BuildingTypeId) -> u32 {
        self.buildings
            .range(
                (settlement, (building, Terrain::Plains))..=(settlement, (building, Terrain::Ice)),
            )
            .map(|(_, n)| *n)
            .sum()
    }

    /// Capacity of completed buildings per category (open orders count nothing).
    pub fn capacity(&self, settlement: SettlementId) -> [u64; CATEGORIES] {
        let mut out = [0u64; CATEGORIES];
        for ((s, (b, _)), n) in self
            .buildings
            .range((settlement, (0, Terrain::Plains))..=(settlement, (u32::MAX, Terrain::Ice)))
        {
            debug_assert_eq!(*s, settlement);
            if let Some(t) = self.types.get(b) {
                let slot = &mut out[t.category as usize];
                *slot = slot.saturating_add(t.capacity.saturating_mul(u64::from(*n)));
            }
        }
        out
    }

    /// Housing stock of a settlement.
    pub fn housing(&self, settlement: SettlementId) -> HousingStock {
        let capacity = self.capacity(settlement)[Category::Housing as usize];
        let population = self
            .settlements
            .get(&settlement)
            .map_or(0, |s| s.population);
        let housed = population.min(capacity);
        HousingStock {
            capacity,
            housed,
            homeless: population - housed,
            vacant: capacity - housed,
        }
    }

    /// Whether `building` may be ordered in `settlement` now and on which terrain.
    pub fn availability(
        &self,
        settlement: SettlementId,
        building: BuildingTypeId,
    ) -> (Availability, Option<Terrain>) {
        let Some(t) = self.types.get(&building) else {
            return (Availability::Terrain, None);
        };
        let allowed: Vec<(Terrain, Land)> = Terrain::ALL
            .iter()
            .filter(|tr| tr.buildable() && t.terrains & tr.bit() != 0)
            .filter_map(|tr| {
                self.land
                    .get(&(settlement, *tr))
                    .filter(|l| l.total_ha > 0)
                    .map(|l| (*tr, *l))
            })
            .collect();
        if allowed.is_empty() {
            return (Availability::Terrain, None);
        }
        let terrain = allowed
            .iter()
            .find(|(_, l)| l.free_ha() >= t.land_ha)
            .map(|(tr, _)| *tr);
        let polity = self.settlements.get(&settlement).map_or(0, |s| s.polity);
        let reason = if self.mode == Mode::Realism && self.period.0 < t.from_year {
            Availability::Epoch
        } else if terrain.is_none() {
            Availability::Land
        } else if self.queues.get(&settlement).map_or(0, Vec::len) >= MAX_QUEUE {
            Availability::Queue
        } else if self.funds(polity) < t.cost {
            Availability::Funds
        } else if t.inputs.iter().any(|(c, n)| self.goods(polity, *c) < *n) {
            Availability::Goods
        } else {
            Availability::Available
        };
        (reason, terrain)
    }

    /// Funds of a polity (0 without account).
    pub fn funds(&self, polity: PolityRef) -> Money {
        self.accounts.get(&polity).map_or(0, |a| a.funds)
    }

    /// Goods of a polity (0 without account).
    pub fn goods(&self, polity: PolityRef, commodity: CommodityRef) -> u64 {
        self.accounts
            .get(&polity)
            .and_then(|a| a.goods.get(&commodity))
            .copied()
            .unwrap_or(0)
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &SettlementCommand) -> Result<(), CommandError> {
        use SettlementCommand as C;
        match cmd {
            C::AddBuildingType(t) => {
                if t.id == 0 || self.types.contains_key(&t.id) {
                    return Err(invalid("building type id must be new and > 0"));
                }
                check_text(&t.name)?;
                if !(0..=MAX_MONEY).contains(&t.cost) {
                    return Err(invalid("cost out of range"));
                }
                if t.inputs.len() > MAX_INPUTS {
                    return Err(invalid("too many goods inputs"));
                }
                let mut seen = std::collections::BTreeSet::new();
                for (c, n) in &t.inputs {
                    if *c == 0 || *n == 0 || *n > MAX_UNITS || !seen.insert(*c) {
                        return Err(invalid("goods inputs must be distinct, > 0 and in range"));
                    }
                }
                if t.months == 0 || t.months > MAX_MONTHS {
                    return Err(invalid("build time must be 1 to 600 months"));
                }
                if t.land_ha == 0 || t.land_ha > MAX_AREA_HA {
                    return Err(invalid("land use out of range"));
                }
                if t.capacity > MAX_CAPACITY {
                    return Err(invalid("capacity out of range"));
                }
                if t.terrains == 0 || t.terrains & !ALL_LAND != 0 {
                    return Err(invalid("terrains must be buildable and not empty"));
                }
                if !YEAR_RANGE.contains(&t.from_year) {
                    return Err(invalid("year out of range"));
                }
            }
            C::Found {
                id,
                name,
                polity,
                population,
                land,
                ..
            } => {
                if *id == 0 || self.settlements.contains_key(id) {
                    return Err(invalid("settlement id must be new and > 0"));
                }
                check_text(name)?;
                if *polity == 0 || *polity == PolityRef::MAX {
                    return Err(invalid("polity out of range"));
                }
                if *population > MAX_PEOPLE {
                    return Err(invalid("population out of range"));
                }
                if land.is_empty() {
                    return Err(invalid("a settlement needs land"));
                }
                let mut seen = std::collections::BTreeSet::new();
                for (t, ha) in land {
                    if !t.buildable() {
                        return Err(invalid("no settlement on ocean or ice"));
                    }
                    if *ha == 0 || *ha > MAX_AREA_HA || !seen.insert(*t) {
                        return Err(invalid("land must be distinct per terrain and in range"));
                    }
                }
            }
            C::AddLand {
                settlement,
                terrain,
                hectares,
            } => {
                self.settlement(*settlement)?;
                if !terrain.buildable() {
                    return Err(invalid("no land use on ocean or ice"));
                }
                let total = self.land_of(*settlement, *terrain).total_ha;
                if *hectares == 0 || total.checked_add(*hectares).is_none_or(|t| t > MAX_AREA_HA) {
                    return Err(invalid("land out of range"));
                }
            }
            C::SetPopulation {
                settlement,
                population,
            } => {
                self.settlement(*settlement)?;
                if *population > MAX_PEOPLE {
                    return Err(invalid("population out of range"));
                }
            }
            C::SetFunds { polity, funds } => {
                if *polity == 0 || !(0..=MAX_MONEY).contains(funds) {
                    return Err(invalid("polity or funds out of range"));
                }
            }
            C::SetGoods {
                polity,
                commodity,
                units,
            } => {
                if *polity == 0 || *commodity == 0 || *units > MAX_UNITS {
                    return Err(invalid("polity, commodity or units out of range"));
                }
            }
            C::SyncFunds { polity, source } => {
                if *polity == 0 || !(0..=MAX_MONEY).contains(source) {
                    return Err(invalid("polity or funds out of range"));
                }
            }
            C::SyncGoods {
                polity,
                commodity,
                source,
            } => {
                if *polity == 0 || *commodity == 0 || *source > MAX_UNITS {
                    return Err(invalid("polity, commodity or units out of range"));
                }
            }
            C::Transfer { settlement, polity } => {
                let s = self.settlement(*settlement)?;
                if *polity == 0 || *polity == PolityRef::MAX {
                    return Err(invalid("polity out of range"));
                }
                if s.polity == *polity {
                    return Err(conflict("settlement already belongs to this polity"));
                }
            }
            C::Build {
                settlement,
                building,
                terrain,
            } => {
                let s = self.settlement(*settlement)?;
                let t = self.building_type(*building)?;
                if !terrain.buildable() || t.terrains & terrain.bit() == 0 {
                    return Err(invalid("building not allowed on this terrain"));
                }
                if self.mode == Mode::Realism && self.period.0 < t.from_year {
                    return Err(conflict("building not yet available in this epoch"));
                }
                if self.land_of(*settlement, *terrain).free_ha() < t.land_ha {
                    return Err(conflict("not enough free land of this terrain"));
                }
                if self.queues.get(settlement).map_or(0, Vec::len) >= MAX_QUEUE {
                    return Err(conflict("build queue is full"));
                }
                if self.funds(s.polity) < t.cost {
                    return Err(conflict("not enough funds"));
                }
                if t.inputs.iter().any(|(c, n)| self.goods(s.polity, *c) < *n) {
                    return Err(conflict("not enough goods"));
                }
            }
            C::Cancel(o) | C::Prioritise(o) => {
                self.order(*o)?;
            }
            C::Demolish {
                settlement,
                building,
                terrain,
            } => {
                self.settlement(*settlement)?;
                self.building_type(*building)?;
                if self
                    .buildings
                    .get(&(*settlement, (*building, *terrain)))
                    .copied()
                    .unwrap_or(0)
                    == 0
                {
                    return Err(conflict("no such completed building"));
                }
            }
            C::AdvanceMonth => {
                if !YEAR_RANGE.contains(&next_period(self.period).0) {
                    return Err(conflict("end of the supported years"));
                }
            }
            C::SetMode { reason, .. } => check_text(reason)?,
            C::SetStart(p) => {
                check_period(*p)?;
                if !self.settlements.is_empty() {
                    return Err(conflict("start can only be set before founding"));
                }
            }
        }
        Ok(())
    }

    /// Validates and applies a command.
    pub fn execute(&mut self, c: &SettlementCommand) -> Result<Vec<SettlementEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &SettlementCommand) -> Vec<SettlementEvent> {
        use SettlementCommand as C;
        use SettlementEvent as E;
        let mut ev = Vec::new();
        match cmd {
            C::AddBuildingType(t) => {
                self.types.insert(t.id, t.clone());
                ev.push(E::BuildingType(t.id));
            }
            C::Found {
                id,
                name,
                polity,
                region,
                population,
                land,
            } => {
                self.settlements.insert(
                    *id,
                    Settlement {
                        id: *id,
                        name: name.clone(),
                        polity: *polity,
                        region: *region,
                        founded: self.period,
                        population: *population,
                    },
                );
                for (t, ha) in land {
                    self.land.insert(
                        (*id, *t),
                        Land {
                            total_ha: *ha,
                            used_ha: 0,
                        },
                    );
                }
                self.queues.insert(*id, Vec::new());
                ev.push(E::Settlement(*id));
            }
            C::AddLand {
                settlement,
                terrain,
                hectares,
            } => {
                self.land
                    .entry((*settlement, *terrain))
                    .or_default()
                    .total_ha += hectares;
                ev.push(E::Settlement(*settlement));
            }
            C::SetPopulation {
                settlement,
                population,
            } => {
                if let Some(s) = self.settlements.get_mut(settlement) {
                    s.population = *population;
                }
                ev.push(E::Settlement(*settlement));
            }
            C::SetFunds { polity, funds } => {
                self.accounts.entry(*polity).or_default().funds = *funds;
                ev.push(E::Account(*polity));
            }
            C::SetGoods {
                polity,
                commodity,
                units,
            } => {
                let goods = &mut self.accounts.entry(*polity).or_default().goods;
                if *units == 0 {
                    goods.remove(commodity);
                } else {
                    goods.insert(*commodity, *units);
                }
                ev.push(E::Account(*polity));
            }
            C::SyncFunds { polity, source } => {
                let paid: i128 = self
                    .ledger
                    .iter()
                    .filter(|b| b.polity == *polity)
                    .map(|b| i128::from(b.amount))
                    .sum();
                let funds = (i128::from(*source) - paid).clamp(0, i128::from(MAX_MONEY));
                self.accounts.entry(*polity).or_default().funds = funds as Money;
                ev.push(E::Account(*polity));
            }
            C::SyncGoods {
                polity,
                commodity,
                source,
            } => {
                let used = self
                    .consumed
                    .get(&(*polity, *commodity))
                    .copied()
                    .unwrap_or(0);
                let units = source.saturating_sub(used);
                let goods = &mut self.accounts.entry(*polity).or_default().goods;
                if units == 0 {
                    goods.remove(commodity);
                } else {
                    goods.insert(*commodity, units);
                }
                ev.push(E::Account(*polity));
            }
            C::Transfer { settlement, polity } => {
                self.settlements
                    .get_mut(settlement)
                    .expect("validated")
                    .polity = *polity;
                ev.push(E::Settlement(*settlement));
            }
            C::Build {
                settlement,
                building,
                terrain,
            } => {
                let t = self.types[building].clone();
                let polity = self.settlements[settlement].polity;
                let account = self.accounts.entry(polity).or_default();
                account.funds -= t.cost;
                for (c, n) in &t.inputs {
                    let used = self.consumed.entry((polity, *c)).or_default();
                    *used = used.saturating_add(*n);
                    let left = account.goods.get(c).copied().unwrap_or(0) - n;
                    if left == 0 {
                        account.goods.remove(c);
                    } else {
                        account.goods.insert(*c, left);
                    }
                }
                self.land
                    .get_mut(&(*settlement, *terrain))
                    .expect("validated land")
                    .used_ha += t.land_ha;
                let id = self.next_order;
                self.next_order += 1;
                self.orders.insert(
                    id,
                    ConstructionOrder {
                        id,
                        settlement: *settlement,
                        building: *building,
                        terrain: *terrain,
                        months_left: t.months,
                        paid: t.cost,
                        placed: self.period,
                    },
                );
                self.queues.entry(*settlement).or_default().push(id);
                self.ledger.push(Booking {
                    period: self.period,
                    polity,
                    order: id,
                    amount: t.cost,
                });
                ev.push(E::Ordered(id));
                ev.push(E::Account(polity));
            }
            C::Cancel(o) => {
                let order = self.orders.remove(o).expect("validated order");
                let months = self.types.get(&order.building).map_or(0, |t| t.months);
                let land_ha = self.types.get(&order.building).map_or(0, |t| t.land_ha);
                let back = refund(order.paid, months, order.months_left);
                // The refund goes to the polity that paid the order, even if
                // the settlement changed hands since (#171).
                let polity = self
                    .ledger
                    .iter()
                    .find(|b| b.order == *o && b.amount > 0)
                    .map_or(self.settlements[&order.settlement].polity, |b| b.polity);
                // #174: the refund never lifts the funds above the limit.
                let account = self.accounts.entry(polity).or_default();
                account.funds = (account.funds + back).min(MAX_MONEY);
                if let Some(l) = self.land.get_mut(&(order.settlement, order.terrain)) {
                    l.used_ha -= land_ha;
                }
                if let Some(q) = self.queues.get_mut(&order.settlement) {
                    q.retain(|x| x != o);
                }
                if back != 0 {
                    self.ledger.push(Booking {
                        period: self.period,
                        polity,
                        order: *o,
                        amount: -back,
                    });
                }
                ev.push(E::Cancelled(*o, back));
                ev.push(E::Account(polity));
            }
            C::Prioritise(o) => {
                let s = self.orders[o].settlement;
                if let Some(q) = self.queues.get_mut(&s) {
                    q.retain(|x| x != o);
                    q.insert(0, *o);
                }
                ev.push(E::Settlement(s));
            }
            C::Demolish {
                settlement,
                building,
                terrain,
            } => {
                let key = (*settlement, (*building, *terrain));
                let n = self.buildings.get_mut(&key).expect("validated building");
                *n -= 1;
                if *n == 0 {
                    self.buildings.remove(&key);
                }
                let land_ha = self.types[building].land_ha;
                if let Some(l) = self.land.get_mut(&(*settlement, *terrain)) {
                    l.used_ha -= land_ha;
                }
                ev.push(E::Demolished(*settlement, *building));
            }
            C::AdvanceMonth => self.advance(&mut ev),
            C::SetMode { mode, reason } => {
                self.mode = *mode;
                self.mode_log.push(reason.clone());
                ev.push(E::Mode(*mode));
            }
            C::SetStart(p) => self.period = *p,
        }
        ev
    }

    fn advance(&mut self, ev: &mut Vec<SettlementEvent>) {
        // 1. construction, settlement by settlement in id order
        let ids: Vec<SettlementId> = self.settlements.keys().copied().collect();
        for s in &ids {
            let slots = SettlementKind::of(self.settlements[s].population).slots();
            let active: Vec<OrderId> = self
                .queues
                .get(s)
                .map(|q| q.iter().take(slots).copied().collect())
                .unwrap_or_default();
            for o in active {
                let order = self.orders.get_mut(&o).expect("queued order");
                order.months_left -= 1;
                if order.months_left == 0 {
                    let order = self.orders.remove(&o).expect("queued order");
                    *self
                        .buildings
                        .entry((*s, (order.building, order.terrain)))
                        .or_insert(0) += 1;
                    if let Some(q) = self.queues.get_mut(s) {
                        q.retain(|x| *x != o);
                    }
                    ev.push(SettlementEvent::Completed(o, *s, order.building));
                }
            }
        }
        // 2. population movement per polity
        let mut polities: Vec<PolityRef> = self.settlements.values().map(|s| s.polity).collect();
        polities.sort_unstable();
        polities.dedup();
        for p in polities {
            let members: Vec<SettlementId> = ids
                .iter()
                .copied()
                .filter(|s| self.settlements[s].polity == p)
                .collect();
            for from in &members {
                let homeless = self.housing(*from).homeless;
                if homeless == 0 {
                    continue;
                }
                let mut movers = (homeless * MOVE_SHARE_BP / 10_000).max(1);
                for to in &members {
                    if movers == 0 {
                        break;
                    }
                    if to == from {
                        continue;
                    }
                    let room = MAX_PEOPLE.saturating_sub(self.settlements[to].population);
                    let n = movers.min(self.housing(*to).vacant).min(room);
                    if n == 0 {
                        continue;
                    }
                    movers -= n;
                    self.settlements.get_mut(from).expect("member").population -= n;
                    self.settlements.get_mut(to).expect("member").population += n;
                    self.movements.push(Movement {
                        period: self.period,
                        from: *from,
                        to: *to,
                        people: n,
                    });
                    ev.push(SettlementEvent::Moved(*from, *to, n));
                }
            }
        }
        // 3. next month
        self.period = next_period(self.period);
        ev.push(SettlementEvent::Month(self.period));
    }

    /// View of a settlement.
    pub fn view(&self, id: SettlementId) -> Option<SettlementView> {
        let s = self.settlements.get(&id)?;
        let kind = SettlementKind::of(s.population);
        Some(SettlementView {
            settlement: s.clone(),
            kind,
            housing: self.housing(id),
            capacity: self.capacity(id),
            buildings: self
                .buildings
                .range((id, (0, Terrain::Plains))..=(id, (u32::MAX, Terrain::Ice)))
                .map(|((_, (b, t)), n)| (*b, *t, *n))
                .collect(),
            land: self
                .land
                .range((id, Terrain::Plains)..=(id, Terrain::Ice))
                .map(|((_, t), l)| (*t, *l))
                .collect(),
            queue: self
                .queues
                .get(&id)
                .map(|q| q.iter().map(|o| self.orders[o].clone()).collect())
                .unwrap_or_default(),
            slots: kind.slots() as u8,
        })
    }

    /// Build palette of a settlement in building type id order.
    pub fn palette(&self, settlement: SettlementId) -> Vec<PaletteEntry> {
        if !self.settlements.contains_key(&settlement) {
            return Vec::new();
        }
        self.types
            .keys()
            .map(|b| {
                let (availability, terrain) = self.availability(settlement, *b);
                PaletteEntry {
                    building: *b,
                    availability,
                    terrain,
                }
            })
            .collect()
    }

    /// Goods used by completed buildings and open orders (schema 1 migration).
    fn with_consumed_from_buildings(mut self) -> Self {
        let mut used: Vec<((PolityRef, CommodityRef), u64)> = Vec::new();
        for ((s, (b, _)), count) in &self.buildings {
            if let (Some(t), Some(x)) = (self.types.get(b), self.settlements.get(s)) {
                for (c, n) in &t.inputs {
                    used.push(((x.polity, *c), n.saturating_mul(u64::from(*count))));
                }
            }
        }
        for o in self.orders.values() {
            if let (Some(t), Some(x)) = (
                self.types.get(&o.building),
                self.settlements.get(&o.settlement),
            ) {
                for (c, n) in &t.inputs {
                    used.push(((x.polity, *c), *n));
                }
            }
        }
        for (k, n) in used {
            let e = self.consumed.entry(k).or_default();
            *e = e.saturating_add(n);
        }
        self
    }

    /// Consistency report; empty if every invariant holds.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        let mut used: BTreeMap<(SettlementId, Terrain), u64> = BTreeMap::new();
        for ((s, (b, t)), n) in &self.buildings {
            match self.types.get(b) {
                Some(ty) => {
                    *used.entry((*s, *t)).or_default() += ty.land_ha * u64::from(*n);
                    if ty.terrains & t.bit() == 0 || !t.buildable() {
                        e.push(format!("building {s}/{b}: on invalid terrain"));
                    }
                }
                None => e.push(format!("building {s}/{b}: unknown type")),
            }
            if *n == 0 || !self.settlements.contains_key(s) {
                e.push(format!("building {s}/{b}: empty or unknown settlement"));
            }
        }
        let mut queued = 0usize;
        let mut seen = std::collections::BTreeSet::new();
        for (s, q) in &self.queues {
            if !self.settlements.contains_key(s) {
                e.push(format!("queue {s}: unknown settlement"));
            }
            for o in q {
                queued += 1;
                if !seen.insert(*o) {
                    e.push(format!("queue {s}: order {o} listed twice"));
                }
                if !self.orders.get(o).is_some_and(|x| x.settlement == *s) {
                    e.push(format!("queue {s}: order {o} missing or elsewhere"));
                }
            }
        }
        if queued != self.orders.len() {
            e.push("orders and queues do not match".into());
        }
        for (id, o) in &self.orders {
            if *id != o.id || *id == 0 || *id >= self.next_order {
                e.push(format!("order {id}: id mismatch"));
            }
            match self.types.get(&o.building) {
                Some(t) => {
                    *used.entry((o.settlement, o.terrain)).or_default() += t.land_ha;
                    if o.months_left == 0 || o.months_left > t.months {
                        e.push(format!("order {id}: months left out of range"));
                    }
                    if t.terrains & o.terrain.bit() == 0 || !o.terrain.buildable() {
                        e.push(format!("order {id}: on invalid terrain"));
                    }
                }
                None => e.push(format!("order {id}: unknown type")),
            }
        }
        for ((s, t), l) in &self.land {
            if l.used_ha > l.total_ha {
                e.push(format!("land {s}/{t:?}: more used than available"));
            }
            if used.get(&(*s, *t)).copied().unwrap_or(0) != l.used_ha {
                e.push(format!("land {s}/{t:?}: used land does not match"));
            }
            if !t.buildable() {
                e.push(format!("land {s}/{t:?}: not buildable"));
            }
        }
        for (s, t) in used.keys() {
            if !self.land.contains_key(&(*s, *t)) {
                e.push(format!("land {s}/{t:?}: used without land"));
            }
        }
        for (id, s) in &self.settlements {
            if *id != s.id
                || *id == 0
                || s.polity == 0
                || s.polity == PolityRef::MAX
                || s.population > MAX_PEOPLE
            {
                e.push(format!("settlement {id}: id, polity or population invalid"));
            }
        }
        for (p, a) in &self.accounts {
            if !(0..=MAX_MONEY).contains(&a.funds) || a.goods.values().any(|n| *n > MAX_UNITS) {
                e.push(format!("account {p}: funds or goods out of range"));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &SettlementQuery) -> SettlementAnswer {
        match q {
            SettlementQuery::Settlement(s) => {
                SettlementAnswer::Settlements(self.view(*s).into_iter().collect())
            }
            SettlementQuery::Polity(p) => SettlementAnswer::Settlements(
                self.settlements
                    .values()
                    .filter(|s| s.polity == *p)
                    .filter_map(|s| self.view(s.id))
                    .collect(),
            ),
            SettlementQuery::Palette(s) => SettlementAnswer::Palette(self.palette(*s)),
            SettlementQuery::Check => SettlementAnswer::Check(self.check()),
        }
    }
}

/// Land of a new settlement in hectares (game rule, not measured).
pub const SETTLEMENT_LAND_HA: u64 = 500;

/// Land of a new settlement from the terrain of its map cells: the
/// `SETTLEMENT_LAND_HA` are split by the share of cells per terrain (largest
/// remainder). Shares on ocean and ice are lost. Without cells the game's
/// default applies: 300 ha plains, 100 ha hills, 100 ha forest.
pub fn land_from_cells(cells: &[(Terrain, u64)]) -> Vec<(Terrain, u64)> {
    let mut counts: BTreeMap<Terrain, u128> = BTreeMap::new();
    for (t, n) in cells {
        *counts.entry(*t).or_default() += u128::from(*n);
    }
    let total: u128 = counts.values().sum();
    if total == 0 {
        return vec![
            (Terrain::Plains, 300),
            (Terrain::Hills, 100),
            (Terrain::Forest, 100),
        ];
    }
    let land = u128::from(SETTLEMENT_LAND_HA);
    let mut shares: Vec<(Terrain, u128, u128)> = counts
        .iter()
        .map(|(t, n)| (*t, land * n / total, land * n % total))
        .collect();
    let mut left = land - shares.iter().map(|x| x.1).sum::<u128>();
    let mut order: Vec<usize> = (0..shares.len()).collect();
    order.sort_by(|a, b| shares[*b].2.cmp(&shares[*a].2).then(a.cmp(b)));
    for i in order {
        if left == 0 {
            break;
        }
        shares[i].1 += 1;
        left -= 1;
    }
    shares
        .into_iter()
        .filter(|(t, ha, _)| t.buildable() && *ha > 0)
        .map(|(t, ha, _)| (t, ha as u64))
        .collect()
}

/// Commodity ids of the seed fixture (match the `kod-market` seed fixture).
pub mod fixture_goods {
    use super::CommodityRef;
    /// Steel.
    pub const STEEL: CommodityRef = 3;
    /// Wood.
    pub const WOOD: CommodityRef = 5;
}

/// Seed catalogue (game test data, not historical figures): housing,
/// workshop, factory (from 1760), administration, school, hospital (from
/// 1750), market square and monument.
pub fn seed_catalogue() -> Vec<BuildingType> {
    use fixture_goods::{STEEL, WOOD};
    let t = |id,
             name: &str,
             category,
             cost,
             inputs: Vec<(CommodityRef, u64)>,
             months,
             land_ha,
             capacity,
             terrains,
             from_year| BuildingType {
        id,
        name: name.into(),
        category,
        cost,
        inputs,
        months,
        land_ha,
        capacity,
        terrains,
        from_year,
    };
    let dry = ALL_LAND & !Terrain::Marsh.bit();
    let flat =
        Terrain::Plains.bit() | Terrain::Hills.bit() | Terrain::Coast.bit() | Terrain::Desert.bit();
    vec![
        t(
            1,
            "Wohnhäuser",
            Category::Housing,
            2_000,
            vec![(WOOD, 200)],
            6,
            2,
            500,
            dry,
            -5000,
        ),
        t(
            2,
            "Werkstätten",
            Category::Industry,
            3_000,
            vec![(WOOD, 300)],
            6,
            3,
            150,
            dry,
            -5000,
        ),
        t(
            3,
            "Fabrik",
            Category::Industry,
            12_000,
            vec![(STEEL, 100), (WOOD, 100)],
            12,
            10,
            400,
            flat,
            1760,
        ),
        t(
            4,
            "Verwaltungsgebäude",
            Category::Administration,
            4_000,
            vec![(WOOD, 150)],
            8,
            1,
            200,
            flat,
            -3000,
        ),
        t(
            5,
            "Schule",
            Category::School,
            3_000,
            vec![(WOOD, 150)],
            6,
            1,
            300,
            dry,
            -500,
        ),
        t(
            6,
            "Krankenhaus",
            Category::Hospital,
            8_000,
            vec![(WOOD, 200), (STEEL, 20)],
            12,
            2,
            100,
            flat,
            1750,
        ),
        t(
            7,
            "Marktplatz",
            Category::Market,
            1_500,
            vec![],
            3,
            2,
            10_000,
            flat,
            -5000,
        ),
        t(
            8,
            "Monument",
            Category::Monument,
            20_000,
            vec![(WOOD, 500)],
            24,
            4,
            100,
            dry,
            -3000,
        ),
    ]
}

/// Seed fixture (game test data): the catalogue, polity 1 with a capital
/// (plains, hills, coast) and a river village (plains, marsh), polity 2 with
/// a mountain village; accounts, completed housing, a running build queue and
/// one month of population movement.
pub fn seed_fixture() -> SettlementState {
    use SettlementCommand as C;
    use fixture_goods::{STEEL, WOOD};
    let mut s = SettlementState::new();
    let run = |s: &mut SettlementState, c: C| {
        s.execute(&c).expect("seed command");
    };
    for t in seed_catalogue() {
        run(&mut s, C::AddBuildingType(t));
    }
    for (id, name, polity, region, population, land) in [
        (
            1,
            "Hauptstadt",
            1,
            1,
            25_000,
            vec![
                (Terrain::Plains, 400),
                (Terrain::Hills, 200),
                (Terrain::Coast, 100),
            ],
        ),
        (
            2,
            "Flussdorf",
            1,
            2,
            1_200,
            vec![(Terrain::Plains, 150), (Terrain::Marsh, 50)],
        ),
        (
            3,
            "Bergtal",
            2,
            3,
            800,
            vec![(Terrain::Mountains, 80), (Terrain::Forest, 60)],
        ),
    ] {
        run(
            &mut s,
            C::Found {
                id,
                name: name.into(),
                polity,
                region,
                population,
                land,
            },
        );
    }
    for (polity, funds, wood, steel) in [(1, 400_000, 20_000, 2_000), (2, 20_000, 3_000, 0)] {
        run(&mut s, C::SetFunds { polity, funds });
        run(
            &mut s,
            C::SetGoods {
                polity,
                commodity: WOOD,
                units: wood,
            },
        );
        if steel > 0 {
            run(
                &mut s,
                C::SetGoods {
                    polity,
                    commodity: STEEL,
                    units: steel,
                },
            );
        }
    }
    // Housing for 24,000 in the capital and 3,000 in the village.
    for _ in 0..4 {
        for (settlement, terrain) in [
            (1, Terrain::Plains),
            (1, Terrain::Hills),
            (1, Terrain::Plains),
            (1, Terrain::Coast),
        ] {
            run(
                &mut s,
                C::Build {
                    settlement,
                    building: 1,
                    terrain,
                },
            );
        }
    }
    for _ in 0..6 {
        run(
            &mut s,
            C::Build {
                settlement: 2,
                building: 1,
                terrain: Terrain::Plains,
            },
        );
    }
    run(
        &mut s,
        C::Build {
            settlement: 3,
            building: 1,
            terrain: Terrain::Forest,
        },
    );
    for _ in 0..36 {
        run(&mut s, C::AdvanceMonth);
    }
    // A running queue in the capital.
    for (building, terrain) in [
        (5, Terrain::Plains),
        (6, Terrain::Hills),
        (7, Terrain::Coast),
        (3, Terrain::Plains),
        (8, Terrain::Hills),
    ] {
        run(
            &mut s,
            C::Build {
                settlement: 1,
                building,
                terrain,
            },
        );
    }
    run(&mut s, C::AdvanceMonth);
    s
}

/// F-21 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct SettlementDomain;

impl Domain for SettlementDomain {
    const SCHEMA_ID: &'static str = "kod.settlement";
    const SCHEMA_VERSION: u32 = 2;
    type State = SettlementState;
    type Command = SettlementCommand;
    type Event = SettlementEvent;
    type Query = SettlementQuery;
    type Answer = SettlementAnswer;

    fn validate(
        state: &SettlementState,
        _actor: ActorId,
        c: &SettlementCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut SettlementState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &SettlementCommand,
        events: &mut Vec<SettlementEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &SettlementState, q: &SettlementQuery) -> SettlementAnswer {
        state.answer(q)
    }
    /// Version 1 (v0.14.0) did not track used goods: they are restored from
    /// completed buildings and open orders (demolished buildings are lost).
    fn migrate(from_version: u32, payload: &[u8]) -> Result<SettlementState, DecodeError> {
        if from_version != 1 {
            return Err(DecodeError::Invalid("no migration path for schema version"));
        }
        let mut dec = Decoder::new(payload);
        let state = SettlementState {
            period: dec.get()?,
            mode: dec.get()?,
            types: dec.get()?,
            settlements: dec.get()?,
            land: dec.get()?,
            buildings: dec.get()?,
            orders: dec.get()?,
            queues: dec.get()?,
            accounts: dec.get()?,
            ledger: dec.get()?,
            movements: dec.get()?,
            next_order: dec.get()?,
            mode_log: dec.get()?,
            consumed: BTreeMap::new(),
        };
        dec.finish()?;
        Ok(state.with_consumed_from_buildings())
    }
}

// --- canonical encoding --------------------------------------------------------------

fn bad_tag(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

struct_codec!(BuildingType {
    id,
    name,
    category,
    cost,
    inputs,
    months,
    land_ha,
    capacity,
    terrains,
    from_year
});
struct_codec!(Settlement {
    id,
    name,
    polity,
    region,
    founded,
    population
});
struct_codec!(Land { total_ha, used_ha });
struct_codec!(ConstructionOrder {
    id,
    settlement,
    building,
    terrain,
    months_left,
    paid,
    placed
});
struct_codec!(Account { funds, goods });
struct_codec!(Booking {
    period,
    polity,
    order,
    amount
});
struct_codec!(Movement {
    period,
    from,
    to,
    people
});
struct_codec!(SettlementState {
    period,
    mode,
    types,
    settlements,
    land,
    buildings,
    orders,
    queues,
    accounts,
    ledger,
    movements,
    next_order,
    mode_log,
    consumed
});

impl Encode for SettlementCommand {
    fn encode(&self, enc: &mut Encoder) {
        use SettlementCommand as C;
        match self {
            C::AddBuildingType(t) => {
                enc.put(&0u8);
                enc.put(t);
            }
            C::Found {
                id,
                name,
                polity,
                region,
                population,
                land,
            } => {
                enc.put(&1u8);
                enc.put(id);
                enc.put(name);
                enc.put(polity);
                enc.put(region);
                enc.put(population);
                enc.put(land);
            }
            C::AddLand {
                settlement,
                terrain,
                hectares,
            } => {
                enc.put(&2u8);
                enc.put(settlement);
                enc.put(terrain);
                enc.put(hectares);
            }
            C::SetPopulation {
                settlement,
                population,
            } => {
                enc.put(&3u8);
                enc.put(settlement);
                enc.put(population);
            }
            C::SetFunds { polity, funds } => {
                enc.put(&4u8);
                enc.put(polity);
                enc.put(funds);
            }
            C::SetGoods {
                polity,
                commodity,
                units,
            } => {
                enc.put(&5u8);
                enc.put(polity);
                enc.put(commodity);
                enc.put(units);
            }
            C::Build {
                settlement,
                building,
                terrain,
            } => {
                enc.put(&6u8);
                enc.put(settlement);
                enc.put(building);
                enc.put(terrain);
            }
            C::Cancel(o) => {
                enc.put(&7u8);
                enc.put(o);
            }
            C::Prioritise(o) => {
                enc.put(&8u8);
                enc.put(o);
            }
            C::Demolish {
                settlement,
                building,
                terrain,
            } => {
                enc.put(&9u8);
                enc.put(settlement);
                enc.put(building);
                enc.put(terrain);
            }
            C::AdvanceMonth => enc.put(&10u8),
            C::SetMode { mode, reason } => {
                enc.put(&11u8);
                enc.put(mode);
                enc.put(reason);
            }
            C::SetStart(p) => {
                enc.put(&12u8);
                enc.put(p);
            }
            C::SyncFunds { polity, source } => {
                enc.put(&13u8);
                enc.put(polity);
                enc.put(source);
            }
            C::SyncGoods {
                polity,
                commodity,
                source,
            } => {
                enc.put(&14u8);
                enc.put(polity);
                enc.put(commodity);
                enc.put(source);
            }
            C::Transfer { settlement, polity } => {
                enc.put(&15u8);
                enc.put(settlement);
                enc.put(polity);
            }
        }
    }
}

impl Decode for SettlementCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use SettlementCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::AddBuildingType(dec.get()?),
            1 => C::Found {
                id: dec.get()?,
                name: dec.get()?,
                polity: dec.get()?,
                region: dec.get()?,
                population: dec.get()?,
                land: dec.get()?,
            },
            2 => C::AddLand {
                settlement: dec.get()?,
                terrain: dec.get()?,
                hectares: dec.get()?,
            },
            3 => C::SetPopulation {
                settlement: dec.get()?,
                population: dec.get()?,
            },
            4 => C::SetFunds {
                polity: dec.get()?,
                funds: dec.get()?,
            },
            5 => C::SetGoods {
                polity: dec.get()?,
                commodity: dec.get()?,
                units: dec.get()?,
            },
            6 => C::Build {
                settlement: dec.get()?,
                building: dec.get()?,
                terrain: dec.get()?,
            },
            7 => C::Cancel(dec.get()?),
            8 => C::Prioritise(dec.get()?),
            9 => C::Demolish {
                settlement: dec.get()?,
                building: dec.get()?,
                terrain: dec.get()?,
            },
            10 => C::AdvanceMonth,
            11 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
            },
            12 => C::SetStart(dec.get()?),
            13 => C::SyncFunds {
                polity: dec.get()?,
                source: dec.get()?,
            },
            14 => C::SyncGoods {
                polity: dec.get()?,
                commodity: dec.get()?,
                source: dec.get()?,
            },
            15 => C::Transfer {
                settlement: dec.get()?,
                polity: dec.get()?,
            },
            _ => return Err(bad_tag("SettlementCommand", tag)),
        })
    }
}

impl Encode for SettlementEvent {
    fn encode(&self, enc: &mut Encoder) {
        use SettlementEvent as E;
        match self {
            E::BuildingType(b) => {
                enc.put(&0u8);
                enc.put(b);
            }
            E::Settlement(s) => {
                enc.put(&1u8);
                enc.put(s);
            }
            E::Account(p) => {
                enc.put(&2u8);
                enc.put(p);
            }
            E::Ordered(o) => {
                enc.put(&3u8);
                enc.put(o);
            }
            E::Cancelled(o, m) => {
                enc.put(&4u8);
                enc.put(o);
                enc.put(m);
            }
            E::Completed(o, s, b) => {
                enc.put(&5u8);
                enc.put(o);
                enc.put(s);
                enc.put(b);
            }
            E::Demolished(s, b) => {
                enc.put(&6u8);
                enc.put(s);
                enc.put(b);
            }
            E::Moved(a, b, n) => {
                enc.put(&7u8);
                enc.put(a);
                enc.put(b);
                enc.put(n);
            }
            E::Month(p) => {
                enc.put(&8u8);
                enc.put(p);
            }
            E::Mode(m) => {
                enc.put(&9u8);
                enc.put(m);
            }
        }
    }
}

impl Decode for SettlementEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use SettlementEvent as E;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => E::BuildingType(dec.get()?),
            1 => E::Settlement(dec.get()?),
            2 => E::Account(dec.get()?),
            3 => E::Ordered(dec.get()?),
            4 => E::Cancelled(dec.get()?, dec.get()?),
            5 => E::Completed(dec.get()?, dec.get()?, dec.get()?),
            6 => E::Demolished(dec.get()?, dec.get()?),
            7 => E::Moved(dec.get()?, dec.get()?, dec.get()?),
            8 => E::Month(dec.get()?),
            9 => E::Mode(dec.get()?),
            _ => return Err(bad_tag("SettlementEvent", tag)),
        })
    }
}
