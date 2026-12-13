#include "KodOpinionRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodOpinion"

namespace
{
	constexpr int32 KodOpMaxSteps = 200;
	constexpr double KodOpYearMin = -100000.0;
	constexpr double KodOpYearMax = 100000.0;
	constexpr double KodOpBig = 9.0e15;

	bool OpReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString OpUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool OpInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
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
	bool OpNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!OpInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	bool OpObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	bool OpInts(const FJsonObject& O, const TCHAR* Key, int32 Count, double Min, double Max, TArray<int32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List) || (Count >= 0 && List->Num() != Count))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 X = 0;
			if (!OpInt(V, Min, Max, X))
			{
				return false;
			}
			Out.Add(static_cast<int32>(X));
		}
		return true;
	}

	bool OpParse(const FString& Json, FKodOpinionView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		if (!OpNum(R, TEXT("year"), KodOpYearMin, KodOpYearMax, Out.Year) || !OpNum(R, TEXT("mode"), 0, 1, Out.Mode)
			|| !OpNum(R, TEXT("people"), 0, KodOpBig, Out.People) || !OpNum(R, TEXT("freedom"), 0, 2, Out.Freedom)
			|| !OpNum(R, TEXT("media_effect"), -1000, 1000, Out.MediaEffect) || !OpNum(R, TEXT("strike_days"), 0, KodOpBig, Out.StrikeDays)
			|| !OpNum(R, TEXT("crisis_below"), 0, 1000, Out.CrisisBelow) || !OpNum(R, TEXT("max_level"), 1, 100, Out.MaxLevel)
			|| !OpNum(R, TEXT("unions_since"), -100000, 100000, Out.UnionsSince)
			|| !R.TryGetObjectField(TEXT("indicators"), Ind) || !OpInts(R, TEXT("conditions"), 6, 0, 1000, Out.Conditions)
			|| !OpNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& I = **Ind;
		if (!OpNum(I, TEXT("satisfaction"), 0, 1000, Out.Satisfaction) || !OpNum(I, TEXT("legitimacy"), 0, 1000, Out.Legitimacy)
			|| !OpNum(I, TEXT("trust"), 0, 1000, Out.Trust) || !OpNum(I, TEXT("calm"), 0, 1000, Out.Calm)
			|| !OpNum(I, TEXT("unions"), 0, 1000, Out.Unions) || !OpNum(I, TEXT("business"), 0, 1000, Out.Business)
			|| !OpNum(I, TEXT("strike_risk"), 0, 1000, Out.StrikeRisk) || !OpNum(I, TEXT("protests"), 0, MAX_int32, Out.ActiveProtests)
			|| !I.TryGetBoolField(TEXT("crisis"), Out.bCrisis))
		{
			return false;
		}
		return OpObjects(R, TEXT("media_since"), [&Out](const FJsonObject& C)
			{
				int32 Since = 0;
				if (!OpNum(C, TEXT("since"), KodOpYearMin, KodOpYearMax, Since))
				{
					return false;
				}
				Out.MediaSince.Add(Since);
				return true;
			})
			&& OpObjects(R, TEXT("regions"), [&Out](const FJsonObject& C)
			{
				FKodOpinionRegion X;
				if (!OpNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !OpNum(C, TEXT("people"), 0, KodOpBig, X.People))
				{
					return false;
				}
				Out.Regions.Add(MoveTemp(X));
				return true;
			})
			&& OpObjects(R, TEXT("groups"), [&Out](const FJsonObject& C)
			{
				FKodOpinionGroup X;
				const TSharedPtr<FJsonObject>* E = nullptr;
				if (!OpNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !OpNum(C, TEXT("kind"), 0, 6, X.Kind)
					|| !OpNum(C, TEXT("size"), 0, 1000, X.Size) || !OpNum(C, TEXT("members"), 0, KodOpBig, X.Members)
					|| !OpNum(C, TEXT("organisation"), 0, 1000, X.Organisation) || !OpNum(C, TEXT("satisfaction"), 0, 1000, X.Satisfaction)
					|| !OpNum(C, TEXT("radicalism"), 0, 1000, X.Radicalism) || !OpNum(C, TEXT("volatility"), 0, 1000, X.Volatility)
					|| !OpNum(C, TEXT("pressure"), 0, 1000, X.Pressure) || !OpNum(C, TEXT("target"), 0, 1000, X.Target)
					|| !C.TryGetBoolField(TEXT("strike"), X.bStrike) || !OpNum(C, TEXT("worst"), 0, 5, X.Worst) || !OpNum(C, TEXT("worst_view"), 0, 1000, X.WorstView)
					|| !OpInts(C, TEXT("opinion"), 6, 0, 1000, X.Opinion) || !OpInts(C, TEXT("weights"), 6, 0, 1000, X.Weights)
					|| !C.TryGetObjectField(TEXT("explain"), E))
				{
					return false;
				}
				const FJsonObject& Ex = **E;
				if (!OpNum(Ex, TEXT("year"), KodOpYearMin, KodOpYearMax, X.Explain.Year) || !OpNum(Ex, TEXT("before"), 0, 1000, X.Explain.Before)
					|| !OpNum(Ex, TEXT("target"), 0, 1000, X.Explain.Target) || !OpNum(Ex, TEXT("media"), -1000, 1000, X.Explain.Media)
					|| !OpNum(Ex, TEXT("swing"), -1000, 1000, X.Explain.Swing) || !OpNum(Ex, TEXT("after"), 0, 1000, X.Explain.After))
				{
					return false;
				}
				Out.Groups.Add(MoveTemp(X));
				return true;
			})
			&& OpObjects(R, TEXT("outlets"), [&Out](const FJsonObject& C)
			{
				FKodOpinionOutlet X;
				if (!OpNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !OpNum(C, TEXT("kind"), 0, 2, X.Kind)
					|| !OpNum(C, TEXT("reach"), 0, 1000, X.Reach) || !OpNum(C, TEXT("slant"), -1000, 1000, X.Slant)
					|| !OpNum(C, TEXT("effective"), -1000, 1000, X.Effective) || !C.TryGetBoolField(TEXT("state"), X.bState)
					|| !OpNum(C, TEXT("since"), KodOpYearMin, KodOpYearMax, X.Since))
				{
					return false;
				}
				Out.Outlets.Add(MoveTemp(X));
				return true;
			})
			&& OpObjects(R, TEXT("demands"), [&Out](const FJsonObject& C)
			{
				FKodOpinionDemand X;
				if (!OpNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !OpNum(C, TEXT("group"), 1, MAX_uint32, X.Group) || !OpNum(C, TEXT("issue"), 0, 5, X.Issue)
					|| !OpNum(C, TEXT("since"), KodOpYearMin, KodOpYearMax, X.Since) || !OpNum(C, TEXT("state"), 0, 2, X.State)
					|| !OpNum(C, TEXT("decided"), KodOpYearMin, KodOpYearMax, X.Decided))
				{
					return false;
				}
				Out.Demands.Add(X);
				return true;
			})
			&& OpObjects(R, TEXT("protests"), [&Out](const FJsonObject& C)
			{
				FKodOpinionProtest X;
				if (!OpNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !OpNum(C, TEXT("group"), 1, MAX_uint32, X.Group) || !OpNum(C, TEXT("region"), 1, MAX_uint32, X.Region)
					|| !OpNum(C, TEXT("kind"), 0, 1, X.Kind) || !OpNum(C, TEXT("issue"), 0, 5, X.Issue) || !OpNum(C, TEXT("level"), 0, 100, X.Level)
					|| !OpNum(C, TEXT("peak"), 0, 100, X.Peak) || !OpNum(C, TEXT("people"), 0, KodOpBig, X.People)
					|| !OpNum(C, TEXT("started"), KodOpYearMin, KodOpYearMax, X.Started) || !OpNum(C, TEXT("ended"), KodOpYearMin, KodOpYearMax, X.Ended)
					|| !OpNum(C, TEXT("cause_satisfaction"), 0, 1000, X.CauseSatisfaction) || !OpNum(C, TEXT("cause_pressure"), 0, 1000, X.CausePressure)
					|| !C.TryGetBoolField(TEXT("dialogue"), X.bDialogue) || !C.TryGetBoolField(TEXT("repressed"), X.bRepressed)
					|| !OpNum(C, TEXT("strike_days"), 0, KodOpBig, X.StrikeDays) || !C.TryGetBoolField(TEXT("manual"), X.bManual))
				{
					return false;
				}
				Out.Protests.Add(X);
				return true;
			})
			&& OpObjects(R, TEXT("history"), [&Out](const FJsonObject& C)
			{
				FKodOpinionRecord X;
				if (!OpNum(C, TEXT("year"), KodOpYearMin, KodOpYearMax, X.Year) || !OpNum(C, TEXT("satisfaction"), 0, 1000, X.Satisfaction)
					|| !OpNum(C, TEXT("legitimacy"), 0, 1000, X.Legitimacy) || !OpNum(C, TEXT("trust"), 0, 1000, X.Trust)
					|| !OpNum(C, TEXT("calm"), 0, 1000, X.Calm) || !OpNum(C, TEXT("protests"), 0, MAX_int32, X.Protests)
					|| !OpNum(C, TEXT("strike_days"), 0, KodOpBig, X.StrikeDays))
				{
					return false;
				}
				Out.History.Add(X);
				return true;
			})
			&& OpObjects(R, TEXT("notes"), [&Out](const FJsonObject& C)
			{
				FKodOpinionNote X;
				if (!OpNum(C, TEXT("year"), KodOpYearMin, KodOpYearMax, X.Year) || !OpNum(C, TEXT("kind"), 0, 16, X.Kind)
					|| !OpNum(C, TEXT("subject"), 0, MAX_uint32, X.Subject) || !OpNum(C, TEXT("group"), 0, MAX_uint32, X.Group)
					|| !OpNum(C, TEXT("issue"), 0, 255, X.Issue) || !OpNum(C, TEXT("delta"), -100000, 100000, X.Delta)
					|| !C.TryGetStringField(TEXT("reason"), X.Reason))
				{
					return false;
				}
				Out.Notes.Add(MoveTemp(X));
				return true;
			});
	}

	FText OpError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("only in sandbox"), LOCTEXT("ESandbox", "Nur im Sandbox-Modus möglich.")},
			{TEXT("not yet invented"), LOCTEXT("EEpoch", "Dieses Medium gibt es in dieser Epoche noch nicht.")},
			{TEXT("censorship"), LOCTEXT("ECensorship", "Unter Zensur dürfen nur staatliche Medien gegründet werden.")},
			{TEXT("press freedom already set"), LOCTEXT("EFreedom", "Diese Pressefreiheit gilt bereits.")},
			{TEXT("demand already decided"), LOCTEXT("EDecided", "Über die Forderung ist bereits entschieden.")},
			{TEXT("dialogue already open"), LOCTEXT("EDialogue", "Der Dialog ist in diesem Jahr bereits eröffnet.")},
			{TEXT("already repressed"), LOCTEXT("ERepressed", "Der Protest wurde in diesem Jahr bereits unterdrückt.")},
			{TEXT("protest has ended"), LOCTEXT("EEnded", "Der Protest ist bereits beendet.")},
			{TEXT("group already protests"), LOCTEXT("EBusy", "Die Gruppe protestiert bereits.")},
			{TEXT("cannot strike"), LOCTEXT("ENoStrike", "Diese Gruppe kann nicht streiken.")},
			{TEXT("groups exceed"), LOCTEXT("ESize", "Die Gruppen sind zusammen größer als die Bevölkerung.")},
			{TEXT("name taken"), LOCTEXT("ETaken", "Der Name ist schon vergeben.")},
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
		case 2: return LOCTEXT("EUnknown", "Gruppe, Forderung, Protest oder Medium ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Meinungsdaten konnten nicht aktualisiert werden.");
		}
	}

	uint64 OpSeed(int32 Year)
	{
		return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ 0x0F24ull;
	}

	const uint8* OpBytes(const FTCHARToUTF8& Utf8)
	{
		return reinterpret_cast<const uint8*>(Utf8.Get());
	}
}

FString FKodOpinionView::GroupName(uint32 Id) const
{
	const FKodOpinionGroup* G = FindGroup(Id);
	return G ? G->Name : FString(TEXT("–"));
}

FString FKodOpinionView::RegionName(uint32 Id) const
{
	const FKodOpinionRegion* R = Regions.FindByPredicate([Id](const FKodOpinionRegion& X) { return X.Id == Id; });
	return R ? R->Name : FString(TEXT("–"));
}

const FKodOpinionProtest* FKodOpinionView::ActiveProtestOf(uint32 Group) const
{
	return Protests.FindByPredicate([Group](const FKodOpinionProtest& P) { return P.Group == Group && P.IsActive(); });
}

const FKodOpinionProtest* FKodOpinionView::MostSevere() const
{
	const FKodOpinionProtest* Best = nullptr;
	for (const FKodOpinionProtest& P : Protests)
	{
		if (P.IsActive() && (!Best || P.Level > Best->Level || (P.Level == Best->Level && P.People > Best->People)))
		{
			Best = &P;
		}
	}
	return Best;
}

int32 FKodOpinionView::OpenDemands() const
{
	return Demands.FilterByPredicate([](const FKodOpinionDemand& D) { return D.State == 0; }).Num();
}

FKodOpinionRegistry::~FKodOpinionRegistry()
{
	if (Handle)
	{
		kod_opinion_destroy(Handle);
	}
}

bool FKodOpinionRegistry::Create(int32 Year)
{
	KodOpinion* Fresh = nullptr;
	if (kod_opinion_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = OpError(3);
		return false;
	}
	if (Handle)
	{
		kod_opinion_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodOpinionRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = OpError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodOpinionView FKodOpinionRegistry::View() const
{
	FKodOpinionView V;
	KodOpinion* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !OpReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_opinion_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Öffentliche Meinung und Unruhen sind nicht verfügbar.");
		return V;
	}
	if (!OpParse(OpUtf8(Bytes), V))
	{
		FKodOpinionView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Meinungsdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

uint32 FKodOpinionRegistry::FoundOutlet(const FString& Name, uint8 Kind, int32 Reach, int32 Slant, bool bState)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_opinion_found_outlet(Handle, OpBytes(Utf8), static_cast<size_t>(Utf8.Length()), Kind,
		static_cast<uint16>(FMath::Clamp(Reach, 0, 65535)), static_cast<int16>(FMath::Clamp(Slant, -32768, 32767)), bState ? 1 : 0, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodOpinionRegistry::CloseOutlet(uint32 Outlet)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_close_outlet(Handle, Outlet, &Code), Code);
}

bool FKodOpinionRegistry::SetPressFreedom(uint8 Freedom)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_set_press_freedom(Handle, Freedom, &Code), Code);
}

bool FKodOpinionRegistry::GrantDemand(uint32 Demand)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_grant_demand(Handle, Demand, &Code), Code);
}

bool FKodOpinionRegistry::RejectDemand(uint32 Demand)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_reject_demand(Handle, Demand, &Code), Code);
}

bool FKodOpinionRegistry::OpenDialogue(uint32 Protest)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_open_dialogue(Handle, Protest, &Code), Code);
}

bool FKodOpinionRegistry::Repress(uint32 Protest)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_repress(Handle, Protest, &Code), Code);
}

bool FKodOpinionRegistry::TriggerEvent(uint8 Kind)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_trigger_event(Handle, Kind, &Code), Code);
}

bool FKodOpinionRegistry::SetCondition(uint8 Issue, int32 Value, const FString& Reason)
{
	if (!Handle)
	{
		return false;
	}
	const FTCHARToUTF8 Utf8(*Reason);
	uint32 Code = 0;
	return Finish(kod_opinion_set_condition(Handle, Issue, static_cast<uint16>(FMath::Clamp(Value, 0, 65535)), OpBytes(Utf8), static_cast<size_t>(Utf8.Length()), &Code), Code);
}

uint32 FKodOpinionRegistry::StartProtest(uint32 Group, uint32 Region, uint8 Kind)
{
	if (!Handle)
	{
		return 0;
	}
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_opinion_start_protest(Handle, Group, Region, Kind, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodOpinionRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_opinion_set_mode(Handle, Mode, &Code), Code);
}

bool FKodOpinionRegistry::SyncToYear(int32 Year)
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
	if (Year - Current > KodOpMaxSteps)
	{
		Status = kod_opinion_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always gives the same aggregates.
			Status = kod_opinion_advance_year(Handle, OpSeed(Y), &Code);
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

bool FKodOpinionRegistry::SaveState(TArray<uint8>& Out) const
{
	KodOpinion* H = Handle;
	return H && OpReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_opinion_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodOpinionRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-24 carry no opinion state: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodOpinion* Loaded = nullptr;
	if (kod_opinion_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: opinion rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodOpinion*> Hold = MakeShareable(new KodOpinion*(Loaded), [](KodOpinion** P) { if (*P) { kod_opinion_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_opinion_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodOpinionRegistry::IssueName(uint8 Issue)
{
	switch (Issue)
	{
	case Wages: return LOCTEXT("IWages", "Löhne");
	case Prices: return LOCTEXT("IPrices", "Preise");
	case Work: return LOCTEXT("IWork", "Arbeit");
	case Welfare: return LOCTEXT("IWelfare", "Sozialstaat");
	case Rights: return LOCTEXT("IRights", "Bürgerrechte");
	case Order: return LOCTEXT("IOrder", "Ordnung");
	default: return LOCTEXT("IUnknown", "Thema");
	}
}

FText FKodOpinionRegistry::GroupKindName(uint8 Kind)
{
	switch (Kind)
	{
	case Workers: return LOCTEXT("GWorkers", "Arbeiter");
	case Farmers: return LOCTEXT("GFarmers", "Bauern");
	case Entrepreneurs: return LOCTEXT("GEntrepreneurs", "Unternehmer");
	case MiddleClass: return LOCTEXT("GMiddle", "Bürgertum");
	case Clergy: return LOCTEXT("GClergy", "Klerus");
	case Military: return LOCTEXT("GMilitary", "Militär");
	case Intellectuals: return LOCTEXT("GIntellectuals", "Intellektuelle");
	default: return LOCTEXT("GUnknown", "Gruppe");
	}
}

FText FKodOpinionRegistry::MediaName(uint8 Kind)
{
	switch (Kind)
	{
	case Newspaper: return LOCTEXT("MNewspaper", "Zeitung");
	case Radio: return LOCTEXT("MRadio", "Rundfunk");
	case Television: return LOCTEXT("MTelevision", "Fernsehen");
	default: return LOCTEXT("MUnknown", "Medium");
	}
}

FText FKodOpinionRegistry::FreedomName(uint8 Freedom)
{
	switch (Freedom)
	{
	case Free: return LOCTEXT("FFree", "Frei");
	case Restricted: return LOCTEXT("FRestricted", "Eingeschränkt");
	case Censored: return LOCTEXT("FCensored", "Zensiert");
	default: return LOCTEXT("FUnknown", "Unbekannt");
	}
}

FText FKodOpinionRegistry::EventName(uint8 Kind)
{
	switch (Kind)
	{
	case PriceRise: return LOCTEXT("EvPrice", "Teuerung");
	case Recession: return LOCTEXT("EvRecession", "Wirtschaftskrise");
	case WageRise: return LOCTEXT("EvWage", "Lohnerhöhung");
	case Reform: return LOCTEXT("EvReform", "Sozialreform");
	case Scandal: return LOCTEXT("EvScandal", "Skandal");
	case PoliceViolence: return LOCTEXT("EvPolice", "Polizeigewalt");
	default: return LOCTEXT("EvUnknown", "Ereignis");
	}
}

FText FKodOpinionRegistry::LevelName(uint8 Kind, int32 Level)
{
	if (Kind == Strike)
	{
		switch (Level)
		{
		case 1: return LOCTEXT("LS1", "Warnstreik");
		case 2: return LOCTEXT("LS2", "Streik");
		case 3: return LOCTEXT("LS3", "Generalstreik");
		case 4: return LOCTEXT("LS4", "Revolution");
		default: return LOCTEXT("LS0", "beendet");
		}
	}
	switch (Level)
	{
	case 1: return LOCTEXT("LD1", "Kundgebung");
	case 2: return LOCTEXT("LD2", "Massenprotest");
	case 3: return LOCTEXT("LD3", "Aufstand");
	case 4: return LOCTEXT("LD4", "Revolution");
	default: return LOCTEXT("LD0", "beendet");
	}
}

FText FKodOpinionRegistry::DemandStateName(uint8 State)
{
	switch (State)
	{
	case Open: return LOCTEXT("DOpen", "offen");
	case Granted: return LOCTEXT("DGranted", "gewährt");
	case Rejected: return LOCTEXT("DRejected", "abgelehnt");
	default: return LOCTEXT("DUnknown", "–");
	}
}

FText FKodOpinionRegistry::RiskName(int32 Pressure)
{
	if (Pressure < 60)
	{
		return LOCTEXT("RLow", "Niedrig");
	}
	if (Pressure < 100)
	{
		return LOCTEXT("RMid", "Mittel");
	}
	if (Pressure < 200)
	{
		return LOCTEXT("RRaised", "Erhöht");
	}
	return LOCTEXT("RHigh", "Hoch");
}

FText FKodOpinionRegistry::NoteText(const FKodOpinionView& V, const FKodOpinionNote& N)
{
	const FText Group = FText::FromString(V.GroupName(N.Group));
	const FText Issue = N.Issue <= Order ? IssueName(static_cast<uint8>(N.Issue)) : FText::GetEmpty();
	const FKodOpinionProtest* P = V.FindProtest(N.Subject);
	FNumberFormattingOptions Signed;
	Signed.AlwaysSign = true;
	const FText Delta = FText::AsNumber(N.Delta / 10.0, &Signed);
	switch (N.Kind)
	{
	case NMode: return N.Subject == 1 ? LOCTEXT("NSandbox", "Sandbox-Modus eingeschaltet.") : LOCTEXT("NRealism", "Realismus eingeschaltet.");
	case NEvent: return FText::Format(LOCTEXT("NEvent", "Ereignis: {0}."), EventName(static_cast<uint8>(N.Subject)));
	case NCondition: return FText::Format(LOCTEXT("NCondition", "{0} von Hand gesetzt ({1} Punkte): {2}"), Issue, Delta, FText::FromString(N.Reason));
	case NProtestStarted: return FText::Format(LOCTEXT("NStarted", "{0}: {1} wegen {2} (Zufriedenheit {3} %, Druck {4} %)."), Group,
		P ? LevelName(P->Kind, 1) : LevelName(static_cast<uint8>(N.Delta), 1), Issue,
		FText::AsNumber(P ? P->CauseSatisfaction / 10 : 0), FText::AsNumber(P ? P->CausePressure / 10 : 0));
	case NEscalated: return FText::Format(LOCTEXT("NEscalated", "{0}: eskaliert zu {1}."), Group, LevelName(P ? P->Kind : 0, N.Delta));
	case NCalmed: return FText::Format(LOCTEXT("NCalmed", "{0}: beruhigt zu {1}."), Group, LevelName(P ? P->Kind : 0, N.Delta));
	case NProtestEnded: return FText::Format(LOCTEXT("NEnded", "{0}: Protest beendet."), Group);
	case NDemandRaised: return FText::Format(LOCTEXT("NRaised", "{0} fordert Besserung bei {1} (Sicht {2} %)."), Group, Issue, FText::AsNumber(N.Delta / 10));
	case NGranted: return FText::Format(LOCTEXT("NGranted", "Forderung von {0} gewährt: {1} {2} Punkte."), Group, Issue, Delta);
	case NRejected: return FText::Format(LOCTEXT("NRejected", "Forderung von {0} abgelehnt: Radikalität +10 Punkte."), Group);
	case NDialogue: return FText::Format(LOCTEXT("NDialogue", "Dialog mit {0}: Radikalität −8 Punkte."), Group);
	case NRepression: return FText::Format(LOCTEXT("NRepression", "{0} unterdrückt: Radikalität +15 Punkte, Bürgerrechte −5 Punkte."), Group);
	case NFreedom: return FText::Format(LOCTEXT("NFreedom", "Pressefreiheit: {0} (Bürgerrechte {1} Punkte)."), FreedomName(static_cast<uint8>(N.Subject)), Delta);
	case NOutletFounded: return LOCTEXT("NFounded", "Ein Medium wurde gegründet.");
	case NOutletClosed: return FText::Format(LOCTEXT("NClosed", "Ein Medium wurde geschlossen (Bürgerrechte {0} Punkte)."), Delta);
	case NCrisisStarted: return FText::Format(LOCTEXT("NCrisis", "Politische Krise (Legitimität {0} %)."), FText::AsNumber(N.Delta / 10));
	case NCrisisEnded: return FText::Format(LOCTEXT("NCrisisEnd", "Die politische Krise ist beendet (Legitimität {0} %)."), FText::AsNumber(N.Delta / 10));
	default: return LOCTEXT("NUnknown", "Änderung.");
	}
}

#undef LOCTEXT_NAMESPACE
