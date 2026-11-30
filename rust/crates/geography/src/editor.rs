//! Commands, validation, atomic application with undo and invariant checks.

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

use crate::model::{
    AdminLevel, AdminUnit, Cell, CellId, EditMode, EditTransaction, GeoState, Inverse,
    ResourceDeposit, Terrain, UnitId,
};

/// Maximum length of a unit name in bytes.
pub const MAX_NAME_BYTES: usize = 120;
/// Maximum number of edits kept for undo; older edits become permanent.
pub const MAX_HISTORY: usize = 256;

/// Typed editor commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeoCommand {
    /// Create a unit; provinces have no parent, others a parent one level up.
    CreateUnit {
        /// Level of the new unit.
        level: AdminLevel,
        /// Name.
        name: String,
        /// Parent unit.
        parent: Option<UnitId>,
    },
    /// Rename a unit.
    RenameUnit {
        /// Unit.
        unit: UnitId,
        /// New name.
        name: String,
    },
    /// Assign land cells to a leaf unit ("Grenzen zeichnen").
    AssignCells {
        /// Target unit.
        unit: UnitId,
        /// Cells.
        cells: Vec<CellId>,
    },
    /// Set land cells to administrative status unknown.
    ClearCells {
        /// Cells.
        cells: Vec<CellId>,
    },
    /// Move some cells of a leaf unit into a new sibling unit.
    SplitUnit {
        /// Unit to split.
        unit: UnitId,
        /// Cells for the new unit (non-empty proper subset of the unit's cells).
        cells: Vec<CellId>,
        /// Name of the new unit.
        name: String,
    },
    /// Merge `from` into `into` (same level); cells and children move, `from` is removed.
    MergeUnits {
        /// Unit to dissolve.
        from: UnitId,
        /// Receiving unit.
        into: UnitId,
    },
    /// Sandbox: set the terrain of cells.
    SetTerrain {
        /// Cells.
        cells: Vec<CellId>,
        /// Terrain.
        terrain: Terrain,
    },
    /// Sandbox: add a deposit to a land cell.
    AddDeposit {
        /// Cell.
        cell: CellId,
        /// Deposit.
        deposit: ResourceDeposit,
    },
    /// Revert the latest edit.
    Undo,
}

/// Domain events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeoEvent {
    /// An edit was committed.
    Edited {
        /// Edit sequence number.
        seq: u32,
        /// Units touched by the edit.
        units: Vec<UnitId>,
        /// Number of cells whose owner changed.
        cells: u32,
    },
    /// The edit with this sequence number was undone.
    Undone {
        /// Edit sequence number.
        seq: u32,
    },
}

/// Read-only queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeoQuery {
    /// Aggregates of one unit including its descendants.
    Unit(UnitId),
    /// Aggregates of the cells a command would move (preview of split/assign).
    Preview(Vec<CellId>),
    /// Full consistency and topology report.
    Report,
}

/// Aggregates over a set of cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    /// Cells.
    pub cells: u32,
    /// Population.
    pub population: u64,
    /// Stocks.
    pub stocks: u64,
}

/// Query answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeoAnswer {
    /// Unit aggregates; `None` if unknown.
    Unit(Option<(AdminUnit, Totals, Vec<UnitId>)>),
    /// Preview aggregates and the distinct current owners (`None` = unknown status).
    Preview(Totals, Vec<Option<UnitId>>),
    /// Consistency report.
    Report(GeoReport),
}

/// Consistency and topology report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GeoReport {
    /// Invariant violations (must be empty).
    pub errors: Vec<String>,
    /// Land cells with administrative status unknown.
    pub unknown_land_cells: u32,
    /// Leaf units whose cells form more than one 4-connected part (e.g. islands).
    pub fragmented_units: Vec<UnitId>,
    /// Units without cells in their subtree.
    pub empty_units: Vec<UnitId>,
}

impl GeoState {
    /// A state with all cells given; no units.
    pub fn new(cols: u32, rows: u32, mode: EditMode, cells: Vec<Cell>) -> Option<Self> {
        (cols > 0 && rows > 0 && cells.len() == cols as usize * rows as usize).then(|| Self {
            cols,
            rows,
            mode,
            cells,
            units: BTreeMap::new(),
            next_id: 1,
            history: Vec::new(),
            last_seq: 0,
        })
    }

    fn has_children(&self, unit: UnitId) -> bool {
        self.units.values().any(|u| u.parent == Some(unit))
    }

    fn owns_cells(&self, unit: UnitId) -> bool {
        self.cells.iter().any(|c| c.owner == Some(unit))
    }

    fn cells_of(&self, unit: UnitId) -> BTreeSet<CellId> {
        (0..self.cells.len() as u32)
            .filter(|&i| self.cells[i as usize].owner == Some(unit))
            .collect()
    }

    /// The unit and all its descendants.
    pub fn subtree(&self, unit: UnitId) -> BTreeSet<UnitId> {
        let mut out = BTreeSet::from([unit]);
        loop {
            let more: Vec<UnitId> = self
                .units
                .values()
                .filter(|u| u.parent.is_some_and(|p| out.contains(&p)) && !out.contains(&u.id))
                .map(|u| u.id)
                .collect();
            if more.is_empty() {
                return out;
            }
            out.extend(more);
        }
    }

    /// Aggregates of a set of cells.
    pub fn totals<'a>(&self, cells: impl IntoIterator<Item = &'a CellId>) -> Totals {
        let mut t = Totals::default();
        for &c in cells {
            if let Some(cell) = self.cells.get(c as usize) {
                t.cells += 1;
                t.population += cell.population;
                t.stocks += cell.stocks;
            }
        }
        t
    }

    /// Aggregates of a unit including its descendants.
    pub fn unit_totals(&self, unit: UnitId) -> Totals {
        let tree = self.subtree(unit);
        let cells: Vec<CellId> = (0..self.cells.len() as u32)
            .filter(|&i| {
                self.cells[i as usize]
                    .owner
                    .is_some_and(|o| tree.contains(&o))
            })
            .collect();
        self.totals(&cells)
    }

    /// Checks invariants and topology. `errors` is empty for every reachable state.
    pub fn report(&self) -> GeoReport {
        let mut r = GeoReport::default();
        for (i, c) in self.cells.iter().enumerate() {
            match (c.land, c.owner) {
                (false, Some(_)) => r.errors.push(format!("sea cell {i} has an owner")),
                (true, None) => r.unknown_land_cells += 1,
                (true, Some(o)) => match self.units.get(&o) {
                    None => r
                        .errors
                        .push(format!("cell {i} owned by missing unit {}", o.0)),
                    Some(_) if self.has_children(o) => r
                        .errors
                        .push(format!("cell {i} owned by non-leaf unit {}", o.0)),
                    Some(_) => {}
                },
                (false, None) => {}
            }
        }
        for u in self.units.values() {
            match (u.level, u.parent.and_then(|p| self.units.get(&p))) {
                (AdminLevel::Province, None) if u.parent.is_none() => {}
                (level, Some(p)) if p.level.child() == Some(level) => {}
                _ => r
                    .errors
                    .push(format!("unit {} has an invalid parent", u.id.0)),
            }
            if u.id.0 >= self.next_id {
                r.errors.push(format!("unit {} not below next id", u.id.0));
            }
            if self.unit_totals(u.id).cells == 0 {
                r.empty_units.push(u.id);
            }
            if !self.has_children(u.id) && self.parts(&self.cells_of(u.id)) > 1 {
                r.fragmented_units.push(u.id);
            }
        }
        r
    }

    /// Number of 4-connected parts; columns wrap at the antimeridian.
    fn parts(&self, cells: &BTreeSet<CellId>) -> u32 {
        let mut seen = BTreeSet::new();
        let mut parts = 0;
        for &start in cells {
            if !seen.insert(start) {
                continue;
            }
            parts += 1;
            let mut stack = vec![start];
            while let Some(c) = stack.pop() {
                let (row, col) = (c / self.cols, c % self.cols);
                let mut next = vec![
                    row * self.cols + (col + 1) % self.cols,
                    row * self.cols + (col + self.cols - 1) % self.cols,
                ];
                if row > 0 {
                    next.push(c - self.cols);
                }
                if row + 1 < self.rows {
                    next.push(c + self.cols);
                }
                for n in next {
                    if cells.contains(&n) && seen.insert(n) {
                        stack.push(n);
                    }
                }
            }
        }
        parts
    }

    fn check_name(name: &str) -> Result<(), CommandError> {
        let trimmed = name.trim();
        if trimmed.is_empty() || name.len() > MAX_NAME_BYTES || trimmed.len() != name.len() {
            return Err(CommandError::InvalidArgument(format!(
                "name must be 1..={MAX_NAME_BYTES} bytes without outer spaces"
            )));
        }
        Ok(())
    }

    fn unit(&self, id: UnitId) -> Result<&AdminUnit, CommandError> {
        self.units
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("unit {}", id.0)))
    }

    fn check_land_cells(&self, cells: &[CellId]) -> Result<(), CommandError> {
        if cells.is_empty() {
            return Err(CommandError::InvalidArgument("no cells".into()));
        }
        let mut unique = BTreeSet::new();
        for &c in cells {
            let cell = self
                .cells
                .get(c as usize)
                .ok_or_else(|| CommandError::UnknownTarget(format!("cell {c}")))?;
            if !cell.land {
                return Err(CommandError::InvalidArgument(format!("cell {c} is sea")));
            }
            if !unique.insert(c) {
                return Err(CommandError::InvalidArgument(format!(
                    "cell {c} listed twice"
                )));
            }
        }
        Ok(())
    }

    fn require_sandbox(&self) -> Result<(), CommandError> {
        if self.mode == EditMode::Sandbox {
            Ok(())
        } else {
            Err(CommandError::Unauthorized)
        }
    }

    /// Validates a command without side effects.
    pub fn validate(&self, command: &GeoCommand) -> Result<(), CommandError> {
        match command {
            GeoCommand::CreateUnit {
                level,
                name,
                parent,
            } => {
                Self::check_name(name)?;
                match (level, parent) {
                    (AdminLevel::Province, None) => Ok(()),
                    (AdminLevel::Province, Some(_)) => Err(CommandError::InvalidArgument(
                        "province without parent".into(),
                    )),
                    (_, None) => Err(CommandError::InvalidArgument(
                        "district and municipality need a parent".into(),
                    )),
                    (level, Some(p)) => {
                        let parent = self.unit(*p)?;
                        if parent.level.child() != Some(*level) {
                            return Err(CommandError::InvalidArgument(
                                "parent must be one level up".into(),
                            ));
                        }
                        if self.owns_cells(*p) {
                            return Err(CommandError::Conflict(
                                "parent owns cells directly; move them first".into(),
                            ));
                        }
                        Ok(())
                    }
                }
            }
            GeoCommand::RenameUnit { unit, name } => {
                Self::check_name(name)?;
                self.unit(*unit).map(|_| ())
            }
            GeoCommand::AssignCells { unit, cells } => {
                self.unit(*unit)?;
                if self.has_children(*unit) {
                    return Err(CommandError::Conflict(
                        "only units without sub-units own cells".into(),
                    ));
                }
                self.check_land_cells(cells)
            }
            GeoCommand::ClearCells { cells } => self.check_land_cells(cells),
            GeoCommand::SplitUnit { unit, cells, name } => {
                Self::check_name(name)?;
                self.unit(*unit)?;
                if self.has_children(*unit) {
                    return Err(CommandError::Conflict(
                        "split a unit without sub-units".into(),
                    ));
                }
                self.check_land_cells(cells)?;
                let own = self.cells_of(*unit);
                if cells.iter().any(|c| !own.contains(c)) {
                    return Err(CommandError::InvalidArgument(
                        "cells must belong to the unit".into(),
                    ));
                }
                if cells.len() == own.len() {
                    return Err(CommandError::InvalidArgument(
                        "keep at least one cell in the unit".into(),
                    ));
                }
                Ok(())
            }
            GeoCommand::MergeUnits { from, into } => {
                let (f, i) = (self.unit(*from)?, self.unit(*into)?);
                if from == into || f.level != i.level {
                    return Err(CommandError::InvalidArgument(
                        "merge two different units of the same level".into(),
                    ));
                }
                // A leaf receiving children (or a parent receiving cells) would break the hierarchy.
                if (self.owns_cells(*from) && self.has_children(*into))
                    || (self.has_children(*from) && self.owns_cells(*into))
                {
                    return Err(CommandError::Conflict(
                        "one unit has sub-units, the other owns cells".into(),
                    ));
                }
                Ok(())
            }
            GeoCommand::SetTerrain { cells, .. } => {
                self.require_sandbox()?;
                self.check_land_cells(cells)
            }
            GeoCommand::AddDeposit { cell, deposit } => {
                self.require_sandbox()?;
                self.check_land_cells(&[*cell])?;
                if deposit.kind.trim().is_empty() || deposit.kind.len() > 40 || deposit.amount == 0
                {
                    return Err(CommandError::InvalidArgument(
                        "deposit needs a kind and an amount".into(),
                    ));
                }
                Ok(())
            }
            GeoCommand::Undo => {
                if self.history.is_empty() {
                    Err(CommandError::Conflict("nothing to undo".into()))
                } else {
                    Ok(())
                }
            }
        }
    }

    fn set_owner(&mut self, cell: CellId, owner: Option<UnitId>, inv: &mut Vec<Inverse>) -> bool {
        let slot = &mut self.cells[cell as usize].owner;
        if *slot == owner {
            return false;
        }
        inv.push(Inverse::SetOwner(cell, *slot));
        *slot = owner;
        true
    }

    fn new_unit(
        &mut self,
        level: AdminLevel,
        name: String,
        parent: Option<UnitId>,
        inv: &mut Vec<Inverse>,
    ) -> UnitId {
        inv.push(Inverse::SetNextId(self.next_id));
        let id = UnitId(self.next_id);
        self.next_id += 1;
        self.units.insert(
            id,
            AdminUnit {
                id,
                level,
                name,
                parent,
            },
        );
        inv.push(Inverse::RemoveUnit(id));
        id
    }

    /// Applies a validated command atomically; returns the events.
    ///
    /// # Panics
    /// If the command was not validated against this state.
    pub fn apply(&mut self, command: &GeoCommand) -> Vec<GeoEvent> {
        debug_assert!(self.validate(command).is_ok(), "apply without validate");
        let mut inv = Vec::new();
        let mut units = Vec::new();
        let mut moved = 0u32;
        match command {
            GeoCommand::Undo => {
                let tx = self.history.pop().expect("validated");
                for op in tx.inverse.into_iter().rev() {
                    match op {
                        Inverse::SetOwner(c, o) => self.cells[c as usize].owner = o,
                        Inverse::RemoveUnit(u) => {
                            self.units.remove(&u);
                        }
                        Inverse::RestoreUnit(u) => {
                            self.units.insert(u.id, u);
                        }
                        Inverse::SetName(u, n) => self.units.get_mut(&u).expect("unit").name = n,
                        Inverse::SetParent(u, p) => {
                            self.units.get_mut(&u).expect("unit").parent = p
                        }
                        Inverse::SetTerrain(c, t) => self.cells[c as usize].terrain = t,
                        Inverse::PopDeposit(c) => {
                            self.cells[c as usize].deposits.pop();
                        }
                        Inverse::SetNextId(n) => self.next_id = n,
                    }
                }
                self.last_seq = tx.seq - 1;
                debug_assert!(self.report().errors.is_empty());
                return vec![GeoEvent::Undone { seq: tx.seq }];
            }
            GeoCommand::CreateUnit {
                level,
                name,
                parent,
            } => {
                units.push(self.new_unit(*level, name.clone(), *parent, &mut inv));
            }
            GeoCommand::RenameUnit { unit, name } => {
                let u = self.units.get_mut(unit).expect("validated");
                inv.push(Inverse::SetName(
                    *unit,
                    std::mem::replace(&mut u.name, name.clone()),
                ));
                units.push(*unit);
            }
            GeoCommand::AssignCells { unit, cells } => {
                units.push(*unit);
                for &c in cells {
                    moved += u32::from(self.set_owner(c, Some(*unit), &mut inv));
                }
            }
            GeoCommand::ClearCells { cells } => {
                for &c in cells {
                    moved += u32::from(self.set_owner(c, None, &mut inv));
                }
            }
            GeoCommand::SplitUnit { unit, cells, name } => {
                let src = self.units[unit].clone();
                let new = self.new_unit(src.level, name.clone(), src.parent, &mut inv);
                units.extend([*unit, new]);
                for &c in cells {
                    moved += u32::from(self.set_owner(c, Some(new), &mut inv));
                }
            }
            GeoCommand::MergeUnits { from, into } => {
                units.extend([*from, *into]);
                for c in self.cells_of(*from) {
                    moved += u32::from(self.set_owner(c, Some(*into), &mut inv));
                }
                let children: Vec<UnitId> = self
                    .units
                    .values()
                    .filter(|u| u.parent == Some(*from))
                    .map(|u| u.id)
                    .collect();
                for child in children {
                    inv.push(Inverse::SetParent(child, Some(*from)));
                    self.units.get_mut(&child).expect("child").parent = Some(*into);
                }
                let removed = self.units.remove(from).expect("validated");
                inv.push(Inverse::RestoreUnit(removed));
            }
            GeoCommand::SetTerrain { cells, terrain } => {
                for &c in cells {
                    let slot = &mut self.cells[c as usize].terrain;
                    if *slot != *terrain {
                        inv.push(Inverse::SetTerrain(c, *slot));
                        *slot = *terrain;
                    }
                }
            }
            GeoCommand::AddDeposit { cell, deposit } => {
                self.cells[*cell as usize].deposits.push(deposit.clone());
                inv.push(Inverse::PopDeposit(*cell));
            }
        }
        self.last_seq += 1;
        self.history.push(EditTransaction {
            seq: self.last_seq,
            inverse: inv,
        });
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
        debug_assert!(
            self.report().errors.is_empty(),
            "{:?}",
            self.report().errors
        );
        vec![GeoEvent::Edited {
            seq: self.last_seq,
            units,
            cells: moved,
        }]
    }

    /// Validates and applies in one step.
    pub fn execute(&mut self, command: &GeoCommand) -> Result<Vec<GeoEvent>, CommandError> {
        self.validate(command)?;
        Ok(self.apply(command))
    }

    /// Answers a read-only query.
    pub fn answer(&self, query: &GeoQuery) -> GeoAnswer {
        match query {
            GeoQuery::Unit(id) => GeoAnswer::Unit(self.units.get(id).map(|u| {
                let children = self
                    .units
                    .values()
                    .filter(|c| c.parent == Some(*id))
                    .map(|c| c.id)
                    .collect();
                (u.clone(), self.unit_totals(*id), children)
            })),
            GeoQuery::Preview(cells) => {
                let owners: BTreeSet<Option<UnitId>> = cells
                    .iter()
                    .filter_map(|&c| self.cells.get(c as usize))
                    .filter(|c| c.land)
                    .map(|c| c.owner)
                    .collect();
                GeoAnswer::Preview(self.totals(cells), owners.into_iter().collect())
            }
            GeoQuery::Report => GeoAnswer::Report(self.report()),
        }
    }
}

// --- core Domain (saves, replays, deterministic command order) -----------------------

/// The geography editor as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct GeographyDomain;

impl Domain for GeographyDomain {
    const SCHEMA_ID: &'static str = "kod.geography";
    const SCHEMA_VERSION: u32 = 1;
    type State = GeoState;
    type Command = GeoCommand;
    type Event = GeoEvent;
    type Query = GeoQuery;
    type Answer = GeoAnswer;

    fn validate(
        state: &GeoState,
        _actor: ActorId,
        command: &GeoCommand,
    ) -> Result<(), CommandError> {
        state.validate(command)
    }

    fn apply(
        state: &mut GeoState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        command: &GeoCommand,
        events: &mut Vec<GeoEvent>,
    ) {
        events.extend(state.apply(command));
    }

    fn query(state: &GeoState, query: &GeoQuery) -> GeoAnswer {
        state.answer(query)
    }
}

impl Encode for GeoCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::CreateUnit {
                level,
                name,
                parent,
            } => {
                enc.put(&0u8);
                enc.put(level);
                enc.put(name);
                enc.put(parent);
            }
            Self::RenameUnit { unit, name } => {
                enc.put(&1u8);
                enc.put(unit);
                enc.put(name);
            }
            Self::AssignCells { unit, cells } => {
                enc.put(&2u8);
                enc.put(unit);
                enc.put(cells);
            }
            Self::ClearCells { cells } => {
                enc.put(&3u8);
                enc.put(cells);
            }
            Self::SplitUnit { unit, cells, name } => {
                enc.put(&4u8);
                enc.put(unit);
                enc.put(cells);
                enc.put(name);
            }
            Self::MergeUnits { from, into } => {
                enc.put(&5u8);
                enc.put(from);
                enc.put(into);
            }
            Self::SetTerrain { cells, terrain } => {
                enc.put(&6u8);
                enc.put(cells);
                enc.put(terrain);
            }
            Self::AddDeposit { cell, deposit } => {
                enc.put(&7u8);
                enc.put(cell);
                enc.put(deposit);
            }
            Self::Undo => enc.put(&8u8),
        }
    }
}

impl Decode for GeoCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::CreateUnit {
                level: dec.get()?,
                name: dec.get()?,
                parent: dec.get()?,
            },
            1 => Self::RenameUnit {
                unit: dec.get()?,
                name: dec.get()?,
            },
            2 => Self::AssignCells {
                unit: dec.get()?,
                cells: dec.get()?,
            },
            3 => Self::ClearCells { cells: dec.get()? },
            4 => Self::SplitUnit {
                unit: dec.get()?,
                cells: dec.get()?,
                name: dec.get()?,
            },
            5 => Self::MergeUnits {
                from: dec.get()?,
                into: dec.get()?,
            },
            6 => Self::SetTerrain {
                cells: dec.get()?,
                terrain: dec.get()?,
            },
            7 => Self::AddDeposit {
                cell: dec.get()?,
                deposit: dec.get()?,
            },
            8 => Self::Undo,
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "GeoCommand",
                    tag: u32::from(tag),
                });
            }
        })
    }
}

impl Encode for GeoEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Edited { seq, units, cells } => {
                enc.put(&0u8);
                enc.put(seq);
                enc.put(units);
                enc.put(cells);
            }
            Self::Undone { seq } => {
                enc.put(&1u8);
                enc.put(seq);
            }
        }
    }
}

impl Decode for GeoEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Edited {
                seq: dec.get()?,
                units: dec.get()?,
                cells: dec.get()?,
            },
            1 => Self::Undone { seq: dec.get()? },
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "GeoEvent",
                    tag: u32::from(tag),
                });
            }
        })
    }
}
