//! F-42 user experience through the C ABI.

use std::ptr;

use kod_ffi::ux::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct U(*mut KodUx);

impl Drop for U {
    fn drop(&mut self) {
        unsafe { kod_ux_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    buf
}

impl U {
    fn new() -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_ux_create(KOD_ABI_VERSION, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn view(&self) -> String {
        String::from_utf8(bytes(|b, c, l| unsafe {
            kod_ux_view_json(self.0, b, c, l)
        }))
        .unwrap()
    }

    #[allow(clippy::too_many_arguments)]
    fn apply(&self, locale: u8, w: u16, h: u16, scale: u16, color: u8, mask: u8, cap: u16) -> u32 {
        let mut code = u32::MAX;
        assert_eq!(
            unsafe {
                kod_ux_apply(
                    self.0, locale, w, h, scale, color, 1, 1, 1, mask, 80, 60, 70, cap, 1,
                    &mut code,
                )
            },
            KodStatus::Ok
        );
        code
    }

    fn bind(&self, action: u8, key: &str, mods: u8) -> u32 {
        let mut code = u32::MAX;
        assert_eq!(
            unsafe { kod_ux_bind(self.0, action, key.as_ptr(), key.len(), mods, &mut code) },
            KodStatus::Ok
        );
        code
    }

    fn action(&self, key: &str, mods: u8) -> u8 {
        let mut a = 0;
        assert_eq!(
            unsafe { kod_ux_action_for(self.0, key.as_ptr(), key.len(), mods, &mut a) },
            KodStatus::Ok
        );
        a
    }
}

#[test]
fn defaults_and_view() {
    let u = U::new();
    let v = u.view();
    assert!(v.starts_with(
        "{\"locale\":\"de\",\"width\":1920,\"height\":1080,\"ui_scale\":100,\"color_mode\":0,\"density\":1,\"tutorial\":true,\"tooltips\":true,\"notify\":[true,true,true,true],\"volume\":[80,60,70],\"frame_cap\":60,\"map_detail\":1,\"shortcuts\":[{\"action\":0,\"key\":\"SpaceBar\",\"mods\":0}"
    ), "{v}");
    assert!(
        v.ends_with("\"step\":0,\"steps_done\":0,\"steps\":6,\"unread\":0,\"notifications\":[]}"),
        "{v}"
    );
    assert_eq!(u.action("SpaceBar", 0), 0);
    assert_eq!(u.action("F", 1), 3);
    assert_eq!(u.action("F", 0), 255);
}

#[test]
fn preferences_apply_whole_or_not_at_all() {
    let u = U::new();
    assert_eq!(u.apply(1, 2560, 1440, 125, 2, 0b1011, 0), 0);
    let v = u.view();
    assert!(
        v.contains(
            "\"locale\":\"en\",\"width\":2560,\"height\":1440,\"ui_scale\":125,\"color_mode\":2"
        ),
        "{v}"
    );
    assert!(v.contains("\"notify\":[true,true,false,true]"), "{v}");
    assert!(v.contains("\"frame_cap\":0"), "{v}");
    assert_eq!(u.apply(0, 1920, 1080, 160, 0, 15, 60), 3);
    assert_eq!(u.view(), v);
    let mut code = 0;
    assert_eq!(
        unsafe {
            kod_ux_apply(
                u.0, 2, 1920, 1080, 100, 0, 1, 1, 1, 15, 80, 60, 70, 60, 1, &mut code,
            )
        },
        KodStatus::InvalidArgument
    );
    // Without out_code a rejection is not success.
    assert_eq!(
        unsafe {
            kod_ux_apply(
                u.0,
                0,
                1000,
                700,
                100,
                0,
                1,
                1,
                1,
                15,
                80,
                60,
                70,
                60,
                1,
                ptr::null_mut(),
            )
        },
        KodStatus::SubmitRejected
    );
    assert_eq!(u.view(), v);
}

#[test]
fn shortcuts_tutorial_and_notifications() {
    let u = U::new();
    assert_eq!(u.bind(6, "S", 1), 0);
    assert_eq!(u.action("S", 1), 6);
    assert_eq!(u.bind(4, "SpaceBar", 0), 4);
    assert_eq!(u.bind(4, "Space Bar", 0), 3);
    let mut code = 0;
    assert_eq!(
        unsafe { kod_ux_bind(u.0, 4, "K".as_ptr(), 1, 8, &mut code) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_ux_reset_shortcuts(u.0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(u.action("F5", 0), 6);

    assert_eq!(
        unsafe { kod_ux_complete_step(u.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    assert_eq!(
        unsafe { kod_ux_complete_step(u.0, 0, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(u.view().contains("\"step\":1,\"steps_done\":1"));
    assert_eq!(
        unsafe { kod_ux_skip_tutorial(u.0, &mut code) },
        KodStatus::Ok
    );
    assert!(u.view().contains("\"tutorial\":false"));
    assert!(u.view().contains("\"step\":-1,\"steps_done\":6"));
    assert_eq!(
        unsafe { kod_ux_restart_tutorial(u.0, &mut code) },
        KodStatus::Ok
    );
    assert!(u.view().contains("\"step\":0"));

    let text = "Angebot \"Wien\"";
    assert_eq!(
        unsafe { kod_ux_notify(u.0, 1, text.as_ptr(), text.len(), 19360101, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert!(u.view().ends_with(
        "\"unread\":1,\"notifications\":[{\"id\":1,\"category\":1,\"date\":19360101,\"read\":false,\"text\":\"Angebot \\\"Wien\\\"\"}]}"
    ));
    assert_eq!(
        unsafe { kod_ux_mark_read(u.0, 1, &mut code) },
        KodStatus::Ok
    );
    assert!(u.view().contains("\"unread\":0"));
    assert_eq!(unsafe { kod_ux_dismiss(u.0, 9, &mut code) }, KodStatus::Ok);
    assert_eq!(code, 2);
    assert_eq!(unsafe { kod_ux_dismiss(u.0, 0, &mut code) }, KodStatus::Ok);
    assert!(u.view().ends_with("\"notifications\":[]}"));
}

#[test]
fn save_and_load_keep_everything() {
    let u = U::new();
    u.apply(1, 1600, 900, 90, 4, 7, 120);
    u.bind(7, "Q", 4);
    let saved = bytes(|b, c, l| unsafe { kod_ux_save(u.0, b, c, l) });
    let mut l = U(ptr::null_mut());
    assert_eq!(
        unsafe { kod_ux_load(KOD_ABI_VERSION, saved.as_ptr(), saved.len(), &mut l.0) },
        KodStatus::Ok
    );
    assert_eq!(l.view(), u.view());
    let mut broken = saved.clone();
    let at = broken.len() / 2;
    broken[at] ^= 0xFF;
    let mut x = ptr::null_mut();
    assert_eq!(
        unsafe { kod_ux_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut x) },
        KodStatus::InvalidSave
    );
    assert!(x.is_null());
    assert_eq!(
        unsafe { kod_ux_view_json(ptr::null_mut(), ptr::null_mut(), 0, &mut 0) },
        KodStatus::NullPointer
    );
}
