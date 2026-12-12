//! Diplomacy state, validation and application.

use std::collections::{BTreeMap, BTreeSet};

use kod_core::CommandError;

use crate::*;

/// Authoritative F-27 state. Only ordered collections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiplomacyState {
    pub(crate) mode: Mode,
    pub(crate) period: Period,
    pub(crate) next_proposal: ProposalId,
    /// Relations by ordered pair `(a, b)`, `a < b`.
    pub(crate) relations: BTreeMap<(PolityRef, PolityRef), Relation>,
    /// Recognitions `(by, target)`.
    pub(crate) recognitions: BTreeSet<(PolityRef, PolityRef)>,
    /// Accreditations `(sender, host)` agreed by treaty.
    pub(crate) accreditations: BTreeSet<(PolityRef, PolityRef)>,
    /// Embassies by `(sender, host)`.
    pub(crate) embassies: BTreeMap<(PolityRef, PolityRef), Embassy>,
    /// Disputes by `(claimant, against)`.
    pub(crate) disputes: BTreeMap<(PolityRef, PolityRef), Dispute>,
    pub(crate) proposals: BTreeMap<ProposalId, Proposal>,
}

pub(crate) fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.into())
}

pub(crate) fn conflict(what: &str) -> CommandError {
    CommandError::Conflict(what.into())
}

fn unknown(what: &str) -> CommandError {
    CommandError::UnknownTarget(what.into())
}

pub(crate) fn valid_period((year, month): Period) -> bool {
    (1..=12).contains(&month) && (-10_000..=10_000).contains(&year)
}

pub(crate) fn next_period((year, month): Period) -> Option<Period> {
    let next = if month == 12 {
        (year.checked_add(1)?, 1)
    } else {
        (year, month.checked_add(1)?)
    };
    valid_period(next).then_some(next)
}

pub(crate) fn months_between(from: Period, to: Period) -> i64 {
    (i64::from(to.0) * 12 + i64::from(to.1)) - (i64::from(from.0) * 12 + i64::from(from.1))
}

/// Ordered key of a pair.
pub(crate) fn key(a: PolityRef, b: PolityRef) -> (PolityRef, PolityRef) {
    if a < b { (a, b) } else { (b, a) }
}

pub(crate) fn check_pair(a: PolityRef, b: PolityRef) -> Result<(), CommandError> {
    if a == 0 || b == 0 {
        return Err(invalid("polity must be > 0"));
    }
    if a == b {
        return Err(invalid("a polity cannot negotiate with itself"));
    }
    Ok(())
}

/// Structural checks of a term list (state-independent).
pub(crate) fn check_terms(terms: &[Term]) -> Result<(), CommandError> {
    if terms.is_empty() || terms.len() > MAX_TERMS {
        return Err(invalid("a proposal needs 1 to 8 terms"));
    }
    let unique: BTreeSet<&Term> = terms.iter().collect();
    if unique.len() != terms.len() {
        return Err(invalid("duplicate term"));
    }
    if terms
        .iter()
        .any(|t| matches!(t, Term::DropClaim { region: 0, .. }))
    {
        return Err(invalid("region must be > 0"));
    }
    Ok(())
}

impl DiplomacyState {
    /// Empty state in `mode`, starting at `period`.
    pub fn new(mode: Mode, period: Period) -> Result<Self, CommandError> {
        if !valid_period(period) {
            return Err(invalid("period"));
        }
        Ok(Self {
            mode,
            period,
            next_proposal: 1,
            relations: BTreeMap::new(),
            recognitions: BTreeSet::new(),
            accreditations: BTreeSet::new(),
            embassies: BTreeMap::new(),
            disputes: BTreeMap::new(),
            proposals: BTreeMap::new(),
        })
    }

    /// Game mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Current (open) month.
    pub fn period(&self) -> Period {
        self.period
    }

    /// Relations by ordered pair.
    pub fn relations(&self) -> &BTreeMap<(PolityRef, PolityRef), Relation> {
        &self.relations
    }

    /// Recognitions `(by, target)`.
    pub fn recognitions(&self) -> &BTreeSet<(PolityRef, PolityRef)> {
        &self.recognitions
    }

    /// Accreditations `(sender, host)`.
    pub fn accreditations(&self) -> &BTreeSet<(PolityRef, PolityRef)> {
        &self.accreditations
    }

    /// Embassies by `(sender, host)`.
    pub fn embassies(&self) -> &BTreeMap<(PolityRef, PolityRef), Embassy> {
        &self.embassies
    }

    /// Disputes by `(claimant, against)`.
    pub fn disputes(&self) -> &BTreeMap<(PolityRef, PolityRef), Dispute> {
        &self.disputes
    }

    /// Proposals by ID.
    pub fn proposals(&self) -> &BTreeMap<ProposalId, Proposal> {
        &self.proposals
    }

    /// Whether permanent embassies exist under the current mode and period.
    pub fn embassies_available(&self) -> bool {
        self.mode == Mode::Sandbox || self.period.0 >= EMBASSY_YEAR
    }

    /// Relation of a pair (default if none).
    pub fn relation(&self, a: PolityRef, b: PolityRef) -> Relation {
        self.relations.get(&key(a, b)).copied().unwrap_or_default()
    }

    /// Highest dispute tension between a pair.
    pub fn tension(&self, a: PolityRef, b: PolityRef) -> u8 {
        [(a, b), (b, a)]
            .iter()
            .filter_map(|k| self.disputes.get(k))
            .map(|d| d.tension)
            .max()
            .unwrap_or(0)
    }

    /// Whether `by` recognizes `target`.
    pub fn recognizes(&self, by: PolityRef, target: PolityRef) -> bool {
        self.recognitions.contains(&(by, target))
    }

    /// Status of a pair.
    pub fn status(&self, a: PolityRef, b: PolityRef) -> DiplomaticStatus {
        DiplomaticStatus::of(&self.relation(a, b), self.tension(a, b))
    }

    /// Trade factor of a pair in permille.
    pub fn trade_factor(&self, a: PolityRef, b: PolityRef) -> u16 {
        let base = self.status(a, b).trade_factor();
        if base > 0 && self.relation(a, b).trade_agreement {
            base + TRADE_AGREEMENT_BONUS
        } else {
            base
        }
    }

    /// Whether `a` and `b` may conclude a treaty now.
    pub fn treaty_check(&self, a: PolityRef, b: PolityRef) -> Result<(), TreatyBlock> {
        match self.status(a, b) {
            DiplomaticStatus::NoRelations => Err(TreatyBlock::NoRelations),
            DiplomaticStatus::Hostile => Err(TreatyBlock::Hostile),
            DiplomaticStatus::Crisis => Err(TreatyBlock::Crisis),
            _ if !(self.recognizes(a, b) && self.recognizes(b, a)) => {
                Err(TreatyBlock::NotRecognized)
            }
            _ => Ok(()),
        }
    }

    /// Summary of a pair.
    pub fn pair(&self, a: PolityRef, b: PolityRef) -> PairView {
        PairView {
            relation: self.relation(a, b),
            status: self.status(a, b),
            trade_factor: self.trade_factor(a, b),
            treaty: self.treaty_check(a, b),
        }
    }

    /// Proposals of the negotiation containing `proposal`.
    pub fn negotiation(&self, proposal: ProposalId) -> BTreeMap<ProposalId, Proposal> {
        let Some(root) = self.proposals.get(&proposal).map(|p| p.negotiation) else {
            return BTreeMap::new();
        };
        self.proposals
            .iter()
            .filter(|(_, p)| p.negotiation == root)
            .map(|(id, p)| (*id, p.clone()))
            .collect()
    }

    fn proposal(&self, id: ProposalId) -> Result<&Proposal, CommandError> {
        self.proposals.get(&id).ok_or_else(|| unknown("proposal"))
    }

    /// Validates a command against the state.
    pub fn validate(&self, c: &DiplomacyCommand) -> Result<(), CommandError> {
        use DiplomacyCommand as C;
        match c {
            C::SetRecognition {
                by,
                target,
                recognized,
            } => {
                check_pair(*by, *target)?;
                if self.recognizes(*by, *target) == *recognized {
                    return Err(conflict("recognition unchanged"));
                }
            }
            C::SeverRelations { by, partner } => {
                check_pair(*by, *partner)?;
                if !self.relation(*by, *partner).relations {
                    return Err(conflict("no diplomatic relations"));
                }
            }
            C::OpenEmbassy { by, host, .. } => {
                check_pair(*by, *host)?;
                if !self.embassies_available() {
                    return Err(conflict("permanent embassies not yet available"));
                }
                if !self.relation(*by, *host).relations {
                    return Err(conflict("no diplomatic relations"));
                }
                if !self.recognizes(*host, *by) {
                    return Err(conflict("host does not recognize the sender"));
                }
                if !self.accreditations.contains(&(*by, *host)) {
                    return Err(conflict("no accreditation agreed"));
                }
                if self.embassies.contains_key(&(*by, *host)) {
                    return Err(conflict("embassy already open"));
                }
            }
            C::CloseEmbassy { by, sender, host } => {
                check_pair(*sender, *host)?;
                if by != sender && by != host {
                    return Err(CommandError::Unauthorized);
                }
                if !self.embassies.contains_key(&(*sender, *host)) {
                    return Err(unknown("embassy"));
                }
            }
            C::RaiseDispute {
                by,
                against,
                region,
            } => {
                check_pair(*by, *against)?;
                if *region == 0 {
                    return Err(invalid("region must be > 0"));
                }
                if let Some(d) = self.disputes.get(&(*by, *against)) {
                    if d.regions.contains(region) {
                        return Err(conflict("region already contested"));
                    }
                    if d.regions.len() >= MAX_REGIONS {
                        return Err(conflict("too many contested regions"));
                    }
                }
            }
            C::Propose {
                by,
                to,
                terms,
                counters,
            } => {
                check_pair(*by, *to)?;
                check_terms(terms)?;
                // A recognition that already exists cannot be offered or
                // demanded again (#338).
                for t in terms {
                    if let Term::Recognize { side } = *t {
                        let (x, y) = match side {
                            Side::Proposer => (*by, *to),
                            Side::Addressee => (*to, *by),
                        };
                        if self.recognizes(x, y) {
                            return Err(conflict("already recognized"));
                        }
                    }
                }
                if let Some(id) = counters {
                    let p = self.proposal(*id)?;
                    if p.from != *to || p.to != *by {
                        return Err(CommandError::Unauthorized);
                    }
                    if p.status != ProposalStatus::Open {
                        return Err(conflict("proposal is not open"));
                    }
                }
                // An offer with the same terms (in any order) is not sent
                // twice while one is open (#321, #324).
                let sorted = |t: &[Term]| {
                    let mut t = t.to_vec();
                    t.sort();
                    t
                };
                let wanted = sorted(terms);
                if self.proposals.values().any(|p| {
                    p.status == ProposalStatus::Open
                        && p.from == *by
                        && p.to == *to
                        && sorted(&p.terms) == wanted
                }) {
                    return Err(conflict("the same offer is already open"));
                }
                if self.next_proposal == ProposalId::MAX {
                    return Err(conflict("proposal IDs exhausted"));
                }
            }
            C::Respond {
                by,
                proposal,
                accept,
            } => {
                let p = self.proposal(*proposal)?;
                if p.to != *by {
                    return Err(CommandError::Unauthorized);
                }
                if p.status != ProposalStatus::Open {
                    return Err(conflict("proposal is not open"));
                }
                if *accept {
                    // Transaction: all terms must apply to the current state.
                    let mut trial = self.clone();
                    trial.apply_terms(&p.clone(), &mut Vec::new())?;
                }
            }
            C::Withdraw { by, proposal } => {
                let p = self.proposal(*proposal)?;
                if p.from != *by {
                    return Err(CommandError::Unauthorized);
                }
                if p.status != ProposalStatus::Open {
                    return Err(conflict("proposal is not open"));
                }
            }
            C::AdvanceMonth { period } => {
                if *period != self.period {
                    return Err(conflict("period is not the open month"));
                }
                next_period(*period).ok_or_else(|| invalid("period"))?;
            }
        }
        Ok(())
    }

    /// Validates and applies a command outside the kernel (no clock: the
    /// month close checks the open period only). Returns the events.
    pub fn execute(&mut self, c: &DiplomacyCommand) -> Result<Vec<DiplomacyEvent>, CommandError> {
        self.validate(c)?;
        let mut events = Vec::new();
        self.apply(c, &mut events);
        Ok(events)
    }

    fn relation_mut(&mut self, a: PolityRef, b: PolityRef) -> &mut Relation {
        self.relations.entry(key(a, b)).or_default()
    }

    fn change_opinion(
        &mut self,
        a: PolityRef,
        b: PolityRef,
        delta: i16,
        events: &mut Vec<DiplomacyEvent>,
    ) {
        let r = self.relation_mut(a, b);
        let new = (r.opinion + delta).clamp(-MAX_OPINION, MAX_OPINION);
        if new != r.opinion {
            r.opinion = new;
            let (a, b) = key(a, b);
            events.push(DiplomacyEvent::OpinionChanged { a, b, opinion: new });
        }
    }

    fn change_trust(&mut self, a: PolityRef, b: PolityRef, delta: i16) {
        let r = self.relation_mut(a, b);
        r.trust = (i16::from(r.trust) + delta).clamp(0, i16::from(MAX_TRUST)) as u8;
    }

    fn close_embassy(
        &mut self,
        sender: PolityRef,
        host: PolityRef,
        events: &mut Vec<DiplomacyEvent>,
    ) {
        if self.embassies.remove(&(sender, host)).is_some() {
            events.push(DiplomacyEvent::EmbassyChanged {
                sender,
                host,
                open: false,
            });
        }
    }

    /// Ends trade agreements whose treaty conditions lapsed.
    fn revalidate_treaties(&mut self, events: &mut Vec<DiplomacyEvent>) {
        let lapsed: Vec<(PolityRef, PolityRef)> = self
            .relations
            .iter()
            .filter(|((a, b), r)| r.trade_agreement && self.treaty_check(*a, *b).is_err())
            .map(|(k, _)| *k)
            .collect();
        for (a, b) in lapsed {
            self.relation_mut(a, b).trade_agreement = false;
            events.push(DiplomacyEvent::TradeAgreementChanged {
                a,
                b,
                active: false,
            });
        }
    }

    /// Applies the terms of `p` in order; fails without partial effects
    /// only when called on a scratch copy (see `validate`).
    pub(crate) fn apply_terms(
        &mut self,
        p: &Proposal,
        events: &mut Vec<DiplomacyEvent>,
    ) -> Result<(), CommandError> {
        // Fixed order, independent of the input order (#259): relations,
        // recognition, claim waivers (they may end a crisis), accreditation,
        // then treaties.
        let mut ordered: Vec<&Term> = p.terms.iter().collect();
        ordered.sort_by_key(|t| t.rank());
        // Only an offer that changes something earns the diplomatic bonus
        // (#338): terms fulfilled meanwhile count as done, not as a gain.
        let mut effective = false;
        for term in ordered {
            let sides = |side: Side| match side {
                Side::Proposer => (p.from, p.to),
                Side::Addressee => (p.to, p.from),
            };
            match *term {
                Term::Recognize { side } => {
                    let (x, y) = sides(side);
                    // A recognition granted meanwhile (e.g. unilaterally
                    // after the offer was made) is already fulfilled: the
                    // offer stays acceptable (#333, #336).
                    if !self.recognitions.insert((x, y)) {
                        continue;
                    }
                    events.push(DiplomacyEvent::RecognitionChanged {
                        by: x,
                        target: y,
                        recognized: true,
                    });
                    self.change_opinion(x, y, 10, events);
                }
                Term::EstablishRelations => {
                    let r = self.relation_mut(p.from, p.to);
                    if r.relations {
                        return Err(conflict("relations already established"));
                    }
                    r.relations = true;
                    let (a, b) = key(p.from, p.to);
                    events.push(DiplomacyEvent::RelationsChanged {
                        a,
                        b,
                        established: true,
                    });
                }
                Term::Embassy { side } => {
                    let (sender, host) = sides(side);
                    if !self.embassies_available() {
                        return Err(conflict("permanent embassies not yet available"));
                    }
                    if !self.relation(sender, host).relations {
                        return Err(conflict("no diplomatic relations"));
                    }
                    if !self.accreditations.insert((sender, host)) {
                        return Err(conflict("accreditation already agreed"));
                    }
                }
                Term::TradeAgreement => {
                    if let Err(block) = self.treaty_check(p.from, p.to) {
                        return Err(conflict(match block {
                            TreatyBlock::NoRelations => "treaty needs diplomatic relations",
                            TreatyBlock::NotRecognized => "treaty needs mutual recognition",
                            TreatyBlock::Crisis => "no treaty during a crisis",
                            TreatyBlock::Hostile => "no treaty with hostile relations",
                        }));
                    }
                    let r = self.relation_mut(p.from, p.to);
                    if r.trade_agreement {
                        return Err(conflict("trade agreement already in force"));
                    }
                    r.trade_agreement = true;
                    let (a, b) = key(p.from, p.to);
                    events.push(DiplomacyEvent::TradeAgreementChanged { a, b, active: true });
                }
                Term::DropClaim { side, region } => {
                    let (claimant, against) = sides(side);
                    let Some(d) = self.disputes.get_mut(&(claimant, against)) else {
                        return Err(conflict("no such claim"));
                    };
                    let Ok(i) = d.regions.binary_search(&region) else {
                        return Err(conflict("no such claim"));
                    };
                    d.regions.remove(i);
                    if d.regions.is_empty() {
                        self.disputes.remove(&(claimant, against));
                    } else {
                        d.tension = d.tension.saturating_sub(20);
                    }
                    // Undirected event: report the pair tension (#265).
                    let (a, b) = key(claimant, against);
                    let tension = self.tension(a, b);
                    events.push(DiplomacyEvent::DisputeChanged { a, b, tension });
                    self.change_opinion(claimant, against, 10, events);
                }
            }
            effective = true;
        }
        if effective {
            self.change_opinion(p.from, p.to, 5, events);
            self.change_trust(p.from, p.to, 5);
        }
        Ok(())
    }

    /// Applies a validated command.
    pub(crate) fn apply(&mut self, c: &DiplomacyCommand, events: &mut Vec<DiplomacyEvent>) {
        use DiplomacyCommand as C;
        match c {
            C::SetRecognition {
                by,
                target,
                recognized,
            } => {
                if *recognized {
                    self.recognitions.insert((*by, *target));
                } else {
                    self.recognitions.remove(&(*by, *target));
                    // The target's embassy loses its host's recognition.
                    self.close_embassy(*target, *by, events);
                }
                events.push(DiplomacyEvent::RecognitionChanged {
                    by: *by,
                    target: *target,
                    recognized: *recognized,
                });
                self.change_opinion(*by, *target, if *recognized { 10 } else { -20 }, events);
            }
            C::SeverRelations { by, partner } => {
                let r = self.relation_mut(*by, *partner);
                r.relations = false;
                let (a, b) = key(*by, *partner);
                events.push(DiplomacyEvent::RelationsChanged {
                    a,
                    b,
                    established: false,
                });
                for (s, h) in [(*by, *partner), (*partner, *by)] {
                    self.close_embassy(s, h, events);
                    self.accreditations.remove(&(s, h));
                }
                self.change_opinion(*by, *partner, -25, events);
                self.change_trust(*by, *partner, -10);
            }
            C::OpenEmbassy { by, host, envoy } => {
                self.embassies.insert(
                    (*by, *host),
                    Embassy {
                        envoy: *envoy,
                        since: self.period,
                    },
                );
                events.push(DiplomacyEvent::EmbassyChanged {
                    sender: *by,
                    host: *host,
                    open: true,
                });
                self.change_opinion(*by, *host, 5, events);
            }
            C::CloseEmbassy { by, sender, host } => {
                self.close_embassy(*sender, *host, events);
                if by == host {
                    // Expulsion withdraws the accreditation.
                    self.accreditations.remove(&(*sender, *host));
                    self.change_opinion(*sender, *host, -10, events);
                } else {
                    self.change_opinion(*sender, *host, -5, events);
                }
            }
            C::RaiseDispute {
                by,
                against,
                region,
            } => {
                let d = self.disputes.entry((*by, *against)).or_insert(Dispute {
                    regions: Vec::new(),
                    tension: 0,
                });
                let at = d.regions.binary_search(region).unwrap_or_else(|i| i);
                d.regions.insert(at, *region);
                d.tension = d.tension.saturating_add(25).min(MAX_TENSION);
                // Undirected event: report the pair tension (#265).
                let (a, b) = key(*by, *against);
                let tension = self.tension(a, b);
                events.push(DiplomacyEvent::DisputeChanged { a, b, tension });
                self.change_opinion(*by, *against, -15, events);
            }
            C::Propose {
                by,
                to,
                terms,
                counters,
            } => {
                let id = self.next_proposal;
                self.next_proposal += 1;
                let negotiation = match counters {
                    Some(old) => {
                        let p = self.proposals.get_mut(old).expect("validated");
                        p.status = ProposalStatus::Countered;
                        events.push(DiplomacyEvent::ProposalClosed {
                            proposal: *old,
                            status: ProposalStatus::Countered,
                        });
                        p.negotiation
                    }
                    None => id,
                };
                self.proposals.insert(
                    id,
                    Proposal {
                        from: *by,
                        to: *to,
                        terms: terms.clone(),
                        negotiation,
                        counters: *counters,
                        created: self.period,
                        status: ProposalStatus::Open,
                    },
                );
                events.push(DiplomacyEvent::Proposed { proposal: id });
            }
            C::Respond {
                proposal, accept, ..
            } => {
                let p = self.proposals[proposal].clone();
                let status = if *accept {
                    self.apply_terms(&p, events).expect("validated");
                    ProposalStatus::Accepted
                } else {
                    self.change_opinion(p.from, p.to, -2, events);
                    ProposalStatus::Rejected
                };
                self.proposals.get_mut(proposal).expect("validated").status = status;
                events.push(DiplomacyEvent::ProposalClosed {
                    proposal: *proposal,
                    status,
                });
            }
            C::Withdraw { proposal, .. } => {
                self.proposals.get_mut(proposal).expect("validated").status =
                    ProposalStatus::Withdrawn;
                events.push(DiplomacyEvent::ProposalClosed {
                    proposal: *proposal,
                    status: ProposalStatus::Withdrawn,
                });
            }
            C::AdvanceMonth { period } => {
                let keys: Vec<(PolityRef, PolityRef)> = self.relations.keys().copied().collect();
                for (a, b) in keys {
                    let o = self.relation(a, b).opinion;
                    if o != 0 {
                        self.change_opinion(a, b, -o.signum(), events);
                    }
                    if self.embassies.contains_key(&(a, b)) && self.embassies.contains_key(&(b, a))
                    {
                        self.change_trust(a, b, 1);
                    }
                }
                let disputes: Vec<(PolityRef, PolityRef)> = self.disputes.keys().copied().collect();
                for (c, x) in disputes {
                    let d = self.disputes.get_mut(&(c, x)).expect("listed");
                    if d.tension > 0 {
                        d.tension = d.tension.saturating_sub(5);
                        let (a, b) = key(c, x);
                        let tension = self.tension(a, b);
                        events.push(DiplomacyEvent::DisputeChanged { a, b, tension });
                    }
                }
                let next = next_period(*period).expect("validated");
                let expired: Vec<ProposalId> = self
                    .proposals
                    .iter()
                    .filter(|(_, p)| {
                        p.status == ProposalStatus::Open
                            && months_between(p.created, next) >= i64::from(PROPOSAL_MONTHS)
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in expired {
                    self.proposals.get_mut(&id).expect("listed").status = ProposalStatus::Expired;
                    events.push(DiplomacyEvent::ProposalClosed {
                        proposal: id,
                        status: ProposalStatus::Expired,
                    });
                }
                self.period = next;
                events.push(DiplomacyEvent::MonthClosed { period: *period });
            }
        }
        self.revalidate_treaties(events);
    }
}

/// Seed fixture (Realism, January 1936). Polity 1 and 2 have relations,
/// mutual recognition, embassies in both capitals and a trade agreement.
/// Polity 3 recognizes 1 but has no relations with it and raised a border
/// dispute over region 7 (a crisis). Polity 3 has an open proposal to 1:
/// recognition by 1 and diplomatic relations.
pub fn seed_fixture() -> DiplomacyState {
    use DiplomacyCommand as C;
    let mut s = DiplomacyState::new(Mode::Realism, (1936, 1)).expect("valid period");
    let both = |p: &mut DiplomacyState, by, to, terms: Vec<Term>| {
        p.execute(&C::Propose {
            by,
            to,
            terms,
            counters: None,
        })
        .expect("seed proposal");
        let id = p.next_proposal - 1;
        p.execute(&C::Respond {
            by: to,
            proposal: id,
            accept: true,
        })
        .expect("seed acceptance");
    };
    both(
        &mut s,
        1,
        2,
        vec![
            Term::EstablishRelations,
            Term::Recognize {
                side: Side::Proposer,
            },
            Term::Recognize {
                side: Side::Addressee,
            },
            Term::Embassy {
                side: Side::Proposer,
            },
            Term::Embassy {
                side: Side::Addressee,
            },
        ],
    );
    both(&mut s, 2, 1, vec![Term::TradeAgreement]);
    for (by, host, envoy) in [(1, 2, 101), (2, 1, 201)] {
        s.execute(&C::OpenEmbassy { by, host, envoy })
            .expect("seed embassy");
    }
    s.execute(&C::SetRecognition {
        by: 3,
        target: 1,
        recognized: true,
    })
    .expect("seed recognition");
    for _ in 0..2 {
        // Two raised claims: tension 50, a crisis once relations exist.
        let region = 7 + s
            .disputes
            .get(&(3, 1))
            .map_or(0, |d| d.regions.len() as u32);
        s.execute(&C::RaiseDispute {
            by: 3,
            against: 1,
            region,
        })
        .expect("seed dispute");
    }
    s.execute(&C::Propose {
        by: 3,
        to: 1,
        terms: vec![
            Term::Recognize {
                side: Side::Addressee,
            },
            Term::EstablishRelations,
        ],
        counters: None,
    })
    .expect("seed open proposal");
    s
}
