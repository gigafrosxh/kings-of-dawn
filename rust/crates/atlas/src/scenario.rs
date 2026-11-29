//! Bridge to the F-01 scenario selection ([`AtlasSource`], #11, #79).
//!
//! F-01 expects one [`PolityRecord`] per id with a single validity interval.
//! A polity's assertions are merged while they are contiguous (e.g. renamed:
//! latest name, weakest quality). When the source leaves a gap, every further
//! contiguous run becomes its own record with a derived id
//! (`polity + run * RUN_ID_STRIDE`), so the selection never shows a polity in
//! years without data. [`ScenarioView::atlas_polity`] maps back.
//!
//! Only polities with de facto territory are offered; composite entities that
//! exist only on the de jure layer (e.g. "(British Empire)") are not countries
//! one can start as.

use std::collections::BTreeSet;

use kod_scenario::atlas::{
    AtlasSource, CoverageGap, DatasetVersion, PolityId, PolityRecord, content_checksum,
};

use crate::atlas::Atlas;
use crate::model::Layer;

/// Offset between the ids of separate runs of one polity.
pub const RUN_ID_STRIDE: u32 = 0x0100_0000;

/// F-01 view of an [`Atlas`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioView {
    dataset_id: String,
    dataset_version: String,
    polities: Vec<PolityRecord>,
    gaps: Vec<CoverageGap>,
}

impl ScenarioView {
    /// Builds the view (see module docs).
    pub fn new(atlas: &Atlas) -> Self {
        let rulers: BTreeSet<PolityId> = atlas
            .borders()
            .iter()
            .filter(|b| b.layer == Layer::DeFacto)
            .map(|b| b.polity)
            .collect();
        let mut polities: Vec<PolityRecord> = Vec::new();
        let mut run = 0u32;
        // Assertions are sorted by (polity, interval) and never overlap.
        for a in atlas
            .polities()
            .iter()
            .filter(|a| rulers.contains(&a.polity))
        {
            match polities.last_mut() {
                Some(rec)
                    if Self::atlas_polity(rec.id) == a.polity
                        && rec.valid_to == a.interval.from() =>
                {
                    rec.valid_to = a.interval.to();
                    rec.name = a.name.clone();
                    rec.quality = rec.quality.min(a.quality);
                }
                last => {
                    run = match last {
                        Some(rec) if Self::atlas_polity(rec.id) == a.polity => run + 1,
                        _ => 0,
                    };
                    polities.push(PolityRecord {
                        id: PolityId::new(a.polity.get() + run * RUN_ID_STRIDE),
                        name: a.name.clone(),
                        valid_from: a.interval.from(),
                        valid_to: a.interval.to(),
                        quality: a.quality,
                    });
                }
            }
        }
        polities.sort_by_key(|p| p.id);
        Self {
            dataset_id: atlas.dataset_id().to_string(),
            dataset_version: atlas.dataset_version().to_string(),
            polities,
            gaps: atlas.gaps().to_vec(),
        }
    }

    /// Atlas polity behind a scenario record id.
    pub const fn atlas_polity(id: PolityId) -> PolityId {
        PolityId::new(id.get() % RUN_ID_STRIDE)
    }
}

impl AtlasSource for ScenarioView {
    /// The checksum follows the F-01 contract (records + gaps), so
    /// `AtlasSnapshot::capture` can verify it.
    fn dataset(&self) -> DatasetVersion {
        DatasetVersion {
            id: self.dataset_id.clone(),
            version: self.dataset_version.clone(),
            checksum: content_checksum(&self.polities, &self.gaps),
        }
    }

    fn polities(&self) -> Vec<PolityRecord> {
        self.polities.clone()
    }

    fn gaps(&self) -> Vec<CoverageGap> {
        self.gaps.clone()
    }
}
