//! F-35 autonomous AI through the C ABI.

use std::ptr;

use kod_ffi::ai::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus, kod_last_error};

struct Ai(*mut KodAi);

impl Drop for Ai {
    fn drop(&mut self) {
        unsafe { kod_ai_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    buf
}

fn last_error() -> String {
    String::from_utf8(bytes(|buf, cap, len| unsafe {
        kod_last_error(buf, cap, len)
    }))
    .unwrap()
}

impl Ai {
    fn seed() -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_ai_create_fixture(KOD_ABI_VERSION, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn create(states: u32, mode: u8, year: i32, player: u8) -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_ai_create(KOD_ABI_VERSION, states, mode, year, 1, player, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn view(&self, polity: u32) -> String {
        String::from_utf8(bytes(|buf, cap, len| unsafe {
            kod_ai_view_json(self.0, polity, buf, cap, len)
        }))
        .unwrap()
    }

    fn advance(&self, months: u32) -> u32 {
        let mut code = u32::MAX;
        assert_eq!(
            unsafe { kod_ai_advance_months(self.0, months, &mut code) },
            KodStatus::Ok
        );
        code
    }

    fn replay(&self) -> bool {
        let mut equal = 9;
        assert_eq!(
            unsafe { kod_ai_replay_check(self.0, &mut equal) },
            KodStatus::Ok
        );
        equal == 1
    }
}

#[test]
fn fixture_view_shows_goals_budget_and_decisions() {
    let ai = Ai::seed();
    let v = ai.view(1);
    assert!(v.starts_with(r#"{"mode":"realism","period":[1936,1],"months":0,"next_decision":[1936,2],"next_fiscal":[1937,1]"#), "{v}");
    assert!(v.contains(r#""polity":1,"control":"ai""#));
    assert!(v.contains(r#"{"goal":"solvency","priority":"#));
    assert!(v.contains(r#""plan":{"year":1936"#));
    assert!(v.contains(r#""action":"budget""#));
    assert!(v.contains(r#""outcome":"executed""#));
    assert_eq!(v.matches(r#""control":"ai","goal""#).count(), 20);
}

#[test]
fn months_advance_and_replay_reproduces_the_run() {
    let ai = Ai::seed();
    assert_eq!(ai.advance(14), 0);
    let v = ai.view(0);
    assert!(v.contains(r#""period":[1937,3],"months":14"#), "{v}");
    assert!(v.contains(r#""action":"offer_relations""#) || v.contains(r#""action":"respond""#));
    assert!(ai.replay());
}

#[test]
fn player_acts_with_the_same_commands() {
    let ai = Ai::create(4, 0, 1936, 1);
    assert!(ai.view(1).contains(r#""control":"player""#));
    let mut code = u32::MAX;
    // Polity 1 knows 2 (ring); offering relations works, acting for an AI polity does not.
    assert_eq!(
        unsafe { kod_ai_offer(ai.0, 1, 2, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(
        ai.view(1).contains(
            r#""offers":[{"id":1,"from":1,"to":2,"kind":"relations","recognition":true,"terms":[{"term":"relations","side":"","region":0},"#
        )
    );
    assert_eq!(
        unsafe { kod_ai_offer(ai.0, 2, 1, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 1);
    assert_eq!(ai.advance(1), 0);
    assert!(ai.view(2).contains(r#""action":"respond","target":1"#));
    assert!(ai.replay());
    // Respond on a closed offer conflicts.
    assert_eq!(
        unsafe { kod_ai_respond(ai.0, 1, 1, 1, &mut code) },
        KodStatus::Ok
    );
    assert_ne!(code, 0);
}

#[test]
fn an_offer_skips_existing_recognitions() {
    // #327: polity 1 already recognises 4 (a valid save); the relations
    // offer only asks for the missing recognition and can be accepted.
    use kod_ai::{AiCommand, AiDomain, Control, Mode, PolityCommand, seed_world};
    use kod_core::{SaveFile, SimDate, Simulation};
    use kod_diplomacy::{DiplomacyCommand, Side, Term};
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 4,
        control: Control::Player,
    })
    .unwrap();
    let act = |polity, command| AiCommand::Act {
        polity,
        command: PolityCommand::Diplomacy(command),
    };
    w.execute(&act(
        1,
        DiplomacyCommand::Propose {
            by: 1,
            to: 4,
            terms: vec![Term::Recognize {
                side: Side::Proposer,
            }],
            counters: None,
        },
    ))
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    w.execute(&act(
        4,
        DiplomacyCommand::Respond {
            by: 4,
            proposal: id,
            accept: true,
        },
    ))
    .unwrap();
    assert!(w.diplomacy().recognizes(1, 4) && !w.diplomacy().recognizes(4, 1));
    // A game has one player state (F-39): 4 goes back to the AI for the save.
    w.execute(&AiCommand::SetControl {
        polity: 4,
        control: Control::Ai,
    })
    .unwrap();
    let date = SimDate::new(1936, 1, 1).unwrap();
    let bytes = SaveFile::write(&Simulation::<AiDomain>::new(0, date, w));
    let mut raw = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut raw) },
        KodStatus::Ok
    );
    let ai = Ai(raw);
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_ai_offer(ai.0, 1, 4, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    // The player switches to state 4 to answer the offer.
    assert_eq!(
        unsafe { kod_ai_set_control(ai.0, 4, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_ai_respond(ai.0, 4, id + 1, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0, "acceptance failed");
    assert!(
        ai.view(1)
            .contains(r#""relations":true,"recognizes":true,"recognized_by":true"#),
        "{}",
        ai.view(1)
    );
}

#[test]
fn a_pure_relations_offer_is_shown_as_such() {
    // #329: with mutual recognition the offer only asks for relations and
    // the view says so (the panel shows „Beziehungen“).
    use kod_ai::{AiCommand, AiDomain, Control, Mode, PolityCommand, seed_world};
    use kod_core::{SaveFile, SimDate, Simulation};
    use kod_diplomacy::{DiplomacyCommand, Side, Term};
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    w.execute(&AiCommand::SetControl {
        polity: 4,
        control: Control::Player,
    })
    .unwrap();
    let act = |polity, command| AiCommand::Act {
        polity,
        command: PolityCommand::Diplomacy(command),
    };
    w.execute(&act(
        1,
        DiplomacyCommand::Propose {
            by: 1,
            to: 4,
            terms: vec![
                Term::Recognize {
                    side: Side::Proposer,
                },
                Term::Recognize {
                    side: Side::Addressee,
                },
            ],
            counters: None,
        },
    ))
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    w.execute(&act(
        4,
        DiplomacyCommand::Respond {
            by: 4,
            proposal: id,
            accept: true,
        },
    ))
    .unwrap();
    assert!(w.diplomacy().recognizes(1, 4) && w.diplomacy().recognizes(4, 1));
    // A game has one player state (F-39).
    w.execute(&AiCommand::SetControl {
        polity: 4,
        control: Control::Ai,
    })
    .unwrap();
    let date = SimDate::new(1936, 1, 1).unwrap();
    let bytes = SaveFile::write(&Simulation::<AiDomain>::new(0, date, w));
    let mut raw = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut raw) },
        KodStatus::Ok
    );
    let ai = Ai(raw);
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_ai_offer(ai.0, 1, 4, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    let v = ai.view(1);
    assert!(
        v.contains(&format!(
            r#"{{"id":{},"from":1,"to":4,"kind":"relations","recognition":false,"terms":[{{"term":"relations","side":"","region":0}}]}}"#,
            id + 1
        )),
        "{v}"
    );
}

#[test]
fn a_recognition_offer_is_not_shown_as_relations() {
    // #331: an open offer that only asks for recognition (a valid save).
    use kod_ai::{AiCommand, AiDomain, Control, Mode, PolityCommand, seed_world};
    use kod_core::{SaveFile, SimDate, Simulation};
    use kod_diplomacy::{DiplomacyCommand, Side, Term};
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    w.execute(&AiCommand::Act {
        polity: 1,
        command: PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 4,
            terms: vec![Term::Recognize {
                side: Side::Addressee,
            }],
            counters: None,
        }),
    })
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    assert!(matches!(w.agents()[&4].control, Control::Ai));
    let date = SimDate::new(1936, 1, 1).unwrap();
    let bytes = SaveFile::write(&Simulation::<AiDomain>::new(0, date, w));
    let mut raw = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut raw) },
        KodStatus::Ok
    );
    let ai = Ai(raw);
    let v = ai.view(1);
    assert!(
        v.contains(&format!(
            r#"{{"id":{id},"from":1,"to":4,"kind":"recognition","recognition":true,"terms":[{{"term":"recognize","side":"addressee","region":0}}]}}"#
        )),
        "{v}"
    );
}

#[test]
fn sandbox_settings_and_invalid_input() {
    let ai = Ai::seed();
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_ai_set_traits(ai.0, 3, 1, 2, 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    let sandbox = Ai::create(3, 1, 1450, 0);
    assert_eq!(
        unsafe { kod_ai_set_traits(sandbox.0, 3, 1, 2, 3, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(
        sandbox
            .view(3)
            .contains(r#""traits":{"thrift":1,"openness":2,"ambition":3}"#)
    );
    assert_eq!(
        unsafe { kod_ai_set_decision_budget(sandbox.0, 3, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 3);
    assert_eq!(
        unsafe { kod_ai_set_control(ai.0, 3, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(ai.view(3).contains(r#""control":"player""#));
    assert_eq!(
        unsafe { kod_ai_set_control(ai.0, 3, 7, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_ai_advance_months(ai.0, 0, &mut code) },
        KodStatus::InvalidArgument
    );
    assert!(last_error().contains("months"));
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_create(KOD_ABI_VERSION, 1, 0, 1936, 1, 0, &mut h) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_ai_create(KOD_ABI_VERSION, 5, 0, 1936, 13, 0, &mut h) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_ai_view_json(ptr::null_mut(), 0, ptr::null_mut(), 0, &mut 0) },
        KodStatus::NullPointer
    );
}

#[test]
fn save_round_trips_and_rejects_corruption() {
    let ai = Ai::seed();
    ai.advance(3);
    let save = bytes(|buf, cap, len| unsafe { kod_ai_save(ai.0, buf, cap, len) });
    let mut back = Ai(ptr::null_mut());
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back.0) },
        KodStatus::Ok
    );
    assert_eq!(back.view(5), ai.view(5));
    assert!(back.replay());
    let mut bad = save.clone();
    let n = bad.len();
    bad[n / 2] ^= 0x55;
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, bad.as_ptr(), bad.len(), &mut h) },
        KodStatus::InvalidSave
    );
}

#[test]
fn a_rejected_month_without_out_code_is_an_error() {
    // #303: at the last open month the close is refused; without an output
    // parameter the status reports it.
    let mut h = Ai(ptr::null_mut());
    assert_eq!(
        unsafe { kod_ai_create(KOD_ABI_VERSION, 4, 1, 5000, 11, 0, &mut h.0) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_ai_advance_months(h.0, 1, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    assert!(!last_error().is_empty());
    let mut code = 0;
    assert_eq!(
        unsafe { kod_ai_advance_months(h.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_ne!(code, 0);
}

#[test]
fn a_refused_month_rolls_back_the_whole_call() {
    // #347: two months from October 5000 reach the calendar end; the call
    // is refused and the world stays in October.
    let mut h = Ai(ptr::null_mut());
    assert_eq!(
        unsafe { kod_ai_create(KOD_ABI_VERSION, 4, 1, 5000, 10, 0, &mut h.0) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe { kod_ai_advance_months(h.0, 2, ptr::null_mut()) },
        KodStatus::SubmitRejected
    );
    let v = h.view(1);
    assert!(v.contains(r#""period":[5000,10],"months":0"#), "{v}");
    assert!(h.replay());
}

#[test]
fn an_accreditation_offer_is_not_shown_as_recognition() {
    // #355: an open offer of accreditation only is "other".
    use kod_ai::{AiCommand, AiDomain, Mode, PolityCommand, seed_world};
    use kod_core::{SaveFile, SimDate, Simulation};
    use kod_diplomacy::{DiplomacyCommand, Side, Term};
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    w.execute(&AiCommand::Act {
        polity: 1,
        command: PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 4,
            terms: vec![Term::Embassy {
                side: Side::Proposer,
            }],
            counters: None,
        }),
    })
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    let date = SimDate::new(1936, 1, 1).unwrap();
    let bytes = SaveFile::write(&Simulation::<AiDomain>::new(0, date, w));
    let mut raw = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut raw) },
        KodStatus::Ok
    );
    let ai = Ai(raw);
    let v = ai.view(1);
    assert!(
        v.contains(&format!(
            r#"{{"id":{id},"from":1,"to":4,"kind":"other","recognition":false,"terms":[{{"term":"embassy","side":"proposer","region":0}}]}}"#
        )),
        "{v}"
    );
}

#[test]
fn an_offer_shows_all_its_terms() {
    // #370: a claim waiver next to a trade agreement is listed, too.
    use kod_ai::{AiCommand, AiDomain, Mode, PolityCommand, seed_world};
    use kod_core::{SaveFile, SimDate, Simulation};
    use kod_diplomacy::{DiplomacyCommand, Side, Term};
    let mut w = seed_world(4, Mode::Realism, (1936, 1), true);
    w.execute(&AiCommand::Act {
        polity: 1,
        command: PolityCommand::Diplomacy(DiplomacyCommand::Propose {
            by: 1,
            to: 4,
            terms: vec![
                Term::EstablishRelations,
                Term::DropClaim {
                    side: Side::Addressee,
                    region: 7,
                },
            ],
            counters: None,
        }),
    })
    .unwrap();
    let id = *w.diplomacy().proposals().keys().last().unwrap();
    let date = SimDate::new(1936, 1, 1).unwrap();
    let bytes = SaveFile::write(&Simulation::<AiDomain>::new(0, date, w));
    let mut raw = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ai_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut raw) },
        KodStatus::Ok
    );
    let ai = Ai(raw);
    let v = ai.view(1);
    assert!(
        v.contains(&format!(
            r#"{{"id":{id},"from":1,"to":4,"kind":"relations","recognition":false,"terms":[{{"term":"relations","side":"","region":0}},{{"term":"drop_claim","side":"addressee","region":7}}]}}"#
        )),
        "{v}"
    );
}

#[test]
fn the_view_ends_with_the_calendar() {
    // #374: no decision or budget is announced that cannot be reached.
    let at = |year: i32, month: u8| {
        let mut h = Ai(ptr::null_mut());
        assert_eq!(
            unsafe { kod_ai_create(KOD_ABI_VERSION, 2, 0, year, month, 0, &mut h.0) },
            KodStatus::Ok
        );
        h
    };
    let end = at(5000, 11);
    assert!(
        end.view(0)
            .contains(r#""next_decision":null,"next_fiscal":null,"#),
        "{}",
        end.view(0)
    );
    assert_ne!(end.advance(1), 0);
    let before = at(5000, 10);
    assert!(
        before
            .view(0)
            .contains(r#""next_decision":[5000,11],"next_fiscal":null,"#)
    );
    assert_eq!(before.advance(1), 0);
    let year_before = at(4999, 12);
    assert!(
        year_before
            .view(0)
            .contains(r#""next_decision":[5000,1],"next_fiscal":[5000,1],"#)
    );
}
