//! F-11 parties, ideologies and elections (#21).
//!
//! - **Ideology**: a named political value profile ([`Profile`]) on four
//!   axes ([`Axis`]), each from −100 to +100.
//! - **Party**: founded on an ideology; its programme ([`Party::program`])
//!   may differ from the ideology by at most [`PROGRAM_SPREAD`] per axis.
//!   A campaign intensity (0–100 %) raises the party's appeal until the next
//!   election.
//! - **District** (Wahlkreis): a constituency with a fixed number of seats.
//! - **VoterGroup**: adults of one district, class and sex with a value
//!   profile, counts per age band ([`AGE_BANDS`]) and a turnout rate.
//! - **ElectoralLaw**: seat allocation method ([`ElectoralSystem`]),
//!   national threshold for the proportional methods and the suffrage
//!   ([`Suffrage`]: minimum age, women's vote, property census). Only
//!   adults the law enfranchises vote.
//! - **Election**: every eligible voter either votes for exactly one party
//!   or abstains, so per district `eligible = Σ votes + abstained`; seats
//!   are allocated per district by the chosen method (D'Hondt or
//!   Sainte-Laguë highest averages, or plurality block vote). An election
//!   with a seed adds a reproducible swing of ±[`ELECTION_SWING`] % per
//!   voter group and party.
//! - **Poll** (Umfrage): the same model with a seed, as national vote
//!   shares in per mille; nothing changes. **Projection**: seats of an
//!   election held now without swing.
//! - **Coalition**: formed only if every partner consents. A partner
//!   refuses if its programme is further than [`COALITION_DISTANCE`] from
//!   the leading party's, if it holds no seat, or if the coalition has no
//!   majority (more than half of all seats). Parties with seats outside
//!   the coalition are the opposition. An election ends the government.
//! - **Realism** enforces the epoch: D'Hondt from 1878, Sainte-Laguë from
//!   1910 (years of publication), women's suffrage from 1893 (first
//!   national women's suffrage, New Zealand). **Sandbox** allows all.
//!
//! Stable tags (C ABI and saves): axes 0..=3, systems 0..=2, classes 0..=3,
//! sex 0..=1, modes 0..=1, refusals 0..=3.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use kod_core::{
    ActorId, CommandError, Decode, DecodeError, Decoder, DetRng, Domain, Encode, Encoder,
    TickContext,
};

/// Ideology identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdeologyId(pub u32);
/// Party identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartyId(pub u32);
/// District identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DistrictId(pub u32);
/// Voter group identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub u32);
/// Election identifier, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElectionId(pub u32);

/// Astronomical year (1 BC = 0).
pub type Year = i32;

/// Maximum length of names in bytes.
pub const MAX_TEXT_BYTES: usize = 120;
/// Earliest and latest accepted year.
pub const YEAR_RANGE: std::ops::RangeInclusive<Year> = -5000..=5000;
/// Number of value axes.
pub const AXES: usize = 4;
/// Minimum ages of the four age bands (18–20, 21–24, 25–29, 30+).
pub const AGE_BANDS: [u8; 4] = [18, 21, 25, 30];
/// Largest allowed difference per axis between a programme and its ideology.
pub const PROGRAM_SPREAD: i32 = 40;
/// Largest programme distance (sum over the axes) a coalition partner accepts.
pub const COALITION_DISTANCE: i32 = 200;
/// Highest national threshold in percent.
pub const MAX_THRESHOLD: u8 = 20;
/// Longest legislative term in years.
pub const MAX_TERM: u8 = 10;
/// Seats of one district at most.
pub const MAX_DISTRICT_SEATS: u16 = 500;
/// Seats of the whole parliament at most.
pub const MAX_SEATS: u32 = 1000;
/// Maximum number of ideologies, parties and districts each.
pub const MAX_ENTITIES: usize = 1000;
/// Maximum number of voter groups.
pub const MAX_GROUPS: usize = 10_000;
/// Largest count of one age band of a voter group.
pub const MAX_BAND: u64 = 10_000_000_000;
/// Random swing of an election (and a poll) per voter group and party, in percent.
pub const ELECTION_SWING: u64 = 5;
/// First year of the D'Hondt method in realism (publication 1878).
pub const DHONDT_SINCE: Year = 1878;
/// First year of the Sainte-Laguë method in realism (publication 1910).
pub const SAINTE_LAGUE_SINCE: Year = 1910;
/// First year of women's suffrage in realism (New Zealand 1893).
pub const WOMEN_SUFFRAGE_SINCE: Year = 1893;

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
            /// Stable tag.
            pub fn tag(self) -> u8 { self as u8 }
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

macro_rules! id_codec {
    ($($t:ident),+) => {$(
        impl Encode for $t {
            fn encode(&self, enc: &mut Encoder) { enc.put(&self.0); }
        }
        impl Decode for $t {
            fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Self(dec.get()?)) }
        }
    )+};
}
id_codec!(IdeologyId, PartyId, DistrictId, GroupId, ElectionId);

tagged_enum!(
    /// Political value axis.
    Axis {
        /// Economy: −100 planned economy … +100 free market.
        Economy = 0,
        /// Society: −100 progressive … +100 traditional.
        Society = 1,
        /// Authority: −100 liberal … +100 authoritarian.
        Authority = 2,
        /// Nation: −100 internationalist … +100 nationalist.
        Nation = 3,
    }
);
tagged_enum!(
    /// Seat allocation method.
    ElectoralSystem {
        /// Proportional, highest averages with divisors 1, 2, 3, ….
        DHondt = 0,
        /// Proportional, highest averages with divisors 1, 3, 5, ….
        SainteLague = 1,
        /// Plurality block vote: the strongest party of a district wins all its seats.
        Plurality = 2,
    }
);
tagged_enum!(
    /// Social class of a voter group (the property census excludes farmers and workers).
    Class {
        /// Farmers and rural labourers.
        Farmers = 0,
        /// Industrial workers.
        Workers = 1,
        /// Middle class.
        Middle = 2,
        /// Upper class.
        Upper = 3,
    }
);
tagged_enum!(
    /// Sex of a voter group.
    Sex {
        /// Men.
        Male = 0,
        /// Women.
        Female = 1,
    }
);
tagged_enum!(
    /// Rule set.
    Mode {
        /// Epoch rules apply.
        Realism = 0,
        /// Everything is allowed.
        Sandbox = 1,
    }
);
tagged_enum!(
    /// Answer of a party to a coalition proposal.
    Refusal {
        /// Accepted.
        None = 0,
        /// Programme too far from the leading party.
        Distance = 1,
        /// The coalition would not hold a majority.
        NoMajority = 2,
        /// The party holds no seat.
        NotInParliament = 3,
    }
);

impl Class {
    /// Owns property (passes the census).
    pub fn propertied(self) -> bool {
        matches!(self, Self::Middle | Self::Upper)
    }
}

/// Value profile, one value per [`Axis`] from −100 to +100.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Profile(pub [i8; AXES]);

impl Profile {
    /// Sum of the absolute differences over all axes (0..=800).
    pub fn distance(&self, other: &Profile) -> i32 {
        self.0
            .iter()
            .zip(other.0.iter())
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .sum()
    }
    fn valid(&self) -> bool {
        self.0.iter().all(|v| (-100..=100).contains(v))
    }
    fn within(&self, base: &Profile, spread: i32) -> bool {
        self.0
            .iter()
            .zip(base.0.iter())
            .all(|(a, b)| (i32::from(*a) - i32::from(*b)).abs() <= spread)
    }
}

impl Encode for Profile {
    fn encode(&self, enc: &mut Encoder) {
        for v in self.0 {
            enc.put(&v);
        }
    }
}
impl Decode for Profile {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let mut p = [0i8; AXES];
        for v in &mut p {
            *v = dec.get()?;
        }
        Ok(Self(p))
    }
}

/// Adults of a voter group per age band ([`AGE_BANDS`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Ages(pub [u64; 4]);

impl Ages {
    /// All adults.
    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
    /// Adults at least `min_age` years old (by band).
    pub fn from_age(&self, min_age: u8) -> u64 {
        AGE_BANDS
            .iter()
            .zip(self.0.iter())
            .filter(|(b, _)| **b >= min_age)
            .map(|(_, n)| *n)
            .sum()
    }
}

impl Encode for Ages {
    fn encode(&self, enc: &mut Encoder) {
        for v in self.0 {
            enc.put(&v);
        }
    }
}
impl Decode for Ages {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let mut a = [0u64; 4];
        for v in &mut a {
            *v = dec.get()?;
        }
        Ok(Self(a))
    }
}

/// Political ideology.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ideology {
    /// Identifier.
    pub id: IdeologyId,
    /// Name.
    pub name: String,
    /// Value profile.
    pub profile: Profile,
}

/// Political party.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    /// Identifier.
    pub id: PartyId,
    /// Name.
    pub name: String,
    /// Ideology.
    pub ideology: IdeologyId,
    /// Founding year.
    pub founded: Year,
    /// Election programme (within [`PROGRAM_SPREAD`] of the ideology).
    pub program: Profile,
    /// Campaign intensity in percent until the next election.
    pub campaign: u8,
}

/// Electoral district (Wahlkreis).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct District {
    /// Identifier.
    pub id: DistrictId,
    /// Name.
    pub name: String,
    /// Seats.
    pub seats: u16,
}

/// Voter group to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDraft {
    /// District.
    pub district: DistrictId,
    /// Class.
    pub class: Class,
    /// Sex.
    pub sex: Sex,
    /// Values.
    pub values: Profile,
    /// Adults per age band.
    pub ages: Ages,
    /// Turnout of the eligible in percent (1..=100).
    pub turnout: u8,
}

/// Voter group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoterGroup {
    /// Identifier.
    pub id: GroupId,
    /// Data.
    pub data: GroupDraft,
}

/// Who may vote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suffrage {
    /// Minimum age; one of [`AGE_BANDS`].
    pub min_age: u8,
    /// Women vote.
    pub women: bool,
    /// Only propertied classes vote.
    pub census: bool,
}

/// Electoral law.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElectoralLaw {
    /// Seat allocation.
    pub system: ElectoralSystem,
    /// National threshold in percent (proportional systems only; 0 for plurality).
    pub threshold: u8,
    /// Suffrage.
    pub suffrage: Suffrage,
}

impl Default for ElectoralLaw {
    fn default() -> Self {
        Self {
            system: ElectoralSystem::Plurality,
            threshold: 0,
            suffrage: Suffrage {
                min_age: 21,
                women: false,
                census: false,
            },
        }
    }
}

impl Suffrage {
    /// Eligible adults of a voter group under this suffrage.
    pub fn eligible(&self, g: &GroupDraft) -> u64 {
        if (g.sex == Sex::Female && !self.women) || (self.census && !g.class.propertied()) {
            return 0;
        }
        g.ages.from_age(self.min_age)
    }
}

/// Result of one district.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistrictResult {
    /// District.
    pub district: DistrictId,
    /// Seats of the district.
    pub seats_total: u16,
    /// Eligible voters.
    pub eligible: u64,
    /// Eligible voters who did not vote.
    pub abstained: u64,
    /// Votes per party (parties with votes only, by id).
    pub votes: Vec<(PartyId, u64)>,
    /// Seats per party (parties with seats only, by id).
    pub seats: Vec<(PartyId, u16)>,
}

/// Held election.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Election {
    /// Identifier.
    pub id: ElectionId,
    /// Year.
    pub year: Year,
    /// Law it was held under.
    pub law: ElectoralLaw,
    /// All adults (eligible or not).
    pub adults: u64,
    /// Per district.
    pub results: Vec<DistrictResult>,
    /// Seats per party nationally (parties with seats only, by id).
    pub seats: Vec<(PartyId, u16)>,
}

impl Election {
    /// Seats of the parliament (filled or vacant).
    pub fn total_seats(&self) -> u32 {
        self.results.iter().map(|r| u32::from(r.seats_total)).sum()
    }
    /// Seats needed for a majority: more than half of all seats.
    pub fn majority(&self) -> u32 {
        self.total_seats() / 2 + 1
    }
    /// Filled seats.
    pub fn filled(&self) -> u32 {
        self.seats.iter().map(|(_, s)| u32::from(*s)).sum()
    }
    /// Eligible voters.
    pub fn eligible(&self) -> u64 {
        self.results.iter().map(|r| r.eligible).sum()
    }
    /// Abstentions.
    pub fn abstained(&self) -> u64 {
        self.results.iter().map(|r| r.abstained).sum()
    }
    /// Votes cast.
    pub fn votes(&self) -> u64 {
        self.eligible() - self.abstained()
    }
    /// National votes of a party.
    pub fn party_votes(&self, p: PartyId) -> u64 {
        self.results
            .iter()
            .flat_map(|r| r.votes.iter())
            .filter(|(q, _)| *q == p)
            .map(|(_, v)| *v)
            .sum()
    }
    /// Seats of a party.
    pub fn party_seats(&self, p: PartyId) -> u16 {
        self.seats
            .iter()
            .find(|(q, _)| *q == p)
            .map_or(0, |(_, s)| *s)
    }
    /// National votes per party (by id).
    pub fn national_votes(&self) -> Vec<(PartyId, u64)> {
        let mut m: BTreeMap<PartyId, u64> = BTreeMap::new();
        for (p, v) in self.results.iter().flat_map(|r| r.votes.iter()) {
            *m.entry(*p).or_default() += *v;
        }
        m.into_iter().collect()
    }
}

/// Governing coalition (one party alone is a coalition of one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coalition {
    /// Parties; the first leads.
    pub parties: Vec<PartyId>,
    /// Year formed.
    pub formed: Year,
}

/// Answer of a party to a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoalitionAnswer {
    /// Party.
    pub party: PartyId,
    /// Consent.
    pub accept: bool,
    /// Reason of a refusal.
    pub reason: Refusal,
}

/// Last coalition proposal and the answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Year.
    pub year: Year,
    /// Parties; the first leads.
    pub parties: Vec<PartyId>,
    /// One answer per party, in proposal order.
    pub answers: Vec<CoalitionAnswer>,
    /// Whether the coalition was formed (every partner consented).
    pub formed: bool,
}

/// Domain state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectionsState {
    /// Current year.
    pub year: Year,
    /// Rule set.
    pub mode: Mode,
    /// Ideologies.
    pub ideologies: BTreeMap<IdeologyId, Ideology>,
    /// Parties.
    pub parties: BTreeMap<PartyId, Party>,
    /// Districts.
    pub districts: BTreeMap<DistrictId, District>,
    /// Voter groups.
    pub groups: BTreeMap<GroupId, VoterGroup>,
    /// Electoral law in force.
    pub law: ElectoralLaw,
    /// Legislative term in years.
    pub term: u8,
    /// Year of the next regular or scheduled election.
    pub election_date: Year,
    /// Held elections, oldest first; the last one constitutes the parliament.
    pub elections: Vec<Election>,
    /// Government.
    pub coalition: Option<Coalition>,
    /// Last proposal.
    pub proposal: Option<Proposal>,
    /// Next ideology id.
    pub next_ideology: u32,
    /// Next party id.
    pub next_party: u32,
    /// Next district id.
    pub next_district: u32,
    /// Next voter group id.
    pub next_group: u32,
    /// Next election id.
    pub next_election: u32,
}

/// Commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElectionsCommand {
    /// Switch realism/sandbox.
    SetMode(Mode),
    /// Define an ideology.
    CreateIdeology {
        /// Name.
        name: String,
        /// Profile.
        profile: Profile,
    },
    /// Found a party.
    FoundParty {
        /// Name.
        name: String,
        /// Ideology.
        ideology: IdeologyId,
        /// Programme.
        program: Profile,
    },
    /// Change a programme.
    SetProgram {
        /// Party.
        party: PartyId,
        /// Programme.
        program: Profile,
    },
    /// Set a campaign intensity.
    Campaign {
        /// Party.
        party: PartyId,
        /// Intensity in percent.
        intensity: u8,
    },
    /// Add a district.
    AddDistrict {
        /// Name.
        name: String,
        /// Seats.
        seats: u16,
    },
    /// Add a voter group.
    AddGroup(GroupDraft),
    /// Change the electoral law.
    SetLaw(ElectoralLaw),
    /// Change the term.
    SetTerm(u8),
    /// Set the election date (Wahltermin).
    Schedule(Year),
    /// Hold an election now.
    HoldElection {
        /// Seed of the swing.
        seed: u64,
    },
    /// Propose a coalition; the first party leads.
    ProposeCoalition(Vec<PartyId>),
    /// End the government.
    DissolveCoalition,
    /// Move to a later year; an election due on the way is held once.
    SyncYear(Year),
    /// Move one year forward; a due election is held with the seed.
    AdvanceYear {
        /// Seed of the swing.
        seed: u64,
    },
}

/// Events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElectionsEvent {
    /// Mode changed.
    ModeChanged(Mode),
    /// Ideology created.
    IdeologyCreated(IdeologyId),
    /// Party founded or changed.
    PartyChanged(PartyId),
    /// Districts or voter groups changed.
    ElectorateChanged,
    /// Law or term changed.
    LawChanged,
    /// Election date set.
    Scheduled(Year),
    /// Election held.
    ElectionHeld(ElectionId),
    /// Coalition formed.
    CoalitionFormed,
    /// Coalition refused by at least one partner.
    CoalitionRefused,
    /// Government ended.
    CoalitionDissolved,
    /// Year changed.
    YearChanged(Year),
}

/// Queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElectionsQuery {
    /// Opinion poll with a seed.
    Poll {
        /// Seed.
        seed: u64,
    },
    /// Seats if an election were held now (no swing).
    Projection,
    /// Current parliament.
    Parliament,
    /// Adults and eligible voters under the law in force.
    Electorate,
    /// Invariant check.
    Check,
}

/// Parliament overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parliament {
    /// Seats per party.
    pub seats: Vec<(PartyId, u16)>,
    /// All seats.
    pub total: u32,
    /// Majority.
    pub majority: u32,
    /// Seats of the government.
    pub government: u32,
    /// Opposition parties (seats, not in government).
    pub opposition: Vec<PartyId>,
}

/// Answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElectionsAnswer {
    /// Vote shares in per mille (sum 1000 if anyone votes).
    Poll(Vec<(PartyId, u16)>),
    /// Projected seats.
    Projection(Vec<(PartyId, u16)>),
    /// Parliament, if an election was held.
    Parliament(Option<Parliament>),
    /// Adults and eligible voters.
    Electorate {
        /// Adults.
        adults: u64,
        /// Eligible.
        eligible: u64,
    },
    /// Violations.
    Check(Vec<String>),
}

fn invalid(msg: &str) -> CommandError {
    CommandError::InvalidArgument(msg.into())
}
fn conflict(msg: &str) -> CommandError {
    CommandError::Conflict(msg.into())
}
fn unknown(msg: &str) -> CommandError {
    CommandError::UnknownTarget(msg.into())
}

fn check_text(s: &str) -> Result<(), CommandError> {
    if s.trim().is_empty() || s.len() > MAX_TEXT_BYTES || s.chars().any(char::is_control) {
        return Err(invalid(
            "name must be 1..=120 bytes without control characters",
        ));
    }
    Ok(())
}

fn check_year(y: Year) -> Result<(), CommandError> {
    if !YEAR_RANGE.contains(&y) {
        return Err(invalid("year out of range"));
    }
    Ok(())
}

/// Appeal of a party for a voter group: (801 − distance)² × (100 + campaign / 2) / 100.
pub fn appeal(values: &Profile, program: &Profile, campaign: u8) -> u64 {
    let s = (801 - values.distance(program)) as u64;
    s * s * (100 + u64::from(campaign) / 2) / 100
}

/// Distribute `total` by `weights` with the largest remainder method (ties by index).
pub fn apportion(total: u64, weights: &[u64]) -> Vec<u64> {
    let sum: u128 = weights.iter().map(|w| u128::from(*w)).sum();
    let mut out = vec![0u64; weights.len()];
    if sum == 0 || total == 0 {
        return out;
    }
    let total = u128::from(total);
    let mut rest = total;
    let mut fractions: Vec<(u128, usize)> = Vec::with_capacity(weights.len());
    for (i, w) in weights.iter().enumerate() {
        let exact = total * u128::from(*w);
        let share = exact / sum;
        out[i] = share as u64;
        rest -= share;
        fractions.push((exact % sum, i));
    }
    fractions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in fractions.into_iter().take(rest as usize) {
        out[i] += 1;
    }
    out
}

/// Allocate `seats` among `(party, votes)` with a method. Plurality gives all
/// seats to the strongest party; ties go to the lower id.
pub fn allocate(
    system: ElectoralSystem,
    seats: u16,
    votes: &[(PartyId, u64)],
) -> Vec<(PartyId, u16)> {
    let cand: Vec<(PartyId, u64)> = votes.iter().copied().filter(|(_, v)| *v > 0).collect();
    if cand.is_empty() || seats == 0 {
        return Vec::new();
    }
    let mut won: BTreeMap<PartyId, u16> = BTreeMap::new();
    match system {
        ElectoralSystem::Plurality => {
            let best = cand
                .iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                .map(|(p, _)| *p)
                .unwrap_or(cand[0].0);
            won.insert(best, seats);
        }
        ElectoralSystem::DHondt | ElectoralSystem::SainteLague => {
            let divisor = |s: u16| -> u128 {
                if system == ElectoralSystem::DHondt {
                    u128::from(s) + 1
                } else {
                    2 * u128::from(s) + 1
                }
            };
            for _ in 0..seats {
                let mut best: Option<(PartyId, u64, u16)> = None;
                for (p, v) in &cand {
                    let s = won.get(p).copied().unwrap_or(0);
                    best = match best {
                        None => Some((*p, *v, s)),
                        Some((bp, bv, bs)) => {
                            // Compare v / d(s) with bv / d(bs) by cross-multiplication.
                            let lhs = u128::from(*v) * divisor(bs);
                            let rhs = u128::from(bv) * divisor(s);
                            if lhs > rhs || (lhs == rhs && (*v > bv || (*v == bv && *p < bp))) {
                                Some((*p, *v, s))
                            } else {
                                Some((bp, bv, bs))
                            }
                        }
                    };
                }
                if let Some((p, _, _)) = best {
                    *won.entry(p).or_default() += 1;
                }
            }
        }
    }
    won.into_iter().collect()
}

impl ElectionsState {
    /// Empty state in a year (realism, plurality, men from 21, term 4).
    pub fn new(year: Year) -> Self {
        Self {
            year,
            mode: Mode::Realism,
            ideologies: BTreeMap::new(),
            parties: BTreeMap::new(),
            districts: BTreeMap::new(),
            groups: BTreeMap::new(),
            law: ElectoralLaw::default(),
            term: 4,
            election_date: year + 4,
            elections: Vec::new(),
            coalition: None,
            proposal: None,
            next_ideology: 1,
            next_party: 1,
            next_district: 1,
            next_group: 1,
            next_election: 1,
        }
    }

    /// The election that constitutes the current parliament.
    pub fn last(&self) -> Option<&Election> {
        self.elections.last()
    }

    /// Seats of all districts.
    pub fn seats(&self) -> u32 {
        self.districts.values().map(|d| u32::from(d.seats)).sum()
    }

    /// Adults and eligible voters under the law in force.
    pub fn electorate(&self) -> (u64, u64) {
        let adults = self.groups.values().map(|g| g.data.ages.total()).sum();
        let eligible = self
            .groups
            .values()
            .map(|g| self.law.suffrage.eligible(&g.data))
            .sum();
        (adults, eligible)
    }

    fn check_law(&self, l: &ElectoralLaw) -> Result<(), CommandError> {
        if !AGE_BANDS.contains(&l.suffrage.min_age) {
            return Err(invalid("minimum age must be 18, 21, 25 or 30"));
        }
        if l.threshold > MAX_THRESHOLD {
            return Err(invalid("threshold must be 0..=20 percent"));
        }
        if l.system == ElectoralSystem::Plurality && l.threshold != 0 {
            return Err(invalid("plurality has no threshold"));
        }
        if self.mode == Mode::Realism {
            if l.system == ElectoralSystem::DHondt && self.year < DHONDT_SINCE {
                return Err(conflict("D'Hondt exists only from 1878 (realism)"));
            }
            if l.system == ElectoralSystem::SainteLague && self.year < SAINTE_LAGUE_SINCE {
                return Err(conflict("Sainte-Laguë exists only from 1910 (realism)"));
            }
            if l.suffrage.women && self.year < WOMEN_SUFFRAGE_SINCE {
                return Err(conflict("women's suffrage exists only from 1893 (realism)"));
            }
        }
        Ok(())
    }

    fn party(&self, p: PartyId) -> Result<&Party, CommandError> {
        self.parties.get(&p).ok_or_else(|| unknown("unknown party"))
    }

    fn check_program(&self, ideology: IdeologyId, program: &Profile) -> Result<(), CommandError> {
        let i = self
            .ideologies
            .get(&ideology)
            .ok_or_else(|| unknown("unknown ideology"))?;
        if !program.valid() {
            return Err(invalid("values must be -100..=100"));
        }
        if !program.within(&i.profile, PROGRAM_SPREAD) {
            return Err(conflict(
                "programme differs from its ideology by more than 40 on an axis",
            ));
        }
        Ok(())
    }

    /// Validate a command without changing anything.
    pub fn validate(&self, c: &ElectionsCommand) -> Result<(), CommandError> {
        match c {
            ElectionsCommand::SetMode(_) => Ok(()),
            ElectionsCommand::CreateIdeology { name, profile } => {
                check_text(name)?;
                if !profile.valid() {
                    return Err(invalid("values must be -100..=100"));
                }
                if self.ideologies.len() >= MAX_ENTITIES {
                    return Err(conflict("too many ideologies"));
                }
                if self.ideologies.values().any(|i| i.name == *name) {
                    return Err(conflict("ideology name in use"));
                }
                Ok(())
            }
            ElectionsCommand::FoundParty {
                name,
                ideology,
                program,
            } => {
                check_text(name)?;
                self.check_program(*ideology, program)?;
                if self.parties.len() >= MAX_ENTITIES {
                    return Err(conflict("too many parties"));
                }
                if self.parties.values().any(|p| p.name == *name) {
                    return Err(conflict("party name in use"));
                }
                Ok(())
            }
            ElectionsCommand::SetProgram { party, program } => {
                let p = self.party(*party)?;
                self.check_program(p.ideology, program)
            }
            ElectionsCommand::Campaign { party, intensity } => {
                self.party(*party)?;
                if *intensity > 100 {
                    return Err(invalid("intensity must be 0..=100"));
                }
                Ok(())
            }
            ElectionsCommand::AddDistrict { name, seats } => {
                check_text(name)?;
                if *seats == 0 || *seats > MAX_DISTRICT_SEATS {
                    return Err(invalid("seats must be 1..=500"));
                }
                if self.seats() + u32::from(*seats) > MAX_SEATS {
                    return Err(conflict("parliament would exceed 1000 seats"));
                }
                if self.districts.len() >= MAX_ENTITIES {
                    return Err(conflict("too many districts"));
                }
                if self.districts.values().any(|d| d.name == *name) {
                    return Err(conflict("district name in use"));
                }
                Ok(())
            }
            ElectionsCommand::AddGroup(g) => {
                if !self.districts.contains_key(&g.district) {
                    return Err(unknown("unknown district"));
                }
                if !g.values.valid() {
                    return Err(invalid("values must be -100..=100"));
                }
                if g.turnout == 0 || g.turnout > 100 {
                    return Err(invalid("turnout must be 1..=100"));
                }
                if g.ages.0.iter().any(|n| *n > MAX_BAND) {
                    return Err(invalid("age band too large"));
                }
                if self.groups.len() >= MAX_GROUPS {
                    return Err(conflict("too many voter groups"));
                }
                Ok(())
            }
            ElectionsCommand::SetLaw(l) => self.check_law(l),
            ElectionsCommand::SetTerm(t) => {
                if *t == 0 || *t > MAX_TERM {
                    return Err(invalid("term must be 1..=10 years"));
                }
                Ok(())
            }
            ElectionsCommand::Schedule(y) => {
                check_year(*y)?;
                if *y < self.year || *y > self.year + i32::from(MAX_TERM) {
                    return Err(conflict("election date must lie within the next 10 years"));
                }
                Ok(())
            }
            ElectionsCommand::HoldElection { .. } => {
                if self.parties.is_empty() {
                    return Err(conflict("no party to elect"));
                }
                if self.districts.is_empty() {
                    return Err(conflict("no district"));
                }
                Ok(())
            }
            ElectionsCommand::ProposeCoalition(ps) => {
                if self.last().is_none() {
                    return Err(conflict("no parliament elected yet"));
                }
                if ps.is_empty() || ps.len() > self.parties.len() {
                    return Err(invalid("a coalition needs at least one party"));
                }
                for (i, p) in ps.iter().enumerate() {
                    self.party(*p)?;
                    if ps[..i].contains(p) {
                        return Err(invalid("party listed twice"));
                    }
                }
                Ok(())
            }
            ElectionsCommand::DissolveCoalition => {
                if self.coalition.is_none() {
                    return Err(conflict("no government"));
                }
                Ok(())
            }
            ElectionsCommand::SyncYear(y) => {
                check_year(*y)?;
                if *y < self.year {
                    return Err(conflict("year cannot move backwards"));
                }
                Ok(())
            }
            ElectionsCommand::AdvanceYear { .. } => {
                if self.year >= *YEAR_RANGE.end() {
                    return Err(conflict("last year reached"));
                }
                Ok(())
            }
        }
    }

    /// Count an election. With a seed every voter group's appeal per party
    /// gets a reproducible swing of ±[`ELECTION_SWING`] %.
    pub fn tally(&self, seed: Option<u64>) -> Election {
        let parties: Vec<&Party> = self.parties.values().collect();
        let law = self.law;
        let mut results = Vec::with_capacity(self.districts.len());
        let mut adults = 0u64;
        let base = seed.map(DetRng::from_seed);
        for d in self.districts.values() {
            let mut votes = vec![0u64; parties.len()];
            let mut eligible = 0u64;
            let mut cast_total = 0u64;
            for g in self.groups.values().filter(|g| g.data.district == d.id) {
                adults += g.data.ages.total();
                let e = law.suffrage.eligible(&g.data);
                eligible += e;
                let cast = (u128::from(e) * u128::from(g.data.turnout) / 100) as u64;
                cast_total += cast;
                let weights: Vec<u64> = parties
                    .iter()
                    .map(|p| {
                        let a = appeal(&g.data.values, &p.program, p.campaign);
                        match &base {
                            Some(r) => {
                                let mut r = r.fork(u64::from(g.id.0) << 32 | u64::from(p.id.0));
                                let f = 100 - ELECTION_SWING + r.below(2 * ELECTION_SWING + 1);
                                a * f / 100
                            }
                            None => a,
                        }
                    })
                    .collect();
                for (i, v) in apportion(cast, &weights).into_iter().enumerate() {
                    votes[i] += v;
                }
            }
            results.push(DistrictResult {
                district: d.id,
                seats_total: d.seats,
                eligible,
                abstained: eligible - cast_total,
                votes: parties
                    .iter()
                    .zip(votes)
                    .filter(|(_, v)| *v > 0)
                    .map(|(p, v)| (p.id, v))
                    .collect(),
                seats: Vec::new(),
            });
        }
        // National threshold (proportional systems): parties below it win no seat;
        // if no party passes it, all parties with votes take part.
        let mut national: BTreeMap<PartyId, u64> = BTreeMap::new();
        for (p, v) in results.iter().flat_map(|r| r.votes.iter()) {
            *national.entry(*p).or_default() += *v;
        }
        let total: u64 = national.values().sum();
        let passes = |v: u64| u128::from(v) * 100 >= u128::from(total) * u128::from(law.threshold);
        let any = national.values().any(|v| passes(*v));
        let qualified = |p: PartyId| !any || passes(national.get(&p).copied().unwrap_or(0));
        let mut seats: BTreeMap<PartyId, u16> = BTreeMap::new();
        for r in &mut results {
            let cand: Vec<(PartyId, u64)> = r
                .votes
                .iter()
                .copied()
                .filter(|(p, _)| qualified(*p))
                .collect();
            r.seats = allocate(law.system, r.seats_total, &cand);
            for (p, s) in &r.seats {
                *seats.entry(*p).or_default() += *s;
            }
        }
        Election {
            id: ElectionId(self.next_election),
            year: self.year,
            law,
            adults,
            results,
            seats: seats.into_iter().collect(),
        }
    }

    /// Opinion poll: national vote shares in per mille.
    pub fn poll(&self, seed: u64) -> Vec<(PartyId, u16)> {
        let e = self.tally(Some(seed));
        let votes: Vec<(PartyId, u64)> = self
            .parties
            .keys()
            .map(|p| (*p, e.party_votes(*p)))
            .collect();
        let w: Vec<u64> = votes.iter().map(|(_, v)| *v).collect();
        votes
            .iter()
            .zip(apportion(1000, &w))
            .map(|((p, _), s)| (*p, s as u16))
            .collect()
    }

    /// Answers of the parties to a coalition proposal.
    pub fn answers(&self, ps: &[PartyId]) -> Vec<CoalitionAnswer> {
        let Some(e) = self.last() else {
            return Vec::new();
        };
        let seats: u32 = ps.iter().map(|p| u32::from(e.party_seats(*p))).sum();
        let majority = seats >= e.majority();
        let leader = ps.first().and_then(|p| self.parties.get(p));
        ps.iter()
            .map(|p| {
                let reason = match (self.parties.get(p), leader) {
                    _ if e.party_seats(*p) == 0 => Refusal::NotInParliament,
                    (Some(q), Some(l)) if q.program.distance(&l.program) > COALITION_DISTANCE => {
                        Refusal::Distance
                    }
                    _ if !majority => Refusal::NoMajority,
                    _ => Refusal::None,
                };
                CoalitionAnswer {
                    party: *p,
                    accept: reason == Refusal::None,
                    reason,
                }
            })
            .collect()
    }

    /// Parliament overview.
    pub fn parliament(&self) -> Option<Parliament> {
        let e = self.last()?;
        let gov: &[PartyId] = self.coalition.as_ref().map_or(&[], |c| &c.parties);
        Some(Parliament {
            seats: e.seats.clone(),
            total: e.total_seats(),
            majority: e.majority(),
            government: gov.iter().map(|p| u32::from(e.party_seats(*p))).sum(),
            opposition: e
                .seats
                .iter()
                .filter(|(p, s)| *s > 0 && !gov.contains(p))
                .map(|(p, _)| *p)
                .collect(),
        })
    }

    fn hold(&mut self, seed: u64, ev: &mut Vec<ElectionsEvent>) {
        let e = self.tally(Some(seed));
        let id = e.id;
        self.next_election += 1;
        self.elections.push(e);
        self.election_date = self.year + i32::from(self.term);
        for p in self.parties.values_mut() {
            p.campaign = 0;
        }
        if self.coalition.take().is_some() {
            ev.push(ElectionsEvent::CoalitionDissolved);
        }
        self.proposal = None;
        ev.push(ElectionsEvent::ElectionHeld(id));
    }

    /// Apply a validated command.
    pub fn apply(&mut self, c: &ElectionsCommand) -> Vec<ElectionsEvent> {
        let mut ev = Vec::new();
        match c {
            ElectionsCommand::SetMode(m) => {
                self.mode = *m;
                ev.push(ElectionsEvent::ModeChanged(*m));
            }
            ElectionsCommand::CreateIdeology { name, profile } => {
                let id = IdeologyId(self.next_ideology);
                self.next_ideology += 1;
                self.ideologies.insert(
                    id,
                    Ideology {
                        id,
                        name: name.clone(),
                        profile: *profile,
                    },
                );
                ev.push(ElectionsEvent::IdeologyCreated(id));
            }
            ElectionsCommand::FoundParty {
                name,
                ideology,
                program,
            } => {
                let id = PartyId(self.next_party);
                self.next_party += 1;
                self.parties.insert(
                    id,
                    Party {
                        id,
                        name: name.clone(),
                        ideology: *ideology,
                        founded: self.year,
                        program: *program,
                        campaign: 0,
                    },
                );
                ev.push(ElectionsEvent::PartyChanged(id));
            }
            ElectionsCommand::SetProgram { party, program } => {
                if let Some(p) = self.parties.get_mut(party) {
                    p.program = *program;
                }
                ev.push(ElectionsEvent::PartyChanged(*party));
            }
            ElectionsCommand::Campaign { party, intensity } => {
                if let Some(p) = self.parties.get_mut(party) {
                    p.campaign = *intensity;
                }
                ev.push(ElectionsEvent::PartyChanged(*party));
            }
            ElectionsCommand::AddDistrict { name, seats } => {
                let id = DistrictId(self.next_district);
                self.next_district += 1;
                self.districts.insert(
                    id,
                    District {
                        id,
                        name: name.clone(),
                        seats: *seats,
                    },
                );
                ev.push(ElectionsEvent::ElectorateChanged);
            }
            ElectionsCommand::AddGroup(g) => {
                let id = GroupId(self.next_group);
                self.next_group += 1;
                self.groups.insert(
                    id,
                    VoterGroup {
                        id,
                        data: g.clone(),
                    },
                );
                ev.push(ElectionsEvent::ElectorateChanged);
            }
            ElectionsCommand::SetLaw(l) => {
                self.law = *l;
                ev.push(ElectionsEvent::LawChanged);
            }
            ElectionsCommand::SetTerm(t) => {
                self.term = *t;
                ev.push(ElectionsEvent::LawChanged);
            }
            ElectionsCommand::Schedule(y) => {
                self.election_date = *y;
                ev.push(ElectionsEvent::Scheduled(*y));
            }
            ElectionsCommand::HoldElection { seed } => self.hold(*seed, &mut ev),
            ElectionsCommand::ProposeCoalition(ps) => {
                let answers = self.answers(ps);
                let formed = answers.iter().all(|a| a.accept);
                if formed {
                    self.coalition = Some(Coalition {
                        parties: ps.clone(),
                        formed: self.year,
                    });
                    ev.push(ElectionsEvent::CoalitionFormed);
                } else {
                    ev.push(ElectionsEvent::CoalitionRefused);
                }
                self.proposal = Some(Proposal {
                    year: self.year,
                    parties: ps.clone(),
                    answers,
                    formed,
                });
            }
            ElectionsCommand::DissolveCoalition => {
                self.coalition = None;
                ev.push(ElectionsEvent::CoalitionDissolved);
            }
            ElectionsCommand::SyncYear(y) => {
                if *y != self.year {
                    self.year = *y;
                    ev.push(ElectionsEvent::YearChanged(*y));
                    if self.year >= self.election_date
                        && !self.parties.is_empty()
                        && !self.districts.is_empty()
                    {
                        self.hold(0x5EED_E1EC ^ (*y as i64 as u64), &mut ev);
                    }
                }
            }
            ElectionsCommand::AdvanceYear { seed } => {
                self.year += 1;
                ev.push(ElectionsEvent::YearChanged(self.year));
                if self.year >= self.election_date
                    && !self.parties.is_empty()
                    && !self.districts.is_empty()
                {
                    self.hold(*seed ^ (self.year as i64 as u64), &mut ev);
                }
            }
        }
        ev
    }

    /// Validate and apply.
    pub fn execute(&mut self, c: &ElectionsCommand) -> Result<Vec<ElectionsEvent>, CommandError> {
        self.validate(c)?;
        Ok(self.apply(c))
    }

    /// Answer a query.
    pub fn answer(&self, q: &ElectionsQuery) -> ElectionsAnswer {
        match q {
            ElectionsQuery::Poll { seed } => ElectionsAnswer::Poll(self.poll(*seed)),
            ElectionsQuery::Projection => ElectionsAnswer::Projection(self.tally(None).seats),
            ElectionsQuery::Parliament => ElectionsAnswer::Parliament(self.parliament()),
            ElectionsQuery::Electorate => {
                let (adults, eligible) = self.electorate();
                ElectionsAnswer::Electorate { adults, eligible }
            }
            ElectionsQuery::Check => ElectionsAnswer::Check(self.check()),
        }
    }

    /// Invariant violations (empty when consistent).
    pub fn check(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !YEAR_RANGE.contains(&self.year) {
            out.push("year out of range".into());
        }
        if self.term == 0 || self.term > MAX_TERM {
            out.push("term out of range".into());
        }
        if !AGE_BANDS.contains(&self.law.suffrage.min_age) || self.law.threshold > MAX_THRESHOLD {
            out.push("invalid electoral law".into());
        }
        if self.seats() > MAX_SEATS {
            out.push("too many seats".into());
        }
        let ids_ok = self
            .ideologies
            .keys()
            .all(|i| i.0 > 0 && i.0 < self.next_ideology)
            && self
                .parties
                .keys()
                .all(|i| i.0 > 0 && i.0 < self.next_party)
            && self
                .districts
                .keys()
                .all(|i| i.0 > 0 && i.0 < self.next_district)
            && self.groups.keys().all(|i| i.0 > 0 && i.0 < self.next_group)
            && self
                .elections
                .iter()
                .all(|e| e.id.0 > 0 && e.id.0 < self.next_election);
        if !ids_ok {
            out.push("identifier counter behind an id".into());
        }
        for (id, i) in &self.ideologies {
            if i.id != *id || !i.profile.valid() {
                out.push(format!("ideology {} inconsistent", id.0));
            }
        }
        for (id, p) in &self.parties {
            match self.ideologies.get(&p.ideology) {
                Some(i)
                    if p.id == *id
                        && p.program.valid()
                        && p.program.within(&i.profile, PROGRAM_SPREAD) => {}
                _ => out.push(format!("party {} inconsistent", id.0)),
            }
            if p.campaign > 100 {
                out.push(format!("party {} campaign out of range", id.0));
            }
        }
        for (id, d) in &self.districts {
            if d.id != *id || d.seats == 0 || d.seats > MAX_DISTRICT_SEATS {
                out.push(format!("district {} inconsistent", id.0));
            }
        }
        for (id, g) in &self.groups {
            if g.id != *id
                || !self.districts.contains_key(&g.data.district)
                || g.data.turnout == 0
                || g.data.turnout > 100
                || !g.data.values.valid()
            {
                out.push(format!("voter group {} inconsistent", id.0));
            }
        }
        for e in &self.elections {
            let mut seats: BTreeMap<PartyId, u16> = BTreeMap::new();
            for r in &e.results {
                let votes: u64 = r.votes.iter().map(|(_, v)| *v).sum();
                if votes + r.abstained != r.eligible {
                    out.push(format!(
                        "election {} district {}: votes are not balanced",
                        e.id.0, r.district.0
                    ));
                }
                let filled: u32 = r.seats.iter().map(|(_, s)| u32::from(*s)).sum();
                if filled > u32::from(r.seats_total)
                    || (votes > 0 && filled != u32::from(r.seats_total))
                {
                    out.push(format!(
                        "election {} district {}: seats do not add up",
                        e.id.0, r.district.0
                    ));
                }
                for (p, s) in &r.seats {
                    *seats.entry(*p).or_default() += *s;
                }
            }
            if seats.into_iter().collect::<Vec<_>>() != e.seats {
                out.push(format!(
                    "election {}: national seats differ from districts",
                    e.id.0
                ));
            }
            if e.eligible() > e.adults {
                out.push(format!("election {}: more eligible than adults", e.id.0));
            }
        }
        if let Some(c) = &self.coalition
            && (c.parties.is_empty() || c.parties.iter().any(|p| !self.parties.contains_key(p)))
        {
            out.push("coalition names an unknown party".into());
        }
        out
    }
}

/// Domain adapter for `kod-core`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ElectionsDomain;

impl Domain for ElectionsDomain {
    const SCHEMA_ID: &'static str = "kod.elections";
    const SCHEMA_VERSION: u32 = 1;
    type State = ElectionsState;
    type Command = ElectionsCommand;
    type Event = ElectionsEvent;
    type Query = ElectionsQuery;
    type Answer = ElectionsAnswer;

    fn validate(
        state: &ElectionsState,
        _actor: ActorId,
        c: &ElectionsCommand,
    ) -> Result<(), CommandError> {
        state.validate(c)
    }
    fn apply(
        state: &mut ElectionsState,
        _ctx: &mut TickContext<'_>,
        _actor: ActorId,
        c: &ElectionsCommand,
        events: &mut Vec<ElectionsEvent>,
    ) {
        events.extend(state.apply(c));
    }
    fn query(state: &ElectionsState, q: &ElectionsQuery) -> ElectionsAnswer {
        state.answer(q)
    }
}

// --- canonical encoding --------------------------------------------------------------

struct_codec!(Ideology { id, name, profile });
struct_codec!(Party {
    id,
    name,
    ideology,
    founded,
    program,
    campaign
});
struct_codec!(District { id, name, seats });
struct_codec!(GroupDraft {
    district,
    class,
    sex,
    values,
    ages,
    turnout
});
struct_codec!(VoterGroup { id, data });
struct_codec!(Suffrage {
    min_age,
    women,
    census
});
struct_codec!(ElectoralLaw {
    system,
    threshold,
    suffrage
});
struct_codec!(DistrictResult {
    district,
    seats_total,
    eligible,
    abstained,
    votes,
    seats
});
struct_codec!(Election {
    id,
    year,
    law,
    adults,
    results,
    seats
});
struct_codec!(Coalition { parties, formed });
struct_codec!(CoalitionAnswer {
    party,
    accept,
    reason
});
struct_codec!(Proposal {
    year,
    parties,
    answers,
    formed
});
struct_codec!(ElectionsState {
    year,
    mode,
    ideologies,
    parties,
    districts,
    groups,
    law,
    term,
    election_date,
    elections,
    coalition,
    proposal,
    next_ideology,
    next_party,
    next_district,
    next_group,
    next_election
});

impl Encode for ElectionsCommand {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::SetMode(m) => {
                enc.put(&0u8);
                enc.put(m);
            }
            Self::CreateIdeology { name, profile } => {
                enc.put(&1u8);
                enc.put(name);
                enc.put(profile);
            }
            Self::FoundParty {
                name,
                ideology,
                program,
            } => {
                enc.put(&2u8);
                enc.put(name);
                enc.put(ideology);
                enc.put(program);
            }
            Self::SetProgram { party, program } => {
                enc.put(&3u8);
                enc.put(party);
                enc.put(program);
            }
            Self::Campaign { party, intensity } => {
                enc.put(&4u8);
                enc.put(party);
                enc.put(intensity);
            }
            Self::AddDistrict { name, seats } => {
                enc.put(&5u8);
                enc.put(name);
                enc.put(seats);
            }
            Self::AddGroup(g) => {
                enc.put(&6u8);
                enc.put(g);
            }
            Self::SetLaw(l) => {
                enc.put(&7u8);
                enc.put(l);
            }
            Self::SetTerm(t) => {
                enc.put(&8u8);
                enc.put(t);
            }
            Self::Schedule(y) => {
                enc.put(&9u8);
                enc.put(y);
            }
            Self::HoldElection { seed } => {
                enc.put(&10u8);
                enc.put(seed);
            }
            Self::ProposeCoalition(ps) => {
                enc.put(&11u8);
                enc.put(ps);
            }
            Self::DissolveCoalition => enc.put(&12u8),
            Self::SyncYear(y) => {
                enc.put(&13u8);
                enc.put(y);
            }
            Self::AdvanceYear { seed } => {
                enc.put(&14u8);
                enc.put(seed);
            }
        }
    }
}

impl Decode for ElectionsCommand {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::SetMode(dec.get()?),
            1 => Self::CreateIdeology {
                name: dec.get()?,
                profile: dec.get()?,
            },
            2 => Self::FoundParty {
                name: dec.get()?,
                ideology: dec.get()?,
                program: dec.get()?,
            },
            3 => Self::SetProgram {
                party: dec.get()?,
                program: dec.get()?,
            },
            4 => Self::Campaign {
                party: dec.get()?,
                intensity: dec.get()?,
            },
            5 => Self::AddDistrict {
                name: dec.get()?,
                seats: dec.get()?,
            },
            6 => Self::AddGroup(dec.get()?),
            7 => Self::SetLaw(dec.get()?),
            8 => Self::SetTerm(dec.get()?),
            9 => Self::Schedule(dec.get()?),
            10 => Self::HoldElection { seed: dec.get()? },
            11 => Self::ProposeCoalition(dec.get()?),
            12 => Self::DissolveCoalition,
            13 => Self::SyncYear(dec.get()?),
            14 => Self::AdvanceYear { seed: dec.get()? },
            t => {
                return Err(DecodeError::InvalidTag {
                    ty: "ElectionsCommand",
                    tag: u32::from(t),
                });
            }
        })
    }
}

impl Encode for ElectionsEvent {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::ModeChanged(m) => {
                enc.put(&0u8);
                enc.put(m);
            }
            Self::IdeologyCreated(i) => {
                enc.put(&1u8);
                enc.put(i);
            }
            Self::PartyChanged(p) => {
                enc.put(&2u8);
                enc.put(p);
            }
            Self::ElectorateChanged => enc.put(&3u8),
            Self::LawChanged => enc.put(&4u8),
            Self::Scheduled(y) => {
                enc.put(&5u8);
                enc.put(y);
            }
            Self::ElectionHeld(e) => {
                enc.put(&6u8);
                enc.put(e);
            }
            Self::CoalitionFormed => enc.put(&7u8),
            Self::CoalitionRefused => enc.put(&8u8),
            Self::CoalitionDissolved => enc.put(&9u8),
            Self::YearChanged(y) => {
                enc.put(&10u8);
                enc.put(y);
            }
        }
    }
}

impl Decode for ElectionsEvent {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::ModeChanged(dec.get()?),
            1 => Self::IdeologyCreated(dec.get()?),
            2 => Self::PartyChanged(dec.get()?),
            3 => Self::ElectorateChanged,
            4 => Self::LawChanged,
            5 => Self::Scheduled(dec.get()?),
            6 => Self::ElectionHeld(dec.get()?),
            7 => Self::CoalitionFormed,
            8 => Self::CoalitionRefused,
            9 => Self::CoalitionDissolved,
            10 => Self::YearChanged(dec.get()?),
            t => {
                return Err(DecodeError::InvalidTag {
                    ty: "ElectionsEvent",
                    tag: u32::from(t),
                });
            }
        })
    }
}

// --- seed fixture -------------------------------------------------------------------

/// Fictional example parliament (165 seats, 4 districts, 5 parties, 6
/// ideologies) in 1936; see [`seed_fixture_at`].
pub fn seed_fixture() -> ElectionsState {
    seed_fixture_at(1936)
}

/// Fictional example parliament in `year`: the law uses the latest methods
/// the epoch allows (D'Hondt with 4 % threshold from 1878, otherwise
/// plurality; women's suffrage from 1893; minimum age 21), and a first
/// election is held in `year`. The numbers are invented, not historical.
pub fn seed_fixture_at(year: Year) -> ElectionsState {
    let mut s = ElectionsState::new(year);
    let run = |s: &mut ElectionsState, c: ElectionsCommand| {
        s.validate(&c).expect("seed fixture command");
        s.apply(&c);
    };
    let ideologies: [(&str, [i8; 4]); 6] = [
        ("Sozialismus", [-70, -40, -10, -30]),
        ("Sozialdemokratie", [-40, -30, -30, -20]),
        ("Liberalismus", [50, -30, -60, -10]),
        ("Konservatismus", [30, 50, 10, 30]),
        ("Agrarismus", [0, 40, 0, 20]),
        ("Nationalismus", [10, 40, 70, 80]),
    ];
    for (name, p) in ideologies {
        run(
            &mut s,
            ElectionsCommand::CreateIdeology {
                name: name.into(),
                profile: Profile(p),
            },
        );
    }
    // Founding years before the start (as the example house of kod-dynasty,
    // #397): no party of the example parliament is founded in the start year.
    let parties: [(&str, u32, Year); 5] = [
        ("Arbeiterpartei", 2, 37),
        ("Volkspartei", 4, 42),
        ("Liberale Union", 3, 50),
        ("Bauernbund", 5, 24),
        ("Nationale Sammlung", 6, 12),
    ];
    for (name, i, ago) in parties {
        s.year = year.saturating_sub(ago);
        let program = s.ideologies[&IdeologyId(i)].profile;
        run(
            &mut s,
            ElectionsCommand::FoundParty {
                name: name.into(),
                ideology: IdeologyId(i),
                program,
            },
        );
    }
    s.year = year;
    // District: name, seats, adults per sex (thousands) per class, value modifier.
    let districts: [(&str, u16, [u64; 4], [i8; 4]); 4] = [
        ("Hauptstadt", 45, [60, 420, 300, 60], [0, -15, 0, 0]),
        ("Nord", 40, [380, 120, 120, 25], [0, 0, 0, 10]),
        ("Süd", 40, [400, 90, 110, 25], [0, 15, 0, 0]),
        ("Ost", 40, [200, 330, 100, 20], [-10, 0, 0, 0]),
    ];
    let class_values: [[i8; 4]; 4] = [
        [0, 45, 10, 30],
        [-55, -20, -10, -10],
        [30, 10, -30, 10],
        [60, 30, 20, 30],
    ];
    let turnout: [u8; 4] = [75, 80, 85, 88];
    for (i, (name, seats, ..)) in districts.iter().enumerate() {
        run(
            &mut s,
            ElectionsCommand::AddDistrict {
                name: (*name).into(),
                seats: *seats,
            },
        );
        let _ = i;
    }
    for (i, (_, _, counts, modifier)) in districts.iter().enumerate() {
        for (c, class) in Class::ALL.iter().enumerate() {
            for sex in Sex::ALL {
                let n = counts[c] * 1000;
                let mut v = [0i8; 4];
                for a in 0..AXES {
                    let extra = if *sex == Sex::Female && a == 1 { 5 } else { 0 };
                    v[a] = (i32::from(class_values[c][a]) + i32::from(modifier[a]) + extra)
                        .clamp(-100, 100) as i8;
                }
                run(
                    &mut s,
                    ElectionsCommand::AddGroup(GroupDraft {
                        district: DistrictId(i as u32 + 1),
                        class: *class,
                        sex: *sex,
                        values: Profile(v),
                        ages: Ages([n * 8 / 100, n * 10 / 100, n * 12 / 100, n * 70 / 100]),
                        turnout: turnout[c] - if *sex == Sex::Female { 5 } else { 0 },
                    }),
                );
            }
        }
    }
    let proportional = year >= DHONDT_SINCE;
    run(
        &mut s,
        ElectionsCommand::SetLaw(ElectoralLaw {
            system: if proportional {
                ElectoralSystem::DHondt
            } else {
                ElectoralSystem::Plurality
            },
            threshold: if proportional { 4 } else { 0 },
            suffrage: Suffrage {
                min_age: 21,
                women: year >= WOMEN_SUFFRAGE_SINCE,
                census: false,
            },
        }),
    );
    run(
        &mut s,
        ElectionsCommand::HoldElection {
            seed: 0x0E1E_C710_u64 ^ (year as i64 as u64),
        },
    );
    s
}
