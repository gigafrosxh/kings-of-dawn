//! F-15 budget through the C ABI, with its links to F-10 and F-12.

use std::ptr;

use kod_ffi::administration::*;
use kod_ffi::budget::*;
use kod_ffi::legislation::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

const CUR: &str = "KDS";

fn create() -> *mut KodBudget {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_budget_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
}

fn text(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> String {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0u8; len];
    assert_eq!(f(buf.as_mut_ptr(), len, &mut len), KodStatus::Ok);
    String::from_utf8(buf).unwrap()
}

fn view(h: *mut KodBudget, year: i32) -> String {
    text(|b, c, l| unsafe { kod_budget_view_json(h, 1, CUR.as_ptr(), CUR.len(), year, b, c, l) })
}

fn open(h: *mut KodBudget, cash: i64) {
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_open_treasury(h, 1, CUR.as_ptr(), CUR.len(), cash, 1936, 1, 1, c)
        }),
        0
    );
}

fn plan(h: *mut KodBudget, spending: &[i64], revenue: i64, borrowing: i64) -> u32 {
    code_of(|c| unsafe {
        kod_budget_plan(
            h,
            1,
            CUR.as_ptr(),
            CUR.len(),
            1936,
            spending.as_ptr(),
            spending.len(),
            revenue,
            borrowing,
            c,
        )
    })
}

fn release(h: *mut KodBudget) -> u32 {
    code_of(|c| unsafe { kod_budget_release(h, 1, CUR.as_ptr(), CUR.len(), 1936, c) })
}

fn spend(h: *mut KodBudget, category: u8, amount: i64) -> u32 {
    let memo = "Test";
    code_of(|c| unsafe {
        kod_budget_spend(
            h,
            1,
            CUR.as_ptr(),
            CUR.len(),
            category,
            amount,
            memo.as_ptr(),
            memo.len(),
            1936,
            6,
            1,
            c,
        )
    })
}

#[test]
fn budget_taxes_and_bonds_through_the_abi() {
    let h = create();
    // Invalid currency codes are rejected before the simulation.
    let bad = "kd";
    let mut code = 0;
    assert_eq!(
        unsafe {
            kod_budget_open_treasury(h, 1, bad.as_ptr(), bad.len(), 0, 1936, 1, 1, &mut code)
        },
        KodStatus::InvalidArgument
    );
    open(h, 1_000);
    // Progressive income tax, base 10 000: 0 % to 1 000, 10 % to 5 000, 40 % above.
    let brackets = [
        KodTaxBracket {
            from: 0,
            rate_bp: 0,
        },
        KodTaxBracket {
            from: 1_000,
            rate_bp: 1_000,
        },
        KodTaxBracket {
            from: 5_000,
            rate_bp: 4_000,
        },
    ];
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_set_tax_rule(h, 1, 0, brackets.as_ptr(), brackets.len(), 1936, 1, 1, c)
        }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_budget_set_tax_base(h, 1, 0, 1936, 10_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_collect_taxes(
                h,
                ptr::null_mut(),
                1,
                CUR.as_ptr(),
                CUR.len(),
                1936,
                50,
                1936,
                12,
                31,
                c,
            )
        }),
        0
    );
    // Unfinanced budget: code 4 (conflict).
    assert_eq!(plan(h, &[0, 9_000], 0, 0), 0);
    assert_eq!(release(h), 4);
    assert_eq!(plan(h, &[0, 2_000], 0, 1_000), 0);
    assert_eq!(release(h), 0);
    assert_eq!(spend(h, 2, 1), 4, "no line for education");
    assert_eq!(spend(h, 1, 2_000), 0);
    let mut bond = 0;
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_issue_bond(
                h,
                1,
                CUR.as_ptr(),
                CUR.len(),
                1_000,
                500,
                2,
                1936,
                7,
                1,
                c,
                &mut bond,
            )
        }),
        0
    );
    assert_eq!(bond, 1);
    // Coupon only on its due date.
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_service_debt(h, 1, CUR.as_ptr(), CUR.len(), 1937, 7, 1, c)
        }),
        0
    );
    let v = view(h, 1936);
    assert!(
        v.contains("\"revenue\":1200,\"spending\":2000,\"interest\":0,\"balance\":-800"),
        "{v}"
    );
    assert!(v.contains("\"status\":\"released\""), "{v}");
    assert!(v.contains("\"revenue_by_kind\":[1200,0,0,0,0]"), "{v}");
    assert!(v.contains("\"errors\":0"), "{v}");
    let v37 = view(h, 1937);
    assert!(v37.contains("\"interest\":50"), "{v37}");
    assert!(v37.contains("\"cash\":1150,\"debt\":1000"), "{v37}");
    assert!(v37.contains("\"source\":\"interest\""), "{v37}");
    // Restructure with a 10 % haircut.
    let mut new_bond = 0;
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_restructure(h, 1, 300, 5, 1_000, 1937, 8, 1, c, &mut new_bond)
        }),
        0
    );
    assert_eq!(new_bond, 2);
    assert!(view(h, 1937).contains("\"status\":\"restructured\""));
    // Save and load keep the state.
    let mut len = 0;
    unsafe { kod_budget_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_budget_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut h2 = ptr::null_mut();
    assert_eq!(
        unsafe { kod_budget_load(KOD_ABI_VERSION, buf.as_ptr(), buf.len(), &mut h2) },
        KodStatus::Ok
    );
    assert_eq!(view(h2, 1937), view(h, 1937));
    unsafe {
        kod_budget_destroy(h2);
        kod_budget_destroy(h);
    }
}

#[test]
fn income_tax_law_and_administration_feed_the_budget() {
    let h = create();
    open(h, 10_000);
    // F-10: income tax 25 % from 1 July 1936.
    let mut leg = ptr::null_mut();
    assert_eq!(
        unsafe { kod_legislation_create(KOD_ABI_VERSION, &mut leg) },
        KodStatus::Ok
    );
    let clause = KodLawClause {
        parameter: 0,
        value: 25,
        addressee: 5,
        province: 0,
        enforcement: 80,
        sanction: 0,
        sanction_value: 0,
    };
    let t = "Steuergesetz";
    let (mut code, mut law) = (0, 0);
    unsafe {
        kod_legislation_draft(
            leg,
            1,
            t.as_ptr(),
            t.len(),
            &clause,
            1,
            ptr::null(),
            0,
            1936,
            7,
            1,
            &mut code,
            &mut law,
        );
        kod_legislation_introduce(leg, ptr::null_mut(), law, 2, 1936, 1, 1, &mut code);
        kod_legislation_vote(leg, law, 60, 40, 0, 1936, 1, 1, &mut code);
    }
    let mut rate = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_budget_sync_legislation(h, leg, 1, 1936, 6, 30, c, &mut rate) }),
        0
    );
    assert_eq!(rate, -1, "not in force before the date");
    assert!(view(h, 1936).contains("\"rules\":[]"));
    assert_eq!(
        code_of(|c| unsafe { kod_budget_sync_legislation(h, leg, 1, 1936, 7, 1, c, &mut rate) }),
        0
    );
    assert_eq!(rate, 2_500);
    assert!(
        view(h, 1936)
            .contains("\"rules\":[{\"kind\":0,\"brackets\":[{\"from\":0,\"rate_bp\":2500}]}]")
    );

    // F-12: civil service with a fully staffed and funded tax office.
    let mut adm = ptr::null_mut();
    assert_eq!(
        unsafe { kod_administration_create(KOD_ABI_VERSION, &mut adm) },
        KodStatus::Ok
    );
    assert_eq!(
        code_of(|c| unsafe { kod_administration_establish(adm, 1, 0, 10, 0, 0, 0, 1936, c) }),
        0
    );
    let n = "Finanzministerium";
    let mut ministry = 0;
    unsafe {
        kod_administration_found_ministry(
            adm,
            1,
            1,
            n.as_ptr(),
            n.len(),
            100,
            1936,
            &mut code,
            &mut ministry,
        )
    };
    let a = "Steueramt";
    let mut agency = 0;
    unsafe {
        kod_administration_found_agency(
            adm,
            ministry,
            a.as_ptr(),
            a.len(),
            1,
            100,
            &mut code,
            &mut agency,
        )
    };
    assert_eq!(code, 0);
    let adm_view = text(|b, c, l| unsafe { kod_administration_view_json(adm, 1, b, c, l) });
    let enforcement: i64 = adm_view
        .split("\"tax_enforcement\":")
        .nth(1)
        .and_then(|s| s.split(',').next())
        .and_then(|s| s.parse().ok())
        .expect("tax enforcement");
    // Base 100 000 at 25 % with the enforcement of the administration.
    assert_eq!(
        code_of(|c| unsafe { kod_budget_set_tax_base(h, 1, 0, 1936, 100_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_collect_taxes(
                h,
                adm,
                1,
                CUR.as_ptr(),
                CUR.len(),
                1936,
                100,
                1936,
                12,
                31,
                c,
            )
        }),
        0
    );
    let expect = 25_000 * enforcement / 100;
    assert!(
        view(h, 1936).contains(&format!("\"revenue\":{expect},")),
        "{}",
        view(h, 1936)
    );

    // The budget funds the treasury of the civil service from the line "administration".
    assert_eq!(plan(h, &[5_000], 0, 0), 0);
    assert_eq!(release(h), 0);
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_fund_administration(h, adm, 1, CUR.as_ptr(), CUR.len(), 5_000, 1936, 3, 1, c)
        }),
        0
    );
    let adm_view = text(|b, c, l| unsafe { kod_administration_view_json(adm, 1, b, c, l) });
    assert!(adm_view.contains("\"treasury\":5000"), "{adm_view}");
    // Beyond the budget line nothing is booked on either side.
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_fund_administration(h, adm, 1, CUR.as_ptr(), CUR.len(), 1, 1936, 3, 1, c)
        }),
        4
    );
    let adm_view = text(|b, c, l| unsafe { kod_administration_view_json(adm, 1, b, c, l) });
    assert!(adm_view.contains("\"treasury\":5000"), "{adm_view}");
    // Unknown civil service: code 2, budget untouched.
    assert_eq!(
        code_of(|c| unsafe {
            kod_budget_fund_administration(h, adm, 9, CUR.as_ptr(), CUR.len(), 1, 1936, 3, 1, c)
        }),
        2
    );
    unsafe {
        kod_administration_destroy(adm);
        kod_legislation_destroy(leg);
        kod_budget_destroy(h);
    }
}
