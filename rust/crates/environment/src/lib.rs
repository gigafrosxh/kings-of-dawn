//! F-25 environment, climate and agriculture (#35).
//!
//! - **ClimateCell** ([`Region`]): a region with a [`Climate`] (monthly
//!   normals of temperature and precipitation), land, crops, soil, water,
//!   forest and pollution.
//! - **Weather** is generated deterministically from the seed of the year
//!   ([`weather`]): a wetness and a temperature anomaly of the year plus a
//!   monthly swing. The same seed always gives the same weather.
//! - **Soil moisture** follows precipitation and evaporation month by month.
//!   In the growing months (April to September) dry soil stresses the crops;
//!   irrigation lifts the moisture of the irrigated share as far as the water
//!   reserve allows.
//! - **Crop** and **harvest**: the potential harvest is area × yield of the
//!   crop × soil fertility × fertiliser bonus × pending losses; the harvest is
//!   the potential × the weather factor of the growing season × losses from
//!   disasters. Every month of the year carries a harvest forecast (the chart
//!   of the panel). [`EnvironmentState::monthly_supply`] gives the harvest per
//!   market good and month: a harvest shock lowers the market supply.
//! - **Forecast with uncertainty**: the forecast for the coming year has a
//!   spread from the variability of the climate, narrowed by irrigation and
//!   wider before weather services existed ([`METEOROLOGY_SINCE`]).
//! - **Soil fertility** moves each year towards a target: crop rotation
//!   raises it, heavy fertiliser and too little forest (erosion) lower it.
//! - **WaterBalance**: the water reserve of a region fills with precipitation,
//!   drains into the rivers and feeds irrigation up to its capacity;
//!   reservoirs add capacity.
//! - **Forest**: logging (never in protected forest), planting and slow
//!   natural regrowth on free land; wildfire burns forest.
//! - **Deposits** (coal, iron ore, copper, oil, gas) lose their yearly
//!   extraction and are exhausted at zero: resources run out.
//! - **Pollution**: emissions are a model from the burning of the extracted
//!   fuels and from logging (game factors, never historical measurements);
//!   filters lower them. Air pollution follows the emissions, water pollution
//!   the fertiliser. Cumulative emissions warm the climate of the model.
//! - **Disaster**: droughts and floods follow from the weather; storms,
//!   pests and wildfires strike by seeded chance in realism. In sandbox a
//!   disaster may be triggered by hand (logged); it hits the next harvest.
//! - **Realism** follows game epoch thresholds (crops, fertiliser, crop
//!   rotation, reservoirs, filters, extraction of each resource).
//!
//! All constants are game constants, not historical data. Stable tags (C ABI
//! and saves): climates 0..=4, crops 0..=5, resources 0..=4, disasters 0..=4,
//! goods 0..=1, modes 0..=1.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Region identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(pub u32);

/// Deposit identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepositId(pub u32);

/// Disaster identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DisasterId(pub u32);

/// Game year.
pub type Year = i32;

/// Longest name or reason, in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Valid years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Most regions or deposits.
pub const MAX_ENTITIES: usize = 1000;
/// Largest area of a region, hectares.
pub const MAX_AREA: u64 = 1_000_000_000;
/// Largest amount (water in thousand m³, reserves and extraction in kt).
pub const MAX_AMOUNT: u64 = 1_000_000_000_000;
/// Most yearly records and disasters kept.
pub const MAX_HISTORY: usize = 500;
/// Most log entries kept.
pub const MAX_LOG: usize = 500;
/// Months of a year.
pub const MONTHS: usize = 12;
/// Growing months (April to September, 0-based).
pub const GROWING: std::ops::RangeInclusive<usize> = 3..=8;
/// Weather factor (‰) of a growing month at exactly its normal temperature.
pub const WARMTH_BEST: u64 = 1000;
/// Moisture (‰) below which crops suffer.
pub const STRESS_MOISTURE: u64 = 400;
/// Moisture (‰) irrigation aims at.
pub const IRRIGATION_TARGET: u64 = 600;
/// A weather factor (‰) below this is a drought.
pub const DROUGHT_BELOW: u64 = 750;
/// A harvest below this share (‰) of its potential is a harvest shock.
pub const SHOCK_BELOW: u64 = 800;
/// Most yield bonus of full fertiliser, ‰.
pub const FERTILISER_BONUS: u64 = 400;
/// Wildfire, storm and pest chances per region and year, ‰.
pub const STORM_CHANCE: u64 = 30;
/// Pest chance per region and year, ‰.
pub const PEST_CHANCE: u64 = 15;
/// Wildfire chance per region and year, ‰ (tripled in a drought).
pub const FIRE_CHANCE: u64 = 20;
/// Cumulative emissions (kt) per tenth of a degree of warming (model).
pub const KT_PER_WARMING: u64 = 100_000;
/// Emissions of logging, kt per thousand hectares (model).
pub const LOGGING_KT_PER_1000HA: u64 = 20;

/// First year of fertiliser in realism (game threshold).
pub const FERTILISER_SINCE: Year = 1913;
/// First year of systematic crop rotation in realism (game threshold).
pub const ROTATION_SINCE: Year = 1730;
/// First year of reservoirs in realism (game threshold).
pub const RESERVOIR_SINCE: Year = 1900;
/// First year of emission filters in realism (game threshold).
pub const FILTERS_SINCE: Year = 1960;
/// Weather services narrow the forecast from this year (game threshold).
pub const METEOROLOGY_SINCE: Year = 1850;
/// Emissions are measured from this year; before, the panel calls them a
/// model estimate (game threshold).
pub const MEASURED_SINCE: Year = 1958;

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
            /// Stable tag.
            pub fn tag(self) -> u8 { self as u8 }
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

/// Codec for enums whose variants all have named fields (or none).
macro_rules! variant_codec {
    ($name:ident { $($n:literal => $v:ident { $($f:ident),* }),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, enc: &mut Encoder) {
                match self {
                    $(Self::$v { $($f),* } => {
                        enc.put(&($n as u8));
                        $(enc.put($f);)*
                    })+
                }
            }
        }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                let tag: u8 = dec.get()?;
                Ok(match tag {
                    $($n => Self::$v { $($f: dec.get()?),* },)+
                    t => return Err(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(t) }),
                })
            }
        }
    };
}

macro_rules! id_codec {
    ($($t:ident),+) => {$(
        impl Encode for $t {
            fn encode(&self, enc: &mut Encoder) { enc.put(&self.0); }
        }
        impl Decode for $t {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Self(dec.get()?)) }
        }
    )+};
}
id_codec!(RegionId, DepositId, DisasterId);

tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch thresholds; overrides refused.
        Realism = 0,
        /// Free play; overrides logged.
        Sandbox = 1,
    }
);

tagged_enum!(
    /// Climate of a region (game normals, not station data).
    Climate {
        /// Mild and wet all year.
        Oceanic = 0,
        /// Cold winters, warm and moderately wet summers.
        Continental = 1,
        /// Wet winters, hot and dry summers.
        Mediterranean = 2,
        /// Cold, wet mountains.
        Alpine = 3,
        /// Hot and dry.
        Arid = 4,
    }
);

impl Climate {
    /// Normal temperature of a month (0-based), tenths of a degree Celsius.
    pub fn temperature(self, month: usize) -> i32 {
        const T: [[i32; MONTHS]; 5] = [
            [30, 40, 70, 100, 130, 160, 180, 180, 150, 110, 70, 40],
            [-20, 0, 50, 100, 150, 180, 200, 195, 155, 100, 45, 0],
            [90, 100, 130, 150, 190, 230, 260, 260, 220, 180, 130, 100],
            [-40, -25, 10, 55, 100, 135, 155, 150, 115, 65, 10, -30],
            [120, 140, 180, 220, 270, 310, 330, 330, 300, 250, 180, 130],
        ];
        T[self as usize][month % MONTHS]
    }

    /// Normal precipitation of a month (0-based), millimetres.
    pub fn precipitation(self, month: usize) -> u64 {
        const P: [[u64; MONTHS]; 5] = [
            [80, 60, 65, 55, 60, 65, 70, 75, 70, 85, 90, 90],
            [40, 40, 45, 60, 80, 95, 100, 90, 65, 50, 50, 45],
            [90, 80, 70, 55, 35, 15, 5, 10, 40, 80, 100, 100],
            [70, 70, 85, 100, 125, 150, 160, 150, 110, 90, 90, 80],
            [15, 12, 10, 5, 3, 1, 0, 1, 2, 5, 10, 15],
        ];
        P[self as usize][month % MONTHS]
    }

    /// Variability of the harvest (spread of the forecast, ‰).
    pub fn variability(self) -> u64 {
        match self {
            Self::Oceanic => 120,
            Self::Continental => 180,
            Self::Mediterranean => 220,
            Self::Alpine => 150,
            Self::Arid => 350,
        }
    }

    /// Base drought risk (‰).
    pub fn drought_base(self) -> u64 {
        match self {
            Self::Oceanic => 60,
            Self::Continental => 140,
            Self::Mediterranean => 260,
            Self::Alpine => 70,
            Self::Arid => 520,
        }
    }
}

tagged_enum!(
    /// A crop.
    CropKind {
        /// Wheat (grain).
        Wheat = 0,
        /// Rye (grain).
        Rye = 1,
        /// Barley (grain).
        Barley = 2,
        /// Potatoes.
        Potato = 3,
        /// Maize (grain).
        Maize = 4,
        /// Sugar beet.
        SugarBeet = 5,
    }
);

impl CropKind {
    /// Yield per hectare at full fertility and normal weather, kg (game
    /// constant).
    pub fn yield_kg(self) -> u64 {
        match self {
            Self::Wheat => 1_700,
            Self::Rye => 1_500,
            Self::Barley => 1_600,
            Self::Potato => 12_000,
            Self::Maize => 2_000,
            Self::SugarBeet => 25_000,
        }
    }

    /// First year the crop may be planted in realism (game threshold).
    pub fn since(self) -> Year {
        match self {
            Self::Wheat | Self::Rye | Self::Barley => *YEAR_RANGE.start(),
            Self::Maize => 1550,
            Self::Potato => 1570,
            Self::SugarBeet => 1802,
        }
    }

    /// Market good of the crop (sugar beet goes to industry).
    pub fn good(self) -> Option<Good> {
        match self {
            Self::Wheat | Self::Rye | Self::Barley | Self::Maize => Some(Good::Grain),
            Self::Potato => Some(Good::Potatoes),
            Self::SugarBeet => None,
        }
    }
}

tagged_enum!(
    /// Market good of the harvest.
    Good {
        /// Grain (wheat, rye, barley, maize).
        Grain = 0,
        /// Potatoes.
        Potatoes = 1,
    }
);

tagged_enum!(
    /// An exhaustible resource.
    ResourceKind {
        /// Coal.
        Coal = 0,
        /// Iron ore.
        IronOre = 1,
        /// Copper.
        Copper = 2,
        /// Crude oil.
        Oil = 3,
        /// Natural gas.
        Gas = 4,
    }
);

impl ResourceKind {
    /// First year of extraction in realism (game threshold).
    pub fn since(self) -> Year {
        match self {
            Self::IronOre | Self::Copper => *YEAR_RANGE.start(),
            Self::Coal => 1750,
            Self::Oil => 1859,
            Self::Gas => 1900,
        }
    }

    /// Emissions of burning one kt, kt (model factor; ores emit none here).
    pub fn emission_factor_permille(self) -> u64 {
        match self {
            Self::Coal => 2_400,
            Self::Oil => 3_100,
            Self::Gas => 2_000,
            Self::IronOre | Self::Copper => 0,
        }
    }
}

tagged_enum!(
    /// Kind of natural disaster.
    DisasterKind {
        /// Drought.
        Drought = 0,
        /// Flood.
        Flood = 1,
        /// Storm.
        Storm = 2,
        /// Wildfire.
        Wildfire = 3,
        /// Pests.
        Pest = 4,
    }
);

/// A crop on a region's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crop {
    /// Kind.
    pub kind: CropKind,
    /// Area, hectares.
    pub area: u64,
    /// Harvest of the last year, tonnes.
    pub harvest: u64,
}

/// Weather and state of one month of the last simulated year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Month {
    /// Temperature, tenths of a degree Celsius.
    pub temperature: i32,
    /// Precipitation, mm.
    pub precipitation: u64,
    /// Soil moisture at month end, ‰.
    pub moisture: u16,
    /// Water reserve at month end, thousand m³.
    pub water: u64,
    /// Harvest forecast at month end, tonnes.
    pub forecast: u64,
}

/// A region (climate cell).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Id.
    pub id: RegionId,
    /// Name.
    pub name: String,
    /// Climate.
    pub climate: Climate,
    /// Land area, hectares.
    pub area: u64,
    /// Crops.
    pub crops: Vec<Crop>,
    /// Soil fertility, ‰.
    pub fertility: u16,
    /// Soil moisture, ‰.
    pub moisture: u16,
    /// Water reserve, thousand m³.
    pub water: u64,
    /// Capacity of the water reserve, thousand m³.
    pub capacity: u64,
    /// Irrigated share of the fields, ‰.
    pub irrigation: u16,
    /// Fertiliser level, ‰ of full use.
    pub fertiliser: u16,
    /// Crop rotation practised.
    pub rotation: bool,
    /// Forest, hectares.
    pub forest: u64,
    /// Logging per year, hectares.
    pub logging: u64,
    /// Planting per year, hectares.
    pub planting: u64,
    /// Protected share of the forest, ‰.
    pub protected: u16,
    /// Emission filters fitted.
    pub filters: bool,
    /// Air pollution, ‰.
    pub air: u16,
    /// Water pollution, ‰.
    pub water_pollution: u16,
    /// Loss of the next harvest from triggered disasters, ‰.
    pub pending_loss: u16,
    /// Harvest of the last year, tonnes.
    pub harvest: u64,
    /// Potential of the last year's harvest, tonnes.
    pub potential: u64,
    /// Weather factor of the last growing season, ‰.
    pub weather: u16,
    /// Emissions of the last year, kt (model).
    pub emissions: u64,
    /// Months of the last simulated year (empty before the first).
    pub months: Vec<Month>,
}

impl Region {
    /// Hectares under crops.
    pub fn cropland(&self) -> u64 {
        self.crops.iter().map(|c| c.area).sum()
    }

    /// Land neither cropped nor forested.
    pub fn free(&self) -> u64 {
        self.area
            .saturating_sub(self.cropland())
            .saturating_sub(self.forest)
    }

    /// Forest that may be logged.
    pub fn unprotected(&self) -> u64 {
        mul_permille(self.forest, 1000 - u64::from(self.protected.min(1000)))
    }

    /// Water reserve, ‰ of capacity.
    pub fn water_share(&self) -> u16 {
        ratio(self.water, self.capacity) as u16
    }

    /// Potential harvest of one crop, tonnes.
    pub fn crop_potential(&self, c: &Crop) -> u64 {
        let base = u128::from(c.area) * u128::from(c.kind.yield_kg()) / 1000;
        let bonus =
            1000 + u128::from(self.fertiliser.min(1000)) * u128::from(FERTILISER_BONUS) / 1000;
        (base * u128::from(self.fertility.min(1000)) / 1000 * bonus / 1000
            * u128::from(1000 - self.pending_loss.min(1000))
            / 1000) as u64
    }

    /// Potential harvest of all crops, tonnes.
    pub fn potential_now(&self) -> u64 {
        self.crops.iter().map(|c| self.crop_potential(c)).sum()
    }

    /// Spread of the forecast (‰) in `year`.
    pub fn spread(&self, year: Year) -> u64 {
        let base = mul_permille(
            self.climate.variability(),
            1000 - u64::from(self.irrigation.min(1000)) * 6 / 10,
        );
        if year < METEOROLOGY_SINCE {
            base + 100
        } else {
            base
        }
    }

    /// Harvest forecast for the coming year, tonnes: the potential with the
    /// expected weather of the climate and the moisture carried over.
    pub fn forecast(&self) -> u64 {
        let expected = 1000 - self.climate.variability() / 2;
        let carry = if u64::from(self.moisture) < STRESS_MOISTURE {
            600 + u64::from(self.moisture)
        } else {
            1000
        };
        mul_permille(mul_permille(self.potential_now(), expected), carry)
    }

    /// Drought risk, ‰.
    pub fn drought_risk(&self) -> u16 {
        let m = 1500 - u64::from(self.moisture.min(1000));
        let w = 1500 - u64::from(self.water_share());
        let irr = 1000 - u64::from(self.irrigation.min(1000)) / 2;
        (self.climate.drought_base() * m / 1000 * w / 1000 * irr / 1000).min(1000) as u16
    }
}

/// An exhaustible deposit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deposit {
    /// Id.
    pub id: DepositId,
    /// Region.
    pub region: RegionId,
    /// Name.
    pub name: String,
    /// Resource.
    pub kind: ResourceKind,
    /// Remaining reserve, kt.
    pub reserve: u64,
    /// Reserve when discovered, kt.
    pub initial: u64,
    /// Extraction per year, kt.
    pub extraction: u64,
    /// Extracted in the last year, kt.
    pub extracted: u64,
    /// Year of exhaustion.
    pub exhausted: Option<Year>,
}

impl Deposit {
    /// Years the reserve lasts at the current extraction (`None`: no
    /// extraction).
    pub fn years_left(&self) -> Option<u64> {
        if self.extraction == 0 {
            None
        } else {
            Some(self.reserve.div_ceil(self.extraction))
        }
    }
}

/// A natural disaster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disaster {
    /// Id.
    pub id: DisasterId,
    /// Region.
    pub region: RegionId,
    /// Kind.
    pub kind: DisasterKind,
    /// Year.
    pub year: Year,
    /// Harvest loss, ‰.
    pub loss: u16,
    /// Triggered by hand (sandbox).
    pub manual: bool,
}

/// National record of a simulated year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Year.
    pub year: Year,
    /// Harvest, tonnes.
    pub harvest: u64,
    /// Potential harvest, tonnes.
    pub potential: u64,
    /// Weather factor (area-weighted), ‰.
    pub weather: u16,
    /// Emissions, kt (model).
    pub emissions: u64,
    /// Forest, hectares.
    pub forest: u64,
    /// Water reserve, ‰ of capacity.
    pub water: u16,
    /// Soil fertility (area-weighted), ‰.
    pub fertility: u16,
    /// Warming of the model, tenths of a degree.
    pub warming: i32,
    /// Disasters of the year.
    pub disasters: u32,
}

/// Logged sandbox override or mode change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Year.
    pub year: Year,
    /// What happened.
    pub text: String,
}

/// National indicators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Indicators {
    /// Harvest of the last year, tonnes.
    pub harvest: u64,
    /// Forecast for the coming year, tonnes.
    pub forecast: u64,
    /// Lower bound of the forecast, tonnes.
    pub forecast_low: u64,
    /// Upper bound of the forecast, tonnes.
    pub forecast_high: u64,
    /// Soil moisture (weighted by cropland), ‰.
    pub moisture: u16,
    /// Water reserve, ‰ of capacity.
    pub water: u16,
    /// Drought risk (weighted by cropland), ‰.
    pub drought_risk: u16,
    /// Emissions of the last year, kt (model).
    pub emissions: u64,
    /// Air pollution (weighted by area), ‰.
    pub air: u16,
    /// Water pollution (weighted by area), ‰.
    pub water_pollution: u16,
    /// Forest, hectares.
    pub forest: u64,
    /// Forest, ‰ of the land.
    pub forest_share: u16,
    /// Protected forest, ‰ of the forest.
    pub protected: u16,
    /// Soil fertility (weighted by cropland), ‰.
    pub fertility: u16,
    /// Cropland, hectares.
    pub cropland: u64,
    /// Deposits still extracted or extractable.
    pub deposits: u32,
    /// Exhausted deposits.
    pub exhausted: u32,
}

/// Whole state of the environment domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentState {
    /// Current year.
    pub year: Year,
    /// Rule set.
    pub mode: Mode,
    /// Regions.
    pub regions: BTreeMap<RegionId, Region>,
    /// Deposits.
    pub deposits: BTreeMap<DepositId, Deposit>,
    /// Disasters, oldest first.
    pub disasters: Vec<Disaster>,
    /// Cumulative emissions, kt (model).
    pub cumulative: u64,
    /// Warming of the model, tenths of a degree.
    pub warming: i32,
    /// Yearly records, oldest first.
    pub history: Vec<Record>,
    /// Sandbox overrides and mode changes.
    pub log: Vec<LogEntry>,
    /// Next region id.
    pub next_region: u32,
    /// Next deposit id.
    pub next_deposit: u32,
    /// Next disaster id.
    pub next_disaster: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentCommand {
    /// Switch realism or sandbox (logged).
    SetMode {
        /// New mode.
        mode: Mode,
    },
    /// Add a region (setup).
    AddRegion {
        /// Name.
        name: String,
        /// Climate.
        climate: Climate,
        /// Land area, hectares.
        area: u64,
        /// Forest, hectares.
        forest: u64,
        /// Soil fertility, ‰.
        fertility: u16,
        /// Capacity of the water reserve, thousand m³ (starts 80 % full).
        capacity: u64,
    },
    /// Plant a crop on `area` hectares (0 removes it).
    SetCrop {
        /// Region.
        region: RegionId,
        /// Crop.
        kind: CropKind,
        /// Area, hectares.
        area: u64,
    },
    /// Set the irrigated share of the fields.
    SetIrrigation {
        /// Region.
        region: RegionId,
        /// Share, ‰.
        share: u16,
    },
    /// Set the fertiliser level.
    SetFertiliser {
        /// Region.
        region: RegionId,
        /// Level, ‰.
        level: u16,
    },
    /// Practise crop rotation or not.
    SetRotation {
        /// Region.
        region: RegionId,
        /// On.
        on: bool,
    },
    /// Set the logging per year (never more than the unprotected forest).
    SetLogging {
        /// Region.
        region: RegionId,
        /// Hectares per year.
        hectares: u64,
    },
    /// Set the planting per year.
    SetPlanting {
        /// Region.
        region: RegionId,
        /// Hectares per year.
        hectares: u64,
    },
    /// Set the protected share of the forest (logging is cut to the rest).
    SetProtected {
        /// Region.
        region: RegionId,
        /// Share, ‰.
        share: u16,
    },
    /// Fit or remove emission filters.
    SetFilters {
        /// Region.
        region: RegionId,
        /// On.
        on: bool,
    },
    /// Build a reservoir (adds capacity).
    BuildReservoir {
        /// Region.
        region: RegionId,
        /// Capacity, thousand m³.
        capacity: u64,
    },
    /// Add a deposit (setup).
    AddDeposit {
        /// Region.
        region: RegionId,
        /// Name.
        name: String,
        /// Resource.
        kind: ResourceKind,
        /// Reserve, kt.
        reserve: u64,
        /// Extraction per year, kt.
        extraction: u64,
    },
    /// Set the extraction per year of a deposit.
    SetExtraction {
        /// Deposit.
        deposit: DepositId,
        /// Kt per year.
        extraction: u64,
    },
    /// Trigger a disaster (sandbox, logged); it hits the next harvest.
    TriggerDisaster {
        /// Region.
        region: RegionId,
        /// Kind.
        kind: DisasterKind,
        /// Harvest loss, ‰ (1..=1000).
        loss: u16,
        /// Reason for the log.
        reason: String,
    },
    /// Simulate one year with a seed.
    AdvanceYear {
        /// Seed of the year.
        seed: u64,
    },
    /// Move to a later year without simulating the years between.
    SyncYear {
        /// The later year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentEvent {
    /// Mode changed.
    ModeChanged {
        /// New mode.
        mode: Mode,
    },
    /// A region changed.
    RegionChanged {
        /// Region.
        region: RegionId,
    },
    /// A deposit was added or changed.
    DepositChanged {
        /// Deposit.
        deposit: DepositId,
    },
    /// A deposit ran out.
    DepositExhausted {
        /// Deposit.
        deposit: DepositId,
    },
    /// A disaster struck.
    DisasterStruck {
        /// Disaster.
        disaster: DisasterId,
    },
    /// A harvest fell below [`SHOCK_BELOW`] of its potential.
    HarvestShock {
        /// Region.
        region: RegionId,
        /// Harvest against potential, ‰.
        share: u16,
    },
    /// Logging found no unprotected forest left.
    ForestDepleted {
        /// Region.
        region: RegionId,
    },
    /// The water reserve fell below a tenth of its capacity.
    WaterDepleted {
        /// Region.
        region: RegionId,
    },
    /// A year was simulated.
    YearSimulated {
        /// The new year.
        year: Year,
    },
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentQuery {
    /// National indicators.
    Indicators,
    /// Market supply per month of a good from the last harvest.
    MonthlySupply {
        /// Good.
        good: Good,
    },
    /// Invariants.
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentAnswer {
    /// Indicators.
    Indicators(Indicators),
    /// Tonnes per month.
    MonthlySupply(u64),
    /// Broken invariants; empty if consistent.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}
fn conflict(msg: &str) -> CommandError {
    CommandError::Conflict(msg.into())
}
fn unknown(msg: &str) -> CommandError {
    CommandError::UnknownTarget(msg.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.chars().any(char::is_control) {
        return Err(invalid(
            "text must be 1..=120 bytes without control characters",
        ));
    }
    Ok(())
}

fn ratio(have: u64, need: u64) -> u64 {
    if need == 0 {
        0
    } else {
        (u128::from(have) * 1000 / u128::from(need)).min(1000) as u64
    }
}

fn mul_permille(x: u64, p: u64) -> u64 {
    (u128::from(x) * u128::from(p) / 1000) as u64
}

/// Crop stress factor (‰) at an effective soil moisture (‰).
pub fn stress(moisture: u64) -> u64 {
    if moisture >= STRESS_MOISTURE {
        1000
    } else {
        300 + moisture * 700 / STRESS_MOISTURE
    }
}

/// Evaporation of a month at a temperature (tenths °C), mm.
pub fn evaporation(temperature: i32) -> u64 {
    15 + (temperature.max(0) as u64) * 4 / 10
}

/// Weather of a year for a climate: twelve months of temperature (tenths
/// °C) and precipitation (mm), drawn from `rng`. A wetness of the year
/// (65–135 % of normal), a temperature anomaly (±1.5 °C plus the model's
/// warming) and a monthly swing. Deterministic in the generator's seed.
pub fn weather(rng: &mut DetRng, climate: Climate, warming: i32) -> Vec<(i32, u64)> {
    let wet = 650 + rng.below(701);
    let anomaly = rng.below(31) as i32 - 15 + warming;
    (0..MONTHS)
        .map(|m| {
            let t = climate.temperature(m) + anomaly + rng.below(21) as i32 - 10;
            let p = climate.precipitation(m) * wet / 1000 * (700 + rng.below(601)) / 1000;
            (t, p)
        })
        .collect()
}

impl EnvironmentState {
    /// Empty state in `year` (realism, no regions).
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            regions: BTreeMap::new(),
            deposits: BTreeMap::new(),
            disasters: Vec::new(),
            cumulative: 0,
            warming: 0,
            history: Vec::new(),
            log: Vec::new(),
            next_region: 1,
            next_deposit: 1,
            next_disaster: 1,
        }
    }

    fn weighted(&self, f: impl Fn(&Region) -> u64, w: impl Fn(&Region) -> u64) -> u16 {
        let total: u64 = self.regions.values().map(&w).sum();
        if total == 0 {
            return 0;
        }
        (self
            .regions
            .values()
            .map(|r| u128::from(f(r)) * u128::from(w(r)))
            .sum::<u128>()
            / u128::from(total)) as u16
    }

    /// Harvest of the last year of a market good, tonnes.
    pub fn harvest_of(&self, good: Good) -> u64 {
        self.regions
            .values()
            .flat_map(|r| r.crops.iter())
            .filter(|c| c.kind.good() == Some(good))
            .map(|c| c.harvest)
            .sum()
    }

    /// Market supply per month of a good from the last harvest, tonnes.
    pub fn monthly_supply(&self, good: Good) -> u64 {
        self.harvest_of(good) / MONTHS as u64
    }

    /// Spread of the national forecast (‰), weighted by cropland.
    pub fn spread(&self) -> u16 {
        let year = self.year;
        self.weighted(|r| r.spread(year), Region::cropland)
    }

    /// National indicators.
    pub fn indicators(&self) -> Indicators {
        let forecast: u64 = self.regions.values().map(Region::forecast).sum();
        let spread = u64::from(self.spread());
        let area: u64 = self.regions.values().map(|r| r.area).sum();
        let forest: u64 = self.regions.values().map(|r| r.forest).sum();
        let protected: u64 = self
            .regions
            .values()
            .map(|r| mul_permille(r.forest, u64::from(r.protected)))
            .sum();
        let water: u64 = self.regions.values().map(|r| r.water).sum();
        let capacity: u64 = self.regions.values().map(|r| r.capacity).sum();
        Indicators {
            harvest: self.regions.values().map(|r| r.harvest).sum(),
            forecast,
            forecast_low: mul_permille(forecast, 1000 - spread.min(1000)),
            forecast_high: mul_permille(forecast, 1000 + spread),
            moisture: self.weighted(|r| u64::from(r.moisture), Region::cropland),
            water: ratio(water, capacity) as u16,
            drought_risk: self.weighted(|r| u64::from(r.drought_risk()), Region::cropland),
            emissions: self.regions.values().map(|r| r.emissions).sum(),
            air: self.weighted(|r| u64::from(r.air), |r| r.area),
            water_pollution: self.weighted(|r| u64::from(r.water_pollution), |r| r.area),
            forest,
            forest_share: ratio(forest, area) as u16,
            protected: ratio(protected, forest) as u16,
            fertility: self.weighted(|r| u64::from(r.fertility), Region::cropland),
            cropland: self.regions.values().map(Region::cropland).sum(),
            deposits: self
                .deposits
                .values()
                .filter(|d| d.exhausted.is_none())
                .count() as u32,
            exhausted: self
                .deposits
                .values()
                .filter(|d| d.exhausted.is_some())
                .count() as u32,
        }
    }

    fn region(&self, id: RegionId) -> Result<&Region, CommandError> {
        self.regions.get(&id).ok_or_else(|| unknown("region"))
    }

    fn realism_from(&self, since: Year, what: &str) -> Result<(), CommandError> {
        if self.mode == Mode::Realism && self.year < since {
            Err(conflict(&format!("{what} not yet available in this epoch")))
        } else {
            Ok(())
        }
    }

    fn note(&mut self, text: String) {
        self.log.push(LogEntry {
            year: self.year,
            text,
        });
        if self.log.len() > MAX_LOG {
            let drop = self.log.len() - MAX_LOG;
            self.log.drain(..drop);
        }
    }

    /// Validate a command.
    pub fn validate(&self, c: &EnvironmentCommand) -> Result<(), CommandError> {
        use EnvironmentCommand as C;
        match c {
            C::SetMode { mode } => {
                if *mode == self.mode {
                    return Err(conflict("mode already set"));
                }
                Ok(())
            }
            C::AddRegion {
                name,
                area,
                forest,
                fertility,
                capacity,
                ..
            } => {
                check_text(name)?;
                if self.regions.len() >= MAX_ENTITIES {
                    return Err(conflict("too many regions"));
                }
                if self.regions.values().any(|r| r.name == *name) {
                    return Err(conflict("region name taken"));
                }
                if *area == 0 || *area > MAX_AREA {
                    return Err(invalid("area must be 1..=1 000 000 000 ha"));
                }
                if forest > area {
                    return Err(invalid("forest exceeds the area"));
                }
                if *fertility > 1000 {
                    return Err(invalid("fertility must be 0..=1000"));
                }
                if *capacity == 0 || *capacity > MAX_AMOUNT {
                    return Err(invalid("capacity must be positive"));
                }
                Ok(())
            }
            C::SetCrop { region, kind, area } => {
                let r = self.region(*region)?;
                if *area > 0 {
                    self.realism_from(kind.since(), "crop")?;
                }
                let others: u64 = r
                    .crops
                    .iter()
                    .filter(|c| c.kind != *kind)
                    .map(|c| c.area)
                    .sum();
                if others.saturating_add(*area).saturating_add(r.forest) > r.area {
                    return Err(conflict("no free land for the crop"));
                }
                if *area
                    == r.crops
                        .iter()
                        .find(|c| c.kind == *kind)
                        .map_or(0, |c| c.area)
                {
                    return Err(conflict("crop unchanged"));
                }
                Ok(())
            }
            C::SetIrrigation { region, share } => {
                let r = self.region(*region)?;
                if *share > 1000 {
                    return Err(invalid("share must be 0..=1000"));
                }
                if *share == r.irrigation {
                    return Err(conflict("irrigation unchanged"));
                }
                Ok(())
            }
            C::SetFertiliser { region, level } => {
                let r = self.region(*region)?;
                if *level > 1000 {
                    return Err(invalid("level must be 0..=1000"));
                }
                if *level > 0 {
                    self.realism_from(FERTILISER_SINCE, "fertiliser")?;
                }
                if *level == r.fertiliser {
                    return Err(conflict("fertiliser unchanged"));
                }
                Ok(())
            }
            C::SetRotation { region, on } => {
                let r = self.region(*region)?;
                if *on {
                    self.realism_from(ROTATION_SINCE, "crop rotation")?;
                }
                if *on == r.rotation {
                    return Err(conflict("rotation unchanged"));
                }
                Ok(())
            }
            C::SetLogging { region, hectares } => {
                let r = self.region(*region)?;
                if *hectares > r.unprotected() {
                    return Err(conflict("logging exceeds the unprotected forest"));
                }
                if *hectares == r.logging {
                    return Err(conflict("logging unchanged"));
                }
                Ok(())
            }
            C::SetPlanting { region, hectares } => {
                let r = self.region(*region)?;
                if *hectares > r.area {
                    return Err(invalid("planting exceeds the area"));
                }
                if *hectares == r.planting {
                    return Err(conflict("planting unchanged"));
                }
                Ok(())
            }
            C::SetProtected { region, share } => {
                let r = self.region(*region)?;
                if *share > 1000 {
                    return Err(invalid("share must be 0..=1000"));
                }
                if *share == r.protected {
                    return Err(conflict("protection unchanged"));
                }
                Ok(())
            }
            C::SetFilters { region, on } => {
                let r = self.region(*region)?;
                if *on {
                    self.realism_from(FILTERS_SINCE, "emission filters")?;
                }
                if *on == r.filters {
                    return Err(conflict("filters unchanged"));
                }
                Ok(())
            }
            C::BuildReservoir { region, capacity } => {
                let r = self.region(*region)?;
                self.realism_from(RESERVOIR_SINCE, "reservoir")?;
                if *capacity == 0 || r.capacity.saturating_add(*capacity) > MAX_AMOUNT {
                    return Err(invalid("capacity must be positive"));
                }
                Ok(())
            }
            C::AddDeposit {
                region,
                name,
                kind,
                reserve,
                extraction,
            } => {
                self.region(*region)?;
                check_text(name)?;
                if self.deposits.len() >= MAX_ENTITIES {
                    return Err(conflict("too many deposits"));
                }
                if self.deposits.values().any(|d| d.name == *name) {
                    return Err(conflict("deposit name taken"));
                }
                if *reserve == 0 || *reserve > MAX_AMOUNT || *extraction > *reserve {
                    return Err(invalid("reserve must be positive and cover the extraction"));
                }
                if *extraction > 0 {
                    self.realism_from(kind.since(), "extraction")?;
                }
                Ok(())
            }
            C::SetExtraction {
                deposit,
                extraction,
            } => {
                let d = self
                    .deposits
                    .get(deposit)
                    .ok_or_else(|| unknown("deposit"))?;
                if d.exhausted.is_some() && *extraction > 0 {
                    return Err(conflict("deposit is exhausted"));
                }
                if *extraction > MAX_AMOUNT {
                    return Err(invalid("extraction too large"));
                }
                if *extraction > 0 {
                    self.realism_from(d.kind.since(), "extraction")?;
                }
                if *extraction == d.extraction {
                    return Err(conflict("extraction unchanged"));
                }
                Ok(())
            }
            C::TriggerDisaster {
                region,
                loss,
                reason,
                ..
            } => {
                self.region(*region)?;
                check_text(reason)?;
                if self.mode != Mode::Sandbox {
                    return Err(conflict("only in sandbox"));
                }
                if !(1..=1000).contains(loss) {
                    return Err(invalid("loss must be 1..=1000"));
                }
                Ok(())
            }
            C::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last year reached"));
                }
                Ok(())
            }
            C::SyncYear { year } => {
                if !YEAR_RANGE.contains(year) || *year <= self.year {
                    return Err(invalid("year must be later and in range"));
                }
                Ok(())
            }
        }
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &EnvironmentCommand) -> Vec<EnvironmentEvent> {
        use EnvironmentCommand as C;
        let mut ev = Vec::new();
        let changed = |id: RegionId| EnvironmentEvent::RegionChanged { region: id };
        match c {
            C::SetMode { mode } => {
                self.mode = *mode;
                self.note(format!(
                    "Modus: {}",
                    if *mode == Mode::Sandbox {
                        "Sandbox"
                    } else {
                        "Realismus"
                    }
                ));
                ev.push(EnvironmentEvent::ModeChanged { mode: *mode });
            }
            C::AddRegion {
                name,
                climate,
                area,
                forest,
                fertility,
                capacity,
            } => {
                let id = RegionId(self.next_region);
                self.next_region += 1;
                let r = Region {
                    id,
                    name: name.clone(),
                    climate: *climate,
                    area: *area,
                    crops: Vec::new(),
                    fertility: *fertility,
                    moisture: 600,
                    water: mul_permille(*capacity, 800),
                    capacity: *capacity,
                    irrigation: 0,
                    fertiliser: 0,
                    rotation: false,
                    forest: *forest,
                    logging: 0,
                    planting: 0,
                    protected: 0,
                    filters: false,
                    air: 0,
                    water_pollution: 0,
                    pending_loss: 0,
                    harvest: 0,
                    potential: 0,
                    weather: 1000,
                    emissions: 0,
                    months: Vec::new(),
                };
                self.regions.insert(id, r);
                ev.push(changed(id));
            }
            C::SetCrop { region, kind, area } => {
                let r = self.regions.get_mut(region).expect("validated");
                if let Some(i) = r.crops.iter().position(|c| c.kind == *kind) {
                    if *area == 0 {
                        r.crops.remove(i);
                    } else {
                        r.crops[i].area = *area;
                    }
                } else {
                    r.crops.push(Crop {
                        kind: *kind,
                        area: *area,
                        harvest: 0,
                    });
                    r.crops.sort_by_key(|c| c.kind);
                }
                ev.push(changed(*region));
            }
            C::SetIrrigation { region, share } => {
                self.regions.get_mut(region).expect("validated").irrigation = *share;
                ev.push(changed(*region));
            }
            C::SetFertiliser { region, level } => {
                self.regions.get_mut(region).expect("validated").fertiliser = *level;
                ev.push(changed(*region));
            }
            C::SetRotation { region, on } => {
                self.regions.get_mut(region).expect("validated").rotation = *on;
                ev.push(changed(*region));
            }
            C::SetLogging { region, hectares } => {
                self.regions.get_mut(region).expect("validated").logging = *hectares;
                ev.push(changed(*region));
            }
            C::SetPlanting { region, hectares } => {
                self.regions.get_mut(region).expect("validated").planting = *hectares;
                ev.push(changed(*region));
            }
            C::SetProtected { region, share } => {
                let r = self.regions.get_mut(region).expect("validated");
                r.protected = *share;
                r.logging = r.logging.min(r.unprotected());
                ev.push(changed(*region));
            }
            C::SetFilters { region, on } => {
                self.regions.get_mut(region).expect("validated").filters = *on;
                ev.push(changed(*region));
            }
            C::BuildReservoir { region, capacity } => {
                self.regions.get_mut(region).expect("validated").capacity += capacity;
                ev.push(changed(*region));
            }
            C::AddDeposit {
                region,
                name,
                kind,
                reserve,
                extraction,
            } => {
                let id = DepositId(self.next_deposit);
                self.next_deposit += 1;
                self.deposits.insert(
                    id,
                    Deposit {
                        id,
                        region: *region,
                        name: name.clone(),
                        kind: *kind,
                        reserve: *reserve,
                        initial: *reserve,
                        extraction: *extraction,
                        extracted: 0,
                        exhausted: None,
                    },
                );
                ev.push(EnvironmentEvent::DepositChanged { deposit: id });
            }
            C::SetExtraction {
                deposit,
                extraction,
            } => {
                self.deposits
                    .get_mut(deposit)
                    .expect("validated")
                    .extraction = *extraction;
                ev.push(EnvironmentEvent::DepositChanged { deposit: *deposit });
            }
            C::TriggerDisaster {
                region,
                kind,
                loss,
                reason,
            } => {
                let r = self.regions.get_mut(region).expect("validated");
                let before = u64::from(r.pending_loss);
                // Losses combine: (1 − a)(1 − b).
                let combined = 1000 - (1000 - before) * (1000 - u64::from(*loss)) / 1000;
                r.pending_loss = combined.min(1000) as u16;
                if *kind == DisasterKind::Drought {
                    r.moisture = r.moisture.min(200);
                }
                let name = r.name.clone();
                let id = self.push_disaster(*region, *kind, *loss, true);
                self.note(format!("{kind:?} in {name}: −{} ‰ Ernte ({reason})", loss));
                ev.push(EnvironmentEvent::DisasterStruck { disaster: id });
                ev.push(changed(*region));
            }
            C::AdvanceYear { seed } => self.simulate(*seed, &mut ev),
            C::SyncYear { year } => {
                self.year = *year;
            }
        }
        ev
    }

    fn push_disaster(
        &mut self,
        region: RegionId,
        kind: DisasterKind,
        loss: u16,
        manual: bool,
    ) -> DisasterId {
        let id = DisasterId(self.next_disaster);
        self.next_disaster += 1;
        self.disasters.push(Disaster {
            id,
            region,
            kind,
            year: self.year,
            loss,
            manual,
        });
        if self.disasters.len() > MAX_HISTORY {
            let drop = self.disasters.len() - MAX_HISTORY;
            self.disasters.drain(..drop);
        }
        id
    }

    fn simulate(&mut self, seed: u64, ev: &mut Vec<EnvironmentEvent>) {
        self.year += 1;
        let year = self.year;
        let rng = DetRng::from_seed(seed);
        let realism = self.mode == Mode::Realism;
        let warming = self.warming;
        // Deposits first: their fuels make the emissions of the year.
        let mut fuel_emissions: BTreeMap<RegionId, u64> = BTreeMap::new();
        for d in self.deposits.values_mut() {
            d.extracted = 0;
            if d.exhausted.is_some() || d.extraction == 0 {
                continue;
            }
            let x = d.extraction.min(d.reserve);
            d.reserve -= x;
            d.extracted = x;
            *fuel_emissions.entry(d.region).or_default() +=
                mul_permille(x, d.kind.emission_factor_permille());
            if d.reserve == 0 {
                d.exhausted = Some(year);
                d.extraction = 0;
                ev.push(EnvironmentEvent::DepositExhausted { deposit: d.id });
            }
        }
        let ids: Vec<RegionId> = self.regions.keys().copied().collect();
        let mut disasters_year = 0u32;
        let mut emissions_year = 0u64;
        for id in ids {
            let mut r = rng.fork(u64::from(id.0));
            let w = {
                let region = &self.regions[&id];
                weather(&mut r, region.climate, warming)
            };
            let mut found: Vec<(DisasterKind, u16)> = Vec::new();
            let region = self.regions.get_mut(&id).expect("listed region");
            let potential = region.potential_now();
            let irrigated = mul_permille(region.cropland(), u64::from(region.irrigation.min(1000)));
            let mut moisture = u64::from(region.moisture);
            let mut water = region.water;
            let mut factors = 0u64;
            let mut grown = 0u64;
            let mut flood = false;
            let mut months = Vec::with_capacity(MONTHS);
            for (m, (t, p)) in w.iter().copied().enumerate() {
                let evap = evaporation(t);
                moisture = (moisture as i64 + (p as i64 - evap as i64) * 4).clamp(0, 1000) as u64;
                let recharge = p.saturating_mul(region.area) / 2_500;
                water = (water + recharge).min(region.capacity);
                water -= water * 30 / 1000;
                if GROWING.contains(&m) {
                    let mut effective = moisture;
                    if irrigated > 0 && moisture < IRRIGATION_TARGET {
                        let need =
                            ((IRRIGATION_TARGET - moisture) / 4).saturating_mul(irrigated) / 100;
                        let used = need.min(water);
                        water -= used;
                        effective += ((IRRIGATION_TARGET - moisture)
                            * u64::from(region.irrigation.min(1000))
                            / 1000
                            * used)
                            .checked_div(need)
                            .unwrap_or(0);
                    }
                    // A month near its normal temperature grows best; heat
                    // or cold beyond the normal costs yield (warming too).
                    let off = (t - region.climate.temperature(m)).unsigned_abs() as u64;
                    let mut f = stress(effective) * (WARMTH_BEST - (off * 3).min(210)) / 1000;
                    if p > region.climate.precipitation(m) * 5 / 2
                        && region.climate.precipitation(m) > 0
                    {
                        f = f.min(800);
                        flood = true;
                    }
                    factors += f;
                    grown += 1;
                }
                let remaining = GROWING.count() as u64 - grown;
                let forecast = mul_permille(
                    potential,
                    (factors + 1000 * remaining) / GROWING.count() as u64,
                );
                months.push(Month {
                    temperature: t,
                    precipitation: p,
                    moisture: moisture as u16,
                    water,
                    forecast,
                });
            }
            let weather_factor = factors / GROWING.count() as u64;
            region.moisture = moisture as u16;
            region.water = water;
            region.months = months;
            region.weather = weather_factor as u16;
            if weather_factor < DROUGHT_BELOW {
                found.push((DisasterKind::Drought, (1000 - weather_factor) as u16));
            }
            if flood {
                found.push((DisasterKind::Flood, 200));
            }
            // Storms, pests and wildfires strike by chance in realism.
            let mut loss = 0u64;
            let mut burned = 0u64;
            if realism {
                if r.below(1000) < STORM_CHANCE {
                    let l = 50 + r.below(101);
                    loss = 1000 - (1000 - loss) * (1000 - l) / 1000;
                    found.push((DisasterKind::Storm, l as u16));
                }
                if r.below(1000) < PEST_CHANCE {
                    let l = 100 + r.below(201);
                    loss = 1000 - (1000 - loss) * (1000 - l) / 1000;
                    found.push((DisasterKind::Pest, l as u16));
                }
                let fire = if weather_factor < DROUGHT_BELOW {
                    FIRE_CHANCE * 3
                } else {
                    FIRE_CHANCE
                };
                if r.below(1000) < fire {
                    burned = mul_permille(region.forest, 10 + r.below(41));
                    found.push((DisasterKind::Wildfire, 20));
                    loss = 1000 - (1000 - loss) * 980 / 1000;
                }
            }
            // Harvest.
            let factor = weather_factor * (1000 - loss) / 1000;
            let mut harvest = 0u64;
            let crop_potentials: Vec<u64> = region
                .crops
                .iter()
                .map(|c| region.crop_potential(c))
                .collect();
            for (c, p) in region.crops.iter_mut().zip(crop_potentials) {
                c.harvest = mul_permille(p, factor);
                harvest += c.harvest;
            }
            region.harvest = harvest;
            region.potential = potential;
            // The shock is measured against the potential without triggered losses.
            let unhurt = {
                let pending = u64::from(region.pending_loss.min(999));
                (u128::from(potential) * 1000 / u128::from(1000 - pending)) as u64
            };
            let share = ratio(harvest, unhurt);
            if unhurt > 0 && share < SHOCK_BELOW {
                ev.push(EnvironmentEvent::HarvestShock {
                    region: id,
                    share: share as u16,
                });
            }
            region.pending_loss = 0;
            // Soil fertility moves a tenth towards its target.
            let share_forest = ratio(region.forest, region.area);
            let target: i64 = 700 + if region.rotation { 150 } else { 0 }
                - if share_forest < 150 { 100 } else { 0 }
                - if region.fertiliser > 500 { 50 } else { 0 };
            let fert = i64::from(region.fertility);
            region.fertility = (fert + (target - fert) / 10).clamp(0, 1000) as u16;
            // Forest.
            let logged = region.logging.min(region.unprotected());
            region.forest = region.forest.saturating_sub(burned).saturating_sub(logged);
            let free = region.free();
            let regrowth = (region.forest * 5 / 1000).min(free);
            let planted = region.planting.min(free - regrowth);
            region.forest += regrowth + planted;
            if region.logging > region.unprotected() {
                // Not enough unprotected forest left for next year's logging.
                region.logging = region.unprotected();
                ev.push(EnvironmentEvent::ForestDepleted { region: id });
            }
            // Pollution.
            let mut emissions = fuel_emissions.get(&id).copied().unwrap_or(0)
                + logged * LOGGING_KT_PER_1000HA / 1000;
            if region.filters {
                emissions = emissions * 700 / 1000;
            }
            region.emissions = emissions;
            emissions_year += emissions;
            let air =
                (u128::from(emissions) * 30_000 / u128::from(region.area.max(1))).min(1000) as u64;
            region.air = if region.filters {
                air * 400 / 1000
            } else {
                air
            } as u16;
            region.water_pollution = (u64::from(region.water_pollution) * 900 / 1000
                + u64::from(region.fertiliser) * 30 / 1000)
                .min(1000) as u16;
            if region.water < region.capacity / 10 {
                ev.push(EnvironmentEvent::WaterDepleted { region: id });
            }
            for (kind, l) in found {
                let d = self.push_disaster(id, kind, l, false);
                disasters_year += 1;
                ev.push(EnvironmentEvent::DisasterStruck { disaster: d });
            }
            ev.push(EnvironmentEvent::RegionChanged { region: id });
        }
        self.cumulative = self.cumulative.saturating_add(emissions_year);
        self.warming = (self.cumulative / KT_PER_WARMING).min(1000) as i32;
        let harvest: u64 = self.regions.values().map(|r| r.harvest).sum();
        let potential: u64 = self.regions.values().map(|r| r.potential).sum();
        let water: u64 = self.regions.values().map(|r| r.water).sum();
        let capacity: u64 = self.regions.values().map(|r| r.capacity).sum();
        let record = Record {
            year,
            harvest,
            potential,
            weather: self.weighted(|r| u64::from(r.weather), Region::cropland),
            emissions: emissions_year,
            forest: self.regions.values().map(|r| r.forest).sum(),
            water: ratio(water, capacity) as u16,
            fertility: self.weighted(|r| u64::from(r.fertility), Region::cropland),
            warming: self.warming,
            disasters: disasters_year,
        };
        self.history.push(record);
        if self.history.len() > MAX_HISTORY {
            let drop = self.history.len() - MAX_HISTORY;
            self.history.drain(..drop);
        }
        ev.push(EnvironmentEvent::YearSimulated { year });
    }

    /// Validate and apply.
    pub fn execute(
        &mut self,
        c: &EnvironmentCommand,
    ) -> Result<Vec<EnvironmentEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Answer a query.
    pub fn answer(&self, q: &EnvironmentQuery) -> EnvironmentAnswer {
        match q {
            EnvironmentQuery::Indicators => EnvironmentAnswer::Indicators(self.indicators()),
            EnvironmentQuery::MonthlySupply { good } => {
                EnvironmentAnswer::MonthlySupply(self.monthly_supply(*good))
            }
            EnvironmentQuery::Check => EnvironmentAnswer::Check(self.check()),
        }
    }

    /// Invariants; empty if consistent.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            e.push("year out of range".into());
        }
        for (id, r) in &self.regions {
            if *id != r.id || id.0 == 0 || id.0 >= self.next_region || check_text(&r.name).is_err()
            {
                e.push(format!("region {}", id.0));
            }
            if r.area == 0
                || r.area > MAX_AREA
                || r.cropland().saturating_add(r.forest) > r.area
                || r.crops.windows(2).any(|w| w[0].kind >= w[1].kind)
                || r.crops.iter().any(|c| c.area == 0)
            {
                e.push(format!("region {} land", id.0));
            }
            if [
                r.fertility,
                r.moisture,
                r.irrigation,
                r.fertiliser,
                r.protected,
                r.air,
                r.water_pollution,
                r.pending_loss,
                r.weather,
            ]
            .iter()
            .any(|x| *x > 1000)
            {
                e.push(format!("region {} shares", id.0));
            }
            if r.capacity == 0 || r.water > r.capacity || r.logging > r.unprotected() {
                e.push(format!("region {} water or forest", id.0));
            }
            if !(r.months.is_empty() || r.months.len() == MONTHS) {
                e.push(format!("region {} months", id.0));
            }
        }
        for (id, d) in &self.deposits {
            if *id != d.id
                || id.0 == 0
                || id.0 >= self.next_deposit
                || !self.regions.contains_key(&d.region)
                || check_text(&d.name).is_err()
                || d.reserve > d.initial
                || (d.exhausted.is_some() && (d.reserve > 0 || d.extraction > 0))
            {
                e.push(format!("deposit {}", id.0));
            }
        }
        for d in &self.disasters {
            if d.id.0 == 0 || d.id.0 >= self.next_disaster || d.loss > 1000 {
                e.push(format!("disaster {}", d.id.0));
            }
        }
        if self.history.len() > MAX_HISTORY
            || self.log.len() > MAX_LOG
            || self.disasters.len() > MAX_HISTORY
        {
            e.push("history too long".into());
        }
        e
    }
}

/// The domain for the core runtime.
pub struct EnvironmentDomain;

impl Domain for EnvironmentDomain {
    const SCHEMA_ID: &'static str = "kod.environment";
    const SCHEMA_VERSION: u32 = 1;
    type State = EnvironmentState;
    type Command = EnvironmentCommand;
    type Event = EnvironmentEvent;
    type Query = EnvironmentQuery;
    type Answer = EnvironmentAnswer;

    fn validate(
        state: &EnvironmentState,
        _actor: ActorId,
        c: &EnvironmentCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut EnvironmentState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &EnvironmentCommand,
        events: &mut Vec<EnvironmentEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &EnvironmentState, q: &EnvironmentQuery) -> EnvironmentAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Crop {
    kind,
    area,
    harvest
});
struct_codec!(Month {
    temperature,
    precipitation,
    moisture,
    water,
    forecast
});
struct_codec!(Region {
    id,
    name,
    climate,
    area,
    crops,
    fertility,
    moisture,
    water,
    capacity,
    irrigation,
    fertiliser,
    rotation,
    forest,
    logging,
    planting,
    protected,
    filters,
    air,
    water_pollution,
    pending_loss,
    harvest,
    potential,
    weather,
    emissions,
    months
});
struct_codec!(Deposit {
    id,
    region,
    name,
    kind,
    reserve,
    initial,
    extraction,
    extracted,
    exhausted
});
struct_codec!(Disaster {
    id,
    region,
    kind,
    year,
    loss,
    manual
});
struct_codec!(Record {
    year,
    harvest,
    potential,
    weather,
    emissions,
    forest,
    water,
    fertility,
    warming,
    disasters
});
struct_codec!(LogEntry { year, text });
struct_codec!(EnvironmentState {
    year,
    mode,
    regions,
    deposits,
    disasters,
    cumulative,
    warming,
    history,
    log,
    next_region,
    next_deposit,
    next_disaster
});
variant_codec!(EnvironmentCommand {
    0 => SetMode { mode },
    1 => AddRegion { name, climate, area, forest, fertility, capacity },
    2 => SetCrop { region, kind, area },
    3 => SetIrrigation { region, share },
    4 => SetFertiliser { region, level },
    5 => SetRotation { region, on },
    6 => SetLogging { region, hectares },
    7 => SetPlanting { region, hectares },
    8 => SetProtected { region, share },
    9 => SetFilters { region, on },
    10 => BuildReservoir { region, capacity },
    11 => AddDeposit { region, name, kind, reserve, extraction },
    12 => SetExtraction { deposit, extraction },
    13 => TriggerDisaster { region, kind, loss, reason },
    14 => AdvanceYear { seed },
    15 => SyncYear { year },
});
variant_codec!(EnvironmentEvent {
    0 => ModeChanged { mode },
    1 => RegionChanged { region },
    2 => DepositChanged { deposit },
    3 => DepositExhausted { deposit },
    4 => DisasterStruck { disaster },
    5 => HarvestShock { region, share },
    6 => ForestDepleted { region },
    7 => WaterDepleted { region },
    8 => YearSimulated { year },
});

// --- seed fixture -------------------------------------------------------------------

/// Fictional example state in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> EnvironmentState {
    seed_fixture_at(1936)
}

/// Seed of the fixture's simulated year.
pub fn fixture_seed(year: Year) -> u64 {
    0x0E25_C11A ^ (year as i64 as u64)
}

/// Year whose deposit reserves the fixture lists.
const FIXTURE_RESERVES_AT: Year = 1935;

/// Extraction of a fixture deposit in `year`, kt: nothing before the
/// resource's epoch, a tenth before 1750, then rising to the 1935 value.
fn fixture_extraction(kind: ResourceKind, at_1935: u64, year: Year) -> u64 {
    if year < kind.since() {
        return 0;
    }
    if year >= FIXTURE_RESERVES_AT {
        return at_1935;
    }
    let base = (at_1935 / 10).max(1);
    let from = kind.since().max(1750);
    if year < from {
        return base;
    }
    base + (at_1935 - base) * (year - from) as u64 / (FIXTURE_RESERVES_AT - from) as u64
}

/// Fictional example state in `year` (numbers are invented, not historical):
/// four regions with fields, forests and water reserves, crop rotation and
/// fertiliser where the epoch allows them, logging, a protected mountain
/// forest and five deposits (one copper mine nearly exhausted). The year
/// before `year` is simulated once. Deposits hold their 1935 reserves plus
/// what was mined since (earlier) or minus it (later).
pub fn seed_fixture_at(year: Year) -> EnvironmentState {
    let start = year.saturating_sub(1).max(*YEAR_RANGE.start());
    let mut s = EnvironmentState::new(start);
    let run = |s: &mut EnvironmentState, c: EnvironmentCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    use CropKind as K;
    // name, climate, area ha, forest ha, fertility ‰, capacity Tm³, crops,
    // logging ha, protected ‰, fertiliser ‰.
    type Cell = (
        &'static str,
        Climate,
        u64,
        u64,
        u16,
        u64,
        &'static [(CropKind, u64)],
        u64,
        u16,
        u16,
    );
    let regions: [Cell; 4] = [
        (
            "Hauptstadt",
            Climate::Continental,
            400_000,
            80_000,
            760,
            400_000,
            &[
                (K::Wheat, 90_000),
                (K::Barley, 40_000),
                (K::Potato, 10_000),
                (K::SugarBeet, 5_000),
            ],
            500,
            0,
            150,
        ),
        (
            "Nordprovinz",
            Climate::Continental,
            1_200_000,
            450_000,
            700,
            1_000_000,
            &[
                (K::Wheat, 80_000),
                (K::Rye, 120_000),
                (K::Barley, 40_000),
                (K::Potato, 20_000),
            ],
            4_000,
            0,
            0,
        ),
        (
            "Südprovinz",
            Climate::Alpine,
            1_600_000,
            800_000,
            650,
            2_000_000,
            &[(K::Wheat, 40_000), (K::Rye, 40_000), (K::Potato, 10_000)],
            6_000,
            100,
            0,
        ),
        (
            "Ostprovinz",
            Climate::Continental,
            1_100_000,
            250_000,
            780,
            700_000,
            &[
                (K::Wheat, 140_000),
                (K::Barley, 40_000),
                (K::Potato, 15_000),
                (K::Maize, 40_000),
                (K::SugarBeet, 10_000),
            ],
            2_000,
            0,
            150,
        ),
    ];
    for (name, climate, area, forest, fertility, capacity, crops, logging, protected, fertiliser) in
        regions
    {
        run(
            &mut s,
            EnvironmentCommand::AddRegion {
                name: name.into(),
                climate,
                area,
                forest,
                fertility,
                capacity,
            },
        );
        let id = RegionId(s.next_region - 1);
        for (kind, area) in crops {
            if s.year >= kind.since() {
                run(
                    &mut s,
                    EnvironmentCommand::SetCrop {
                        region: id,
                        kind: *kind,
                        area: *area,
                    },
                );
            }
        }
        if s.year >= ROTATION_SINCE {
            run(
                &mut s,
                EnvironmentCommand::SetRotation {
                    region: id,
                    on: true,
                },
            );
        }
        if fertiliser > 0 && s.year >= FERTILISER_SINCE {
            run(
                &mut s,
                EnvironmentCommand::SetFertiliser {
                    region: id,
                    level: fertiliser,
                },
            );
        }
        if protected > 0 {
            run(
                &mut s,
                EnvironmentCommand::SetProtected {
                    region: id,
                    share: protected,
                },
            );
        }
        run(
            &mut s,
            EnvironmentCommand::SetLogging {
                region: id,
                hectares: logging,
            },
        );
    }
    // region, name, kind, reserve kt, extraction kt per year.
    let deposits: [(u32, &str, ResourceKind, u64, u64); 5] = [
        (2, "Kohlerevier Nord", ResourceKind::Coal, 120_000, 3_000),
        (3, "Erzberg", ResourceKind::IronOre, 200_000, 2_000),
        (3, "Kupfergrube Alt", ResourceKind::Copper, 30, 15),
        (4, "Ölfeld Ost", ResourceKind::Oil, 8_000, 200),
        (4, "Gasfeld Ost", ResourceKind::Gas, 4_000, 150),
    ];
    for (region, name, kind, reserve, extraction) in deposits {
        // The fixture lists the reserves and extraction of 1935. Earlier the
        // extraction was smaller (it grows from a tenth with industrialisation
        // from 1750) and the deposit still holds what was mined until 1935;
        // later it has lost a year's extraction per year (never below one).
        let reserve = if start <= FIXTURE_RESERVES_AT {
            reserve
                + (start..FIXTURE_RESERVES_AT)
                    .map(|y| fixture_extraction(kind, extraction, y))
                    .sum::<u64>()
        } else {
            reserve
                .saturating_sub(extraction * (start - FIXTURE_RESERVES_AT) as u64)
                .max(extraction)
        };
        let extraction = fixture_extraction(kind, extraction, s.year);
        run(
            &mut s,
            EnvironmentCommand::AddDeposit {
                region: RegionId(region),
                name: name.into(),
                kind,
                reserve,
                extraction,
            },
        );
    }
    if start < year {
        run(
            &mut s,
            EnvironmentCommand::AdvanceYear {
                seed: fixture_seed(year),
            },
        );
    }
    s
}
