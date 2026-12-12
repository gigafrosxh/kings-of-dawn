//! Game saves: manifest, snapshot and command log in one checksummed file.
//!
//! Layout (schema [`SCHEMA_VERSION`], integers little-endian, codec of
//! [`kod_core`]):
//!
//! | Field     | Encoding                                              |
//! |-----------|-------------------------------------------------------|
//! | magic     | 8 bytes `KODGAME\0`                                   |
//! | schema    | `u32`                                                 |
//! | manifest  | [`SaveManifest`]                                      |
//! | snapshot  | bytes (`u32` length): canonical [`Game`] at the base  |
//! | log       | [`GameCommand`]s applied since the snapshot           |
//! | modules   | map key → bytes: host module states (schema 2, #167)  |
//! | checksum  | `u128`, FNV-1a/128 over all previous bytes            |
//!
//! Loading checks magic, schema and checksum, decodes the snapshot, replays
//! the log and compares the result with the manifest's state hash: a
//! restored game is exactly the saved one, and a damaged or edited file is
//! rejected. Older schemas pass through [`migrate`] before decoding.
//!
//! Modules are the saved states of the host's other registries (e.g.
//! `polity`, `settlement`), each the output of that module's own
//! `kod_*_save`. The game core stores them under the checksum and hands
//! them back unchanged; each module checks its own bytes when the host
//! restores it. Schema 1 saves (v1.0.0-rc.1) migrate with no modules.

use std::collections::BTreeMap;
use std::fmt;

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder, SimDate, StateHash};

use crate::{Game, GameCommand, RuleSet};

/// File magic.
pub const MAGIC: [u8; 8] = *b"KODGAME\0";
/// Current schema.
pub const SCHEMA_VERSION: u32 = 2;
/// Longest log kept in a save; a longer one starts a new snapshot.
pub const MAX_LOG: usize = 4_096;
/// Longest save name in bytes.
pub const MAX_NAME: usize = 64;
/// Most host modules in one save.
pub const MAX_MODULES: usize = 32;
/// Longest module key in bytes (lower-case ASCII letters, digits, `_`).
pub const MAX_MODULE_KEY: usize = 32;

/// Host module states by key (see the module documentation).
pub type Modules = BTreeMap<String, Vec<u8>>;

fn check_modules(modules: &Modules) -> bool {
    modules.len() <= MAX_MODULES
        && modules.keys().all(|k| {
            !k.is_empty()
                && k.len() <= MAX_MODULE_KEY
                && k.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

/// Whether `key` is a valid module key.
pub fn valid_module_key(key: &str) -> bool {
    check_modules(&Modules::from([(key.to_owned(), Vec::new())]))
}

/// Kind of save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveKind {
    /// Saved by the player.
    Manual,
    /// Written by the autosave.
    Auto,
    /// A branch of another save.
    Fork,
}

impl SaveKind {
    fn tag(self) -> u8 {
        match self {
            Self::Manual => 0,
            Self::Auto => 1,
            Self::Fork => 2,
        }
    }

    /// Kind of a stable tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Manual),
            1 => Some(Self::Auto),
            2 => Some(Self::Fork),
            _ => None,
        }
    }
}

/// Describes a save without loading the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveManifest {
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: SaveKind,
    /// Save this one branched from (forks), if any.
    pub parent: Option<String>,
    /// Game date when saved.
    pub date: SimDate,
    /// Rules.
    pub rules: RuleSet,
    /// State hash of the saved game.
    pub hash: StateHash,
    /// Commands in the log.
    pub commands: u32,
}

/// Save failure. Loading never yields a partially restored game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// Not a Kings of Dawn game save.
    BadMagic,
    /// Written by a newer (or unknown) schema.
    UnsupportedSchema(u32),
    /// Checksum mismatch: damaged or truncated.
    Corrupted,
    /// Structurally invalid content.
    Decode(DecodeError),
    /// The log no longer applies to the snapshot.
    ReplayFailed(String),
    /// Replay result differs from the saved state.
    StateHashMismatch,
    /// Invalid name.
    Name,
    /// Invalid module keys or too many modules.
    Modules,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => f.write_str("not a game save"),
            Self::UnsupportedSchema(v) => write!(f, "unsupported save schema {v}"),
            Self::Corrupted => f.write_str("save damaged (checksum)"),
            Self::Decode(e) => write!(f, "save invalid: {e:?}"),
            Self::ReplayFailed(e) => write!(f, "save log does not replay: {e}"),
            Self::StateHashMismatch => f.write_str("save state hash differs after replay"),
            Self::Name => f.write_str("save name must be 1 to 64 bytes"),
            Self::Modules => {
                f.write_str("save modules: at most 32, keys 1 to 32 bytes of a-z, 0-9, _")
            }
        }
    }
}

impl std::error::Error for SaveError {}

impl From<DecodeError> for SaveError {
    fn from(e: DecodeError) -> Self {
        Self::Decode(e)
    }
}

/// A loaded save.
#[derive(Debug, Clone)]
pub struct LoadedSave {
    /// Manifest.
    pub manifest: SaveManifest,
    /// Snapshot the log starts from.
    pub base: Game,
    /// Log since the snapshot.
    pub log: Vec<GameCommand>,
    /// Restored game (snapshot + log).
    pub game: Game,
    /// Host module states (empty for schema 1).
    pub modules: Modules,
}

fn checksum(bytes: &[u8]) -> u128 {
    StateHash::of_bytes(bytes).0
}

/// Writes a save of `game`, which `log` reaches from `base`. A log longer
/// than [`MAX_LOG`] is folded into a new snapshot (the current game).
/// `modules` are stored unchanged.
pub fn write(
    name: &str,
    kind: SaveKind,
    parent: Option<&str>,
    base: &Game,
    log: &[GameCommand],
    game: &Game,
    modules: &Modules,
) -> Result<Vec<u8>, SaveError> {
    if name.is_empty() || name.len() > MAX_NAME || parent.is_some_and(|p| p.len() > MAX_NAME) {
        return Err(SaveError::Name);
    }
    if !check_modules(modules) {
        return Err(SaveError::Modules);
    }
    let (base, log): (&Game, &[GameCommand]) = if log.len() > MAX_LOG {
        (game, &[])
    } else {
        (base, log)
    };
    let manifest = SaveManifest {
        name: name.to_owned(),
        kind,
        parent: parent.map(str::to_owned),
        date: game.clock().date,
        rules: game.rules(),
        hash: game.state_hash(),
        commands: log.len() as u32,
    };
    let mut enc = Encoder::new();
    enc.put_raw(&MAGIC);
    enc.put(&SCHEMA_VERSION);
    enc.put(&manifest);
    enc.put(&base.to_canonical_bytes());
    enc.put(log);
    enc.put(modules);
    let sum = checksum(enc.as_bytes());
    enc.put(&sum);
    Ok(enc.finish())
}

fn header(bytes: &[u8]) -> Result<(u32, &[u8]), SaveError> {
    if bytes.len() < MAGIC.len() + 4 + 16 || bytes[..MAGIC.len()] != MAGIC {
        return Err(SaveError::BadMagic);
    }
    let (data, sum) = bytes.split_at(bytes.len() - 16);
    let mut dec = Decoder::new(&data[MAGIC.len()..]);
    let schema: u32 = dec.get()?;
    if schema > SCHEMA_VERSION || schema == 0 {
        return Err(SaveError::UnsupportedSchema(schema));
    }
    let stored = u128::from_le_bytes(sum.try_into().expect("16 bytes"));
    if checksum(data) != stored {
        return Err(SaveError::Corrupted);
    }
    Ok((schema, &data[MAGIC.len() + 4..]))
}

/// Brings the body of an older schema to the current one. Schema 1 is the
/// first; later schemas add their step here (each step one version up).
pub fn migrate(schema: u32, body: &[u8]) -> Result<Vec<u8>, SaveError> {
    match schema {
        SCHEMA_VERSION => Ok(body.to_vec()),
        // Schema 1 (v1.0.0-rc.1) had no modules: append an empty map.
        1 => {
            let mut enc = Encoder::new();
            enc.put_raw(body);
            enc.put(&Modules::new());
            Ok(enc.finish())
        }
        other => Err(SaveError::UnsupportedSchema(other)),
    }
}

/// Reads only the manifest (checked: magic, schema, checksum).
pub fn read_manifest(bytes: &[u8]) -> Result<SaveManifest, SaveError> {
    let (schema, body) = header(bytes)?;
    let body = migrate(schema, body)?;
    Ok(Decoder::new(&body).get()?)
}

/// Loads and verifies a save.
pub fn read(bytes: &[u8]) -> Result<LoadedSave, SaveError> {
    let (schema, body) = header(bytes)?;
    let body = migrate(schema, body)?;
    let mut dec = Decoder::new(&body);
    let manifest: SaveManifest = dec.get()?;
    let snapshot: Vec<u8> = dec.get()?;
    let log: Vec<GameCommand> = dec.get()?;
    let modules: Modules = dec.get()?;
    dec.finish()?;
    if !check_modules(&modules) {
        return Err(SaveError::Modules);
    }
    let base = Game::decode(&mut Decoder::new(&snapshot))?;
    if log.len() > MAX_LOG || manifest.commands as usize != log.len() {
        return Err(SaveError::Decode(DecodeError::Invalid("log length")));
    }
    let mut game = base.clone();
    for c in &log {
        game.execute(c)
            .map_err(|e| SaveError::ReplayFailed(e.to_string()))?;
    }
    if game.state_hash() != manifest.hash
        || game.clock().date != manifest.date
        || game.rules() != manifest.rules
    {
        return Err(SaveError::StateHashMismatch);
    }
    Ok(LoadedSave {
        manifest,
        base,
        log,
        game,
        modules,
    })
}

impl Encode for SaveManifest {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.name);
        enc.put(&self.kind.tag());
        enc.put(&self.parent);
        enc.put(&self.date);
        enc.put(&super::mode_tag(self.rules.mode));
        enc.put(&self.rules.complexity.tag());
        enc.put(&self.hash.0);
        enc.put(&self.commands);
    }
}

impl Decode for SaveManifest {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let name: String = dec.get()?;
        let kind = SaveKind::from_tag(dec.get()?).ok_or(DecodeError::Invalid("save kind"))?;
        let parent: Option<String> = dec.get()?;
        if name.is_empty()
            || name.len() > MAX_NAME
            || parent.as_ref().is_some_and(|p| p.len() > MAX_NAME)
        {
            return Err(DecodeError::Invalid("save name"));
        }
        let date = dec.get()?;
        let mode = match dec.get::<u8>()? {
            0 => kod_ai::Mode::Realism,
            1 => kod_ai::Mode::Sandbox,
            _ => return Err(DecodeError::Invalid("mode")),
        };
        let complexity =
            crate::Complexity::from_tag(dec.get()?).ok_or(DecodeError::Invalid("complexity"))?;
        Ok(Self {
            name,
            kind,
            parent,
            date,
            rules: RuleSet { mode, complexity },
            hash: StateHash(dec.get()?),
            commands: dec.get()?,
        })
    }
}
