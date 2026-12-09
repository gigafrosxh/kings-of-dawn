use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

use crate::ledger::Balances;
use crate::state::{Bank, Economy, FxSettlement, JournalEntry};
use crate::*;

macro_rules! struct_codec {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                $(out.put(&self.$field);)+
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                Ok(Self { $($field: input.get()?,)+ })
            }
        }
    };
}

macro_rules! tagged {
    ($name:ident { $($tag:literal => $variant:ident $({ $($field:ident),+ })?),+ $(,)? }) => {
        impl Encode for $name {
            fn encode(&self, out: &mut Encoder) {
                match self {
                    $(Self::$variant $({ $($field),+ })? => {
                        out.put(&($tag as u8));
                        $($(out.put($field);)+)?
                    })+
                }
            }
        }

        impl Decode for $name {
            fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
                match input.get::<u8>()? {
                    $($tag => Ok(Self::$variant $({ $($field: input.get()?),+ })?),)+
                    tag => Err(DecodeError::InvalidTag { ty: stringify!($name), tag: u32::from(tag) }),
                }
            }
        }
    };
}

impl Encode for CurrencyCode {
    fn encode(&self, out: &mut Encoder) {
        out.put_raw(&self.bytes());
    }
}

impl Decode for CurrencyCode {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let bytes = input.take(3)?.try_into().expect("three bytes");
        Self::new(bytes).map_err(|_| DecodeError::Invalid("currency code"))
    }
}

tagged!(Denomination {
    0 => Coin,
    1 => Banknote { design },
});
struct_codec!(NoteDesign { obverse, reverse });
struct_codec!(Currency {
    code,
    name,
    denominations
});
tagged!(ReserveAsset {
    0 => Gold,
    1 => Silver,
    2 => ForeignExchange { currency },
});
tagged!(MonetaryRegime {
    0 => Metal { asset, units_per_reserve },
    1 => GoldStandard { units_per_reserve },
    2 => Commodity { commodity },
    3 => Flexible,
    4 => Peg { anchor, anchor_per_unit },
    5 => Union,
    6 => Barter,
});
tagged!(Mode { 0 => Realism, 1 => Sandbox });
struct_codec!(FxQuote {
    currency,
    reference_per_unit
});
struct_codec!(ExternalFlows {
    trade_balance,
    capital_flow
});
struct_codec!(BalanceOfPayments {
    period,
    currency,
    trade_balance,
    reported_capital,
    settlement_capital,
    reserve_change
});

tagged!(CurrencyCommand {
    0 => Define { currency, regime },
    1 => Adopt { polity, currency },
    2 => AdoptBarter { polity },
    3 => SetRegime { currency, regime },
    4 => SetPolicyRate { currency, rate_bp },
    5 => SetReserve { currency, asset, amount },
    6 => AdjustSupply { currency, change },
    7 => Allocate { polity, amount },
    8 => SetQuote { quote },
    9 => Exchange { polity, from, to, amount },
    10 => Reform { polity, successor, successor_per_old },
    11 => FormUnion { currency, members },
    12 => AdvanceMonth { period, flows },
});
tagged!(CurrencyEvent {
    0 => BankChanged { currency },
    1 => Adopted { polity, currency },
    2 => QuoteChanged { quote },
    3 => PegBroken { currency },
    4 => RegimeChanged { currency, regime },
    5 => Exchanged { polity, from, to, paid, received },
    6 => Reformed { polity, from, to, paid, received },
    7 => UnionFormed { currency, members },
    8 => MonthClosed { period },
    9 => MonthSkipped { period },
});
tagged!(Unit { 0 => Currency { currency }, 1 => Reference });
tagged!(Account {
    0 => MonetaryBase,
    1 => Circulation,
    2 => Wallet { polity },
    3 => Reserve { bank, asset },
    4 => ReserveCounterparty,
});
tagged!(BookingKind {
    0 => Supply,
    1 => Allocation,
    2 => Exchange,
    3 => Reform,
    4 => ReservePolicy,
    5 => Intervention { polity },
    6 => ExchangeReserve,
});
struct_codec!(Booking {
    period,
    unit,
    kind,
    debit,
    credit,
    amount
});
struct_codec!(Bank {
    regime,
    rate_bp,
    market_quote,
    last_supply
});

struct_codec!(FxSettlement {
    paid_quote,
    received_quote,
    sale,
    purchase,
});
tagged!(JournalEntry {
    0 => Posting { booking },
    1 => Transfer { paid, received, fx },
    2 => Peg { period, bank, anchor },
});

impl Encode for CurrencyState {
    fn encode(&self, out: &mut Encoder) {
        let economy = &self.economy;
        out.put(&economy.period);
        out.put(&economy.mode);
        out.put(&economy.currencies);
        out.put(&economy.banks);
        out.put(&economy.polities);
        out.put(&economy.payments);
        out.put(&self.entries);
    }
}

impl Decode for CurrencyState {
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let mut state = Self {
            economy: Economy {
                period: input.get()?,
                mode: input.get()?,
                currencies: input.get()?,
                banks: input.get()?,
                polities: input.get()?,
                payments: input.get()?,
                balances: Balances::default(),
            },
            entries: input.get()?,
            journal: Vec::new(),
        };
        state.rebuild_balances().map_err(DecodeError::Invalid)?;
        Ok(state)
    }
}
