//! Canonical encoding of the F-27 state, commands and events.

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

use crate::state::{check_pair, check_terms, months_between, valid_period};
use crate::*;

macro_rules! struct_codec {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                $(out.put(&self.$field);)+
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Ok(Self { $($field: input.get()?,)+ })
            }
        }
    };
}

macro_rules! tagged {
    ($name:ident { $($tag:literal => $variant:ident $({ $($field:ident),+ })?),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                match self {
                    $(Self::$variant $({ $($field),+ })? => {
                        out.put(&($tag as u8));
                        $($(out.put($field);)+)?
                    })+
                }
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                match input.get::<u8>()? {
                    $($tag => Ok(Self::$variant $({ $($field: input.get()?),+ })?),)+
                    tag => Err(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(tag) }),
                }
            }
        }
    };
}

tagged!(Mode { 0 => Realism, 1 => Sandbox });
tagged!(Side { 0 => Proposer, 1 => Addressee });
tagged!(Term {
    0 => Recognize { side },
    1 => EstablishRelations,
    2 => Embassy { side },
    3 => TradeAgreement,
    4 => DropClaim { side, region },
});
tagged!(ProposalStatus {
    0 => Open,
    1 => Accepted,
    2 => Rejected,
    3 => Withdrawn,
    4 => Countered,
    5 => Expired,
});

struct_codec!(Relation {
    opinion,
    trust,
    relations,
    trade_agreement,
});
struct_codec!(Embassy { envoy, since });
struct_codec!(Dispute { regions, tension });
struct_codec!(Proposal {
    from,
    to,
    terms,
    negotiation,
    counters,
    created,
    status,
});

tagged!(DiplomacyCommand {
    0 => SetRecognition { by, target, recognized },
    1 => SeverRelations { by, partner },
    2 => OpenEmbassy { by, host, envoy },
    3 => CloseEmbassy { by, sender, host },
    4 => RaiseDispute { by, against, region },
    5 => Propose { by, to, terms, counters },
    6 => Respond { by, proposal, accept },
    7 => Withdraw { by, proposal },
    8 => AdvanceMonth { period },
});

tagged!(DiplomacyEvent {
    0 => RecognitionChanged { by, target, recognized },
    1 => RelationsChanged { a, b, established },
    2 => EmbassyChanged { sender, host, open },
    3 => OpinionChanged { a, b, opinion },
    4 => DisputeChanged { a, b, tension },
    5 => TradeAgreementChanged { a, b, active },
    6 => Proposed { proposal },
    7 => ProposalClosed { proposal, status },
    8 => MonthClosed { period },
    9 => MonthSkipped { period },
});

/// Highest tension a dispute over one region can reach (#286).
const SINGLE_CLAIM_MAX_TENSION: u8 = 80;

impl Encode for DiplomacyState {
    fn encode(&self, out: &mut Encoder) {
        out.put(&self.mode);
        out.put(&self.period);
        out.put(&self.next_proposal);
        out.put(&self.relations);
        out.put(&self.recognitions);
        out.put(&self.accreditations);
        out.put(&self.embassies);
        out.put(&self.disputes);
        out.put(&self.proposals);
    }
}

impl Decode for DiplomacyState {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let state = Self {
            mode: input.get()?,
            period: input.get()?,
            next_proposal: input.get()?,
            relations: input.get()?,
            recognitions: input.get()?,
            accreditations: input.get()?,
            embassies: input.get()?,
            disputes: input.get()?,
            proposals: input.get()?,
        };
        state.check().map_err(DecodeError::Invalid)?;
        Ok(state)
    }
}

impl DiplomacyState {
    /// Invariants of a decoded state: the same rules the commands enforce.
    fn check(&self) -> Result<(), &'static str> {
        if !valid_period(self.period) || self.next_proposal == 0 {
            return Err("diplomacy period or allocator");
        }
        for ((a, b), r) in &self.relations {
            if a >= b
                || check_pair(*a, *b).is_err()
                || !(-MAX_OPINION..=MAX_OPINION).contains(&r.opinion)
                || r.trust > MAX_TRUST
            {
                return Err("diplomacy relation");
            }
            if r.trade_agreement && self.treaty_check(*a, *b).is_err() {
                return Err("diplomacy trade agreement without treaty conditions");
            }
        }
        if self
            .recognitions
            .iter()
            .chain(&self.accreditations)
            .any(|(a, b)| check_pair(*a, *b).is_err())
        {
            return Err("diplomacy polity pair");
        }
        for &(sender, host) in &self.accreditations {
            if !self.relation(sender, host).relations
                || (self.mode == Mode::Realism && self.period.0 < EMBASSY_YEAR)
            {
                return Err("diplomacy accreditation");
            }
        }
        for (&(sender, host), e) in &self.embassies {
            if !self.accreditations.contains(&(sender, host))
                || !self.recognizes(host, sender)
                || !valid_period(e.since)
                || e.since > self.period
                // An embassy cannot predate its epoch in realism mode (#264).
                || (self.mode == Mode::Realism && e.since.0 < EMBASSY_YEAR)
            {
                return Err("diplomacy embassy");
            }
        }
        for (&(c, x), d) in &self.disputes {
            if check_pair(c, x).is_err()
                || d.regions.is_empty()
                || d.regions.len() > MAX_REGIONS
                || d.regions.contains(&0)
                || d.regions.windows(2).any(|w| w[0] >= w[1])
                || d.tension > MAX_TENSION
                // A single claim reaches at most 80: raising adds 25 (capped
                // at 100) per region, a waiver takes 20 (#286).
                || (d.regions.len() == 1 && d.tension > SINGLE_CLAIM_MAX_TENSION)
            {
                return Err("diplomacy dispute");
            }
        }
        for (&id, p) in &self.proposals {
            let root_ok = self
                .proposals
                .get(&p.negotiation)
                .is_some_and(|r| p.negotiation <= id && r.negotiation == p.negotiation);
            let counter_ok = p.counters.is_none_or(|c| {
                c < id
                    && self.proposals.get(&c).is_some_and(|o| {
                        o.from == p.to
                            && o.to == p.from
                            && o.negotiation == p.negotiation
                            && o.status == ProposalStatus::Countered
                            // A counter-offer cannot predate its original (#272)
                            // and answers it while it is still open (#283).
                            && o.created <= p.created
                            && months_between(o.created, p.created) < i64::from(PROPOSAL_MONTHS)
                    })
            });
            // A countered proposal has its counter-offer (#272).
            let counter_missing = p.status == ProposalStatus::Countered
                && !self
                    .proposals
                    .range((std::ops::Bound::Excluded(id), std::ops::Bound::Unbounded))
                    .any(|(_, q)| q.counters == Some(id));
            // An open proposal past its deadline would have expired at the
            // month close (#262).
            let expired = p.status == ProposalStatus::Open
                && months_between(p.created, self.period) >= i64::from(PROPOSAL_MONTHS);
            // An expired proposal reached its deadline at a month close (#279).
            let expired_early = p.status == ProposalStatus::Expired
                && months_between(p.created, self.period) < i64::from(PROPOSAL_MONTHS);
            // A countered proposal has exactly one counter-offer (#263).
            let duplicate_counter = p.counters.is_some_and(|c| {
                self.proposals
                    .range(..id)
                    .any(|(_, q)| q.counters == Some(c))
            });
            if id == 0
                || expired
                || expired_early
                || duplicate_counter
                || counter_missing
                || id >= self.next_proposal
                || check_pair(p.from, p.to).is_err()
                || check_terms(&p.terms).is_err()
                || !valid_period(p.created)
                || p.created > self.period
                || !root_ok
                || !counter_ok
                || (p.counters.is_none() && p.negotiation != id)
            {
                return Err("diplomacy proposal");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decodes(s: &DiplomacyState) -> bool {
        let bytes = s.to_canonical_bytes();
        DiplomacyState::decode(&mut Decoder::new(&bytes)).is_ok()
    }

    fn rejects(mutate: impl FnOnce(&mut DiplomacyState)) -> bool {
        let mut s = seed_fixture();
        mutate(&mut s);
        !decodes(&s)
    }

    #[test]
    fn seed_round_trips() {
        let s = seed_fixture();
        let bytes = s.to_canonical_bytes();
        let mut dec = Decoder::new(&bytes);
        assert_eq!(DiplomacyState::decode(&mut dec).unwrap(), s);
        dec.finish().unwrap();
    }

    #[test]
    fn invalid_states_are_rejected() {
        assert!(rejects(|s| s.next_proposal = 0));
        assert!(rejects(|s| {
            s.relations.get_mut(&(1, 2)).unwrap().opinion = 101;
        }));
        assert!(rejects(|s| {
            s.relations.get_mut(&(1, 2)).unwrap().trust = 101;
        }));
        // Trade agreement without mutual recognition.
        assert!(rejects(|s| {
            s.recognitions.remove(&(2, 1));
        }));
        // Embassy without the host's recognition or accreditation.
        assert!(rejects(|s| {
            s.accreditations.remove(&(1, 2));
        }));
        // Realism save moved before permanent embassies.
        assert!(rejects(|s| s.period = (1450, 1)));
        assert!(rejects(|s| {
            s.disputes.get_mut(&(3, 1)).unwrap().regions = vec![8, 7];
        }));
        assert!(rejects(|s| {
            s.proposals.get_mut(&3).unwrap().terms.clear();
        }));
        assert!(rejects(|s| {
            s.proposals.get_mut(&3).unwrap().from = 1;
        }));
        assert!(rejects(|s| {
            s.relations.insert((2, 2), Relation::default());
        }));
    }

    fn with_counters(s: &mut DiplomacyState, count: u32) {
        s.proposals.get_mut(&3).unwrap().status = ProposalStatus::Countered;
        let original = s.proposals[&3].clone();
        for id in 4..4 + count {
            s.proposals.insert(
                id,
                Proposal {
                    from: 1,
                    to: 3,
                    counters: Some(3),
                    status: ProposalStatus::Open,
                    ..original.clone()
                },
            );
        }
        s.next_proposal = 4 + count;
    }

    #[test]
    fn open_proposals_past_their_deadline_are_rejected() {
        // #262: the seed offer of January 1936 is still open in June ...
        let mut s = seed_fixture();
        s.period = (1936, 6);
        assert!(decodes(&s));
        // ... but would have expired at the close of June.
        assert!(rejects(|s| s.period = (1936, 7)));
        let mut closed = seed_fixture();
        closed.period = (1936, 7);
        closed.proposals.get_mut(&3).unwrap().status = ProposalStatus::Expired;
        assert!(decodes(&closed));
    }

    #[test]
    fn proposals_cannot_expire_before_their_deadline() {
        // #279: the seed offer of January 1936 expires at the close of June.
        for month in 1..=6 {
            assert!(rejects(|s| {
                s.period = (1936, month);
                s.proposals.get_mut(&3).unwrap().status = ProposalStatus::Expired;
            }));
        }
    }

    #[test]
    fn a_proposal_has_at_most_one_counter_offer() {
        // #263
        let mut one = seed_fixture();
        with_counters(&mut one, 1);
        assert!(decodes(&one));
        assert!(rejects(|s| with_counters(s, 2)));
    }

    #[test]
    fn counter_chains_must_be_possible() {
        // #272: a countered proposal without its counter-offer ...
        assert!(rejects(|s| {
            s.proposals.get_mut(&3).unwrap().status = ProposalStatus::Countered;
        }));
        // ... and a counter-offer dated before its original are rejected.
        let mut early = seed_fixture();
        early.period = (1936, 2);
        early.proposals.get_mut(&3).unwrap().created = (1936, 2);
        with_counters(&mut early, 1);
        early.proposals.get_mut(&4).unwrap().created = (1936, 1);
        assert!(!decodes(&early));
        early.proposals.get_mut(&4).unwrap().created = (1936, 2);
        assert!(decodes(&early));
    }

    #[test]
    fn a_single_claim_reaches_at_most_eighty() {
        // #286: one remaining region after waivers keeps at most 80.
        let mut s = seed_fixture();
        let key = *s.disputes.keys().next().unwrap();
        let d = s.disputes.get_mut(&key).unwrap();
        d.regions.truncate(1);
        d.tension = 80;
        assert!(decodes(&s));
        s.disputes.get_mut(&key).unwrap().tension = 81;
        assert!(!decodes(&s));
    }

    #[test]
    fn counter_offers_answer_open_proposals() {
        // #283: the January offer expires at the close of June; a July
        // counter-offer is impossible, a June one is fine.
        let mut late = seed_fixture();
        late.period = (1936, 7);
        with_counters(&mut late, 1);
        late.proposals.get_mut(&4).unwrap().created = (1936, 7);
        assert!(!decodes(&late));
        late.proposals.get_mut(&4).unwrap().created = (1936, 6);
        assert!(decodes(&late));
    }

    #[test]
    fn realism_embassies_cannot_predate_their_epoch() {
        // #264
        assert!(rejects(|s| {
            s.embassies.get_mut(&(1, 2)).unwrap().since = (1499, 12);
        }));
        let mut sandbox = seed_fixture();
        sandbox.mode = Mode::Sandbox;
        sandbox.embassies.get_mut(&(1, 2)).unwrap().since = (1499, 12);
        assert!(decodes(&sandbox));
    }
}
