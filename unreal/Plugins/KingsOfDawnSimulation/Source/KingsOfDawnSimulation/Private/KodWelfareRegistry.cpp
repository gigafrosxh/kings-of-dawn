#include "KodWelfareRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodWelfare"

namespace
{
	constexpr int32 KodWfMaxSteps = 200;
	constexpr double KodWfYearMin = -100000.0;
	constexpr double KodWfYearMax = 100000.0;
	constexpr double KodWfBig = 9.0e15;

	bool WfReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString WfUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool WfInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
	{
		double D = 0;
		if (!V.IsValid() || !V->TryGetNumber(D) || !FMath::IsFinite(D) || D < Min || D > Max || D != FMath::FloorToDouble(D))
		{
			return false;
		}
		Out = static_cast<int64>(D);
		return true;
	}

	template <typename T>
	bool WfNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!WfInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	bool WfOptYear(const FJsonObject& O, const TCHAR* Key, bool& bSet, int32& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		bSet = !V->IsNull();
		return !bSet || WfNum(O, Key, KodWfYearMin, KodWfYearMax, Out);
	}

	bool WfObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject>* Item = nullptr;
			if (!V.IsValid() || !V->TryGetObject(Item) || !Each(**Item))
			{
				return false;
			}
		}
		return true;
	}

	bool WfLevels(const FJsonObject& O, const TCHAR* Key, int32 (&Out)[4])
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List) || List->Num() != 4)
		{
			return false;
		}
		for (int32 I = 0; I < 4; ++I)
		{
			int64 X = 0;
			if (!WfInt((*List)[I], 0, 1000, X))
			{
				return false;
			}
			Out[I] = static_cast<int32>(X);
		}
		return true;
	}

	bool WfParse(const FString& Json, FKodWelfareView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		const TSharedPtr<FJsonObject>* Pen = nullptr;
		if (!WfNum(R, TEXT("year"), KodWfYearMin, KodWfYearMax, Out.Year) || !WfNum(R, TEXT("mode"), 0, 1, Out.Mode)
			|| !WfNum(R, TEXT("people"), 0, KodWfBig, Out.People) || !WfNum(R, TEXT("treasury"), 0, KodWfBig, Out.Treasury)
			|| !WfNum(R, TEXT("revenue"), 0, KodWfBig, Out.Revenue) || !WfNum(R, TEXT("delay"), 0, 1000, Out.Delay)
			|| !R.TryGetObjectField(TEXT("indicators"), Ind) || !R.TryGetObjectField(TEXT("pension"), Pen)
			|| !WfNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& I = **Ind;
		const FJsonObject& P = **Pen;
		if (!WfNum(I, TEXT("literacy"), 0, 1000, Out.Literacy) || !WfNum(I, TEXT("coverage"), 0, 1000, Out.Coverage)
			|| !WfNum(I, TEXT("pension_funding"), 0, 1000, Out.PensionFunding) || !WfNum(I, TEXT("benefit_funding"), 0, 1000, Out.BenefitFunding)
			|| !WfNum(I, TEXT("life_expectancy"), 0, 2000, Out.LifeExpectancy) || !WfNum(I, TEXT("mortality"), 0, 10000, Out.Mortality)
			|| !WfNum(I, TEXT("enrolment"), 0, 1000, Out.Enrolment) || !WfNum(I, TEXT("school_places"), 0, KodWfBig, Out.SchoolPlaces)
			|| !WfNum(I, TEXT("beds"), 0, KodWfBig, Out.Beds) || !WfNum(I, TEXT("retirees"), 0, KodWfBig, Out.Retirees)
			|| !WfNum(I, TEXT("epidemics"), 0, MAX_int32, Out.ActiveEpidemics)
			|| !WfNum(P, TEXT("age"), 0, 200, Out.PensionAge) || !WfNum(P, TEXT("amount"), 0, KodWfBig, Out.PensionAmount)
			|| !WfNum(P, TEXT("since"), KodWfYearMin, KodWfYearMax, Out.PensionSince))
		{
			return false;
		}
		return WfObjects(R, TEXT("areas"), [&Out](const FJsonObject& C)
			{
				FKodWelfareArea X;
				if (!WfNum(C, TEXT("area"), 0, 3, X.Area) || !WfNum(C, TEXT("allocation"), 0, KodWfBig, X.Allocation)
					|| !WfNum(C, TEXT("need"), 0, KodWfBig, X.Need) || !WfNum(C, TEXT("funded"), 0, 1000, X.Funded) || !WfNum(C, TEXT("cover"), 0, 1000, X.Cover))
				{
					return false;
				}
				Out.Areas.Add(X);
				return true;
			})
			&& WfObjects(R, TEXT("benefits"), [&Out](const FJsonObject& C)
			{
				FKodWelfareBenefit X;
				if (!WfNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !WfNum(C, TEXT("kind"), 0, 3, X.Kind)
					|| !WfNum(C, TEXT("share"), 0, 1000, X.Share) || !WfNum(C, TEXT("amount"), 0, KodWfBig, X.Amount)
					|| !WfNum(C, TEXT("recipients"), 0, KodWfBig, X.Recipients) || !WfNum(C, TEXT("cost"), 0, KodWfBig, X.Cost)
					|| !WfNum(C, TEXT("since"), KodWfYearMin, KodWfYearMax, X.Since) || !WfNum(C, TEXT("funded"), 0, 1000, X.Funded))
				{
					return false;
				}
				Out.Benefits.Add(MoveTemp(X));
				return true;
			})
			&& WfObjects(R, TEXT("kinds"), [&Out](const FJsonObject& C)
			{
				int32 Since = 0;
				if (!WfNum(C, TEXT("since"), KodWfYearMin, KodWfYearMax, Since))
				{
					return false;
				}
				Out.KindSince.Add(Since);
				return true;
			})
			&& WfObjects(R, TEXT("places"), [&Out](const FJsonObject& C)
			{
				int32 Since = 0;
				if (!WfNum(C, TEXT("since"), KodWfYearMin, KodWfYearMax, Since))
				{
					return false;
				}
				Out.PlaceSince.Add(Since);
				return true;
			})
			&& WfObjects(R, TEXT("regions"), [&Out](const FJsonObject& C)
			{
				FKodWelfareRegion X;
				if (!WfNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name)
					|| !WfNum(C, TEXT("people"), 0, KodWfBig, X.People) || !WfNum(C, TEXT("children"), 0, KodWfBig, X.Children)
					|| !WfNum(C, TEXT("elderly"), 0, KodWfBig, X.Elderly) || !WfLevels(C, TEXT("education"), X.Education) || !WfLevels(C, TEXT("cohort"), X.Cohort)
					|| !WfNum(C, TEXT("literacy"), 0, 1000, X.Literacy) || !WfNum(C, TEXT("enrolment"), 0, 1000, X.Enrolment)
					|| !WfNum(C, TEXT("school_places"), 0, KodWfBig, X.SchoolPlaces) || !WfNum(C, TEXT("training_places"), 0, KodWfBig, X.TrainingPlaces)
					|| !WfNum(C, TEXT("university_places"), 0, KodWfBig, X.UniversityPlaces) || !WfNum(C, TEXT("teachers"), 0, KodWfBig, X.Teachers)
					|| !WfNum(C, TEXT("beds"), 0, KodWfBig, X.Beds) || !WfNum(C, TEXT("doctors"), 0, KodWfBig, X.Doctors)
					|| !WfNum(C, TEXT("access"), 0, 1000, X.Access) || !WfNum(C, TEXT("coverage"), 0, 1000, X.Coverage)
					|| !WfNum(C, TEXT("mortality"), 0, 10000, X.Mortality) || !WfNum(C, TEXT("life_expectancy"), 0, 2000, X.LifeExpectancy)
					|| !WfNum(C, TEXT("deaths"), 0, KodWfBig, X.Deaths))
				{
					return false;
				}
				Out.Regions.Add(MoveTemp(X));
				return true;
			})
			&& WfObjects(R, TEXT("epidemics"), [&Out](const FJsonObject& C)
			{
				FKodWelfareEpidemic X;
				if (!WfNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !WfNum(C, TEXT("region"), 1, MAX_uint32, X.Region)
					|| !WfNum(C, TEXT("r0"), 0, 1000, X.R0) || !WfNum(C, TEXT("lethality"), 0, 1000, X.Lethality)
					|| !WfNum(C, TEXT("infected"), 0, KodWfBig, X.Infected) || !WfNum(C, TEXT("recovered"), 0, KodWfBig, X.Recovered)
					|| !WfNum(C, TEXT("deaths"), 0, KodWfBig, X.Deaths) || !WfNum(C, TEXT("started"), KodWfYearMin, KodWfYearMax, X.Started)
					|| !WfOptYear(C, TEXT("ended"), X.bEnded, X.Ended))
				{
					return false;
				}
				Out.Epidemics.Add(MoveTemp(X));
				return true;
			})
			&& WfObjects(R, TEXT("history"), [&Out](const FJsonObject& C)
			{
				FKodWelfareRecord X;
				if (!WfNum(C, TEXT("year"), KodWfYearMin, KodWfYearMax, X.Year) || !WfNum(C, TEXT("literacy"), 0, 1000, X.Literacy)
					|| !WfNum(C, TEXT("coverage"), 0, 1000, X.Coverage) || !WfNum(C, TEXT("life_expectancy"), 0, 2000, X.LifeExpectancy)
					|| !WfNum(C, TEXT("deaths"), 0, KodWfBig, X.Deaths) || !WfNum(C, TEXT("epidemic_deaths"), 0, KodWfBig, X.EpidemicDeaths)
					|| !WfNum(C, TEXT("treasury"), 0, KodWfBig, X.Treasury))
				{
					return false;
				}
				Out.History.Add(X);
				return true;
			})
			&& WfObjects(R, TEXT("log"), [&Out](const FJsonObject& C)
			{
				int32 Year = 0;
				FString Text;
				if (!WfNum(C, TEXT("year"), KodWfYearMin, KodWfYearMax, Year) || !C.TryGetStringField(TEXT("text"), Text))
				{
					return false;
				}
				Out.Log.Add(FString::Printf(TEXT("%d: %s"), Year, *Text));
				return true;
			});
	}

	FText WfError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("benefit without funding"), LOCTEXT("EBenefitFunding", "Leistungen benötigen Finanzierung: Erst den Leistungsetat erhöhen.")},
			{TEXT("pension without funding"), LOCTEXT("EPensionFunding", "Die Rente braucht Finanzierung: Erst den Rentenetat erhöhen.")},
			{TEXT("allocation below the commitments"), LOCTEXT("ECommitments", "Der Etat deckt die zugesagten Leistungen nicht mehr. Erst Leistungen kürzen.")},
			{TEXT("no pension in this epoch"), LOCTEXT("ENoPension", "Eine staatliche Rente gibt es in dieser Epoche noch nicht.")},
			{TEXT("not yet available in this epoch"), LOCTEXT("EEpoch", "In dieser Epoche noch nicht verfügbar.")},
			{TEXT("only in sandbox"), LOCTEXT("ESandbox", "Nur im Sandbox-Modus möglich.")},
			{TEXT("cannot remove more"), LOCTEXT("ERemove", "So viele gibt es nicht.")},
			{TEXT("already active in the region"), LOCTEXT("EEpidemic", "In der Region läuft bereits eine Epidemie.")},
			{TEXT("name taken"), LOCTEXT("ETaken", "Der Name ist schon vergeben.")},
			{TEXT("retirement age"), LOCTEXT("EAge", "Das Rentenalter liegt zwischen 55 und 75 Jahren.")},
			{TEXT("pension unchanged"), LOCTEXT("EUnchanged", "Die Rente ist unverändert.")},
			{TEXT("benefit unchanged"), LOCTEXT("EBenefitUnchanged", "Die Leistung ist unverändert.")},
			{TEXT("text must"), LOCTEXT("EName", "Der Name muss 1 bis 120 Zeichen lang sein.")},
			{TEXT("too many"), LOCTEXT("ETooMany", "Die Höchstzahl ist erreicht.")},
		};
		for (const FMap& M : Known)
		{
			if (Rust.Contains(M.Key))
			{
				return M.Text;
			}
		}
		switch (Code)
		{
		case 2: return LOCTEXT("EUnknown", "Region oder Leistung ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Sozialdaten konnten nicht aktualisiert werden.");
		}
	}

	uint64 WfSeed(int32 Year)
	{
		return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ 0x0E1Full;
	}

	const uint8* WfBytes(const FTCHARToUTF8& Utf8)
	{
		return reinterpret_cast<const uint8*>(Utf8.Get());
	}
}

FString FKodWelfareView::RegionName(uint32 Id) const
{
	const FKodWelfareRegion* R = FindRegion(Id);
	return R ? R->Name : FString(TEXT("–"));
}

FKodWelfareRegistry::~FKodWelfareRegistry()
{
	if (Handle)
	{
		kod_welfare_destroy(Handle);
	}
}

bool FKodWelfareRegistry::Create(int32 Year)
{
	KodWelfare* Fresh = nullptr;
	if (kod_welfare_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = WfError(3);
		return false;
	}
	if (Handle)
	{
		kod_welfare_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodWelfareRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = WfError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodWelfareView FKodWelfareRegistry::View() const
{
	FKodWelfareView V;
	KodWelfare* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !WfReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_welfare_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Bildung, Gesundheit und Sozialstaat sind nicht verfügbar.");
		return V;
	}
	if (!WfParse(WfUtf8(Bytes), V))
	{
		FKodWelfareView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Sozialdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

bool FKodWelfareRegistry::ChangePlaces(uint32 Region, uint8 Kind, int64 Delta)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_change_places(Handle, Region, Kind, Delta, &Code), Code);
}

bool FKodWelfareRegistry::ChangeStaff(uint32 Region, uint8 Staff, int64 Delta)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_change_staff(Handle, Region, Staff, Delta, &Code), Code);
}

bool FKodWelfareRegistry::ChangeBeds(uint32 Region, int64 Delta)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_change_beds(Handle, Region, Delta, &Code), Code);
}

bool FKodWelfareRegistry::SetAccess(uint32 Region, int32 Access, const FString& Reason)
{
	if (!Handle)
	{
		return false;
	}
	const FTCHARToUTF8 Utf8(*Reason);
	uint32 Code = 0;
	return Finish(kod_welfare_set_access(Handle, Region, static_cast<uint16>(FMath::Clamp(Access, 0, 65535)), WfBytes(Utf8), static_cast<size_t>(Utf8.Length()), &Code), Code);
}

bool FKodWelfareRegistry::SetAllocation(uint8 Area, int64 Amount)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_set_allocation(Handle, Area, Amount, &Code), Code);
}

bool FKodWelfareRegistry::SetRevenue(int64 Amount)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_set_revenue(Handle, Amount, &Code), Code);
}

bool FKodWelfareRegistry::Deposit(int64 Amount, const FString& Reason)
{
	if (!Handle)
	{
		return false;
	}
	const FTCHARToUTF8 Utf8(*Reason);
	uint32 Code = 0;
	return Finish(kod_welfare_deposit(Handle, Amount, WfBytes(Utf8), static_cast<size_t>(Utf8.Length()), &Code), Code);
}

bool FKodWelfareRegistry::SetPension(int32 Age, int64 Amount)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_set_pension(Handle, static_cast<uint8>(FMath::Clamp(Age, 0, 255)), Amount, &Code), Code);
}

uint32 FKodWelfareRegistry::EnactBenefit(const FString& Name, uint8 Kind, int32 Share, int64 Amount)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_welfare_enact_benefit(Handle, WfBytes(Utf8), static_cast<size_t>(Utf8.Length()), Kind,
		static_cast<uint16>(FMath::Clamp(Share, 0, 65535)), Amount, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodWelfareRegistry::ChangeBenefit(uint32 Benefit, int32 Share, int64 Amount)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_change_benefit(Handle, Benefit, static_cast<uint16>(FMath::Clamp(Share, 0, 65535)), Amount, &Code), Code);
}

bool FKodWelfareRegistry::RepealBenefit(uint32 Benefit)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_repeal_benefit(Handle, Benefit, &Code), Code);
}

uint32 FKodWelfareRegistry::StartEpidemic(uint32 Region, const FString& Name, int32 R0, int32 Lethality, int64 Infected)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_welfare_start_epidemic(Handle, Region, WfBytes(Utf8), static_cast<size_t>(Utf8.Length()),
		static_cast<uint16>(FMath::Clamp(R0, 0, 65535)), static_cast<uint16>(FMath::Clamp(Lethality, 0, 65535)), static_cast<uint64>(FMath::Max<int64>(0, Infected)), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodWelfareRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_welfare_set_mode(Handle, Mode, &Code), Code);
}

bool FKodWelfareRegistry::SyncToYear(int32 Year)
{
	if (!Handle || bReseed)
	{
		return Create(Year);
	}
	const int32 Current = KnownYear.IsSet() ? KnownYear.GetValue() : View().Year;
	if (Year == Current)
	{
		return true;
	}
	if (Year < Current)
	{
		// An earlier year belongs to another game: start the example state again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodWfMaxSteps)
	{
		Status = kod_welfare_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always gives the same aggregates.
			Status = kod_welfare_advance_year(Handle, WfSeed(Y), &Code);
		}
	}
	const bool bOk = Finish(Status, Code);
	if (bOk)
	{
		KnownYear = Year;
	}
	else
	{
		KnownYear.Reset();
	}
	return bOk;
}

bool FKodWelfareRegistry::SaveState(TArray<uint8>& Out) const
{
	KodWelfare* H = Handle;
	return H && WfReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_welfare_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodWelfareRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-23 carry no welfare state: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodWelfare* Loaded = nullptr;
	if (kod_welfare_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: welfare rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodWelfare*> Hold = MakeShareable(new KodWelfare*(Loaded), [](KodWelfare** P) { if (*P) { kod_welfare_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_welfare_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodWelfareRegistry::AreaName(uint8 Area)
{
	switch (Area)
	{
	case Education: return LOCTEXT("AEducation", "Bildung");
	case Health: return LOCTEXT("AHealth", "Gesundheit");
	case Pensions: return LOCTEXT("APensions", "Renten");
	case Benefits: return LOCTEXT("ABenefits", "Sozialleistungen");
	default: return LOCTEXT("AUnknown", "Bereich");
	}
}

FText FKodWelfareRegistry::LevelName(uint8 Level)
{
	switch (Level)
	{
	case NoSchool: return LOCTEXT("LNone", "ohne Schulbildung");
	case School: return LOCTEXT("LSchool", "Schule");
	case Vocational: return LOCTEXT("LVocational", "Ausbildung");
	case University: return LOCTEXT("LUniversity", "Hochschule");
	default: return LOCTEXT("LUnknown", "Stufe");
	}
}

FText FKodWelfareRegistry::BenefitName(uint8 Kind)
{
	switch (Kind)
	{
	case Assistance: return LOCTEXT("BAssistance", "Sozialhilfe");
	case Insurance: return LOCTEXT("BInsurance", "Krankenversicherung");
	case Unemployment: return LOCTEXT("BUnemployment", "Arbeitslosengeld");
	case Child: return LOCTEXT("BChild", "Kindergeld");
	default: return LOCTEXT("BUnknown", "Leistung");
	}
}

#undef LOCTEXT_NAMESPACE
