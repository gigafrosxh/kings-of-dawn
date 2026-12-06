#include "KodBudgetRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAdministrationRegistry.h"
#include "KodLegislationRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodBudget"

const TCHAR* FKodBudgetRegistry::DefaultCurrency = TEXT("KDS");

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus BudStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FBudUtf8
	{
		explicit FBudUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 BudInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull = 0)
	{
		double V = 0.0;
		return O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}

	FString BudStr(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		FString S;
		O->TryGetStringField(Field, S);
		return S;
	}

	template <int32 N>
	void BudArray(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 (&Out)[N], int64 IfNull = 0)
	{
		const TArray<TSharedPtr<FJsonValue>>* A = nullptr;
		if (!O->TryGetArrayField(Field, A))
		{
			return;
		}
		for (int32 i = 0; i < N && i < A->Num(); ++i)
		{
			double V = 0.0;
			Out[i] = (*A)[i]->TryGetNumber(V) ? static_cast<int64>(V) : IfNull;
		}
	}

	FString BudJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call)
	{
		size_t Len = 0;
		TArray<uint8> Bytes;
		if (Call(nullptr, 0, &Len) == KOD_STATUS_BUFFER_TOO_SMALL)
		{
			Bytes.SetNumUninitialized(static_cast<int32>(Len));
			Call(Bytes.GetData(), Len, &Len);
		}
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}
}

int64 FKodBudgetView::PlanTotal() const
{
	int64 Sum = 0;
	for (const int64 V : PlanSpending)
	{
		Sum += V;
	}
	return Sum;
}

FKodBudgetRegistry::~FKodBudgetRegistry()
{
	if (Handle)
	{
		kod_budget_destroy(Handle);
	}
}

bool FKodBudgetRegistry::Create()
{
	if (Handle || kod_budget_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_budget_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	return true;
}

void FKodBudgetRegistry::SetYear(int32 NewYear)
{
	if (NewYear != Year)
	{
		Year = NewYear;
		ChangedDelegate.Broadcast();
	}
}

void FKodBudgetRegistry::SetTab(EKodBudgetTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

FString FKodBudgetRegistry::CurrencyOf(uint32 Polity) const
{
	// The view of the default currency lists every open currency of the polity.
	const FBudUtf8 Cur(DefaultCurrency);
	const FString Json = BudJson([&](uint8* Buf, size_t Cap, size_t* Len) { return kod_budget_view_json(Handle, Polity, Cur.Ptr(), Cur.Len(), Year, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
	if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid() && Root->TryGetArrayField(TEXT("currencies"), List) && List->Num() > 0)
	{
		return (*List)[0]->AsString();
	}
	return DefaultCurrency;
}

FKodBudgetView FKodBudgetRegistry::View(uint32 Polity) const
{
	FKodBudgetView Out;
	if (!Handle)
	{
		return Out;
	}
	const FString Currency = CurrencyOf(Polity);
	const FBudUtf8 Cur(Currency);
	const FString Json = BudJson([&](uint8* Buf, size_t Cap, size_t* Len) { return kod_budget_view_json(Handle, Polity, Cur.Ptr(), Cur.Len(), Year, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return Out;
	}
	Out.bValid = true;
	Out.Currency = Currency;
	Out.bOpen = Root->GetBoolField(TEXT("open"));
	Out.bSandbox = BudInt(Root, TEXT("mode")) == 1;
	for (const TSharedPtr<FJsonValue>& C : Root->GetArrayField(TEXT("currencies")))
	{
		Out.Currencies.Add(C->AsString());
	}
	const TSharedPtr<FJsonObject> S = Root->GetObjectField(TEXT("summary"));
	Out.Revenue = BudInt(S, TEXT("revenue"));
	Out.Spending = BudInt(S, TEXT("spending"));
	Out.Interest = BudInt(S, TEXT("interest"));
	Out.Balance = BudInt(S, TEXT("balance"));
	Out.DebtService = BudInt(S, TEXT("debt_service"));
	Out.Borrowed = BudInt(S, TEXT("borrowed"));
	Out.Cash = BudInt(S, TEXT("cash"));
	Out.Debt = BudInt(S, TEXT("debt"));
	Out.Arrears = BudInt(S, TEXT("arrears"));
	Out.bDefaulted = S->GetBoolField(TEXT("defaulted"));
	BudArray(Root, TEXT("revenue_by_kind"), Out.RevenueByKind);
	BudArray(Root, TEXT("spending_by_category"), Out.SpendingByCategory);
	const TSharedPtr<FJsonObject>* Budget = nullptr;
	if (Root->TryGetObjectField(TEXT("budget"), Budget))
	{
		Out.bHasBudget = true;
		Out.bReleased = BudStr(*Budget, TEXT("status")) == TEXT("released");
		Out.PlanRevenue = BudInt(*Budget, TEXT("revenue"));
		Out.PlanBorrowing = BudInt(*Budget, TEXT("borrowing"));
		BudArray(*Budget, TEXT("spending"), Out.PlanSpending);
		BudArray(*Budget, TEXT("available"), Out.Available);
	}
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("rules")))
	{
		const TSharedPtr<FJsonObject> R = V->AsObject();
		const int64 Kind = BudInt(R, TEXT("kind"), -1);
		const TArray<TSharedPtr<FJsonValue>>& B = R->GetArrayField(TEXT("brackets"));
		if (Kind >= 0 && Kind < KodTax::Count && B.Num() > 0)
		{
			Out.TaxRate[Kind] = static_cast<int32>(BudInt(B.Last()->AsObject(), TEXT("rate_bp")));
			Out.Brackets[Kind] = B.Num();
		}
	}
	BudArray(Root, TEXT("bases"), Out.Base, -1);
	Out.bCollected = Root->GetBoolField(TEXT("collected"));
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("bonds")))
	{
		const TSharedPtr<FJsonObject> O = V->AsObject();
		FKodBondInfo B;
		B.Id = static_cast<uint32>(BudInt(O, TEXT("id")));
		B.Principal = BudInt(O, TEXT("principal"));
		B.Outstanding = BudInt(O, TEXT("outstanding"));
		B.CouponBp = static_cast<int32>(BudInt(O, TEXT("coupon_bp")));
		B.Years = static_cast<int32>(BudInt(O, TEXT("years")));
		B.Settled = static_cast<int32>(BudInt(O, TEXT("settled")));
		B.Arrears = BudInt(O, TEXT("arrears"));
		B.Status = BudStr(O, TEXT("status"));
		B.Replaces = static_cast<uint32>(BudInt(O, TEXT("replaces")));
		B.Issued = BudStr(O, TEXT("issued"));
		B.Maturity = BudStr(O, TEXT("maturity"));
		Out.Bonds.Add(MoveTemp(B));
	}
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("schedule")))
	{
		const TSharedPtr<FJsonObject> O = V->AsObject();
		FKodPaymentInfo P;
		P.Date = BudStr(O, TEXT("date"));
		P.Bond = static_cast<uint32>(BudInt(O, TEXT("bond")));
		P.Interest = BudInt(O, TEXT("interest"));
		P.Principal = BudInt(O, TEXT("principal"));
		Out.Schedule.Add(MoveTemp(P));
	}
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("journal")))
	{
		const TSharedPtr<FJsonObject> O = V->AsObject();
		FKodEntryInfo E;
		E.Id = static_cast<uint32>(BudInt(O, TEXT("id")));
		E.Date = BudStr(O, TEXT("date"));
		E.Source = BudStr(O, TEXT("source"));
		E.Amount = BudInt(O, TEXT("amount"));
		E.Cash = BudInt(O, TEXT("cash"));
		E.Reverses = static_cast<uint32>(BudInt(O, TEXT("reverses")));
		E.bReversed = O->GetBoolField(TEXT("reversed"));
		E.Memo = BudStr(O, TEXT("memo"));
		Out.Journal.Add(MoveTemp(E));
	}
	Out.JournalCount = static_cast<int32>(BudInt(Root, TEXT("journal_count")));
	Out.LogCount = Root->GetArrayField(TEXT("log")).Num();
	Out.Errors = static_cast<int32>(BudInt(Root, TEXT("errors")));
	return Out;
}

bool FKodBudgetRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		const FText Why = FText::FromString(FKodSimulationHandle::LastError());
		Message = Code == 1 ? FText::Format(LOCTEXT("Unauthorized", "Nicht erlaubt: {0}"), Why)
			: Code == 4 ? FText::Format(LOCTEXT("Conflict", "Konflikt: {0}"), Why)
			: FText::Format(LOCTEXT("Rejected", "Abgelehnt: {0}"), Why);
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	ChangedDelegate.Broadcast();
	return true;
}

bool FKodBudgetRegistry::OpenTreasury(uint32 Polity, int64 Opening, const FString& Currency)
{
	const FBudUtf8 Cur(Currency);
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_open_treasury(Handle, Polity, Cur.Ptr(), Cur.Len(), Opening, Year, 1, 1, &Code)), Code);
}

bool FKodBudgetRegistry::SetTaxRate(uint32 Polity, uint8 Kind, int32 RateBp)
{
	if (RateBp < 0)
	{
		uint32 Code = 0;
		return Finish(BudStatus(kod_budget_set_tax_rule(Handle, Polity, Kind, nullptr, 0, Year, 1, 1, &Code)), Code);
	}
	return SetTaxBrackets(Polity, Kind, {TPair<int64, int32>(0, RateBp)});
}

bool FKodBudgetRegistry::SetTaxBrackets(uint32 Polity, uint8 Kind, const TArray<TPair<int64, int32>>& Brackets)
{
	TArray<KodTaxBracket> B;
	for (const TPair<int64, int32>& P : Brackets)
	{
		KodTaxBracket K;
		K.from = P.Key;
		K.rate_bp = static_cast<uint16>(FMath::Clamp(P.Value, 0, 65535));
		B.Add(K);
	}
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_set_tax_rule(Handle, Polity, Kind, B.GetData(), B.Num(), Year, 1, 1, &Code)), Code);
}

bool FKodBudgetRegistry::SetTaxBase(uint32 Polity, uint8 Kind, int64 Base)
{
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_set_tax_base(Handle, Polity, Kind, Year, Base, &Code)), Code);
}

bool FKodBudgetRegistry::CollectTaxes(uint32 Polity, const FKodAdministrationRegistry* Administration)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	KodAdministration* Adm = Administration ? Administration->GetHandle() : nullptr;
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_collect_taxes(Handle, Adm, Polity, Cur.Ptr(), Cur.Len(), Year, 100, Year, 12, 31, &Code)), Code);
}

bool FKodBudgetRegistry::SyncLegislation(uint32 Polity, const FKodLegislationRegistry& Legislation)
{
	uint32 Code = 0;
	int32_t Rate = -1;
	return Finish(BudStatus(kod_budget_sync_legislation(Handle, Legislation.GetHandle(), Polity, Year, 1, 1, &Code, &Rate)), Code);
}

bool FKodBudgetRegistry::PlanBudget(uint32 Polity, const int64 (&Spending)[KodSpend::Count], int64 Revenue, int64 Borrowing)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	int64_t Lines[KodSpend::Count];
	for (int32 i = 0; i < KodSpend::Count; ++i)
	{
		Lines[i] = Spending[i];
	}
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_plan(Handle, Polity, Cur.Ptr(), Cur.Len(), Year, Lines, KodSpend::Count, Revenue, Borrowing, &Code)), Code);
}

bool FKodBudgetRegistry::ReleaseBudget(uint32 Polity)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_release(Handle, Polity, Cur.Ptr(), Cur.Len(), Year, &Code)), Code);
}

bool FKodBudgetRegistry::Spend(uint32 Polity, uint8 Category, int64 Amount, const FString& Memo)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	const FBudUtf8 M(Memo);
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_spend(Handle, Polity, Cur.Ptr(), Cur.Len(), Category, Amount, M.Ptr(), M.Len(), Year, 1, 1, &Code)), Code);
}

bool FKodBudgetRegistry::FundAdministration(uint32 Polity, FKodAdministrationRegistry& Administration, int64 Amount)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	uint32 Code = 0;
	const bool bOk = Finish(BudStatus(kod_budget_fund_administration(Handle, Administration.GetHandle(), Polity, Cur.Ptr(), Cur.Len(), Amount, Year, 1, 1, &Code)), Code);
	Administration.Reload();
	return bOk;
}

bool FKodBudgetRegistry::IssueBond(uint32 Polity, int64 Principal, int32 CouponBp, int32 Years, uint32* OutBond)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	uint32 Code = 0, Bond = 0;
	const bool bOk = Finish(BudStatus(kod_budget_issue_bond(Handle, Polity, Cur.Ptr(), Cur.Len(), Principal, static_cast<uint16>(FMath::Clamp(CouponBp, 0, 65535)),
		static_cast<uint8>(FMath::Clamp(Years, 0, 255)), Year, 1, 1, &Code, &Bond)), Code);
	if (OutBond)
	{
		*OutBond = bOk ? Bond : 0;
	}
	return bOk;
}

bool FKodBudgetRegistry::ServiceDebt(uint32 Polity)
{
	const FBudUtf8 Cur(CurrencyOf(Polity));
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_service_debt(Handle, Polity, Cur.Ptr(), Cur.Len(), Year, 12, 31, &Code)), Code);
}

bool FKodBudgetRegistry::Repay(uint32 Bond, int64 Amount, bool bArrears)
{
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_repay(Handle, Bond, Amount, bArrears, Year, 12, 31, &Code)), Code);
}

bool FKodBudgetRegistry::Restructure(uint32 Bond, int32 CouponBp, int32 Years, int32 HaircutBp, uint32* OutBond)
{
	uint32 Code = 0, New = 0;
	const bool bOk = Finish(BudStatus(kod_budget_restructure(Handle, Bond, static_cast<uint16>(FMath::Clamp(CouponBp, 0, 65535)), static_cast<uint8>(FMath::Clamp(Years, 0, 255)),
		static_cast<uint16>(FMath::Clamp(HaircutBp, 0, 65535)), Year, 12, 31, &Code, &New)), Code);
	if (OutBond)
	{
		*OutBond = bOk ? New : 0;
	}
	return bOk;
}

bool FKodBudgetRegistry::Reverse(uint32 Entry, const FString& Memo)
{
	const FBudUtf8 M(Memo);
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_reverse(Handle, Entry, M.Ptr(), M.Len(), Year, 12, 31, &Code)), Code);
}

bool FKodBudgetRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FBudUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(BudStatus(kod_budget_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), Year, 1, 1, &Code)), Code);
}

FText FKodBudgetRegistry::TaxName(uint8 Kind)
{
	switch (Kind)
	{
	case KodTax::Income: return LOCTEXT("TIncome", "Einkommensteuer");
	case KodTax::Corporate: return LOCTEXT("TCorporate", "Körperschaftsteuer");
	case KodTax::Consumption: return LOCTEXT("TConsumption", "Verbrauchsteuern");
	case KodTax::Customs: return LOCTEXT("TCustoms", "Zölle");
	default: return LOCTEXT("TLand", "Grundsteuer");
	}
}

FText FKodBudgetRegistry::CategoryName(uint8 Category)
{
	switch (Category)
	{
	case KodSpend::Administration: return LOCTEXT("CAdm", "Verwaltung");
	case KodSpend::Military: return LOCTEXT("CMil", "Militär");
	case KodSpend::Education: return LOCTEXT("CEdu", "Bildung");
	case KodSpend::Health: return LOCTEXT("CHealth", "Gesundheit");
	case KodSpend::Infrastructure: return LOCTEXT("CInfra", "Infrastruktur");
	case KodSpend::Transfers: return LOCTEXT("CTransfer", "Transfers");
	default: return LOCTEXT("COther", "Sonstiges");
	}
}

FText FKodBudgetRegistry::MoneyText(int64 Amount, const FString& Currency, bool bSigned)
{
	FNumberFormattingOptions O;
	O.SetMaximumFractionalDigits(1);
	O.SetMinimumFractionalDigits(0);
	const FString Sign = bSigned && Amount > 0 ? TEXT("+") : TEXT("");
	const double A = static_cast<double>(Amount);
	FText Number;
	if (FMath::Abs(Amount) >= 1000000000)
	{
		Number = FText::Format(LOCTEXT("Mrd", "{0} Mrd."), FText::AsNumber(A / 1000000000.0, &O));
	}
	else if (FMath::Abs(Amount) >= 1000000)
	{
		Number = FText::Format(LOCTEXT("Mio", "{0} Mio."), FText::AsNumber(A / 1000000.0, &O));
	}
	else
	{
		Number = FText::AsNumber(Amount);
	}
	return FText::Format(LOCTEXT("MoneyFmt", "{0}{1} {2}"), FText::FromString(Sign), Number, FText::FromString(Currency));
}

FText FKodBudgetRegistry::RateText(int32 Bp)
{
	if (Bp < 0)
	{
		return FText::FromString(TEXT("–"));
	}
	FNumberFormattingOptions O;
	O.SetMaximumFractionalDigits(2);
	O.SetMinimumFractionalDigits(0);
	return FText::Format(LOCTEXT("Rate", "{0} %"), FText::AsNumber(Bp / 100.0, &O));
}

FText FKodBudgetRegistry::DateText(const FString& IsoDate)
{
	TArray<FString> Parts;
	IsoDate.ParseIntoArray(Parts, TEXT("-"));
	if (Parts.Num() != 3)
	{
		return FText::FromString(IsoDate);
	}
	static const TCHAR* Months[] = {TEXT("Januar"), TEXT("Februar"), TEXT("März"), TEXT("April"), TEXT("Mai"), TEXT("Juni"),
		TEXT("Juli"), TEXT("August"), TEXT("September"), TEXT("Oktober"), TEXT("November"), TEXT("Dezember")};
	const int32 M = FMath::Clamp(FCString::Atoi(*Parts[1]), 1, 12);
	return FText::FromString(FString::Printf(TEXT("%d. %s %d"), FCString::Atoi(*Parts[2]), Months[M - 1], FCString::Atoi(*Parts[0])));
}

FText FKodBudgetRegistry::StatusText(const FString& BondStatus)
{
	if (BondStatus == TEXT("active")) return LOCTEXT("BActive", "laufend");
	if (BondStatus == TEXT("repaid")) return LOCTEXT("BRepaid", "getilgt");
	if (BondStatus == TEXT("defaulted")) return LOCTEXT("BDefaulted", "Zahlungsausfall");
	return LOCTEXT("BRestructured", "umgeschuldet");
}

FText FKodBudgetRegistry::SourceText(const FString& Source)
{
	if (Source == TEXT("opening")) return LOCTEXT("SOpening", "Eröffnung");
	if (Source == TEXT("tax")) return LOCTEXT("STax", "Steuern");
	if (Source == TEXT("spending")) return LOCTEXT("SSpend", "Ausgabe");
	if (Source == TEXT("bond")) return LOCTEXT("SBond", "Anleihe");
	if (Source == TEXT("interest")) return LOCTEXT("SInterest", "Zinsen");
	if (Source == TEXT("principal")) return LOCTEXT("SPrincipal", "Tilgung");
	if (Source == TEXT("repayment")) return LOCTEXT("SRepay", "Sondertilgung");
	if (Source == TEXT("arrears")) return LOCTEXT("SArrears", "Rückstände");
	if (Source == TEXT("restructure")) return LOCTEXT("SRestructure", "Umschuldung");
	if (Source == TEXT("manual")) return LOCTEXT("SManual", "Buchung");
	return LOCTEXT("SReversal", "Storno");
}

#undef LOCTEXT_NAMESPACE
