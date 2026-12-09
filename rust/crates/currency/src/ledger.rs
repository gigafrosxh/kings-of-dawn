use std::collections::BTreeMap;

use kod_core::CommandError;

use crate::{CurrencyCode, Money, Period, PolityRef, ReserveAsset};

pub(crate) const MAX_AMOUNT: Money = 1_000_000_000_000_000;

/// Unit shared by both accounts of a booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    /// Domestic currency.
    Currency {
        /// Currency code.
        currency: CurrencyCode,
    },
    /// Scenario reference unit.
    Reference,
}

/// Balance sheet account, scoped by the booking unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Account {
    /// Currency issuer's liability (credit balance).
    MonetaryBase,
    /// Currency available to allocate or pay out in FX settlements.
    Circulation,
    /// Monetary holdings of a polity.
    Wallet {
        /// Owner.
        polity: PolityRef,
    },
    /// Central-bank reserve asset.
    Reserve {
        /// Currency administered by the bank.
        bank: CurrencyCode,
        /// Asset held.
        asset: ReserveAsset,
    },
    /// Counterparty for reserve acquisitions and disposals.
    ReserveCounterparty,
}

/// Origin of a journal entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookingKind {
    /// Money issued or retired.
    Supply,
    /// Currency allocated to a polity.
    Allocation,
    /// FX inventory and wallet posting.
    Exchange,
    /// Redenomination inventory and wallet posting.
    Reform,
    /// Anchor reserve settlement of an FX conversion.
    ExchangeReserve,
    /// Reserve policy transaction.
    ReservePolicy,
    /// Reserve movement for one polity's monthly payment settlement.
    Intervention {
        /// Polity whose international flows were cleared.
        polity: PolityRef,
    },
}

/// Two-sided journal entry. Both sides share one positive amount and unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Booking {
    /// Current accounting period at posting.
    pub period: Period,
    /// Unit of account.
    pub unit: Unit,
    /// Origin.
    pub kind: BookingKind,
    /// Account debited.
    pub debit: Account,
    /// Account credited.
    pub credit: Account,
    /// Positive amount posted to each side.
    pub amount: Money,
}

impl Booking {
    /// Amount debited and amount credited.
    pub fn totals(self) -> (Money, Money) {
        (self.amount, self.amount)
    }

    pub(crate) fn accounts_match_kind(self) -> bool {
        use Account::*;
        use BookingKind::*;

        matches!(
            (self.kind, self.unit, self.debit, self.credit),
            (Supply, Unit::Currency { .. }, Circulation, MonetaryBase)
                | (Supply, Unit::Currency { .. }, MonetaryBase, Circulation)
                | (
                    Allocation,
                    Unit::Currency { .. },
                    Wallet { .. },
                    Circulation
                )
                | (
                    Exchange | Reform,
                    Unit::Currency { .. },
                    Wallet { .. },
                    Circulation
                )
                | (
                    Exchange | Reform,
                    Unit::Currency { .. },
                    Circulation,
                    Wallet { .. }
                )
                | (
                    ReservePolicy | ExchangeReserve | Intervention { .. },
                    Unit::Reference,
                    Reserve { .. },
                    ReserveCounterparty
                )
                | (
                    ReservePolicy | ExchangeReserve | Intervention { .. },
                    Unit::Reference,
                    ReserveCounterparty,
                    Reserve { .. }
                )
        )
    }

    pub(crate) fn reserve_movement(self) -> Option<(CurrencyCode, ReserveAsset, Money)> {
        if let Account::Reserve { bank, asset } = self.debit {
            Some((bank, asset, self.amount))
        } else if let Account::Reserve { bank, asset } = self.credit {
            Some((bank, asset, -self.amount))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Balances(BTreeMap<(Unit, Account), i128>);

impl Balances {
    pub(crate) fn get(&self, unit: Unit, account: Account) -> Money {
        self.0.get(&(unit, account)).copied().unwrap_or(0) as Money
    }

    pub(crate) fn reserves(&self, currency: CurrencyCode) -> BTreeMap<ReserveAsset, Money> {
        self.0
            .iter()
            .filter_map(|(&(_, account), &value)| match account {
                Account::Reserve { bank, asset } if bank == currency => {
                    Some((asset, value as Money))
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn post(&mut self, booking: Booking) -> Result<(), CommandError> {
        if !booking.accounts_match_kind() || !(1..=MAX_AMOUNT).contains(&booking.amount) {
            return Err(CommandError::InvalidArgument("journal entry".into()));
        }
        let mut changes = [
            (booking.debit, i128::from(booking.amount)),
            (booking.credit, -i128::from(booking.amount)),
        ];
        for (account, change) in &mut changes {
            *change += self.0.get(&(booking.unit, *account)).copied().unwrap_or(0);
            let max = i128::from(MAX_AMOUNT);
            let in_bounds = match account {
                Account::ReserveCounterparty => *change <= 0,
                Account::MonetaryBase => (-max..=0).contains(change),
                _ => (0..=max).contains(change),
            };
            if !in_bounds {
                return Err(CommandError::Conflict(format!(
                    "account balance: {account:?}"
                )));
            }
        }
        for (account, balance) in changes {
            let key = (booking.unit, account);
            if balance == 0 {
                self.0.remove(&key);
            } else {
                self.0.insert(key, balance);
            }
        }
        Ok(())
    }
}
