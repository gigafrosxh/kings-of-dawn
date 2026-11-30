//! F-06 flags, coats of arms, anthems and symbols (#16).
//!
//! Symbols are vector layers (see [`model`]); the raster preview
//! ([`render`]) and the SVG export ([`svg`]) both derive from the same
//! primitives. Imported SVG is sanitised and needs a licence. The registry
//! keeps one flag, an optional coat of arms and an optional anthem per owner
//! (an F-05 polity id) and bumps a revision on every change so all views can
//! refresh.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod model;
pub mod render;
pub mod svg;
pub mod text;

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

pub use model::{AnthemMedia, MediaLicense, ShieldShape, SymbolAsset, VectorLayer};

/// Symbols of one owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emblems {
    /// Flag.
    pub flag: SymbolAsset,
    /// Coat of arms.
    pub arms: Option<SymbolAsset>,
    /// Anthem.
    pub anthem: Option<AnthemMedia>,
    /// Revision, increased on every change (views compare it).
    pub revision: u32,
}

/// Authoritative state: emblems by owner id (F-05 polity).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SymbolState {
    /// Emblems by owner.
    pub emblems: BTreeMap<u32, Emblems>,
}

/// Which symbol of an owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// The flag.
    Flag = 0,
    /// The coat of arms.
    Arms = 1,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolCommand {
    /// Replace a symbol (editor result) of `owner`.
    Set(u32, Slot, SymbolAsset),
    /// Import a sanitised SVG with licence into a slot.
    ImportSvg(u32, Slot, String, MediaLicense),
    /// Remove the coat of arms.
    ClearArms(u32),
    /// Set or clear the anthem.
    SetAnthem(u32, Option<AnthemMedia>),
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolEvent {
    /// Emblems of an owner changed to this revision.
    Changed(u32, u32),
}

impl SymbolState {
    fn check_anthem(a: &AnthemMedia) -> Result<(), CommandError> {
        let file_ok = !a.file.is_empty()
            && a.file.len() <= 120
            && !a.file.contains(['/', '\\', ':'])
            && !a.file.starts_with('.')
            && [".ogg", ".wav", ".mp3", ".flac"]
                .iter()
                .any(|e| a.file.to_ascii_lowercase().ends_with(e));
        if a.title.trim().is_empty() || a.title.len() > 120 || !file_ok || !a.license.is_valid() {
            return Err(CommandError::InvalidArgument(
                "anthem needs title, a plain .ogg/.wav/.mp3/.flac file name and a valid licence"
                    .into(),
            ));
        }
        Ok(())
    }

    /// Validates without side effects.
    pub fn validate(&self, c: &SymbolCommand) -> Result<(), CommandError> {
        match c {
            SymbolCommand::Set(owner, slot, asset) => {
                if *owner == 0 {
                    return Err(CommandError::InvalidArgument("owner 0".into()));
                }
                asset.validate().map_err(CommandError::InvalidArgument)?;
                match (slot, asset.shield) {
                    (Slot::Flag, Some(_)) => {
                        Err(CommandError::InvalidArgument("flags have no shield".into()))
                    }
                    (Slot::Arms, None) => Err(CommandError::InvalidArgument(
                        "coats of arms need a shield shape".into(),
                    )),
                    _ => Ok(()),
                }
            }
            SymbolCommand::ImportSvg(owner, slot, text, license) => {
                if !license.is_valid() {
                    return Err(CommandError::InvalidArgument(
                        "imported media need source, author and an accepted licence".into(),
                    ));
                }
                let imported = svg::import(text).map_err(CommandError::InvalidArgument)?;
                let mut asset = svg::to_asset(&imported, license.clone());
                if *slot == Slot::Arms && asset.shield.is_none() {
                    asset.shield = Some(ShieldShape::Heater);
                }
                if *slot == Slot::Flag {
                    asset.shield = None;
                }
                self.validate(&SymbolCommand::Set(*owner, *slot, asset))
            }
            SymbolCommand::ClearArms(owner) | SymbolCommand::SetAnthem(owner, None) => {
                if self.emblems.contains_key(owner) {
                    Ok(())
                } else {
                    Err(CommandError::UnknownTarget(format!("owner {owner}")))
                }
            }
            SymbolCommand::SetAnthem(owner, Some(a)) => {
                if *owner == 0 {
                    return Err(CommandError::InvalidArgument("owner 0".into()));
                }
                Self::check_anthem(a)
            }
        }
    }

    fn entry(&mut self, owner: u32) -> &mut Emblems {
        self.emblems.entry(owner).or_insert_with(|| Emblems {
            flag: SymbolAsset::flag(0x808080),
            arms: None,
            anthem: None,
            revision: 0,
        })
    }

    /// Applies a validated command.
    pub fn apply(&mut self, c: &SymbolCommand) -> Vec<SymbolEvent> {
        debug_assert!(self.validate(c).is_ok());
        let owner = match c {
            SymbolCommand::Set(owner, slot, asset) => {
                let e = self.entry(*owner);
                match slot {
                    Slot::Flag => e.flag = asset.clone(),
                    Slot::Arms => e.arms = Some(asset.clone()),
                }
                *owner
            }
            SymbolCommand::ImportSvg(owner, slot, text, license) => {
                let imported = svg::import(text).expect("validated");
                let mut asset = svg::to_asset(&imported, license.clone());
                match slot {
                    Slot::Flag => {
                        asset.shield = None;
                        self.entry(*owner).flag = asset;
                    }
                    Slot::Arms => {
                        asset.shield = asset.shield.or(Some(ShieldShape::Heater));
                        self.entry(*owner).arms = Some(asset);
                    }
                }
                *owner
            }
            SymbolCommand::ClearArms(owner) => {
                self.entry(*owner).arms = None;
                *owner
            }
            SymbolCommand::SetAnthem(owner, a) => {
                self.entry(*owner).anthem = a.clone();
                *owner
            }
        };
        let e = self.entry(owner);
        e.revision = e.revision.wrapping_add(1);
        vec![SymbolEvent::Changed(owner, e.revision)]
    }

    /// Validates and applies.
    pub fn execute(&mut self, c: &SymbolCommand) -> Result<Vec<SymbolEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }
}

/// F-06 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct SymbolDomain;

impl Domain for SymbolDomain {
    const SCHEMA_ID: &'static str = "kod.symbol";
    const SCHEMA_VERSION: u32 = 1;
    type State = SymbolState;
    type Command = SymbolCommand;
    type Event = SymbolEvent;
    type Query = u32;
    type Answer = Option<Emblems>;

    fn validate(
        state: &SymbolState,
        _actor: ActorId,
        c: &SymbolCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut SymbolState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &SymbolCommand,
        events: &mut Vec<SymbolEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &SymbolState, owner: &u32) -> Option<Emblems> {
        state.emblems.get(owner).cloned()
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for Slot {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&(*self as u8));
    }
}
impl Decode for Slot {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        match dec.get::<u8>()? {
            0 => Ok(Self::Flag),
            1 => Ok(Self::Arms),
            t => Err(DecodeError::InvalidTag {
                ty: "Slot",
                tag: u32::from(t),
            }),
        }
    }
}
impl Encode for Emblems {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.flag);
        enc.put(&self.arms);
        enc.put(&self.anthem);
        enc.put(&self.revision);
    }
}
impl Decode for Emblems {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            flag: dec.get()?,
            arms: dec.get()?,
            anthem: dec.get()?,
            revision: dec.get()?,
        })
    }
}
impl Encode for SymbolState {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.emblems);
    }
}
impl Decode for SymbolState {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            emblems: dec.get()?,
        })
    }
}
impl Encode for SymbolCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Set(o, s, a) => {
                enc.put(&0u8);
                enc.put(o);
                enc.put(s);
                enc.put(a);
            }
            Self::ImportSvg(o, s, t, l) => {
                enc.put(&1u8);
                enc.put(o);
                enc.put(s);
                enc.put(t);
                enc.put(l);
            }
            Self::ClearArms(o) => {
                enc.put(&2u8);
                enc.put(o);
            }
            Self::SetAnthem(o, a) => {
                enc.put(&3u8);
                enc.put(o);
                enc.put(a);
            }
        }
    }
}
impl Decode for SymbolCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match dec.get::<u8>()? {
            0 => Self::Set(dec.get()?, dec.get()?, dec.get()?),
            1 => Self::ImportSvg(dec.get()?, dec.get()?, dec.get()?, dec.get()?),
            2 => Self::ClearArms(dec.get()?),
            3 => Self::SetAnthem(dec.get()?, dec.get()?),
            t => {
                return Err(DecodeError::InvalidTag {
                    ty: "SymbolCommand",
                    tag: u32::from(t),
                });
            }
        })
    }
}
impl Encode for SymbolEvent {
    fn encode(&self, enc: &mut Encoder) {
        let Self::Changed(o, r) = self;
        enc.put(o);
        enc.put(r);
    }
}
impl Decode for SymbolEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self::Changed(dec.get()?, dec.get()?))
    }
}
