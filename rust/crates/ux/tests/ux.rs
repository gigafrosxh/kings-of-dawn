use kod_core::{CommandError, Decode, Decoder, Encode, SaveFile, SimDate, Simulation};
use kod_ux::*;

fn run(s: &mut UxState, c: UxCommand) -> Result<Vec<UxEvent>, CommandError> {
    s.validate(&c)?;
    Ok(s.apply(&c))
}

#[test]
fn defaults_are_valid_and_complete() {
    let s = UxState::default();
    s.check().unwrap();
    assert_eq!(s.prefs.locale, Locale::De);
    assert_eq!(s.prefs.resolution, (1920, 1080));
    assert_eq!(s.prefs.ui_scale, 100);
    assert!(s.prefs.tutorial);
    assert_eq!(s.shortcuts.len(), Action::ALL.len());
    assert_eq!(s.current_step(), Some(Step::Map));
    assert_eq!(
        s.action_for(&Chord::key("SpaceBar")),
        Some(Action::TogglePause)
    );
    assert_eq!(s.action_for(&Chord::ctrl("F")), Some(Action::Search));
    assert_eq!(s.action_for(&Chord::key("F")), None);
}

#[test]
fn preferences_change_as_a_whole() {
    let mut s = UxState::default();
    let mut p = s.prefs.clone();
    p.locale = Locale::En;
    p.ui_scale = 125;
    p.resolution = (2560, 1440);
    p.color_mode = ColorMode::Deuteranopia;
    p.density = Density::Compact;
    p.volume.insert(Channel::Music, 0);
    p.notify.insert(Category::Economy, false);
    assert_eq!(
        run(&mut s, UxCommand::Apply(p.clone())).unwrap(),
        vec![UxEvent::PreferencesChanged]
    );
    assert_eq!(s.prefs, p);

    // One invalid value rejects the whole set; nothing changes.
    for bad in [
        Preferences {
            ui_scale: 160,
            ..p.clone()
        },
        Preferences {
            ui_scale: 102,
            ..p.clone()
        },
        Preferences {
            resolution: (1024, 768),
            ..p.clone()
        },
        Preferences {
            frame_cap: 75,
            ..p.clone()
        },
    ] {
        assert!(matches!(
            run(&mut s, UxCommand::Apply(bad)),
            Err(CommandError::InvalidArgument(_))
        ));
        assert_eq!(s.prefs, p);
    }
    let mut loud = p.clone();
    loud.volume.insert(Channel::Effects, 101);
    assert!(run(&mut s, UxCommand::Apply(loud)).is_err());
    let mut missing = p.clone();
    missing.notify.remove(&Category::Game);
    assert!(run(&mut s, UxCommand::Apply(missing)).is_err());
    assert_eq!(s.prefs, p);
}

#[test]
fn shortcuts_are_unique() {
    let mut s = UxState::default();
    assert!(run(&mut s, UxCommand::Bind(Action::QuickSave, Chord::ctrl("S"))).is_ok());
    assert_eq!(s.action_for(&Chord::ctrl("S")), Some(Action::QuickSave));
    assert_eq!(s.action_for(&Chord::key("F5")), None);
    // A chord of another action is a conflict.
    assert!(matches!(
        run(
            &mut s,
            UxCommand::Bind(Action::Settings, Chord::key("SpaceBar"))
        ),
        Err(CommandError::Conflict(_))
    ));
    // Rebinding the same chord to its own action is fine.
    assert!(run(&mut s, UxCommand::Bind(Action::QuickSave, Chord::ctrl("S"))).is_ok());
    for key in ["", "Space Bar", "Ä", &"K".repeat(25)] {
        assert!(
            run(&mut s, UxCommand::Bind(Action::Close, Chord::key(key))).is_err(),
            "{key:?}"
        );
    }
    run(&mut s, UxCommand::ResetShortcuts).unwrap();
    assert_eq!(s.shortcuts, default_shortcuts());
    s.check().unwrap();
}

#[test]
fn the_tutorial_runs_in_order() {
    let mut s = UxState::default();
    assert!(matches!(
        run(&mut s, UxCommand::CompleteStep(Step::Time)),
        Err(CommandError::Conflict(_))
    ));
    for (i, step) in Step::ALL.iter().enumerate() {
        assert_eq!(s.current_step(), Some(*step));
        let ev = run(&mut s, UxCommand::CompleteStep(*step)).unwrap();
        assert_eq!(ev[0], UxEvent::StepCompleted(*step));
        assert_eq!(ev.len(), if i + 1 == Step::ALL.len() { 2 } else { 1 });
    }
    assert_eq!(s.current_step(), None);
    assert!(!s.prefs.tutorial);
    assert!(run(&mut s, UxCommand::CompleteStep(Step::Map)).is_err());
    assert!(run(&mut s, UxCommand::SkipTutorial).is_err());
    run(&mut s, UxCommand::RestartTutorial).unwrap();
    assert_eq!(s.current_step(), Some(Step::Map));
    assert!(s.prefs.tutorial);
    assert_eq!(
        run(&mut s, UxCommand::SkipTutorial).unwrap(),
        vec![UxEvent::TutorialFinished]
    );
    assert_eq!(s.current_step(), None);
    // #387: switching the finished tutorial on again restarts it; switching off keeps progress.
    let mut on = s.prefs.clone();
    on.tutorial = true;
    assert_eq!(
        run(&mut s, UxCommand::Apply(on.clone())).unwrap(),
        vec![UxEvent::PreferencesChanged, UxEvent::TutorialRestarted]
    );
    assert_eq!(s.current_step(), Some(Step::Map));
    run(&mut s, UxCommand::CompleteStep(Step::Map)).unwrap();
    let mut off = s.prefs.clone();
    off.tutorial = false;
    run(&mut s, UxCommand::Apply(off)).unwrap();
    assert_eq!(
        run(&mut s, UxCommand::Apply(on)).unwrap(),
        vec![UxEvent::PreferencesChanged]
    );
    assert_eq!(s.current_step(), Some(Step::Time));
    s.check().unwrap();
}

#[test]
fn notifications_follow_the_switches_and_the_limit() {
    let mut s = UxState::default();
    let note = |c, t: &str| UxCommand::Notify {
        category: c,
        text: t.to_owned(),
        date: 19360101,
    };
    assert_eq!(
        run(&mut s, note(Category::Diplomacy, "Handelsangebot")).unwrap(),
        vec![UxEvent::Notified(1)]
    );
    assert_eq!(s.unread(), 1);
    let mut p = s.prefs.clone();
    p.notify.insert(Category::Economy, false);
    run(&mut s, UxCommand::Apply(p)).unwrap();
    assert_eq!(
        run(&mut s, note(Category::Economy, "Markt")).unwrap(),
        vec![UxEvent::Suppressed(Category::Economy)]
    );
    assert_eq!(s.notifications.len(), 1);
    assert!(run(&mut s, note(Category::Game, "  ")).is_err());
    assert!(run(&mut s, note(Category::Game, &"x".repeat(201))).is_err());
    for i in 0..MAX_NOTIFICATIONS {
        run(&mut s, note(Category::Construction, &format!("Bau {i}"))).unwrap();
    }
    assert_eq!(s.notifications.len(), MAX_NOTIFICATIONS);
    assert_eq!(s.notifications[0].text, "Bau 0");
    let id0 = s.notifications[0].id;
    run(&mut s, UxCommand::MarkRead(id0)).unwrap();
    assert!(s.notifications[0].read);
    let first = s.notifications[0].id;
    run(&mut s, UxCommand::Dismiss(first)).unwrap();
    assert!(matches!(
        run(&mut s, UxCommand::Dismiss(first)),
        Err(CommandError::UnknownTarget(_))
    ));
    run(&mut s, UxCommand::MarkAllRead).unwrap();
    assert_eq!(s.unread(), 0);
    run(&mut s, UxCommand::ClearNotifications).unwrap();
    assert!(s.notifications.is_empty());
    s.check().unwrap();
}

#[test]
fn the_state_saves_loads_and_rejects_bad_data() {
    let mut sim =
        Simulation::<UxDomain>::new(1, SimDate::new(2026, 1, 1).unwrap(), UxState::default());
    let mut s = sim.state().clone();
    let mut p = s.prefs.clone();
    p.locale = Locale::En;
    run(&mut s, UxCommand::Apply(p)).unwrap();
    run(&mut s, UxCommand::Bind(Action::QuickSave, Chord::ctrl("S"))).unwrap();
    run(&mut s, UxCommand::CompleteStep(Step::Map)).unwrap();
    run(
        &mut s,
        UxCommand::Notify {
            category: Category::Game,
            text: "Gespeichert".into(),
            date: 19360101,
        },
    )
    .unwrap();
    sim = Simulation::new(1, SimDate::new(2026, 1, 1).unwrap(), s.clone());
    let loaded = SaveFile::load::<UxDomain>(&SaveFile::write(&sim)).unwrap();
    assert_eq!(loaded.state(), &s);

    // Decoding checks the invariants: a duplicate chord is rejected.
    let mut bad = s.clone();
    bad.shortcuts.insert(Action::Close, Chord::key("SpaceBar"));
    assert!(UxState::decode(&mut Decoder::new(&bad.to_canonical_bytes())).is_err());
    let mut gap = s.clone();
    gap.done = vec![Step::Time];
    assert!(UxState::decode(&mut Decoder::new(&gap.to_canonical_bytes())).is_err());
    let mut ids = s;
    ids.next_id = 1;
    assert!(UxState::decode(&mut Decoder::new(&ids.to_canonical_bytes())).is_err());
}

#[test]
fn commands_round_trip() {
    let cs = [
        UxCommand::Apply(Preferences::default()),
        UxCommand::Bind(
            Action::Search,
            Chord {
                key: "K".into(),
                ctrl: true,
                shift: true,
                alt: false,
            },
        ),
        UxCommand::ResetShortcuts,
        UxCommand::CompleteStep(Step::Save),
        UxCommand::SkipTutorial,
        UxCommand::RestartTutorial,
        UxCommand::Notify {
            category: Category::Economy,
            text: "x".into(),
            date: -50001231,
        },
        UxCommand::MarkRead(3),
        UxCommand::MarkAllRead,
        UxCommand::Dismiss(4),
        UxCommand::ClearNotifications,
    ];
    for c in cs {
        assert_eq!(
            UxCommand::decode(&mut Decoder::new(&c.to_canonical_bytes())).unwrap(),
            c
        );
    }
}
