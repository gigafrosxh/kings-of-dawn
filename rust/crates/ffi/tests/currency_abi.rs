//! F-14 currencies and central banks through the C ABI.

use std::ptr;

use kod_core::{ActorId, CommandEnvelope, SaveFile, SimDate, Simulation};
use kod_currency::{CurrencyCode, CurrencyCommand, CurrencyDomain, seed_fixture};
use kod_ffi::currency::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus, kod_last_error};

struct Currency(*mut KodCurrency);

impl Drop for Currency {
    fn drop(&mut self) {
        unsafe { kod_currency_destroy(self.0) };
    }
}

fn bytes(f: impl Fn(*mut u8, usize, *mut usize) -> KodStatus) -> Vec<u8> {
    let mut len = 0;
    assert_eq!(f(ptr::null_mut(), 0, &mut len), KodStatus::BufferTooSmall);
    let mut buf = vec![0; len];
    assert_eq!(f(buf.as_mut_ptr(), buf.len(), &mut len), KodStatus::Ok);
    assert_eq!(buf.len(), len);
    buf
}

fn last_error() -> String {
    String::from_utf8(bytes(|buf, cap, len| unsafe {
        kod_last_error(buf, cap, len)
    }))
    .unwrap()
}

impl Currency {
    fn seed() -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_currency_create_fixture(KOD_ABI_VERSION, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn sandbox() -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_currency_create(KOD_ABI_VERSION, 1, 1500, 7, &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn load(save: &[u8]) -> Self {
        let mut h = Self(ptr::null_mut());
        assert_eq!(
            unsafe { kod_currency_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut h.0) },
            KodStatus::Ok
        );
        h
    }

    fn command(&self, call: impl FnOnce(*mut KodCurrency, *mut u32) -> KodStatus) -> u32 {
        let mut code = u32::MAX;
        assert_eq!(call(self.0, &mut code), KodStatus::Ok, "{}", last_error());
        code
    }

    fn apply(&self, call: impl FnOnce(*mut KodCurrency, *mut u32) -> KodStatus) {
        assert_eq!(self.command(call), 0, "{}", last_error());
    }

    fn view(&self, polity: u32) -> String {
        String::from_utf8(bytes(|buf, cap, len| unsafe {
            kod_currency_view_json(self.0, polity, buf, cap, len)
        }))
        .unwrap()
    }

    fn save(&self) -> Vec<u8> {
        bytes(|buf, cap, len| unsafe { kod_currency_save(self.0, buf, cap, len) })
    }

    fn define_coin(&self, code: &[u8], name: &str) {
        let coin = KodCurrencyDenomination {
            amount: 100,
            kind: 0,
            obverse: ptr::null(),
            obverse_len: 0,
            reverse: ptr::null(),
            reverse_len: 0,
        };
        self.apply(|h, out| unsafe {
            kod_currency_define(
                h,
                code.as_ptr(),
                code.len(),
                name.as_ptr(),
                name.len(),
                &coin,
                1,
                3,
                0,
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                out,
            )
        });
    }
}

const IKR: &[u8] = b"IKR";
const SLR: &[u8] = b"SLR";

#[test]
fn empty_registry_commands_and_save_roundtrip() {
    let h = Currency::sandbox();
    assert_eq!(
        h.view(1),
        r#"{"period":[1500,7],"mode":1,"polity":1,"available_bank_regimes":[0,1,2,3,4],"barter_available":true,"currencies":[],"banks":[],"selected":null,"payments":null,"events":[]}"#
    );

    let name = "Krone \"Nord\" \\ Süd";
    let obverse = "Berg";
    let reverse = "Brücke";
    let coin = KodCurrencyDenomination {
        amount: 100,
        kind: 0,
        obverse: ptr::null(),
        obverse_len: 0,
        reverse: ptr::null(),
        reverse_len: 0,
    };
    let denominations = [
        coin,
        KodCurrencyDenomination {
            amount: 1000,
            kind: 1,
            obverse: obverse.as_ptr(),
            obverse_len: obverse.len(),
            reverse: reverse.as_ptr(),
            reverse_len: reverse.len(),
        },
    ];
    h.apply(|h, out| unsafe {
        kod_currency_define(
            h,
            IKR.as_ptr(),
            IKR.len(),
            name.as_ptr(),
            name.len(),
            denominations.as_ptr(),
            denominations.len(),
            3,
            0,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            out,
        )
    });
    h.apply(|h, out| unsafe { kod_currency_adopt(h, 1, IKR.as_ptr(), IKR.len(), out) });
    h.apply(|h, out| unsafe { kod_currency_adjust_supply(h, IKR.as_ptr(), IKR.len(), 1000, out) });
    h.apply(|h, out| unsafe { kod_currency_allocate(h, 1, 200, out) });
    h.apply(|h, out| unsafe { kod_currency_set_policy_rate(h, IKR.as_ptr(), IKR.len(), 250, out) });
    let rate = b"1.234567891";
    h.apply(|h, out| unsafe {
        kod_currency_set_quote(h, IKR.as_ptr(), IKR.len(), rate.as_ptr(), rate.len(), out)
    });

    let save = h.save();
    let snapshot = concat!(
        r#"{"period":[1500,7],"mode":1,"polity":1,"available_bank_regimes":[0,1,2,3,4],"barter_available":true,"currencies":[{"code":"IKR","name":"Krone \"Nord\" \\ Süd","#,
        r#""adoptable":false,"balance":200,"denominations":{"100":{"kind":"coin"},"1000":{"kind":"banknote","design":{"obverse":"Berg","reverse":"Brücke"}}}}],"#,
        r#""banks":[{"currency":"IKR","regime":{"kind":"flexible"},"supply_adjustable":true,"policy_rate_bp":250,"money_supply":1000,"#,
        r#""circulation_inventory":800,"reserves":[],"quote":{"currency":"IKR","reference_per_unit":1.234567891},"can_set_quote":true,"set_quote_reason":null}],"#,
        r#""selected":{"polity":1,"currency":"IKR","regime":{"kind":"flexible"},"balance":200,"#,
        r#""quote":{"currency":"IKR","reference_per_unit":1.234567891}},"payments":null,"events":["#,
    );
    assert_eq!(
        h.view(1),
        format!(
            r#"{snapshot}{{"kind":"quote_changed","quote":{{"currency":"IKR","reference_per_unit":1.234567891}}}}]}}"#
        )
    );
    assert_eq!(
        h.save(),
        save,
        "reading the snapshot must not mutate the registry"
    );

    let restored = Currency::load(&save);
    assert_eq!(restored.view(1), format!("{snapshot}]}}"));
    assert_eq!(restored.save(), save);
    assert!(restored.view(2).contains(r#""adoptable":false"#));
    restored.apply(|h, out| unsafe { kod_currency_adopt_barter(h, 1, out) });
    assert!(restored.view(1).contains(r#""selected":{"polity":1,"currency":null,"regime":{"kind":"barter"},"balance":0,"quote":null}"#));
    assert!(
        restored
            .view(1)
            .contains(r#""adoptable":true,"balance":200,"denominations""#)
    );
    restored.apply(|h, out| unsafe { kod_currency_adopt(h, 1, IKR.as_ptr(), IKR.len(), out) });
    assert!(restored.view(1).contains(
        r#""selected":{"polity":1,"currency":"IKR","regime":{"kind":"flexible"},"balance":200,"#
    ));
}

#[test]
fn errors_use_firm_status_and_message_conventions() {
    let mut out = ptr::null_mut();
    let mut code = u32::MAX;
    let mut len = 0;
    unsafe {
        assert_eq!(
            kod_currency_create_fixture(KOD_ABI_VERSION + 1, &mut out),
            KodStatus::AbiMismatch
        );
        assert!(last_error().contains("ABI version"));
        assert_eq!(
            kod_currency_create(KOD_ABI_VERSION, 2, 1950, 1, &mut out),
            KodStatus::InvalidArgument
        );
        assert_eq!(last_error(), "unknown mode");
        assert_eq!(
            kod_currency_create(KOD_ABI_VERSION, 0, 1950, 13, &mut out),
            KodStatus::InvalidArgument
        );
        assert_eq!(last_error(), "invalid argument: period");
        assert_eq!(
            kod_currency_create_fixture(KOD_ABI_VERSION, ptr::null_mut()),
            KodStatus::NullPointer
        );
        assert_eq!(
            kod_currency_view_json(out, 1, ptr::null_mut(), 0, &mut len),
            KodStatus::NullPointer
        );
        assert_eq!(last_error(), "null handle");
        let bad_save = b"bad save";
        assert_eq!(
            kod_currency_load(KOD_ABI_VERSION, bad_save.as_ptr(), bad_save.len(), &mut out),
            KodStatus::InvalidSave
        );
        assert!(!last_error().is_empty());
        assert!(out.is_null());
        kod_currency_destroy(out);
    }

    let h = Currency::seed();
    let saved = h.save();
    unsafe {
        assert_eq!(
            kod_currency_set_policy_rate(h.0, ptr::null(), IKR.len(), 250, &mut code),
            KodStatus::NullPointer
        );
        assert_eq!(last_error(), "null string");
        assert_eq!(code, u32::MAX);
        for (bad, expected) in [
            (&b"\xff"[..], "string is not UTF-8"),
            (&b"ikR"[..], "invalid argument: currency code"),
            (&b"IK"[..], "invalid argument: currency code"),
        ] {
            assert_eq!(
                kod_currency_set_policy_rate(h.0, bad.as_ptr(), bad.len(), 250, &mut code),
                KodStatus::InvalidArgument
            );
            assert_eq!(last_error(), expected);
            assert_eq!(
                kod_currency_last_error_reason(),
                if bad == b"\xff" {
                    KodCurrencyErrorReason::Unspecified
                } else {
                    KodCurrencyErrorReason::CurrencyCode
                }
            );
            assert_eq!(code, u32::MAX);
        }
        let rate = b"1.1234567891";
        assert_eq!(
            kod_currency_set_quote(
                h.0,
                IKR.as_ptr(),
                IKR.len(),
                rate.as_ptr(),
                rate.len(),
                &mut code
            ),
            KodStatus::InvalidArgument
        );
        assert_eq!(last_error(), "invalid argument: rate");
        assert_eq!(
            kod_currency_last_error_reason(),
            KodCurrencyErrorReason::Rate
        );
        assert_eq!(
            kod_currency_set_regime(
                h.0,
                IKR.as_ptr(),
                IKR.len(),
                u8::MAX,
                0,
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                &mut code,
            ),
            KodStatus::InvalidArgument
        );
        assert_eq!(last_error(), "unknown monetary regime");
        assert_eq!(
            kod_currency_last_error_reason(),
            KodCurrencyErrorReason::Unspecified
        );
        assert_eq!(
            kod_currency_advance_month(
                h.0,
                1950,
                13,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
                &mut code
            ),
            KodStatus::InvalidArgument
        );
        assert_eq!(last_error(), "month must be 1-12");
        assert_eq!(
            kod_currency_advance_month(
                h.0,
                1950,
                1,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                1,
                &mut code
            ),
            KodStatus::NullPointer
        );
        assert_eq!(last_error(), "null array");
        assert_eq!(code, u32::MAX);
        let mut tiny = [0];
        assert_eq!(
            kod_currency_view_json(h.0, 1, tiny.as_mut_ptr(), tiny.len(), &mut len),
            KodStatus::BufferTooSmall
        );
        assert!(len > tiny.len());
        assert_eq!(
            kod_currency_save(h.0, ptr::null_mut(), 0, ptr::null_mut()),
            KodStatus::NullPointer
        );
    }
    assert_eq!(
        h.command(|h, out| unsafe { kod_currency_set_policy_rate(h, b"XXX".as_ptr(), 3, 20, out) }),
        2
    );
    assert!(last_error().starts_with("unknown target:"));
    assert_eq!(
        h.command(|h, out| unsafe {
            kod_currency_set_policy_rate(h, IKR.as_ptr(), IKR.len(), 6000, out)
        }),
        3
    );
    assert_eq!(last_error(), "invalid argument: policy rate");
    assert_eq!(
        kod_currency_last_error_reason(),
        KodCurrencyErrorReason::PolicyRate
    );
    assert_eq!(
        h.command(|h, out| unsafe { kod_currency_adopt(h, 1, SLR.as_ptr(), SLR.len(), out) }),
        4
    );
    assert!(last_error().starts_with("conflict:"));
    assert_eq!(h.save(), saved);
}

#[test]
fn realism_rejects_manual_quotes() {
    let h = Currency::seed();
    let before = h.view(1);
    assert!(before.contains(r#""mode":0"#));
    assert!(before.contains(r#""can_set_quote":false,"set_quote_reason":"realism""#));
    assert!(before.contains(r#""selected":{"polity":1,"currency":"IKR""#));
    let rate = b"1.24";
    assert_eq!(
        h.command(|h, out| unsafe {
            kod_currency_set_quote(h, IKR.as_ptr(), IKR.len(), rate.as_ptr(), rate.len(), out)
        }),
        1
    );
    assert_eq!(last_error(), "unauthorized");
    assert_eq!(
        kod_currency_last_error_reason(),
        KodCurrencyErrorReason::Unauthorized
    );
    assert_eq!(h.view(1), before);
}

#[test]
fn sandbox_snapshot_and_command_agree_on_fixed_parity() {
    let h = Currency::sandbox();
    h.define_coin(IKR, "Eisenkrone");
    h.define_coin(SLR, "Silberlorbeer");
    h.apply(|h, out| unsafe {
        kod_currency_set_reserve(
            h,
            IKR.as_ptr(),
            IKR.len(),
            2,
            SLR.as_ptr(),
            SLR.len(),
            100,
            out,
        )
    });

    for (regime, value, anchor, parity, adjustable) in [
        (0, 2, b"".as_slice(), b"".as_slice(), false),
        (1, 3, b"".as_slice(), b"".as_slice(), false),
        (4, 0, SLR, b"1".as_slice(), true),
    ] {
        h.apply(|h, out| unsafe {
            kod_currency_set_regime(
                h,
                IKR.as_ptr(),
                IKR.len(),
                regime,
                value,
                0,
                anchor.as_ptr(),
                anchor.len(),
                parity.as_ptr(),
                parity.len(),
                out,
            )
        });
        let view = h.view(1);
        let (_, banks) = view
            .split_once(r#""banks":[{"currency":"IKR","regime":"#)
            .unwrap();
        let (first_bank, second_bank) =
            banks.split_once(r#",{"currency":"SLR","regime":"#).unwrap();
        assert!(first_bank.contains(&format!(r#""supply_adjustable":{adjustable}"#)));
        assert!(second_bank.contains(r#""supply_adjustable":true"#));
        assert!(first_bank.contains(r#""can_set_quote":false,"set_quote_reason":"regime_parity""#));
        assert_eq!(
            h.command(|h, out| unsafe {
                kod_currency_set_quote(h, IKR.as_ptr(), IKR.len(), b"1.24".as_ptr(), 4, out)
            }),
            4
        );
        assert_eq!(
            kod_currency_last_error_reason(),
            KodCurrencyErrorReason::RegimeParity
        );
        assert_eq!(
            h.command(|h, out| unsafe {
                kod_currency_adjust_supply(h, IKR.as_ptr(), IKR.len(), 100, out)
            }),
            if adjustable { 0 } else { 4 }
        );
    }
}

#[test]
fn january_1936_currency_check_fixture_changes_quote_and_books_flows() {
    let mut h = Currency(ptr::null_mut());
    assert_eq!(
        unsafe { kod_currency_create(KOD_ABI_VERSION, 0, 1936, 1, &mut h.0) },
        KodStatus::Ok
    );
    h.define_coin(IKR, "Eisenkrone");
    h.apply(|h, out| unsafe { kod_currency_adopt(h, 1, IKR.as_ptr(), IKR.len(), out) });
    h.apply(|h, out| unsafe { kod_currency_set_policy_rate(h, IKR.as_ptr(), IKR.len(), 400, out) });
    h.apply(|h, out| unsafe {
        kod_currency_set_reserve(h, IKR.as_ptr(), IKR.len(), 0, ptr::null(), 0, 125000, out)
    });
    h.apply(|h, out| unsafe { kod_currency_advance_month(h, 1936, 1, &1, &2500, &-750, 1, out) });
    let view = h.view(1);
    assert!(view.starts_with(r#"{"period":[1936,2]"#));
    assert!(view.contains(r#""quote":{"currency":"IKR","reference_per_unit":1.112}"#));
    assert!(view.contains(concat!(
        r#""payments":{"period":[1936,1],"currency":"IKR","trade_balance":2500,"reported_capital":-750,"#,
        r#""settlement_capital":-1750,"capital_account":-2500,"reserve_change":0,"total":0}"#,
    )));
}

#[test]
fn bank_regimes_in_view_follow_the_realism_era() {
    for (year, expected) in [
        (1500, "[0,2]"),
        (1936, "[0,1,2,3]"),
        (1950, "[0,1,2,3,4]"),
        (1972, "[0,2,3,4]"),
    ] {
        let mut h = Currency(ptr::null_mut());
        assert_eq!(
            unsafe { kod_currency_create(KOD_ABI_VERSION, 0, year, 1, &mut h.0) },
            KodStatus::Ok
        );
        let view = h.view(1);
        assert!(view.contains(&format!(r#""available_bank_regimes":{expected}"#)));
        assert!(view.contains(r#""barter_available":true"#));
    }
}

#[test]
fn peg_break_appears_with_reserve_drawdown_and_payments() {
    let h = Currency::seed();
    h.apply(|h, out| unsafe {
        kod_currency_set_reserve(
            h,
            IKR.as_ptr(),
            IKR.len(),
            2,
            SLR.as_ptr(),
            SLR.len(),
            250,
            out,
        )
    });
    h.apply(|h, out| unsafe {
        kod_currency_set_regime(
            h,
            IKR.as_ptr(),
            IKR.len(),
            4,
            0,
            0,
            SLR.as_ptr(),
            SLR.len(),
            b"1".as_ptr(),
            1,
            out,
        )
    });
    let pegged = h.view(1);
    assert!(pegged.contains(
        r#""banks":[{"currency":"IKR","regime":{"kind":"peg","anchor":"SLR","anchor_per_unit":1}"#
    ));
    assert!(pegged.contains(
        r#""reserves":[{"asset":{"kind":"foreign_exchange","currency":"SLR"},"amount":250}]"#
    ));

    h.apply(|h, out| unsafe {
        kod_currency_advance_month(
            h,
            1950,
            1,
            [1].as_ptr(),
            [-400].as_ptr(),
            [0].as_ptr(),
            1,
            out,
        )
    });
    let view = h.view(1);
    assert!(view.starts_with(r#"{"period":[1950,2]"#));
    let (_, bank) = view
        .split_once(r#""banks":[{"currency":"IKR","regime":{"kind":"flexible"}"#)
        .unwrap();
    let (_, quote) = bank
        .split_once(r#""reserves":[],"quote":{"currency":"IKR","reference_per_unit":"#)
        .unwrap();
    let (price, _) = quote.split_once('}').unwrap();
    assert!(price.parse::<f64>().unwrap() < 1.0);

    assert!(view.contains(concat!(
        r#""payments":{"period":[1950,1],"currency":"IKR","trade_balance":-400,"reported_capital":0,"#,
        r#""settlement_capital":150,"capital_account":150,"reserve_change":250,"total":0}"#,
    )));
    let (snapshot, events) = view.rsplit_once(r#","events":["#).unwrap();
    assert!(events.contains(r#"{"kind":"peg_broken","currency":"IKR"}"#));
    assert!(events.contains(r#"{"kind":"month_closed","period":[1950,1]}"#));
    assert_eq!(h.view(1), view);
    assert_eq!(
        Currency::load(&h.save()).view(1),
        format!(r#"{snapshot},"events":[]}}"#)
    );
}

#[test]
fn exchange_reform_and_union_report_typed_events() {
    let h = Currency::seed();
    let rate = b"1.5";
    let before = h.save();
    assert_eq!(
        h.command(|h, out| unsafe {
            kod_currency_reform(
                h,
                1,
                SLR.as_ptr(),
                SLR.len(),
                rate.as_ptr(),
                rate.len(),
                out,
            )
        }),
        4
    );
    assert_eq!(
        kod_currency_last_error_reason(),
        KodCurrencyErrorReason::SuccessorInUse
    );
    assert_eq!(h.save(), before);

    h.apply(|h, out| unsafe {
        kod_currency_exchange(
            h,
            1,
            IKR.as_ptr(),
            IKR.len(),
            SLR.as_ptr(),
            SLR.len(),
            100,
            out,
        )
    });
    let view = h.view(1);
    assert!(view.contains(
        r#"{"kind":"exchanged","polity":1,"from":"IKR","to":"SLR","paid":100,"received":100}"#
    ));
    assert!(view.contains(r#","balance":9900,"denominations":{"#));
    assert!(view.contains(r#","balance":100,"denominations":{"#));

    let successor = b"NCR";
    let name = b"New Crown";
    let coin = KodCurrencyDenomination {
        amount: 100,
        kind: 0,
        obverse: ptr::null(),
        obverse_len: 0,
        reverse: ptr::null(),
        reverse_len: 0,
    };
    h.apply(|h, out| unsafe {
        kod_currency_define(
            h,
            successor.as_ptr(),
            successor.len(),
            name.as_ptr(),
            name.len(),
            &coin,
            1,
            3,
            0,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            out,
        )
    });
    h.apply(|h, out| unsafe {
        kod_currency_adjust_supply(h, successor.as_ptr(), successor.len(), 20_000, out)
    });
    h.apply(|h, out| unsafe {
        kod_currency_reform(
            h,
            1,
            successor.as_ptr(),
            successor.len(),
            rate.as_ptr(),
            rate.len(),
            out,
        )
    });
    assert!(h.view(1).contains(
        r#"{"kind":"reformed","polity":1,"from":"IKR","to":"NCR","paid":9900,"received":14850}"#
    ));

    let members = [2, 1];
    h.apply(|h, out| unsafe {
        kod_currency_form_union(
            h,
            IKR.as_ptr(),
            IKR.len(),
            members.as_ptr(),
            members.len(),
            out,
        )
    });
    assert!(
        h.view(1)
            .contains(r#"{"kind":"union_formed","currency":"IKR","members":[1,2]}"#)
    );
    for (polity, balance) in [(1, 14850), (2, 10000)] {
        assert!(h.view(polity).contains(&format!(
            r#""selected":{{"polity":{polity},"currency":"IKR","regime":{{"kind":"union"}},"balance":{balance},"#
        )));
    }
}

#[test]
fn load_rejects_pending_commands() {
    let date = SimDate::new(1950, 1, 1).unwrap();
    let mut sim = Simulation::<CurrencyDomain>::new(0, date, seed_fixture());
    sim.submit(CommandEnvelope {
        actor: ActorId::new(1),
        sequence: 1,
        execute_at: sim.next_tick(),
        command: CurrencyCommand::SetPolicyRate {
            currency: CurrencyCode::new(*b"IKR").unwrap(),
            rate_bp: 250,
        },
    })
    .unwrap();
    let save = SaveFile::write(&sim);
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_currency_load(KOD_ABI_VERSION, save.as_ptr(), save.len(), &mut h) },
        KodStatus::InvalidSave
    );
    assert!(h.is_null());
    assert_eq!(last_error(), "save contains pending currency commands");
}

#[test]
fn commodity_regimes_require_an_id_from_the_market_catalog() {
    use kod_ffi::market::*;

    let h = Currency::sandbox();
    let mut markets = ptr::null_mut();
    let id = 77;
    assert_eq!(
        unsafe { kod_market_create(KOD_ABI_VERSION, &mut markets) },
        KodStatus::Ok,
    );
    let coin = KodCurrencyDenomination {
        amount: 100,
        kind: 0,
        obverse: ptr::null(),
        obverse_len: 0,
        reverse: ptr::null(),
        reverse_len: 0,
    };
    let define = || {
        h.command(|h, out| unsafe {
            kod_currency_define(
                h,
                IKR.as_ptr(),
                IKR.len(),
                b"Krone".as_ptr(),
                5,
                &coin,
                1,
                2,
                id,
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                out,
            )
        })
    };
    let set_regime = |kind, commodity| {
        h.command(|h, out| unsafe {
            kod_currency_set_regime(
                h,
                IKR.as_ptr(),
                IKR.len(),
                kind,
                commodity,
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                out,
            )
        })
    };
    assert_eq!(
        unsafe { kod_currency_sync_market(h.0, markets) },
        KodStatus::Ok
    );
    let before = h.save();
    assert_eq!(define(), 3);
    assert_eq!(
        kod_currency_last_error_reason(),
        KodCurrencyErrorReason::CommodityId
    );
    assert_eq!(h.save(), before);

    let mut result = u32::MAX;
    assert_eq!(
        unsafe {
            kod_market_add_commodity(
                markets,
                id,
                b"Salz".as_ptr(),
                4,
                0,
                b"t".as_ptr(),
                1,
                25,
                1,
                &mut result,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(result, 0);
    assert_eq!(
        unsafe { kod_currency_sync_market(h.0, markets) },
        KodStatus::Ok
    );
    assert_eq!(define(), 0);
    assert_eq!(set_regime(3, 0), 0);
    let before = h.save();
    assert_eq!(set_regime(2, id + 1), 3);
    assert_eq!(
        kod_currency_last_error_reason(),
        KodCurrencyErrorReason::CommodityId
    );
    assert_eq!(h.save(), before);
    assert_eq!(set_regime(2, id), 0);
    unsafe { kod_market_destroy(markets) };
}

#[test]
fn legacy_commodity_regime_can_be_reapplied_after_schema_one_load() {
    use kod_currency::MonetaryRegime;

    let mut state = seed_fixture();
    let currency = CurrencyCode::new(*b"IKR").unwrap();
    let regime = MonetaryRegime::Commodity {
        commodity: u32::MAX,
    };
    state
        .execute(&CurrencyCommand::SetRegime { currency, regime })
        .unwrap();
    let (year, month) = state.period();
    let sim = Simulation::<CurrencyDomain>::new(0, SimDate::new(year, month, 1).unwrap(), state);
    let save = SaveFile::write(&sim);
    assert_eq!(SaveFile::parse(&save).unwrap().schema_version, 1);
    let restored = Currency::load(&save);
    let before = restored.save();
    let set_regime = |commodity| {
        restored.command(|h, out| unsafe {
            kod_currency_set_regime(
                h,
                IKR.as_ptr(),
                IKR.len(),
                2,
                commodity,
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                out,
            )
        })
    };
    assert_eq!(set_regime(u32::MAX), 0);
    assert_eq!(restored.save(), before);
    assert_eq!(set_regime(u32::MAX - 1), 3);
    assert_eq!(
        kod_currency_last_error_reason(),
        KodCurrencyErrorReason::CommodityId
    );
    assert_eq!(restored.save(), before);
    let roundtrip = SaveFile::load::<CurrencyDomain>(&before).unwrap();
    assert_eq!(roundtrip.state().bank(currency).unwrap().regime, regime);
    assert_eq!(roundtrip.state(), sim.state());
}
