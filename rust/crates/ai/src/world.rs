//! World state, the shared command path and the agents' decisions.

use std::collections::{BTreeMap, BTreeSet};

use kod_budget::{
    AccountKind, BudgetCommand, BudgetState, Category, FiscalDate, Money, TaxKind, TaxRule,
};
use kod_core::CommandError;
use kod_diplomacy::{DiplomacyCommand, DiplomacyState, Proposal, ProposalStatus, Side, Term};

use crate::*;

pub(crate) fn invalid(what: &str) -> CommandError {
    CommandError::InvalidArgument(what.to_owned())
}

pub(crate) fn conflict(what: &str) -> CommandError {
    CommandError::Conflict(what.to_owned())
}

pub(crate) fn valid_period((year, month): Period) -> bool {
    (1..=12).contains(&month) && kod_budget::YEAR_RANGE.contains(&year)
}

pub(crate) fn next_period((year, month): Period) -> Option<Period> {
    let next = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    valid_period(next).then_some(next)
}

pub(crate) fn months_between(from: Period, to: Period) -> i64 {
    (i64::from(to.0) * 12 + i64::from(to.1)) - (i64::from(from.0) * 12 + i64::from(from.1))
}

fn first_day((year, month): Period) -> FiscalDate {
    FiscalDate {
        year,
        month,
        day: 1,
    }
}

fn budget_mode(mode: Mode) -> kod_budget::Mode {
    match mode {
        Mode::Realism => kod_budget::Mode::Realism,
        Mode::Sandbox => kod_budget::Mode::Sandbox,
    }
}

/// Share of the output that forms each tax base (basis points).
const BASE_SHARES: [(TaxKind, i64); 3] = [
    (TaxKind::Income, 4_000),
    (TaxKind::Consumption, 4_000),
    (TaxKind::Land, 2_000),
];

/// Opening tax rates (basis points).
const OPENING_RATES: [(TaxKind, u16); 3] = [
    (TaxKind::Income, 1_000),
    (TaxKind::Consumption, 1_000),
    (TaxKind::Land, 500),
];

fn bp(amount: Money, basis_points: i64) -> Money {
    i64::try_from(i128::from(amount) * i128::from(basis_points) / 10_000).unwrap_or(Money::MAX)
}

fn clamp_u8(v: i64) -> u8 {
    u8::try_from(v.clamp(0, 100)).unwrap_or(100)
}

/// A candidate action of an agent.
#[derive(Debug, Clone)]
struct Candidate {
    action: ActionKind,
    target: PolityRef,
    flag: bool,
    score: UtilityScore,
    commands: Vec<PolityCommand>,
}

impl AiWorld {
    /// Empty world (no polities) at the given month.
    pub fn new(mode: Mode, period: Period) -> Result<Self, CommandError> {
        if !valid_period(period) || next_period(period).is_none() {
            return Err(invalid("period"));
        }
        let mut budget = BudgetState::new();
        budget.mode = budget_mode(mode);
        Ok(Self {
            mode,
            period,
            budget,
            diplomacy: DiplomacyState::new(mode, period)?,
            agents: BTreeMap::new(),
            knowledge: BTreeMap::new(),
            economy: BTreeMap::new(),
            plans: BTreeMap::new(),
            log: Vec::new(),
            months: 0,
        })
    }

    /// Adds a polity with its treasury, opening taxes, economy and contacts
    /// (setup, before the first month close). The AI takes its first fiscal
    /// turn at once when it controls the polity.
    pub fn add_polity(
        &mut self,
        polity: PolityRef,
        agent: Agent,
        output: Money,
    ) -> Result<(), CommandError> {
        if self.months > 0 {
            return Err(conflict("polities are set up before the first month close"));
        }
        if polity == 0 || self.agents.contains_key(&polity) {
            return Err(conflict("polity already added"));
        }
        if self.agents.len() >= MAX_AGENTS {
            return Err(conflict("too many agents"));
        }
        if !agent.traits.is_valid()
            || !(1..=MAX_DECISIONS).contains(&agent.decisions)
            || agent.contacts.contains(&polity)
            || agent.contacts.contains(&0)
        {
            return Err(invalid("agent"));
        }
        // Contacts must exist, so every set-up world saves and loads; later
        // polities join through `add_contacts` (#302).
        if agent.contacts.iter().any(|c| !self.agents.contains_key(c)) {
            return Err(CommandError::UnknownTarget("contact".to_owned()));
        }
        if !(1..=kod_budget::MAX_AMOUNT / 1_000).contains(&output) {
            return Err(invalid("output"));
        }
        let date = first_day(self.period);
        let mut b = self.budget.clone();
        b.execute(&BudgetCommand::OpenTreasury {
            polity,
            currency: CURRENCY,
            opening: output / 10,
            date,
        })?;
        for (kind, rate) in OPENING_RATES {
            if self.mode == Mode::Realism && date.year < kind.since() {
                continue;
            }
            b.execute(&BudgetCommand::SetTaxRule {
                polity,
                kind,
                brackets: TaxRule::flat(rate).brackets,
                date,
            })?;
        }
        for (kind, share) in BASE_SHARES {
            b.execute(&BudgetCommand::SetTaxBase {
                polity,
                kind,
                year: date.year,
                base: bp(output, share),
            })?;
        }
        self.budget = b;
        self.economy.insert(
            polity,
            Economy {
                output,
                growth_bp: 0,
            },
        );
        let ai = agent.control == Control::Ai;
        self.agents.insert(polity, agent);
        self.knowledge.insert(polity, Knowledge::default());
        if ai {
            let mut events = Vec::new();
            self.fiscal_turn(polity, &mut events);
        } else {
            self.observe_fiscal(polity, false);
            self.observe(polity);
        }
        Ok(())
    }

    /// Setup: adds known `contacts` to an added polity (before the first
    /// month close). The agent observes them at once.
    pub fn add_contacts(
        &mut self,
        polity: PolityRef,
        contacts: &BTreeSet<PolityRef>,
    ) -> Result<(), CommandError> {
        if self.months > 0 {
            return Err(conflict("contacts are set up before the first month close"));
        }
        if !self.agents.contains_key(&polity) {
            return Err(CommandError::UnknownTarget(format!("polity {polity}")));
        }
        if contacts.contains(&polity) || contacts.iter().any(|c| !self.agents.contains_key(c)) {
            return Err(invalid("contacts"));
        }
        self.agents
            .get_mut(&polity)
            .expect("checked")
            .contacts
            .extend(contacts.iter().copied());
        self.observe(polity);
        Ok(())
    }

    /// Rule mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Open month.
    pub fn period(&self) -> Period {
        self.period
    }

    /// Months closed since the start.
    pub fn months(&self) -> u32 {
        self.months
    }

    /// Public finances.
    pub fn budget(&self) -> &BudgetState {
        &self.budget
    }

    /// Diplomacy.
    pub fn diplomacy(&self) -> &DiplomacyState {
        &self.diplomacy
    }

    /// Agents.
    pub fn agents(&self) -> &BTreeMap<PolityRef, Agent> {
        &self.agents
    }

    /// Knowledge of an agent.
    pub fn knowledge(&self, polity: PolityRef) -> Option<&Knowledge> {
        self.knowledge.get(&polity)
    }

    /// Economy of a polity.
    pub fn economy(&self, polity: PolityRef) -> Option<&Economy> {
        self.economy.get(&polity)
    }

    /// Plan of an agent.
    pub fn plan(&self, polity: PolityRef) -> Option<&Plan> {
        self.plans.get(&polity)
    }

    /// Simulation log, oldest first.
    pub fn log(&self) -> &[Decision] {
        &self.log
    }

    /// Polity whose command this is, if a polity may issue it through
    /// [`AiCommand::Act`]. Treasury setup, tax bases (host input), manual
    /// bookings, reversals, mode switches and the month close are not
    /// polity actions.
    pub fn acting_polity(&self, c: &PolityCommand) -> Option<PolityRef> {
        use BudgetCommand as B;
        use DiplomacyCommand as D;
        match c {
            PolityCommand::Budget(b) => match b {
                B::SetTaxRule { polity, .. }
                | B::CollectTaxes { polity, .. }
                | B::PlanBudget { polity, .. }
                | B::ReleaseBudget { polity, .. }
                | B::Spend { polity, .. }
                | B::IssueBond { polity, .. }
                | B::ServiceDebt { polity, .. } => Some(*polity),
                B::Repay { bond, .. }
                | B::PayArrears { bond, .. }
                | B::Restructure { bond, .. } => self.budget.bonds.get(bond).map(|b| b.polity),
                B::OpenTreasury { .. }
                | B::SetTaxBase { .. }
                | B::Book { .. }
                | B::Reverse { .. }
                | B::SetMode { .. } => None,
            },
            PolityCommand::Diplomacy(d) => match d {
                D::SetRecognition { by, .. }
                | D::SeverRelations { by, .. }
                | D::OpenEmbassy { by, .. }
                | D::CloseEmbassy { by, .. }
                | D::RaiseDispute { by, .. }
                | D::Propose { by, .. }
                | D::Respond { by, .. }
                | D::Withdraw { by, .. } => Some(*by),
                D::AdvanceMonth { .. } => None,
            },
        }
    }

    /// Date of a budget command, if it has one.
    fn budget_date(c: &BudgetCommand) -> Option<FiscalDate> {
        use BudgetCommand as B;
        match c {
            B::SetTaxRule { date, .. }
            | B::CollectTaxes { date, .. }
            | B::Spend { date, .. }
            | B::IssueBond { date, .. }
            | B::ServiceDebt { date, .. }
            | B::Repay { date, .. }
            | B::PayArrears { date, .. }
            | B::Restructure { date, .. } => Some(*date),
            _ => None,
        }
    }

    /// The shared check of a polity's command (players and AI alike).
    fn check_act(&self, polity: PolityRef, c: &PolityCommand) -> Result<(), CommandError> {
        if !self.agents.contains_key(&polity) {
            return Err(CommandError::UnknownTarget(format!("polity {polity}")));
        }
        if self.acting_polity(c) != Some(polity) {
            return Err(CommandError::Unauthorized);
        }
        match c {
            PolityCommand::Budget(b) => {
                if let Some(d) = Self::budget_date(b)
                    && (d.year, d.month) != self.period
                {
                    return Err(conflict("budget commands are dated in the open month"));
                }
                if let BudgetCommand::PlanBudget { currency, .. }
                | BudgetCommand::ReleaseBudget { currency, .. } = b
                    && *currency != CURRENCY
                {
                    return Err(invalid("currency"));
                }
                self.budget.validate(b)
            }
            PolityCommand::Diplomacy(d) => {
                // The diplomacy core accepts any polity id; in the AI world
                // every addressed state must exist (#307).
                if let Some(t) = self
                    .parties(d)
                    .into_iter()
                    .find(|p| !self.agents.contains_key(p))
                {
                    return Err(CommandError::UnknownTarget(format!("state {t}")));
                }
                self.diplomacy.validate(d)
            }
        }
    }

    /// States a diplomacy command addresses besides its actor (for a
    /// response or withdrawal: both sides of the proposal).
    fn parties(&self, d: &DiplomacyCommand) -> Vec<PolityRef> {
        match d {
            DiplomacyCommand::SetRecognition { target, .. } => vec![*target],
            DiplomacyCommand::SeverRelations { partner, .. } => vec![*partner],
            DiplomacyCommand::OpenEmbassy { host, .. } => vec![*host],
            DiplomacyCommand::CloseEmbassy { sender, host, .. } => vec![*sender, *host],
            DiplomacyCommand::RaiseDispute { against, .. } => vec![*against],
            DiplomacyCommand::Propose { to, .. } => vec![*to],
            DiplomacyCommand::Respond { proposal, .. }
            | DiplomacyCommand::Withdraw { proposal, .. } => self
                .diplomacy
                .proposals()
                .get(proposal)
                .map(|p| vec![p.from, p.to])
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Applies a checked polity command.
    fn apply_act(&mut self, c: &PolityCommand, events: &mut Vec<AiEvent>) {
        match c {
            PolityCommand::Budget(b) => {
                events.extend(self.budget.apply(b).into_iter().map(AiEvent::Budget));
            }
            PolityCommand::Diplomacy(d) => {
                let out = self.diplomacy.execute(d).expect("checked");
                events.extend(out.into_iter().map(AiEvent::Diplomacy));
            }
        }
    }

    /// The shared command path: check, then apply.
    fn act(
        &mut self,
        polity: PolityRef,
        c: &PolityCommand,
        events: &mut Vec<AiEvent>,
    ) -> Result<(), CommandError> {
        self.check_act(polity, c)?;
        self.apply_act(c, events);
        Ok(())
    }

    /// Validates a command.
    pub fn validate(&self, c: &AiCommand) -> Result<(), CommandError> {
        match c {
            AiCommand::Act { polity, command } => {
                let agent = self
                    .agents
                    .get(polity)
                    .ok_or_else(|| CommandError::UnknownTarget(format!("polity {polity}")))?;
                if agent.control != Control::Player {
                    return Err(CommandError::Unauthorized);
                }
                self.check_act(*polity, command)
            }
            AiCommand::SetControl { polity, .. } => self
                .agents
                .get(polity)
                .map(|_| ())
                .ok_or_else(|| CommandError::UnknownTarget(format!("polity {polity}"))),
            AiCommand::SetTraits { polity, traits } => {
                if !traits.is_valid() {
                    return Err(invalid("traits are 0 to 100"));
                }
                self.sandbox_agent(*polity)
            }
            AiCommand::SetDecisionBudget { polity, decisions } => {
                if !(1..=MAX_DECISIONS).contains(decisions) {
                    return Err(invalid("decision budget 1 to 8"));
                }
                self.sandbox_agent(*polity)
            }
            AiCommand::AdvanceMonth { period } => {
                if *period != self.period {
                    return Err(conflict("period is not the open month"));
                }
                // Every reachable month keeps a successor, so a saved world
                // always loads again (#292).
                next_period(*period)
                    .and_then(next_period)
                    .ok_or_else(|| invalid("period: last supported month"))?;
                Ok(())
            }
        }
    }

    fn sandbox_agent(&self, polity: PolityRef) -> Result<(), CommandError> {
        if !self.agents.contains_key(&polity) {
            return Err(CommandError::UnknownTarget(format!("polity {polity}")));
        }
        if self.mode != Mode::Sandbox {
            return Err(conflict("agent settings only in sandbox mode"));
        }
        Ok(())
    }

    /// Validates and applies a command outside the kernel.
    pub fn execute(&mut self, c: &AiCommand) -> Result<Vec<AiEvent>, CommandError> {
        self.validate(c)?;
        let mut events = Vec::new();
        self.apply(c, &mut events);
        Ok(events)
    }

    /// Applies a validated command.
    pub(crate) fn apply(&mut self, c: &AiCommand, events: &mut Vec<AiEvent>) {
        match c {
            AiCommand::Act { polity, command } => {
                // The other side of a diplomacy command learns the new
                // relation at once, like the actor (#316).
                let parties = match command {
                    PolityCommand::Diplomacy(d) => self.parties(d),
                    PolityCommand::Budget(_) => Vec::new(),
                };
                self.apply_act(command, events);
                if matches!(command, PolityCommand::Budget(_)) {
                    self.observe_fiscal(*polity, false);
                    self.sync_plan(*polity);
                }
                self.observe(*polity);
                for p in parties {
                    if p != *polity && self.agents.contains_key(&p) {
                        self.observe(p);
                    }
                }
            }
            AiCommand::SetControl { polity, control } => {
                self.agents.get_mut(polity).expect("validated").control = *control;
                events.push(AiEvent::ControlChanged {
                    polity: *polity,
                    control: *control,
                });
            }
            AiCommand::SetTraits { polity, traits } => {
                self.agents.get_mut(polity).expect("validated").traits = *traits;
                self.observe(*polity);
                events.push(AiEvent::AgentChanged { polity: *polity });
            }
            AiCommand::SetDecisionBudget { polity, decisions } => {
                self.agents.get_mut(polity).expect("validated").decisions = *decisions;
                events.push(AiEvent::AgentChanged { polity: *polity });
            }
            AiCommand::AdvanceMonth { period } => self.close_month(*period, events),
        }
    }

    fn ai_polities(&self) -> Vec<PolityRef> {
        self.agents
            .iter()
            .filter(|(_, a)| a.control == Control::Ai)
            .map(|(p, _)| *p)
            .collect()
    }

    fn close_month(&mut self, period: Period, events: &mut Vec<AiEvent>) {
        for polity in self.ai_polities() {
            self.diplomatic_turn(polity, events);
        }
        let out = self
            .diplomacy
            .execute(&DiplomacyCommand::AdvanceMonth { period })
            .expect("the diplomacy month follows the world month");
        events.extend(out.into_iter().map(AiEvent::Diplomacy));
        let next = next_period(period).expect("validated");
        self.period = next;
        self.months += 1;
        if next.1 == 1 {
            self.close_year(period.0, events);
            for polity in self.agents.keys().copied().collect::<Vec<_>>() {
                if self.agents[&polity].control == Control::Ai {
                    self.fiscal_turn(polity, events);
                } else {
                    self.observe_fiscal(polity, true);
                    self.sync_plan(polity);
                }
            }
        }
        for polity in self.agents.keys().copied().collect::<Vec<_>>() {
            self.observe(polity);
        }
        events.push(AiEvent::MonthClosed { period });
    }

    /// Host economy: next year's output and tax bases.
    fn close_year(&mut self, year: i32, events: &mut Vec<AiEvent>) {
        let polities: Vec<PolityRef> = self.economy.keys().copied().collect();
        for polity in &polities {
            let e = self.economy[polity];
            let flow = |c| {
                self.budget
                    .flow(*polity, CURRENCY, AccountKind::Expense(c), year)
                    .max(0)
            };
            let share = |amount: Money| {
                i64::try_from(i128::from(amount) * 10_000 / i128::from(e.output.max(1)))
                    .unwrap_or(i64::MAX)
            };
            // Saturating: extreme sandbox spending must not overflow (#291).
            let infrastructure = share(flow(Category::Infrastructure)).saturating_mul(2) / 3;
            let education = share(flow(Category::Education)) / 3;
            let military = share(flow(Category::Military)) / 10;
            let trade: i64 = polities
                .iter()
                .filter(|q| *q != polity)
                .map(|q| i64::from(self.diplomacy.trade_factor(*polity, *q)))
                .filter(|f| *f > 0)
                .map(|f| (f - 1_000) / 20)
                .sum();
            let growth = 150 + infrastructure.min(250) + education.min(100) - military.min(200)
                + trade.clamp(-150, 150);
            let growth = growth.clamp(-500, 800);
            let output = (e.output + bp(e.output, growth)).clamp(1, kod_budget::MAX_AMOUNT / 1_000);
            self.economy.insert(
                *polity,
                Economy {
                    output,
                    growth_bp: i32::try_from(growth).unwrap_or(0),
                },
            );
            for (kind, share) in BASE_SHARES {
                let c = BudgetCommand::SetTaxBase {
                    polity: *polity,
                    kind,
                    year: year + 1,
                    base: bp(output, share),
                };
                if let Ok(out) = self.budget.execute(&c) {
                    events.extend(out.into_iter().map(AiEvent::Budget));
                }
            }
        }
    }

    /// Updates what an agent knows: its treasury, its contacts and the offers
    /// it sent or received (an open or accepted offer to or from an unknown
    /// polity makes a contact, #319, #325).
    pub(crate) fn observe(&mut self, polity: PolityRef) {
        let Some(agent) = self.agents.get(&polity) else {
            return;
        };
        let mut contacts = agent.contacts.clone();
        for p in self.diplomacy.proposals().values() {
            // Open and accepted offers connect both sides (#319, #325).
            if !matches!(p.status, ProposalStatus::Open | ProposalStatus::Accepted) {
                continue;
            }
            if p.to == polity && self.agents.contains_key(&p.from) {
                contacts.insert(p.from);
            }
            if p.from == polity && self.agents.contains_key(&p.to) {
                contacts.insert(p.to);
            }
        }
        let observed: BTreeMap<PolityRef, Observation> = contacts
            .iter()
            .map(|q| {
                let r = self.diplomacy.relation(polity, *q);
                (
                    *q,
                    Observation {
                        opinion: r.opinion,
                        trust: r.trust,
                        relations: r.relations,
                        recognizes: self.diplomacy.recognizes(polity, *q),
                        recognized_by: self.diplomacy.recognizes(*q, polity),
                        trade_agreement: r.trade_agreement,
                        trade_factor: self.diplomacy.trade_factor(polity, *q),
                        treaty_possible: self.diplomacy.treaty_check(polity, *q).is_ok(),
                        tension: self.diplomacy.tension(polity, *q),
                    },
                )
            })
            .collect();
        let traits = agent.traits;
        self.agents.get_mut(&polity).expect("listed").contacts = contacts;
        let k = self.knowledge.entry(polity).or_default();
        k.observed = observed;
        k.priorities = priorities(&traits, &k.fiscal, &k.observed);
    }

    /// Updates what an agent knows about its own treasury. The agent reads
    /// its books on its fiscal turn (and after its own budget actions); in
    /// between it plans with that knowledge. `year_end` also reads last
    /// year's revenue and spending.
    pub(crate) fn observe_fiscal(&mut self, polity: PolityRef, year_end: bool) {
        let Some(traits) = self.agents.get(&polity).map(|a| a.traits) else {
            return;
        };
        let mut fiscal = self
            .knowledge
            .get(&polity)
            .map(|k| k.fiscal)
            .unwrap_or_default();
        fiscal.cash = self.budget.cash(polity, CURRENCY);
        fiscal.debt = -self.budget.balance(polity, CURRENCY, AccountKind::Debt);
        fiscal.arrears = -self.budget.balance(polity, CURRENCY, AccountKind::Arrears);
        fiscal.output = self.economy.get(&polity).map_or(0, |e| e.output);
        if year_end {
            let year = self.period.0 - 1;
            // Taxes of last year's tax year, whenever they were booked (#288, #298).
            fiscal.revenue = self.tax_revenue(polity, year);
            fiscal.spending = Category::ALL
                .iter()
                .map(|c| {
                    self.budget
                        .flow(polity, CURRENCY, AccountKind::Expense(*c), year)
                })
                .sum();
        }
        let k = self.knowledge.entry(polity).or_default();
        k.fiscal = fiscal;
        k.priorities = priorities(&traits, &k.fiscal, &k.observed);
    }

    /// Taxes due for `year` from its bases and the current rules, at the
    /// enforcement rate the fiscal turn collects with, rounded per tax kind
    /// like the collection (#300).
    fn expected_revenue(&self, polity: PolityRef, year: i32) -> Money {
        let due: i128 = TaxKind::ALL
            .iter()
            .filter_map(|kind| {
                let rule = self.budget.rules.get(&(polity, *kind))?;
                let base = self.budget.bases.get(&((polity, *kind), year))?;
                Some(i128::from(rule.due(*base)) * i128::from(ENFORCEMENT) / 100)
            })
            .sum();
        i64::try_from(due).unwrap_or(Money::MAX)
    }

    /// Taxes collected for tax `year` (net of reversals), whatever year
    /// they were booked in.
    fn tax_revenue(&self, polity: PolityRef, year: i32) -> Money {
        let memo = format!("Steuern {year}");
        let ids: BTreeSet<kod_budget::EntryId> = self
            .budget
            .entries(polity, CURRENCY)
            .filter(|e| e.source == kod_budget::EntrySource::Tax && e.memo == memo)
            .map(|e| e.id)
            .collect();
        let net: i128 = self
            .budget
            .entries(polity, CURRENCY)
            .filter(|e| ids.contains(&e.id) || e.reverses.is_some_and(|r| ids.contains(&r)))
            .map(|e| {
                TaxKind::ALL
                    .iter()
                    .map(|k| -e.net(AccountKind::Tax(*k)))
                    .sum::<i128>()
            })
            .sum();
        i64::try_from(net).unwrap_or(if net < 0 { Money::MIN } else { Money::MAX })
    }

    /// The plan in view mirrors the budget the core holds for the open year
    /// (#290, #301).
    /// Test hook: removes `contact` from what `polity` knows, as worlds
    /// saved before #319 could hold it.
    #[doc(hidden)]
    pub fn forget_contact_for_test(&mut self, polity: PolityRef, contact: PolityRef) {
        if let Some(a) = self.agents.get_mut(&polity) {
            a.contacts.remove(&contact);
        }
        if let Some(k) = self.knowledge.get_mut(&polity) {
            k.observed.remove(&contact);
        }
    }

    /// Brings derived data up to date after loading an older save: every
    /// plan follows the budget of the open year and every agent observes
    /// anew. A no-op for states written by this version.
    pub(crate) fn refresh(&mut self) {
        let polities: Vec<PolityRef> = self.agents.keys().copied().collect();
        for p in polities {
            self.sync_plan(p);
            self.observe(p);
        }
    }

    pub(crate) fn sync_plan(&mut self, polity: PolityRef) {
        let year = self.period.0;
        if let Some(b) = self.budget.budgets.get(&((polity, CURRENCY), year)) {
            self.plans.insert(
                polity,
                Plan {
                    year,
                    spending: b.spending.clone(),
                    borrowing: b.borrowing,
                },
            );
        } else {
            self.plans.remove(&polity);
        }
    }

    fn record(&mut self, d: Decision, events: &mut Vec<AiEvent>) {
        if self.log.len() >= LOG_CAPACITY {
            self.log.remove(0);
        }
        self.log.push(d.clone());
        events.push(AiEvent::Decided(d));
    }

    /// True when every command of `c` would change nothing any more: a
    /// recognition already in the wanted state, an offer whose terms are
    /// all recognitions granted meanwhile, or an acceptance an earlier
    /// decision of this turn made impossible.
    fn fulfilled(&self, c: &Candidate) -> bool {
        !c.commands.is_empty()
            && c.commands.iter().all(|cmd| match cmd {
                PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
                    by,
                    target,
                    recognized,
                }) => self.diplomacy.recognizes(*by, *target) == *recognized,
                PolityCommand::Diplomacy(DiplomacyCommand::Propose { by, to, terms, .. }) => {
                    self.terms_fulfilled(*by, *to, terms)
                }
                // An acceptance an earlier decision made impossible (#348) or
                // pointless: all its terms are recognitions granted meanwhile
                // (#357).
                PolityCommand::Diplomacy(
                    respond @ DiplomacyCommand::Respond {
                        accept: true,
                        proposal,
                        ..
                    },
                ) => {
                    self.diplomacy.validate(respond).is_err()
                        || self
                            .diplomacy
                            .proposals()
                            .get(proposal)
                            .is_some_and(|p| self.terms_fulfilled(p.from, p.to, &p.terms))
                }
                _ => false,
            })
    }

    /// True when every term of an offer from `by` to `to` is a recognition
    /// that already exists.
    fn terms_fulfilled(&self, by: PolityRef, to: PolityRef, terms: &[Term]) -> bool {
        terms.iter().all(|t| self.term_fulfilled(by, to, *t))
    }

    /// True when `term` is a recognition that already exists.
    fn term_fulfilled(&self, by: PolityRef, to: PolityRef, term: Term) -> bool {
        match term {
            Term::Recognize {
                side: Side::Proposer,
            } => self.diplomacy.recognizes(by, to),
            Term::Recognize {
                side: Side::Addressee,
            } => self.diplomacy.recognizes(to, by),
            _ => false,
        }
    }

    /// Value of an offer to `polity`; recognitions that already exist add
    /// nothing (#360).
    fn offer_value_now(&self, polity: PolityRef, p: &Proposal) -> Option<(i32, Goal)> {
        let agent = self.agents.get(&polity)?;
        let o = self.knowledge.get(&polity)?.observed.get(&p.from)?;
        let open: Vec<Term> = p
            .terms
            .iter()
            .copied()
            .filter(|t| !self.term_fulfilled(p.from, p.to, *t))
            .collect();
        Some(offer_value(&agent.traits, o, &open))
    }

    /// Re-judges a planned answer on the current state (#360).
    fn rejudge(&self, polity: PolityRef, c: &mut Candidate) {
        // An own diplomatic initiative follows the priority the agent has
        // now; an earlier decision may have lowered it (#371).
        if matches!(
            c.action,
            ActionKind::Recognize | ActionKind::OfferRelations | ActionKind::OfferTrade
        ) {
            if let Some(k) = self.knowledge.get(&polity) {
                c.score.priority = k.priorities[c.score.goal.index()];
                // The conditions it was planned under must still hold; else
                // it drops out (#373).
                let holds = k.observed.get(&c.target).is_some_and(|o| match c.action {
                    ActionKind::Recognize => !o.recognizes && o.opinion >= 0,
                    ActionKind::OfferRelations => !o.relations,
                    _ => o.relations && o.treaty_possible && !o.trade_agreement,
                });
                if !holds {
                    c.score.priority = 0;
                }
            }
            return;
        }
        if c.action != ActionKind::Respond {
            return;
        }
        let Some(PolityCommand::Diplomacy(DiplomacyCommand::Respond {
            proposal, accept, ..
        })) = c.commands.first_mut()
        else {
            return;
        };
        let Some(p) = self.diplomacy.proposals().get(proposal) else {
            return;
        };
        if p.status != ProposalStatus::Open {
            return;
        }
        // An offer whose terms all exist already is accepted to close it,
        // whatever the opinion (#363).
        let fulfilled = self.terms_fulfilled(p.from, p.to, &p.terms);
        if let Some((value, goal)) = self.offer_value_now(polity, p) {
            *accept = fulfilled || value >= 0;
            c.flag = *accept;
            // The explanation shows the value judged now (#364).
            c.score.goal = goal;
            if let Some(k) = self.knowledge.get(&polity) {
                c.score.priority = k.priorities[goal.index()].max(50);
            }
            c.score.fit = clamp_u8(i64::from(value.unsigned_abs()) + 50);
        }
    }

    /// An acceptance whose terms all exist already: it only closes the
    /// offer (#359).
    fn moot(&self, c: &Candidate) -> bool {
        matches!(c.commands.as_slice(), [PolityCommand::Diplomacy(
            respond @ DiplomacyCommand::Respond {
                accept: true,
                proposal,
                ..
            },
        )] if self.diplomacy.validate(respond).is_ok()
            && self
                .diplomacy
                .proposals()
                .get(proposal)
                .is_some_and(|p| self.terms_fulfilled(p.from, p.to, &p.terms)))
    }

    /// Runs the commands of a candidate through the shared path and logs it.
    fn carry_out(&mut self, polity: PolityRef, c: Candidate, events: &mut Vec<AiEvent>) {
        let mut error = 0;
        let mut commands = 0u8;
        for cmd in &c.commands {
            commands = commands.saturating_add(1);
            // An offer prepared before an earlier decision of this turn drops
            // recognitions granted meanwhile; they cannot be offered again
            // (#338, #342).
            let current;
            let cmd = match cmd {
                PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                    by,
                    to,
                    terms,
                    counters,
                }) => {
                    let open: Vec<Term> = terms
                        .iter()
                        .copied()
                        .filter(|t| match *t {
                            Term::Recognize {
                                side: Side::Proposer,
                            } => !self.diplomacy.recognizes(*by, *to),
                            Term::Recognize {
                                side: Side::Addressee,
                            } => !self.diplomacy.recognizes(*to, *by),
                            _ => true,
                        })
                        .collect();
                    if open.is_empty() {
                        continue;
                    }
                    current = PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                        by: *by,
                        to: *to,
                        terms: open,
                        counters: *counters,
                    });
                    &current
                }
                other => other,
            };
            if let Err(e) = self.act(polity, cmd, events) {
                error = e.code();
                break;
            }
        }
        if let Some(k) = self.knowledge.get_mut(&polity)
            && matches!(
                c.action,
                ActionKind::OfferRelations | ActionKind::OfferTrade
            )
        {
            k.last_offer.insert(c.target, self.period);
        }
        let d = Decision {
            period: self.period,
            polity,
            action: c.action,
            target: c.target,
            flag: c.flag,
            score: c.score,
            outcome: if error == 0 {
                Outcome::Executed
            } else {
                Outcome::Rejected
            },
            error,
            commands,
        };
        let fiscal = matches!(
            c.action,
            ActionKind::Budget | ActionKind::Reform | ActionKind::PayArrears
        );
        self.record(d, events);
        if fiscal {
            self.observe_fiscal(polity, false);
        }
        self.observe(polity);
    }

    /// Picks the best candidates within the decision budget (ties by action
    /// and target) and carries them out.
    fn decide(
        &mut self,
        polity: PolityRef,
        candidates: Vec<Candidate>,
        budget: u8,
        events: &mut Vec<AiEvent>,
    ) {
        // Before every decision all open candidates are judged again on the
        // current state and ranked anew (#360, #368): an earlier decision of
        // this turn may make one possible, pointless or more valuable.
        let rank = |a: &Candidate, b: &Candidate| {
            b.score
                .total()
                .cmp(&a.score.total())
                .then(a.action.cmp(&b.action))
                .then(a.target.cmp(&b.target))
        };
        let mut pool = candidates;
        let mut left = budget;
        loop {
            for c in &mut pool {
                self.rejudge(polity, c);
            }
            // An offer whose terms all exist already is accepted to close it,
            // without using a decision, even once the budget is spent (#359,
            // #362, #363).
            if let Some(i) = pool.iter().position(|c| self.moot(c)) {
                let c = pool.remove(i);
                self.carry_out(polity, c, events);
                continue;
            }
            if left == 0 {
                break;
            }
            // A decision fulfilled by an earlier one of this turn (e.g. a
            // recognition granted by accepting an offer) or not possible yet
            // waits and uses no decision (#346, #354).
            let best = pool
                .iter()
                .enumerate()
                .filter(|(_, c)| c.score.total() > 0 && !self.fulfilled(c))
                .min_by(|(_, a), (_, b)| rank(a, b))
                .map(|(i, _)| i);
            let Some(i) = best else {
                break;
            };
            left -= 1;
            let c = pool.remove(i);
            self.carry_out(polity, c, events);
        }
    }

    /// Fiscal turn on 1 January: the budget decision first, then reform and
    /// arrears within the rest of the decision budget.
    pub(crate) fn fiscal_turn(&mut self, polity: PolityRef, events: &mut Vec<AiEvent>) {
        self.observe(polity);
        let Some(agent) = self.agents.get(&polity).cloned() else {
            return;
        };
        let date = first_day(self.period);
        let year = date.year;
        let mut prep = Vec::new();
        if self
            .budget
            .bases
            .keys()
            .any(|((p, _), y)| *p == polity && *y == year - 1)
            && !self
                .budget
                .collected
                .contains(&((polity, CURRENCY), year - 1))
        {
            prep.push(PolityCommand::Budget(BudgetCommand::CollectTaxes {
                polity,
                currency: CURRENCY,
                year: year - 1,
                enforcement: ENFORCEMENT,
                date,
            }));
        }
        prep.push(PolityCommand::Budget(BudgetCommand::ServiceDebt {
            polity,
            currency: CURRENCY,
            date,
        }));
        // Collection and debt service come first: the plan uses the cash they leave.
        let mut errors = 0;
        let mut count = 0u8;
        for c in &prep {
            count += 1;
            if let Err(e) = self.act(polity, c, events)
                && errors == 0
            {
                errors = e.code();
            }
        }
        // The year-end review follows the collection, so it shows the taxes
        // just collected for last year (#288).
        self.observe_fiscal(polity, true);
        let k = self.knowledge[&polity].clone();
        // The plan rests on the taxes expected for this year (#289).
        let expected = self.expected_revenue(polity, year);
        let plan = plan_budget(
            &agent.traits,
            &k,
            expected,
            self.budget.debt_service(polity, CURRENCY, year),
        );
        let mut cmds = vec![PolityCommand::Budget(BudgetCommand::PlanBudget {
            polity,
            currency: CURRENCY,
            year,
            spending: plan.spending.clone(),
            revenue: expected,
            borrowing: plan.borrowing,
        })];
        cmds.push(PolityCommand::Budget(BudgetCommand::ReleaseBudget {
            polity,
            currency: CURRENCY,
            year,
        }));
        if plan.borrowing > 0 {
            cmds.push(PolityCommand::Budget(BudgetCommand::IssueBond {
                polity,
                currency: CURRENCY,
                principal: plan.borrowing,
                coupon_bp: 500,
                years: 10,
                date,
            }));
        }
        for (category, amount) in &plan.spending {
            if *amount > 0 {
                cmds.push(PolityCommand::Budget(BudgetCommand::Spend {
                    polity,
                    currency: CURRENCY,
                    category: *category,
                    amount: *amount,
                    date,
                    memo: "KI-Haushalt".to_owned(),
                }));
            }
        }
        for c in &cmds {
            count = count.saturating_add(1);
            if let Err(e) = self.act(polity, c, events) {
                if errors == 0 {
                    errors = e.code();
                }
                break;
            }
        }
        // The stored plan is the budget the core holds for the year, which
        // may be an earlier one if this plan was rejected (#290).
        if let Some(b) = self.budget.budgets.get(&((polity, CURRENCY), year)) {
            self.plans.insert(
                polity,
                Plan {
                    year,
                    spending: b.spending.clone(),
                    borrowing: b.borrowing,
                },
            );
        } else {
            self.plans.remove(&polity);
        }
        let goal =
            if k.priorities[Goal::Solvency.index()] >= k.priorities[Goal::Development.index()] {
                Goal::Solvency
            } else {
                Goal::Development
            };
        let d = Decision {
            period: self.period,
            polity,
            action: ActionKind::Budget,
            target: 0,
            flag: plan.borrowing > 0,
            score: UtilityScore {
                goal,
                priority: k.priorities[goal.index()],
                fit: 100,
                cost: 0,
            },
            outcome: if errors == 0 {
                Outcome::Executed
            } else {
                Outcome::Rejected
            },
            error: errors,
            commands: count,
        };
        self.record(d, events);
        self.observe_fiscal(polity, false);
        let k = self.knowledge[&polity].clone();
        let mut candidates = Vec::new();
        let solvency = k.priorities[Goal::Solvency.index()];
        let rate = self
            .budget
            .rules
            .get(&(polity, TaxKind::Consumption))
            .and_then(|r| r.brackets.first())
            .map(|b| b.rate_bp);
        if let Some(rate) = rate {
            if solvency >= 70 && rate < MAX_CONSUMPTION_BP {
                candidates.push(Candidate {
                    action: ActionKind::Reform,
                    target: 0,
                    flag: true,
                    score: UtilityScore {
                        goal: Goal::Solvency,
                        priority: solvency,
                        fit: 80,
                        cost: 10,
                    },
                    commands: vec![PolityCommand::Budget(BudgetCommand::SetTaxRule {
                        polity,
                        kind: TaxKind::Consumption,
                        brackets: TaxRule::flat((rate + 100).min(MAX_CONSUMPTION_BP)).brackets,
                        date,
                    })],
                });
            } else if solvency <= 20 && agent.traits.thrift < 50 && rate > MIN_CONSUMPTION_BP {
                let development = k.priorities[Goal::Development.index()];
                candidates.push(Candidate {
                    action: ActionKind::Reform,
                    target: 0,
                    flag: false,
                    score: UtilityScore {
                        goal: Goal::Development,
                        priority: development,
                        fit: 50,
                        cost: 5,
                    },
                    commands: vec![PolityCommand::Budget(BudgetCommand::SetTaxRule {
                        polity,
                        kind: TaxKind::Consumption,
                        brackets: TaxRule::flat(rate.saturating_sub(100).max(MIN_CONSUMPTION_BP))
                            .brackets,
                        date,
                    })],
                });
            }
        }
        if k.fiscal.arrears > 0 && k.fiscal.cash > 0 {
            let bond = self
                .budget
                .bonds
                .values()
                .find(|b| b.polity == polity && b.arrears > 0)
                .map(|b| (b.id, b.arrears));
            if let Some((bond, arrears)) = bond {
                candidates.push(Candidate {
                    action: ActionKind::PayArrears,
                    target: 0,
                    flag: false,
                    score: UtilityScore {
                        goal: Goal::Solvency,
                        priority: solvency,
                        fit: 100,
                        cost: 0,
                    },
                    commands: vec![PolityCommand::Budget(BudgetCommand::PayArrears {
                        bond,
                        amount: arrears.min(k.fiscal.cash),
                        date,
                    })],
                });
            }
        }
        self.decide(
            polity,
            candidates,
            agent.decisions.saturating_sub(1),
            events,
        );
    }

    /// Monthly diplomatic turn of an AI agent.
    pub(crate) fn diplomatic_turn(&mut self, polity: PolityRef, events: &mut Vec<AiEvent>) {
        self.observe(polity);
        let Some(agent) = self.agents.get(&polity).cloned() else {
            return;
        };
        let k = self.knowledge[&polity].clone();
        let mut candidates = Vec::new();
        // Offers sent to the agent (it may read these).
        let incoming: Vec<(u32, Proposal)> = self
            .diplomacy
            .proposals()
            .iter()
            .filter(|(_, p)| p.to == polity && p.status == ProposalStatus::Open)
            .map(|(id, p)| (*id, p.clone()))
            .collect();
        for (id, p) in &incoming {
            let Some((value, goal)) = self.offer_value_now(polity, p) else {
                continue;
            };
            // Acceptance is judged by value alone: an offer not yet possible
            // may become so through an earlier decision of this turn (#352);
            // one still impossible then is skipped without using a decision
            // (#348) and stays open until it can be carried out or expires.
            let accept = value >= 0;
            candidates.push(Candidate {
                action: ActionKind::Respond,
                target: p.from,
                flag: accept,
                score: UtilityScore {
                    goal,
                    priority: k.priorities[goal.index()].max(50),
                    fit: clamp_u8(i64::from(value.unsigned_abs()) + 50),
                    cost: 0,
                },
                commands: vec![PolityCommand::Diplomacy(DiplomacyCommand::Respond {
                    by: polity,
                    proposal: *id,
                    accept,
                })],
            });
        }
        let pending: BTreeSet<PolityRef> = self
            .diplomacy
            .proposals()
            .values()
            .filter(|p| p.status == ProposalStatus::Open && (p.from == polity || p.to == polity))
            .map(|p| if p.from == polity { p.to } else { p.from })
            .collect();
        for (q, o) in &k.observed {
            // Returning a recognition does not wait for an open offer: the
            // offer stays acceptable (#336, #339).
            if o.recognized_by && !o.recognizes && o.opinion >= 0 {
                candidates.push(Candidate {
                    action: ActionKind::Recognize,
                    target: *q,
                    flag: true,
                    score: UtilityScore {
                        goal: Goal::Recognition,
                        priority: k.priorities[Goal::Recognition.index()],
                        fit: 60,
                        cost: 0,
                    },
                    commands: vec![PolityCommand::Diplomacy(DiplomacyCommand::SetRecognition {
                        by: polity,
                        target: *q,
                        recognized: true,
                    })],
                });
            }
            if pending.contains(q) {
                continue;
            }
            let waited = k
                .last_offer
                .get(q)
                .is_none_or(|at| months_between(*at, self.period) >= REOFFER_MONTHS);
            if !o.relations && waited {
                let mut terms = vec![Term::EstablishRelations];
                if !o.recognizes {
                    terms.push(Term::Recognize {
                        side: Side::Proposer,
                    });
                }
                if !o.recognized_by {
                    terms.push(Term::Recognize {
                        side: Side::Addressee,
                    });
                }
                candidates.push(Candidate {
                    action: ActionKind::OfferRelations,
                    target: *q,
                    flag: false,
                    score: UtilityScore {
                        goal: Goal::Recognition,
                        priority: k.priorities[Goal::Recognition.index()],
                        fit: agent.traits.openness,
                        cost: 10,
                    },
                    commands: vec![PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                        by: polity,
                        to: *q,
                        terms,
                        counters: None,
                    })],
                });
            } else if o.relations
                && o.treaty_possible
                && !o.trade_agreement
                && o.trade_factor >= 1_000
                && waited
            {
                candidates.push(Candidate {
                    action: ActionKind::OfferTrade,
                    target: *q,
                    flag: false,
                    score: UtilityScore {
                        goal: Goal::TradeGrowth,
                        priority: k.priorities[Goal::TradeGrowth.index()],
                        fit: clamp_u8(i64::from(o.trade_factor) / 15),
                        cost: 5,
                    },
                    commands: vec![PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                        by: polity,
                        to: *q,
                        terms: vec![Term::TradeAgreement],
                        counters: None,
                    })],
                });
            }
        }
        self.decide(polity, candidates, agent.decisions, events);
    }
}

/// Goal priorities from what the agent knows and its traits.
pub(crate) fn priorities(
    t: &Traits,
    f: &FiscalView,
    observed: &BTreeMap<PolityRef, Observation>,
) -> [u8; 5] {
    let output = f.output.max(1);
    let cash_months = i64::try_from(
        i128::from(f.cash.max(0)) * 12 / i128::from(f.spending.max(output / 20).max(1)),
    )
    .unwrap_or(i64::MAX);
    let debt_pct =
        i64::try_from(i128::from(f.debt.max(0)) * 100 / i128::from(output)).unwrap_or(i64::MAX);
    let solvency = if f.arrears > 0 {
        100
    } else {
        // Saturating: extreme sandbox debt must not overflow (#304).
        (60 - cash_months.min(15) * 4)
            .max(0)
            .saturating_add(debt_pct)
            .saturating_add(i64::from(t.thrift) / 4)
    };
    let missing_trade = observed
        .values()
        .filter(|o| o.relations && !o.trade_agreement)
        .count() as i64;
    let trade = missing_trade * 15 + i64::from(t.openness) / 2;
    let development = 30 + i64::from(t.ambition) / 2 - solvency.min(100) / 4;
    let unrecognized = observed
        .values()
        .filter(|o| !o.recognized_by || !o.relations)
        .count() as i64;
    let recognition = unrecognized * 20 + i64::from(t.openness) / 4;
    let tension = observed
        .values()
        .map(|o| i64::from(o.tension))
        .max()
        .unwrap_or(0);
    let security = tension + (100 - i64::from(t.openness)) / 4 + i64::from(t.ambition) / 10;
    [
        clamp_u8(solvency),
        clamp_u8(trade),
        clamp_u8(development),
        clamp_u8(recognition),
        clamp_u8(security),
    ]
}

/// Annual plan: spend a share of the cash (lower when thrifty or insolvent),
/// borrow for development when debt is low, split by goal weights.
pub(crate) fn plan_budget(t: &Traits, k: &Knowledge, expected: Money, debt_service: Money) -> Plan {
    let f = &k.fiscal;
    let p = &k.priorities;
    let solvency = i64::from(p[Goal::Solvency.index()]);
    let development = i64::from(p[Goal::Development.index()]);
    let security = i64::from(p[Goal::Security.index()]);
    let ratio = 9_000 - i64::from(t.thrift) * 30 - if solvency > 70 { 1_500 } else { 0 };
    let debt_pct = i128::from(f.debt.max(0)) * 100 / i128::from(f.output.max(1));
    let borrowing = if development >= 60 && solvency < 50 && debt_pct < 30 && f.arrears == 0 {
        f.output / 50
    } else {
        0
    };
    // A share of the expected taxes, at most the cash left after debt
    // service (#289, #299).
    let room = (f.cash - debt_service).max(0);
    let total = bp(expected.max(0), ratio).min(room) + borrowing;
    let weights: [(Category, i64); 7] = [
        (Category::Administration, 2_500),
        (Category::Military, 500 + security * 30),
        (Category::Education, 500 + development * 10),
        (Category::Health, 1_000),
        (Category::Infrastructure, 500 + development * 30),
        (Category::Transfers, 1_000),
        (Category::Other, 300),
    ];
    let sum: i64 = weights.iter().map(|w| w.1).sum();
    let mut spending: BTreeMap<Category, Money> = weights
        .iter()
        .map(|(c, w)| {
            (
                *c,
                i64::try_from(i128::from(total) * i128::from(*w) / i128::from(sum)).unwrap_or(0),
            )
        })
        .collect();
    let rest = total - spending.values().sum::<Money>();
    *spending.entry(Category::Administration).or_default() += rest;
    Plan {
        year: 0,
        spending,
        borrowing,
    }
}

/// Value of an offer's terms for the addressee (positive: accept) and the
/// goal the answer serves.
pub(crate) fn offer_value(t: &Traits, o: &Observation, terms: &[Term]) -> (i32, Goal) {
    let open = i32::from(t.openness);
    let mut value = 0;
    // The goal does not depend on the order of the terms (#366): a claim
    // term makes it security, else a trade term trade growth.
    let mut security = false;
    let mut trade = false;
    for term in terms {
        value += match term {
            Term::EstablishRelations => 10 + open / 5,
            Term::Recognize {
                side: Side::Proposer,
            } => 15,
            Term::Recognize {
                side: Side::Addressee,
            } => 5 - (100 - open) / 10,
            Term::Embassy {
                side: Side::Proposer,
            } => 2,
            Term::Embassy {
                side: Side::Addressee,
            } => 5,
            Term::TradeAgreement => {
                trade = true;
                (i32::from(o.trade_factor) - 900) / 20
            }
            Term::DropClaim {
                side: Side::Proposer,
                ..
            } => {
                security = true;
                25
            }
            Term::DropClaim {
                side: Side::Addressee,
                ..
            } => {
                security = true;
                -(10 + i32::from(t.ambition) / 4)
            }
        };
    }
    if o.opinion < -50 {
        value -= 20;
    }
    let goal = if security {
        Goal::Security
    } else if trade {
        Goal::TradeGrowth
    } else {
        Goal::Recognition
    };
    (value, goal)
}

/// Seed: twenty AI test states (1..=20) in a ring of contacts, January 1936,
/// realism; traits and output differ by id. Polity 1 starts player-controlled
/// when `player` is set.
pub fn seed_fixture() -> AiWorld {
    seed_world(20, Mode::Realism, (1936, 1), false)
}

/// Seed with `n` states (2..=[`MAX_AGENTS`]).
pub fn seed_world(n: u32, mode: Mode, start: Period, player: bool) -> AiWorld {
    let mut w = AiWorld::new(mode, start).expect("valid start");
    let n = n.clamp(2, MAX_AGENTS as u32);
    let mut pending = Vec::new();
    for id in 1..=n {
        let contacts: BTreeSet<PolityRef> = [1, 2, n - 1, n - 2]
            .iter()
            .filter(|d| **d > 0 && **d < n)
            .map(|d| (id - 1 + d) % n + 1)
            .filter(|q| *q != id)
            .collect();
        let agent = Agent {
            control: if player && id == 1 {
                Control::Player
            } else {
                Control::Ai
            },
            traits: Traits {
                thrift: ((id * 37) % 101) as u8,
                openness: ((id * 53 + 20) % 101) as u8,
                ambition: ((id * 71 + 10) % 101) as u8,
            },
            decisions: 3,
            contacts,
        };
        let (known, later): (BTreeSet<PolityRef>, BTreeSet<PolityRef>) =
            agent.contacts.iter().copied().partition(|q| *q < id);
        pending.push((id, later));
        w.add_polity(
            id,
            Agent {
                contacts: known,
                ..agent
            },
            1_000_000_000 + i64::from(id) * 50_000_000,
        )
        .expect("seed polity");
    }
    for (id, later) in pending {
        w.add_contacts(id, &later).expect("seed contacts");
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traits(thrift: u8) -> Traits {
        Traits {
            thrift,
            openness: 50,
            ambition: 0,
        }
    }

    #[test]
    fn the_order_of_terms_does_not_change_the_judgement() {
        // #366: the same terms in any order give the same value and goal.
        let mut w = seed_world(2, Mode::Sandbox, (1936, 1), true);
        w.observe(2);
        let o = w.knowledge[&2].observed[&1];
        let trade = Term::TradeAgreement;
        let claim = Term::DropClaim {
            side: Side::Proposer,
            region: 1,
        };
        let a = offer_value(&traits(0), &o, &[trade, claim]);
        let b = offer_value(&traits(0), &o, &[claim, trade]);
        assert_eq!(a, b);
        assert_eq!(a.1, Goal::Security);
        assert_eq!(offer_value(&traits(0), &o, &[trade]).1, Goal::TradeGrowth);
    }

    #[test]
    fn loading_rejects_foreign_diplomacy_and_unreachable_counters() {
        use kod_core::{Decode, DecodeError, Encode};
        use kod_diplomacy::Term;
        let w = seed_world(3, Mode::Realism, (1936, 1), true);
        let load =
            |x: &AiWorld| AiWorld::decode(&mut kod_core::Decoder::new(&x.to_canonical_bytes()));
        assert!(load(&w).is_ok());
        // #312: an offer to a state outside the world (possible before #307).
        let mut foreign = w.clone();
        foreign
            .diplomacy
            .execute(&DiplomacyCommand::Propose {
                by: 1,
                to: 999,
                terms: vec![Term::EstablishRelations],
                counters: None,
            })
            .unwrap();
        assert!(matches!(
            load(&foreign),
            Err(DecodeError::Invalid("ai diplomacy polity"))
        ));
        // #314: a month counter beyond the calendar.
        let mut counter = w.clone();
        counter.months = u32::MAX;
        assert!(matches!(
            load(&counter),
            Err(DecodeError::Invalid("ai months"))
        ));
    }

    #[test]
    fn loading_refreshes_stale_knowledge() {
        // #320: a schema-1 save from before #316 may hold the proposer's old view.
        use kod_core::Encode;
        use kod_diplomacy::Term;
        let mut w = seed_world(4, Mode::Sandbox, (1936, 1), true);
        w.execute(&AiCommand::SetControl {
            polity: 2,
            control: Control::Player,
        })
        .unwrap();
        let before = w.knowledge.clone();
        let act = |polity, d| AiCommand::Act {
            polity,
            command: PolityCommand::Diplomacy(d),
        };
        w.execute(&act(
            1,
            DiplomacyCommand::Propose {
                by: 1,
                to: 2,
                terms: vec![Term::EstablishRelations],
                counters: None,
            },
        ))
        .unwrap();
        let id = *w.diplomacy.proposals().keys().last().unwrap();
        w.execute(&act(
            2,
            DiplomacyCommand::Respond {
                by: 2,
                proposal: id,
                accept: true,
            },
        ))
        .unwrap();
        let fresh = w.knowledge.clone();
        assert_ne!(fresh, before);
        let mut stale = w.clone();
        stale.knowledge = before;
        let loaded =
            <AiDomain as kod_core::Domain>::migrate(1, &stale.to_canonical_bytes()).unwrap();
        assert_eq!(loaded.knowledge, fresh);
    }

    #[test]
    fn loading_drops_a_stale_plan() {
        use kod_core::{Decode, Encode};
        // #308: a schema-1 save from before #301 may hold last year's plan.
        let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
        for _ in 0..12 {
            let period = w.period;
            w.execute(&AiCommand::AdvanceMonth { period }).unwrap();
        }
        let current = w.plans.clone();
        let stale = Plan {
            year: 1936,
            spending: BTreeMap::new(),
            borrowing: 0,
        };
        w.plans.insert(1, stale);
        let bytes = w.to_canonical_bytes();
        let loaded = <AiDomain as kod_core::Domain>::migrate(1, &bytes).unwrap();
        // The current schema decodes without changes, so the hash stays (#323).
        assert_eq!(
            AiWorld::decode(&mut kod_core::Decoder::new(&bytes)).unwrap(),
            w
        );
        assert_eq!(loaded.plans, current);
        // Newer saves load unchanged.
        let mut clean = w.clone();
        clean.plans = current;
        let bytes = clean.to_canonical_bytes();
        assert_eq!(
            AiWorld::decode(&mut kod_core::Decoder::new(&bytes)).unwrap(),
            clean
        );
    }

    #[test]
    fn the_cash_limit_applies_after_the_spending_ratio() {
        // #299: expected taxes 100, cash 80, ratio 90 %: min(90, 80) = 80.
        let mut k = Knowledge::default();
        k.fiscal.cash = 80;
        k.fiscal.output = 1_000_000;
        let plan = plan_budget(&traits(0), &k, 100, 0);
        assert_eq!(plan.borrowing, 0);
        assert_eq!(plan.spending.values().sum::<Money>(), 80);
        // With enough cash the ratio decides.
        k.fiscal.cash = 1_000;
        let plan = plan_budget(&traits(0), &k, 100, 0);
        assert_eq!(plan.spending.values().sum::<Money>(), 90);
    }

    #[test]
    fn extreme_debt_does_not_overflow_the_priorities() {
        // #304: saturated debt ratio and cash reach.
        let f = FiscalView {
            cash: Money::MAX,
            debt: Money::MAX,
            output: 1,
            ..FiscalView::default()
        };
        let p = priorities(&traits(100), &f, &BTreeMap::new());
        assert_eq!(p[Goal::Solvency.index()], 100);
    }
}
