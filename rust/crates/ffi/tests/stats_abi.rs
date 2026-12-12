//! F-38 statistics through the C ABI.

use std::ptr;

use kod_ffi::ai::*;
use kod_ffi::population::*;
use kod_ffi::stats::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

struct S(*mut KodStats);

impl Drop for S {
    fn drop(&mut self) {
        unsafe { kod_stats_destroy(self.0) };
    }
}

struct G(*mut KodAi);

impl Drop for G {
    fn drop(&mut self) {
        unsafe { kod_ai_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    buf.truncate(len);
    buf
}

fn text(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> String {
    String::from_utf8(bytes(f)).unwrap()
}

fn stats() -> S {
    let mut h = S(ptr::null_mut());
    assert_eq!(
        unsafe { kod_stats_create(KOD_ABI_VERSION, &mut h.0) },
        KodStatus::Ok
    );
    h
}

fn game() -> G {
    let mut g = G(ptr::null_mut());
    assert_eq!(
        unsafe { kod_ai_create_fixture(KOD_ABI_VERSION, &mut g.0) },
        KodStatus::Ok
    );
    g
}

/// Samples January 1936 to the given number of months of the fixture world.
fn run(s: &S, g: &G, months: u32) {
    let mut code = 99;
    for i in 0..months {
        let (year, month) = (1936 + (i / 12) as i32, (i % 12 + 1) as u8);
        let st = unsafe {
            kod_stats_sample(
                s.0,
                g.0,
                ptr::null_mut(),
                ptr::null_mut(),
                year,
                month,
                &mut code,
            )
        };
        assert_eq!((st, code), (KodStatus::Ok, 0), "{year}-{month}");
        assert_eq!(
            unsafe { kod_ai_advance_months(g.0, 1, &mut code) },
            KodStatus::Ok
        );
    }
}

#[test]
fn samples_the_world_and_answers_views_rankings_and_exports() {
    let s = stats();
    let g = game();
    run(&s, &g, 14);
    let view = text(|b, c, l| unsafe { kod_stats_view_json(s.0, 1, 0, b, c, l) });
    assert!(
        view.starts_with("{\"periods\":[[1936,1],[1936,2],"),
        "{view}"
    );
    assert!(view.contains("\"polities\":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20]"));
    // GDP (metric 3) known; population (0) unknown in the world: null, not 0.
    assert!(view.contains(
        "{\"metric\":0,\"dashboard\":0,\"unit\":0,\"source\":1,\"monetary\":false,\"values\":[null,"
    ));
    assert!(view.contains(
        "{\"metric\":3,\"dashboard\":1,\"unit\":1,\"source\":0,\"monetary\":true,\"values\":[1"
    ));
    // Per capita needs the population: unknown.
    let per_capita = text(|b, c, l| unsafe { kod_stats_view_json(s.0, 1, 2, b, c, l) });
    assert!(per_capita.contains(
        "{\"metric\":3,\"dashboard\":1,\"unit\":1,\"source\":0,\"monetary\":true,\"values\":[null,"
    ));
    let ranking = text(|b, c, l| unsafe { kod_stats_ranking_json(s.0, 3, 0, 1937, 2, b, c, l) });
    assert!(
        ranking.starts_with("[{\"polity\":20,\"value\":"),
        "{ranking}"
    );
    assert_eq!(ranking.matches("\"polity\"").count(), 20);
    let csv = text(|b, c, l| unsafe {
        kod_stats_export_csv(
            s.0,
            [1u32, 2].as_ptr(),
            2,
            [3u8, 0].as_ptr(),
            2,
            0,
            1936,
            1,
            1936,
            3,
            b,
            c,
            l,
        )
    });
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "period,polity,metric,view,value");
    assert_eq!(lines.len(), 1 + 3 * 2 * 2);
    assert!(lines[1].starts_with("1936-01,1,3,0,1"));
    assert_eq!(lines[2], "1936-01,1,0,0,");
    // Comparison.
    let mut code = 99;
    assert_eq!(
        unsafe { kod_stats_set_comparison(s.0, [2u32, 3].as_ptr(), 2, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe { kod_stats_set_comparison(s.0, [99u32].as_ptr(), 1, &mut code) },
        KodStatus::Ok
    );
    assert_eq!(code, 2);
    let view = text(|b, c, l| unsafe { kod_stats_view_json(s.0, 1, 0, b, c, l) });
    assert!(view.contains("\"compare\":[2,3]"));
}

#[test]
fn rejects_bad_input_and_repeated_months() {
    let s = stats();
    let mut code = 99;
    assert_eq!(
        unsafe {
            kod_stats_sample(
                s.0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                1936,
                13,
                &mut code,
            )
        },
        KodStatus::InvalidArgument
    );
    // Without any source: a month with no states.
    assert_eq!(
        unsafe {
            kod_stats_sample(
                s.0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                1936,
                1,
                &mut code,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    assert_eq!(
        unsafe {
            kod_stats_sample(
                s.0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                1936,
                1,
                ptr::null_mut(),
            )
        },
        KodStatus::SubmitRejected
    );
    assert_eq!(
        unsafe {
            kod_stats_sample(
                s.0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                1935,
                12,
                &mut code,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 4);
    let mut len = 0;
    assert_eq!(
        unsafe { kod_stats_ranking_json(s.0, 24, 0, 1936, 1, ptr::null_mut(), 0, &mut len) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_stats_view_json(s.0, 1, 4, ptr::null_mut(), 0, &mut len) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe {
            kod_stats_export_csv(
                s.0,
                ptr::null(),
                0,
                [3u8].as_ptr(),
                1,
                0,
                1936,
                1,
                1936,
                1,
                ptr::null_mut(),
                0,
                &mut len,
            )
        },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_stats_clear(ptr::null_mut()) },
        KodStatus::NullPointer
    );
    // An empty population handle adds no states.
    let mut pop = ptr::null_mut();
    assert_eq!(
        unsafe { kod_population_create(KOD_ABI_VERSION, &mut pop) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe {
            kod_stats_sample(
                s.0,
                ptr::null_mut(),
                pop,
                ptr::null_mut(),
                1936,
                2,
                &mut code,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0);
    unsafe { kod_population_destroy(pop) };
}

#[test]
fn saves_and_loads() {
    let s = stats();
    let g = game();
    run(&s, &g, 3);
    let saved = bytes(|b, c, l| unsafe { kod_stats_save(s.0, b, c, l) });
    let mut back = S(ptr::null_mut());
    assert_eq!(
        unsafe { kod_stats_load(KOD_ABI_VERSION, saved.as_ptr(), saved.len(), &mut back.0) },
        KodStatus::Ok
    );
    let a = text(|b, c, l| unsafe { kod_stats_view_json(s.0, 4, 1, b, c, l) });
    let b = text(|bf, c, l| unsafe { kod_stats_view_json(back.0, 4, 1, bf, c, l) });
    assert_eq!(a, b);
    let mut broken = saved.clone();
    let last = broken.len() - 1;
    broken[last] ^= 0xFF;
    let mut bad = S(ptr::null_mut());
    assert_eq!(
        unsafe { kod_stats_load(KOD_ABI_VERSION, broken.as_ptr(), broken.len(), &mut bad.0) },
        KodStatus::InvalidSave
    );
    assert_eq!(unsafe { kod_stats_clear(s.0) }, KodStatus::Ok);
    let empty = text(|b, c, l| unsafe { kod_stats_view_json(s.0, 1, 0, b, c, l) });
    assert!(empty.starts_with("{\"periods\":[],\"polities\":[],\"compare\":[]"));
}
