#include "KodCultureRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodCulture"

namespace
{
	constexpr int32 KodCuMaxSteps = 200;
	constexpr double KodCuYearMin = -100000.0;
	constexpr double KodCuYearMax = 100000.0;
	constexpr double KodCuBig = 9.0e15;

	bool CuReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString CuUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool CuInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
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
	bool CuNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!CuInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	/** Year that may be null. */
	bool CuOptYear(const FJsonObject& O, const TCHAR* Key, bool& bSet, int32& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		bSet = !V->IsNull();
		return !bSet || CuNum(O, Key, KodCuYearMin, KodCuYearMax, Out);
	}

	bool CuObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	bool CuEntries(const FJsonObject& R, const TCHAR* Key, uint8 Kind, TArray<FKodCultureEntry>& Out)
	{
		return CuObjects(R, Key, [Kind, &Out](const FJsonObject& C)
			{
				FKodCultureEntry X;
				if (!CuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name)
					|| !CuNum(C, TEXT("defined"), KodCuYearMin, KodCuYearMax, X.Defined) || !CuNum(C, TEXT("national"), 0, 1000, X.National))
				{
					return false;
				}
				if (Kind == FKodCultureRegistry::Culture)
				{
					const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
					if (!C.TryGetArrayField(TEXT("traditions"), List))
					{
						return false;
					}
					for (const TSharedPtr<FJsonValue>& V : *List)
					{
						FString T;
						if (!V.IsValid() || !V->TryGetString(T))
						{
							return false;
						}
						X.Traditions.Add(MoveTemp(T));
					}
				}
				if (Kind == FKodCultureRegistry::Language && !C.TryGetBoolField(TEXT("official"), X.bOfficial))
				{
					return false;
				}
				Out.Add(MoveTemp(X));
				return true;
			});
	}

	bool CuParse(const FString& Json, FKodCultureView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		const TSharedPtr<FJsonObject>* Pol = nullptr;
		if (!CuNum(R, TEXT("year"), KodCuYearMin, KodCuYearMax, Out.Year) || !CuNum(R, TEXT("mode"), 0, 1, Out.Mode)
			|| !CuNum(R, TEXT("people"), 0, KodCuBig, Out.People) || !CuNum(R, TEXT("max_rate"), 0, 1000, Out.MaxRate)
			|| !R.TryGetObjectField(TEXT("indicators"), Ind) || !R.TryGetObjectField(TEXT("policy"), Pol)
			|| !CuNum(R, TEXT("step_count"), 0, MAX_int32, Out.StepCount) || !CuNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& I = **Ind;
		const FJsonObject& P = **Pol;
		const TArray<TSharedPtr<FJsonValue>>* Official = nullptr;
		if (!CuNum(I, TEXT("diversity"), 0, 1000, Out.Diversity) || !CuNum(I, TEXT("multilingual"), 0, 1000, Out.Multilingual)
			|| !CuNum(I, TEXT("freedom"), 0, 1000, Out.Freedom) || !CuNum(I, TEXT("integration"), 0, 1000, Out.Integration)
			|| !CuNum(P, TEXT("freedom"), 0, 3, Out.FreedomLevel) || !CuNum(P, TEXT("state_religion"), 0, MAX_uint32, Out.StateReligion)
			|| !P.TryGetArrayField(TEXT("official"), Official))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *Official)
		{
			int64 Id = 0;
			if (!CuInt(V, 1, MAX_uint32, Id))
			{
				return false;
			}
			Out.Official.Add(static_cast<uint32>(Id));
		}
		return CuEntries(R, TEXT("cultures"), FKodCultureRegistry::Culture, Out.Cultures)
			&& CuEntries(R, TEXT("languages"), FKodCultureRegistry::Language, Out.Languages)
			&& CuEntries(R, TEXT("religions"), FKodCultureRegistry::Religion, Out.Religions)
			&& CuObjects(R, TEXT("regions"), [&Out](const FJsonObject& C)
			{
				FKodCultureRegion X;
				if (!CuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !CuNum(C, TEXT("people"), 0, KodCuBig, X.People)
					|| !CuObjects(C, TEXT("shares"), [&X](const FJsonObject& S)
					{
						FKodCultureShare Sh;
						if (!CuNum(S, TEXT("kind"), 0, 2, Sh.Kind) || !CuNum(S, TEXT("id"), 1, MAX_uint32, Sh.Id) || !CuNum(S, TEXT("permille"), 0, 1000, Sh.Permille))
						{
							return false;
						}
						X.Shares.Add(Sh);
						return true;
					}))
				{
					return false;
				}
				Out.Regions.Add(MoveTemp(X));
				return true;
			})
			&& CuObjects(R, TEXT("institutions"), [&Out](const FJsonObject& C)
			{
				FKodCultureInstitution X;
				if (!CuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !CuNum(C, TEXT("kind"), 0, 2, X.Kind)
					|| !CuNum(C, TEXT("region"), 1, MAX_uint32, X.Region) || !CuNum(C, TEXT("of"), 1, MAX_uint32, X.Of)
					|| !CuNum(C, TEXT("members"), 0, KodCuBig, X.Members) || !CuNum(C, TEXT("founded"), KodCuYearMin, KodCuYearMax, X.Founded)
					|| !CuOptYear(C, TEXT("closed"), X.bClosed, X.Closed))
				{
					return false;
				}
				Out.Institutions.Add(MoveTemp(X));
				return true;
			})
			&& CuObjects(R, TEXT("holidays"), [&Out](const FJsonObject& C)
			{
				FKodCultureHoliday X;
				if (!CuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !CuNum(C, TEXT("month"), 1, 12, X.Month)
					|| !CuNum(C, TEXT("day"), 1, 31, X.Day) || !CuNum(C, TEXT("of_kind"), 0, 255, X.OfKind) || !CuNum(C, TEXT("of"), 0, MAX_uint32, X.Of))
				{
					return false;
				}
				Out.Holidays.Add(MoveTemp(X));
				return true;
			})
			&& CuObjects(R, TEXT("processes"), [&Out](const FJsonObject& C)
			{
				FKodCultureProcess X;
				if (!CuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !CuNum(C, TEXT("region"), 1, MAX_uint32, X.Region) || !CuNum(C, TEXT("kind"), 0, 3, X.Kind)
					|| !CuNum(C, TEXT("from"), 0, MAX_uint32, X.From) || !CuNum(C, TEXT("to"), 0, MAX_uint32, X.To)
					|| !CuNum(C, TEXT("rate"), 0, 1000, X.Rate) || !CuNum(C, TEXT("effective"), 0, 1000, X.Effective)
					|| !CuNum(C, TEXT("started"), KodCuYearMin, KodCuYearMax, X.Started) || !CuNum(C, TEXT("status"), 0, 2, X.Status)
					|| !CuNum(C, TEXT("moved"), 0, KodCuBig, X.Moved) || !CuOptYear(C, TEXT("ended"), X.bEnded, X.Ended))
				{
					return false;
				}
				Out.Processes.Add(X);
				return true;
			})
			&& CuObjects(R, TEXT("steps"), [&Out](const FJsonObject& C)
			{
				FKodCultureStep X;
				if (!CuNum(C, TEXT("year"), KodCuYearMin, KodCuYearMax, X.Year) || !CuNum(C, TEXT("process"), 1, MAX_uint32, X.Process)
					|| !CuNum(C, TEXT("rate"), 0, 1000, X.Rate) || !CuNum(C, TEXT("moved"), 0, 1000, X.Moved))
				{
					return false;
				}
				Out.Steps.Add(X);
				return true;
			});
	}

	FText CuError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("realism: a process"), LOCTEXT("ERate", "Im Realismus ändert ein Prozess höchstens 5 % im Jahr.")},
			{TEXT("only the state religion may grow"), LOCTEXT("ESuppressed", "Ohne Religionsfreiheit darf nur die Staatsreligion wachsen.")},
			{TEXT("only the state religion may open"), LOCTEXT("ESuppressedWorship", "Ohne Religionsfreiheit darf nur die Staatsreligion Gotteshäuser eröffnen.")},
			{TEXT("needs a state religion"), LOCTEXT("EStateReligion", "Eine Staatskirche braucht eine Staatsreligion.")},
			{TEXT("nobody in the region holds"), LOCTEXT("ENoSource", "In der Region gehört niemand der Ausgangsgruppe an.")},
			{TEXT("speaks the language already"), LOCTEXT("EAllSpeak", "In der Region sprechen bereits alle diese Sprache.")},
			{TEXT("already active"), LOCTEXT("EActive", "Derselbe Prozess läuft in der Region bereits.")},
			{TEXT("source and target"), LOCTEXT("ESame", "Ausgang und Ziel sind gleich.")},
			{TEXT("not active"), LOCTEXT("ENotActive", "Der Prozess läuft nicht mehr.")},
			{TEXT("is closed"), LOCTEXT("EClosed", "Die Institution ist geschlossen.")},
			{TEXT("members must"), LOCTEXT("EMembers", "Eine Institution hat höchstens so viele Mitglieder wie die Region Einwohner.")},
			{TEXT("date must"), LOCTEXT("EDate", "Das Datum ist ungültig.")},
			{TEXT("name already used"), LOCTEXT("ETaken", "Der Name ist schon vergeben.")},
			{TEXT("name must"), LOCTEXT("EName", "Der Name muss 1 bis 120 Zeichen lang sein.")},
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
		case 2: return LOCTEXT("EUnknown", "Kultur, Sprache, Religion, Region oder Prozess ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Kulturdaten konnten nicht aktualisiert werden.");
		}
	}

	uint64 CuSeed(int32 Year)
	{
		return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ 0xC017ull;
	}

	const TArray<FKodCultureEntry> KodCuNoEntries;
}

int32 FKodCultureRegion::Share(uint8 Kind, uint32 Of) const
{
	const FKodCultureShare* S = Shares.FindByPredicate([Kind, Of](const FKodCultureShare& X) { return X.Kind == Kind && X.Id == Of; });
	return S ? S->Permille : 0;
}

int32 FKodCultureRegion::Sum(uint8 Kind) const
{
	int32 N = 0;
	for (const FKodCultureShare& S : Shares)
	{
		N += S.Kind == Kind ? S.Permille : 0;
	}
	return N;
}

uint32 FKodCultureRegion::Largest(uint8 Kind, uint32 Except) const
{
	uint32 Best = 0;
	int32 Most = 0;
	for (const FKodCultureShare& S : Shares)
	{
		if (S.Kind == Kind && S.Id != Except && S.Permille > Most)
		{
			Best = S.Id;
			Most = S.Permille;
		}
	}
	return Best;
}

const TArray<FKodCultureEntry>& FKodCultureView::Entries(uint8 Kind) const
{
	switch (Kind)
	{
	case FKodCultureRegistry::Culture: return Cultures;
	case FKodCultureRegistry::Language: return Languages;
	case FKodCultureRegistry::Religion: return Religions;
	default: return KodCuNoEntries;
	}
}

const FKodCultureEntry* FKodCultureView::Find(uint8 Kind, uint32 Id) const
{
	return Entries(Kind).FindByPredicate([Id](const FKodCultureEntry& E) { return E.Id == Id; });
}

FString FKodCultureView::Name(uint8 Kind, uint32 Id) const
{
	if (Kind == FKodCultureRegistry::Religion && Id == 0)
	{
		return LOCTEXT("NoReligion", "keine Religion").ToString();
	}
	const FKodCultureEntry* E = Find(Kind, Id);
	return E ? E->Name : FString(TEXT("–"));
}

int32 FKodCultureView::OpenInstitutions() const
{
	return Institutions.FilterByPredicate([](const FKodCultureInstitution& I) { return !I.bClosed; }).Num();
}

int32 FKodCultureView::ActiveProcesses() const
{
	return Processes.FilterByPredicate([](const FKodCultureProcess& P) { return P.Status == FKodCultureRegistry::Active; }).Num();
}

FKodCultureRegistry::~FKodCultureRegistry()
{
	if (Handle)
	{
		kod_culture_destroy(Handle);
	}
}

bool FKodCultureRegistry::Create(int32 Year)
{
	KodCulture* Fresh = nullptr;
	if (kod_culture_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = CuError(3);
		return false;
	}
	if (Handle)
	{
		kod_culture_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodCultureRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = CuError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodCultureView FKodCultureRegistry::View() const
{
	FKodCultureView V;
	KodCulture* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !CuReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_culture_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Kultur, Religion und Sprache sind nicht verfügbar.");
		return V;
	}
	if (!CuParse(CuUtf8(Bytes), V))
	{
		FKodCultureView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Kulturdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

uint32 FKodCultureRegistry::Define(uint8 Kind, const FString& Name)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_culture_define(Handle, Kind, reinterpret_cast<const uint8*>(Utf8.Get()), static_cast<size_t>(Utf8.Length()), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodCultureRegistry::AddTradition(uint32 Culture, const FString& Name)
{
	if (!Handle)
	{
		return false;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0;
	return Finish(kod_culture_add_tradition(Handle, Culture, reinterpret_cast<const uint8*>(Utf8.Get()), static_cast<size_t>(Utf8.Length()), &Code), Code);
}

uint32 FKodCultureRegistry::StartProcess(uint32 Region, uint8 Kind, uint32 From, uint32 To, int32 Rate)
{
	if (!Handle)
	{
		return 0;
	}
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_culture_start_process(Handle, Region, Kind, From, To, static_cast<uint16>(FMath::Clamp(Rate, 0, 65535)), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodCultureRegistry::SetRate(uint32 Process, int32 Rate)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_set_rate(Handle, Process, static_cast<uint16>(FMath::Clamp(Rate, 0, 65535)), &Code), Code);
}

bool FKodCultureRegistry::StopProcess(uint32 Process)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_stop_process(Handle, Process, &Code), Code);
}

uint32 FKodCultureRegistry::FoundInstitution(const FString& Name, uint8 Kind, uint32 Region, uint32 Of, int64 Members)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_culture_found_institution(Handle, reinterpret_cast<const uint8*>(Utf8.Get()), static_cast<size_t>(Utf8.Length()), Kind, Region, Of,
		static_cast<uint64>(FMath::Max<int64>(0, Members)), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodCultureRegistry::CloseInstitution(uint32 Institution)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_close_institution(Handle, Institution, &Code), Code);
}

uint32 FKodCultureRegistry::AddHoliday(const FString& Name, int32 Month, int32 Day, uint8 OfKind, uint32 Of)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_culture_add_holiday(Handle, reinterpret_cast<const uint8*>(Utf8.Get()), static_cast<size_t>(Utf8.Length()),
		static_cast<uint8>(FMath::Clamp(Month, 0, 255)), static_cast<uint8>(FMath::Clamp(Day, 0, 255)), OfKind, Of, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodCultureRegistry::RemoveHoliday(uint32 Holiday)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_remove_holiday(Handle, Holiday, &Code), Code);
}

bool FKodCultureRegistry::SetFreedom(uint8 Freedom)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_set_freedom(Handle, Freedom, &Code), Code);
}

bool FKodCultureRegistry::SetStateReligion(uint32 Religion)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_set_state_religion(Handle, Religion, &Code), Code);
}

bool FKodCultureRegistry::SetOfficial(uint32 Language, bool bOfficial)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_set_official(Handle, Language, bOfficial ? 1 : 0, &Code), Code);
}

bool FKodCultureRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_culture_set_mode(Handle, Mode, &Code), Code);
}

bool FKodCultureRegistry::SyncToYear(int32 Year)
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
	if (Year - Current > KodCuMaxSteps)
	{
		Status = kod_culture_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always moves the same shares.
			Status = kod_culture_advance_year(Handle, CuSeed(Y), &Code);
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

bool FKodCultureRegistry::SaveState(TArray<uint8>& Out) const
{
	KodCulture* H = Handle;
	return H && CuReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_culture_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodCultureRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-20 carry no culture state: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodCulture* Loaded = nullptr;
	if (kod_culture_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: culture rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodCulture*> Hold = MakeShareable(new KodCulture*(Loaded), [](KodCulture** P) { if (*P) { kod_culture_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_culture_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodCultureRegistry::KindName(uint8 Kind)
{
	switch (Kind)
	{
	case Culture: return LOCTEXT("KCulture", "Kultur");
	case Language: return LOCTEXT("KLanguage", "Sprache");
	case Religion: return LOCTEXT("KReligion", "Religion");
	default: return LOCTEXT("KState", "Staat");
	}
}

FText FKodCultureRegistry::InstitutionName(uint8 Kind)
{
	switch (Kind)
	{
	case School: return LOCTEXT("ISchool", "Schule");
	case Worship: return LOCTEXT("IWorship", "Gotteshaus");
	case Association: return LOCTEXT("IAssociation", "Kulturverein");
	default: return LOCTEXT("IUnknown", "Institution");
	}
}

FText FKodCultureRegistry::FreedomName(uint8 Freedom)
{
	switch (Freedom)
	{
	case Free: return LOCTEXT("FFree", "frei");
	case Tolerated: return LOCTEXT("FTolerated", "toleriert");
	case StateChurch: return LOCTEXT("FStateChurch", "Staatskirche");
	case Suppressed: return LOCTEXT("FSuppressed", "unterdrückt");
	default: return LOCTEXT("FUnknown", "unbekannt");
	}
}

FText FKodCultureRegistry::ProcessName(uint8 Kind)
{
	switch (Kind)
	{
	case Assimilation: return LOCTEXT("PAssimilation", "Assimilation");
	case Acquisition: return LOCTEXT("PAcquisition", "Spracherwerb");
	case Shift: return LOCTEXT("PShift", "Sprachwechsel");
	case Conversion: return LOCTEXT("PConversion", "Konversion");
	default: return LOCTEXT("PUnknown", "Prozess");
	}
}

FText FKodCultureRegistry::StatusName(uint8 Status)
{
	switch (Status)
	{
	case Active: return LOCTEXT("SActive", "läuft");
	case Completed: return LOCTEXT("SCompleted", "abgeschlossen");
	case Stopped: return LOCTEXT("SStopped", "beendet");
	default: return LOCTEXT("SUnknown", "unbekannt");
	}
}

uint8 FKodCultureRegistry::InstitutionFor(uint8 Kind)
{
	return Kind == Language ? School : Kind == Religion ? Worship : Association;
}

uint8 FKodCultureRegistry::ProcessFor(uint8 Kind)
{
	return Kind == Language ? Acquisition : Kind == Religion ? Conversion : Assimilation;
}

#undef LOCTEXT_NAMESPACE
