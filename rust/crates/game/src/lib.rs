//! F-39 game session (#49): game clock, rule set, observer mode, autosaves,
//! manual saves, fork and replay over the F-35 world ([`kod_ai::AiWorld`]).
//!
//! A [`Game`] couples the [`GameClock`] (a calendar day, pause and speed
//! 1–5) and the [`RuleSet`] (realism or sandbox, complexity) with the
//! authoritative [`AiWorld`]. Time advances only through [`GameCommand`]s:
//! [`GameCommand::Advance`] lets days pass (the host's real-time driver sends
//! it while the game runs) and closes every month it crosses
//! ([`AiCommand::AdvanceMonth`]: AI turns, diplomacy, fiscal year).
//! [`GameCommand::JumpTo`] moves to a later date in one step and exists only
//! in the sandbox. There is no fixed end date; the clock stops one month
//! before the last month the world supports.
//!
//! Dates use astronomical years inside ([`SimDate`]); the day after
//! 31 December 1 BC (year 0) is 1 January AD 1, and the display
//! ([`SimDate::era_year`]) never shows a year zero.
//!
//! Saves ([`save`]) hold a [`SaveManifest`], a snapshot and the command log
//! since that snapshot. Loading replays the log and compares the state hash,
//! so a restored game continues exactly and a damaged file is recognised.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod save;

use kod_ai::{AiCommand, AiEvent, AiWorld, Control, Mode, Period, PolityRef};
use kod_core::{CommandError, Decode, DecodeError, Decoder, Encode, Encoder, SimDate, StateHash};

pub use save::{SaveError, SaveKind, SaveManifest};

/// Fastest speed step.
pub const MAX_SPEED: u8 = 5;
/// Most days one [`GameCommand::Advance`] may cover (ten years).
pub const MAX_ADVANCE_DAYS: u32 = 3_660;
/// Furthest sandbox date jump in days (one hundred years).
pub const MAX_JUMP_DAYS: u32 = 36_525;
/// Autosave slots, used in turn.
pub const AUTOSAVE_SLOTS: u8 = 3;

/// Complexity level: how many states the world simulates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Complexity {
    /// 8 states.
    Simple,
    /// 20 states.
    Standard,
    /// 64 states.
    Full,
}

impl Complexity {
    /// All levels.
    pub const ALL: [Self; 3] = [Self::Simple, Self::Standard, Self::Full];

    /// Number of states in a new game.
    pub const fn states(self) -> u32 {
        match self {
            Self::Simple => 8,
            Self::Standard => 20,
            Self::Full => 64,
        }
    }

    fn tag(self) -> u8 {
        match self {
            Self::Simple => 0,
            Self::Standard => 1,
            Self::Full => 2,
        }
    }

    /// Level of a stable tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        Self::ALL.get(usize::from(tag)).copied()
    }
}

/// Rules fixed when a game starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleSet {
    /// Realism (epoch rules, no date jump) or sandbox.
    pub mode: Mode,
    /// Complexity.
    pub complexity: Complexity,
}

/// Autosave policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autosave {
    /// No autosaves.
    Off,
    /// At every month close.
    Monthly,
    /// At every year change.
    Yearly,
}

impl Autosave {
    fn tag(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Monthly => 1,
            Self::Yearly => 2,
        }
    }

    /// Policy of a stable tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Off),
            1 => Some(Self::Monthly),
            2 => Some(Self::Yearly),
            _ => None,
        }
    }
}

/// Game clock: the current day, pause and speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameClock {
    /// Current day.
    pub date: SimDate,
    /// Paused: the real-time driver lets no time pass.
    pub paused: bool,
    /// Speed 1..=[`MAX_SPEED`].
    pub speed: u8,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameCommand {
    /// Pause or resume.
    SetPaused(bool),
    /// Speed 1..=5.
    SetSpeed(u8),
    /// Let 1..=[`MAX_ADVANCE_DAYS`] days pass, closing each month crossed.
    Advance {
        /// Days.
        days: u32,
    },
    /// Sandbox only: move to a later date in one step.
    JumpTo {
        /// Target date.
        date: SimDate,
    },
    /// Observe (`None`: every state is run by the AI) or play a state.
    SetObserver {
        /// State the player takes over, if any.
        polity: Option<PolityRef>,
    },
    /// Autosave policy.
    SetAutosave(Autosave),
    /// A world command (actions, sandbox options). Months close only
    /// through the clock and control changes through
    /// [`GameCommand::SetObserver`].
    Ai(AiCommand),
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    /// A month closed.
    MonthClosed(Period),
    /// An autosave is due in this slot (at most one per command).
    AutosaveDue(u8),
    /// World event.
    Ai(AiEvent),
}

/// A game session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    clock: GameClock,
    rules: RuleSet,
    autosave: Autosave,
    player: Option<PolityRef>,
    world: AiWorld,
}

fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.to_owned())
}

fn conflict(what: &str) -> CommandError {
    CommandError::Conflict(what.to_owned())
}

fn months_index((year, month): Period) -> i64 {
    i64::from(year) * 12 + i64::from(month)
}

impl Game {
    /// New game from 1 day of a month: the world of `rules.complexity`,
    /// paused at speed 1, monthly autosaves. With `play`, the player runs
    /// state 1; otherwise the game starts in observer mode.
    pub fn new(rules: RuleSet, start: SimDate, play: bool) -> Result<Self, CommandError> {
        let period = (start.year(), start.month());
        AiWorld::new(rules.mode, period)?;
        let world = kod_ai::seed_world(rules.complexity.states(), rules.mode, period, play);
        let game = Self {
            clock: GameClock {
                date: start,
                paused: true,
                speed: 1,
            },
            rules,
            autosave: Autosave::Monthly,
            player: play.then_some(1),
            world,
        };
        game.check().map_err(invalid)?;
        Ok(game)
    }

    /// Wraps an existing world (period start), e.g. a loaded F-35 save.
    pub fn from_world(world: AiWorld, complexity: Complexity) -> Result<Self, CommandError> {
        let (year, month) = world.period();
        let date = SimDate::new(year, month, 1).ok_or_else(|| invalid("world month"))?;
        let players: Vec<PolityRef> = world
            .agents()
            .iter()
            .filter(|(_, a)| a.control == Control::Player)
            .map(|(p, _)| *p)
            .collect();
        if players.len() > 1 {
            return Err(invalid("more than one player state"));
        }
        let game = Self {
            clock: GameClock {
                date,
                paused: true,
                speed: 1,
            },
            rules: RuleSet {
                mode: world.mode(),
                complexity,
            },
            autosave: Autosave::Monthly,
            player: players.first().copied(),
            world,
        };
        game.check().map_err(invalid)?;
        Ok(game)
    }

    /// Clock.
    pub fn clock(&self) -> GameClock {
        self.clock
    }

    /// Rules.
    pub fn rules(&self) -> RuleSet {
        self.rules
    }

    /// Autosave policy.
    pub fn autosave(&self) -> Autosave {
        self.autosave
    }

    /// State run by the player; `None` in observer mode.
    pub fn player(&self) -> Option<PolityRef> {
        self.player
    }

    /// The world.
    pub fn world(&self) -> &AiWorld {
        &self.world
    }

    /// State hash over the canonical bytes.
    pub fn state_hash(&self) -> StateHash {
        StateHash::of(self)
    }

    /// Checks a command without changing anything.
    pub fn validate(&self, c: &GameCommand) -> Result<(), CommandError> {
        match c {
            GameCommand::SetPaused(_) | GameCommand::SetAutosave(_) => Ok(()),
            GameCommand::SetSpeed(s) => {
                if (1..=MAX_SPEED).contains(s) {
                    Ok(())
                } else {
                    Err(invalid("speed 1 to 5"))
                }
            }
            GameCommand::Advance { days } => {
                if !(1..=MAX_ADVANCE_DAYS).contains(days) {
                    return Err(invalid("days 1 to 3660"));
                }
                let target = self
                    .clock
                    .date
                    .add_days(u64::from(*days))
                    .ok_or_else(|| invalid("date"))?;
                self.check_reachable(target)
            }
            GameCommand::JumpTo { date } => {
                if self.rules.mode != Mode::Sandbox {
                    return Err(CommandError::Unauthorized);
                }
                if *date <= self.clock.date {
                    return Err(invalid("jump target must be later"));
                }
                if date.to_day_number() - self.clock.date.to_day_number() > i64::from(MAX_JUMP_DAYS)
                {
                    return Err(invalid("jump at most 100 years"));
                }
                self.check_reachable(*date)
            }
            GameCommand::SetObserver { polity } => match polity {
                None => Ok(()),
                Some(p) => {
                    if self.world.agents().contains_key(p) {
                        Ok(())
                    } else {
                        Err(CommandError::UnknownTarget(format!("state {p}")))
                    }
                }
            },
            GameCommand::Ai(cmd) => match cmd {
                AiCommand::AdvanceMonth { .. } => Err(CommandError::Unauthorized),
                AiCommand::SetControl { .. } => Err(invalid("use the observer command")),
                other => self.world.validate(other),
            },
        }
    }

    fn check_reachable(&self, target: SimDate) -> Result<(), CommandError> {
        let open = (target.year(), target.month());
        if months_index(self.world.period()) > months_index(open) {
            return Err(conflict("target before the open month"));
        }
        // The month open at the target keeps a successor, so every reached
        // state saves and loads (world rule #292).
        if !kod_ai_valid_year(open.0) || next_period(open).is_none() {
            return Err(invalid("date beyond the supported range"));
        }
        Ok(())
    }

    /// Validates and applies a command.
    pub fn execute(&mut self, c: &GameCommand) -> Result<Vec<GameEvent>, CommandError> {
        self.validate(c)?;
        let mut events = Vec::new();
        match c {
            GameCommand::SetPaused(p) => self.clock.paused = *p,
            GameCommand::SetSpeed(s) => self.clock.speed = *s,
            GameCommand::SetAutosave(a) => self.autosave = *a,
            GameCommand::Advance { days } => {
                let target = self
                    .clock
                    .date
                    .add_days(u64::from(*days))
                    .expect("validated");
                self.run_to(target, &mut events)?;
            }
            GameCommand::JumpTo { date } => self.run_to(*date, &mut events)?,
            GameCommand::SetObserver { polity } => {
                if let Some(old) = self.player
                    && Some(old) != *polity
                {
                    self.world.execute(&AiCommand::SetControl {
                        polity: old,
                        control: Control::Ai,
                    })?;
                }
                if let Some(p) = polity {
                    self.world.execute(&AiCommand::SetControl {
                        polity: *p,
                        control: Control::Player,
                    })?;
                }
                self.player = *polity;
            }
            GameCommand::Ai(cmd) => {
                events.extend(self.world.execute(cmd)?.into_iter().map(GameEvent::Ai));
            }
        }
        Ok(events)
    }

    fn run_to(&mut self, target: SimDate, events: &mut Vec<GameEvent>) -> Result<(), CommandError> {
        let target_period = (target.year(), target.month());
        let mut due = None;
        while months_index(self.world.period()) < months_index(target_period) {
            let period = self.world.period();
            let out = self.world.execute(&AiCommand::AdvanceMonth { period })?;
            events.extend(out.into_iter().map(GameEvent::Ai));
            events.push(GameEvent::MonthClosed(period));
            let opened = self.world.period();
            due = match self.autosave {
                Autosave::Off => due,
                Autosave::Monthly => Some(autosave_slot(months_index(opened))),
                Autosave::Yearly if opened.1 == 1 => Some(autosave_slot(i64::from(opened.0))),
                Autosave::Yearly => due,
            };
        }
        self.clock.date = target;
        if let Some(slot) = due {
            events.push(GameEvent::AutosaveDue(slot));
        }
        Ok(())
    }

    /// Invariants (checked on creation and decoding).
    pub fn check(&self) -> Result<(), &'static str> {
        if !(1..=MAX_SPEED).contains(&self.clock.speed) {
            return Err("speed");
        }
        if (self.clock.date.year(), self.clock.date.month()) != self.world.period() {
            return Err("clock and world month differ");
        }
        if self.world.mode() != self.rules.mode {
            return Err("mode");
        }
        if self.world.agents().len() as u32 > Complexity::Full.states() {
            return Err("states");
        }
        let players: Vec<PolityRef> = self
            .world
            .agents()
            .iter()
            .filter(|(_, a)| a.control == Control::Player)
            .map(|(p, _)| *p)
            .collect();
        match self.player {
            None if players.is_empty() => Ok(()),
            Some(p) if players == [p] => Ok(()),
            _ => Err("player state"),
        }
    }
}

/// Slot 1..=[`AUTOSAVE_SLOTS`] for a month or year index: the slots rotate.
pub fn autosave_slot(index: i64) -> u8 {
    (index.rem_euclid(i64::from(AUTOSAVE_SLOTS)) + 1) as u8
}

fn next_period((year, month): Period) -> Option<Period> {
    let next = if month == 12 {
        (year.checked_add(1)?, 1)
    } else {
        (year, month + 1)
    };
    kod_ai_valid_year(next.0).then_some(next)
}

fn kod_ai_valid_year(year: i32) -> bool {
    kod_budget::YEAR_RANGE.contains(&year)
}

/// Date `months` months after `date` (day clamped to the month's length).
pub fn add_months(date: SimDate, months: u32) -> Option<SimDate> {
    let index = months_index((date.year(), date.month())) - 1 + i64::from(months);
    let year = i32::try_from(index.div_euclid(12)).ok()?;
    let month = (index.rem_euclid(12) + 1) as u8;
    let day = date.day().min(kod_core::time::days_in_month(year, month));
    SimDate::new(year, month, day)
}

// ---- codec ----------------------------------------------------------------

fn mode_tag(m: Mode) -> u8 {
    match m {
        Mode::Realism => 0,
        Mode::Sandbox => 1,
    }
}

impl Encode for GameCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::SetPaused(p) => {
                enc.put(&0u8);
                enc.put(p);
            }
            Self::SetSpeed(s) => {
                enc.put(&1u8);
                enc.put(s);
            }
            Self::Advance { days } => {
                enc.put(&2u8);
                enc.put(days);
            }
            Self::JumpTo { date } => {
                enc.put(&3u8);
                enc.put(date);
            }
            Self::SetObserver { polity } => {
                enc.put(&4u8);
                enc.put(polity);
            }
            Self::SetAutosave(a) => {
                enc.put(&5u8);
                enc.put(&a.tag());
            }
            Self::Ai(c) => {
                enc.put(&6u8);
                enc.put(c);
            }
        }
    }
}

impl Decode for GameCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match dec.get::<u8>()? {
            0 => Self::SetPaused(dec.get()?),
            1 => Self::SetSpeed(dec.get()?),
            2 => Self::Advance { days: dec.get()? },
            3 => Self::JumpTo { date: dec.get()? },
            4 => Self::SetObserver { polity: dec.get()? },
            5 => Self::SetAutosave(
                Autosave::from_tag(dec.get()?).ok_or(DecodeError::Invalid("autosave"))?,
            ),
            6 => Self::Ai(dec.get()?),
            _ => return Err(DecodeError::Invalid("game command")),
        })
    }
}

impl Encode for Game {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.clock.date);
        enc.put(&self.clock.paused);
        enc.put(&self.clock.speed);
        enc.put(&mode_tag(self.rules.mode));
        enc.put(&self.rules.complexity.tag());
        enc.put(&self.autosave.tag());
        enc.put(&self.player);
        enc.put(&self.world);
    }
}

impl Decode for Game {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let date = dec.get()?;
        let paused = dec.get()?;
        let speed = dec.get()?;
        let mode = match dec.get::<u8>()? {
            0 => Mode::Realism,
            1 => Mode::Sandbox,
            _ => return Err(DecodeError::Invalid("mode")),
        };
        let complexity =
            Complexity::from_tag(dec.get()?).ok_or(DecodeError::Invalid("complexity"))?;
        let autosave = Autosave::from_tag(dec.get()?).ok_or(DecodeError::Invalid("autosave"))?;
        let game = Self {
            clock: GameClock {
                date,
                paused,
                speed,
            },
            rules: RuleSet { mode, complexity },
            autosave,
            player: dec.get()?,
            world: dec.get()?,
        };
        game.check().map_err(DecodeError::Invalid)?;
        Ok(game)
    }
}
