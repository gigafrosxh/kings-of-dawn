//! F-04 geography and province editor (#14).
//!
//! Cells are grouped into provinces, districts and municipalities. Every land
//! cell has exactly one leaf owner or the status unknown; sea cells are never
//! owned. Every edit is one atomic transaction with recorded inverse
//! operations, so `Undo` restores the previous state bit for bit. Population,
//! stocks, terrain and deposits stay attached to cells, which is why split and
//! merge cannot lose them. Terrain and deposits are editable only in sandbox
//! mode.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod editor;
pub mod model;
pub mod seed;

pub use editor::{GeoAnswer, GeoCommand, GeoEvent, GeoQuery, GeoReport, GeographyDomain, Totals};
pub use model::{
    AdminLevel, AdminUnit, Cell, CellId, EditMode, GeoState, ResourceDeposit, Terrain, UnitId,
};
