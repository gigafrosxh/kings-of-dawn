//! F-10 legislation through the C ABI, with its effect on F-12.

use std::ptr;

use kod_ffi::administration::*;
use kod_ffi::constitution::*;
use kod_ffi::legislation::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn create() -> *mut KodLegislation {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_legislation_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
}

fn clause(parameter: u8, value: i64) -> KodLawClause {
    KodLawClause {
        parameter,
        value,
        addressee: 0,
        province: 0,
        enforcement: 60,
        sanction: 1,
        sanction_value: 100,
    }
}

fn draft(
    h: *mut KodLegislation,
    clauses: &[KodLawClause],
    repeals: &[u32],
    month: u8,
) -> (u32, u32) {
    let t = "Testgesetz";
    let (mut code, mut law) = (u32::MAX, 0);
    assert_eq!(
        unsafe {
            kod_legislation_draft(
                h,
                1,
                t.as_ptr(),
                t.len(),
                clauses.as_ptr(),
                clauses.len(),
                repeals.as_ptr(),
                repeals.len(),
                1936,
                month,
                1,
                &mut code,
                &mut law,
            )
        },
        KodStatus::Ok
    );
    (code, law)
}

fn policy(h: *mut KodLegislation, month: u8) -> KodPolicy {
    let mut p = KodPolicy {
        income_tax: 0,
        minimum_wage: 0,
        schooling: 0,
        conscription: 0,
    };
    assert_eq!(
        unsafe { kod_legislation_policy(h, 1, 0, 1936, month, 1, &mut p) },
        KodStatus::Ok
    );
    p
}

fn text(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> String {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0u8; len];
    assert_eq!(f(buf.as_mut_ptr(), len, &mut len), KodStatus::Ok);
    String::from_utf8(buf).unwrap()
}

#[test]
fn laws_pass_and_take_effect_on_their_date() {
    let h = create();
    // Invalid parameters are rejected before or by the simulation.

    let t = "x";
    let mut code = u32::MAX;
    assert_eq!(
        unsafe {
            kod_legislation_draft(
                h,
                1,
                t.as_ptr(),
                1,
                [clause(0, 95)].as_ptr(),
                1,
                ptr::null(),
                0,
                1936,
                7,
                1,
                &mut code,
                ptr::null_mut(),
            )
        },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        draft(h, &[clause(0, 10), clause(0, 20)], &[], 7).0,
        3,
        "duplicate parameter"
    );
    // Income tax 25 % and minimum wage 8 from 1 July 1936.
    let (code, law) = draft(h, &[clause(0, 25), clause(1, 8)], &[], 7);
    assert_eq!((code, law), (0, 1));
    assert_eq!(
        code_of(|c| unsafe {
            kod_legislation_introduce(h, ptr::null_mut(), law, 2, 1936, 1, 1, c)
        }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_legislation_vote(h, law, 120, 80, 5, 1936, 1, 15, c) }),
        0
    );
    assert_eq!(policy(h, 6).income_tax, -1, "not yet in force");
    let p = policy(h, 7);
    assert_eq!((p.income_tax, p.minimum_wage, p.schooling), (25, 8, -1));
    // A rival law without repeal is a norm conflict (4); with repeal it passes.
    let (_, rival) = draft(h, &[clause(0, 20)], &[], 12);
    assert_eq!(
        code_of(|c| unsafe {
            kod_legislation_introduce(h, ptr::null_mut(), rival, 2, 1936, 2, 1, c)
        }),
        4
    );
    let view = text(|b, c, l| unsafe { kod_legislation_view_json(h, 1, 1936, 7, 1, b, c, l) });
    assert!(
        view.contains("\"status\":\"enacted\",\"in_force\":true"),
        "{view}"
    );
    assert!(
        view.contains("\"policy\":{\"date\":\"1936-07-01\",\"income_tax\":25,\"minimum_wage\":8"),
        "{view}"
    );
    assert!(view.contains("\"errors\":0"), "{view}");
    // Save and load keep the state.
    let mut len = 0;
    unsafe { kod_legislation_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_legislation_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut h2 = ptr::null_mut();
    assert_eq!(
        unsafe { kod_legislation_load(KOD_ABI_VERSION, buf.as_ptr(), len, &mut h2) },
        KodStatus::Ok
    );
    assert_eq!(
        text(|b, c, l| unsafe { kod_legislation_view_json(h2, 0, 1936, 7, 1, b, c, l) }),
        text(|b, c, l| unsafe { kod_legislation_view_json(h, 0, 1936, 7, 1, b, c, l) })
    );
    unsafe {
        kod_legislation_destroy(h2);
        kod_legislation_destroy(h);
    }
}

#[test]
fn only_an_organ_with_the_legislate_power_introduces_laws() {
    let h = create();
    let mut con = ptr::null_mut();
    assert_eq!(
        unsafe { kod_constitution_create(KOD_ABI_VERSION, &mut con) },
        KodStatus::Ok
    );
    // Federal republic (4): the legislature legislates, the head of state does not.
    assert_eq!(
        code_of(|c| unsafe { kod_constitution_establish(con, 1, 4, 1936, c) }),
        0
    );
    let (_, law) = draft(h, &[clause(2, 8)], &[], 7);
    assert_eq!(
        code_of(|c| unsafe { kod_legislation_introduce(h, con, law, 0, 1936, 1, 1, c) }),
        1
    );
    assert_eq!(
        code_of(|c| unsafe { kod_legislation_introduce(h, con, law, 2, 1936, 1, 1, c) }),
        0
    );
    unsafe {
        kod_constitution_destroy(con);
        kod_legislation_destroy(h);
    }
}

#[test]
fn a_minimum_wage_changes_the_administration_budget_model() {
    let h = create();
    let mut adm = ptr::null_mut();
    assert_eq!(
        unsafe { kod_administration_create(KOD_ABI_VERSION, &mut adm) },
        KodStatus::Ok
    );
    // Civil service with salary 1 000 per post and 100 staff, budget = cost.
    assert_eq!(
        code_of(|c| unsafe {
            kod_administration_establish(adm, 1, 1_000_000, 1_000, 0, 0, 0, 1936, c)
        }),
        0
    );
    let n = "Innenministerium";
    let (mut code, mut m) = (0, 0);
    unsafe {
        kod_administration_found_ministry(
            adm,
            1,
            0,
            n.as_ptr(),
            n.len(),
            100,
            1936,
            &mut code,
            &mut m,
        )
    };
    unsafe { kod_administration_set_staff(adm, 1, 100, &mut code) };
    unsafe { kod_administration_set_budget(adm, m, 100_000, &mut code) };
    // Minimum wage 8 per day from 1 July 1936: floor 2 000 per year.
    let (_, law) = draft(h, &[clause(1, 8)], &[], 7);
    unsafe { kod_legislation_introduce(h, ptr::null_mut(), law, 2, 1936, 1, 1, &mut code) };
    unsafe { kod_legislation_vote(h, law, 60, 40, 0, 1936, 1, 1, &mut code) };
    let preview = text(|b, c, l| unsafe { kod_legislation_preview_json(h, adm, law, b, c, l) });
    assert!(
        preview.contains("\"salary\":1000,\"salary_floor\":2000,\"salary_after\":2000"),
        "{preview}"
    );
    assert!(
        preview.contains("\"cost_now\":100000,\"cost_after\":200000"),
        "{preview}"
    );
    // Before the date nothing changes.
    let mut salary = 0i64;
    assert_eq!(
        code_of(|c| unsafe {
            kod_legislation_sync_administration(h, adm, 1, 1936, 6, 30, c, &mut salary)
        }),
        0
    );
    assert_eq!(salary, 1_000);
    // From the date the salary floor applies: costs double, funding of the
    // unchanged budget halves once it is booked.
    assert_eq!(
        code_of(|c| unsafe {
            kod_legislation_sync_administration(h, adm, 1, 1936, 7, 1, c, &mut salary)
        }),
        0
    );
    assert_eq!(salary, 2_000);
    let mut paid = 0i64;
    unsafe { kod_administration_settle(adm, 1, 1936, &mut code, &mut paid) };
    assert_eq!((code, paid), (0, 100_000));
    let view = text(|b, c, l| unsafe { kod_administration_view_json(adm, 1, b, c, l) });
    assert!(view.contains("\"salary\":2000"), "{view}");
    assert!(view.contains("\"funding\":50"), "{view}");
    // No civil service: code 2.
    assert_eq!(
        code_of(|c| unsafe {
            kod_legislation_sync_administration(h, adm, 9, 1936, 7, 1, c, ptr::null_mut())
        }),
        2
    );
    unsafe {
        kod_administration_destroy(adm);
        kod_legislation_destroy(h);
    }
}
