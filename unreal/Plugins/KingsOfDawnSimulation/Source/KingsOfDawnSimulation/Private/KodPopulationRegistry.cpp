#include "KodPopulationRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodBudgetRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodPopulation"

const TCHAR* FKodPopulationRegistry::ModelSource = TEXT("Modellannahme Kings of Dawn (geschätzt, keine historische Erhebung)");

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus PopStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FPopUtf8
	{
		explicit FPopUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 PopInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull = 0)
	{
		double V = 0.0;
		return O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}

	bool PopBool(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		bool B = false;
		O->TryGetBoolField(Field, B);
		return B;
	}

	template <typename T, int32 N>
	void PopArray(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, T (&Out)[N])
	{
		const TArray<TSharedPtr<FJsonValue>>* A = nullptr;
		if (!O->TryGetArrayField(Field, A))
		{
			return;
		}
		for (int32 i = 0; i < N && i < A->Num(); ++i)
		{
			double V = 0.0;
			Out[i] = (*A)[i]->TryGetNumber(V) ? static_cast<T>(V) : T(0);
		}
	}

	FString PopJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call)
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

	// Model defaults of the panel (game assumptions, marked estimated; not historical data).
	// Share of each age band in per mille of the population.
	constexpr uint64 PopModelAge[KodPop::AgeBands] = {280, 170, 150, 130, 110, 85, 75};
	constexpr int32 PopModelUrbanBp = 3000;
	constexpr int32 PopModelSectorsBp[KodPop::Sectors] = {4500, 3000, 2500};
	constexpr int32 PopModelBirthRate = 18;
	constexpr int32 PopModelMortality[KodPop::AgeBands] = {8, 2, 3, 4, 7, 15, 60};
	constexpr int32 PopModelUrbanisation = 5;
	constexpr int64 PopModelWages[KodPop::Sectors] = {600, 900, 1200};
	constexpr int64 PopModelSubsistence = 500;
	constexpr int32 PopModelHousehold = 42;
	constexpr uint8 PopModelEducation = 1;
}

FKodPopulationRegistry::~FKodPopulationRegistry()
{
	if (Handle)
	{
		kod_population_destroy(Handle);
	}
}

bool FKodPopulationRegistry::Create()
{
	if (Handle || kod_population_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_population_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	return true;
}

void FKodPopulationRegistry::SetTab(EKodPopulationTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodPopulationRegistry::SetRegion(uint32 Region)
{
	SelectedRegion = Region;
	ChangedDelegate.Broadcast();
}

FKodPopulationView FKodPopulationRegistry::View(uint32 Polity, uint32 Region) const
{
	FKodPopulationView Out;
	if (!Handle)
	{
		return Out;
	}
	const FString Json = PopJson([&](uint8* Buf, size_t Cap, size_t* Len) { return kod_population_view_json(Handle, Polity, Region, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return Out;
	}
	Out.bValid = true;
	Out.Year = static_cast<int32>(PopInt(Root, TEXT("year")));
	Out.Polity = static_cast<uint32>(PopInt(Root, TEXT("polity")));
	Out.Region = static_cast<uint32>(PopInt(Root, TEXT("region")));
	Out.Population = static_cast<uint64>(PopInt(Root, TEXT("population")));
	const TArray<TSharedPtr<FJsonValue>>* Pyramid = nullptr;
	if (Root->TryGetArrayField(TEXT("pyramid"), Pyramid))
	{
		for (int32 i = 0; i < KodPop::AgeBands && i < Pyramid->Num(); ++i)
		{
			const TArray<TSharedPtr<FJsonValue>>& Pair = (*Pyramid)[i]->AsArray();
			if (Pair.Num() == 2)
			{
				Out.Males[i] = static_cast<uint64>(Pair[0]->AsNumber());
				Out.Females[i] = static_cast<uint64>(Pair[1]->AsNumber());
			}
		}
	}
	Out.Urban = static_cast<uint64>(PopInt(Root, TEXT("urban")));
	Out.UrbanBp = static_cast<int32>(PopInt(Root, TEXT("urban_bp")));
	Out.LabourForce = static_cast<uint64>(PopInt(Root, TEXT("labour_force")));
	PopArray(Root, TEXT("occupations"), Out.Occupations);
	PopArray(Root, TEXT("education"), Out.Education);
	Out.Households = static_cast<uint64>(PopInt(Root, TEXT("households")));
	Out.Income = PopInt(Root, TEXT("income"));
	Out.Wealth = PopInt(Root, TEXT("wealth"));
	Out.LivingStandard = static_cast<int32>(PopInt(Root, TEXT("living_standard")));
	Out.bEstimated = PopBool(Root, TEXT("estimated"));
	const TSharedPtr<FJsonObject>* Last = nullptr;
	if (Root->TryGetObjectField(TEXT("last_year"), Last))
	{
		FKodDemographicFlow& F = Out.LastYear;
		F.Start = static_cast<uint64>(PopInt(*Last, TEXT("start")));
		F.Seeded = static_cast<uint64>(PopInt(*Last, TEXT("seeded")));
		F.Births = static_cast<uint64>(PopInt(*Last, TEXT("births")));
		F.Deaths = static_cast<uint64>(PopInt(*Last, TEXT("deaths")));
		F.BirthRate = static_cast<int32>(PopInt(*Last, TEXT("birth_rate")));
		F.DeathRate = static_cast<int32>(PopInt(*Last, TEXT("death_rate")));
		F.InInternal = static_cast<uint64>(PopInt(*Last, TEXT("in_internal")));
		F.OutInternal = static_cast<uint64>(PopInt(*Last, TEXT("out_internal")));
		F.InExternal = static_cast<uint64>(PopInt(*Last, TEXT("in_external")));
		F.OutExternal = static_cast<uint64>(PopInt(*Last, TEXT("out_external")));
		F.NetMigration = PopInt(*Last, TEXT("net_migration"));
		F.Urbanised = static_cast<uint64>(PopInt(*Last, TEXT("urbanised")));
		F.End = PopInt(*Last, TEXT("end"), -1);
	}
	const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
	if (Root->TryGetArrayField(TEXT("regions"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodPopRegionInfo R;
			R.Id = static_cast<uint32>(PopInt(O, TEXT("id")));
			O->TryGetStringField(TEXT("name"), R.Name);
			R.Population = static_cast<uint64>(PopInt(O, TEXT("population")));
			R.BirthRate = static_cast<int32>(PopInt(O, TEXT("birth_rate")));
			R.Urbanisation = static_cast<int32>(PopInt(O, TEXT("urbanisation")));
			R.LivingStandard = static_cast<int32>(PopInt(O, TEXT("living_standard")));
			Out.Regions.Add(MoveTemp(R));
		}
	}
	if (Root->TryGetArrayField(TEXT("migrations"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodMigrationInfo M;
			M.Year = static_cast<int32>(PopInt(O, TEXT("year")));
			M.From = static_cast<uint32>(PopInt(O, TEXT("from")));
			M.To = static_cast<uint32>(PopInt(O, TEXT("to")));
			M.Amount = static_cast<uint64>(PopInt(O, TEXT("amount")));
			M.bInternal = PopBool(O, TEXT("internal"));
			Out.Migrations.Add(MoveTemp(M));
		}
	}
	if (Root->TryGetArrayField(TEXT("sources"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			Out.Sources.Add(V->AsString());
		}
	}
	Out.Errors = static_cast<int32>(PopInt(Root, TEXT("errors")));
	return Out;
}

bool FKodPopulationRegistry::Finish(EKodStatus Status, const uint32& Code)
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

bool FKodPopulationRegistry::SetStartYear(int32 Year)
{
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_set_start_year(Handle, Year, &Code)), Code);
}

bool FKodPopulationRegistry::AddRegion(uint32 Region, uint32 Polity, const FString& Name)
{
	const FPopUtf8 N(Name);
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_add_region(Handle, Region, Polity, N.Ptr(), N.Len(), &Code)), Code);
}

bool FKodPopulationRegistry::SetPolity(uint32 Region, uint32 Polity)
{
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_set_polity(Handle, Region, Polity, &Code)), Code);
}

bool FKodPopulationRegistry::SeedPyramid(uint32 Region, const uint64 (&Males)[KodPop::AgeBands], const uint64 (&Females)[KodPop::AgeBands], int32 UrbanBp,
	const int32 (&SectorsBp)[KodPop::Sectors], uint8 Education, uint32 Culture, uint32 Religion, bool bSurveyed, const FString& Source)
{
	uint64_t M[KodPop::AgeBands], F[KodPop::AgeBands];
	for (int32 i = 0; i < KodPop::AgeBands; ++i)
	{
		M[i] = Males[i];
		F[i] = Females[i];
	}
	uint16_t S[KodPop::Sectors];
	for (int32 i = 0; i < KodPop::Sectors; ++i)
	{
		S[i] = static_cast<uint16_t>(FMath::Clamp(SectorsBp[i], 0, 65535));
	}
	const FPopUtf8 Src(Source);
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_seed_pyramid(Handle, Region, M, F, static_cast<uint16_t>(FMath::Clamp(UrbanBp, 0, 65535)), S, Education, Culture, Religion,
		bSurveyed ? 1 : 0, Src.Ptr(), Src.Len(), &Code)), Code);
}

bool FKodPopulationRegistry::SetRates(uint32 Region, int32 BirthRate, const int32 (&Mortality)[KodPop::AgeBands], int32 Urbanisation)
{
	uint16_t M[KodPop::AgeBands];
	for (int32 i = 0; i < KodPop::AgeBands; ++i)
	{
		M[i] = static_cast<uint16_t>(FMath::Clamp(Mortality[i], 0, 65535));
	}
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_set_rates(Handle, Region, static_cast<uint16_t>(FMath::Clamp(BirthRate, 0, 65535)), M,
		static_cast<uint16_t>(FMath::Clamp(Urbanisation, 0, 65535)), &Code)), Code);
}

bool FKodPopulationRegistry::SetEconomy(uint32 Region, const int32 (&SectorsBp)[KodPop::Sectors], uint8 Education, const int64 (&Wages)[KodPop::Sectors], int64 Subsistence, int32 HouseholdSize)
{
	uint16_t S[KodPop::Sectors];
	int64_t W[KodPop::Sectors];
	for (int32 i = 0; i < KodPop::Sectors; ++i)
	{
		S[i] = static_cast<uint16_t>(FMath::Clamp(SectorsBp[i], 0, 65535));
		W[i] = Wages[i];
	}
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_set_economy(Handle, Region, S, Education, W, Subsistence, static_cast<uint16_t>(FMath::Clamp(HouseholdSize, 0, 65535)), &Code)), Code);
}

bool FKodPopulationRegistry::Migrate(uint32 From, uint32 To, uint64 Amount, uint32 Culture, uint32 Religion)
{
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_migrate(Handle, From, To, Amount, Culture, Religion, &Code)), Code);
}

bool FKodPopulationRegistry::AdvanceYear()
{
	uint32 Code = 0;
	return Finish(PopStatus(kod_population_advance_year(Handle, &Code)), Code);
}

bool FKodPopulationRegistry::SyncBudget(uint32 Polity, FKodBudgetRegistry& Budget, int64* OutBase)
{
	uint32 Code = 0;
	int64_t Base = 0;
	const bool bOk = Finish(PopStatus(kod_population_sync_budget(Handle, Budget.GetHandle(), Polity, &Code, &Base)), Code);
	if (OutBase)
	{
		*OutBase = bOk ? Base : 0;
	}
	// The budget registry did not issue the command itself; let its panel refresh.
	Budget.NotifyChanged();
	return bOk;
}

void FKodPopulationRegistry::ModelPyramid(uint64 Persons, uint64 (&Males)[KodPop::AgeBands], uint64 (&Females)[KodPop::AgeBands])
{
	// Deterministic rounding: bands 1..6 get floor(share), band 0 takes the remainder.
	uint64 Rest = Persons;
	uint64 Bands[KodPop::AgeBands] = {};
	for (int32 i = 1; i < KodPop::AgeBands; ++i)
	{
		Bands[i] = Persons / 1000 * PopModelAge[i] + Persons % 1000 * PopModelAge[i] / 1000;
		Rest -= Bands[i];
	}
	Bands[0] = Rest;
	for (int32 i = 0; i < KodPop::AgeBands; ++i)
	{
		Males[i] = Bands[i] / 2;
		Females[i] = Bands[i] - Males[i];
	}
}

int32 FKodPopulationRegistry::RegisterFromMap(uint32 Polity, const TArray<FKodPopRegionSeed>& Seeds, int32 Year)
{
	if (!Handle)
	{
		return 0;
	}
	if (!Seeds.IsEmpty())
	{
		// Only an empty registry takes a start year; afterwards the core rejects it and the year stays.
		uint32 Code = 0;
		kod_population_set_start_year(Handle, Year, &Code);
	}
	int32 Added = 0;
	FText LastError;
	for (const FKodPopRegionSeed& S : Seeds)
	{
		if (!AddRegion(S.Id, Polity, S.Name))
		{
			LastError = Message;
			continue;
		}
		++Added;
		if (S.Population > 0)
		{
			uint64 M[KodPop::AgeBands], F[KodPop::AgeBands];
			ModelPyramid(S.Population, M, F);
			SeedPyramid(S.Id, M, F, PopModelUrbanBp, PopModelSectorsBp, PopModelEducation, 0, 0, false, ModelSource);
		}
		SetRates(S.Id, PopModelBirthRate, PopModelMortality, PopModelUrbanisation);
		SetEconomy(S.Id, PopModelSectorsBp, PopModelEducation, PopModelWages, PopModelSubsistence, PopModelHousehold);
		if (!Message.IsEmpty())
		{
			LastError = Message;
		}
	}
	Message = LastError;
	ChangedDelegate.Broadcast();
	return Added;
}

FText FKodPopulationRegistry::OccupationName(int32 Occupation)
{
	switch (Occupation)
	{
	case 0: return LOCTEXT("OChild", "Kinder");
	case 1: return LOCTEXT("OAgri", "Landwirtschaft");
	case 2: return LOCTEXT("OIndustry", "Industrie und Handwerk");
	case 3: return LOCTEXT("OServices", "Dienstleistungen");
	case 4: return LOCTEXT("OUnemployed", "Arbeitslos");
	default: return LOCTEXT("ORetired", "Ruhestand");
	}
}

FText FKodPopulationRegistry::EducationName(int32 Education)
{
	switch (Education)
	{
	case 0: return LOCTEXT("ENone", "ohne Schulbildung");
	case 1: return LOCTEXT("EPrimary", "Volksschule");
	case 2: return LOCTEXT("ESecondary", "höhere Schule");
	default: return LOCTEXT("ETertiary", "Hochschule");
	}
}

FText FKodPopulationRegistry::AgeBandName(int32 Band)
{
	if (Band >= KodPop::AgeBands - 1)
	{
		return FText::FromString(FString::Printf(TEXT("%d+"), KodPop::AgeFrom[KodPop::AgeBands - 1]));
	}
	return FText::FromString(FString::Printf(TEXT("%d–%d"), KodPop::AgeFrom[Band], KodPop::AgeFrom[Band + 1] - 1));
}

FText FKodPopulationRegistry::PersonsText(int64 Persons, bool bSigned)
{
	const FString Sign = bSigned && Persons > 0 ? TEXT("+") : TEXT("");
	FText Number;
	if (FMath::Abs(Persons) >= 1000000)
	{
		FNumberFormattingOptions O;
		O.SetMaximumFractionalDigits(2);
		O.SetMinimumFractionalDigits(2);
		Number = FText::Format(LOCTEXT("Mio", "{0} Mio."), FText::AsNumber(static_cast<double>(Persons) / 1000000.0, &O));
	}
	else
	{
		Number = FText::AsNumber(Persons);
	}
	return FText::Format(LOCTEXT("PersonsFmt", "{0}{1}"), FText::FromString(Sign), Number);
}

FText FKodPopulationRegistry::PerMilleText(int32 PerMille)
{
	return FText::Format(LOCTEXT("PerMille", "{0} ‰"), FText::AsNumber(PerMille));
}

FText FKodPopulationRegistry::ShareText(int32 Bp)
{
	FNumberFormattingOptions O;
	O.SetMaximumFractionalDigits(1);
	O.SetMinimumFractionalDigits(1);
	return FText::Format(LOCTEXT("Share", "{0} %"), FText::AsNumber(Bp / 100.0, &O));
}

#undef LOCTEXT_NAMESPACE
