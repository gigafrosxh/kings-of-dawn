#include "KodDynastyRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodDynasty"

namespace
{
	/** Largest number of seeded mortality steps per sync; larger jumps only move the year. */
	constexpr int32 KodDynastyMaxSteps = 200;

	bool DynReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString DynUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool DynInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
	{
		double D = 0;
		if (!V.IsValid() || !V->TryGetNumber(D) || !FMath::IsFinite(D) || D < Min || D > Max || D != FMath::FloorToDouble(D))
		{
			return false;
		}
		Out = static_cast<int64>(D);
		return true;
	}

	bool DynField(const FJsonObject& O, const TCHAR* Key, double Min, double Max, int64& Out)
	{
		return DynInt(O.TryGetField(Key), Min, Max, Out);
	}

	/** Optional number: JSON null leaves `Out` unset. */
	bool DynOpt(const FJsonObject& O, const TCHAR* Key, double Min, double Max, TOptional<int64>& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		if (V->IsNull())
		{
			Out.Reset();
			return true;
		}
		int64 X = 0;
		if (!DynInt(V, Min, Max, X))
		{
			return false;
		}
		Out = X;
		return true;
	}

	/** Optional id: null becomes 0. */
	bool DynId(const FJsonObject& O, const TCHAR* Key, uint32& Out)
	{
		TOptional<int64> X;
		if (!DynOpt(O, Key, 1, MAX_uint32, X))
		{
			return false;
		}
		Out = X.IsSet() ? static_cast<uint32>(X.GetValue()) : 0;
		return true;
	}

	bool DynIds(const FJsonObject& O, const TCHAR* Key, TArray<uint32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 Id = 0;
			if (!DynInt(V, 1, MAX_uint32, Id))
			{
				return false;
			}
			Out.Add(static_cast<uint32>(Id));
		}
		return true;
	}

	bool DynObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	constexpr double KodYearMin = -100000.0;
	constexpr double KodYearMax = 100000.0;

	bool DynParse(const FString& Json, FKodDynastyView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root)
		{
			return false;
		}
		int64 Year = 0, Errors = 0;
		if (!DynField(*Root, TEXT("year"), KodYearMin, KodYearMax, Year) || !DynField(*Root, TEXT("errors"), 0, MAX_int32, Errors))
		{
			return false;
		}
		Out.Year = static_cast<int32>(Year);
		Out.Errors = static_cast<int32>(Errors);
		const bool bHouses = DynObjects(*Root, TEXT("dynasties"), [&Out](const FJsonObject& O)
		{
			FKodDynastyHouse H;
			int64 Id = 0, Founded = 0;
			if (!DynField(O, TEXT("id"), 1, MAX_uint32, Id) || !O.TryGetStringField(TEXT("name"), H.Name)
				|| !DynField(O, TEXT("founded"), KodYearMin, KodYearMax, Founded) || !DynIds(O, TEXT("members"), H.Members))
			{
				return false;
			}
			H.Id = static_cast<uint32>(Id);
			H.Founded = static_cast<int32>(Founded);
			Out.Houses.Add(MoveTemp(H));
			return true;
		});
		const bool bMembers = bHouses && DynObjects(*Root, TEXT("members"), [&Out](const FJsonObject& O)
		{
			FKodDynastyMember M;
			int64 Id = 0, Sex = 0, Birth = 0, Age = 0;
			TOptional<int64> Death, Cause;
			if (!DynField(O, TEXT("id"), 1, MAX_uint32, Id) || !O.TryGetStringField(TEXT("name"), M.Name)
				|| !DynField(O, TEXT("sex"), 0, 1, Sex) || !DynField(O, TEXT("birth"), KodYearMin, KodYearMax, Birth)
				|| !DynOpt(O, TEXT("death"), KodYearMin, KodYearMax, Death) || !DynField(O, TEXT("age"), -100000, 100000, Age)
				|| !O.TryGetBoolField(TEXT("alive"), M.bAlive) || !DynOpt(O, TEXT("cause"), 0, 5, Cause)
				|| !DynId(O, TEXT("dynasty"), M.Dynasty) || !DynId(O, TEXT("father"), M.Father) || !DynId(O, TEXT("mother"), M.Mother)
				|| !O.TryGetBoolField(TEXT("legitimate"), M.bLegitimate) || !DynIds(O, TEXT("spouses"), M.Spouses)
				|| !DynIds(O, TEXT("children"), M.Children) || !DynIds(O, TEXT("titles"), M.Titles))
			{
				return false;
			}
			M.Id = static_cast<uint32>(Id);
			M.Sex = static_cast<uint8>(Sex);
			M.Birth = static_cast<int32>(Birth);
			M.Age = static_cast<int32>(Age);
			if (Death.IsSet())
			{
				M.Death = static_cast<int32>(Death.GetValue());
			}
			if (Cause.IsSet())
			{
				M.Cause = static_cast<uint8>(Cause.GetValue());
			}
			Out.Members.Add(MoveTemp(M));
			return true;
		});
		return bMembers && DynObjects(*Root, TEXT("titles"), [&Out](const FJsonObject& O)
		{
			FKodDynastyTitle T;
			int64 Id = 0, Rank = 0, Rule = 0;
			if (!DynField(O, TEXT("id"), 1, MAX_uint32, Id) || !O.TryGetStringField(TEXT("name"), T.Name)
				|| !DynField(O, TEXT("rank"), 0, 4, Rank) || !DynId(O, TEXT("polity"), T.Polity) || !DynField(O, TEXT("rule"), 0, 4, Rule)
				|| !DynId(O, TEXT("holder"), T.Holder) || !DynId(O, TEXT("regent"), T.Regent) || !O.TryGetBoolField(TEXT("crisis"), T.bCrisis)
				|| !DynIds(O, TEXT("heirs"), T.Heirs))
			{
				return false;
			}
			T.Id = static_cast<uint32>(Id);
			T.Rank = static_cast<uint8>(Rank);
			T.Rule = static_cast<uint8>(Rule);
			const bool bHistory = DynObjects(O, TEXT("history"), [&T](const FJsonObject& X)
			{
				FKodDynastyTenure Ten;
				int64 Member = 0, From = 0, Start = 0;
				TOptional<int64> To, End;
				if (!DynField(X, TEXT("member"), 1, MAX_uint32, Member) || !DynField(X, TEXT("from"), KodYearMin, KodYearMax, From)
					|| !DynOpt(X, TEXT("to"), KodYearMin, KodYearMax, To) || !DynField(X, TEXT("start"), 0, 1, Start)
					|| !DynOpt(X, TEXT("end"), 0, 1, End))
				{
					return false;
				}
				Ten.Member = static_cast<uint32>(Member);
				Ten.From = static_cast<int32>(From);
				Ten.Start = static_cast<uint8>(Start);
				if (To.IsSet())
				{
					Ten.To = static_cast<int32>(To.GetValue());
				}
				if (End.IsSet())
				{
					Ten.End = static_cast<uint8>(End.GetValue());
				}
				T.History.Add(Ten);
				return true;
			});
			if (!bHistory)
			{
				return false;
			}
			const TSharedPtr<FJsonValue> Preview = O.TryGetField(TEXT("preview"));
			if (!Preview.IsValid())
			{
				return false;
			}
			if (!Preview->IsNull())
			{
				const TSharedPtr<FJsonObject>* P = nullptr;
				if (!Preview->TryGetObject(P) || !DynId(**P, TEXT("heir"), T.PreviewHeir) || !DynId(**P, TEXT("regent"), T.PreviewRegent)
					|| !(*P)->TryGetBoolField(TEXT("crisis"), T.bPreviewCrisis))
				{
					return false;
				}
				T.bHasPreview = true;
			}
			Out.Titles.Add(MoveTemp(T));
			return true;
		});
	}

	FText DynError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("cycle"), LOCTEXT("ECycle", "Diese Abstammung ergäbe einen Kreis im Stammbaum.")},
			{TEXT("close relatives"), LOCTEXT("EKin", "Nahe Verwandte können nicht heiraten.")},
			{TEXT("already married"), LOCTEXT("EMarried", "Eine der Personen ist bereits verheiratet.")},
			{TEXT("living adults"), LOCTEXT("EAdults", "Beide müssen leben und volljährig sein.")},
			{TEXT("not vacant"), LOCTEXT("ENotVacant", "Der Titel ist bereits vergeben.")},
			{TEXT("title is vacant"), LOCTEXT("EVacant", "Der Titel ist unbesetzt.")},
			{TEXT("holder is of age"), LOCTEXT("EOfAge", "Der Titelträger ist volljährig und braucht keinen Regenten.")},
			{TEXT("regent must"), LOCTEXT("ERegent", "Regent muss ein lebender Erwachsener außer dem Titelträger sein.")},
			{TEXT("not alive"), LOCTEXT("EDead", "Die Person lebt nicht mehr.")},
			{TEXT("already has this law"), LOCTEXT("ESameLaw", "Der Titel folgt bereits diesem Erbfolgegesetz.")},
			{TEXT("12 years"), LOCTEXT("EParentAge", "Eltern müssen mindestens 12 Jahre älter sein als das Kind.")},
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
		case 2: return LOCTEXT("EUnknown", "Person, Haus oder Titel ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Dynastie konnte nicht aktualisiert werden.");
		}
	}
}

FText FKodDynastyView::MemberName(uint32 Id) const
{
	if (Id == 0)
	{
		return LOCTEXT("NoMember", "–");
	}
	const FKodDynastyMember* M = FindMember(Id);
	return M ? FText::FromString(M->Name) : FText::FromString(FString::Printf(TEXT("#%u"), Id));
}

uint32 FKodDynastyView::HeadOf(uint32 House) const
{
	const FKodDynastyTitle* Best = nullptr;
	for (const FKodDynastyTitle& T : Titles)
	{
		const FKodDynastyMember* H = FindMember(T.Holder);
		if (H && H->Dynasty == House && (!Best || T.Rank > Best->Rank))
		{
			Best = &T;
		}
	}
	if (Best)
	{
		return Best->Holder;
	}
	const FKodDynastyMember* Eldest = nullptr;
	for (const FKodDynastyMember& M : Members)
	{
		if (M.Dynasty == House && M.bAlive && (!Eldest || M.Sex < Eldest->Sex || (M.Sex == Eldest->Sex && M.Birth < Eldest->Birth)))
		{
			Eldest = &M;
		}
	}
	return Eldest ? Eldest->Id : 0;
}

FKodDynastyRegistry::~FKodDynastyRegistry()
{
	if (Handle)
	{
		kod_dynasty_destroy(Handle);
	}
}

bool FKodDynastyRegistry::Create(int32 Year)
{
	KodDynasty* Fresh = nullptr;
	if (kod_dynasty_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = DynError(3);
		return false;
	}
	if (Handle)
	{
		kod_dynasty_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodDynastyRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = DynError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodDynastyView FKodDynastyRegistry::View() const
{
	FKodDynastyView V;
	KodDynasty* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !DynReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_dynasty_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Die Dynastien sind nicht verfügbar.");
		return V;
	}
	if (!DynParse(DynUtf8(Bytes), V))
	{
		FKodDynastyView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Dynastiedaten sind unlesbar.");
		return Broken;
	}
	return V;
}

TArray<FKodDynastyLifeEvent> FKodDynastyRegistry::Biography(uint32 Member) const
{
	TArray<FKodDynastyLifeEvent> Out;
	KodDynasty* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !DynReadBytes([H, Member](uint8* Buf, size_t Cap, size_t* Len) { return kod_dynasty_biography_json(H, Member, Buf, Cap, Len); }, Bytes))
	{
		return Out;
	}
	TArray<TSharedPtr<FJsonValue>> List;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(DynUtf8(Bytes)), List))
	{
		return Out;
	}
	for (const TSharedPtr<FJsonValue>& V : List)
	{
		const TSharedPtr<FJsonObject>* O = nullptr;
		FKodDynastyLifeEvent E;
		int64 Year = 0, Kind = 0;
		TOptional<int64> Other, Age;
		if (!V.IsValid() || !V->TryGetObject(O) || !DynField(**O, TEXT("year"), KodYearMin, KodYearMax, Year)
			|| !DynField(**O, TEXT("kind"), 0, 10, Kind) || !DynId(**O, TEXT("member"), E.Member) || !DynId(**O, TEXT("title"), E.Title)
			|| !DynOpt(**O, TEXT("other"), 0, MAX_uint32, Other) || !DynOpt(**O, TEXT("age"), -100000, 100000, Age))
		{
			return TArray<FKodDynastyLifeEvent>();
		}
		E.Year = static_cast<int32>(Year);
		E.Kind = static_cast<uint8>(Kind);
		if (Other.IsSet())
		{
			E.Other = static_cast<uint32>(Other.GetValue());
		}
		if (Age.IsSet())
		{
			E.Age = static_cast<int32>(Age.GetValue());
		}
		Out.Add(E);
	}
	return Out;
}

uint32 FKodDynastyRegistry::AddMember(const FString& Name, uint8 Sex, int32 Birth, uint32 Dynasty, uint32 Father, uint32 Mother)
{
	const FTCHARToUTF8 Utf8(*Name);
	KodDynastyMember M;
	M.name = reinterpret_cast<const uint8*>(Utf8.Get());
	M.name_len = static_cast<size_t>(Utf8.Length());
	M.sex = Sex;
	M.birth = Birth;
	M.has_death = 0;
	M.death = 0;
	M.dynasty = Dynasty;
	M.father = Father;
	M.mother = Mother;
	M.legitimate = 1;
	uint32 Code = 0, Id = 0;
	const KodStatus Status = Handle ? kod_dynasty_add_member(Handle, &M, &Code, &Id) : KOD_STATUS_NULL_POINTER;
	return Finish(Status, Code) ? Id : 0;
}

bool FKodDynastyRegistry::Marry(uint32 A, uint32 B)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_dynasty_marry(Handle, A, B, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodDynastyRegistry::Die(uint32 Member, uint8 Cause)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_dynasty_die(Handle, Member, Cause, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodDynastyRegistry::Grant(uint32 Title, uint32 Member)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_dynasty_grant(Handle, Title, Member, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodDynastyRegistry::Abdicate(uint32 Title)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_dynasty_abdicate(Handle, Title, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodDynastyRegistry::SetRule(uint32 Title, uint8 Rule)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_dynasty_set_rule(Handle, Title, Rule, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodDynastyRegistry::SetRegent(uint32 Title, uint32 Regent)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_dynasty_set_regent(Handle, Title, Regent, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodDynastyRegistry::SyncToYear(int32 Year)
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
		// An earlier year belongs to another game: start the seed house again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodDynastyMaxSteps)
	{
		Status = kod_dynasty_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always draws the same deaths.
			const uint64 Seed = static_cast<uint64>(static_cast<int64>(Y)) * 0x9E3779B97F4A7C15ull ^ 0xD15A57ull;
			Status = kod_dynasty_advance_year(Handle, Seed, &Code);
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

bool FKodDynastyRegistry::SaveState(TArray<uint8>& Out) const
{
	KodDynasty* H = Handle;
	return H && DynReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_dynasty_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodDynastyRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-09 carry no dynasties: the seed house starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodDynasty* Loaded = nullptr;
	if (kod_dynasty_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: dynasties rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodDynasty*> Hold = MakeShareable(new KodDynasty*(Loaded), [](KodDynasty** P) { if (*P) { kod_dynasty_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_dynasty_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodDynastyRegistry::RankName(uint8 Rank)
{
	switch (Rank)
	{
	case 0: return LOCTEXT("RBaron", "Baronie");
	case 1: return LOCTEXT("RCount", "Grafschaft");
	case 2: return LOCTEXT("RDuke", "Herzogtum");
	case 3: return LOCTEXT("RKing", "Königreich");
	case 4: return LOCTEXT("REmperor", "Kaiserreich");
	default: return LOCTEXT("RUnknown", "Titel");
	}
}

FText FKodDynastyRegistry::RuleName(uint8 Rule)
{
	switch (Rule)
	{
	case Agnatic: return LOCTEXT("LAgnatic", "Agnatische Primogenitur");
	case Cognatic: return LOCTEXT("LCognatic", "Primogenitur (Männervorrang)");
	case Absolute: return LOCTEXT("LAbsolute", "Absolute Primogenitur");
	case Seniority: return LOCTEXT("LSeniority", "Seniorat");
	case Elective: return LOCTEXT("LElective", "Wahlmonarchie");
	default: return LOCTEXT("LUnknown", "unbekannt");
	}
}

FText FKodDynastyRegistry::CauseName(uint8 Cause)
{
	switch (Cause)
	{
	case CauseAge: return LOCTEXT("CAge", "Alter");
	case CauseIllness: return LOCTEXT("CIllness", "Krankheit");
	case CauseBattle: return LOCTEXT("CBattle", "Schlacht");
	case CauseAccident: return LOCTEXT("CAccident", "Unfall");
	case CauseMurder: return LOCTEXT("CMurder", "Mord");
	default: return LOCTEXT("CUnknown", "unbekannt");
	}
}

FText FKodDynastyRegistry::LifeEventText(const FKodDynastyLifeEvent& E, const FKodDynastyView& V)
{
	const FKodDynastyTitle* T = V.FindTitle(E.Title);
	const FText Title = T ? FText::FromString(T->Name) : FText::GetEmpty();
	const FText Other = V.MemberName(E.Other.Get(0));
	const FText Age = E.Age.IsSet() ? FText::Format(LOCTEXT("EvAge", " ({0} J.)"), FText::AsNumber(E.Age.GetValue())) : FText::GetEmpty();
	FText What;
	switch (E.Kind)
	{
	case Born: What = LOCTEXT("EvBorn", "geboren"); break;
	case Married: What = FText::Format(LOCTEXT("EvMarried", "heiratet {0}{1}"), Other, Age); break;
	case Widowed: What = FText::Format(LOCTEXT("EvWidowed", "verwitwet, {0} stirbt{1}"), Other, Age); break;
	case Died: What = FText::Format(LOCTEXT("EvDied", "stirbt: {0}{1}"), CauseName(static_cast<uint8>(E.Other.Get(CauseUnknown))), Age); break;
	case Granted: What = FText::Format(LOCTEXT("EvGranted", "erhält {0}{1}"), Title, Age); break;
	case Inherited: What = FText::Format(LOCTEXT("EvInherited", "erbt {0} von {1}{2}"), Title, Other, Age); break;
	case Abdicated: What = FText::Format(LOCTEXT("EvAbdicated", "dankt ab als Träger von {0}{1}"), Title, Age); break;
	case RegencyBegan: What = FText::Format(LOCTEXT("EvRegBegan", "Regentschaft für {0} ({1})"), Other, Title); break;
	case RegencyEnded: What = FText::Format(LOCTEXT("EvRegEnded", "Regentschaft für {0} endet ({1})"), Other, Title); break;
	case Crisis: What = FText::Format(LOCTEXT("EvCrisis", "Nachfolgekrise um {0}"), Title); break;
	case RuleChanged: What = FText::Format(LOCTEXT("EvRule", "{0}: neues Erbfolgegesetz {1}"), Title, RuleName(static_cast<uint8>(E.Other.Get(0)))); break;
	default: What = LOCTEXT("EvUnknown", "Ereignis"); break;
	}
	return FText::Format(LOCTEXT("EvLine", "{0} · {1}"), FText::AsNumber(E.Year, &FNumberFormattingOptions::DefaultNoGrouping()), What);
}

#undef LOCTEXT_NAMESPACE
