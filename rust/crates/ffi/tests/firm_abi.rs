//! F-17 firms through the C ABI, with links to F-21/F-19 and F-16.

use std::ptr;

use kod_ffi::firm::*;
use kod_ffi::market::*;
use kod_ffi::settlement::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

const POLITY: u8 = 0;
const PERSON: u8 = 1;
const WORKERS: u8 = 2;
const BANK: u8 = 4;

fn create() -> *mut KodFirm {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_firm_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    h
}

fn code_of(f: impl FnOnce(*mut u32) -> KodStatus) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(f(&mut code), KodStatus::Ok);
    code
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0u8; len];
    assert_eq!(f(buf.as_mut_ptr(), len, &mut len), KodStatus::Ok);
    buf
}

fn view(h: *mut KodFirm, polity: u32, firm: u32) -> String {
    String::from_utf8(bytes(|b, c, l| unsafe {
        kod_firm_view_json(h, polity, firm, b, c, l)
    }))
    .unwrap()
}

/// Coal mine: 10 coal per batch, 50 workers, 10 batches per machine, 2 000.
fn coal_mine(h: *mut KodFirm) {
    let name = "Kohlezeche";
    let (oc, ou) = ([2u32], [10u64]);
    assert_eq!(
        code_of(|c| unsafe {
            kod_firm_add_recipe(
                h,
                1,
                name.as_ptr(),
                name.len(),
                ptr::null(),
                ptr::null(),
                0,
                oc.as_ptr(),
                ou.as_ptr(),
                1,
                50,
                10,
                2_000,
                -3000,
                c,
            )
        }),
        0
    );
}

fn found(h: *mut KodFirm, id: u32, polity: u32, kinds: &[u8], ids: &[u32], capital: &[i64]) -> u32 {
    let name = format!("Firma {id}");
    code_of(|c| unsafe {
        kod_firm_found(
            h,
            id,
            name.as_ptr(),
            name.len(),
            polity,
            kinds.as_ptr(),
            ids.as_ptr(),
            capital.as_ptr(),
            kinds.len(),
            4,
            c,
        )
    })
}

#[test]
fn produce_trade_and_save() {
    let h = create();
    coal_mine(h);
    assert_eq!(
        found(h, 1, 7, &[POLITY, PERSON], &[7, 3], &[6_000, 4_000]),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_set_site(h, 1, 5_000, 800, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_set_price(h, 7, 2, 32, c) }),
        0
    );
    let mut facility = u32::MAX;
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, 1, 1, 2, c, &mut facility) }),
        0
    );
    assert_eq!(facility, 1);
    assert_eq!(code_of(|c| unsafe { kod_firm_advance_month(h, c) }), 0);
    let v = view(h, 7, 0);
    // 800 workers → 16 batches (labour), 160 coal sold at 32.
    assert!(
        v.contains("\"batches\":16,\"month_capacity\":20,\"limit\":1"),
        "{v}"
    );
    assert!(v.contains("\"revenue\":5120"), "{v}");
    assert!(v.contains("\"kind\":3"), "mixed: {v}");
    assert!(
        v.contains("\"sites\":[{\"settlement\":1,\"labour\":5000,\"jobs\":800,\"workforce\":800}]")
    );
    assert!(v.ends_with("\"errors\":0}"), "{v}");

    // Ownership change and loan.
    assert_eq!(
        code_of(|c| unsafe { kod_firm_privatise(h, 1, PERSON, 5, 9_000, c) }),
        0
    );
    assert!(view(h, 7, 1).contains("\"kind\":1"));
    assert_eq!(
        code_of(|c| unsafe { kod_firm_nationalise(h, 1, 7, 0, c) }),
        0
    );
    assert!(view(h, 7, 1).contains("\"kind\":0"));
    assert_eq!(
        code_of(|c| unsafe { kod_firm_privatise(h, 1, PERSON, 5, 9_000, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_borrow(h, 1, BANK, 1, 5_000, 600, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_borrow(h, 1, WORKERS, 0, 5_000, 600, c) }),
        3
    );
    assert_eq!(
        unsafe { kod_firm_borrow(h, 1, 9, 1, 5_000, 600, ptr::null_mut()) },
        KodStatus::InvalidArgument
    );

    // Save and load keep the view.
    let save = bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
    let mut back = ptr::null_mut();
    assert_eq!(
        unsafe { kod_firm_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut back) },
        KodStatus::Ok
    );
    assert_eq!(view(back, 7, 0), view(h, 7, 0));

    // Insolvency books the loan: settled or written off.
    assert_eq!(code_of(|c| unsafe { kod_firm_liquidate(h, 1, c) }), 0);
    let v = view(h, 7, 1);
    assert!(v.contains("\"status\":1"), "{v}");
    assert!(v.contains("\"kind\":9"), "settlement booking: {v}");
    assert_eq!(code_of(|c| unsafe { kod_firm_set_wage(h, 1, 1, c) }), 4);
    unsafe {
        kod_firm_destroy(h);
        kod_firm_destroy(back);
    }
}

#[test]
fn fixture_and_links() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_firm_create_fixture(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    let v = view(h, 1, 0);
    assert!(
        v.contains("Staatliche Kohlezeche") && v.contains("\"errors\":0"),
        "{v}"
    );
    assert!(
        view(h, 1, 4).contains("\"selected\":null"),
        "firm of polity 2"
    );

    // F-21/F-19: labour is 40 % of the inhabitants, jobs the industry capacity.
    let mut s = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_create_fixture(KOD_ABI_VERSION, &mut s) },
        KodStatus::Ok
    );
    let mut count = u32::MAX;
    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, &mut count) }),
        0
    );
    assert_eq!(count, 2);
    let v = view(h, 1, 0);
    assert!(v.contains("{\"settlement\":2,\"labour\":"), "{v}");

    // #194: settlement 2 changes owner; syncing the old owner alone hands the
    // site to the new owner, whose firms may then use it.
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_transfer(s, 2, 9, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, &mut count) }),
        0
    );
    assert_eq!(count, 1);
    assert!(!view(h, 1, 0).contains("{\"settlement\":2,"), "old owner");
    let v = view(h, 9, 0);
    assert!(v.contains("{\"settlement\":2,\"labour\":"), "{v}");

    // F-16: prices of the polity's markets.
    let mut m = ptr::null_mut();
    assert_eq!(
        unsafe { kod_market_create(KOD_ABI_VERSION, &mut m) },
        KodStatus::Ok
    );
    let (wood, unit) = ("Holz", "fm");
    assert_eq!(
        code_of(|c| unsafe {
            kod_market_add_commodity(
                m,
                5,
                wood.as_ptr(),
                wood.len(),
                0,
                unit.as_ptr(),
                unit.len(),
                27,
                0,
                c,
            )
        }),
        0
    );
    let n = "Markt";
    assert_eq!(
        code_of(|c| unsafe { kod_market_add_market(m, 1, n.as_ptr(), n.len(), 1, true, c) }),
        0
    );
    assert_eq!(code_of(|c| unsafe { kod_market_seed(m, 1, 5, 300, c) }), 0);
    assert_eq!(code_of(|c| unsafe { kod_firm_sync_market(h, m, 1, c) }), 0);
    assert!(view(h, 1, 0).contains("{\"commodity\":5,\"price\":27}"));
    assert_eq!(
        unsafe { kod_firm_sync_market(h, ptr::null_mut(), 1, ptr::null_mut()) },
        KodStatus::NullPointer
    );
    unsafe {
        kod_firm_destroy(h);
        kod_settlement_destroy(s);
        kod_market_destroy(m);
    }
}

#[test]
fn null_and_abi_checks() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_firm_create(KOD_ABI_VERSION + 1, &mut h) },
        KodStatus::AbiMismatch
    );
    assert_eq!(
        unsafe { kod_firm_advance_month(ptr::null_mut(), ptr::null_mut()) },
        KodStatus::NullPointer
    );
    let junk = [1u8, 2, 3];
    assert_eq!(
        unsafe { kod_firm_load(KOD_ABI_VERSION, junk.as_ptr(), junk.len(), &mut h) },
        KodStatus::InvalidSave
    );
    unsafe { kod_firm_destroy(ptr::null_mut()) };
}

/// #207: a save that fails the check is refused before its queued commands
/// run (a queued liquidation of a firm with a negative loan used to run).
#[test]
fn invalid_save_runs_no_queued_command() {
    use kod_core::{ActorId, CommandEnvelope, SaveFile, SimDate, Simulation};
    use kod_firm::{FirmCommand, FirmDomain, Loan, Party, seed_fixture};
    let mut state = seed_fixture();
    let firm = *state.firms.keys().next().expect("firm");
    state.firms.get_mut(&firm).expect("firm").cash = 1_000;
    let id = state.next_loan;
    state.loans.insert(
        id,
        Loan {
            id,
            firm,
            creditor: Party::bank(1),
            principal: -5,
            rate_bp: 500,
        },
    );
    state.next_loan = id + 1;
    assert!(!state.check().is_empty());
    let mut sim: Simulation<FirmDomain> =
        Simulation::new(0, SimDate::new_year(2026).expect("valid"), state);
    sim.submit(CommandEnvelope {
        actor: ActorId::new(1),
        sequence: 1,
        execute_at: sim.next_tick(),
        command: FirmCommand::Liquidate(firm),
    })
    .expect("queued");
    let bytes = SaveFile::write(&sim);
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_firm_load(KOD_ABI_VERSION, bytes.as_ptr(), bytes.len(), &mut h) },
        KodStatus::InvalidSave
    );
    assert!(h.is_null());
}

/// #208: a site open to every polity (schema 1 saves) goes to the owner of
/// its settlement when another polity syncs.
#[test]
fn open_site_goes_to_the_new_owner() {
    let h = create();
    let mut s = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_create_fixture(KOD_ABI_VERSION, &mut s) },
        KodStatus::Ok
    );
    // Site without owner, as migrated from schema 1.
    assert_eq!(
        code_of(|c| unsafe { kod_firm_set_site(h, 2, 100, 10, c) }),
        0
    );
    assert!(view(h, 1, 0).contains("{\"settlement\":2,"), "open site");
    assert_eq!(
        code_of(|c| unsafe { kod_settlement_transfer(s, 2, 9, c) }),
        0
    );
    let mut count = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, &mut count) }),
        0
    );
    assert!(!view(h, 1, 0).contains("{\"settlement\":2,"), "old owner");
    assert!(view(h, 9, 0).contains("{\"settlement\":2,"), "new owner");
    unsafe {
        kod_firm_destroy(h);
        kod_settlement_destroy(s);
    }
}

/// Write a legacy Firm state layout inside the real save container.
fn save_legacy<const SCHEMA: u32>(state: kod_firm::FirmState) -> Vec<u8> {
    use kod_core::{
        ActorId, CommandError, Decode, DecodeError, Decoder, Domain, Encode, Encoder, SaveFile,
        SimDate, Simulation, TickContext,
    };
    use kod_firm::Limit;

    #[derive(Clone, Debug)]
    struct LegacyState<const SCHEMA: u32>(kod_firm::FirmState);

    impl<const SCHEMA: u32> Encode for LegacyState<SCHEMA> {
        fn encode(&self, enc: &mut Encoder) {
            let s = &self.0;
            enc.put(&s.period);
            enc.put(&s.mode);
            enc.put(&s.recipes);
            enc.put(&s.firms);
            enc.put_len(s.facilities.len());
            for (id, x) in &s.facilities {
                enc.put(id);
                enc.put(&x.id);
                enc.put(&x.firm);
                enc.put(&x.settlement);
                enc.put(&x.recipe);
                enc.put(&x.machines);
                enc.put(&x.hired);
                enc.put(&x.workers);
                enc.put(&x.built);
                enc.put(&x.batches);
                if SCHEMA == 3 {
                    enc.put(&x.capacity);
                }
                // v0.15.x only wrote limit tags 0 through 3.
                enc.put(&x.limit.map(|limit| match limit {
                    Limit::Capacity => 0u8,
                    Limit::Labour => 1,
                    Limit::Inputs => 2,
                    Limit::Funds => 3,
                    Limit::Epoch => panic!("Epoch did not exist in this legacy layout"),
                }));
            }
            enc.put(&s.loans);
            enc.put_len(s.sites.len());
            for (id, x) in &s.sites {
                enc.put(id);
                enc.put(&x.labour);
                enc.put(&x.jobs);
                if SCHEMA == 3 {
                    enc.put(&x.polity);
                }
            }
            enc.put(&s.prices);
            enc.put(&s.ledger);
            enc.put(&s.ownership_log);
            enc.put(&s.statements);
            enc.put(&s.next_facility);
            enc.put(&s.next_loan);
            enc.put(&s.mode_log);
        }
    }

    impl<const SCHEMA: u32> Decode for LegacyState<SCHEMA> {
        fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> {
            unreachable!("legacy fixture only writes saves")
        }
    }

    struct LegacyFirm<const SCHEMA: u32>;

    impl<const SCHEMA: u32> Domain for LegacyFirm<SCHEMA> {
        const SCHEMA_ID: &'static str = "kod.firm";
        const SCHEMA_VERSION: u32 = SCHEMA;
        type State = LegacyState<SCHEMA>;
        type Command = u8;
        type Event = u8;
        type Query = ();
        type Answer = ();

        fn validate(_: &Self::State, _: ActorId, _: &u8) -> Result<(), CommandError> {
            unreachable!("no commands in the legacy fixture")
        }

        fn apply(
            _: &mut Self::State,
            _: &mut TickContext<'_>,
            _: ActorId,
            _: &u8,
            _: &mut Vec<u8>,
        ) {
            unreachable!("no commands in the legacy fixture")
        }

        fn query(_: &Self::State, _: &()) {}
    }

    assert!(matches!(SCHEMA, 1 | 3));
    let (year, month) = state.period;
    let date = SimDate::new(year, month, 1).unwrap();
    SaveFile::write(&Simulation::<LegacyFirm<SCHEMA>>::new(
        0,
        date,
        LegacyState(state),
    ))
}

/// #222: v0.15.x saves can still settle a month and are rewritten as schema 4.
#[test]
fn schema_three_save_loads_and_settles_deterministically() {
    use kod_core::SaveFile;
    use kod_firm::{FirmDomain, seed_fixture};

    let initial = seed_fixture();
    let legacy = save_legacy::<3>(initial.clone());
    assert_eq!(SaveFile::parse(&legacy).unwrap().schema_version, 3);

    let run_month = || {
        let mut h = ptr::null_mut();
        assert_eq!(
            unsafe { kod_firm_load(KOD_ABI_VERSION, legacy.as_ptr(), legacy.len(), &mut h) },
            KodStatus::Ok
        );
        let loaded = bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
        assert_eq!(
            SaveFile::load::<FirmDomain>(&loaded).unwrap().state(),
            &initial
        );

        assert_eq!(code_of(|c| unsafe { kod_firm_advance_month(h, c) }), 0);
        let save = bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
        unsafe { kod_firm_destroy(h) };

        let file = SaveFile::parse(&save).unwrap();
        assert_eq!(file.schema_version, 4);
        let sim = SaveFile::load::<FirmDomain>(&save).unwrap();
        assert_eq!(sim.state().period, (1936, 5));
        assert!(sim.state().ledger.len() > initial.ledger.len());
        (sim.state().clone(), file.state_hash)
    };

    assert_eq!(run_month(), run_month());
}

/// #213: a migrated ownerless site must lose its workforce even when a
/// different polity syncs and the settlement no longer exists.
#[test]
fn unrelated_sync_clears_a_schema_one_site_missing_its_settlement() {
    use kod_core::SaveFile;
    use kod_firm::{FirmDomain, MISSING_SETTLEMENT_POLITY};

    let h = create();
    let mut s = ptr::null_mut();
    let missing = 999;
    let empty_legacy_site = 998;
    assert_eq!(
        unsafe { kod_settlement_create_fixture(KOD_ABI_VERSION, &mut s) },
        KodStatus::Ok
    );
    coal_mine(h);
    assert_eq!(found(h, 1, 7, &[POLITY], &[7], &[10_000]), 0);
    assert_eq!(
        code_of(|c| unsafe { kod_firm_set_site(h, missing, 100, 100, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, missing, 1, 1, c, ptr::null_mut()) }),
        0
    );
    assert_eq!(code_of(|c| unsafe { kod_firm_advance_month(h, c) }), 0);
    assert_eq!(
        code_of(|c| unsafe { kod_firm_set_site(h, empty_legacy_site, 0, 0, c) }),
        0
    );
    let mut empty_facility = 0;
    assert_eq!(
        code_of(|c| unsafe {
            kod_firm_build_facility(h, 1, empty_legacy_site, 1, 1, c, &mut empty_facility)
        }),
        0
    );

    let current = bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
    let sim = SaveFile::load::<FirmDomain>(&current).unwrap();
    let legacy = save_legacy::<1>(sim.state().clone());
    unsafe { kod_firm_destroy(h) };

    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_firm_load(KOD_ABI_VERSION, legacy.as_ptr(), legacy.len(), &mut h) },
        KodStatus::Ok
    );
    assert!(view(h, 7, 1).contains("\"workers\":100,\"batches\":2"));
    assert_eq!(
        code_of(|c| unsafe { kod_firm_invest(h, empty_facility, 1, c) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, ptr::null_mut()) }),
        0
    );
    assert!(!view(h, 7, 1).contains("{\"settlement\":999,\"labour\":"));
    let current = bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
    let before = SaveFile::load::<FirmDomain>(&current).unwrap();
    let site = before.state().sites[&missing];
    assert_eq!(site.polity, MISSING_SETTLEMENT_POLITY);
    assert_eq!((site.labour, site.jobs), (0, 0));
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, missing, 1, 1, c, ptr::null_mut()) }),
        4
    );
    let error = bytes(|b, c, l| unsafe { kod_ffi::kod_last_error(b, c, l) });
    assert_eq!(error, b"conflict: settlement no longer exists");
    assert_eq!(code_of(|c| unsafe { kod_firm_invest(h, 1, 1, c) }), 4);
    let error = bytes(|b, c, l| unsafe { kod_ffi::kod_last_error(b, c, l) });
    assert_eq!(error, b"conflict: settlement no longer exists");
    let current = bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
    let after = SaveFile::load::<FirmDomain>(&current).unwrap();
    assert_eq!(before.state(), after.state());
    assert_eq!(code_of(|c| unsafe { kod_firm_advance_month(h, c) }), 0);
    assert!(view(h, 7, 1).contains("\"workers\":0,\"batches\":0"));

    let name = b"Pruefort";
    let found_settlement = |polity, c| unsafe {
        kod_settlement_found(
            s,
            missing,
            name.as_ptr(),
            name.len(),
            polity,
            1,
            0,
            &0,
            &10,
            1,
            c,
        )
    };
    assert_eq!(
        code_of(|c| found_settlement(MISSING_SETTLEMENT_POLITY, c)),
        3
    );
    assert_eq!(code_of(|c| found_settlement(7, c)), 0);
    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, ptr::null_mut()) }),
        0
    );
    assert_eq!(code_of(|c| unsafe { kod_firm_invest(h, 1, 1, c) }), 0);
    unsafe {
        kod_firm_destroy(h);
        kod_settlement_destroy(s);
    }
}

#[test]
fn settlement_sync_rejects_build_at_previously_unseen_site() {
    let h = create();
    let mut s = ptr::null_mut();
    assert_eq!(
        unsafe { kod_settlement_create_fixture(KOD_ABI_VERSION, &mut s) },
        KodStatus::Ok
    );
    coal_mine(h);
    assert_eq!(found(h, 1, 1, &[POLITY], &[1], &[10_000]), 0);

    // The standalone registry can build and expand at an ownerless site.
    let mut facility = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, 900, 1, 1, c, &mut facility) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_invest(h, facility, 1, c) }),
        0
    );

    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, ptr::null_mut()) }),
        0
    );
    let save = || bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
    let before = save();
    let mut built = u32::MAX;
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, 901, 1, 1, c, &mut built) }),
        4
    );
    assert_eq!(built, 0);
    assert_eq!(
        code_of(|c| unsafe { kod_firm_invest(h, facility, 1, c) }),
        4
    );
    let error = bytes(|b, c, l| unsafe { kod_ffi::kod_last_error(b, c, l) });
    assert_eq!(error, b"conflict: settlement no longer exists");
    assert_eq!(save(), before);

    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, 1, 1, 1, c, &mut built) }),
        0
    );
    assert_ne!(built, 0);
    assert_eq!(code_of(|c| unsafe { kod_firm_invest(h, built, 1, c) }), 0);
    unsafe {
        kod_firm_destroy(h);
        kod_settlement_destroy(s);
    }
}

#[test]
fn unrelated_sync_marks_missing_foreign_facility_site_without_a_site_entry() {
    use kod_core::SaveFile;
    use kod_firm::{FirmDomain, MISSING_SETTLEMENT_POLITY};

    let h = create();
    let mut s = ptr::null_mut();
    let missing = 999;
    assert_eq!(
        unsafe { kod_settlement_create_fixture(KOD_ABI_VERSION, &mut s) },
        KodStatus::Ok
    );
    coal_mine(h);
    assert_eq!(found(h, 1, 7, &[POLITY], &[7], &[10_000]), 0);
    let mut facility = 0;
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, missing, 1, 1, c, &mut facility) }),
        0
    );
    let save = || bytes(|b, c, l| unsafe { kod_firm_save(h, b, c, l) });
    let before = SaveFile::load::<FirmDomain>(&save()).unwrap();
    assert!(!before.state().sites.contains_key(&missing));

    assert_eq!(
        code_of(|c| unsafe { kod_firm_sync_settlement(h, s, 1, c, ptr::null_mut()) }),
        0
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_build_facility(h, 1, missing, 1, 1, c, ptr::null_mut()) }),
        4
    );
    assert_eq!(
        code_of(|c| unsafe { kod_firm_invest(h, facility, 1, c) }),
        4
    );
    let error = bytes(|b, c, l| unsafe { kod_ffi::kod_last_error(b, c, l) });
    assert_eq!(error, b"conflict: settlement no longer exists");
    let after = SaveFile::load::<FirmDomain>(&save()).unwrap();
    let site = after.state().sites[&missing];
    assert_eq!(site.polity, MISSING_SETTLEMENT_POLITY);
    assert_eq!((site.labour, site.jobs), (0, 0));
    unsafe {
        kod_firm_destroy(h);
        kod_settlement_destroy(s);
    }
}
