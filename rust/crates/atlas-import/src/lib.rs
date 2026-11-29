//! Offline import of GeoJSON polity data into the F-02 atlas format (#12).
//!
//! - [`json`]: minimal JSON reader keeping numbers as text.
//! - [`decimal`]: exact decimal → micro-degree conversion (no floats).
//! - [`import`]: FeatureCollection → [`kod_atlas::Atlas`] plus [`import::ImportReport`].
//! - [`config`]: JSON import configuration, source data from the manifest.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![warn(missing_docs)]

pub mod config;
pub mod decimal;
pub mod import;
pub mod json;
