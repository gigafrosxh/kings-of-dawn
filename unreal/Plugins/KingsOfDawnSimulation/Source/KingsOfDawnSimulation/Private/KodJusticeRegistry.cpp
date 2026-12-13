#include "KodJusticeRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodJustice"

namespace
{
	constexpr int32 KodJuMaxSteps = 200;
	constexpr double KodJuYearMin = -100000.0;
	constexpr double KodJuYearMax = 100000.0;
	constexpr double KodJuBig = 9.0e15;

	bool JuReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString JuUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool JuInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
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
	bool JuNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!JuInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	/** Year that may be null. */
	bool JuOptYear(const FJsonObject& O, const TCHAR* Key, bool& bSet, int32& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		bSet = !V->IsNull();
		return !bSet || JuNum(O, Key, KodJuYearMin, KodJuYearMax, Out);
	}

	bool JuTags(const FJsonObject& O, const TCHAR* Key, TArray<uint8>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 Tag = 0;
			if (!JuInt(V, 0, FKodJusticeRegistry::RightCount - 1, Tag))
			{
				return false;
			}
			Out.Add(static_cast<uint8>(Tag));
		}
		return true;
	}

	bool JuObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	bool JuLoad(const FJsonObject& O, const TCHAR* Prefix, int64& Criminal, int64& Civil)
	{
		return JuNum(O, *FString::Printf(TEXT("%s_criminal"), Prefix), 0, KodJuBig, Criminal)
			&& JuNum(O, *FString::Printf(TEXT("%s_civil"), Prefix), 0, KodJuBig, Civil);
	}

	bool JuParse(const FString& Json, FKodJusticeView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		if (!JuNum(R, TEXT("year"), KodJuYearMin, KodJuYearMax, Out.Year) || !JuNum(R, TEXT("mode"), 0, 1, Out.Mode)
			|| !JuNum(R, TEXT("appeal_rate"), 0, 1000, Out.AppealRate) || !JuNum(R, TEXT("unheard"), 0, KodJuBig, Out.Unheard)
			|| !JuNum(R, TEXT("people"), 0, KodJuBig, Out.People) || !JuNum(R, TEXT("officers"), 0, KodJuBig, Out.Officers)
			|| !JuNum(R, TEXT("clearance"), 0, 1000, Out.Clearance) || !JuNum(R, TEXT("pending"), 0, KodJuBig, Out.Pending)
			|| !JuNum(R, TEXT("pending_cases"), 0, MAX_int32, Out.PendingCases)
			|| !JuNum(R, TEXT("constitutional_court"), 0, MAX_uint32, Out.ConstitutionalCourt)
			|| !R.TryGetObjectField(TEXT("indicators"), Ind) || !JuNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& I = **Ind;
		if (!JuNum(I, TEXT("rights"), 0, 1000, Out.RightsScore) || !JuNum(I, TEXT("norms"), 0, 1000, Out.NormsScore)
			|| !JuNum(I, TEXT("speed"), 0, 1000, Out.SpeedScore) || !JuNum(I, TEXT("clearance"), 0, 1000, Out.ClearanceScore)
			|| !JuNum(I, TEXT("rule_of_law"), 0, 1000, Out.RuleOfLaw))
		{
			return false;
		}
		const TSharedPtr<FJsonValue> Days = I.TryGetField(TEXT("days"));
		if (!Days.IsValid())
		{
			return false;
		}
		Out.bHasDays = !Days->IsNull();
		if (Out.bHasDays && !JuNum(I, TEXT("days"), 0, MAX_int32, Out.Days))
		{
			return false;
		}
		const bool bLists = JuObjects(R, TEXT("courts"), [&Out](const FJsonObject& C)
			{
				FKodCourt X;
				if (!JuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !JuNum(C, TEXT("level"), 0, 2, X.Level)
					|| !JuNum(C, TEXT("houses"), 1, MAX_int32, X.Houses) || !JuNum(C, TEXT("judges"), 0, MAX_int32, X.Judges)
					|| !JuNum(C, TEXT("capacity"), 0, KodJuBig, X.Capacity) || !JuNum(C, TEXT("used"), 0, KodJuBig, X.Used)
					|| !JuLoad(C, TEXT("pending"), X.PendingCriminal, X.PendingCivil) || !JuLoad(C, TEXT("filed"), X.FiledCriminal, X.FiledCivil)
					|| !JuLoad(C, TEXT("decided"), X.DecidedCriminal, X.DecidedCivil))
				{
					return false;
				}
				Out.Courts.Add(MoveTemp(X));
				return true;
			})
			&& JuObjects(R, TEXT("rights"), [&Out](const FJsonObject& C)
			{
				FKodRight X;
				if (!JuNum(C, TEXT("kind"), 0, FKodJusticeRegistry::RightCount - 1, X.Kind) || !JuNum(C, TEXT("status"), 0, 2, X.Status)
					|| !JuNum(C, TEXT("since"), KodJuYearMin, KodJuYearMax, X.Since))
				{
					return false;
				}
				Out.Rights.Add(X);
				return true;
			})
			&& JuObjects(R, TEXT("rules"), [&Out](const FJsonObject& C)
			{
				FKodJusticeRule X;
				if (!JuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !JuTags(C, TEXT("restricts"), X.Restricts)
					|| !JuNum(C, TEXT("enacted"), KodJuYearMin, KodJuYearMax, X.Enacted) || !JuNum(C, TEXT("status"), 0, 2, X.Status)
					|| !JuTags(C, TEXT("violations"), X.Violations) || !JuOptYear(C, TEXT("ended"), X.bEnded, X.Ended))
				{
					return false;
				}
				Out.Rules.Add(MoveTemp(X));
				return true;
			})
			&& JuObjects(R, TEXT("cases"), [&Out](const FJsonObject& C)
			{
				FKodJusticeCase X;
				if (!JuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !JuNum(C, TEXT("rule"), 1, MAX_uint32, X.Rule) || !JuNum(C, TEXT("court"), 1, MAX_uint32, X.Court)
					|| !JuNum(C, TEXT("filed"), KodJuYearMin, KodJuYearMax, X.Filed) || !JuNum(C, TEXT("verdict"), 0, 2, X.Verdict)
					|| !JuOptYear(C, TEXT("decided"), X.bDecided, X.Decided))
				{
					return false;
				}
				Out.Cases.Add(X);
				return true;
			})
			&& JuObjects(R, TEXT("decisions"), [&Out](const FJsonObject& C)
			{
				FKodLegalDecision X;
				if (!JuNum(C, TEXT("case"), 1, MAX_uint32, X.Case) || !JuNum(C, TEXT("rule"), 1, MAX_uint32, X.Rule) || !JuNum(C, TEXT("court"), 1, MAX_uint32, X.Court)
					|| !JuNum(C, TEXT("year"), KodJuYearMin, KodJuYearMax, X.Year) || !JuNum(C, TEXT("verdict"), 0, 2, X.Verdict)
					|| !JuTags(C, TEXT("violated"), X.Violated))
				{
					return false;
				}
				Out.Decisions.Add(MoveTemp(X));
				return true;
			})
			&& JuObjects(R, TEXT("agencies"), [&Out](const FJsonObject& C)
			{
				FKodPoliceAgency X;
				if (!JuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !JuNum(C, TEXT("officers"), 0, KodJuBig, X.Officers))
				{
					return false;
				}
				Out.Agencies.Add(MoveTemp(X));
				return true;
			})
			&& JuObjects(R, TEXT("groups"), [&Out](const FJsonObject& C)
			{
				FKodJusticeGroup X;
				if (!JuNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !C.TryGetStringField(TEXT("culture"), X.Culture)
					|| !C.TryGetStringField(TEXT("religion"), X.Religion) || !JuNum(C, TEXT("people"), 0, KodJuBig, X.People)
					|| !JuNum(C, TEXT("unemployment"), 0, 1000, X.Unemployment) || !JuNum(C, TEXT("poverty"), 0, 1000, X.Poverty)
					|| !JuNum(C, TEXT("youth"), 0, 1000, X.Youth) || !JuNum(C, TEXT("urban"), 0, 1000, X.Urban) || !JuNum(C, TEXT("offences"), 0, KodJuBig, X.Offences))
				{
					return false;
				}
				Out.Groups.Add(MoveTemp(X));
				return true;
			});
		if (!bLists)
		{
			return false;
		}
		const TSharedPtr<FJsonValue> Last = R.TryGetField(TEXT("last"));
		if (!Last.IsValid())
		{
			return false;
		}
		if (Last->IsNull())
		{
			return true;
		}
		const TSharedPtr<FJsonObject>* L = nullptr;
		if (!Last->TryGetObject(L))
		{
			return false;
		}
		const FJsonObject& Y = **L;
		FKodJusticeReport& Rep = Out.Last;
		Out.bHasLast = JuNum(Y, TEXT("year"), KodJuYearMin, KodJuYearMax, Rep.Year) && JuNum(Y, TEXT("offences"), 0, KodJuBig, Rep.Offences)
			&& JuNum(Y, TEXT("solved"), 0, KodJuBig, Rep.Solved) && JuLoad(Y, TEXT("filed"), Rep.FiledCriminal, Rep.FiledCivil)
			&& JuLoad(Y, TEXT("decided"), Rep.DecidedCriminal, Rep.DecidedCivil) && JuNum(Y, TEXT("appealed"), 0, KodJuBig, Rep.Appealed)
			&& JuNum(Y, TEXT("unheard"), 0, KodJuBig, Rep.Unheard) && JuNum(Y, TEXT("clearance"), 0, 1000, Rep.Clearance);
		return Out.bHasLast;
	}

	FText JuError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("constitutional courts exist from 1920"), LOCTEXT("ECourt1920", "Verfassungsgerichte gibt es erst ab 1920 (Realismus).")},
			{TEXT("no constitutional court"), LOCTEXT("ENoCourt", "Es gibt kein Verfassungsgericht, das die Norm prüfen könnte.")},
			{TEXT("already challenged"), LOCTEXT("EChallenged", "Gegen diese Norm läuft bereits ein Verfahren.")},
			{TEXT("not in force"), LOCTEXT("ENotInForce", "Die Norm ist nicht mehr in Kraft.")},
			{TEXT("appeal rate"), LOCTEXT("EAppeal", "Die Berufungsquote darf höchstens 50 % betragen.")},
			{TEXT("judges must"), LOCTEXT("EJudges", "Ein Gericht hat höchstens 1.000.000 Richter.")},
			{TEXT("officers must"), LOCTEXT("EOfficers", "Eine Behörde hat höchstens 100.000.000 Beamte.")},
			{TEXT("at least one right"), LOCTEXT("ENoRight", "Eine Norm schränkt mindestens ein Recht ein.")},
			{TEXT("listed twice"), LOCTEXT("ETwice", "Ein Recht ist doppelt genannt.")},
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
		case 2: return LOCTEXT("EUnknown", "Gericht, Norm, Behörde oder Gruppe ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Justizdaten konnten nicht aktualisiert werden.");
		}
	}

	uint64 JuSeed(int32 Year)
	{
		return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ 0x7057ull;
	}
}

int32 FKodJusticeView::Houses() const
{
	int32 Sum = 0;
	for (const FKodCourt& C : Courts)
	{
		Sum += C.Houses;
	}
	return Sum;
}

uint8 FKodJusticeView::RightStatus(uint8 Kind) const
{
	const FKodRight* R = Rights.FindByPredicate([Kind](const FKodRight& X) { return X.Kind == Kind; });
	return R ? R->Status : FKodJusticeRegistry::Guaranteed;
}

int32 FKodJusticeView::Conflicts() const
{
	int32 N = 0;
	for (const FKodJusticeRule& R : Rules)
	{
		N += R.Violations.Num() > 0 ? 1 : 0;
	}
	return N;
}

const FKodJusticeCase* FKodJusticeView::CaseOf(uint32 Rule) const
{
	const FKodJusticeCase* Found = nullptr;
	for (const FKodJusticeCase& C : Cases)
	{
		if (C.Rule == Rule)
		{
			Found = &C;
		}
	}
	return Found;
}

FKodJusticeRegistry::~FKodJusticeRegistry()
{
	if (Handle)
	{
		kod_justice_destroy(Handle);
	}
}

bool FKodJusticeRegistry::Create(int32 Year)
{
	KodJustice* Fresh = nullptr;
	if (kod_justice_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = JuError(3);
		return false;
	}
	if (Handle)
	{
		kod_justice_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodJusticeRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = JuError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodJusticeView FKodJusticeRegistry::View() const
{
	FKodJusticeView V;
	KodJustice* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !JuReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_justice_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Justiz und Sicherheit sind nicht verfügbar.");
		return V;
	}
	if (!JuParse(JuUtf8(Bytes), V))
	{
		FKodJusticeView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Justizdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

bool FKodJusticeRegistry::SetJudges(uint32 Court, int32 Judges)
{
	uint32 Code = 0;
	return Handle && Finish(kod_justice_set_judges(Handle, Court, static_cast<uint32>(FMath::Max(0, Judges)), &Code), Code);
}

bool FKodJusticeRegistry::SetRight(uint8 Right, uint8 Status)
{
	uint32 Code = 0;
	return Handle && Finish(kod_justice_set_right(Handle, Right, Status, &Code), Code);
}

uint32 FKodJusticeRegistry::EnactRule(const FString& Name, const TArray<uint8>& Restricts)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_justice_enact_rule(Handle, reinterpret_cast<const uint8*>(Utf8.Get()), static_cast<size_t>(Utf8.Length()),
		Restricts.GetData(), static_cast<size_t>(Restricts.Num()), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodJusticeRegistry::RepealRule(uint32 Rule)
{
	uint32 Code = 0;
	return Handle && Finish(kod_justice_repeal_rule(Handle, Rule, &Code), Code);
}

uint32 FKodJusticeRegistry::Challenge(uint32 Rule)
{
	if (!Handle)
	{
		return 0;
	}
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_justice_challenge(Handle, Rule, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodJusticeRegistry::SetOfficers(uint32 Agency, int64 Officers)
{
	uint32 Code = 0;
	return Handle && Finish(kod_justice_set_officers(Handle, Agency, static_cast<uint64>(FMath::Max<int64>(0, Officers)), &Code), Code);
}

bool FKodJusticeRegistry::SetAppealRate(int32 Permille)
{
	uint32 Code = 0;
	return Handle && Finish(kod_justice_set_appeal_rate(Handle, static_cast<uint16>(FMath::Clamp(Permille, 0, 65535)), &Code), Code);
}

bool FKodJusticeRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_justice_set_mode(Handle, Mode, &Code), Code);
}

bool FKodJusticeRegistry::SyncToYear(int32 Year)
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
		// An earlier year belongs to another game: start the example judiciary again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodJuMaxSteps)
	{
		Status = kod_justice_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always gives the same crime figures.
			Status = kod_justice_advance_year(Handle, JuSeed(Y), &Code);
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

bool FKodJusticeRegistry::SaveState(TArray<uint8>& Out) const
{
	KodJustice* H = Handle;
	return H && JuReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_justice_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodJusticeRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-13 carry no judiciary: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodJustice* Loaded = nullptr;
	if (kod_justice_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: justice rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodJustice*> Hold = MakeShareable(new KodJustice*(Loaded), [](KodJustice** P) { if (*P) { kod_justice_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_justice_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodJusticeRegistry::LevelName(uint8 Level)
{
	switch (Level)
	{
	case Local: return LOCTEXT("LLocal", "Erste Instanz");
	case Appeal: return LOCTEXT("LAppeal", "Berufungsinstanz");
	case Constitutional: return LOCTEXT("LConstitutional", "Verfassungsgericht");
	default: return LOCTEXT("LUnknown", "unbekannt");
	}
}

FText FKodJusticeRegistry::RightName(uint8 Right)
{
	switch (Right)
	{
	case 0: return LOCTEXT("RSpeech", "Meinungs- und Pressefreiheit");
	case 1: return LOCTEXT("RAssembly", "Versammlungsfreiheit");
	case 2: return LOCTEXT("RReligion", "Religionsfreiheit");
	case 3: return LOCTEXT("RFairTrial", "Faires Verfahren");
	case 4: return LOCTEXT("RPrivacy", "Privatsphäre");
	case 5: return LOCTEXT("REquality", "Gleichheit vor dem Gesetz");
	case 6: return LOCTEXT("RProperty", "Eigentum");
	default: return LOCTEXT("RUnknown", "unbekanntes Recht");
	}
}

FText FKodJusticeRegistry::StatusName(uint8 Status)
{
	switch (Status)
	{
	case Guaranteed: return LOCTEXT("SGuaranteed", "garantiert");
	case Restricted: return LOCTEXT("SRestricted", "einschränkbar");
	case Suspended: return LOCTEXT("SSuspended", "ausgesetzt");
	default: return LOCTEXT("SUnknown", "unbekannt");
	}
}

FText FKodJusticeRegistry::RuleStatusName(uint8 Status)
{
	switch (Status)
	{
	case InForce: return LOCTEXT("NInForce", "in Kraft");
	case Annulled: return LOCTEXT("NAnnulled", "für nichtig erklärt");
	case Repealed: return LOCTEXT("NRepealed", "aufgehoben");
	default: return LOCTEXT("NUnknown", "unbekannt");
	}
}

FText FKodJusticeRegistry::VerdictName(uint8 Verdict)
{
	switch (Verdict)
	{
	case Pending: return LOCTEXT("VPending", "anhängig");
	case VerdictAnnulled: return LOCTEXT("VAnnulled", "verfassungswidrig, nichtig");
	case Upheld: return LOCTEXT("VUpheld", "verfassungsgemäß");
	default: return LOCTEXT("VUnknown", "unbekannt");
	}
}

FText FKodJusticeRegistry::RightList(const TArray<uint8>& Rights)
{
	TArray<FText> Names;
	for (uint8 R : Rights)
	{
		Names.Add(RightName(R));
	}
	return Names.Num() > 0 ? FText::Join(FText::FromString(TEXT(", ")), Names) : LOCTEXT("RNone", "–");
}

#undef LOCTEXT_NAMESPACE
