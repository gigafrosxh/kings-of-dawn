#include "KodAdministrationRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodPersonRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodAdministration"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus AdmStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FAdmUtf8
	{
		explicit FAdmUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 AdmInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		return static_cast<int64>(O->GetNumberField(Field));
	}

	uint8 AdmPct(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		return static_cast<uint8>(FMath::Clamp(O->GetIntegerField(Field), 0, 100));
	}

	/** JSON null or number. */
	int64 AdmOpt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull)
	{
		double V = 0.0;
		return O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}
}

FKodAdministrationRegistry::~FKodAdministrationRegistry()
{
	if (Handle)
	{
		kod_administration_destroy(Handle);
	}
}

bool FKodAdministrationRegistry::Create()
{
	if (Handle || kod_administration_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_administration_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Refresh();
	return true;
}

void FKodAdministrationRegistry::SetTab(EKodAdministrationTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodAdministrationRegistry::Refresh()
{
	size_t Len = 0;
	TArray<uint8> Bytes;
	if (kod_administration_view_json(Handle, 0, nullptr, 0, &Len) == KOD_STATUS_BUFFER_TOO_SMALL)
	{
		Bytes.SetNumUninitialized(static_cast<int32>(Len));
		kod_administration_view_json(Handle, 0, Bytes.GetData(), Len, &Len);
	}
	const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
	const FString Json(Conv.Length(), Conv.Get());
	TSharedPtr<FJsonObject> Root;
	Services.Reset();
	Log.Reset();
	if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid())
	{
		Errors = Root->GetIntegerField(TEXT("errors"));
		bSandbox = Root->GetIntegerField(TEXT("mode")) == 1;
		for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("polities")))
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodServiceInfo S;
			S.Polity = static_cast<uint32>(AdmInt(O, TEXT("polity")));
			S.Treasury = AdmInt(O, TEXT("treasury"));
			S.Opening = AdmInt(O, TEXT("opening"));
			S.Deposits = AdmInt(O, TEXT("deposits"));
			S.Payments = AdmInt(O, TEXT("payments"));
			S.Salary = AdmInt(O, TEXT("salary"));
			S.Corruption = AdmPct(O, TEXT("corruption"));
			S.Federalism = static_cast<uint8>(O->GetIntegerField(TEXT("federalism")));
			S.Autonomy = AdmPct(O, TEXT("autonomy"));
			for (const TSharedPtr<FJsonValue>& Y : O->GetArrayField(TEXT("settled")))
			{
				S.Settled.Add(static_cast<int32>(Y->AsNumber()));
			}
			const TSharedPtr<FJsonObject> C = O->GetObjectField(TEXT("capacity"));
			S.Capacity.Capacity = AdmPct(C, TEXT("capacity"));
			S.Capacity.Staffing = AdmPct(C, TEXT("staffing"));
			S.Capacity.Funding = AdmPct(C, TEXT("funding"));
			S.Capacity.TaxEnforcement = AdmPct(C, TEXT("tax_enforcement"));
			S.Capacity.CorruptionRisk = AdmPct(C, TEXT("corruption_risk"));
			S.Capacity.Staff = AdmInt(C, TEXT("staff"));
			S.Capacity.StaffNeeded = AdmInt(C, TEXT("staff_needed"));
			S.Capacity.Budget = AdmInt(C, TEXT("budget"));
			for (const TSharedPtr<FJsonValue>& MV : O->GetArrayField(TEXT("ministries")))
			{
				const TSharedPtr<FJsonObject> MO = MV->AsObject();
				FKodMinistryInfo M;
				M.Id = static_cast<uint32>(AdmInt(MO, TEXT("id")));
				M.Portfolio = static_cast<uint8>(MO->GetIntegerField(TEXT("portfolio")));
				M.Name = MO->GetStringField(TEXT("name"));
				M.Minister = static_cast<uint32>(AdmOpt(MO, TEXT("minister"), 0));
				M.Budget = AdmInt(MO, TEXT("budget"));
				M.Founded = static_cast<int32>(AdmInt(MO, TEXT("founded")));
				M.Paid = AdmInt(MO, TEXT("paid"));
				M.PaidYear = static_cast<int32>(AdmOpt(MO, TEXT("paid_year"), MIN_int32));
				M.Staff = AdmInt(MO, TEXT("staff"));
				M.StaffNeeded = AdmInt(MO, TEXT("staff_needed"));
				M.Staffing = AdmPct(MO, TEXT("staffing"));
				M.Funding = AdmPct(MO, TEXT("funding"));
				M.CorruptionRisk = AdmPct(MO, TEXT("corruption_risk"));
				M.Performance = AdmPct(MO, TEXT("performance"));
				M.Cost = AdmInt(MO, TEXT("cost"));
				for (const TSharedPtr<FJsonValue>& AV : MO->GetArrayField(TEXT("agencies")))
				{
					const TSharedPtr<FJsonObject> AO = AV->AsObject();
					FKodAgencyInfo A;
					A.Id = static_cast<uint32>(AdmInt(AO, TEXT("id")));
					A.Name = AO->GetStringField(TEXT("name"));
					A.Function = static_cast<uint8>(AO->GetIntegerField(TEXT("function")));
					A.Staff = AdmInt(AO, TEXT("staff"));
					A.StaffNeeded = AdmInt(AO, TEXT("staff_needed"));
					M.Agencies.Add(MoveTemp(A));
				}
				S.Ministries.Add(MoveTemp(M));
			}
			for (const TSharedPtr<FJsonValue>& BV : O->GetArrayField(TEXT("journal")))
			{
				const TSharedPtr<FJsonObject> BO = BV->AsObject();
				FKodBookingInfo B;
				B.Year = static_cast<int32>(AdmInt(BO, TEXT("year")));
				B.Kind = static_cast<uint8>(BO->GetIntegerField(TEXT("kind")));
				B.Ministry = static_cast<uint32>(AdmOpt(BO, TEXT("ministry"), 0));
				B.Amount = AdmInt(BO, TEXT("amount"));
				S.Journal.Add(B);
			}
			Services.Add(MoveTemp(S));
		}
		for (const TSharedPtr<FJsonValue>& LV : Root->GetArrayField(TEXT("log")))
		{
			const TSharedPtr<FJsonObject> LO = LV->AsObject();
			FKodAdmLogEntry E;
			E.Kind = LO->GetStringField(TEXT("kind"));
			E.Polity = static_cast<uint32>(AdmOpt(LO, TEXT("polity"), 0));
			E.Year = static_cast<int32>(AdmInt(LO, TEXT("year")));
			E.Reason = LO->GetStringField(TEXT("reason"));
			Log.Add(MoveTemp(E));
		}
	}
	ChangedDelegate.Broadcast();
}

bool FKodAdministrationRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = Code == 1
			? LOCTEXT("Unauthorized", "Nur im Sandbox-Modus erlaubt.")
			: FText::Format(LOCTEXT("Rejected", "Abgelehnt: {0}"), FText::FromString(FKodSimulationHandle::LastError()));
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Refresh();
	return true;
}

bool FKodAdministrationRegistry::Establish(uint32 Polity, int64 Treasury, int64 Salary, uint8 Corruption, uint8 Federalism, uint8 Autonomy)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_establish(Handle, Polity, Treasury, Salary, Corruption, Federalism, Autonomy, Year, &Code)), Code);
}

bool FKodAdministrationRegistry::FoundMinistry(uint32 Polity, uint8 Portfolio, const FString& Name, uint32 StaffNeeded, uint32* OutId)
{
	const FAdmUtf8 N(Name);
	uint32 Code = 0, Id = 0;
	const bool bOk = Finish(AdmStatus(kod_administration_found_ministry(Handle, Polity, Portfolio, N.Ptr(), N.Len(), StaffNeeded, Year, &Code, &Id)), Code);
	if (OutId)
	{
		*OutId = bOk ? Id : 0;
	}
	return bOk;
}

bool FKodAdministrationRegistry::DissolveMinistry(uint32 Ministry)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_dissolve_ministry(Handle, Ministry, &Code)), Code);
}

bool FKodAdministrationRegistry::FoundAgency(uint32 Ministry, const FString& Name, uint8 Function, uint32 StaffNeeded, uint32* OutId)
{
	const FAdmUtf8 N(Name);
	uint32 Code = 0, Id = 0;
	const bool bOk = Finish(AdmStatus(kod_administration_found_agency(Handle, Ministry, N.Ptr(), N.Len(), Function, StaffNeeded, &Code, &Id)), Code);
	if (OutId)
	{
		*OutId = bOk ? Id : 0;
	}
	return bOk;
}

bool FKodAdministrationRegistry::CloseAgency(uint32 Agency)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_close_agency(Handle, Agency, &Code)), Code);
}

bool FKodAdministrationRegistry::SetStaff(uint32 Agency, uint32 Staff)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_set_staff(Handle, Agency, Staff, &Code)), Code);
}

bool FKodAdministrationRegistry::SetBudget(uint32 Ministry, int64 Amount)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_set_budget(Handle, Ministry, Amount, &Code)), Code);
}

bool FKodAdministrationRegistry::AppointMinister(const FKodPersonRegistry* Persons, uint32 Ministry, uint32 Person)
{
	uint32 Code = 0;
	KodPerson* P = Persons ? Persons->GetHandle() : nullptr;
	return Finish(AdmStatus(kod_administration_appoint_minister(Handle, P, Ministry, Person, Year, &Code)), Code);
}

bool FKodAdministrationRegistry::SetSalary(uint32 Polity, int64 Salary)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_set_salary(Handle, Polity, Salary, &Code)), Code);
}

bool FKodAdministrationRegistry::SetFederalism(uint32 Polity, uint8 Federalism, uint8 Autonomy)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_set_federalism(Handle, Polity, Federalism, Autonomy, &Code)), Code);
}

bool FKodAdministrationRegistry::Settle(uint32 Polity, int64* OutPaid)
{
	uint32 Code = 0;
	int64_t Paid = 0;
	const bool bOk = Finish(AdmStatus(kod_administration_settle(Handle, Polity, Year, &Code, &Paid)), Code);
	if (OutPaid)
	{
		*OutPaid = bOk ? static_cast<int64>(Paid) : 0;
	}
	if (bOk)
	{
		Message = FText::Format(LOCTEXT("Settled", "Budget {0} verbucht: {1} gezahlt."),
			FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping()), MoneyText(static_cast<int64>(Paid)));
		ChangedDelegate.Broadcast();
	}
	return bOk;
}

bool FKodAdministrationRegistry::Deposit(uint32 Polity, int64 Amount, const FString& Reason)
{
	const FAdmUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_deposit(Handle, Polity, Amount, Why.Ptr(), Why.Len(), Year, &Code)), Code);
}

bool FKodAdministrationRegistry::SetCorruption(uint32 Polity, uint8 Corruption, const FString& Reason)
{
	const FAdmUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_set_corruption(Handle, Polity, Corruption, Why.Ptr(), Why.Len(), Year, &Code)), Code);
}

bool FKodAdministrationRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FAdmUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), Year, &Code)), Code);
}

bool FKodAdministrationRegistry::Abolish(uint32 Polity)
{
	uint32 Code = 0;
	return Finish(AdmStatus(kod_administration_abolish(Handle, Polity, &Code)), Code);
}

FText FKodAdministrationRegistry::PortfolioName(uint8 Portfolio)
{
	switch (Portfolio)
	{
	case 0: return LOCTEXT("PInterior", "Inneres");
	case 1: return LOCTEXT("PFinance", "Finanzen");
	case 2: return LOCTEXT("PJustice", "Justiz");
	case 3: return LOCTEXT("PEducation", "Bildung");
	case 4: return LOCTEXT("PHealth", "Gesundheit");
	case 5: return LOCTEXT("PDefense", "Verteidigung");
	case 6: return LOCTEXT("PForeign", "Äußeres");
	case 7: return LOCTEXT("PEconomy", "Wirtschaft");
	case 8: return LOCTEXT("PInfra", "Infrastruktur");
	default: return LOCTEXT("PNone", "–");
	}
}

FString FKodAdministrationRegistry::DefaultMinistryName(uint8 Portfolio)
{
	switch (Portfolio)
	{
	case 0: return TEXT("Innenministerium");
	case 1: return TEXT("Finanzministerium");
	case 2: return TEXT("Justizministerium");
	case 3: return TEXT("Unterrichtsministerium");
	case 4: return TEXT("Gesundheitsministerium");
	case 5: return TEXT("Verteidigungsministerium");
	case 6: return TEXT("Außenministerium");
	case 7: return TEXT("Wirtschaftsministerium");
	default: return TEXT("Verkehrsministerium");
	}
}

FText FKodAdministrationRegistry::FunctionName(uint8 Function)
{
	switch (Function)
	{
	case 0: return LOCTEXT("FGeneral", "Allgemeine Verwaltung");
	case 1: return LOCTEXT("FTax", "Steuern");
	case 2: return LOCTEXT("FPolice", "Polizei");
	case 3: return LOCTEXT("FCourts", "Gerichte");
	case 4: return LOCTEXT("FSchools", "Schulen");
	case 5: return LOCTEXT("FHealth", "Gesundheitsdienst");
	case 6: return LOCTEXT("FRoads", "Straßen");
	case 7: return LOCTEXT("FStats", "Statistik");
	default: return LOCTEXT("FNone", "–");
	}
}

FText FKodAdministrationRegistry::FederalismName(uint8 Federalism)
{
	switch (Federalism)
	{
	case 0: return LOCTEXT("FedUnitary", "Einheitsstaat");
	case 1: return LOCTEXT("FedDecentral", "Dezentral");
	default: return LOCTEXT("FedFederal", "Bundesstaat");
	}
}

FText FKodAdministrationRegistry::MoneyText(int64 Amount)
{
	if (FMath::Abs(Amount) >= 1000000)
	{
		FNumberFormattingOptions O;
		O.SetMaximumFractionalDigits(1);
		O.SetMinimumFractionalDigits(0);
		return FText::Format(LOCTEXT("MoneyMio", "{0} Mio."), FText::AsNumber(static_cast<double>(Amount) / 1000000.0, &O));
	}
	return FText::AsNumber(Amount);
}

#undef LOCTEXT_NAMESPACE
