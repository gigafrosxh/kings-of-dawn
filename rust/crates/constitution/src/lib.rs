//! F-07 constitutions and forms of government (#17).
//!
//! Every polity may have one constitution. It names the form of government
//! (monarchy, republic or free), the constitutional organs (head of state,
//! government, legislature, court and the people), the term and appointment
//! rule of every office, the powers of every organ, an emergency rule, an
//! amendment procedure and numbered articles.
//!
//! Rules:
//! - An organ may only perform actions its powers allow ([`ConstitutionState::authorize`]).
//! - A reform is proposed by an organ holding [`Power::Amend`]. The proposal
//!   freezes the procedure in force; it is adopted only when the recorded
//!   votes meet that procedure.
//! - In realism mode institutions respect their epoch (e.g. referendums from
//!   1793, judicial review from 1803). These thresholds are game rules, not a
//!   claim about any single state.
//! - In sandbox mode an override changes a constitution directly. Every
//!   override and every mode change is logged with year and reason.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Year (astronomical numbering).
pub type Year = i32;

/// Amendment identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AmendmentId(pub u32);

/// Article identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArticleId(pub u32);

/// Maximum length of names and titles in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Maximum length of an article text in bytes.
pub const MAX_ARTICLE_BYTES: usize = 1000;
/// Maximum number of articles per constitution.
pub const MAX_ARTICLES: usize = 64;
/// Maximum number of pending amendments per polity.
pub const MAX_PENDING: usize = 16;
/// Maximum term in years (0 means for life).
pub const MAX_TERM: u8 = 99;
/// Maximum emergency duration in years.
pub const MAX_EMERGENCY_YEARS: u8 = 10;
/// Maximum number of legislature seats.
pub const MAX_SEATS: u16 = 1000;
/// Valid years.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// First year of referendums in realism mode (game rule).
pub const REFERENDUM_FROM: Year = 1793;
/// First year of judicial review in realism mode (game rule).
pub const JUDICIAL_REVIEW_FROM: Year = 1803;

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

tagged_enum!(
    /// Form of government.
    GovForm {
        /// Monarchy: the head of state may be hereditary.
        Monarchy = 0,
        /// Republic: the head of state is never hereditary and serves a term.
        Republic = 1,
        /// Free form defined by the player.
        Free = 2,
    }
);
tagged_enum!(
    /// Constitutional organ.
    Holder {
        /// Head of state (person office kind `Ruler`).
        HeadOfState = 0,
        /// Government (person office kind `Minister`).
        Government = 1,
        /// Legislature.
        Legislature = 2,
        /// Court (person office kind `Judge`).
        Court = 3,
        /// The people (elections and referendums).
        People = 4,
    }
);
tagged_enum!(
    /// Power of an organ.
    Power {
        /// Pass laws.
        Legislate = 0,
        /// Adopt the budget.
        Budget = 1,
        /// Declare war.
        DeclareWar = 2,
        /// Conclude peace.
        MakePeace = 3,
        /// Appoint officials (see the appointment rules).
        Appoint = 4,
        /// Dismiss officials (see the appointment rules).
        Dismiss = 5,
        /// Review laws against the constitution.
        JudicialReview = 6,
        /// Veto laws.
        Veto = 7,
        /// Declare a state of emergency.
        DeclareEmergency = 8,
        /// Propose constitutional amendments.
        Amend = 9,
        /// Dissolve the legislature.
        Dissolve = 10,
        /// Pardon convicts.
        Pardon = 11,
    }
);
tagged_enum!(
    /// How an office is filled.
    AppointmentRule {
        /// Succession within a dynasty (head of state only).
        Hereditary = 0,
        /// Elected by the people.
        PopularElection = 1,
        /// Appointed by the head of state.
        ByHeadOfState = 2,
        /// Elected by the legislature.
        ByLegislature = 3,
        /// Appointed by the head of state with consent of the legislature.
        ByHeadWithConsent = 4,
        /// Chosen by the organ itself (court only).
        Cooptation = 5,
    }
);
tagged_enum!(
    /// Structure of the legislature.
    LegislatureKind {
        /// No legislature.
        None = 0,
        /// One chamber.
        Unicameral = 1,
        /// Two chambers.
        Bicameral = 2,
    }
);
tagged_enum!(
    /// Built-in constitution templates (own work, not historical documents).
    Template {
        /// Absolute monarchy.
        AbsoluteMonarchy = 0,
        /// Constitutional monarchy.
        ConstitutionalMonarchy = 1,
        /// Presidential republic.
        PresidentialRepublic = 2,
        /// Parliamentary republic.
        ParliamentaryRepublic = 3,
        /// Federal republic.
        FederalRepublic = 4,
    }
);
tagged_enum!(
    /// Rule mode.
    Mode {
        /// Epoch rules and procedures apply; overrides are rejected.
        Realism = 0,
        /// Overrides are allowed and logged.
        Sandbox = 1,
    }
);

/// Procedure for constitutional amendments. Thresholds are yes-percentages 51..=100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Procedure {
    /// The proposing organ decides alone.
    Decree,
    /// Majority of the legislature.
    Legislature(u8),
    /// Referendum.
    Referendum(u8),
    /// Legislature and referendum.
    Both {
        /// Legislature threshold.
        legislature: u8,
        /// Referendum threshold.
        referendum: u8,
    },
}

impl Procedure {
    /// Legislature threshold, if the procedure needs one.
    pub fn legislature(self) -> Option<u8> {
        match self {
            Self::Legislature(p) | Self::Both { legislature: p, .. } => Some(p),
            _ => None,
        }
    }
    /// Referendum threshold, if the procedure needs one.
    pub fn referendum(self) -> Option<u8> {
        match self {
            Self::Referendum(p) | Self::Both { referendum: p, .. } => Some(p),
            _ => None,
        }
    }
}

/// Rule for an office of an organ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Office {
    /// Organ (never `People`).
    pub holder: Holder,
    /// Title, e.g. "Bundespräsident".
    pub title: String,
    /// Term in years; 0 means for life.
    pub term: u8,
    /// Appointment rule.
    pub appointment: AppointmentRule,
}

/// State of emergency rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmergencyRule {
    /// Maximum duration in years; 0 means no emergency is possible.
    pub max_years: u8,
    /// Organ receiving the suspended powers.
    pub transfers_to: Holder,
    /// Powers taken from all other organs during the emergency.
    pub suspends: BTreeSet<Power>,
}

/// Article of the constitution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    /// Title.
    pub title: String,
    /// Text.
    pub text: String,
}

/// A constitution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constitution {
    /// Form of government.
    pub form: GovForm,
    /// Name of the form, e.g. "Bundesstaat".
    pub name: String,
    /// Offices by organ (always the head of state).
    pub offices: BTreeMap<Holder, Office>,
    /// Structure of the legislature.
    pub legislature: LegislatureKind,
    /// Seats of the legislature (0 without one).
    pub seats: u16,
    /// Whether the court is independent (its members cannot be dismissed by the executive).
    pub court_independent: bool,
    /// Powers by organ.
    pub powers: BTreeMap<Holder, BTreeSet<Power>>,
    /// Emergency rule.
    pub emergency: EmergencyRule,
    /// Amendment procedure.
    pub procedure: Procedure,
    /// Articles.
    pub articles: BTreeMap<ArticleId, Article>,
    /// Year the constitution (or its last amendment) took effect.
    pub enacted: Year,
}

impl Constitution {
    /// Base powers of an organ (without emergency).
    pub fn powers_of(&self, h: Holder) -> BTreeSet<Power> {
        self.powers.get(&h).cloned().unwrap_or_default()
    }
}

/// A change to a constitution (content of an amendment or an override).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Form of government and its name.
    SetForm(GovForm, String),
    /// Insert or replace the office of an organ.
    SetOffice(Office),
    /// Remove the office of the government or the court.
    RemoveOffice(Holder),
    /// Legislature structure and seats.
    SetLegislature(LegislatureKind, u16),
    /// Court independence.
    SetCourtIndependent(bool),
    /// Grant a power.
    Grant(Holder, Power),
    /// Revoke a power.
    Revoke(Holder, Power),
    /// Emergency rule.
    SetEmergency(EmergencyRule),
    /// Amendment procedure.
    SetProcedure(Procedure),
    /// Add an article.
    AddArticle(Article),
    /// Replace an article.
    EditArticle(ArticleId, Article),
    /// Remove an article.
    RemoveArticle(ArticleId),
    /// Replace the whole constitution by a template.
    Adopt(Template),
}

/// State of an amendment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmendmentStatus {
    /// Awaiting the vote.
    Pending,
    /// Adopted in that year.
    Adopted(Year),
    /// Rejected in that year.
    Rejected(Year),
    /// Withdrawn in that year.
    Withdrawn(Year),
}

/// A proposed reform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Amendment {
    /// Id.
    pub id: AmendmentId,
    /// Polity.
    pub polity: PolityRef,
    /// Proposing organ.
    pub by: Holder,
    /// Content.
    pub change: Change,
    /// Procedure in force when proposed.
    pub procedure: Procedure,
    /// Year proposed.
    pub proposed: Year,
    /// Recorded legislature yes-percentage.
    pub legislature_yes: Option<u8>,
    /// Recorded referendum yes-percentage.
    pub referendum_yes: Option<u8>,
    /// Status.
    pub status: AmendmentStatus,
}

/// Active state of emergency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Emergency {
    /// First year.
    pub since: Year,
    /// Last year.
    pub until: Year,
}

/// Constitutional state of one polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolityConstitution {
    /// Constitution in force.
    pub constitution: Constitution,
    /// Active emergency.
    pub emergency: Option<Emergency>,
}

/// Action that an organ wants to perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Use a power.
    Use(Power),
    /// Appoint the holder of an office.
    Appoint(Holder),
    /// Dismiss the holder of an office.
    Dismiss(Holder),
}

/// Sandbox log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    /// A constitution was changed or established outside the procedure.
    Override {
        /// Polity.
        polity: PolityRef,
        /// Year.
        year: Year,
        /// Reason given.
        reason: String,
        /// Change applied.
        change: Change,
    },
    /// The rule mode changed.
    ModeChanged {
        /// Year.
        year: Year,
        /// New mode.
        mode: Mode,
        /// Reason given.
        reason: String,
    },
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstitutionState {
    /// Rule mode.
    pub mode: Mode,
    /// Constitutions by polity.
    pub polities: BTreeMap<PolityRef, PolityConstitution>,
    /// All amendments (pending and decided).
    pub amendments: BTreeMap<AmendmentId, Amendment>,
    /// Sandbox log (append only).
    pub log: Vec<LogEntry>,
    /// Next amendment id.
    pub next_amendment: u32,
    /// Next article id.
    pub next_article: u32,
}

impl Default for ConstitutionState {
    fn default() -> Self {
        Self {
            mode: Mode::Realism,
            polities: BTreeMap::new(),
            amendments: BTreeMap::new(),
            log: Vec::new(),
            next_amendment: 1,
            next_article: 1,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstitutionCommand {
    /// Give a polity without constitution one from a template.
    Establish {
        /// Polity.
        polity: PolityRef,
        /// Template.
        template: Template,
        /// Year.
        year: Year,
    },
    /// Propose an amendment; the proposer needs `Power::Amend`.
    Propose {
        /// Polity.
        polity: PolityRef,
        /// Proposing organ.
        by: Holder,
        /// Content.
        change: Change,
        /// Year.
        year: Year,
    },
    /// Record the vote on a pending amendment and decide it.
    Decide {
        /// Amendment.
        amendment: AmendmentId,
        /// Legislature yes-percentage (required iff the procedure needs it).
        legislature_yes: Option<u8>,
        /// Referendum yes-percentage (required iff the procedure needs it).
        referendum_yes: Option<u8>,
        /// Year.
        year: Year,
    },
    /// Withdraw a pending amendment.
    Withdraw {
        /// Amendment.
        amendment: AmendmentId,
        /// Year.
        year: Year,
    },
    /// Declare a state of emergency.
    DeclareEmergency {
        /// Polity.
        polity: PolityRef,
        /// Declaring organ (needs `Power::DeclareEmergency`).
        by: Holder,
        /// First year.
        year: Year,
        /// Duration in years.
        years: u8,
    },
    /// End the state of emergency.
    EndEmergency {
        /// Polity.
        polity: PolityRef,
        /// Year.
        year: Year,
    },
    /// Perform an action; rejected unless the constitution allows it.
    Exercise {
        /// Polity.
        polity: PolityRef,
        /// Acting organ.
        by: Holder,
        /// Action.
        action: Action,
        /// Year.
        year: Year,
    },
    /// Sandbox only: change or establish a constitution directly (logged).
    Override {
        /// Polity.
        polity: PolityRef,
        /// Change (`Adopt` establishes a missing constitution).
        change: Change,
        /// Reason.
        reason: String,
        /// Year.
        year: Year,
    },
    /// Remove the constitution of a polity (e.g. when it is dissolved).
    Abolish(PolityRef),
    /// Switch the rule mode (logged).
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
        /// Year.
        year: Year,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstitutionEvent {
    /// The constitution of a polity was established, changed or abolished.
    Changed(PolityRef),
    /// An amendment was proposed, decided or withdrawn.
    Amendment(AmendmentId),
    /// An emergency was declared or ended.
    Emergency(PolityRef),
    /// An organ performed an allowed action.
    Exercised {
        /// Polity.
        polity: PolityRef,
        /// Organ.
        by: Holder,
        /// Action.
        action: Action,
    },
    /// A log entry was appended (index into the log).
    Logged(u32),
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstitutionQuery {
    /// Constitution of a polity.
    Constitution(PolityRef),
    /// Effective powers of an organ in a year (emergency included).
    Powers(PolityRef, Holder, Year),
    /// Amendments of a polity.
    Amendments(PolityRef),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstitutionAnswer {
    /// Constitution and emergency.
    Constitution(Option<PolityConstitution>),
    /// Powers.
    Powers(BTreeSet<Power>),
    /// Amendments in id order.
    Amendments(Vec<Amendment>),
    /// Invariant violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}

fn conflict(msg: String) -> CommandError {
    CommandError::Conflict(msg)
}

fn check_text(s: &str, max: usize) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > max || s.trim().len() != s.len() {
        return Err(invalid(
            "text must be non-empty, without outer spaces and not too long",
        ));
    }
    Ok(())
}

fn check_year(y: Year) -> Result<(), CommandError> {
    if YEAR_RANGE.contains(&y) {
        Ok(())
    } else {
        Err(invalid("year out of range"))
    }
}

fn office(holder: Holder, title: &str, term: u8, appointment: AppointmentRule) -> (Holder, Office) {
    (
        holder,
        Office {
            holder,
            title: title.into(),
            term,
            appointment,
        },
    )
}

fn set(p: &[Power]) -> BTreeSet<Power> {
    p.iter().copied().collect()
}

/// Builds a template constitution for `year`. In realism mode institutions
/// outside their epoch are left out (referendum, judicial review).
pub fn template(t: Template, year: Year, mode: Mode) -> Constitution {
    use AppointmentRule as A;
    use Holder as H;
    use Power as P;
    let referendum = mode == Mode::Sandbox || year >= REFERENDUM_FROM;
    let review = mode == Mode::Sandbox || year >= JUDICIAL_REVIEW_FROM;
    let court = |c: &mut BTreeSet<Power>| {
        if review {
            c.insert(P::JudicialReview);
        }
    };
    let mut articles = Vec::new();
    let c = match t {
        Template::AbsoluteMonarchy => {
            articles.push((
                "Herrschaft",
                "Der Monarch vereint Gesetzgebung, Regierung und Rechtsprechung in seiner Person.",
            ));
            articles.push((
                "Thronfolge",
                "Die Krone geht nach der Hausordnung der Dynastie über.",
            ));
            Constitution {
                form: GovForm::Monarchy,
                name: "Absolute Monarchie".into(),
                offices: [
                    office(H::HeadOfState, "Monarch", 0, A::Hereditary),
                    office(H::Government, "Kanzler", 0, A::ByHeadOfState),
                    office(H::Court, "Hofgericht", 0, A::ByHeadOfState),
                ]
                .into(),
                legislature: LegislatureKind::None,
                seats: 0,
                court_independent: false,
                powers: [
                    (
                        H::HeadOfState,
                        set(&[
                            P::Legislate,
                            P::Budget,
                            P::DeclareWar,
                            P::MakePeace,
                            P::Appoint,
                            P::Dismiss,
                            P::DeclareEmergency,
                            P::Amend,
                            P::Pardon,
                        ]),
                    ),
                    (H::Government, set(&[P::Budget])),
                ]
                .into(),
                emergency: EmergencyRule {
                    max_years: 0,
                    transfers_to: H::HeadOfState,
                    suspends: BTreeSet::new(),
                },
                procedure: Procedure::Decree,
                articles: BTreeMap::new(),
                enacted: year,
            }
        }
        Template::ConstitutionalMonarchy => {
            articles.push((
                "Krone",
                "Der Monarch ist Staatsoberhaupt und ernennt die Regierung mit Zustimmung des Parlaments.",
            ));
            articles.push((
                "Parlament",
                "Das Parlament beschließt Gesetze und Haushalt und entscheidet über Krieg und Frieden.",
            ));
            let mut c = set(&[]);
            court(&mut c);
            Constitution {
                form: GovForm::Monarchy,
                name: "Konstitutionelle Monarchie".into(),
                offices: [
                    office(H::HeadOfState, "Monarch", 0, A::Hereditary),
                    office(H::Government, "Premierminister", 4, A::ByHeadWithConsent),
                    office(H::Legislature, "Parlament", 4, A::PopularElection),
                    office(H::Court, "Oberster Gerichtshof", 0, A::ByHeadWithConsent),
                ]
                .into(),
                legislature: LegislatureKind::Bicameral,
                seats: 400,
                court_independent: true,
                powers: [
                    (H::HeadOfState, set(&[P::Appoint, P::Dissolve, P::Pardon])),
                    (
                        H::Government,
                        set(&[
                            P::Budget,
                            P::Appoint,
                            P::Dismiss,
                            P::DeclareEmergency,
                            P::Amend,
                        ]),
                    ),
                    (
                        H::Legislature,
                        set(&[
                            P::Legislate,
                            P::Budget,
                            P::DeclareWar,
                            P::MakePeace,
                            P::Amend,
                            P::Dismiss,
                        ]),
                    ),
                    (H::Court, c),
                ]
                .into(),
                emergency: EmergencyRule {
                    max_years: 1,
                    transfers_to: H::Government,
                    suspends: set(&[P::Legislate]),
                },
                procedure: Procedure::Legislature(67),
                articles: BTreeMap::new(),
                enacted: year,
            }
        }
        Template::PresidentialRepublic => {
            articles.push((
                "Präsident",
                "Der Präsident wird vom Volk gewählt, leitet die Regierung und kann Gesetze zurückweisen.",
            ));
            articles.push((
                "Kongress",
                "Der Kongress beschließt Gesetze und Haushalt und erklärt den Krieg.",
            ));
            let mut c = set(&[]);
            court(&mut c);
            Constitution {
                form: GovForm::Republic,
                name: "Präsidialrepublik".into(),
                offices: [
                    office(H::HeadOfState, "Präsident", 4, A::PopularElection),
                    office(H::Government, "Kabinett", 4, A::ByHeadWithConsent),
                    office(H::Legislature, "Kongress", 2, A::PopularElection),
                    office(H::Court, "Oberstes Gericht", 0, A::ByHeadWithConsent),
                ]
                .into(),
                legislature: LegislatureKind::Bicameral,
                seats: 500,
                court_independent: true,
                powers: [
                    (
                        H::HeadOfState,
                        set(&[
                            P::Appoint,
                            P::Dismiss,
                            P::Veto,
                            P::DeclareEmergency,
                            P::MakePeace,
                            P::Pardon,
                        ]),
                    ),
                    (H::Government, set(&[P::Budget])),
                    (
                        H::Legislature,
                        set(&[P::Legislate, P::Budget, P::DeclareWar, P::Amend, P::Dismiss]),
                    ),
                    (H::Court, c),
                ]
                .into(),
                emergency: EmergencyRule {
                    max_years: 1,
                    transfers_to: H::HeadOfState,
                    suspends: set(&[P::Legislate]),
                },
                procedure: if referendum {
                    Procedure::Both {
                        legislature: 67,
                        referendum: 51,
                    }
                } else {
                    Procedure::Legislature(67)
                },
                articles: BTreeMap::new(),
                enacted: year,
            }
        }
        Template::ParliamentaryRepublic | Template::FederalRepublic => {
            let federal = t == Template::FederalRepublic;
            articles.push((
                "Republik",
                "Das Recht geht vom Volk aus. Die Regierung ist dem Parlament verantwortlich.",
            ));
            if federal {
                articles.push((
                    "Bund und Länder",
                    "Die Länder wirken in der zweiten Kammer an der Gesetzgebung des Bundes mit.",
                ));
            }
            let mut c = set(&[]);
            court(&mut c);
            Constitution {
                form: GovForm::Republic,
                name: if federal {
                    "Bundesstaat".into()
                } else {
                    "Parlamentarische Republik".into()
                },
                offices: [
                    office(
                        H::HeadOfState,
                        "Bundespräsident",
                        6,
                        if federal {
                            A::PopularElection
                        } else {
                            A::ByLegislature
                        },
                    ),
                    office(H::Government, "Regierung", 4, A::ByHeadWithConsent),
                    office(H::Legislature, "Nationalrat", 4, A::PopularElection),
                    office(H::Court, "Verfassungsgerichtshof", 12, A::ByLegislature),
                ]
                .into(),
                legislature: if federal {
                    LegislatureKind::Bicameral
                } else {
                    LegislatureKind::Unicameral
                },
                seats: if federal { 225 } else { 183 },
                court_independent: true,
                powers: [
                    (H::HeadOfState, set(&[P::Appoint, P::Dissolve, P::Pardon])),
                    (
                        H::Government,
                        set(&[P::Budget, P::Dismiss, P::DeclareEmergency, P::Amend]),
                    ),
                    (
                        H::Legislature,
                        set(&[
                            P::Legislate,
                            P::Budget,
                            P::DeclareWar,
                            P::MakePeace,
                            P::Amend,
                            P::Dismiss,
                        ]),
                    ),
                    (H::Court, c),
                ]
                .into(),
                emergency: EmergencyRule {
                    max_years: 1,
                    transfers_to: H::Government,
                    suspends: set(&[P::Legislate]),
                },
                procedure: if federal && referendum {
                    Procedure::Both {
                        legislature: 67,
                        referendum: 51,
                    }
                } else {
                    Procedure::Legislature(67)
                },
                articles: BTreeMap::new(),
                enacted: year,
            }
        }
    };
    let mut c = c;
    for (i, (title, text)) in articles.into_iter().enumerate() {
        c.articles.insert(
            ArticleId(i as u32 + 1),
            Article {
                title: title.into(),
                text: text.into(),
            },
        );
    }
    c.powers.retain(|_, p| !p.is_empty());
    c
}

/// Structural rules of a constitution. With `epoch = Some(year)` the realism
/// epoch rules are checked as well.
pub fn validate_constitution(c: &Constitution, epoch: Option<Year>) -> Result<(), CommandError> {
    use AppointmentRule as A;
    use Holder as H;
    check_text(&c.name, MAX_TEXT_BYTES)?;
    check_year(c.enacted)?;
    let head = c
        .offices
        .get(&H::HeadOfState)
        .ok_or_else(|| invalid("a constitution needs a head of state"))?;
    let has_leg = c.legislature != LegislatureKind::None;
    for (h, o) in &c.offices {
        if *h != o.holder || *h == H::People {
            return Err(invalid("office keyed by the wrong organ"));
        }
        check_text(&o.title, MAX_TEXT_BYTES)?;
        if o.term > MAX_TERM {
            return Err(invalid("term must be 0..=99 years"));
        }
        match o.appointment {
            A::Hereditary if *h != H::HeadOfState => {
                return Err(invalid("only the head of state may be hereditary"));
            }
            A::Hereditary if o.term != 0 => {
                return Err(invalid("a hereditary office is held for life"));
            }
            A::Cooptation if *h != H::Court => {
                return Err(invalid("only the court may co-opt"));
            }
            A::ByLegislature | A::ByHeadWithConsent if !has_leg => {
                return Err(invalid("appointment needs a legislature"));
            }
            A::ByLegislature if *h == H::Legislature => {
                return Err(invalid("a legislature cannot elect itself"));
            }
            A::ByHeadOfState | A::ByHeadWithConsent if *h == H::HeadOfState => {
                return Err(invalid("the head of state cannot appoint itself"));
            }
            _ => {}
        }
    }
    match c.form {
        GovForm::Republic if head.appointment == A::Hereditary || head.term == 0 => {
            return Err(invalid(
                "a republic has no hereditary head of state and a limited term",
            ));
        }
        _ => {}
    }
    if has_leg != c.offices.contains_key(&H::Legislature) {
        return Err(invalid("legislature office and structure disagree"));
    }
    if has_leg && (c.seats == 0 || c.seats > MAX_SEATS) {
        return Err(invalid("legislature seats must be 1..=1000"));
    }
    if !has_leg && c.seats != 0 {
        return Err(invalid("no seats without a legislature"));
    }
    if let Some(l) = c.offices.get(&H::Legislature)
        && !matches!(l.appointment, A::PopularElection | A::ByHeadOfState)
    {
        return Err(invalid(
            "a legislature is elected or appointed by the head of state",
        ));
    }
    if c.court_independent && !c.offices.contains_key(&H::Court) {
        return Err(invalid("an independent court needs a court"));
    }
    let exists = |h: Holder| h == H::People || c.offices.contains_key(&h);
    for (h, ps) in &c.powers {
        if !exists(*h) {
            return Err(invalid("powers for an organ that does not exist"));
        }
        if ps.is_empty() {
            return Err(invalid("empty power sets are not stored"));
        }
        if ps.contains(&Power::JudicialReview) && *h != H::Court {
            return Err(invalid("only the court reviews laws"));
        }
    }
    let held = |p: Power| c.powers.values().any(|s| s.contains(&p));
    if !held(Power::Legislate) {
        return Err(invalid("some organ must legislate"));
    }
    if !held(Power::Amend) {
        return Err(invalid("some organ must be able to propose amendments"));
    }
    for t in [c.procedure.legislature(), c.procedure.referendum()]
        .into_iter()
        .flatten()
    {
        if !(51..=100).contains(&t) {
            return Err(invalid("thresholds must be 51..=100 percent"));
        }
    }
    if c.procedure.legislature().is_some() && !has_leg {
        return Err(invalid("procedure needs a legislature"));
    }
    let e = &c.emergency;
    if e.max_years > MAX_EMERGENCY_YEARS {
        return Err(invalid("emergency lasts at most 10 years"));
    }
    if e.max_years > 0 {
        if e.transfers_to == H::People || !exists(e.transfers_to) {
            return Err(invalid("emergency powers go to an existing organ"));
        }
        if !held(Power::DeclareEmergency) {
            return Err(invalid("an emergency rule needs an organ that declares it"));
        }
        if e.suspends.contains(&Power::JudicialReview) && e.transfers_to != H::Court {
            return Err(invalid("judicial review cannot move to another organ"));
        }
    } else if !e.suspends.is_empty() {
        return Err(invalid("no suspended powers without an emergency"));
    }
    if c.articles.len() > MAX_ARTICLES {
        return Err(invalid("at most 64 articles"));
    }
    for a in c.articles.values() {
        check_text(&a.title, MAX_TEXT_BYTES)?;
        check_text(&a.text, MAX_ARTICLE_BYTES)?;
    }
    if let Some(year) = epoch {
        if c.procedure.referendum().is_some() && year < REFERENDUM_FROM {
            return Err(conflict(format!(
                "referendums exist from {REFERENDUM_FROM}"
            )));
        }
        if held(Power::JudicialReview) && year < JUDICIAL_REVIEW_FROM {
            return Err(conflict(format!(
                "judicial review exists from {JUDICIAL_REVIEW_FROM}"
            )));
        }
    }
    Ok(())
}

/// Applies a change to a copy of `c`. `next_article` is the id for an added
/// article. Structural validation is left to [`validate_constitution`].
pub fn apply_change(
    c: &Constitution,
    change: &Change,
    next_article: u32,
    year: Year,
    mode: Mode,
) -> Result<Constitution, CommandError> {
    let mut n = c.clone();
    match change {
        Change::SetForm(f, name) => {
            n.form = *f;
            n.name = name.clone();
        }
        Change::SetOffice(o) => {
            n.offices.insert(o.holder, o.clone());
        }
        Change::RemoveOffice(h) => {
            if !matches!(h, Holder::Government | Holder::Court) {
                return Err(invalid("only government and court offices can be removed"));
            }
            if n.offices.remove(h).is_none() {
                return Err(CommandError::UnknownTarget("office".into()));
            }
            n.powers.remove(h);
            if *h == Holder::Court {
                n.court_independent = false;
            }
        }
        Change::SetLegislature(k, seats) => {
            n.legislature = *k;
            n.seats = *seats;
            if *k == LegislatureKind::None {
                n.offices.remove(&Holder::Legislature);
                n.powers.remove(&Holder::Legislature);
            } else {
                n.offices
                    .entry(Holder::Legislature)
                    .or_insert_with(|| Office {
                        holder: Holder::Legislature,
                        title: "Parlament".into(),
                        term: 4,
                        appointment: AppointmentRule::PopularElection,
                    });
            }
        }
        Change::SetCourtIndependent(b) => n.court_independent = *b,
        Change::Grant(h, p) => {
            if !n.powers.entry(*h).or_default().insert(*p) {
                return Err(conflict("power already granted".into()));
            }
        }
        Change::Revoke(h, p) => {
            let removed = n.powers.get_mut(h).is_some_and(|s| s.remove(p));
            if !removed {
                return Err(CommandError::UnknownTarget("power".into()));
            }
            n.powers.retain(|_, s| !s.is_empty());
        }
        Change::SetEmergency(e) => n.emergency = e.clone(),
        Change::SetProcedure(p) => n.procedure = *p,
        Change::AddArticle(a) => {
            n.articles.insert(ArticleId(next_article), a.clone());
        }
        Change::EditArticle(id, a) => match n.articles.get_mut(id) {
            Some(x) => *x = a.clone(),
            None => return Err(CommandError::UnknownTarget(format!("article {}", id.0))),
        },
        Change::RemoveArticle(id) => {
            if n.articles.remove(id).is_none() {
                return Err(CommandError::UnknownTarget(format!("article {}", id.0)));
            }
        }
        Change::Adopt(t) => {
            // Article ids of the template are renumbered from `next_article`.
            let mut fresh = template(*t, year, mode);
            fresh.articles = fresh
                .articles
                .into_values()
                .enumerate()
                .map(|(i, a)| (ArticleId(next_article + i as u32), a))
                .collect();
            n = fresh;
        }
    }
    n.enacted = year;
    Ok(n)
}

/// How many article ids a change consumes.
fn article_ids_used(change: &Change, year: Year, mode: Mode) -> u32 {
    match change {
        Change::AddArticle(_) => 1,
        Change::Adopt(t) => template(*t, year, mode).articles.len() as u32,
        _ => 0,
    }
}

fn change_valid(c: &Change) -> Result<(), CommandError> {
    match c {
        Change::SetForm(_, name) => check_text(name, MAX_TEXT_BYTES),
        Change::AddArticle(a) | Change::EditArticle(_, a) => {
            check_text(&a.title, MAX_TEXT_BYTES)?;
            check_text(&a.text, MAX_ARTICLE_BYTES)
        }
        _ => Ok(()),
    }
}

impl ConstitutionState {
    /// Empty state (realism mode).
    pub fn new() -> Self {
        Self::default()
    }

    fn polity(&self, p: PolityRef) -> Result<&PolityConstitution, CommandError> {
        self.polities
            .get(&p)
            .ok_or_else(|| CommandError::UnknownTarget(format!("constitution of polity {p}")))
    }

    fn epoch(&self, year: Year) -> Option<Year> {
        (self.mode == Mode::Realism).then_some(year)
    }

    /// Effective powers of an organ in `year`, the emergency included.
    pub fn powers(&self, polity: PolityRef, h: Holder, year: Year) -> BTreeSet<Power> {
        let Some(pc) = self.polities.get(&polity) else {
            return BTreeSet::new();
        };
        let c = &pc.constitution;
        let mut p = c.powers_of(h);
        if pc
            .emergency
            .is_some_and(|e| (e.since..=e.until).contains(&year))
        {
            let e = &c.emergency;
            if h == e.transfers_to {
                p.extend(e.suspends.iter().copied());
            } else {
                p.retain(|x| !e.suspends.contains(x));
            }
        }
        p
    }

    /// Whether `by` may perform `action` in `polity` and `year`.
    pub fn authorize(
        &self,
        polity: PolityRef,
        by: Holder,
        action: Action,
        year: Year,
    ) -> Result<(), CommandError> {
        use AppointmentRule as A;
        let c = &self.polity(polity)?.constitution;
        if by != Holder::People && !c.offices.contains_key(&by) {
            return Err(CommandError::UnknownTarget("organ".into()));
        }
        let powers = self.powers(polity, by, year);
        let ok = match action {
            Action::Use(p) => powers.contains(&p),
            Action::Appoint(target) => {
                let o = c
                    .offices
                    .get(&target)
                    .ok_or_else(|| CommandError::UnknownTarget("office".into()))?;
                match o.appointment {
                    A::Hereditary => false,
                    A::PopularElection => by == Holder::People,
                    A::ByLegislature => by == Holder::Legislature,
                    A::Cooptation => by == target,
                    A::ByHeadOfState | A::ByHeadWithConsent => {
                        by == Holder::HeadOfState && powers.contains(&Power::Appoint)
                    }
                }
            }
            Action::Dismiss(target) => {
                let o = c
                    .offices
                    .get(&target)
                    .ok_or_else(|| CommandError::UnknownTarget("office".into()))?;
                let independent = target == Holder::Court && c.court_independent;
                let appointer = match o.appointment {
                    A::Hereditary => None,
                    A::PopularElection | A::ByLegislature | A::Cooptation => {
                        Some(Holder::Legislature)
                    }
                    A::ByHeadOfState | A::ByHeadWithConsent => Some(Holder::HeadOfState),
                };
                // An independent court is only removed by the legislature;
                // the government may dismiss what the head of state appointed.
                let by_ok = match appointer {
                    None => false,
                    Some(_) if independent => by == Holder::Legislature,
                    Some(Holder::HeadOfState) => {
                        by == Holder::HeadOfState || by == Holder::Government
                    }
                    Some(a) => by == a,
                };
                by_ok && by != target && powers.contains(&Power::Dismiss)
            }
        };
        if ok {
            Ok(())
        } else {
            Err(CommandError::Unauthorized)
        }
    }

    /// Validates without side effects.
    pub fn validate(&self, cmd: &ConstitutionCommand) -> Result<(), CommandError> {
        use ConstitutionCommand as C;
        match cmd {
            C::Establish {
                polity,
                template: t,
                year,
            } => {
                check_year(*year)?;
                if self.polities.contains_key(polity) {
                    return Err(conflict(format!(
                        "polity {polity} already has a constitution"
                    )));
                }
                self.check_ids(article_ids_used(&Change::Adopt(*t), *year, self.mode))?;
                validate_constitution(&template(*t, *year, self.mode), self.epoch(*year))?;
            }
            C::Propose {
                polity,
                by,
                change,
                year,
            } => {
                check_year(*year)?;
                change_valid(change)?;
                let pc = self.polity(*polity)?;
                self.authorize(*polity, *by, Action::Use(Power::Amend), *year)?;
                let pending = self
                    .amendments
                    .values()
                    .filter(|a| a.polity == *polity && a.status == AmendmentStatus::Pending)
                    .count();
                if pending >= MAX_PENDING {
                    return Err(conflict("too many pending amendments".into()));
                }
                if self.next_amendment == u32::MAX {
                    return Err(conflict("amendment ids exhausted".into()));
                }
                let n = apply_change(&pc.constitution, change, 0, *year, self.mode)?;
                validate_constitution(&n, self.epoch(*year))?;
            }
            C::Decide {
                amendment,
                legislature_yes,
                referendum_yes,
                year,
            } => {
                check_year(*year)?;
                let a = self.pending(*amendment)?;
                if *year < a.proposed {
                    return Err(invalid("decision before proposal"));
                }
                if legislature_yes.is_some() != a.procedure.legislature().is_some()
                    || referendum_yes.is_some() != a.procedure.referendum().is_some()
                {
                    return Err(invalid("votes do not match the procedure"));
                }
                if legislature_yes.is_some_and(|v| v > 100)
                    || referendum_yes.is_some_and(|v| v > 100)
                {
                    return Err(invalid("votes are percentages 0..=100"));
                }
                self.check_ids(article_ids_used(&a.change, *year, self.mode))?;
                // An adopted reform must still fit the constitution in force.
                if self.passes(a, *legislature_yes, *referendum_yes) {
                    let pc = self.polity(a.polity)?;
                    let n = apply_change(&pc.constitution, &a.change, 0, *year, self.mode)
                        .map_err(|e| conflict(format!("amendment no longer applies: {e}")))?;
                    validate_constitution(&n, self.epoch(*year))
                        .map_err(|e| conflict(format!("amendment no longer applies: {e}")))?;
                }
            }
            C::Withdraw { amendment, year } => {
                check_year(*year)?;
                let a = self.pending(*amendment)?;
                if *year < a.proposed {
                    return Err(invalid("withdrawal before proposal"));
                }
            }
            C::DeclareEmergency {
                polity,
                by,
                year,
                years,
            } => {
                check_year(*year)?;
                let pc = self.polity(*polity)?;
                self.authorize(*polity, *by, Action::Use(Power::DeclareEmergency), *year)?;
                let max = pc.constitution.emergency.max_years;
                if max == 0 {
                    return Err(conflict("the constitution has no emergency rule".into()));
                }
                if *years == 0 || *years > max {
                    return Err(invalid("emergency duration outside the constitution"));
                }
                check_year(year.saturating_add(i32::from(*years) - 1))?;
                if pc.emergency.is_some_and(|e| e.until >= *year) {
                    return Err(conflict("an emergency is already active".into()));
                }
            }
            C::EndEmergency { polity, year } => {
                check_year(*year)?;
                match self.polity(*polity)?.emergency {
                    Some(e) if *year >= e.since => {}
                    Some(_) => return Err(invalid("end before the emergency began")),
                    None => return Err(CommandError::UnknownTarget("emergency".into())),
                }
            }
            C::Exercise {
                polity,
                by,
                action,
                year,
            } => {
                check_year(*year)?;
                self.authorize(*polity, *by, *action, *year)?;
            }
            C::Override {
                polity,
                change,
                reason,
                year,
            } => {
                check_year(*year)?;
                if self.mode != Mode::Sandbox {
                    return Err(CommandError::Unauthorized);
                }
                check_text(reason, MAX_TEXT_BYTES)?;
                change_valid(change)?;
                self.check_ids(article_ids_used(change, *year, self.mode))?;
                let n = match (self.polities.get(polity), change) {
                    (Some(pc), _) => apply_change(&pc.constitution, change, 0, *year, self.mode)?,
                    (None, Change::Adopt(t)) => template(*t, *year, self.mode),
                    (None, _) => {
                        return Err(CommandError::UnknownTarget(format!(
                            "constitution of polity {polity}"
                        )));
                    }
                };
                validate_constitution(&n, None)?;
            }
            C::Abolish(polity) => {
                self.polity(*polity)?;
            }
            C::SetMode { mode, reason, year } => {
                check_year(*year)?;
                check_text(reason, MAX_TEXT_BYTES)?;
                if *mode == self.mode {
                    return Err(conflict("mode unchanged".into()));
                }
                if *mode == Mode::Realism {
                    // Back to realism only if every constitution fits its epoch.
                    for (p, pc) in &self.polities {
                        validate_constitution(&pc.constitution, Some(*year)).map_err(|e| {
                            conflict(format!("polity {p} breaks realism rules: {e}"))
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    fn check_ids(&self, extra: u32) -> Result<(), CommandError> {
        if u64::from(self.next_article) + u64::from(extra) >= u64::from(u32::MAX) {
            return Err(conflict("article ids exhausted".into()));
        }
        Ok(())
    }

    fn pending(&self, id: AmendmentId) -> Result<&Amendment, CommandError> {
        let a = self
            .amendments
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("amendment {}", id.0)))?;
        if a.status != AmendmentStatus::Pending {
            return Err(conflict(format!("amendment {} is already decided", id.0)));
        }
        Ok(a)
    }

    /// Whether the votes meet the frozen procedure of an amendment.
    pub fn passes(&self, a: &Amendment, legislature: Option<u8>, referendum: Option<u8>) -> bool {
        let meets = |need: Option<u8>, got: Option<u8>| match need {
            None => true,
            Some(t) => got.is_some_and(|g| g >= t),
        };
        meets(a.procedure.legislature(), legislature) && meets(a.procedure.referendum(), referendum)
    }

    fn install(&mut self, polity: PolityRef, c: Constitution, used: u32) {
        self.next_article += used;
        match self.polities.get_mut(&polity) {
            Some(pc) => pc.constitution = c,
            None => {
                self.polities.insert(
                    polity,
                    PolityConstitution {
                        constitution: c,
                        emergency: None,
                    },
                );
            }
        }
    }

    fn log(&mut self, e: LogEntry) -> ConstitutionEvent {
        self.log.push(e);
        ConstitutionEvent::Logged(self.log.len() as u32 - 1)
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &ConstitutionCommand) -> Vec<ConstitutionEvent> {
        use ConstitutionCommand as C;
        let mut ev = Vec::new();
        match cmd {
            C::Establish {
                polity,
                template: t,
                year,
            } => {
                let c = apply_change(
                    &template(*t, *year, self.mode),
                    &Change::Adopt(*t),
                    self.next_article,
                    *year,
                    self.mode,
                )
                .expect("adopting a template never fails");
                let used = c.articles.len() as u32;
                self.install(*polity, c, used);
                ev.push(ConstitutionEvent::Changed(*polity));
            }
            C::Propose {
                polity,
                by,
                change,
                year,
            } => {
                let id = AmendmentId(self.next_amendment);
                self.next_amendment += 1;
                let procedure = self.polities[polity].constitution.procedure;
                self.amendments.insert(
                    id,
                    Amendment {
                        id,
                        polity: *polity,
                        by: *by,
                        change: change.clone(),
                        procedure,
                        proposed: *year,
                        legislature_yes: None,
                        referendum_yes: None,
                        status: AmendmentStatus::Pending,
                    },
                );
                ev.push(ConstitutionEvent::Amendment(id));
            }
            C::Decide {
                amendment,
                legislature_yes,
                referendum_yes,
                year,
            } => {
                let a = self.amendments[amendment].clone();
                let adopted = self.passes(&a, *legislature_yes, *referendum_yes);
                if adopted {
                    let used = article_ids_used(&a.change, *year, self.mode);
                    let n = apply_change(
                        &self.polities[&a.polity].constitution,
                        &a.change,
                        self.next_article,
                        *year,
                        self.mode,
                    )
                    .expect("validated");
                    self.install(a.polity, n, used);
                    ev.push(ConstitutionEvent::Changed(a.polity));
                }
                let m = self.amendments.get_mut(amendment).expect("validated");
                m.legislature_yes = *legislature_yes;
                m.referendum_yes = *referendum_yes;
                m.status = if adopted {
                    AmendmentStatus::Adopted(*year)
                } else {
                    AmendmentStatus::Rejected(*year)
                };
                ev.push(ConstitutionEvent::Amendment(*amendment));
            }
            C::Withdraw { amendment, year } => {
                self.amendments
                    .get_mut(amendment)
                    .expect("validated")
                    .status = AmendmentStatus::Withdrawn(*year);
                ev.push(ConstitutionEvent::Amendment(*amendment));
            }
            C::DeclareEmergency {
                polity,
                year,
                years,
                ..
            } => {
                self.polities.get_mut(polity).expect("validated").emergency = Some(Emergency {
                    since: *year,
                    until: *year + i32::from(*years) - 1,
                });
                ev.push(ConstitutionEvent::Emergency(*polity));
            }
            C::EndEmergency { polity, year } => {
                let pc = self.polities.get_mut(polity).expect("validated");
                let since = pc.emergency.expect("validated").since;
                // Ending in its first year removes it; later it ends the year before.
                pc.emergency = (*year > since).then_some(Emergency {
                    since,
                    until: *year - 1,
                });
                ev.push(ConstitutionEvent::Emergency(*polity));
            }
            C::Exercise {
                polity, by, action, ..
            } => ev.push(ConstitutionEvent::Exercised {
                polity: *polity,
                by: *by,
                action: *action,
            }),
            C::Override {
                polity,
                change,
                reason,
                year,
            } => {
                let used = article_ids_used(change, *year, self.mode);
                let n = match self.polities.get(polity) {
                    Some(pc) => apply_change(
                        &pc.constitution,
                        change,
                        self.next_article,
                        *year,
                        self.mode,
                    ),
                    None => apply_change(
                        &template(Template::AbsoluteMonarchy, *year, self.mode),
                        change,
                        self.next_article,
                        *year,
                        self.mode,
                    ),
                }
                .expect("validated");
                self.install(*polity, n, used);
                ev.push(ConstitutionEvent::Changed(*polity));
                ev.push(self.log(LogEntry::Override {
                    polity: *polity,
                    year: *year,
                    reason: reason.clone(),
                    change: change.clone(),
                }));
            }
            C::Abolish(polity) => {
                self.polities.remove(polity);
                for a in self.amendments.values_mut() {
                    if a.polity == *polity && a.status == AmendmentStatus::Pending {
                        a.status = AmendmentStatus::Withdrawn(a.proposed);
                    }
                }
                ev.push(ConstitutionEvent::Changed(*polity));
            }
            C::SetMode { mode, reason, year } => {
                self.mode = *mode;
                ev.push(self.log(LogEntry::ModeChanged {
                    year: *year,
                    mode: *mode,
                    reason: reason.clone(),
                }));
            }
        }
        debug_assert!(self.check().is_empty(), "{:?}", self.check());
        ev
    }

    /// Validates and applies.
    pub fn execute(
        &mut self,
        c: &ConstitutionCommand,
    ) -> Result<Vec<ConstitutionEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        for (p, pc) in &self.polities {
            if let Err(err) = validate_constitution(&pc.constitution, None) {
                e.push(format!("polity {p}: {err}"));
            }
            for id in pc.constitution.articles.keys() {
                if id.0 == 0 || id.0 >= self.next_article {
                    e.push(format!("polity {p}: article {} out of range", id.0));
                }
            }
            if pc.emergency.is_some_and(|em| em.until < em.since) {
                e.push(format!("polity {p}: emergency ends before it begins"));
            }
        }
        let mut articles = BTreeSet::new();
        for pc in self.polities.values() {
            for id in pc.constitution.articles.keys() {
                if !articles.insert(*id) {
                    e.push(format!("article {} shared", id.0));
                }
            }
        }
        for (id, a) in &self.amendments {
            if *id != a.id || id.0 == 0 || id.0 >= self.next_amendment {
                e.push(format!("amendment {} id mismatch", id.0));
            }
            if a.status == AmendmentStatus::Pending && !self.polities.contains_key(&a.polity) {
                e.push(format!("pending amendment {} without constitution", id.0));
            }
            if matches!(a.status, AmendmentStatus::Adopted(_))
                && !self.passes(a, a.legislature_yes, a.referendum_yes)
            {
                e.push(format!(
                    "amendment {} adopted without meeting its procedure",
                    id.0
                ));
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &ConstitutionQuery) -> ConstitutionAnswer {
        match q {
            ConstitutionQuery::Constitution(p) => {
                ConstitutionAnswer::Constitution(self.polities.get(p).cloned())
            }
            ConstitutionQuery::Powers(p, h, y) => {
                ConstitutionAnswer::Powers(self.powers(*p, *h, *y))
            }
            ConstitutionQuery::Amendments(p) => ConstitutionAnswer::Amendments(
                self.amendments
                    .values()
                    .filter(|a| a.polity == *p)
                    .cloned()
                    .collect(),
            ),
            ConstitutionQuery::Check => ConstitutionAnswer::Check(self.check()),
        }
    }
}

/// Seed fixture: three polities with templates, one adopted and one rejected
/// amendment, an emergency and a logged sandbox override.
pub fn seed_fixture() -> ConstitutionState {
    use ConstitutionCommand as C;
    let mut s = ConstitutionState::new();
    let run = |s: &mut ConstitutionState, c: C| {
        s.execute(&c).expect("fixture command");
    };
    run(
        &mut s,
        C::Establish {
            polity: 1,
            template: Template::FederalRepublic,
            year: 1936,
        },
    );
    run(
        &mut s,
        C::Establish {
            polity: 2,
            template: Template::AbsoluteMonarchy,
            year: 1700,
        },
    );
    run(
        &mut s,
        C::Establish {
            polity: 3,
            template: Template::ConstitutionalMonarchy,
            year: 1900,
        },
    );
    run(
        &mut s,
        C::Propose {
            polity: 1,
            by: Holder::Legislature,
            change: Change::AddArticle(Article {
                title: "Neutralität".into(),
                text: "Der Staat tritt keinem militärischen Bündnis bei.".into(),
            }),
            year: 1936,
        },
    );
    run(
        &mut s,
        C::Decide {
            amendment: AmendmentId(1),
            legislature_yes: Some(70),
            referendum_yes: Some(58),
            year: 1936,
        },
    );
    run(
        &mut s,
        C::Propose {
            polity: 3,
            by: Holder::Government,
            change: Change::SetProcedure(Procedure::Legislature(51)),
            year: 1910,
        },
    );
    run(
        &mut s,
        C::Decide {
            amendment: AmendmentId(2),
            legislature_yes: Some(55),
            referendum_yes: None,
            year: 1911,
        },
    );
    run(
        &mut s,
        C::DeclareEmergency {
            polity: 3,
            by: Holder::Government,
            year: 1914,
            years: 1,
        },
    );
    run(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Szenario-Test".into(),
            year: 1936,
        },
    );
    run(
        &mut s,
        C::Override {
            polity: 2,
            change: Change::SetForm(GovForm::Free, "Fürstentum".into()),
            reason: "Eigene Staatsform".into(),
            year: 1936,
        },
    );
    s
}

/// F-07 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct ConstitutionDomain;

impl Domain for ConstitutionDomain {
    const SCHEMA_ID: &'static str = "kod.constitution";
    const SCHEMA_VERSION: u32 = 1;
    type State = ConstitutionState;
    type Command = ConstitutionCommand;
    type Event = ConstitutionEvent;
    type Query = ConstitutionQuery;
    type Answer = ConstitutionAnswer;

    fn validate(
        state: &ConstitutionState,
        _actor: ActorId,
        c: &ConstitutionCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut ConstitutionState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &ConstitutionCommand,
        events: &mut Vec<ConstitutionEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &ConstitutionState, q: &ConstitutionQuery) -> ConstitutionAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for AmendmentId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for AmendmentId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}
impl Encode for ArticleId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for ArticleId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}

fn bad_tag(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

impl Encode for Procedure {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Decree => enc.put(&0u8),
            Self::Legislature(p) => {
                enc.put(&1u8);
                enc.put(p);
            }
            Self::Referendum(p) => {
                enc.put(&2u8);
                enc.put(p);
            }
            Self::Both {
                legislature,
                referendum,
            } => {
                enc.put(&3u8);
                enc.put(legislature);
                enc.put(referendum);
            }
        }
    }
}
impl Decode for Procedure {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Decree,
            1 => Self::Legislature(dec.get()?),
            2 => Self::Referendum(dec.get()?),
            3 => Self::Both {
                legislature: dec.get()?,
                referendum: dec.get()?,
            },
            _ => return Err(bad_tag("Procedure", tag)),
        })
    }
}

struct_codec!(Office {
    holder,
    title,
    term,
    appointment
});
struct_codec!(EmergencyRule {
    max_years,
    transfers_to,
    suspends
});
struct_codec!(Article { title, text });
struct_codec!(Constitution {
    form,
    name,
    offices,
    legislature,
    seats,
    court_independent,
    powers,
    emergency,
    procedure,
    articles,
    enacted
});
struct_codec!(Emergency { since, until });
struct_codec!(PolityConstitution {
    constitution,
    emergency
});
struct_codec!(Amendment {
    id,
    polity,
    by,
    change,
    procedure,
    proposed,
    legislature_yes,
    referendum_yes,
    status
});
struct_codec!(ConstitutionState {
    mode,
    polities,
    amendments,
    log,
    next_amendment,
    next_article
});

impl Encode for Change {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::SetForm(f, n) => {
                enc.put(&0u8);
                enc.put(f);
                enc.put(n);
            }
            Self::SetOffice(o) => {
                enc.put(&1u8);
                enc.put(o);
            }
            Self::RemoveOffice(h) => {
                enc.put(&2u8);
                enc.put(h);
            }
            Self::SetLegislature(k, s) => {
                enc.put(&3u8);
                enc.put(k);
                enc.put(s);
            }
            Self::SetCourtIndependent(b) => {
                enc.put(&4u8);
                enc.put(b);
            }
            Self::Grant(h, p) => {
                enc.put(&5u8);
                enc.put(h);
                enc.put(p);
            }
            Self::Revoke(h, p) => {
                enc.put(&6u8);
                enc.put(h);
                enc.put(p);
            }
            Self::SetEmergency(e) => {
                enc.put(&7u8);
                enc.put(e);
            }
            Self::SetProcedure(p) => {
                enc.put(&8u8);
                enc.put(p);
            }
            Self::AddArticle(a) => {
                enc.put(&9u8);
                enc.put(a);
            }
            Self::EditArticle(id, a) => {
                enc.put(&10u8);
                enc.put(id);
                enc.put(a);
            }
            Self::RemoveArticle(id) => {
                enc.put(&11u8);
                enc.put(id);
            }
            Self::Adopt(t) => {
                enc.put(&12u8);
                enc.put(t);
            }
        }
    }
}
impl Decode for Change {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::SetForm(dec.get()?, dec.get()?),
            1 => Self::SetOffice(dec.get()?),
            2 => Self::RemoveOffice(dec.get()?),
            3 => Self::SetLegislature(dec.get()?, dec.get()?),
            4 => Self::SetCourtIndependent(dec.get()?),
            5 => Self::Grant(dec.get()?, dec.get()?),
            6 => Self::Revoke(dec.get()?, dec.get()?),
            7 => Self::SetEmergency(dec.get()?),
            8 => Self::SetProcedure(dec.get()?),
            9 => Self::AddArticle(dec.get()?),
            10 => Self::EditArticle(dec.get()?, dec.get()?),
            11 => Self::RemoveArticle(dec.get()?),
            12 => Self::Adopt(dec.get()?),
            _ => return Err(bad_tag("Change", tag)),
        })
    }
}

impl Encode for AmendmentStatus {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Pending => enc.put(&0u8),
            Self::Adopted(y) => {
                enc.put(&1u8);
                enc.put(y);
            }
            Self::Rejected(y) => {
                enc.put(&2u8);
                enc.put(y);
            }
            Self::Withdrawn(y) => {
                enc.put(&3u8);
                enc.put(y);
            }
        }
    }
}
impl Decode for AmendmentStatus {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Pending,
            1 => Self::Adopted(dec.get()?),
            2 => Self::Rejected(dec.get()?),
            3 => Self::Withdrawn(dec.get()?),
            _ => return Err(bad_tag("AmendmentStatus", tag)),
        })
    }
}

impl Encode for Action {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Use(p) => {
                enc.put(&0u8);
                enc.put(p);
            }
            Self::Appoint(h) => {
                enc.put(&1u8);
                enc.put(h);
            }
            Self::Dismiss(h) => {
                enc.put(&2u8);
                enc.put(h);
            }
        }
    }
}
impl Decode for Action {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Use(dec.get()?),
            1 => Self::Appoint(dec.get()?),
            2 => Self::Dismiss(dec.get()?),
            _ => return Err(bad_tag("Action", tag)),
        })
    }
}

impl Encode for LogEntry {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Override {
                polity,
                year,
                reason,
                change,
            } => {
                enc.put(&0u8);
                enc.put(polity);
                enc.put(year);
                enc.put(reason);
                enc.put(change);
            }
            Self::ModeChanged { year, mode, reason } => {
                enc.put(&1u8);
                enc.put(year);
                enc.put(mode);
                enc.put(reason);
            }
        }
    }
}
impl Decode for LogEntry {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Override {
                polity: dec.get()?,
                year: dec.get()?,
                reason: dec.get()?,
                change: dec.get()?,
            },
            1 => Self::ModeChanged {
                year: dec.get()?,
                mode: dec.get()?,
                reason: dec.get()?,
            },
            _ => return Err(bad_tag("LogEntry", tag)),
        })
    }
}

impl Encode for ConstitutionCommand {
    fn encode(&self, enc: &mut Encoder) {
        use ConstitutionCommand as C;
        match self {
            C::Establish {
                polity,
                template,
                year,
            } => {
                enc.put(&0u8);
                enc.put(polity);
                enc.put(template);
                enc.put(year);
            }
            C::Propose {
                polity,
                by,
                change,
                year,
            } => {
                enc.put(&1u8);
                enc.put(polity);
                enc.put(by);
                enc.put(change);
                enc.put(year);
            }
            C::Decide {
                amendment,
                legislature_yes,
                referendum_yes,
                year,
            } => {
                enc.put(&2u8);
                enc.put(amendment);
                enc.put(legislature_yes);
                enc.put(referendum_yes);
                enc.put(year);
            }
            C::Withdraw { amendment, year } => {
                enc.put(&3u8);
                enc.put(amendment);
                enc.put(year);
            }
            C::DeclareEmergency {
                polity,
                by,
                year,
                years,
            } => {
                enc.put(&4u8);
                enc.put(polity);
                enc.put(by);
                enc.put(year);
                enc.put(years);
            }
            C::EndEmergency { polity, year } => {
                enc.put(&5u8);
                enc.put(polity);
                enc.put(year);
            }
            C::Exercise {
                polity,
                by,
                action,
                year,
            } => {
                enc.put(&6u8);
                enc.put(polity);
                enc.put(by);
                enc.put(action);
                enc.put(year);
            }
            C::Override {
                polity,
                change,
                reason,
                year,
            } => {
                enc.put(&7u8);
                enc.put(polity);
                enc.put(change);
                enc.put(reason);
                enc.put(year);
            }
            C::Abolish(p) => {
                enc.put(&8u8);
                enc.put(p);
            }
            C::SetMode { mode, reason, year } => {
                enc.put(&9u8);
                enc.put(mode);
                enc.put(reason);
                enc.put(year);
            }
        }
    }
}
impl Decode for ConstitutionCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use ConstitutionCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::Establish {
                polity: dec.get()?,
                template: dec.get()?,
                year: dec.get()?,
            },
            1 => C::Propose {
                polity: dec.get()?,
                by: dec.get()?,
                change: dec.get()?,
                year: dec.get()?,
            },
            2 => C::Decide {
                amendment: dec.get()?,
                legislature_yes: dec.get()?,
                referendum_yes: dec.get()?,
                year: dec.get()?,
            },
            3 => C::Withdraw {
                amendment: dec.get()?,
                year: dec.get()?,
            },
            4 => C::DeclareEmergency {
                polity: dec.get()?,
                by: dec.get()?,
                year: dec.get()?,
                years: dec.get()?,
            },
            5 => C::EndEmergency {
                polity: dec.get()?,
                year: dec.get()?,
            },
            6 => C::Exercise {
                polity: dec.get()?,
                by: dec.get()?,
                action: dec.get()?,
                year: dec.get()?,
            },
            7 => C::Override {
                polity: dec.get()?,
                change: dec.get()?,
                reason: dec.get()?,
                year: dec.get()?,
            },
            8 => C::Abolish(dec.get()?),
            9 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
                year: dec.get()?,
            },
            _ => return Err(bad_tag("ConstitutionCommand", tag)),
        })
    }
}

impl Encode for ConstitutionEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Changed(p) => {
                enc.put(&0u8);
                enc.put(p);
            }
            Self::Amendment(id) => {
                enc.put(&1u8);
                enc.put(id);
            }
            Self::Emergency(p) => {
                enc.put(&2u8);
                enc.put(p);
            }
            Self::Exercised { polity, by, action } => {
                enc.put(&3u8);
                enc.put(polity);
                enc.put(by);
                enc.put(action);
            }
            Self::Logged(i) => {
                enc.put(&4u8);
                enc.put(i);
            }
        }
    }
}
impl Decode for ConstitutionEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Changed(dec.get()?),
            1 => Self::Amendment(dec.get()?),
            2 => Self::Emergency(dec.get()?),
            3 => Self::Exercised {
                polity: dec.get()?,
                by: dec.get()?,
                action: dec.get()?,
            },
            4 => Self::Logged(dec.get()?),
            _ => return Err(bad_tag("ConstitutionEvent", tag)),
        })
    }
}
