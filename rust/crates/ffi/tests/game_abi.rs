//! F-39 game session through the C ABI.

use std::path::{Path, PathBuf};
use std::ptr;

use kod_ffi::ai::*;
use kod_ffi::game::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct G(*mut KodAi);

impl Drop for G {
    fn drop(&mut self) {
        unsafe { kod_ai_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Result<Vec<u8>, KodStatus> {
    let mut len = 0;
    match f(ptr::null_mut(), 0, &mut len) {
        KodStatus::BufferTooSmall => {}
        other => return Err(other),
    }
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    Ok(buf)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kod-game-abi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

impl G {
    fn new(mode: u8, year: i32, month: u8, day: u8, play: u8) -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_game_create(KOD_ABI_VERSION, mode, 0, year, month, day, play, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn view(&self) -> String {
        String::from_utf8(bytes(|b, c, l| unsafe { kod_game_view_json(self.0, b, c, l) }).unwrap())
            .unwrap()
    }

    fn advance(&self, days: u32) -> (u32, u8) {
        let (mut code, mut slot) = (u32::MAX, u8::MAX);
        assert_eq!(
            unsafe { kod_game_advance_days(self.0, days, &mut code, &mut slot) },
            KodStatus::Ok
        );
        (code, slot)
    }

    fn save(&self, path: &Path, name: &str, kind: u8) -> KodStatus {
        let p = path.to_str().unwrap();
        unsafe { kod_game_save_file(self.0, p.as_ptr(), p.len(), name.as_ptr(), name.len(), kind) }
    }

    fn load(path: &Path) -> Result<Self, KodStatus> {
        let p = path.to_str().unwrap();
        let mut h = Self(ptr::null_mut());
        match unsafe { kod_game_load_file(KOD_ABI_VERSION, p.as_ptr(), p.len(), &mut h.0) } {
            KodStatus::Ok => Ok(h),
            other => Err(other),
        }
    }

    fn replay_equal(&self) -> bool {
        let mut eq = 0;
        assert_eq!(
            unsafe { kod_ai_replay_check(self.0, &mut eq) },
            KodStatus::Ok
        );
        eq == 1
    }
}

fn hash(view: &str) -> &str {
    let i = view.find("\"hash\":\"").unwrap() + 8;
    &view[i..i + 32]
}

#[test]
fn clock_speed_pause_and_months() {
    let g = G::new(0, 1936, 1, 1, 1);
    let v = g.view();
    assert!(v.contains("\"year\":1936,\"month\":1,\"day\":1,\"era\":\"ad\",\"era_year\":1936"));
    assert!(v.contains(
        "\"paused\":true,\"speed\":1,\"mode\":\"realism\",\"complexity\":\"simple\",\"states\":8"
    ));
    let mut code = 9;
    unsafe { kod_game_set_paused(g.0, 0, &mut code) };
    assert_eq!(code, 0);
    unsafe { kod_game_set_speed(g.0, 5, &mut code) };
    assert_eq!(code, 0);
    unsafe { kod_game_set_speed(g.0, 6, &mut code) };
    assert_eq!(code, 3);
    let (code, slot) = g.advance(31);
    assert_eq!(code, 0);
    assert!((1..=3).contains(&slot));
    let v = g.view();
    assert!(v.contains("\"month\":2,\"day\":1"));
    assert!(v.contains("\"paused\":false,\"speed\":5"));
    assert!(v.contains("\"months\":1"));
    // Consecutive day advances log as one command.
    g.advance(1);
    g.advance(2);
    assert!(g.view().contains("\"commands\":3"));
    assert!(g.replay_equal());
}

#[test]
fn jump_only_in_sandbox_and_no_year_zero() {
    let realism = G::new(0, 1936, 1, 1, 1);
    let (mut code, mut slot) = (9, 9);
    unsafe { kod_game_jump_to(realism.0, 0, 1940, 1, 1, &mut code, &mut slot) };
    assert_eq!(code, 1);
    let sandbox = G::new(1, 0, 12, 1, 0);
    assert!(sandbox.view().contains("\"era\":\"bc\",\"era_year\":1"));
    assert_eq!(
        unsafe { kod_game_jump_to(sandbox.0, 0, 0, 1, 1, &mut code, &mut slot) },
        KodStatus::InvalidArgument
    );
    unsafe { kod_game_jump_to(sandbox.0, 0, 1, 1, 1, &mut code, &mut slot) };
    assert_eq!(code, 0);
    let v = sandbox.view();
    assert!(v.contains("\"year\":1,\"month\":1,\"day\":1,\"era\":\"ad\",\"era_year\":1"));
    assert!(v.contains("\"player\":0"));
}

#[test]
fn save_load_fork_continue_exactly() {
    let g = G::new(0, 1936, 1, 1, 1);
    g.advance(400);
    let path = temp("main.kodgame");
    assert_eq!(g.save(&path, "Hauptspiel", 0), KodStatus::Ok);
    assert!(!path.with_extension("kodgame.tmp").exists());
    let manifest = String::from_utf8(
        bytes(|b, c, l| {
            let p = path.to_str().unwrap();
            unsafe { kod_game_read_manifest(p.as_ptr(), p.len(), b, c, l) }
        })
        .unwrap(),
    )
    .unwrap();
    assert!(manifest.contains("\"name\":\"Hauptspiel\",\"kind\":\"manual\",\"parent\":null"));
    let loaded = G::load(&path).unwrap();
    assert_eq!(hash(&loaded.view()), hash(&g.view()));
    assert!(loaded.view().contains("\"save\":\"Hauptspiel\""));
    assert!(loaded.replay_equal());
    // Both continue identically.
    g.advance(200);
    loaded.advance(200);
    assert_eq!(hash(&loaded.view()), hash(&g.view()));
    // A fork names its parent.
    let fork = temp("fork.kodgame");
    assert_eq!(loaded.save(&fork, "Zweig", 2), KodStatus::Ok);
    let m = String::from_utf8(
        bytes(|b, c, l| {
            let p = fork.to_str().unwrap();
            unsafe { kod_game_read_manifest(p.as_ptr(), p.len(), b, c, l) }
        })
        .unwrap(),
    )
    .unwrap();
    assert!(m.contains("\"kind\":\"fork\",\"parent\":\"Hauptspiel\""));
    assert!(loaded.view().contains("\"save\":\"Zweig\""));
}

#[test]
fn a_damaged_file_is_rejected() {
    let g = G::new(0, 1936, 1, 1, 1);
    g.advance(60);
    let path = temp("broken.kodgame");
    assert_eq!(g.save(&path, "Kaputt", 0), KodStatus::Ok);
    let mut data = std::fs::read(&path).unwrap();
    let mid = data.len() / 2;
    data[mid] ^= 0xff;
    std::fs::write(&path, &data).unwrap();
    assert_eq!(G::load(&path).err(), Some(KodStatus::InvalidSave));
    let p = path.to_str().unwrap();
    assert_eq!(
        bytes(|b, c, l| unsafe { kod_game_read_manifest(p.as_ptr(), p.len(), b, c, l) }).err(),
        Some(KodStatus::InvalidSave)
    );
    std::fs::write(&path, &data[..10]).unwrap();
    assert_eq!(G::load(&path).err(), Some(KodStatus::InvalidSave));
    let missing = temp("missing.kodgame");
    assert_eq!(G::load(&missing).err(), Some(KodStatus::InvalidArgument));
}

#[test]
fn observer_and_ai_panel_share_the_world() {
    let g = G::new(0, 1936, 1, 1, 1);
    let mut code = 9;
    unsafe { kod_game_set_observer(g.0, 0, &mut code) };
    assert_eq!(code, 0);
    assert!(g.view().contains("\"player\":0"));
    // The AI panel's handover goes through the observer command.
    unsafe { kod_ai_set_control(g.0, 2, 1, &mut code) };
    assert_eq!(code, 0);
    assert!(g.view().contains("\"player\":2"));
    unsafe { kod_ai_set_control(g.0, 3, 0, &mut code) };
    assert_eq!(code, 4);
    // The AI panel's month run advances the same clock.
    unsafe { kod_ai_advance_months(g.0, 2, &mut code) };
    assert_eq!(code, 0);
    assert!(g.view().contains("\"month\":3,\"day\":1"));
    unsafe { kod_game_set_autosave(g.0, 3, &mut code) };
    assert_eq!(
        unsafe { kod_game_set_autosave(g.0, 3, &mut code) },
        KodStatus::InvalidArgument
    );
    assert!(g.replay_equal());
}

#[test]
fn null_handles_are_rejected() {
    let mut code = 0;
    assert_eq!(
        unsafe { kod_game_set_paused(ptr::null_mut(), 1, &mut code) },
        KodStatus::NullPointer
    );
    let mut out = ptr::null_mut();
    assert_eq!(
        unsafe { kod_game_create(KOD_ABI_VERSION, 2, 0, 1936, 1, 1, 1, &mut out) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_game_create(KOD_ABI_VERSION, 0, 0, 1936, 2, 30, 1, &mut out) },
        KodStatus::InvalidArgument
    );
}

impl G {
    fn set_module(&self, key: &str, data: &[u8]) -> KodStatus {
        unsafe { kod_game_set_module(self.0, key.as_ptr(), key.len(), data.as_ptr(), data.len()) }
    }

    fn module(&self, key: &str) -> Option<Vec<u8>> {
        let (mut len, mut found) = (usize::MAX, u8::MAX);
        let status = unsafe {
            kod_game_module(
                self.0,
                key.as_ptr(),
                key.len(),
                ptr::null_mut(),
                0,
                &mut len,
                &mut found,
            )
        };
        if found == 0 {
            assert_eq!((status, len), (KodStatus::Ok, 0));
            return None;
        }
        assert_eq!(status, KodStatus::BufferTooSmall);
        let mut buf = vec![0; len];
        assert_eq!(
            unsafe {
                kod_game_module(
                    self.0,
                    key.as_ptr(),
                    key.len(),
                    buf.as_mut_ptr(),
                    len,
                    &mut len,
                    &mut found,
                )
            },
            KodStatus::Ok
        );
        Some(buf)
    }
}

#[test]
fn a_save_carries_the_host_modules() {
    // #167: settlements (and the polities they belong to) travel with the
    // game save as host modules.
    let g = G::new(0, 1936, 1, 1, 1);
    assert_eq!(g.module("settlement"), None);
    assert_eq!(g.set_module("settlement", &[1, 2, 3]), KodStatus::Ok);
    assert_eq!(g.set_module("polity", &[7; 5000]), KodStatus::Ok);
    assert_eq!(g.set_module("settlement", &[4, 5]), KodStatus::Ok);
    assert_eq!(g.set_module("Settlement", &[1]), KodStatus::InvalidArgument);
    assert_eq!(g.set_module("settlement", &[]), KodStatus::InvalidArgument);
    let path = temp("modules.kodgame");
    assert_eq!(g.save(&path, "Mit Siedlungen", 0), KodStatus::Ok);
    let l = G::load(&path).unwrap();
    assert_eq!(l.module("settlement"), Some(vec![4, 5]));
    assert_eq!(l.module("polity"), Some(vec![7; 5000]));
    assert_eq!(l.module("firm"), None);
    assert_eq!(hash(&l.view()), hash(&g.view()));
    // A cleared session saves none.
    assert_eq!(unsafe { kod_game_clear_modules(l.0) }, KodStatus::Ok);
    assert_eq!(l.module("polity"), None);
    assert_eq!(l.save(&path, "Ohne", 0), KodStatus::Ok);
    assert_eq!(G::load(&path).unwrap().module("settlement"), None);
    // At most 32 modules.
    for i in 0..32 {
        assert_eq!(
            g.set_module(&format!("m{i}"), &[1]),
            if i < 30 {
                KodStatus::Ok
            } else {
                KodStatus::InvalidArgument
            }
        );
    }
}
