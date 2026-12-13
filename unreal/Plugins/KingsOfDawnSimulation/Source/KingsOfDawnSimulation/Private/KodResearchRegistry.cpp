#include "KodResearchRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodResearch"

namespace
{
	constexpr int32 KodResMaxSteps = 200;
	constexpr double KodResYearMin = -100000.0;
	constexpr double KodResYearMax = 100000.0;
	constexpr double KodResBig = 9.0e15;

	bool ResReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString ResUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool ResInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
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
	bool ResNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!ResInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	/** A number or null (null leaves `bSet` false and `Out` untouched). */
	template <typename T>
	bool ResOpt(const FJsonObject& O, const TCHAR* Key, double Min, double Max, bool& bSet, T& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		bSet = !V->IsNull();
		return !bSet || ResNum(O, Key, Min, Max, Out);
	}

	bool ResBool(const FJsonObject& O, const TCHAR* Key, bool& Out)
	{
		return O.TryGetBoolField(Key, Out);
	}

	bool ResObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	bool ResIds(const FJsonObject& O, const TCHAR* Key, TArray<uint32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 X = 0;
			if (!ResInt(V, 1, MAX_uint32, X))
			{
				return false;
			}
			Out.Add(static_cast<uint32>(X));
		}
		return true;
	}

	bool ResParseTech(const FJsonObject& C, FKodResTech& X)
	{
		bool bInstitution = false, bSource = false, bDiffusion = false;
		if (!ResNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("key"), X.Key) || !C.TryGetStringField(TEXT("name"), X.Name)
			|| !ResNum(C, TEXT("field"), 0, 3, X.Field) || !ResNum(C, TEXT("year"), KodResYearMin, KodResYearMax, X.Year)
			|| !ResNum(C, TEXT("cost"), 0, KodResBig, X.Cost) || !ResNum(C, TEXT("cost_now"), 0, KodResBig, X.CostNow)
			|| !ResNum(C, TEXT("early"), 0, KodResYearMax * 2, X.Early) || !ResNum(C, TEXT("surcharge"), 0, 100000, X.Surcharge)
			|| !ResNum(C, TEXT("discount"), 0, 1000, X.Discount) || !ResBool(C, TEXT("abroad"), X.bAbroad)
			|| !ResBool(C, TEXT("patentable"), X.bPatentable) || !ResNum(C, TEXT("status"), 0, 3, X.Status)
			|| !ResOpt(C, TEXT("institution"), 0, 5, bInstitution, X.Institution) || !ResIds(C, TEXT("prerequisites"), X.Prerequisites)
			|| !ResIds(C, TEXT("missing"), X.Missing) || !ResOpt(C, TEXT("known_year"), KodResYearMin, KodResYearMax, X.bKnown, X.KnownYear)
			|| !ResOpt(C, TEXT("source"), 0, 4, bSource, X.Source) || !ResNum(C, TEXT("patent_holder"), -1, MAX_uint32, X.PatentHolder)
			|| !ResOpt(C, TEXT("diffusion"), 0, 1000, bDiffusion, X.Diffusion))
		{
			return false;
		}
		if (!bInstitution)
		{
			X.Institution = -1;
		}
		if (!bDiffusion)
		{
			X.Diffusion = -1;
		}
		return true;
	}

	bool ResParseInstitution(const FJsonObject& C, FKodResInstitution& X)
	{
		if (!ResNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !ResNum(C, TEXT("kind"), 0, 5, X.Kind)
			|| !ResNum(C, TEXT("founded"), KodResYearMin, KodResYearMax, X.Founded) || !ResNum(C, TEXT("points"), 0, KodResBig, X.Points)
			|| !ResNum(C, TEXT("upkeep"), 0, KodResBig, X.Upkeep))
		{
			return false;
		}
		const TSharedPtr<FJsonValue> P = C.TryGetField(TEXT("project"));
		if (!P.IsValid())
		{
			return false;
		}
		if (P->IsNull())
		{
			return true;
		}
		const TSharedPtr<FJsonObject>* Project = nullptr;
		bool bDays = false;
		if (!P->TryGetObject(Project) || !ResNum(**Project, TEXT("tech"), 1, MAX_uint32, X.Tech)
			|| !ResNum(**Project, TEXT("progress"), 0, KodResBig, X.Progress) || !ResNum(**Project, TEXT("cost"), 0, KodResBig, X.ProjectCost)
			|| !ResNum(**Project, TEXT("started"), KodResYearMin, KodResYearMax, X.Started) || !ResOpt(**Project, TEXT("days"), 0, KodResBig, bDays, X.Days))
		{
			return false;
		}
		if (!bDays)
		{
			X.Days = -1;
		}
		X.bProject = true;
		return true;
	}

	bool ResParse(const FString& Json, FKodResearchView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		if (!ResNum(R, TEXT("year"), KodResYearMin, KodResYearMax, Out.Year) || !ResNum(R, TEXT("mode"), 0, 1, Out.Mode)
			|| !ResNum(R, TEXT("patent_since"), KodResYearMin, KodResYearMax, Out.PatentSince) || !ResNum(R, TEXT("patent_years"), 0, 1000, Out.PatentYears)
			|| !ResNum(R, TEXT("early_max"), 0, 100000, Out.EarlyMax) || !ResNum(R, TEXT("budget"), 0, 2000, Out.Budget)
			|| !ResNum(R, TEXT("education"), 0, 1000, Out.Education) || !ResNum(R, TEXT("spent"), 0, KodResBig, Out.Spent)
			|| !ResNum(R, TEXT("royalties"), 0, KodResBig, Out.Royalties) || !ResNum(R, TEXT("licences"), 0, KodResBig, Out.Licences)
			|| !R.TryGetObjectField(TEXT("indicators"), Ind) || !ResNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& I = **Ind;
		if (!ResNum(I, TEXT("known"), 0, MAX_int32, Out.Known) || !ResNum(I, TEXT("total"), 0, MAX_int32, Out.Total)
			|| !ResNum(I, TEXT("available"), 0, MAX_int32, Out.Available) || !ResNum(I, TEXT("slots"), 0, MAX_int32, Out.Slots)
			|| !ResNum(I, TEXT("active"), 0, MAX_int32, Out.Active) || !ResNum(I, TEXT("points"), 0, KodResBig, Out.Points)
			|| !ResNum(I, TEXT("budget_money"), 0, KodResBig, Out.BudgetMoney) || !ResNum(I, TEXT("own_patents"), 0, MAX_int32, Out.OwnPatents)
			|| !ResNum(I, TEXT("foreign_patents"), 0, MAX_int32, Out.ForeignPatents) || !ResNum(I, TEXT("spreading"), 0, MAX_int32, Out.Spreading))
		{
			return false;
		}
		return ResObjects(R, TEXT("kinds"), [&Out](const FJsonObject& C)
			{
				FKodResKind X;
				bool bRequires = false;
				if (!ResNum(C, TEXT("kind"), 0, 5, X.Kind) || !ResNum(C, TEXT("output"), 0, KodResBig, X.Output) || !ResNum(C, TEXT("points"), 0, KodResBig, X.Points)
					|| !ResNum(C, TEXT("upkeep"), 0, KodResBig, X.Upkeep) || !ResOpt(C, TEXT("requires"), 1, MAX_uint32, bRequires, X.Requires)
					|| !ResBool(C, TEXT("allowed"), X.bAllowed))
				{
					return false;
				}
				Out.Kinds.Add(X);
				return true;
			})
			&& ResObjects(R, TEXT("technologies"), [&Out](const FJsonObject& C)
			{
				FKodResTech X;
				if (!ResParseTech(C, X))
				{
					return false;
				}
				Out.Technologies.Add(MoveTemp(X));
				return true;
			})
			&& ResObjects(R, TEXT("institutions"), [&Out](const FJsonObject& C)
			{
				FKodResInstitution X;
				if (!ResParseInstitution(C, X))
				{
					return false;
				}
				Out.Institutions.Add(MoveTemp(X));
				return true;
			})
			&& ResObjects(R, TEXT("foreign"), [&Out](const FJsonObject& C)
			{
				FKodResForeign X;
				if (!ResNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !ResNum(C, TEXT("lead"), -1000, 1000, X.Lead)
					|| !ResNum(C, TEXT("known"), 0, MAX_int32, X.Known) || !ResNum(C, TEXT("ahead"), 0, MAX_int32, X.Ahead))
				{
					return false;
				}
				Out.Foreign.Add(MoveTemp(X));
				return true;
			})
			&& ResObjects(R, TEXT("patents"), [&Out](const FJsonObject& C)
			{
				FKodResPatent X;
				bool bHolder = false;
				if (!ResNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !ResNum(C, TEXT("tech"), 1, MAX_uint32, X.Tech)
					|| !ResOpt(C, TEXT("holder"), 1, MAX_uint32, bHolder, X.Holder) || !ResNum(C, TEXT("granted"), KodResYearMin, KodResYearMax, X.Granted)
					|| !ResNum(C, TEXT("expires"), KodResYearMin, KodResYearMax, X.Expires) || !ResBool(C, TEXT("active"), X.bActive))
				{
					return false;
				}
				Out.Patents.Add(X);
				return true;
			})
			&& ResObjects(R, TEXT("history"), [&Out](const FJsonObject& C)
			{
				FKodResRecord X;
				if (!ResNum(C, TEXT("year"), KodResYearMin, KodResYearMax, X.Year) || !ResNum(C, TEXT("known"), 0, MAX_int32, X.Known)
					|| !ResNum(C, TEXT("points"), 0, KodResBig, X.Points) || !ResNum(C, TEXT("learned"), 0, MAX_int32, X.Learned))
				{
					return false;
				}
				Out.History.Add(X);
				return true;
			})
			&& ResObjects(R, TEXT("log"), [&Out](const FJsonObject& C)
			{
				int32 Year = 0;
				FString Text;
				if (!ResNum(C, TEXT("year"), KodResYearMin, KodResYearMax, Year) || !C.TryGetStringField(TEXT("text"), Text))
				{
					return false;
				}
				Out.Log.Add(FString::Printf(TEXT("%d: %s"), Year, *Text));
				return true;
			});
	}

	FText ResError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("prerequisites would form a cycle"), LOCTEXT("ECycle", "Diese Voraussetzungen würden einen Kreis im Technologiebaum bilden.")},
			{TEXT("cannot require itself"), LOCTEXT("ESelf", "Eine Technologie kann nicht sich selbst voraussetzen.")},
			{TEXT("known technology needs known prerequisites"), LOCTEXT("EKnownPre", "Eine bekannte Technologie braucht bekannte Voraussetzungen.")},
			{TEXT("prerequisites missing"), LOCTEXT("EMissing", "Dafür fehlen noch Voraussetzungen.")},
			{TEXT("institution too small"), LOCTEXT("ESmall", "Dafür braucht es ein größeres Institut.")},
			{TEXT("institution is busy"), LOCTEXT("EBusy", "Das Institut forscht schon an etwas anderem.")},
			{TEXT("already being researched"), LOCTEXT("EResearched", "Daran wird schon geforscht.")},
			{TEXT("technology already known"), LOCTEXT("EKnown", "Die Technologie ist schon bekannt.")},
			{TEXT("institution needs a technology"), LOCTEXT("ENeeds", "Für diese Art Institut fehlt im Realismus noch die nötige Technologie.")},
			{TEXT("no foreign patent in force"), LOCTEXT("ENoPatent", "Auf diese Technologie gibt es kein ausländisches Patent, das sich lizenzieren ließe.")},
			{TEXT("no project"), LOCTEXT("ENoProject", "Das Institut hat kein Forschungsprojekt.")},
			{TEXT("only in the sandbox"), LOCTEXT("ESandbox", "Nur im Sandbox-Modus möglich.")},
			{TEXT("mode unchanged"), LOCTEXT("EMode", "Dieser Modus ist schon eingestellt.")},
			{TEXT("key already used"), LOCTEXT("EKey", "Der Schlüssel ist schon vergeben.")},
			{TEXT("budget must"), LOCTEXT("EBudget", "Das Budget muss zwischen 0 und 200 % liegen.")},
			{TEXT("education must"), LOCTEXT("EEducation", "Die Bildung muss zwischen 0 und 100 % liegen.")},
			{TEXT("text must"), LOCTEXT("EName", "Der Text muss 1 bis 120 Zeichen lang sein.")},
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
		case 2: return LOCTEXT("EUnknown", "Technologie, Institut oder Staat ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Forschungsdaten konnten nicht aktualisiert werden.");
		}
	}

	const uint8* ResBytes(const FTCHARToUTF8& Utf8)
	{
		return reinterpret_cast<const uint8*>(Utf8.Get());
	}

	uint16 ResPermille(int32 Value)
	{
		return static_cast<uint16>(FMath::Clamp(Value, 0, 65535));
	}
}

FString FKodResearchView::TechName(uint32 Id) const
{
	const FKodResTech* T = FindTech(Id);
	return T ? T->Name : FString(TEXT("–"));
}

FString FKodResearchView::ForeignName(uint32 Id) const
{
	const FKodResForeign* F = Foreign.FindByPredicate([Id](const FKodResForeign& X) { return X.Id == Id; });
	return F ? F->Name : FString(TEXT("–"));
}

uint32 FKodResearchView::ResearchedBy(uint32 Tech) const
{
	const FKodResInstitution* I = Institutions.FindByPredicate([Tech](const FKodResInstitution& X) { return X.bProject && X.Tech == Tech; });
	return I ? I->Id : 0;
}

FKodResearchRegistry::~FKodResearchRegistry()
{
	if (Handle)
	{
		kod_research_destroy(Handle);
	}
}

uint64 FKodResearchRegistry::SeedOf(int32 Year)
{
	return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ 0x0F26ull;
}

bool FKodResearchRegistry::Create(int32 Year)
{
	KodResearch* Fresh = nullptr;
	if (kod_research_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = ResError(3);
		return false;
	}
	if (Handle)
	{
		kod_research_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodResearchRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = ResError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodResearchView FKodResearchRegistry::View() const
{
	FKodResearchView V;
	KodResearch* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !ResReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_research_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Die Forschung ist nicht verfügbar.");
		return V;
	}
	if (!ResParse(ResUtf8(Bytes), V))
	{
		FKodResearchView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Forschungsdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

uint32 FKodResearchRegistry::FoundInstitution(const FString& Name, uint8 Kind)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_research_found_institution(Handle, ResBytes(Utf8), static_cast<size_t>(Utf8.Length()), Kind, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodResearchRegistry::CloseInstitution(uint32 Institution)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_close_institution(Handle, Institution, &Code), Code);
}

bool FKodResearchRegistry::SetBudget(int32 Level)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_set_budget(Handle, ResPermille(Level), &Code), Code);
}

bool FKodResearchRegistry::SetEducation(int32 Level)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_set_education(Handle, ResPermille(Level), &Code), Code);
}

bool FKodResearchRegistry::StartResearch(uint32 Institution, uint32 Tech)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_start(Handle, Institution, Tech, &Code), Code);
}

bool FKodResearchRegistry::CancelResearch(uint32 Institution)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_cancel(Handle, Institution, &Code), Code);
}

bool FKodResearchRegistry::BuyLicence(uint32 Tech)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_buy_licence(Handle, Tech, &Code), Code);
}

bool FKodResearchRegistry::GrantTechnology(uint32 Tech)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_grant(Handle, Tech, &Code), Code);
}

bool FKodResearchRegistry::SetPrerequisites(uint32 Tech, const TArray<uint32>& Prerequisites)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_set_prerequisites(Handle, Tech, Prerequisites.GetData(), static_cast<size_t>(Prerequisites.Num()), &Code), Code);
}

uint32 FKodResearchRegistry::AddTechnology(const FString& Key, const FString& Name, uint8 Field, int32 Year, int64 Cost, const TArray<uint32>& Prerequisites, int32 Institution, bool bPatentable)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 KeyUtf8(*Key);
	const FTCHARToUTF8 NameUtf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_research_add_technology(Handle, ResBytes(KeyUtf8), static_cast<size_t>(KeyUtf8.Length()), ResBytes(NameUtf8),
		static_cast<size_t>(NameUtf8.Length()), Field, Year, static_cast<uint64>(FMath::Max<int64>(0, Cost)), Prerequisites.GetData(),
		static_cast<size_t>(Prerequisites.Num()), Institution, bPatentable ? 1 : 0, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodResearchRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_research_set_mode(Handle, Mode, &Code), Code);
}

bool FKodResearchRegistry::AdvanceYear(uint64 Seed)
{
	uint32 Code = 0;
	const bool bOk = Handle && Finish(kod_research_advance_year(Handle, Seed, &Code), Code);
	KnownYear.Reset();
	return bOk;
}

uint32 FKodResearchRegistry::PickInField(const FKodResearchView& V, uint8 Field, uint32& OutInstitution)
{
	OutInstitution = 0;
	const FKodResTech* Best = nullptr;
	const FKodResInstitution* BestAt = nullptr;
	for (const FKodResTech& T : V.Technologies)
	{
		if (T.Field != Field || T.Status != Available || (Best && Best->Year <= T.Year))
		{
			continue;
		}
		// The least capable idle institution that can take it: big ones stay free.
		const FKodResInstitution* At = nullptr;
		for (const FKodResInstitution& I : V.Institutions)
		{
			if (!I.bProject && I.Kind >= T.Institution && (!At || I.Kind < At->Kind))
			{
				At = &I;
			}
		}
		if (At)
		{
			Best = &T;
			BestAt = At;
		}
	}
	if (!Best)
	{
		return 0;
	}
	OutInstitution = BestAt->Id;
	return Best->Id;
}

bool FKodResearchRegistry::StartInField(uint8 Field)
{
	const FKodResearchView V = View();
	uint32 Institution = 0;
	const uint32 Tech = PickInField(V, Field, Institution);
	if (Tech == 0)
	{
		const bool bIdle = V.Institutions.ContainsByPredicate([](const FKodResInstitution& I) { return !I.bProject; });
		Message = bIdle ? LOCTEXT("ENothing", "In diesem Bereich gibt es gerade nichts, was ein freies Institut erforschen kann.")
						: LOCTEXT("ENoSlot", "Alle Institute forschen schon. Gründe ein neues oder brich ein Projekt ab.");
		Changed.Broadcast();
		return false;
	}
	return StartResearch(Institution, Tech);
}

bool FKodResearchRegistry::SyncToYear(int32 Year)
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
		// An earlier year belongs to another game: start the example country again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodResMaxSteps)
	{
		Status = kod_research_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always brings the same progress.
			Status = kod_research_advance_year(Handle, SeedOf(Y), &Code);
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

bool FKodResearchRegistry::SaveState(TArray<uint8>& Out) const
{
	KodResearch* H = Handle;
	return H && ResReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_research_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodResearchRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-26 carry no research: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodResearch* Loaded = nullptr;
	if (kod_research_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: research rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodResearch*> Hold = MakeShareable(new KodResearch*(Loaded), [](KodResearch** P) { if (*P) { kod_research_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_research_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodResearchRegistry::FieldName(uint8 Field)
{
	switch (Field)
	{
	case Basics: return LOCTEXT("FBasics", "Grundlagen");
	case Industry: return LOCTEXT("FIndustry", "Industrie");
	case Medicine: return LOCTEXT("FMedicine", "Medizin");
	case Transport: return LOCTEXT("FTransport", "Verkehr");
	default: return LOCTEXT("FUnknown", "Bereich");
	}
}

FText FKodResearchRegistry::KindName(uint8 Kind)
{
	switch (Kind)
	{
	case Workshop: return LOCTEXT("KWorkshop", "Werkstatt");
	case Monastery: return LOCTEXT("KMonastery", "Klosterschule");
	case University: return LOCTEXT("KUniversity", "Universität");
	case Academy: return LOCTEXT("KAcademy", "Akademie");
	case IndustrialLab: return LOCTEXT("KLab", "Industrielabor");
	case ResearchCentre: return LOCTEXT("KCentre", "Forschungszentrum");
	default: return LOCTEXT("KUnknown", "Institut");
	}
}

FText FKodResearchRegistry::StatusName(uint8 Status)
{
	switch (Status)
	{
	case Known: return LOCTEXT("SKnown", "Bekannt");
	case Researching: return LOCTEXT("SResearching", "In Forschung");
	case Available: return LOCTEXT("SAvailable", "Erforschbar");
	default: return LOCTEXT("SLocked", "Gesperrt");
	}
}

FText FKodResearchRegistry::SourceName(uint8 Source)
{
	switch (Source)
	{
	case Start: return LOCTEXT("OStart", "von Beginn an");
	case Research: return LOCTEXT("OResearch", "erforscht");
	case Transfer: return LOCTEXT("OTransfer", "Wissenstransfer");
	case Licence: return LOCTEXT("OLicence", "Lizenz");
	case Grant: return LOCTEXT("OGrant", "gewährt (Sandbox)");
	default: return LOCTEXT("OUnknown", "–");
	}
}

#undef LOCTEXT_NAMESPACE
