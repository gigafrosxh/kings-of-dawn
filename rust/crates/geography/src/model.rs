//! Data model of the geography editor: cells, administrative units, terrain,
//! deposits and the inverse operations that make every edit undoable.

use std::collections::BTreeMap;

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

/// Identifier of an administrative unit; never reused within one state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId(pub u32);

/// Index of a cell in the row-major grid (`row * cols + col`).
pub type CellId = u32;

/// Level in the administrative hierarchy; a child is exactly one level below its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AdminLevel {
    /// Top level, no parent.
    Province = 1,
    /// Child of a province.
    District = 2,
    /// Child of a district, lowest level.
    Municipality = 3,
}

impl AdminLevel {
    /// The level directly below, if any.
    pub const fn child(self) -> Option<Self> {
        match self {
            Self::Province => Some(Self::District),
            Self::District => Some(Self::Municipality),
            Self::Municipality => None,
        }
    }
}

/// Edit permissions: realism keeps the physical world fixed, sandbox may change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMode {
    /// Only administrative edits.
    Realism = 0,
    /// Administrative and physical edits (terrain, deposits).
    Sandbox = 1,
}

/// Terrain class of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Terrain {
    /// Not classified.
    Unknown = 0,
    /// Plains and lowland.
    Plains = 1,
    /// Hills.
    Hills = 2,
    /// Mountains.
    Mountains = 3,
    /// Forest.
    Forest = 4,
    /// Desert.
    Desert = 5,
    /// Wetland.
    Wetland = 6,
    /// Tundra and ice.
    Tundra = 7,
}

/// A natural resource deposit in a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceDeposit {
    /// Resource key, e.g. `"iron"`.
    pub kind: String,
    /// Amount in resource units.
    pub amount: u64,
}

/// One spatial cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// Land cells can be owned; sea cells never.
    pub land: bool,
    /// Owning leaf unit; `None` = administrative status unknown.
    pub owner: Option<UnitId>,
    /// Inhabitants.
    pub population: u64,
    /// Stored goods in abstract units.
    pub stocks: u64,
    /// Terrain class.
    pub terrain: Terrain,
    /// Deposits in insertion order.
    pub deposits: Vec<ResourceDeposit>,
}

impl Cell {
    /// An unowned land cell.
    pub fn land(population: u64, stocks: u64, terrain: Terrain) -> Self {
        Self {
            land: true,
            owner: None,
            population,
            stocks,
            terrain,
            deposits: Vec::new(),
        }
    }

    /// A sea cell.
    pub fn sea() -> Self {
        Self {
            land: false,
            owner: None,
            population: 0,
            stocks: 0,
            terrain: Terrain::Unknown,
            deposits: Vec::new(),
        }
    }
}

/// A province, district or municipality.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUnit {
    /// Identifier.
    pub id: UnitId,
    /// Level.
    pub level: AdminLevel,
    /// Display name.
    pub name: String,
    /// Parent unit (none for provinces).
    pub parent: Option<UnitId>,
}

/// Inverse operation recorded by an edit; applied in reverse order on undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inverse {
    /// Restore the owner of a cell.
    SetOwner(CellId, Option<UnitId>),
    /// Remove a unit created by the edit.
    RemoveUnit(UnitId),
    /// Re-insert a unit removed by the edit.
    RestoreUnit(AdminUnit),
    /// Restore a unit name.
    SetName(UnitId, String),
    /// Restore a unit parent.
    SetParent(UnitId, Option<UnitId>),
    /// Restore a cell terrain.
    SetTerrain(CellId, Terrain),
    /// Drop the last deposit of a cell.
    PopDeposit(CellId),
    /// Restore the id counter.
    SetNextId(u32),
}

/// One undoable edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditTransaction {
    /// Sequence number of the edit (1-based).
    pub seq: u32,
    /// Inverse operations in the order they were recorded.
    pub inverse: Vec<Inverse>,
}

/// Authoritative editor state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoState {
    /// Grid columns (west to east).
    pub cols: u32,
    /// Grid rows.
    pub rows: u32,
    /// Edit permissions.
    pub mode: EditMode,
    /// Cells, row-major.
    pub cells: Vec<Cell>,
    /// Units by id.
    pub units: BTreeMap<UnitId, AdminUnit>,
    /// Next unit id.
    pub next_id: u32,
    /// Undo stack, oldest first.
    pub history: Vec<EditTransaction>,
    /// Sequence number of the last edit.
    pub last_seq: u32,
}

// --- canonical encoding -------------------------------------------------------------

fn tag_err(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

impl Encode for UnitId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for UnitId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}

macro_rules! enum_codec {
    ($t:ty, $name:literal, [$($v:ident),+]) => {
        impl Encode for $t {
            fn encode(&self, enc: &mut Encoder) {
                enc.put(&(*self as u8));
            }
        }
        impl Decode for $t {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                let tag: u8 = dec.get()?;
                $(if tag == <$t>::$v as u8 { return Ok(<$t>::$v); })+
                Err(tag_err($name, tag))
            }
        }
    };
}
enum_codec!(AdminLevel, "AdminLevel", [Province, District, Municipality]);
enum_codec!(EditMode, "EditMode", [Realism, Sandbox]);
enum_codec!(
    Terrain,
    "Terrain",
    [
        Unknown, Plains, Hills, Mountains, Forest, Desert, Wetland, Tundra
    ]
);

impl Encode for ResourceDeposit {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.kind);
        enc.put(&self.amount);
    }
}
impl Decode for ResourceDeposit {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            kind: dec.get()?,
            amount: dec.get()?,
        })
    }
}

impl Encode for Cell {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.land);
        enc.put(&self.owner);
        enc.put(&self.population);
        enc.put(&self.stocks);
        enc.put(&self.terrain);
        enc.put(&self.deposits);
    }
}
impl Decode for Cell {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            land: dec.get()?,
            owner: dec.get()?,
            population: dec.get()?,
            stocks: dec.get()?,
            terrain: dec.get()?,
            deposits: dec.get()?,
        })
    }
}

impl Encode for AdminUnit {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.id);
        enc.put(&self.level);
        enc.put(&self.name);
        enc.put(&self.parent);
    }
}
impl Decode for AdminUnit {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            id: dec.get()?,
            level: dec.get()?,
            name: dec.get()?,
            parent: dec.get()?,
        })
    }
}

impl Encode for Inverse {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::SetOwner(c, o) => {
                enc.put(&0u8);
                enc.put(c);
                enc.put(o);
            }
            Self::RemoveUnit(u) => {
                enc.put(&1u8);
                enc.put(u);
            }
            Self::RestoreUnit(u) => {
                enc.put(&2u8);
                enc.put(u);
            }
            Self::SetName(u, n) => {
                enc.put(&3u8);
                enc.put(u);
                enc.put(n);
            }
            Self::SetParent(u, p) => {
                enc.put(&4u8);
                enc.put(u);
                enc.put(p);
            }
            Self::SetTerrain(c, t) => {
                enc.put(&5u8);
                enc.put(c);
                enc.put(t);
            }
            Self::PopDeposit(c) => {
                enc.put(&6u8);
                enc.put(c);
            }
            Self::SetNextId(n) => {
                enc.put(&7u8);
                enc.put(n);
            }
        }
    }
}
impl Decode for Inverse {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::SetOwner(dec.get()?, dec.get()?),
            1 => Self::RemoveUnit(dec.get()?),
            2 => Self::RestoreUnit(dec.get()?),
            3 => Self::SetName(dec.get()?, dec.get()?),
            4 => Self::SetParent(dec.get()?, dec.get()?),
            5 => Self::SetTerrain(dec.get()?, dec.get()?),
            6 => Self::PopDeposit(dec.get()?),
            7 => Self::SetNextId(dec.get()?),
            _ => return Err(tag_err("Inverse", tag)),
        })
    }
}

impl Encode for EditTransaction {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.seq);
        enc.put(&self.inverse);
    }
}
impl Decode for EditTransaction {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            seq: dec.get()?,
            inverse: dec.get()?,
        })
    }
}

impl Encode for GeoState {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.cols);
        enc.put(&self.rows);
        enc.put(&self.mode);
        enc.put(&self.cells);
        enc.put(&self.units);
        enc.put(&self.next_id);
        enc.put(&self.history);
        enc.put(&self.last_seq);
    }
}
impl Decode for GeoState {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            cols: dec.get()?,
            rows: dec.get()?,
            mode: dec.get()?,
            cells: dec.get()?,
            units: dec.get()?,
            next_id: dec.get()?,
            history: dec.get()?,
            last_seq: dec.get()?,
        })
    }
}
