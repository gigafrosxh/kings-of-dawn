//! F-10 legislation and the law editor (#20).
//!
//! A law ([`Law`]) is a set of structured clauses ([`Clause`]). Each clause
//! sets one rule parameter ([`RuleExpression`]: income tax, minimum wage,
//! compulsory schooling, conscription) for addressees in a scope, with an
//! enforcement level and a sanction.
//!
//! Life cycle: draft (editable) → introduced (frozen) → legislative vote
//! ([`LegislativeVote`]) → enacted with an effective date, or rejected. A law
//! may repeal earlier laws; they end on its effective date.
//!
//! Rules:
//! - Invalid parameters are rejected (ranges, duplicates, empty laws).
//! - A law changes the policy only from its effective date
//!   ([`LegislationState::policy`]); the effective date is never before the vote.
//! - Norm conflict: a law may not set a parameter in a scope that another law
//!   in force (or enacted for later) already sets, unless it repeals that law.
//! - In realism mode rules respect their epoch (game thresholds, not a claim
//!   about any single state). In sandbox mode a law may be enacted directly;
//!   every such override and every mode change is logged with date and reason.
//! - Effects: a minimum wage sets a salary floor for public posts
//!   ([`salary_floor`]); the administration (F-12) applies it to its budget.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, TickContext,
};

/// Polity identifier (from `kod-polity`).
pub type PolityRef = u32;
/// Amount of money in whole currency units.
pub type Money = i64;

/// Law identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LawId(pub u32);

/// Maximum title length in bytes.
pub const MAX_TITLE_BYTES: usize = 80;
/// Maximum reason length in bytes.
pub const MAX_REASON_BYTES: usize = 120;
/// Maximum clauses per law.
pub const MAX_CLAUSES: usize = 8;
/// Maximum laws a law may repeal.
pub const MAX_REPEALS: usize = 8;
/// Highest income tax in percent.
pub const MAX_INCOME_TAX: u8 = 90;
/// Highest minimum wage per day.
pub const MAX_MINIMUM_WAGE: Money = 10_000;
/// Longest compulsory schooling in years.
pub const MAX_SCHOOLING: u8 = 13;
/// Longest conscription in months.
pub const MAX_CONSCRIPTION: u8 = 48;
/// Largest fine.
pub const MAX_FINE: Money = 1_000_000_000;
/// Longest prison sentence in months.
pub const MAX_PRISON: u8 = 120;
/// Paid working days per year (salary floor = minimum wage × this).
pub const WORK_DAYS: Money = 250;
/// Valid years.
pub const YEAR_RANGE: std::ops::RangeInclusive<i32> = -5000..=5000;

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
    /// Rule parameter a clause sets.
    Parameter {
        /// Income tax in percent.
        IncomeTax = 0,
        /// Minimum wage per day.
        MinimumWage = 1,
        /// Compulsory schooling in years.
        CompulsorySchooling = 2,
        /// Conscription in months.
        Conscription = 3,
    }
);

impl Parameter {
    /// First year the rule may be enacted in realism mode. Game thresholds,
    /// not a claim about any single state.
    pub fn since(self) -> i32 {
        match self {
            Self::CompulsorySchooling => 1717,
            Self::Conscription => 1793,
            Self::IncomeTax => 1799,
            Self::MinimumWage => 1894,
        }
    }
}

tagged_enum!(
    /// Who a clause addresses.
    Addressee {
        /// Everyone.
        Everyone = 0,
        /// Workers.
        Workers = 1,
        /// Employers.
        Employers = 2,
        /// Children.
        Children = 3,
        /// Young men of military age.
        YoungMen = 4,
        /// Taxpayers.
        Taxpayers = 5,
    }
);

tagged_enum!(
    /// Rule mode.
    Mode {
        /// Procedures and epoch rules apply; overrides are rejected.
        Realism = 0,
        /// Direct enactment is allowed and logged.
        Sandbox = 1,
    }
);

/// Calendar date (proleptic Gregorian), ordered by year, month and day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LawDate {
    /// Year (astronomical numbering).
    pub year: i32,
    /// Month 1..=12.
    pub month: u8,
    /// Day 1..=31 (checked against the month).
    pub day: u8,
}

impl LawDate {
    /// Date from its parts (not validated).
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    /// Whether the date exists.
    pub fn is_valid(self) -> bool {
        let leap = (self.year % 4 == 0 && self.year % 100 != 0) || self.year % 400 == 0;
        let days = match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return false,
        };
        YEAR_RANGE.contains(&self.year) && (1..=days).contains(&self.day)
    }
}

/// The rule of a clause: one parameter with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleExpression {
    /// Income tax in percent (0..=90).
    IncomeTax(u8),
    /// Minimum wage per day (0..=10 000).
    MinimumWage(Money),
    /// Compulsory schooling in years (0..=13).
    CompulsorySchooling(u8),
    /// Conscription in months (0..=48).
    Conscription(u8),
}

impl RuleExpression {
    /// Parameter set by the rule.
    pub fn parameter(self) -> Parameter {
        match self {
            Self::IncomeTax(_) => Parameter::IncomeTax,
            Self::MinimumWage(_) => Parameter::MinimumWage,
            Self::CompulsorySchooling(_) => Parameter::CompulsorySchooling,
            Self::Conscription(_) => Parameter::Conscription,
        }
    }

    /// Value as a number.
    pub fn value(self) -> i64 {
        match self {
            Self::IncomeTax(v) | Self::CompulsorySchooling(v) | Self::Conscription(v) => {
                i64::from(v)
            }
            Self::MinimumWage(v) => v,
        }
    }

    /// Rule from a parameter and value; `None` when the value is out of range.
    pub fn from_parts(p: Parameter, value: i64) -> Option<Self> {
        let r = match p {
            Parameter::IncomeTax => Self::IncomeTax(u8::try_from(value).ok()?),
            Parameter::MinimumWage => Self::MinimumWage(value),
            Parameter::CompulsorySchooling => Self::CompulsorySchooling(u8::try_from(value).ok()?),
            Parameter::Conscription => Self::Conscription(u8::try_from(value).ok()?),
        };
        r.in_range().then_some(r)
    }

    /// Whether the value lies in its allowed range.
    pub fn in_range(self) -> bool {
        match self {
            Self::IncomeTax(v) => v <= MAX_INCOME_TAX,
            Self::MinimumWage(v) => (0..=MAX_MINIMUM_WAGE).contains(&v),
            Self::CompulsorySchooling(v) => v <= MAX_SCHOOLING,
            Self::Conscription(v) => v <= MAX_CONSCRIPTION,
        }
    }
}

/// Territorial scope of a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// The whole polity.
    National,
    /// One province (F-04 unit id); overrides the national rule there.
    Province(u32),
}

/// Sanction for a breach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sanction {
    /// None.
    None,
    /// Fine.
    Fine(Money),
    /// Prison in months.
    Prison(u8),
}

/// How a clause is enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enforcement {
    /// Intensity in percent (0..=100).
    pub level: u8,
    /// Sanction.
    pub sanction: Sanction,
}

/// One structured clause of a law.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clause {
    /// Rule.
    pub rule: RuleExpression,
    /// Addressees.
    pub addressees: Addressee,
    /// Scope.
    pub scope: Scope,
    /// Enforcement and sanction.
    pub enforcement: Enforcement,
}

/// Recorded legislative vote (seats).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegislativeVote {
    /// Yes votes.
    pub yes: u16,
    /// No votes.
    pub no: u16,
    /// Abstentions.
    pub abstain: u16,
    /// Date of the vote.
    pub date: LawDate,
}

impl LegislativeVote {
    /// Simple majority of the votes cast.
    pub fn passes(&self) -> bool {
        self.yes > self.no
    }
}

/// Status of a law.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LawStatus {
    /// Editable draft.
    Draft,
    /// Introduced, waiting for the vote.
    Introduced(LawDate),
    /// Enacted; in force from the date.
    Enacted(LawDate),
    /// Rejected by the vote.
    Rejected(LawDate),
    /// Withdrawn.
    Withdrawn(LawDate),
    /// Was in force from the first date and ended on the second (repealed).
    Repealed(LawDate, LawDate),
}

/// A law.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Law {
    /// Id.
    pub id: LawId,
    /// Polity.
    pub polity: PolityRef,
    /// Title.
    pub title: String,
    /// Clauses.
    pub clauses: Vec<Clause>,
    /// Laws this law repeals when it takes effect.
    pub repeals: BTreeSet<LawId>,
    /// Desired effective date (fixed by the vote).
    pub effective: LawDate,
    /// Status.
    pub status: LawStatus,
    /// Vote, once held.
    pub vote: Option<LegislativeVote>,
    /// Enacted directly in sandbox mode.
    pub sandbox: bool,
}

impl Law {
    /// Whether the law is in force at `date`.
    pub fn in_force(&self, date: LawDate) -> bool {
        match self.status {
            LawStatus::Enacted(from) => from <= date,
            LawStatus::Repealed(from, until) => from <= date && date < until,
            _ => false,
        }
    }
    /// Whether the law is enacted (in force now or later), not repealed.
    pub fn is_enacted(&self) -> bool {
        matches!(self.status, LawStatus::Enacted(_))
    }
}

/// Policy in force: one optional value per parameter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PolicySet {
    /// Income tax in percent.
    pub income_tax: Option<u8>,
    /// Minimum wage per day.
    pub minimum_wage: Option<Money>,
    /// Compulsory schooling in years.
    pub schooling: Option<u8>,
    /// Conscription in months.
    pub conscription: Option<u8>,
}

impl PolicySet {
    fn set(&mut self, r: RuleExpression) {
        match r {
            RuleExpression::IncomeTax(v) => self.income_tax = Some(v),
            RuleExpression::MinimumWage(v) => self.minimum_wage = Some(v),
            RuleExpression::CompulsorySchooling(v) => self.schooling = Some(v),
            RuleExpression::Conscription(v) => self.conscription = Some(v),
        }
    }
}

/// Yearly salary floor for public posts under a daily minimum wage.
pub fn salary_floor(minimum_wage: Money) -> Money {
    minimum_wage.saturating_mul(WORK_DAYS)
}

/// Effective tax rate in percent: statutory rate × enforcement (F-12) / 100.
pub fn effective_tax(rate: u8, enforcement: u8) -> u8 {
    (u32::from(rate) * u32::from(enforcement.min(100)) / 100) as u8
}

/// Sandbox log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    /// A law was enacted without vote.
    Override {
        /// Law.
        law: LawId,
        /// Date.
        date: LawDate,
        /// Reason given.
        reason: String,
    },
    /// The rule mode changed.
    ModeChanged {
        /// Date.
        date: LawDate,
        /// New mode.
        mode: Mode,
        /// Reason given.
        reason: String,
    },
}

/// Authoritative state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegislationState {
    /// Rule mode.
    pub mode: Mode,
    /// Laws by id.
    pub laws: BTreeMap<LawId, Law>,
    /// Sandbox log (append only).
    pub log: Vec<LogEntry>,
    /// Next law id.
    pub next_law: u32,
}

impl Default for LegislationState {
    fn default() -> Self {
        Self {
            mode: Mode::Realism,
            laws: BTreeMap::new(),
            log: Vec::new(),
            next_law: 1,
        }
    }
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegislationCommand {
    /// Create a draft.
    Draft {
        /// Polity.
        polity: PolityRef,
        /// Title.
        title: String,
        /// Clauses.
        clauses: Vec<Clause>,
        /// Laws to repeal.
        repeals: BTreeSet<LawId>,
        /// Desired effective date.
        effective: LawDate,
    },
    /// Replace the content of a draft.
    Edit {
        /// Law (a draft).
        law: LawId,
        /// Title.
        title: String,
        /// Clauses.
        clauses: Vec<Clause>,
        /// Laws to repeal.
        repeals: BTreeSet<LawId>,
        /// Desired effective date.
        effective: LawDate,
    },
    /// Introduce a draft in the legislature; its content is frozen.
    Introduce {
        /// Law.
        law: LawId,
        /// Date.
        date: LawDate,
    },
    /// Record the vote; a passed law takes effect on its effective date.
    Vote {
        /// Law (introduced).
        law: LawId,
        /// Vote.
        vote: LegislativeVote,
    },
    /// Withdraw a draft or an introduced law.
    Withdraw {
        /// Law.
        law: LawId,
        /// Date.
        date: LawDate,
    },
    /// Sandbox only: enact a draft or introduced law without vote (logged).
    Override {
        /// Law.
        law: LawId,
        /// Reason.
        reason: String,
        /// Date of the override.
        date: LawDate,
    },
    /// Switch the rule mode (logged).
    SetMode {
        /// New mode.
        mode: Mode,
        /// Reason.
        reason: String,
        /// Date.
        date: LawDate,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegislationEvent {
    /// A law was drafted, edited, introduced, withdrawn or rejected.
    Law(LawId),
    /// A law was enacted with its effective date.
    Enacted(LawId, LawDate),
    /// A law was repealed (ends on the date).
    Repealed(LawId, LawDate),
    /// A log entry was appended (index into the log).
    Logged(u32),
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegislationQuery {
    /// Laws of a polity.
    Laws(PolityRef),
    /// Policy in force in a scope at a date.
    Policy(PolityRef, Scope, LawDate),
    /// Consistency report (must be empty).
    Check,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegislationAnswer {
    /// Laws in id order.
    Laws(Vec<Law>),
    /// Policy.
    Policy(PolicySet),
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

fn check_date(d: LawDate) -> Result<(), CommandError> {
    if d.is_valid() {
        Ok(())
    } else {
        Err(invalid("date does not exist"))
    }
}

impl LegislationState {
    /// Empty state in realism mode.
    pub fn new() -> Self {
        Self::default()
    }

    fn law(&self, id: LawId) -> Result<&Law, CommandError> {
        self.laws
            .get(&id)
            .ok_or_else(|| CommandError::UnknownTarget(format!("law {}", id.0)))
    }

    /// Validates the content of a law (parameters, clauses, repeals, epoch).
    pub fn validate_content(
        &self,
        polity: PolityRef,
        title: &str,
        clauses: &[Clause],
        repeals: &BTreeSet<LawId>,
        effective: LawDate,
    ) -> Result<(), CommandError> {
        check_text(title, MAX_TITLE_BYTES)?;
        check_date(effective)?;
        if clauses.is_empty() || clauses.len() > MAX_CLAUSES {
            return Err(invalid("a law has 1 to 8 clauses"));
        }
        let mut seen = BTreeSet::new();
        for c in clauses {
            if !c.rule.in_range() {
                return Err(invalid("parameter value out of range"));
            }
            if c.enforcement.level > 100 {
                return Err(invalid("enforcement above 100 %"));
            }
            match c.enforcement.sanction {
                Sanction::Fine(f) if !(1..=MAX_FINE).contains(&f) => {
                    return Err(invalid("fine out of range"));
                }
                Sanction::Prison(m) if !(1..=MAX_PRISON).contains(&m) => {
                    return Err(invalid("prison term out of range"));
                }
                _ => {}
            }
            if !seen.insert((c.rule.parameter(), c.scope)) {
                return Err(invalid("parameter set twice in the same scope"));
            }
            if self.mode == Mode::Realism && effective.year < c.rule.parameter().since() {
                return Err(conflict(format!(
                    "{:?} only from {}",
                    c.rule.parameter(),
                    c.rule.parameter().since()
                )));
            }
        }
        if repeals.len() > MAX_REPEALS {
            return Err(invalid("too many repeals"));
        }
        for r in repeals {
            let l = self.law(*r)?;
            if l.polity != polity || !l.is_enacted() {
                return Err(conflict(format!(
                    "law {} is not an enacted law of this polity",
                    r.0
                )));
            }
        }
        Ok(())
    }

    /// Enacted laws of the polity that set the parameter in the scope and are
    /// not repealed by `except` (norm conflicts).
    pub fn conflicts(&self, law: &Law) -> Vec<LawId> {
        let keys: BTreeSet<(Parameter, Scope)> = law
            .clauses
            .iter()
            .map(|c| (c.rule.parameter(), c.scope))
            .collect();
        self.laws
            .values()
            .filter(|l| {
                l.id != law.id
                    && l.polity == law.polity
                    && l.is_enacted()
                    && !law.repeals.contains(&l.id)
                    && l.clauses
                        .iter()
                        .any(|c| keys.contains(&(c.rule.parameter(), c.scope)))
            })
            .map(|l| l.id)
            .collect()
    }

    fn check_conflicts(&self, law: &Law) -> Result<(), CommandError> {
        match self.conflicts(law).first() {
            None => Ok(()),
            Some(other) => Err(conflict(format!(
                "norm conflict with law {} (repeal it or change the clause)",
                other.0
            ))),
        }
    }

    /// Policy in force in a scope at a date (a province rule overrides the national one).
    pub fn policy(&self, polity: PolityRef, scope: Scope, date: LawDate) -> PolicySet {
        let mut p = PolicySet::default();
        let active: Vec<&Law> = self
            .laws
            .values()
            .filter(|l| l.polity == polity && l.in_force(date))
            .collect();
        for pass in [Scope::National, scope] {
            for l in &active {
                for c in l.clauses.iter().filter(|c| c.scope == pass) {
                    p.set(c.rule);
                }
            }
            if scope == Scope::National {
                break;
            }
        }
        p
    }

    /// Validates a command without changing the state.
    pub fn validate(&self, cmd: &LegislationCommand) -> Result<(), CommandError> {
        use LegislationCommand as C;
        match cmd {
            C::Draft {
                polity,
                title,
                clauses,
                repeals,
                effective,
            } => self.validate_content(*polity, title, clauses, repeals, *effective)?,
            C::Edit {
                law,
                title,
                clauses,
                repeals,
                effective,
            } => {
                let l = self.law(*law)?;
                if l.status != LawStatus::Draft {
                    return Err(conflict("only drafts can be edited".into()));
                }
                self.validate_content(l.polity, title, clauses, repeals, *effective)?;
            }
            C::Introduce { law, date } => {
                check_date(*date)?;
                let l = self.law(*law)?;
                if l.status != LawStatus::Draft {
                    return Err(conflict("only drafts can be introduced".into()));
                }
                self.validate_content(l.polity, &l.title, &l.clauses, &l.repeals, l.effective)?;
                self.check_conflicts(l)?;
            }
            C::Vote { law, vote } => {
                check_date(vote.date)?;
                let l = self.law(*law)?;
                let LawStatus::Introduced(since) = l.status else {
                    return Err(conflict("only introduced laws are voted on".into()));
                };
                if vote.date < since {
                    return Err(invalid("vote before introduction"));
                }
                if u32::from(vote.yes) + u32::from(vote.no) + u32::from(vote.abstain) == 0 {
                    return Err(invalid("a vote needs at least one seat"));
                }
                if vote.passes() {
                    if l.effective < vote.date {
                        return Err(conflict(
                            "the effective date lies before the vote (no retroactive laws)".into(),
                        ));
                    }
                    self.validate_content(l.polity, &l.title, &l.clauses, &l.repeals, l.effective)?;
                    self.check_conflicts(l)?;
                }
            }
            C::Withdraw { law, date } => {
                check_date(*date)?;
                let l = self.law(*law)?;
                if !matches!(l.status, LawStatus::Draft | LawStatus::Introduced(_)) {
                    return Err(conflict(
                        "only drafts and introduced laws can be withdrawn".into(),
                    ));
                }
            }
            C::Override { law, reason, date } => {
                if self.mode != Mode::Sandbox {
                    return Err(CommandError::Unauthorized);
                }
                check_date(*date)?;
                check_text(reason, MAX_REASON_BYTES)?;
                let l = self.law(*law)?;
                if !matches!(l.status, LawStatus::Draft | LawStatus::Introduced(_)) {
                    return Err(conflict(
                        "only drafts and introduced laws can be enacted".into(),
                    ));
                }
                self.validate_content(l.polity, &l.title, &l.clauses, &l.repeals, l.effective)?;
                self.check_conflicts(l)?;
            }
            C::SetMode { mode, reason, date } => {
                check_date(*date)?;
                check_text(reason, MAX_REASON_BYTES)?;
                if *mode == self.mode {
                    return Err(conflict("mode unchanged".into()));
                }
            }
        }
        Ok(())
    }

    fn log(&mut self, e: LogEntry) -> LegislationEvent {
        self.log.push(e);
        LegislationEvent::Logged(self.log.len() as u32 - 1)
    }

    fn enact(&mut self, id: LawId, ev: &mut Vec<LegislationEvent>) {
        let l = &self.laws[&id];
        let effective = l.effective;
        let repeals: Vec<LawId> = l.repeals.iter().copied().collect();
        self.laws.get_mut(&id).expect("validated").status = LawStatus::Enacted(effective);
        ev.push(LegislationEvent::Enacted(id, effective));
        for r in repeals {
            let old = self.laws.get_mut(&r).expect("validated");
            let LawStatus::Enacted(from) = old.status else {
                unreachable!("validated")
            };
            // A repealed law that never took effect ends when it would have begun.
            old.status = LawStatus::Repealed(from, effective.max(from));
            ev.push(LegislationEvent::Repealed(r, effective.max(from)));
        }
    }

    /// Applies a validated command.
    pub fn apply(&mut self, cmd: &LegislationCommand) -> Vec<LegislationEvent> {
        use LegislationCommand as C;
        let mut ev = Vec::new();
        match cmd {
            C::Draft {
                polity,
                title,
                clauses,
                repeals,
                effective,
            } => {
                let id = LawId(self.next_law);
                self.next_law += 1;
                self.laws.insert(
                    id,
                    Law {
                        id,
                        polity: *polity,
                        title: title.clone(),
                        clauses: clauses.clone(),
                        repeals: repeals.clone(),
                        effective: *effective,
                        status: LawStatus::Draft,
                        vote: None,
                        sandbox: false,
                    },
                );
                ev.push(LegislationEvent::Law(id));
            }
            C::Edit {
                law,
                title,
                clauses,
                repeals,
                effective,
            } => {
                let l = self.laws.get_mut(law).expect("validated");
                l.title = title.clone();
                l.clauses = clauses.clone();
                l.repeals = repeals.clone();
                l.effective = *effective;
                ev.push(LegislationEvent::Law(*law));
            }
            C::Introduce { law, date } => {
                self.laws.get_mut(law).expect("validated").status = LawStatus::Introduced(*date);
                ev.push(LegislationEvent::Law(*law));
            }
            C::Vote { law, vote } => {
                self.laws.get_mut(law).expect("validated").vote = Some(*vote);
                if vote.passes() {
                    self.enact(*law, &mut ev);
                } else {
                    self.laws.get_mut(law).expect("validated").status =
                        LawStatus::Rejected(vote.date);
                    ev.push(LegislationEvent::Law(*law));
                }
            }
            C::Withdraw { law, date } => {
                self.laws.get_mut(law).expect("validated").status = LawStatus::Withdrawn(*date);
                ev.push(LegislationEvent::Law(*law));
            }
            C::Override { law, reason, date } => {
                self.laws.get_mut(law).expect("validated").sandbox = true;
                self.enact(*law, &mut ev);
                ev.push(self.log(LogEntry::Override {
                    law: *law,
                    date: *date,
                    reason: reason.clone(),
                }));
            }
            C::SetMode { mode, reason, date } => {
                self.mode = *mode;
                ev.push(self.log(LogEntry::ModeChanged {
                    date: *date,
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
        c: &LegislationCommand,
    ) -> Result<Vec<LegislationEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Invariant check; empty for every reachable state.
    pub fn check(&self) -> Vec<String> {
        let mut e = Vec::new();
        for (id, l) in &self.laws {
            if *id != l.id || id.0 == 0 || id.0 >= self.next_law {
                e.push(format!("law {} id mismatch", id.0));
            }
            if l.clauses.is_empty() || l.clauses.len() > MAX_CLAUSES {
                e.push(format!("law {}: clause count", id.0));
            }
            if l.clauses.iter().any(|c| !c.rule.in_range()) {
                e.push(format!("law {}: parameter out of range", id.0));
            }
            match (l.status, l.vote) {
                (LawStatus::Enacted(from), Some(v)) | (LawStatus::Repealed(from, _), Some(v)) => {
                    if !v.passes() || from < v.date {
                        e.push(format!(
                            "law {} enacted without a passing earlier vote",
                            id.0
                        ));
                    }
                }
                (LawStatus::Enacted(_), None) | (LawStatus::Repealed(_, _), None) if !l.sandbox => {
                    e.push(format!("law {} enacted without vote", id.0));
                }
                (LawStatus::Rejected(_), Some(v)) if v.passes() => {
                    e.push(format!("law {} rejected despite a majority", id.0));
                }
                _ => {}
            }
            if let LawStatus::Repealed(from, until) = l.status
                && until < from
            {
                e.push(format!("law {} ends before it begins", id.0));
            }
        }
        // No two enacted laws set the same parameter in the same scope.
        let mut keys = BTreeMap::new();
        for l in self.laws.values().filter(|l| l.is_enacted()) {
            for c in &l.clauses {
                if let Some(other) = keys.insert((l.polity, c.rule.parameter(), c.scope), l.id)
                    && other != l.id
                {
                    e.push(format!(
                        "norm conflict between laws {} and {}",
                        other.0, l.id.0
                    ));
                }
            }
        }
        e
    }

    /// Answers a query.
    pub fn answer(&self, q: &LegislationQuery) -> LegislationAnswer {
        match q {
            LegislationQuery::Laws(p) => LegislationAnswer::Laws(
                self.laws
                    .values()
                    .filter(|l| l.polity == *p)
                    .cloned()
                    .collect(),
            ),
            LegislationQuery::Policy(p, s, d) => LegislationAnswer::Policy(self.policy(*p, *s, *d)),
            LegislationQuery::Check => LegislationAnswer::Check(self.check()),
        }
    }
}

/// Clause with the default enforcement (50 %, no sanction), national, for everyone.
pub fn clause(rule: RuleExpression) -> Clause {
    Clause {
        rule,
        addressees: Addressee::Everyone,
        scope: Scope::National,
        enforcement: Enforcement {
            level: 50,
            sanction: Sanction::None,
        },
    }
}

/// Seed fixture: a tax law and a labour law in force from 1 July 1936, a
/// rejected law, a later tax reform that repeals the first tax law, and a
/// logged sandbox enactment in a second polity.
pub fn seed_fixture() -> LegislationState {
    use LegislationCommand as C;
    let mut s = LegislationState::new();
    let run = |s: &mut LegislationState, c: C| s.execute(&c).expect("fixture command");
    let jan = LawDate::new(1936, 1, 1);
    let july = LawDate::new(1936, 7, 1);
    let draft = |s: &mut LegislationState,
                 title: &str,
                 clauses: Vec<Clause>,
                 repeals: &[u32],
                 eff: LawDate| {
        let ev = s
            .execute(&C::Draft {
                polity: 1,
                title: title.into(),
                clauses,
                repeals: repeals.iter().map(|r| LawId(*r)).collect(),
                effective: eff,
            })
            .expect("fixture draft");
        let LegislationEvent::Law(id) = ev[0] else {
            unreachable!()
        };
        id
    };
    let pass = |s: &mut LegislationState, law: LawId, yes: u16, no: u16, date: LawDate| {
        s.execute(&C::Introduce { law, date }).expect("introduce");
        s.execute(&C::Vote {
            law,
            vote: LegislativeVote {
                yes,
                no,
                abstain: 5,
                date,
            },
        })
        .expect("vote");
    };
    let tax = draft(
        &mut s,
        "Einkommensteuergesetz",
        vec![Clause {
            rule: RuleExpression::IncomeTax(25),
            addressees: Addressee::Taxpayers,
            scope: Scope::National,
            enforcement: Enforcement {
                level: 80,
                sanction: Sanction::Fine(500),
            },
        }],
        &[],
        july,
    );
    pass(&mut s, tax, 120, 90, jan);
    let labour = draft(
        &mut s,
        "Arbeits- und Schulgesetz",
        vec![
            Clause {
                rule: RuleExpression::MinimumWage(8),
                addressees: Addressee::Employers,
                scope: Scope::National,
                enforcement: Enforcement {
                    level: 60,
                    sanction: Sanction::Fine(200),
                },
            },
            Clause {
                rule: RuleExpression::CompulsorySchooling(8),
                addressees: Addressee::Children,
                scope: Scope::National,
                enforcement: Enforcement {
                    level: 70,
                    sanction: Sanction::None,
                },
            },
            Clause {
                rule: RuleExpression::Conscription(6),
                addressees: Addressee::YoungMen,
                scope: Scope::National,
                enforcement: Enforcement {
                    level: 90,
                    sanction: Sanction::Prison(6),
                },
            },
        ],
        &[],
        july,
    );
    pass(&mut s, labour, 130, 80, jan);
    let failed = draft(
        &mut s,
        "Landessteuer Tirol",
        vec![Clause {
            scope: Scope::Province(7),
            ..clause(RuleExpression::IncomeTax(30))
        }],
        &[],
        july,
    );
    pass(&mut s, failed, 60, 140, jan);
    let reform = draft(
        &mut s,
        "Steuerreform 1938",
        vec![clause(RuleExpression::IncomeTax(20))],
        &[tax.0],
        LawDate::new(1938, 1, 1),
    );
    pass(&mut s, reform, 110, 100, LawDate::new(1937, 11, 15));
    run(
        &mut s,
        C::SetMode {
            mode: Mode::Sandbox,
            reason: "Szenario-Test".into(),
            date: jan,
        },
    );
    let ev = run(
        &mut s,
        C::Draft {
            polity: 2,
            title: "Wehrgesetz".into(),
            clauses: vec![clause(RuleExpression::Conscription(24))],
            repeals: BTreeSet::new(),
            effective: jan,
        },
    );
    let LegislationEvent::Law(w) = ev[0] else {
        unreachable!()
    };
    run(
        &mut s,
        C::Override {
            law: w,
            reason: "Eigenes Szenario".into(),
            date: jan,
        },
    );
    s
}

/// F-10 as a simulation domain.
#[derive(Debug, Clone, Copy)]
pub struct LegislationDomain;

impl Domain for LegislationDomain {
    const SCHEMA_ID: &'static str = "kod.legislation";
    const SCHEMA_VERSION: u32 = 1;
    type State = LegislationState;
    type Command = LegislationCommand;
    type Event = LegislationEvent;
    type Query = LegislationQuery;
    type Answer = LegislationAnswer;

    fn validate(
        state: &LegislationState,
        _actor: ActorId,
        c: &LegislationCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut LegislationState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &LegislationCommand,
        events: &mut Vec<LegislationEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &LegislationState, q: &LegislationQuery) -> LegislationAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

fn bad_tag(ty: &'static str, tag: u8) -> DecodeError {
    DecodeError::InvalidTag {
        ty,
        tag: u32::from(tag),
    }
}

impl Encode for LawId {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.0);
    }
}
impl Decode for LawId {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self(dec.get()?))
    }
}

struct_codec!(LawDate { year, month, day });
struct_codec!(Enforcement { level, sanction });
struct_codec!(Clause {
    rule,
    addressees,
    scope,
    enforcement
});
struct_codec!(LegislativeVote {
    yes,
    no,
    abstain,
    date
});
struct_codec!(Law {
    id,
    polity,
    title,
    clauses,
    repeals,
    effective,
    status,
    vote,
    sandbox
});
struct_codec!(LegislationState {
    mode,
    laws,
    log,
    next_law
});

impl Encode for RuleExpression {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&(self.parameter() as u8));
        enc.put(&self.value());
    }
}
impl Decode for RuleExpression {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        let value: i64 = dec.get()?;
        let p = Parameter::from_tag(tag).ok_or_else(|| bad_tag("RuleExpression", tag))?;
        RuleExpression::from_parts(p, value).ok_or_else(|| bad_tag("RuleExpression", tag))
    }
}

impl Encode for Scope {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::National => enc.put(&0u8),
            Self::Province(p) => {
                enc.put(&1u8);
                enc.put(p);
            }
        }
    }
}
impl Decode for Scope {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::National,
            1 => Self::Province(dec.get()?),
            _ => return Err(bad_tag("Scope", tag)),
        })
    }
}

impl Encode for Sanction {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::None => enc.put(&0u8),
            Self::Fine(f) => {
                enc.put(&1u8);
                enc.put(f);
            }
            Self::Prison(m) => {
                enc.put(&2u8);
                enc.put(m);
            }
        }
    }
}
impl Decode for Sanction {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::None,
            1 => Self::Fine(dec.get()?),
            2 => Self::Prison(dec.get()?),
            _ => return Err(bad_tag("Sanction", tag)),
        })
    }
}

impl Encode for LawStatus {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Draft => enc.put(&0u8),
            Self::Introduced(d) => {
                enc.put(&1u8);
                enc.put(d);
            }
            Self::Enacted(d) => {
                enc.put(&2u8);
                enc.put(d);
            }
            Self::Rejected(d) => {
                enc.put(&3u8);
                enc.put(d);
            }
            Self::Withdrawn(d) => {
                enc.put(&4u8);
                enc.put(d);
            }
            Self::Repealed(a, b) => {
                enc.put(&5u8);
                enc.put(a);
                enc.put(b);
            }
        }
    }
}
impl Decode for LawStatus {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Draft,
            1 => Self::Introduced(dec.get()?),
            2 => Self::Enacted(dec.get()?),
            3 => Self::Rejected(dec.get()?),
            4 => Self::Withdrawn(dec.get()?),
            5 => Self::Repealed(dec.get()?, dec.get()?),
            _ => return Err(bad_tag("LawStatus", tag)),
        })
    }
}

impl Encode for LogEntry {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Override { law, date, reason } => {
                enc.put(&0u8);
                enc.put(law);
                enc.put(date);
                enc.put(reason);
            }
            Self::ModeChanged { date, mode, reason } => {
                enc.put(&1u8);
                enc.put(date);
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
                law: dec.get()?,
                date: dec.get()?,
                reason: dec.get()?,
            },
            1 => Self::ModeChanged {
                date: dec.get()?,
                mode: dec.get()?,
                reason: dec.get()?,
            },
            _ => return Err(bad_tag("LogEntry", tag)),
        })
    }
}

impl Encode for LegislationCommand {
    fn encode(&self, enc: &mut Encoder) {
        use LegislationCommand as C;
        match self {
            C::Draft {
                polity,
                title,
                clauses,
                repeals,
                effective,
            } => {
                enc.put(&0u8);
                enc.put(polity);
                enc.put(title);
                enc.put(clauses);
                enc.put(repeals);
                enc.put(effective);
            }
            C::Edit {
                law,
                title,
                clauses,
                repeals,
                effective,
            } => {
                enc.put(&1u8);
                enc.put(law);
                enc.put(title);
                enc.put(clauses);
                enc.put(repeals);
                enc.put(effective);
            }
            C::Introduce { law, date } => {
                enc.put(&2u8);
                enc.put(law);
                enc.put(date);
            }
            C::Vote { law, vote } => {
                enc.put(&3u8);
                enc.put(law);
                enc.put(vote);
            }
            C::Withdraw { law, date } => {
                enc.put(&4u8);
                enc.put(law);
                enc.put(date);
            }
            C::Override { law, reason, date } => {
                enc.put(&5u8);
                enc.put(law);
                enc.put(reason);
                enc.put(date);
            }
            C::SetMode { mode, reason, date } => {
                enc.put(&6u8);
                enc.put(mode);
                enc.put(reason);
                enc.put(date);
            }
        }
    }
}
impl Decode for LegislationCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        use LegislationCommand as C;
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => C::Draft {
                polity: dec.get()?,
                title: dec.get()?,
                clauses: dec.get()?,
                repeals: dec.get()?,
                effective: dec.get()?,
            },
            1 => C::Edit {
                law: dec.get()?,
                title: dec.get()?,
                clauses: dec.get()?,
                repeals: dec.get()?,
                effective: dec.get()?,
            },
            2 => C::Introduce {
                law: dec.get()?,
                date: dec.get()?,
            },
            3 => C::Vote {
                law: dec.get()?,
                vote: dec.get()?,
            },
            4 => C::Withdraw {
                law: dec.get()?,
                date: dec.get()?,
            },
            5 => C::Override {
                law: dec.get()?,
                reason: dec.get()?,
                date: dec.get()?,
            },
            6 => C::SetMode {
                mode: dec.get()?,
                reason: dec.get()?,
                date: dec.get()?,
            },
            _ => return Err(bad_tag("LegislationCommand", tag)),
        })
    }
}

impl Encode for LegislationEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Law(id) => {
                enc.put(&0u8);
                enc.put(id);
            }
            Self::Enacted(id, d) => {
                enc.put(&1u8);
                enc.put(id);
                enc.put(d);
            }
            Self::Repealed(id, d) => {
                enc.put(&2u8);
                enc.put(id);
                enc.put(d);
            }
            Self::Logged(i) => {
                enc.put(&3u8);
                enc.put(i);
            }
        }
    }
}
impl Decode for LegislationEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Law(dec.get()?),
            1 => Self::Enacted(dec.get()?, dec.get()?),
            2 => Self::Repealed(dec.get()?, dec.get()?),
            3 => Self::Logged(dec.get()?),
            _ => return Err(bad_tag("LegislationEvent", tag)),
        })
    }
}
