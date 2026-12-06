#include "KodLegislationRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAdministrationRegistry.h"
#include "KodConstitutionRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodLegislation"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus LegStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	FText LegConflictText(const FString& Raw)
	{
		// Rust exposes the conflict code, but only the diagnostic carries the parameter and year.
		const TCHAR* const Params[] = {TEXT("IncomeTax"), TEXT("MinimumWage"), TEXT("CompulsorySchooling"), TEXT("Conscription")};
		static_assert(UE_ARRAY_COUNT(Params) == KodLawParam::Count);
		for (uint8 Param = 0; Param < KodLawParam::Count; ++Param)
		{
			const FString Prefix = FString::Printf(TEXT("conflict: %s only from "), Params[Param]);
			int32 Year = 0;
			if (Raw.StartsWith(Prefix, ESearchCase::CaseSensitive) && LexTryParseString(Year, *Raw.Mid(Prefix.Len())))
			{
				return FText::Format(LOCTEXT("RealismYear", "{0} ist im Realismusmodus erst ab {1} zulässig."),
					FKodLegislationRegistry::ParamName(Param), FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping()));
			}
		}
		return LOCTEXT("Conflict", "Die Gesetzgebungsaktion steht im Konflikt mit dem aktuellen Stand.");
	}

	struct FLegUtf8
	{
		explicit FLegUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 LegInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull = -1)
	{
		double V = 0.0;
		return O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}

	FString LegStr(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		FString S;
		O->TryGetStringField(Field, S);
		return S;
	}

	TArray<KodLawClause> LegToC(const TArray<FKodLawClauseInfo>& In)
	{
		TArray<KodLawClause> Out;
		for (const FKodLawClauseInfo& C : In)
		{
			KodLawClause K;
			K.parameter = C.Parameter;
			K.value = C.Value;
			K.addressee = C.Addressee;
			K.province = C.Province;
			K.enforcement = C.Enforcement;
			K.sanction = C.Sanction;
			K.sanction_value = C.SanctionValue;
			Out.Add(K);
		}
		return Out;
	}

	FString LegJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call)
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

	FKodPolicyInfo LegPolicy(const KodPolicy& P)
	{
		FKodPolicyInfo Out;
		Out.IncomeTax = P.income_tax;
		Out.MinimumWage = static_cast<int64>(P.minimum_wage);
		Out.Schooling = P.schooling;
		Out.Conscription = P.conscription;
		return Out;
	}
}

int64 FKodPolicyInfo::Get(uint8 Param) const
{
	switch (Param)
	{
	case KodLawParam::IncomeTax: return IncomeTax;
	case KodLawParam::MinimumWage: return MinimumWage;
	case KodLawParam::Schooling: return Schooling;
	default: return Conscription;
	}
}

FKodLegislationRegistry::~FKodLegislationRegistry()
{
	if (Handle)
	{
		kod_legislation_destroy(Handle);
	}
}

bool FKodLegislationRegistry::Create()
{
	if (Handle || kod_legislation_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_legislation_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Refresh();
	return true;
}

void FKodLegislationRegistry::SetYear(int32 NewYear)
{
	if (NewYear != Year)
	{
		Year = NewYear;
		Refresh();
	}
}

void FKodLegislationRegistry::SetTab(EKodLegislationTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodLegislationRegistry::Refresh()
{
	const FString Json = LegJson([this](uint8* Buf, size_t Cap, size_t* Len) { return kod_legislation_view_json(Handle, 0, Year, 1, 1, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	Laws.Reset();
	if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid())
	{
		Errors = Root->GetIntegerField(TEXT("errors"));
		bSandbox = Root->GetIntegerField(TEXT("mode")) == 1;
		LogCount = Root->GetArrayField(TEXT("log")).Num();
		for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("laws")))
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodLawInfo L;
			L.Id = static_cast<uint32>(LegInt(O, TEXT("id")));
			L.Polity = static_cast<uint32>(LegInt(O, TEXT("polity")));
			L.Title = LegStr(O, TEXT("title"));
			L.Status = LegStr(O, TEXT("status"));
			L.bInForce = O->GetBoolField(TEXT("in_force"));
			L.bSandbox = O->GetBoolField(TEXT("sandbox"));
			L.Effective = LegStr(O, TEXT("effective"));
			L.Until = LegStr(O, TEXT("until"));
			const TSharedPtr<FJsonObject>* Vote = nullptr;
			if (O->TryGetObjectField(TEXT("vote"), Vote))
			{
				L.VoteYes = (*Vote)->GetIntegerField(TEXT("yes"));
				L.VoteNo = (*Vote)->GetIntegerField(TEXT("no"));
			}
			for (const TSharedPtr<FJsonValue>& R : O->GetArrayField(TEXT("repeals")))
			{
				L.Repeals.Add(static_cast<uint32>(R->AsNumber()));
			}
			for (const TSharedPtr<FJsonValue>& CV : O->GetArrayField(TEXT("clauses")))
			{
				const TSharedPtr<FJsonObject> CO = CV->AsObject();
				FKodLawClauseInfo C;
				C.Parameter = static_cast<uint8>(LegInt(CO, TEXT("parameter")));
				C.Value = LegInt(CO, TEXT("value"));
				C.Addressee = static_cast<uint8>(LegInt(CO, TEXT("addressee")));
				C.Province = static_cast<uint32>(LegInt(CO, TEXT("province")));
				C.Enforcement = static_cast<uint8>(LegInt(CO, TEXT("enforcement")));
				C.Sanction = static_cast<uint8>(LegInt(CO, TEXT("sanction")));
				C.SanctionValue = LegInt(CO, TEXT("sanction_value"));
				L.Clauses.Add(C);
			}
			Laws.Add(MoveTemp(L));
		}
	}
	ChangedDelegate.Broadcast();
}

FKodPolicyInfo FKodLegislationRegistry::Policy(uint32 Polity, int32 Month, int32 Day) const
{
	KodPolicy P{-1, -1, -1, -1};
	if (kod_legislation_policy(Handle, Polity, 0, Year, static_cast<uint8>(Month), static_cast<uint8>(Day), &P) != KOD_STATUS_OK)
	{
		return FKodPolicyInfo();
	}
	return LegPolicy(P);
}

FKodLawPreview FKodLegislationRegistry::Preview(uint32 Law, const FKodAdministrationRegistry* Administration) const
{
	FKodLawPreview Out;
	KodAdministration* Adm = Administration ? Administration->GetHandle() : nullptr;
	const FString Json = LegJson([this, Adm, Law](uint8* Buf, size_t Cap, size_t* Len) { return kod_legislation_preview_json(Handle, Adm, Law, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> O;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), O) || !O.IsValid())
	{
		return Out;
	}
	Out.bValid = true;
	Out.bCivilService = O->GetBoolField(TEXT("civil_service"));
	Out.Salary = LegInt(O, TEXT("salary"), 0);
	Out.SalaryFloor = LegInt(O, TEXT("salary_floor"));
	Out.SalaryAfter = LegInt(O, TEXT("salary_after"), 0);
	Out.Staff = LegInt(O, TEXT("staff"), 0);
	Out.CostNow = LegInt(O, TEXT("cost_now"), 0);
	Out.CostAfter = LegInt(O, TEXT("cost_after"), 0);
	Out.TaxEnforcement = static_cast<int32>(LegInt(O, TEXT("tax_enforcement"), 0));
	Out.EffectiveTax = static_cast<int32>(LegInt(O, TEXT("effective_tax")));
	Out.After.IncomeTax = static_cast<int32>(LegInt(O, TEXT("income_tax")));
	Out.After.MinimumWage = LegInt(O, TEXT("minimum_wage"));
	Out.After.Schooling = static_cast<int32>(LegInt(O, TEXT("schooling")));
	Out.After.Conscription = static_cast<int32>(LegInt(O, TEXT("conscription")));
	for (const TSharedPtr<FJsonValue>& C : O->GetArrayField(TEXT("conflicts")))
	{
		Out.Conflicts.Add(static_cast<uint32>(C->AsNumber()));
	}
	return Out;
}

bool FKodLegislationRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		const FString Raw = FKodSimulationHandle::LastError();
		UE_LOG(LogKodSimulation, Log, TEXT("Gesetzgebungsaktion abgelehnt (Status %d, Code %u): %s"), static_cast<int32>(Status), Code, *Raw);
		switch (Code)
		{
		case 1:
			Message = LOCTEXT("Unauthorized", "Die Gesetzgebungsaktion ist nicht erlaubt.");
			break;
		case 2:
			Message = LOCTEXT("UnknownTarget", "Das angegebene Gesetz oder Ziel wurde nicht gefunden.");
			break;
		case 3:
			if (Raw == TEXT("invalid argument: parameter value out of range"))
			{
				Message = LOCTEXT("InvalidValue", "Ein Regelungswert liegt außerhalb des zulässigen Bereichs.");
			}
			else if (Raw == TEXT("invalid argument: date does not exist"))
			{
				Message = LOCTEXT("InvalidDate", "Das angegebene Datum ist ungültig.");
			}
			else
			{
				Message = LOCTEXT("InvalidArgument", "Die Eingaben zur Gesetzgebungsaktion sind ungültig.");
			}
			break;
		case 4:
			Message = LegConflictText(Raw);
			break;
		default:
			Message = LOCTEXT("Rejected", "Die Gesetzgebungsaktion konnte nicht ausgeführt werden.");
			break;
		}
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Refresh();
	return true;
}

bool FKodLegislationRegistry::Draft(uint32 Polity, const FString& Title, const TArray<FKodLawClauseInfo>& Clauses, const TArray<uint32>& Repeals, int32 EffYear, int32 Month, int32 Day, uint32* OutLaw)
{
	const FLegUtf8 T(Title);
	const TArray<KodLawClause> C = LegToC(Clauses);
	uint32 Code = 0, Law = 0;
	const EKodStatus Status = LegStatus(kod_legislation_draft(Handle, Polity, T.Ptr(), T.Len(), C.GetData(), C.Num(), Repeals.GetData(), Repeals.Num(),
		EffYear, static_cast<uint8>(Month), static_cast<uint8>(Day), &Code, &Law));
	const bool bOk = Finish(Status, Code);
	if (OutLaw)
	{
		*OutLaw = bOk ? Law : 0;
	}
	return bOk;
}

bool FKodLegislationRegistry::Edit(uint32 Law, const FString& Title, const TArray<FKodLawClauseInfo>& Clauses, const TArray<uint32>& Repeals, int32 EffYear, int32 Month, int32 Day)
{
	const FLegUtf8 T(Title);
	const TArray<KodLawClause> C = LegToC(Clauses);
	uint32 Code = 0;
	const EKodStatus Status = LegStatus(kod_legislation_edit(Handle, Law, T.Ptr(), T.Len(), C.GetData(), C.Num(), Repeals.GetData(), Repeals.Num(),
		EffYear, static_cast<uint8>(Month), static_cast<uint8>(Day), &Code));
	return Finish(Status, Code);
}

bool FKodLegislationRegistry::Introduce(const FKodConstitutionRegistry* Constitution, uint32 Law, uint8 By)
{
	uint32 Code = 0;
	KodConstitution* Con = Constitution ? Constitution->GetHandle() : nullptr;
	const EKodStatus Status = LegStatus(kod_legislation_introduce(Handle, Con, Law, By, Year, 1, 1, &Code));
	return Finish(Status, Code);
}

bool FKodLegislationRegistry::Vote(uint32 Law, int32 Yes, int32 No, int32 Abstain)
{
	uint32 Code = 0;
	auto Seats = [](int32 V) { return static_cast<uint16>(FMath::Clamp(V, 0, 65535)); };
	const EKodStatus Status = LegStatus(kod_legislation_vote(Handle, Law, Seats(Yes), Seats(No), Seats(Abstain), Year, 1, 1, &Code));
	const bool bOk = Finish(Status, Code);
	if (bOk)
	{
		const FKodLawInfo* L = Find(Law);
		Message = L && L->IsEnacted()
			? FText::Format(LOCTEXT("Passed", "Angenommen ({0}:{1}); in Kraft ab {2}."), FText::AsNumber(Yes), FText::AsNumber(No), DateText(L->Effective))
			: FText::Format(LOCTEXT("Failed", "Abgelehnt ({0}:{1})."), FText::AsNumber(Yes), FText::AsNumber(No));
		ChangedDelegate.Broadcast();
	}
	return bOk;
}

bool FKodLegislationRegistry::Withdraw(uint32 Law)
{
	uint32 Code = 0;
	const EKodStatus Status = LegStatus(kod_legislation_withdraw(Handle, Law, Year, 1, 1, &Code));
	return Finish(Status, Code);
}

bool FKodLegislationRegistry::Override(uint32 Law, const FString& Reason)
{
	const FLegUtf8 Why(Reason);
	uint32 Code = 0;
	const EKodStatus Status = LegStatus(kod_legislation_override(Handle, Law, Why.Ptr(), Why.Len(), Year, 1, 1, &Code));
	return Finish(Status, Code);
}

bool FKodLegislationRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FLegUtf8 Why(Reason);
	uint32 Code = 0;
	const EKodStatus Status = LegStatus(kod_legislation_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), Year, 1, 1, &Code));
	return Finish(Status, Code);
}

bool FKodLegislationRegistry::SyncAdministration(FKodAdministrationRegistry& Administration, uint32 Polity)
{
	uint32 Code = 0;
	int64_t Salary = 0;
	const KodStatus S = kod_legislation_sync_administration(Handle, Administration.GetHandle(), Polity, Year, 1, 1, &Code, &Salary);
	Administration.Reload();
	return S == KOD_STATUS_OK && Code == 0;
}

FText FKodLegislationRegistry::ParamName(uint8 Param)
{
	switch (Param)
	{
	case KodLawParam::IncomeTax: return LOCTEXT("PTax", "Einkommensteuer");
	case KodLawParam::MinimumWage: return LOCTEXT("PWage", "Mindestlohn");
	case KodLawParam::Schooling: return LOCTEXT("PSchool", "Schulpflicht");
	default: return LOCTEXT("PConscription", "Wehrpflicht");
	}
}

FText FKodLegislationRegistry::ValueText(uint8 Param, int64 Value)
{
	if (Value < 0)
	{
		return LOCTEXT("VNone", "–");
	}
	switch (Param)
	{
	case KodLawParam::IncomeTax: return FText::Format(LOCTEXT("VPct", "{0} %"), FText::AsNumber(Value));
	case KodLawParam::MinimumWage: return FText::Format(LOCTEXT("VWage", "{0} / Tag"), FText::AsNumber(Value));
	case KodLawParam::Schooling: return FText::Format(LOCTEXT("VYears", "{0} Jahre"), FText::AsNumber(Value));
	default: return FText::Format(LOCTEXT("VMonths", "{0} Monate"), FText::AsNumber(Value));
	}
}

int64 FKodLegislationRegistry::ParamMax(uint8 Param)
{
	switch (Param)
	{
	case KodLawParam::IncomeTax: return 90;
	case KodLawParam::MinimumWage: return 40;
	case KodLawParam::Schooling: return 13;
	default: return 48;
	}
}

FText FKodLegislationRegistry::StatusText(const FString& Status)
{
	if (Status == TEXT("draft")) return LOCTEXT("SDraft", "Entwurf");
	if (Status == TEXT("introduced")) return LOCTEXT("SIntroduced", "eingebracht");
	if (Status == TEXT("enacted")) return LOCTEXT("SEnacted", "beschlossen");
	if (Status == TEXT("rejected")) return LOCTEXT("SRejected", "abgelehnt");
	if (Status == TEXT("withdrawn")) return LOCTEXT("SWithdrawn", "zurückgezogen");
	return LOCTEXT("SRepealed", "aufgehoben");
}

FText FKodLegislationRegistry::DateText(int32 Y, int32 Month, int32 Day)
{
	static const TCHAR* Months[] = {TEXT("Januar"), TEXT("Februar"), TEXT("März"), TEXT("April"), TEXT("Mai"), TEXT("Juni"), TEXT("Juli"), TEXT("August"), TEXT("September"), TEXT("Oktober"), TEXT("November"), TEXT("Dezember")};
	const int32 M = FMath::Clamp(Month, 1, 12);
	return FText::FromString(FString::Printf(TEXT("%d. %s %d"), Day, Months[M - 1], Y));
}

FText FKodLegislationRegistry::DateText(const FString& IsoDate)
{
	TArray<FString> Parts;
	if (IsoDate.ParseIntoArray(Parts, TEXT("-")) == 3)
	{
		return DateText(FCString::Atoi(*Parts[0]), FCString::Atoi(*Parts[1]), FCString::Atoi(*Parts[2]));
	}
	return LOCTEXT("DNone", "–");
}

#undef LOCTEXT_NAMESPACE
