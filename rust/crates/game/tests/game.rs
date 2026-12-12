use kod_ai::{AiCommand, Control, Mode, PolityCommand, Traits};
use kod_budget::{BudgetCommand, Category, FiscalDate};
use kod_core::time::Era;
use kod_core::{CommandError, SimDate};
use kod_game::save::{self, SaveError, SaveKind};
use kod_game::*;

fn date(y: i32, m: u8, d: u8) -> SimDate {
    SimDate::new(y, m, d).unwrap()
}

fn game(mode: Mode, play: bool) -> Game {
    Game::new(
        RuleSet {
            mode,
            complexity: Complexity::Simple,
        },
        date(1936, 1, 1),
        play,
    )
    .unwrap()
}

/// Applies commands, keeping the log like the host does.
fn run(g: &mut Game, log: &mut Vec<GameCommand>, cs: &[GameCommand]) {
    for c in cs {
        g.execute(c).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
        log.push(c.clone());
    }
}

fn session() -> (Game, Game, Vec<GameCommand>) {
    let mut g = game(Mode::Realism, true);
    let base = g.clone();
    let mut log = Vec::new();
    run(
        &mut g,
        &mut log,
        &[
            GameCommand::SetPaused(false),
            GameCommand::SetSpeed(3),
            GameCommand::Advance { days: 40 },
            GameCommand::SetSpeed(5),
            GameCommand::Advance { days: 400 },
        ],
    );
    (base, g, log)
}

#[test]
fn time_runs_with_pause_and_five_speeds_and_closes_months() {
    let mut g = game(Mode::Realism, true);
    assert!(g.clock().paused);
    assert_eq!(g.clock().speed, 1);
    for s in 1..=5 {
        g.execute(&GameCommand::SetSpeed(s)).unwrap();
        assert_eq!(g.clock().speed, s);
    }
    assert!(g.execute(&GameCommand::SetSpeed(0)).is_err());
    assert!(g.execute(&GameCommand::SetSpeed(6)).is_err());
    let events = g.execute(&GameCommand::Advance { days: 31 }).unwrap();
    assert_eq!(g.clock().date, date(1936, 2, 1));
    assert_eq!(g.world().period(), (1936, 2));
    assert!(events.contains(&GameEvent::MonthClosed((1936, 1))));
    // Days inside a month close nothing.
    let events = g.execute(&GameCommand::Advance { days: 3 }).unwrap();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, GameEvent::MonthClosed(_)))
    );
    assert_eq!(g.clock().date, date(1936, 2, 4));
    assert!(g.execute(&GameCommand::Advance { days: 0 }).is_err());
    assert!(
        g.execute(&GameCommand::Advance {
            days: MAX_ADVANCE_DAYS + 1
        })
        .is_err()
    );
    // The AI decided in the months that passed.
    assert!(!g.world().log().is_empty());
}

#[test]
fn date_jumps_only_in_the_sandbox() {
    let mut realism = game(Mode::Realism, true);
    assert_eq!(
        realism.execute(&GameCommand::JumpTo {
            date: date(1940, 1, 1)
        }),
        Err(CommandError::Unauthorized)
    );
    let mut sandbox = game(Mode::Sandbox, true);
    sandbox
        .execute(&GameCommand::JumpTo {
            date: date(1940, 6, 15),
        })
        .unwrap();
    assert_eq!(sandbox.clock().date, date(1940, 6, 15));
    assert_eq!(sandbox.world().period(), (1940, 6));
    // Only forward, at most one hundred years.
    assert!(
        sandbox
            .execute(&GameCommand::JumpTo {
                date: date(1939, 1, 1)
            })
            .is_err()
    );
    assert!(
        sandbox
            .execute(&GameCommand::JumpTo {
                date: date(2041, 1, 1)
            })
            .is_err()
    );
}

#[test]
fn no_year_zero_between_bc_and_ad() {
    let mut g = Game::new(
        RuleSet {
            mode: Mode::Sandbox,
            complexity: Complexity::Simple,
        },
        date(0, 12, 1),
        false,
    )
    .unwrap();
    assert_eq!(g.clock().date.era_year(), (Era::Bc, 1));
    g.execute(&GameCommand::Advance { days: 31 }).unwrap();
    assert_eq!(g.clock().date, date(1, 1, 1));
    assert_eq!(g.clock().date.era_year(), (Era::Ad, 1));
    // A whole year around the boundary never shows year zero.
    let mut g = Game::new(
        RuleSet {
            mode: Mode::Sandbox,
            complexity: Complexity::Simple,
        },
        date(-1, 7, 1),
        false,
    )
    .unwrap();
    for _ in 0..400 {
        g.execute(&GameCommand::Advance { days: 1 }).unwrap();
        assert_ne!(g.clock().date.era_year().1, 0);
    }
}

#[test]
fn observer_mode_hands_every_state_to_the_ai() {
    let mut g = game(Mode::Realism, true);
    assert_eq!(g.player(), Some(1));
    g.execute(&GameCommand::SetObserver { polity: None })
        .unwrap();
    assert_eq!(g.player(), None);
    assert!(
        g.world()
            .agents()
            .values()
            .all(|a| a.control == Control::Ai)
    );
    g.execute(&GameCommand::Advance { days: 31 }).unwrap();
    assert!(g.world().log().iter().any(|d| d.polity == 1));
    // Taking over another state.
    g.execute(&GameCommand::SetObserver { polity: Some(3) })
        .unwrap();
    assert_eq!(g.player(), Some(3));
    assert_eq!(g.world().agents()[&3].control, Control::Player);
    assert!(
        g.execute(&GameCommand::SetObserver { polity: Some(99) })
            .is_err()
    );
    // Control changes only through the observer command; months only
    // through the clock.
    assert!(
        g.execute(&GameCommand::Ai(AiCommand::SetControl {
            polity: 2,
            control: Control::Player
        }))
        .is_err()
    );
    let period = g.world().period();
    assert_eq!(
        g.execute(&GameCommand::Ai(AiCommand::AdvanceMonth { period })),
        Err(CommandError::Unauthorized)
    );
}

#[test]
fn the_player_acts_through_the_world_rules() {
    let mut g = game(Mode::Realism, true);
    let today = FiscalDate {
        year: 1936,
        month: 1,
        day: 1,
    };
    let spend = |polity| {
        GameCommand::Ai(AiCommand::Act {
            polity,
            command: PolityCommand::Budget(BudgetCommand::Spend {
                polity,
                currency: kod_ai::CURRENCY,
                category: Category::Military,
                amount: 1,
                date: today,
                memo: "Test".to_owned(),
            }),
        })
    };
    // Another state's budget is not the player's; the own one needs a budget.
    assert_eq!(g.execute(&spend(2)), Err(CommandError::Unauthorized));
    assert!(matches!(
        g.execute(&spend(1)),
        Err(CommandError::Conflict(_))
    ));
    // Sandbox options stay sandbox-only.
    assert!(
        g.execute(&GameCommand::Ai(AiCommand::SetTraits {
            polity: 2,
            traits: Traits {
                thrift: 1,
                openness: 1,
                ambition: 1
            }
        }))
        .is_err()
    );
}

#[test]
fn complexity_sets_the_number_of_states() {
    for c in Complexity::ALL {
        let g = Game::new(
            RuleSet {
                mode: Mode::Realism,
                complexity: c,
            },
            date(1936, 1, 1),
            true,
        )
        .unwrap();
        assert_eq!(g.world().agents().len() as u32, c.states());
    }
}

#[test]
fn autosaves_rotate_monthly_or_yearly() {
    let mut g = game(Mode::Realism, true);
    let events = g.execute(&GameCommand::Advance { days: 31 }).unwrap();
    let due: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            GameEvent::AutosaveDue(s) => Some(*s),
            _ => None,
        })
        .collect();
    assert_eq!(due.len(), 1);
    assert!((1..=AUTOSAVE_SLOTS).contains(&due[0]));
    // Three months in one command: still one autosave, the last slot.
    let events = g.execute(&GameCommand::Advance { days: 90 }).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, GameEvent::AutosaveDue(_)))
            .count(),
        1
    );
    g.execute(&GameCommand::SetAutosave(Autosave::Yearly))
        .unwrap();
    let events = g.execute(&GameCommand::Advance { days: 31 }).unwrap();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, GameEvent::AutosaveDue(_)))
    );
    g.execute(&GameCommand::SetAutosave(Autosave::Off)).unwrap();
    let events = g.execute(&GameCommand::Advance { days: 400 }).unwrap();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, GameEvent::AutosaveDue(_)))
    );
}

#[test]
fn same_save_and_commands_give_the_same_hash() {
    let (base, g, log) = session();
    let bytes = save::write(
        "Test",
        SaveKind::Manual,
        None,
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    // Two loads replaying the same further commands end in the same hash.
    let more = [
        GameCommand::Advance { days: 77 },
        GameCommand::SetObserver { polity: None },
        GameCommand::Advance { days: 300 },
    ];
    let mut hashes = Vec::new();
    for _ in 0..2 {
        let mut loaded = save::read(&bytes).unwrap().game;
        for c in &more {
            loaded.execute(c).unwrap();
        }
        hashes.push(loaded.state_hash());
    }
    assert_eq!(hashes[0], hashes[1]);
    // ... and the same as continuing without saving.
    let mut direct = g.clone();
    for c in &more {
        direct.execute(c).unwrap();
    }
    assert_eq!(direct.state_hash(), hashes[0]);
}

#[test]
fn restore_continues_exactly() {
    let (base, g, log) = session();
    let bytes = save::write(
        "Test",
        SaveKind::Manual,
        None,
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    let loaded = save::read(&bytes).unwrap();
    assert_eq!(loaded.game, g);
    assert_eq!(loaded.base, base);
    assert_eq!(loaded.log, log);
    assert_eq!(loaded.manifest.date, g.clock().date);
    assert_eq!(loaded.manifest.hash, g.state_hash());
    assert_eq!(loaded.manifest.kind, SaveKind::Manual);
    assert_eq!(save::read_manifest(&bytes).unwrap(), loaded.manifest);
}

#[test]
fn a_broken_save_is_recognised() {
    let (base, g, log) = session();
    let bytes = save::write(
        "Test",
        SaveKind::Manual,
        None,
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    // Every flipped byte and every truncation is rejected.
    for i in (0..bytes.len()).step_by(97) {
        let mut bad = bytes.clone();
        bad[i] ^= 0x5a;
        assert!(save::read(&bad).is_err(), "flip at {i}");
    }
    for n in [0, 7, 12, bytes.len() / 2, bytes.len() - 1] {
        assert!(save::read(&bytes[..n]).is_err(), "truncated to {n}");
    }
    assert!(matches!(
        save::read(b"not a save file at all, really"),
        Err(SaveError::BadMagic)
    ));
    // A newer schema is refused, not misread.
    let mut newer = bytes.clone();
    newer[8..12].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(
        save::read(&newer),
        Err(SaveError::UnsupportedSchema(3))
    ));
}

#[test]
fn an_edited_save_with_a_valid_checksum_fails_the_replay_check() {
    // Someone rewrites the log and recomputes the checksum: the replayed
    // state no longer matches the manifest's hash.
    let (base, g, mut log) = session();
    log.pop();
    let bytes = save::write(
        "Test",
        SaveKind::Manual,
        None,
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    assert!(matches!(
        save::read(&bytes),
        Err(SaveError::StateHashMismatch)
    ));
}

#[test]
fn fork_and_long_logs() {
    let (base, g, log) = session();
    let bytes = save::write(
        "Stamm",
        SaveKind::Manual,
        None,
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    let fork = save::write(
        "Zweig",
        SaveKind::Fork,
        Some("Stamm"),
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    let m = save::read_manifest(&fork).unwrap();
    assert_eq!(m.kind, SaveKind::Fork);
    assert_eq!(m.parent.as_deref(), Some("Stamm"));
    assert_eq!(
        save::read(&fork).unwrap().game,
        save::read(&bytes).unwrap().game
    );
    // A log over the limit folds into a new snapshot.
    let long: Vec<GameCommand> = (0..=save::MAX_LOG)
        .map(|i| GameCommand::SetPaused(i % 2 == 0))
        .collect();
    let mut h = base.clone();
    for c in &long {
        h.execute(c).unwrap();
    }
    let folded = save::write(
        "Lang",
        SaveKind::Auto,
        None,
        &base,
        &long,
        &h,
        &save::Modules::new(),
    )
    .unwrap();
    let loaded = save::read(&folded).unwrap();
    assert!(loaded.log.is_empty());
    assert_eq!(loaded.game, h);
    assert!(
        save::write(
            "",
            SaveKind::Manual,
            None,
            &base,
            &log,
            &g,
            &save::Modules::new()
        )
        .is_err()
    );
}

#[test]
fn the_clock_stops_before_the_last_supported_month() {
    let mut g = Game::new(
        RuleSet {
            mode: Mode::Sandbox,
            complexity: Complexity::Simple,
        },
        date(5000, 10, 1),
        false,
    )
    .unwrap();
    g.execute(&GameCommand::Advance { days: 31 }).unwrap();
    assert_eq!(g.world().period(), (5000, 11));
    assert!(g.execute(&GameCommand::Advance { days: 30 }).is_err());
    // The reached state still saves and loads.
    let bytes = save::write(
        "Ende",
        SaveKind::Manual,
        None,
        &g,
        &[],
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    assert_eq!(save::read(&bytes).unwrap().game, g);
}

#[test]
fn add_months_clamps_the_day() {
    assert_eq!(add_months(date(1936, 1, 31), 1), Some(date(1936, 2, 29)));
    assert_eq!(add_months(date(1936, 11, 1), 14), Some(date(1938, 1, 1)));
    assert_eq!(add_months(date(0, 12, 1), 1), Some(date(1, 1, 1)));
}

fn modules() -> save::Modules {
    save::Modules::from([
        ("polity".to_owned(), vec![1, 2, 3]),
        ("settlement".to_owned(), vec![9; 300]),
    ])
}

#[test]
fn a_save_keeps_the_host_modules() {
    // #167: the states of the host's registries travel with the game.
    let (base, g, log) = session();
    let bytes = save::write("Test", SaveKind::Manual, None, &base, &log, &g, &modules()).unwrap();
    let loaded = save::read(&bytes).unwrap();
    assert_eq!(loaded.modules, modules());
    assert_eq!(loaded.game, g);
    // The checksum covers the modules.
    let mut broken = bytes.clone();
    let at = bytes.len() - 16 - 10;
    broken[at] ^= 1;
    assert_eq!(save::read(&broken).unwrap_err(), SaveError::Corrupted);
}

#[test]
fn module_keys_are_checked() {
    let (base, g, log) = session();
    for key in ["", "Settlement", "a-b", &"x".repeat(33)] {
        let m = save::Modules::from([(key.to_owned(), vec![1])]);
        assert_eq!(
            save::write("Test", SaveKind::Manual, None, &base, &log, &g, &m).unwrap_err(),
            SaveError::Modules,
            "{key:?}"
        );
    }
    let many: save::Modules = (0..33).map(|i| (format!("m{i}"), Vec::new())).collect();
    assert_eq!(
        save::write("Test", SaveKind::Manual, None, &base, &log, &g, &many).unwrap_err(),
        SaveError::Modules
    );
    assert!(save::valid_module_key("settlement_2"));
    assert!(!save::valid_module_key("Polity"));
}

#[test]
fn a_schema_1_save_loads_without_modules() {
    // Saves of v1.0.0-rc.1 (schema 1) end after the log.
    let (base, g, log) = session();
    let v2 = save::write(
        "Alt",
        SaveKind::Manual,
        None,
        &base,
        &log,
        &g,
        &save::Modules::new(),
    )
    .unwrap();
    let mut v1 = v2[..v2.len() - 16 - 4].to_vec();
    v1[8..12].copy_from_slice(&1u32.to_le_bytes());
    let sum = kod_core::StateHash::of_bytes(&v1).0;
    v1.extend_from_slice(&sum.to_le_bytes());
    let loaded = save::read(&v1).unwrap();
    assert!(loaded.modules.is_empty());
    assert_eq!(loaded.game, g);
    assert_eq!(save::read_manifest(&v1).unwrap().name, "Alt");
}
