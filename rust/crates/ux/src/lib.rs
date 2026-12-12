//! F-42 user experience (#52): preferences, keyboard shortcuts, tutorial
//! and notifications.
//!
//! The state belongs to the player, not to a game: Unreal keeps it in its
//! own file next to the game saves and applies it to the presentation
//! (language and number format, UI scale, colour mode, density, audio,
//! frame cap). Every change is a typed [`UxCommand`]; preferences change as
//! a whole ([`UxCommand::Apply`]), so a settings dialog either takes effect
//! completely or not at all.
//!
//! Stable tags (C ABI and saves): locales `de`, `en`; colour modes 0..=4
//! (standard, protanopia, deuteranopia, tritanopia, high contrast);
//! density 0..=2 (compact, standard, comfortable); map detail 0..=2; audio
//! channels 0..=2 (master, music, effects); notification categories 0..=3
//! (game, diplomacy, economy, construction); actions see [`Action`];
//! tutorial steps see [`Step`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Supported resolutions (width, height).
pub const RESOLUTIONS: [(u16, u16); 5] = [
    (1280, 720),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
];
/// Smallest UI scale in percent.
pub const MIN_SCALE: u16 = 75;
/// Largest UI scale in percent.
pub const MAX_SCALE: u16 = 150;
/// UI scale step in percent.
pub const SCALE_STEP: u16 = 5;
/// Frame caps offered (0 = unlimited).
pub const FRAME_CAPS: [u16; 4] = [30, 60, 120, 0];
/// Most notifications kept; the oldest go first.
pub const MAX_NOTIFICATIONS: usize = 64;
/// Longest notification text in bytes.
pub const MAX_TEXT: usize = 200;
/// Longest key name in bytes.
pub const MAX_KEY: usize = 24;

fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.to_owned())
}

macro_rules! tagged {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $t:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($(#[$vm])* $v),+ }
        impl $name {
            /// Every value in tag order.
            pub const ALL: &'static [Self] = &[$(Self::$v),+];
            /// Stable tag.
            pub fn tag(self) -> u8 { match self { $(Self::$v => $t),+ } }
            /// Value of a stable tag.
            pub fn from_tag(tag: u8) -> Option<Self> { match tag { $($t => Some(Self::$v),)+ _ => None } }
        }
        impl Encode for $name { fn encode(&self, enc: &mut Encoder) { enc.put(&self.tag()); } }
        impl Decode for $name {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Self::from_tag(dec.get()?).ok_or(DecodeError::Invalid(stringify!($name)))
            }
        }
    };
}

tagged!(
    /// Language and number format.
    Locale { /// German.
    De = 0, /// English.
    En = 1 }
);
tagged!(
    /// Colour mode of map and panels.
    ColorMode { /// Standard colours.
    Standard = 0, /// Red-blind safe.
    Protanopia = 1, /// Green-blind safe.
    Deuteranopia = 2, /// Blue-blind safe.
    Tritanopia = 3, /// High contrast.
    HighContrast = 4 }
);
tagged!(
    /// Information density of panels.
    Density { /// Tight rows.
    Compact = 0, /// Default.
    Standard = 1, /// More spacing.
    Comfortable = 2 }
);
tagged!(
    /// Map detail (performance option).
    MapDetail { /// Fewest details.
    Low = 0, /// Default.
    Medium = 1, /// All details.
    High = 2 }
);
tagged!(
    /// Audio channel.
    Channel { /// Overall volume.
    Master = 0, /// Music.
    Music = 1, /// Effects.
    Effects = 2 }
);
tagged!(
    /// Notification category.
    Category { /// Game and system (saves, time).
    Game = 0, /// Diplomacy.
    Diplomacy = 1, /// Economy.
    Economy = 2, /// Construction.
    Construction = 3 }
);
tagged!(
    /// Actions with a keyboard shortcut.
    Action { /// Pause or resume.
    TogglePause = 0, /// Next speed.
    SpeedUp = 1, /// Previous speed.
    SpeedDown = 2, /// Open the command center (search).
    Search = 3, /// Open the settings.
    Settings = 4, /// Open the game control.
    GameControl = 5, /// Quick save.
    QuickSave = 6, /// Close the open window.
    Close = 7 }
);
tagged!(
    /// Tutorial steps in order.
    Step { /// Move and zoom the map.
    Map = 0, /// Pause, start and speed.
    Time = 1, /// Select a state and open its panels.
    State = 2, /// Find anything with the command center.
    Search = 3, /// Adjust the settings.
    Settings = 4, /// Save the game.
    Save = 5 }
);

/// A key with modifiers. `key` is the presentation's key name (Unreal
/// `FKey` names such as `SpaceBar`, `F5`, `A`): ASCII letters, digits and
/// `_`, 1–24 bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Chord {
    /// Key name.
    pub key: String,
    /// Control (Command on macOS).
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt (Option).
    pub alt: bool,
}

impl Chord {
    /// Key without modifiers.
    pub fn key(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Key with Control.
    pub fn ctrl(key: &str) -> Self {
        Self {
            ctrl: true,
            ..Self::key(key)
        }
    }

    fn valid(&self) -> bool {
        !self.key.is_empty()
            && self.key.len() <= MAX_KEY
            && self
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }
}

/// Default shortcuts.
pub fn default_shortcuts() -> BTreeMap<Action, Chord> {
    BTreeMap::from([
        (Action::TogglePause, Chord::key("SpaceBar")),
        (Action::SpeedUp, Chord::key("Add")),
        (Action::SpeedDown, Chord::key("Subtract")),
        (Action::Search, Chord::ctrl("F")),
        (Action::Settings, Chord::key("F10")),
        (Action::GameControl, Chord::key("F9")),
        (Action::QuickSave, Chord::key("F5")),
        (Action::Close, Chord::key("Escape")),
    ])
}

/// Player preferences (changed as a whole by [`UxCommand::Apply`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    /// Language and number format.
    pub locale: Locale,
    /// Window resolution, one of [`RESOLUTIONS`].
    pub resolution: (u16, u16),
    /// UI scale in percent ([`MIN_SCALE`]..=[`MAX_SCALE`], steps of [`SCALE_STEP`]).
    pub ui_scale: u16,
    /// Colour mode.
    pub color_mode: ColorMode,
    /// Panel density.
    pub density: Density,
    /// Tutorial hints shown.
    pub tutorial: bool,
    /// Tooltips shown.
    pub tooltips: bool,
    /// Notifications by category (off: not kept).
    pub notify: BTreeMap<Category, bool>,
    /// Volume 0..=100 by channel.
    pub volume: BTreeMap<Channel, u8>,
    /// Frame cap, one of [`FRAME_CAPS`] (0 = unlimited).
    pub frame_cap: u16,
    /// Map detail.
    pub map_detail: MapDetail,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            locale: Locale::De,
            resolution: (1920, 1080),
            ui_scale: 100,
            color_mode: ColorMode::Standard,
            density: Density::Standard,
            tutorial: true,
            tooltips: true,
            notify: Category::ALL.iter().map(|c| (*c, true)).collect(),
            volume: BTreeMap::from([
                (Channel::Master, 80),
                (Channel::Music, 60),
                (Channel::Effects, 70),
            ]),
            frame_cap: 60,
            map_detail: MapDetail::Medium,
        }
    }
}

impl Preferences {
    /// Checks every value.
    pub fn validate(&self) -> Result<(), CommandError> {
        if !RESOLUTIONS.contains(&self.resolution) {
            return Err(invalid("resolution not supported"));
        }
        if !(MIN_SCALE..=MAX_SCALE).contains(&self.ui_scale)
            || !self.ui_scale.is_multiple_of(SCALE_STEP)
        {
            return Err(invalid("ui scale 75 to 150 percent in steps of 5"));
        }
        if self.notify.len() != Category::ALL.len() {
            return Err(invalid("one notification switch per category"));
        }
        if self.volume.len() != Channel::ALL.len() || self.volume.values().any(|v| *v > 100) {
            return Err(invalid("volume 0 to 100 per channel"));
        }
        if !FRAME_CAPS.contains(&self.frame_cap) {
            return Err(invalid("frame cap 30, 60, 120 or unlimited"));
        }
        Ok(())
    }
}

/// A notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// Id, increasing.
    pub id: u32,
    /// Category.
    pub category: Category,
    /// Text (1–200 bytes).
    pub text: String,
    /// Game date as `year * 10000 + month * 100 + day` (astronomical year).
    pub date: i64,
    /// Read.
    pub read: bool,
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UxState {
    /// Preferences.
    pub prefs: Preferences,
    /// Shortcut by action (every action has one; chords are unique).
    pub shortcuts: BTreeMap<Action, Chord>,
    /// Completed tutorial steps.
    pub done: Vec<Step>,
    /// Notifications, oldest first.
    pub notifications: Vec<Notification>,
    /// Next notification id.
    pub next_id: u32,
}

impl Default for UxState {
    fn default() -> Self {
        Self {
            prefs: Preferences::default(),
            shortcuts: default_shortcuts(),
            done: Vec::new(),
            notifications: Vec::new(),
            next_id: 1,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UxCommand {
    /// Replace all preferences (validated as a whole).
    Apply(Preferences),
    /// Bind an action to a chord; a chord used by another action is a conflict.
    Bind(Action, Chord),
    /// Restore the default shortcuts.
    ResetShortcuts,
    /// Complete a tutorial step (the next one in order).
    CompleteStep(Step),
    /// Mark the whole tutorial as done and hide it.
    SkipTutorial,
    /// Start the tutorial again and show it.
    RestartTutorial,
    /// Add a notification (dropped when its category is off).
    Notify {
        /// Category.
        category: Category,
        /// Text.
        text: String,
        /// Game date (see [`Notification::date`]).
        date: i64,
    },
    /// Mark a notification as read.
    MarkRead(u32),
    /// Mark every notification as read.
    MarkAllRead,
    /// Remove a notification.
    Dismiss(u32),
    /// Remove every notification.
    ClearNotifications,
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UxEvent {
    /// Preferences changed.
    PreferencesChanged,
    /// A shortcut changed.
    ShortcutChanged(Action),
    /// Shortcuts reset.
    ShortcutsReset,
    /// A tutorial step completed.
    StepCompleted(Step),
    /// The tutorial finished (last step or skipped).
    TutorialFinished,
    /// The tutorial restarted.
    TutorialRestarted,
    /// A notification was added.
    Notified(u32),
    /// A notification was not kept: its category is off.
    Suppressed(Category),
    /// The oldest notification made room.
    Dropped(u32),
    /// Notifications changed (read, dismissed, cleared).
    NotificationsChanged,
}

impl UxState {
    /// Next tutorial step, `None` when finished.
    pub fn current_step(&self) -> Option<Step> {
        Step::ALL.get(self.done.len()).copied()
    }

    /// Unread notifications.
    pub fn unread(&self) -> usize {
        self.notifications.iter().filter(|n| !n.read).count()
    }

    /// Action bound to a chord.
    pub fn action_for(&self, chord: &Chord) -> Option<Action> {
        self.shortcuts
            .iter()
            .find(|(_, c)| *c == chord)
            .map(|(a, _)| *a)
    }

    fn notification(&self, id: u32) -> Result<usize, CommandError> {
        self.notifications
            .iter()
            .position(|n| n.id == id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("notification {id}")))
    }

    /// Checks a command without changing anything.
    pub fn validate(&self, c: &UxCommand) -> Result<(), CommandError> {
        match c {
            UxCommand::Apply(p) => p.validate(),
            UxCommand::Bind(action, chord) => {
                if !chord.valid() {
                    return Err(invalid("key: 1 to 24 ASCII letters, digits or _"));
                }
                match self.action_for(chord) {
                    Some(other) if other != *action => Err(CommandError::Conflict(format!(
                        "chord already used by action {}",
                        other.tag()
                    ))),
                    _ => Ok(()),
                }
            }
            UxCommand::CompleteStep(step) => match self.current_step() {
                Some(next) if next == *step => Ok(()),
                Some(_) => Err(CommandError::Conflict(
                    "not the current tutorial step".to_owned(),
                )),
                None => Err(CommandError::Conflict("tutorial finished".to_owned())),
            },
            UxCommand::SkipTutorial => {
                if self.current_step().is_none() && !self.prefs.tutorial {
                    Err(CommandError::Conflict("tutorial finished".to_owned()))
                } else {
                    Ok(())
                }
            }
            UxCommand::Notify { text, .. } => {
                if text.trim().is_empty() || text.len() > MAX_TEXT {
                    Err(invalid("notification text 1 to 200 bytes"))
                } else if self.next_id == u32::MAX {
                    Err(CommandError::Conflict(
                        "notification ids exhausted".to_owned(),
                    ))
                } else {
                    Ok(())
                }
            }
            UxCommand::MarkRead(id) | UxCommand::Dismiss(id) => self.notification(*id).map(|_| ()),
            UxCommand::ResetShortcuts
            | UxCommand::RestartTutorial
            | UxCommand::MarkAllRead
            | UxCommand::ClearNotifications => Ok(()),
        }
    }

    /// Applies a validated command.
    pub fn apply(&mut self, c: &UxCommand) -> Vec<UxEvent> {
        let mut events = Vec::new();
        match c {
            UxCommand::Apply(p) => {
                // #387: switching the finished tutorial back on starts it again.
                let restart = p.tutorial && !self.prefs.tutorial && self.current_step().is_none();
                self.prefs = p.clone();
                events.push(UxEvent::PreferencesChanged);
                if restart {
                    self.done.clear();
                    events.push(UxEvent::TutorialRestarted);
                }
            }
            UxCommand::Bind(action, chord) => {
                self.shortcuts.insert(*action, chord.clone());
                events.push(UxEvent::ShortcutChanged(*action));
            }
            UxCommand::ResetShortcuts => {
                self.shortcuts = default_shortcuts();
                events.push(UxEvent::ShortcutsReset);
            }
            UxCommand::CompleteStep(step) => {
                self.done.push(*step);
                events.push(UxEvent::StepCompleted(*step));
                if self.current_step().is_none() {
                    self.prefs.tutorial = false;
                    events.push(UxEvent::TutorialFinished);
                }
            }
            UxCommand::SkipTutorial => {
                self.done = Step::ALL.to_vec();
                self.prefs.tutorial = false;
                events.push(UxEvent::TutorialFinished);
            }
            UxCommand::RestartTutorial => {
                self.done.clear();
                self.prefs.tutorial = true;
                events.push(UxEvent::TutorialRestarted);
            }
            UxCommand::Notify {
                category,
                text,
                date,
            } => {
                if !self.prefs.notify.get(category).copied().unwrap_or(true) {
                    events.push(UxEvent::Suppressed(*category));
                } else {
                    if self.notifications.len() >= MAX_NOTIFICATIONS {
                        let old = self.notifications.remove(0);
                        events.push(UxEvent::Dropped(old.id));
                    }
                    let id = self.next_id;
                    self.next_id += 1;
                    self.notifications.push(Notification {
                        id,
                        category: *category,
                        text: text.trim().to_owned(),
                        date: *date,
                        read: false,
                    });
                    events.push(UxEvent::Notified(id));
                }
            }
            UxCommand::MarkRead(id) => {
                if let Ok(i) = self.notification(*id) {
                    self.notifications[i].read = true;
                }
                events.push(UxEvent::NotificationsChanged);
            }
            UxCommand::MarkAllRead => {
                self.notifications.iter_mut().for_each(|n| n.read = true);
                events.push(UxEvent::NotificationsChanged);
            }
            UxCommand::Dismiss(id) => {
                if let Ok(i) = self.notification(*id) {
                    self.notifications.remove(i);
                }
                events.push(UxEvent::NotificationsChanged);
            }
            UxCommand::ClearNotifications => {
                self.notifications.clear();
                events.push(UxEvent::NotificationsChanged);
            }
        }
        events
    }

    /// Invariants (checked when a saved state loads).
    pub fn check(&self) -> Result<(), &'static str> {
        self.prefs.validate().map_err(|_| "preferences")?;
        if self.shortcuts.len() != Action::ALL.len() || !self.shortcuts.values().all(Chord::valid) {
            return Err("shortcuts");
        }
        let mut chords: Vec<&Chord> = self.shortcuts.values().collect();
        chords.sort();
        chords.dedup();
        if chords.len() != self.shortcuts.len() {
            return Err("shortcut used twice");
        }
        if self.done.len() > Step::ALL.len() || self.done != Step::ALL[..self.done.len()] {
            return Err("tutorial steps");
        }
        if self.notifications.len() > MAX_NOTIFICATIONS
            || self.notifications.windows(2).any(|w| w[0].id >= w[1].id)
            || self.notifications.iter().any(|n| {
                n.id >= self.next_id || n.text.trim().is_empty() || n.text.len() > MAX_TEXT
            })
        {
            return Err("notifications");
        }
        Ok(())
    }
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UxQuery {
    /// Action of a chord.
    ActionFor(Chord),
    /// Current tutorial step.
    CurrentStep,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UxAnswer {
    /// Action, if bound.
    Action(Option<Action>),
    /// Step, if any.
    Step(Option<Step>),
}

/// Domain of the F-42 state.
pub struct UxDomain;

impl Domain for UxDomain {
    const SCHEMA_ID: &'static str = "kod.ux";
    const SCHEMA_VERSION: u32 = 1;
    type State = UxState;
    type Command = UxCommand;
    type Event = UxEvent;
    type Query = UxQuery;
    type Answer = UxAnswer;

    fn validate(state: &UxState, _actor: ActorId, c: &UxCommand) -> Result<(), CommandError> {
        state.validate(c)
    }

    fn apply(
        state: &mut UxState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &UxCommand,
        events: &mut Vec<UxEvent>,
    ) {
        events.extend(state.apply(c));
    }

    fn query(state: &UxState, q: &UxQuery) -> UxAnswer {
        match q {
            UxQuery::ActionFor(chord) => UxAnswer::Action(state.action_for(chord)),
            UxQuery::CurrentStep => UxAnswer::Step(state.current_step()),
        }
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for Chord {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.key);
        enc.put(&self.ctrl);
        enc.put(&self.shift);
        enc.put(&self.alt);
    }
}
impl Decode for Chord {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            key: dec.get()?,
            ctrl: dec.get()?,
            shift: dec.get()?,
            alt: dec.get()?,
        })
    }
}

impl Encode for Preferences {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.locale);
        enc.put(&self.resolution);
        enc.put(&self.ui_scale);
        enc.put(&self.color_mode);
        enc.put(&self.density);
        enc.put(&self.tutorial);
        enc.put(&self.tooltips);
        enc.put(&self.notify);
        enc.put(&self.volume);
        enc.put(&self.frame_cap);
        enc.put(&self.map_detail);
    }
}
impl Decode for Preferences {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            locale: dec.get()?,
            resolution: dec.get()?,
            ui_scale: dec.get()?,
            color_mode: dec.get()?,
            density: dec.get()?,
            tutorial: dec.get()?,
            tooltips: dec.get()?,
            notify: dec.get()?,
            volume: dec.get()?,
            frame_cap: dec.get()?,
            map_detail: dec.get()?,
        })
    }
}

impl Encode for Notification {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.id);
        enc.put(&self.category);
        enc.put(&self.text);
        enc.put(&self.date);
        enc.put(&self.read);
    }
}
impl Decode for Notification {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            id: dec.get()?,
            category: dec.get()?,
            text: dec.get()?,
            date: dec.get()?,
            read: dec.get()?,
        })
    }
}

impl Encode for UxState {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.prefs);
        enc.put(&self.shortcuts);
        enc.put(&self.done);
        enc.put(&self.notifications);
        enc.put(&self.next_id);
    }
}
impl Decode for UxState {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let s = Self {
            prefs: dec.get()?,
            shortcuts: dec.get()?,
            done: dec.get()?,
            notifications: dec.get()?,
            next_id: dec.get()?,
        };
        s.check().map_err(DecodeError::Invalid)?;
        Ok(s)
    }
}

impl Encode for UxCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Apply(p) => {
                enc.put(&0u8);
                enc.put(p);
            }
            Self::Bind(a, c) => {
                enc.put(&1u8);
                enc.put(a);
                enc.put(c);
            }
            Self::ResetShortcuts => enc.put(&2u8),
            Self::CompleteStep(s) => {
                enc.put(&3u8);
                enc.put(s);
            }
            Self::SkipTutorial => enc.put(&4u8),
            Self::RestartTutorial => enc.put(&5u8),
            Self::Notify {
                category,
                text,
                date,
            } => {
                enc.put(&6u8);
                enc.put(category);
                enc.put(text);
                enc.put(date);
            }
            Self::MarkRead(id) => {
                enc.put(&7u8);
                enc.put(id);
            }
            Self::MarkAllRead => enc.put(&8u8),
            Self::Dismiss(id) => {
                enc.put(&9u8);
                enc.put(id);
            }
            Self::ClearNotifications => enc.put(&10u8),
        }
    }
}
impl Decode for UxCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match dec.get::<u8>()? {
            0 => Self::Apply(dec.get()?),
            1 => Self::Bind(dec.get()?, dec.get()?),
            2 => Self::ResetShortcuts,
            3 => Self::CompleteStep(dec.get()?),
            4 => Self::SkipTutorial,
            5 => Self::RestartTutorial,
            6 => Self::Notify {
                category: dec.get()?,
                text: dec.get()?,
                date: dec.get()?,
            },
            7 => Self::MarkRead(dec.get()?),
            8 => Self::MarkAllRead,
            9 => Self::Dismiss(dec.get()?),
            10 => Self::ClearNotifications,
            _ => return Err(DecodeError::Invalid("ux command")),
        })
    }
}

impl Encode for UxEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::PreferencesChanged => enc.put(&0u8),
            Self::ShortcutChanged(a) => {
                enc.put(&1u8);
                enc.put(a);
            }
            Self::ShortcutsReset => enc.put(&2u8),
            Self::StepCompleted(s) => {
                enc.put(&3u8);
                enc.put(s);
            }
            Self::TutorialFinished => enc.put(&4u8),
            Self::TutorialRestarted => enc.put(&5u8),
            Self::Notified(id) => {
                enc.put(&6u8);
                enc.put(id);
            }
            Self::Suppressed(c) => {
                enc.put(&7u8);
                enc.put(c);
            }
            Self::Dropped(id) => {
                enc.put(&8u8);
                enc.put(id);
            }
            Self::NotificationsChanged => enc.put(&9u8),
        }
    }
}
impl Decode for UxEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match dec.get::<u8>()? {
            0 => Self::PreferencesChanged,
            1 => Self::ShortcutChanged(dec.get()?),
            2 => Self::ShortcutsReset,
            3 => Self::StepCompleted(dec.get()?),
            4 => Self::TutorialFinished,
            5 => Self::TutorialRestarted,
            6 => Self::Notified(dec.get()?),
            7 => Self::Suppressed(dec.get()?),
            8 => Self::Dropped(dec.get()?),
            9 => Self::NotificationsChanged,
            _ => return Err(DecodeError::Invalid("ux event")),
        })
    }
}
