// F-15 state budget, taxes and public debt (#25): C++ adapter over
// kod_budget_* plus presentation state of the budget panel. All rules
// (double-entry journal, tax rules, budget release, bonds, debt service,
// arrears, restructuring) live in the Rust crate kod-budget; this class
// forwards commands and reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodBudget;
class FKodAdministrationRegistry;
class FKodLegislationRegistry;

/** Tax kinds and spending categories (stable tags). */
namespace KodTax
{
	constexpr uint8 Income = 0;
	constexpr uint8 Corporate = 1;
	constexpr uint8 Consumption = 2;
	constexpr uint8 Customs = 3;
	constexpr uint8 Land = 4;
	constexpr uint8 Count = 5;
}

namespace KodSpend
{
	constexpr uint8 Administration = 0;
	constexpr uint8 Military = 1;
	constexpr uint8 Education = 2;
	constexpr uint8 Health = 3;
	constexpr uint8 Infrastructure = 4;
	constexpr uint8 Transfers = 5;
	constexpr uint8 Other = 6;
	constexpr uint8 Count = 7;
}

struct KINGSOFDAWNSIMULATION_API FKodBondInfo
{
	uint32 Id = 0;
	int64 Principal = 0;
	int64 Outstanding = 0;
	int32 CouponBp = 0;
	int32 Years = 0;
	int32 Settled = 0;
	int64 Arrears = 0;
	/** active, repaid, defaulted, restructured. */
	FString Status;
	uint32 Replaces = 0;
	FString Issued;
	FString Maturity;
	bool IsOpen() const { return Status == TEXT("active") || Status == TEXT("defaulted"); }
};

struct KINGSOFDAWNSIMULATION_API FKodPaymentInfo
{
	FString Date;
	uint32 Bond = 0;
	int64 Interest = 0;
	int64 Principal = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodEntryInfo
{
	uint32 Id = 0;
	FString Date;
	/** opening, tax, spending, bond, interest, principal, repayment, arrears, restructure, manual, reversal. */
	FString Source;
	int64 Amount = 0;
	int64 Cash = 0;
	uint32 Reverses = 0;
	bool bReversed = false;
	FString Memo;
};

/** Snapshot of one treasury (polity and currency) and fiscal year. */
struct KINGSOFDAWNSIMULATION_API FKodBudgetView
{
	bool bValid = false;
	bool bOpen = false;
	bool bSandbox = false;
	FString Currency;
	TArray<FString> Currencies;
	int64 Revenue = 0;
	int64 Spending = 0;
	int64 Interest = 0;
	int64 Balance = 0;
	int64 DebtService = 0;
	int64 Borrowed = 0;
	int64 Cash = 0;
	int64 Debt = 0;
	int64 Arrears = 0;
	bool bDefaulted = false;
	int64 RevenueByKind[KodTax::Count] = {};
	int64 SpendingByCategory[KodSpend::Count] = {};
	/** Budget of the year: none, draft or released. */
	bool bHasBudget = false;
	bool bReleased = false;
	int64 PlanRevenue = 0;
	int64 PlanBorrowing = 0;
	int64 PlanSpending[KodSpend::Count] = {};
	int64 Available[KodSpend::Count] = {};
	/** Flat or top marginal rate per kind in basis points; -1 = no rule. */
	int32 TaxRate[KodTax::Count] = {-1, -1, -1, -1, -1};
	int32 Brackets[KodTax::Count] = {};
	/** Tax base of the year; -1 = none. */
	int64 Base[KodTax::Count] = {-1, -1, -1, -1, -1};
	bool bCollected = false;
	TArray<FKodBondInfo> Bonds;
	TArray<FKodPaymentInfo> Schedule;
	TArray<FKodEntryInfo> Journal;
	int32 JournalCount = 0;
	int32 LogCount = 0;
	int32 Errors = 0;
	int64 PlanTotal() const;
};

enum class EKodBudgetTab : uint8
{
	Overview,
	Taxes,
	Debt,
};

class KINGSOFDAWNSIMULATION_API FKodBudgetRegistry
{
public:
	/** Default currency of new treasuries (game currency, not a historical one). */
	static const TCHAR* DefaultCurrency;

	FKodBudgetRegistry() = default;
	~FKodBudgetRegistry();
	FKodBudgetRegistry(const FKodBudgetRegistry&) = delete;
	FKodBudgetRegistry& operator=(const FKodBudgetRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for cross-module commands (F-19 tax base). */
	KodBudget* GetHandle() const { return Handle; }
	/** Refreshes listeners after another registry changed the budget through GetHandle. */
	void NotifyChanged() { ChangedDelegate.Broadcast(); }

	/** Fiscal year of the panel (the atlas year). */
	void SetYear(int32 Year);
	int32 GetYear() const { return Year; }
	/** Snapshot of the polity's treasury in its first currency (default currency if none is open). */
	FKodBudgetView View(uint32 Polity) const;
	const FText& GetMessage() const { return Message; }

	EKodBudgetTab GetTab() const { return Tab; }
	void SetTab(EKodBudgetTab NewTab);

	static FText TaxName(uint8 Kind);
	static FText CategoryName(uint8 Category);
	/** "782,4 Mio. KDS", "2,4 Mrd. KDS", "950 KDS"; bSigned adds "+" to positive values. */
	static FText MoneyText(int64 Amount, const FString& Currency, bool bSigned = false);
	/** "4,5 %" from basis points. */
	static FText RateText(int32 Bp);
	/** "1. Juli 1936" from "1936-07-01". */
	static FText DateText(const FString& IsoDate);
	static FText StatusText(const FString& BondStatus);
	static FText SourceText(const FString& Source);

	// Commands for the polity's treasury; dates are 1 January of the year unless noted. Return true when applied.
	bool OpenTreasury(uint32 Polity, int64 Opening, const FString& Currency = DefaultCurrency);
	/** Flat rule (rate in basis points); a negative rate removes the rule. */
	bool SetTaxRate(uint32 Polity, uint8 Kind, int32 RateBp);
	/** Progressive rule: pairs of lower bound and marginal rate. */
	bool SetTaxBrackets(uint32 Polity, uint8 Kind, const TArray<TPair<int64, int32>>& Brackets);
	bool SetTaxBase(uint32 Polity, uint8 Kind, int64 Base);
	/** Collects the taxes of the year on 31 December; with an administration its tax enforcement applies, else 100 %. */
	bool CollectTaxes(uint32 Polity, const FKodAdministrationRegistry* Administration);
	/** Income tax of the law in force (F-10) becomes the income tax rule. */
	bool SyncLegislation(uint32 Polity, const FKodLegislationRegistry& Legislation);
	bool PlanBudget(uint32 Polity, const int64 (&Spending)[KodSpend::Count], int64 Revenue, int64 Borrowing);
	bool ReleaseBudget(uint32 Polity);
	bool Spend(uint32 Polity, uint8 Category, int64 Amount, const FString& Memo);
	/** Spends from the line "administration" into the treasury of the civil service (F-12). */
	bool FundAdministration(uint32 Polity, FKodAdministrationRegistry& Administration, int64 Amount);
	bool IssueBond(uint32 Polity, int64 Principal, int32 CouponBp, int32 Years, uint32* OutBond = nullptr);
	/** Pays coupons and principal due up to 31 December of the year. */
	bool ServiceDebt(uint32 Polity);
	bool Repay(uint32 Bond, int64 Amount, bool bArrears);
	bool Restructure(uint32 Bond, int32 CouponBp, int32 Years, int32 HaircutBp, uint32* OutBond = nullptr);
	bool Reverse(uint32 Entry, const FString& Memo);
	bool SetSandbox(bool bOn, const FString& Reason);

	/** Currency of the polity's first treasury, else the default. */
	FString CurrencyOf(uint32 Polity) const;

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);

	KodBudget* Handle = nullptr;
	int32 Year = 1936;
	EKodBudgetTab Tab = EKodBudgetTab::Overview;
	FText Message;
	FOnChanged ChangedDelegate;
};
