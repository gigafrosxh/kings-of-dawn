//! F-35 autonomous AI over the C ABI (`kod_ai_*`, #45). Commands validate and
//! apply directly on the world; the result comes back through `out_code`
//! (0 = applied, otherwise `CommandError::code()`: 1 unauthorized, 2 unknown
//! target, 3 invalid argument, 4 conflict) and the message through
//! `kod_last_error`. Without `out_code` a rejection returns `SubmitRejected`.
//!
//! The handle keeps the world it started from and every applied command, so
//! [`kod_ai_replay_check`] can rerun them and compare the result (the AI is
//! reproducible). Stable tags: modes 0..=1 (realism, sandbox); control 0..=1
//! (AI, player). Goals, actions and outcomes appear as string keys in the
//! JSON view.

use std::fmt::Write as _;

use kod_ai::{
    ActionKind, AiCommand, AiDomain, AiWorld, Control, Goal, LOG_CAPACITY, Mode, Outcome,
    PolityCommand, PolityRef, Traits,
};
use kod_budget::Category;
use kod_core::{CommandError, Encode, SaveFile, SimDate, Simulation};
use kod_diplomacy::{DiplomacyCommand, ProposalStatus, Side, Term};
use kod_game::{Complexity, Game, GameCommand, GameEvent, MAX_ADVANCE_DAYS};

use super::{KodStatus, check_abi, copy_out, guard, set_error, write_out};

/// Most months one call may close.
pub const KOD_AI_MAX_MONTHS: u32 = 1_200;

/// Opaque handle of a game session over an AI world (F-35 world, F-39
/// clock and saves, `kod_game_*`).
pub struct KodAi {
    pub(crate) game: Game,
    pub(crate) base: Game,
    pub(crate) commands: Vec<GameCommand>,
    pub(crate) save_name: Option<String>,
    /// Host module states written with every save and restored from a
    /// loaded one (`kod_game_set_module`, `kod_game_module`, #167).
    pub(crate) modules: kod_game::save::Modules,
    poisoned: bool,
}

impl KodAi {
    /// Applies a command and logs it; consecutive day advances merge into
    /// one entry (the same state either way).
    pub(crate) fn apply(&mut self, c: GameCommand) -> Result<Vec<GameEvent>, CommandError> {
        let events = self.game.execute(&c)?;
        if let (Some(GameCommand::Advance { days: a }), GameCommand::Advance { days: b }) =
            (self.commands.last_mut(), &c)
            && *a + *b <= MAX_ADVANCE_DAYS
        {
            *a += *b;
            return Ok(events);
        }
        self.commands.push(c);
        Ok(events)
    }

    fn apply_ai(&mut self, c: AiCommand) -> Result<(), CommandError> {
        let c = match c {
            AiCommand::SetControl {
                polity,
                control: Control::Player,
            } => GameCommand::SetObserver {
                polity: Some(polity),
            },
            AiCommand::SetControl {
                polity,
                control: Control::Ai,
            } => {
                if self.game.player() != Some(polity) {
                    return Err(CommandError::Conflict(
                        "state is not run by the player".to_owned(),
                    ));
                }
                GameCommand::SetObserver { polity: None }
            }
            other => GameCommand::Ai(other),
        };
        self.apply(c).map(|_| ())
    }
}

/// Complexity level matching a world's number of states.
pub(crate) fn complexity_for(states: usize) -> Complexity {
    Complexity::ALL
        .into_iter()
        .find(|c| states <= c.states() as usize)
        .unwrap_or(Complexity::Full)
}

macro_rules! try_status {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(s) => return s,
        }
    };
}

pub(crate) fn bad(msg: &str) -> KodStatus {
    set_error(msg);
    KodStatus::InvalidArgument
}

fn mode_of(mode: u8) -> Result<Mode, KodStatus> {
    match mode {
        0 => Ok(Mode::Realism),
        1 => Ok(Mode::Sandbox),
        _ => Err(bad("mode must be 0 or 1")),
    }
}

/// # Safety
/// `h` null or a live, exclusively used handle.
pub(crate) unsafe fn with_handle(
    h: *mut KodAi,
    body: impl FnOnce(&mut KodAi) -> KodStatus,
) -> KodStatus {
    if h.is_null() {
        set_error("null handle");
        return KodStatus::NullPointer;
    }
    // SAFETY: caller guarantees a live, exclusively used handle.
    let handle = unsafe { &mut *h };
    if handle.poisoned {
        set_error("handle poisoned by an earlier panic");
        return KodStatus::Poisoned;
    }
    let status = guard(|| body(handle));
    if status == KodStatus::Panic {
        handle.poisoned = true;
    }
    status
}

pub(crate) fn new_handle(
    base: Game,
    commands: Vec<GameCommand>,
    game: Game,
    save_name: Option<String>,
) -> *mut KodAi {
    Box::into_raw(Box::new(KodAi {
        game,
        base,
        commands,
        save_name,
        modules: kod_game::save::Modules::new(),
        poisoned: false,
    }))
}

fn world_handle(world: AiWorld) -> Result<*mut KodAi, KodStatus> {
    let complexity = complexity_for(world.agents().len());
    let game = Game::from_world(world, complexity).map_err(|e| bad(&e.to_string()))?;
    Ok(new_handle(game.clone(), Vec::new(), game, None))
}

fn create(
    abi_version: u32,
    out: *mut *mut KodAi,
    world: impl FnOnce() -> Result<AiWorld, KodStatus>,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if out.is_null() {
            set_error("null output pointer");
            return KodStatus::NullPointer;
        }
        let world = try_status!(world());
        let handle = try_status!(world_handle(world));
        // SAFETY: checked non-null; caller guarantees validity.
        unsafe { write_out(out, handle) }
    })
}

/// Writes the command result; without `out_code` a rejection becomes
/// `SubmitRejected` so it is never lost (#303).
///
/// # Safety
/// `out_code` null or valid.
unsafe fn report(out_code: *mut u32, code: u32) -> KodStatus {
    if out_code.is_null() {
        if code == 0 {
            KodStatus::Ok
        } else {
            KodStatus::SubmitRejected
        }
    } else {
        // SAFETY: forwarded caller contract.
        unsafe { write_out(out_code, code) }
    }
}

/// Runs commands one after another until the first rejection.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
unsafe fn run(
    h: *mut KodAi,
    out_code: *mut u32,
    commands: impl FnOnce(&AiWorld) -> Result<Vec<AiCommand>, KodStatus>,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let list = try_status!(commands(handle.game.world()));
            let mut code = 0;
            for command in list {
                match handle.apply_ai(command) {
                    Ok(()) => {}
                    Err(error) => {
                        set_error(error.to_string());
                        code = error.code();
                        break;
                    }
                }
            }
            report(out_code, code)
        })
    }
}

/// Creates a world of `states` test polities (2..=64) in a ring of contacts,
/// with mode (0 realism, 1 sandbox) and first month. With `player` = 1,
/// polity 1 starts player-controlled.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_create(
    abi_version: u32,
    states: u32,
    mode: u8,
    year: i32,
    month: u8,
    player: u8,
    out: *mut *mut KodAi,
) -> KodStatus {
    create(abi_version, out, || {
        let mode = mode_of(mode)?;
        if !(2..=kod_ai::MAX_AGENTS as u32).contains(&states) {
            return Err(bad("states must be 2-64"));
        }
        if player > 1 {
            return Err(bad("player must be 0 or 1"));
        }
        if AiWorld::new(mode, (year, month)).is_err() || !(1..=12).contains(&month) {
            return Err(bad("invalid start month"));
        }
        Ok(kod_ai::seed_world(states, mode, (year, month), player == 1))
    })
}

/// Creates the seed fixture: 20 AI test states, realism, January 1936.
///
/// # Safety
/// `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_create_fixture(
    abi_version: u32,
    out: *mut *mut KodAi,
) -> KodStatus {
    create(abi_version, out, || Ok(kod_ai::seed_fixture()))
}

/// Releases a handle (null ignored).
///
/// # Safety
/// `h` null or a live handle, destroyed at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_destroy(h: *mut KodAi) {
    if h.is_null() {
        return;
    }
    let _ = guard(|| {
        // SAFETY: ownership returns exactly once by contract.
        drop(unsafe { Box::from_raw(h) });
        KodStatus::Ok
    });
}

/// Closes `months` months (1..=1200) as the system: AI turns, diplomacy
/// month close and, each January, the fiscal year. Atomic: if one month is
/// refused, none of them is closed.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_advance_months(
    h: *mut KodAi,
    months: u32,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            if !(1..=KOD_AI_MAX_MONTHS).contains(&months) {
                return bad("months must be 1-1200");
            }
            // Months pass on the game clock, like time running at speed. All
            // months or none: a refused day rolls back the whole call (#347).
            let now = handle.game.clock().date;
            let Some(target) = kod_game::add_months(now, months) else {
                return bad("date out of range");
            };
            let before = handle.game.clone();
            let logged = handle.commands.len();
            let last = handle.commands.last().cloned();
            let mut left = target.to_day_number() - now.to_day_number();
            let mut code = 0;
            while left > 0 {
                let days = left.min(i64::from(MAX_ADVANCE_DAYS)) as u32;
                if let Err(error) = handle.apply(GameCommand::Advance { days }) {
                    set_error(error.to_string());
                    code = error.code();
                    // `apply` may have merged days into the last entry.
                    handle.game = before;
                    handle.commands.truncate(logged);
                    if let (Some(slot), Some(last)) = (handle.commands.last_mut(), last) {
                        *slot = last;
                    }
                    break;
                }
                left -= i64::from(days);
            }
            report(out_code, code)
        })
    }
}

/// Hands `polity` to the AI (0) or to a player (1).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_set_control(
    h: *mut KodAi,
    polity: u32,
    control: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, |_| {
            let control = match control {
                0 => Control::Ai,
                1 => Control::Player,
                _ => return Err(bad("control must be 0 or 1")),
            };
            Ok(vec![AiCommand::SetControl { polity, control }])
        })
    }
}

/// Sandbox only: sets the traits (each 0..=100) of an agent.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_set_traits(
    h: *mut KodAi,
    polity: u32,
    thrift: u8,
    openness: u8,
    ambition: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, |_| {
            Ok(vec![AiCommand::SetTraits {
                polity,
                traits: Traits {
                    thrift,
                    openness,
                    ambition,
                },
            }])
        })
    }
}

/// Sandbox only: sets the decision budget (1..=8) of an agent.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_set_decision_budget(
    h: *mut KodAi,
    polity: u32,
    decisions: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, |_| {
            Ok(vec![AiCommand::SetDecisionBudget { polity, decisions }])
        })
    }
}

/// A player-controlled `polity` offers `to` relations and mutual recognition
/// (kind 0) or a trade agreement (kind 1), through the same diplomacy command
/// the AI uses. Like the AI, kind 0 only asks for recognitions that do not
/// exist yet (#327).
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_offer(
    h: *mut KodAi,
    polity: u32,
    to: u32,
    kind: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, |w| {
            let terms = match kind {
                0 => {
                    let d = w.diplomacy();
                    let mut terms = vec![Term::EstablishRelations];
                    if !d.recognizes(polity, to) {
                        terms.push(Term::Recognize {
                            side: Side::Proposer,
                        });
                    }
                    if !d.recognizes(to, polity) {
                        terms.push(Term::Recognize {
                            side: Side::Addressee,
                        });
                    }
                    terms
                }
                1 => vec![Term::TradeAgreement],
                _ => return Err(bad("kind must be 0 or 1")),
            };
            Ok(vec![AiCommand::Act {
                polity,
                command: PolityCommand::Diplomacy(DiplomacyCommand::Propose {
                    by: polity,
                    to,
                    terms,
                    counters: None,
                }),
            }])
        })
    }
}

/// A player-controlled `polity` accepts (1) or rejects (0) an offer.
///
/// # Safety
/// `h` live handle; `out_code` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_respond(
    h: *mut KodAi,
    polity: u32,
    proposal: u32,
    accept: u8,
    out_code: *mut u32,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        run(h, out_code, |_| {
            let accept = match accept {
                0 => false,
                1 => true,
                _ => return Err(bad("accept must be 0 or 1")),
            };
            Ok(vec![AiCommand::Act {
                polity,
                command: PolityCommand::Diplomacy(DiplomacyCommand::Respond {
                    by: polity,
                    proposal,
                    accept,
                }),
            }])
        })
    }
}

/// Reruns every applied command from the start world and compares the
/// result: `out_equal` = 1 when both worlds are byte-identical.
///
/// # Safety
/// `h` live handle; `out_equal` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_replay_check(h: *mut KodAi, out_equal: *mut u8) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            if out_equal.is_null() {
                set_error("null output pointer");
                return KodStatus::NullPointer;
            }
            let mut replay = handle.base.clone();
            let mut equal = true;
            for c in &handle.commands {
                if replay.execute(c).is_err() {
                    equal = false;
                    break;
                }
            }
            equal &= replay.to_canonical_bytes() == handle.game.to_canonical_bytes();
            write_out(out_equal, u8::from(equal))
        })
    }
}

fn goal_key(g: Goal) -> &'static str {
    match g {
        Goal::Solvency => "solvency",
        Goal::TradeGrowth => "trade_growth",
        Goal::Development => "development",
        Goal::Recognition => "recognition",
        Goal::Security => "security",
    }
}

fn action_key(a: ActionKind) -> &'static str {
    match a {
        ActionKind::Budget => "budget",
        ActionKind::Reform => "reform",
        ActionKind::PayArrears => "pay_arrears",
        ActionKind::Respond => "respond",
        ActionKind::OfferRelations => "offer_relations",
        ActionKind::OfferTrade => "offer_trade",
        ActionKind::Recognize => "recognize",
    }
}

fn category_key(c: Category) -> &'static str {
    match c {
        Category::Administration => "administration",
        Category::Military => "military",
        Category::Education => "education",
        Category::Health => "health",
        Category::Infrastructure => "infrastructure",
        Category::Transfers => "transfers",
        Category::Other => "other",
    }
}

fn next_month((year, month): (i32, u8)) -> (i32, u8) {
    if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

/// JSON view of the world for one polity (0: world only).
pub fn view_json(world: &AiWorld, polity: PolityRef) -> String {
    let mut o = String::new();
    let (year, month) = world.period();
    let next = next_month(world.period());
    // A month can be closed only while the one after it stays in the
    // calendar; at its end no decision or budget lies ahead (null, #374).
    let valid = |(y, m): (i32, u8)| kod_budget::YEAR_RANGE.contains(&y) && (1..=12).contains(&m);
    let next_decision = if valid(next_month(next)) {
        format!("[{},{}]", next.0, next.1)
    } else {
        "null".to_owned()
    };
    // The fiscal turn runs on entering January; this year's is done.
    let next_fiscal = if valid((year + 1, 2)) {
        format!("[{},1]", year + 1)
    } else {
        "null".to_owned()
    };
    let _ = write!(
        o,
        r#"{{"mode":"{}","period":[{year},{month}],"months":{},"next_decision":{next_decision},"next_fiscal":{next_fiscal},"log_capacity":{LOG_CAPACITY},"agents":["#,
        if world.mode() == Mode::Realism {
            "realism"
        } else {
            "sandbox"
        },
        world.months(),
    );
    for (i, (id, a)) in world.agents().iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let top = world
            .knowledge(*id)
            .map(|k| {
                Goal::ALL
                    .iter()
                    .max_by_key(|g| (k.priorities[g.index()], std::cmp::Reverse(g.index())))
                    .copied()
                    .unwrap_or(Goal::Solvency)
            })
            .unwrap_or(Goal::Solvency);
        let _ = write!(
            o,
            r#"{{"id":{id},"control":"{}","goal":"{}"}}"#,
            if a.control == Control::Ai {
                "ai"
            } else {
                "player"
            },
            goal_key(top)
        );
    }
    o.push(']');
    if let (Some(a), Some(k)) = (world.agents().get(&polity), world.knowledge(polity)) {
        let e = world.economy(polity).copied();
        let _ = write!(
            o,
            r#","polity":{polity},"control":"{}","traits":{{"thrift":{},"openness":{},"ambition":{}}},"decisions":{},"goals":["#,
            if a.control == Control::Ai {
                "ai"
            } else {
                "player"
            },
            a.traits.thrift,
            a.traits.openness,
            a.traits.ambition,
            a.decisions
        );
        for (i, g) in Goal::ALL.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                r#"{{"goal":"{}","priority":{}}}"#,
                goal_key(*g),
                k.priorities[g.index()]
            );
        }
        let f = &k.fiscal;
        let _ = write!(
            o,
            r#"],"budget":{{"cash":{},"known_cash":{},"debt":{},"arrears":{},"output":{},"growth_bp":{},"revenue":{},"spending":{}}},"plan":"#,
            world.budget().cash(polity, kod_ai::CURRENCY),
            f.cash,
            f.debt,
            f.arrears,
            e.map_or(0, |e| e.output),
            e.map_or(0, |e| e.growth_bp),
            f.revenue,
            f.spending
        );
        match world.plan(polity) {
            Some(p) => {
                let _ = write!(
                    o,
                    r#"{{"year":{},"borrowing":{},"spending":{{"#,
                    p.year, p.borrowing
                );
                for (i, (c, v)) in p.spending.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    let _ = write!(o, r#""{}":{v}"#, category_key(*c));
                }
                o.push_str("}}");
            }
            None => o.push_str("null"),
        }
        o.push_str(r#","knowledge":["#);
        for (i, (q, ob)) in k.observed.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                r#"{{"polity":{q},"opinion":{},"trust":{},"relations":{},"recognizes":{},"recognized_by":{},"trade_agreement":{},"trade_factor":{},"treaty_possible":{},"tension":{}}}"#,
                ob.opinion,
                ob.trust,
                ob.relations,
                ob.recognizes,
                ob.recognized_by,
                ob.trade_agreement,
                ob.trade_factor,
                ob.treaty_possible,
                ob.tension
            );
        }
        o.push_str(r#"],"offers":["#);
        let offers = world.diplomacy().proposals().iter().filter(|(_, p)| {
            p.status == ProposalStatus::Open && (p.to == polity || p.from == polity)
        });
        for (i, (id, p)) in offers.enumerate() {
            if i > 0 {
                o.push(',');
            }
            // Whether the offer asks for recognition (#329); without trade or
            // relations it is a recognition offer (#331), without any of the
            // three only accreditations or claim waivers ("other", #355).
            let recognition = p.terms.iter().any(|t| matches!(t, Term::Recognize { .. }));
            let kind = if p.terms.contains(&Term::TradeAgreement) {
                "trade"
            } else if p.terms.contains(&Term::EstablishRelations) {
                "relations"
            } else if recognition {
                "recognition"
            } else {
                "other"
            };
            let _ = write!(
                o,
                r#"{{"id":{id},"from":{},"to":{},"kind":"{kind}","recognition":{recognition},"terms":["#,
                p.from, p.to,
            );
            // Every binding term, so an offer is shown in full before it is
            // answered (#370).
            for (j, t) in p.terms.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                let side = |s: &Side| match s {
                    Side::Proposer => "proposer",
                    Side::Addressee => "addressee",
                };
                let (term, side, region) = match t {
                    Term::EstablishRelations => ("relations", "", 0),
                    Term::TradeAgreement => ("trade", "", 0),
                    Term::Recognize { side: s } => ("recognize", side(s), 0),
                    Term::Embassy { side: s } => ("embassy", side(s), 0),
                    Term::DropClaim { side: s, region } => ("drop_claim", side(s), *region),
                };
                let _ = write!(
                    o,
                    r#"{{"term":"{term}","side":"{side}","region":{region}}}"#
                );
            }
            o.push_str("]}");
        }
        o.push(']');
    }
    o.push_str(r#","log":["#);
    let entries = world
        .log()
        .iter()
        .filter(|d| polity == 0 || d.polity == polity)
        .rev()
        .take(32);
    for (i, d) in entries.enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            r#"{{"period":[{},{}],"polity":{},"action":"{}","target":{},"flag":{},"goal":"{}","priority":{},"fit":{},"cost":{},"total":{},"outcome":"{}","error":{},"commands":{}}}"#,
            d.period.0,
            d.period.1,
            d.polity,
            action_key(d.action),
            d.target,
            d.flag,
            goal_key(d.score.goal),
            d.score.priority,
            d.score.fit,
            d.score.cost,
            d.score.total(),
            if d.outcome == Outcome::Executed {
                "executed"
            } else {
                "rejected"
            },
            d.error,
            d.commands
        );
    }
    o.push_str("]}");
    o
}

/// Writes the JSON view for `polity` (0 = world only): agents with their top
/// goal, the polity's goals, budget, plan, knowledge, open offers, and the
/// latest decisions (newest first, at most 32).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_view_json(
    h: *mut KodAi,
    polity: u32,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            copy_out(
                view_json(handle.game.world(), polity).as_bytes(),
                buf,
                cap,
                out_len,
            )
        })
    }
}

/// Serialises the world (save container v1, schema `kod.ai`).
///
/// # Safety
/// `h` live handle; `buf` null or valid for `cap`; `out_len` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_save(
    h: *mut KodAi,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> KodStatus {
    // SAFETY: forwarded caller contract.
    unsafe {
        with_handle(h, |handle| {
            let (year, month) = handle.game.world().period();
            let date = SimDate::new(year, month, 1).expect("validated world month");
            let sim = Simulation::<AiDomain>::new(0, date, handle.game.world().clone());
            copy_out(&SaveFile::write(&sim), buf, cap, out_len)
        })
    }
}

/// Restores a validated world from a `kod.ai` save with no pending commands.
/// The replay check starts from the loaded world.
///
/// # Safety
/// `data` valid for `len` bytes; `out` valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kod_ai_load(
    abi_version: u32,
    data: *const u8,
    len: usize,
    out: *mut *mut KodAi,
) -> KodStatus {
    guard(|| {
        if let Err(status) = check_abi(abi_version) {
            return status;
        }
        if data.is_null() || out.is_null() {
            set_error("null pointer");
            return KodStatus::NullPointer;
        }
        // SAFETY: caller guarantees `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        match SaveFile::load::<AiDomain>(bytes) {
            Ok(sim) if sim.queued() == 0 => {
                let handle = try_status!(world_handle(sim.state().clone()));
                // SAFETY: checked non-null; caller guarantees validity.
                unsafe { write_out(out, handle) }
            }
            Ok(_) => {
                set_error("save contains pending AI commands");
                KodStatus::InvalidSave
            }
            Err(error) => {
                set_error(error.to_string());
                KodStatus::InvalidSave
            }
        }
    })
}
