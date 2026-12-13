#include "KodElectionsRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodElections"

namespace
{
	constexpr int32 KodElMaxSteps = 200;
	constexpr double KodElYearMin = -100000.0;
	constexpr double KodElYearMax = 100000.0;
	constexpr double KodElBig = 9.0e15;

	bool ElReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString ElUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool ElInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
	{
		double D = 0;
		if (!V.IsValid() || !V->TryGetNumber(D) || !FMath::IsFinite(D) || D < Min || D > Max || D != FMath::FloorToDouble(D))
		{
			return false;
		}
		Out = static_cast<int64>(D);
		return true;
	}

	bool ElField(const FJsonObject& O, const TCHAR* Key, double Min, double Max, int64& Out)
	{
		return ElInt(O.TryGetField(Key), Min, Max, Out);
	}

	template <typename T>
	bool ElNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!ElField(O, Key, Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	bool ElIds(const FJsonObject& O, const TCHAR* Key, TArray<uint32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 Id = 0;
			if (!ElInt(V, 1, MAX_uint32, Id))
			{
				return false;
			}
			Out.Add(static_cast<uint32>(Id));
		}
		return true;
	}

	bool ElProfile(const FJsonObject& O, const TCHAR* Key, TArray<int32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List) || List->Num() != FKodElectionsRegistry::Axes)
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 X = 0;
			if (!ElInt(V, -100, 100, X))
			{
				return false;
			}
			Out.Add(static_cast<int32>(X));
		}
		return true;
	}

	/** `[[party, count], …]`. */
	bool ElPairs(const TArray<TSharedPtr<FJsonValue>>& List, TArray<FKodPartyCount>& Out)
	{
		for (const TSharedPtr<FJsonValue>& V : List)
		{
			const TArray<TSharedPtr<FJsonValue>>* Pair = nullptr;
			int64 P = 0, N = 0;
			if (!V.IsValid() || !V->TryGetArray(Pair) || Pair->Num() != 2 || !ElInt((*Pair)[0], 1, MAX_uint32, P) || !ElInt((*Pair)[1], 0, KodElBig, N))
			{
				return false;
			}
			Out.Add({static_cast<uint32>(P), N});
		}
		return true;
	}

	bool ElPairField(const FJsonObject& O, const TCHAR* Key, TArray<FKodPartyCount>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		return O.TryGetArrayField(Key, List) && ElPairs(*List, Out);
	}

	bool ElObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	/** Object field that may be null: `Each` runs for an object; false on a malformed value. */
	bool ElNullable(const FJsonObject& O, const TCHAR* Key, bool& bSet, TFunctionRef<bool(const FJsonObject&)> Each)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		bSet = false;
		if (!V.IsValid())
		{
			return false;
		}
		if (V->IsNull())
		{
			return true;
		}
		const TSharedPtr<FJsonObject>* Item = nullptr;
		if (!V->TryGetObject(Item) || !Each(**Item))
		{
			return false;
		}
		bSet = true;
		return true;
	}

	bool ElLaw(const FJsonObject& O, FKodElectoralLaw& L)
	{
		return ElNum(O, TEXT("system"), 0, 2, L.System) && ElNum(O, TEXT("threshold"), 0, 100, L.Threshold) && ElNum(O, TEXT("min_age"), 0, 255, L.MinAge)
			&& O.TryGetBoolField(TEXT("women"), L.bWomen) && O.TryGetBoolField(TEXT("census"), L.bCensus);
	}

	bool ElLawField(const FJsonObject& O, FKodElectoralLaw& L)
	{
		const TSharedPtr<FJsonObject>* Law = nullptr;
		return O.TryGetObjectField(TEXT("law"), Law) && ElLaw(**Law, L);
	}

	bool ElElection(const FJsonObject& O, FKodElectionResult& E)
	{
		if (!ElNum(O, TEXT("id"), 1, MAX_uint32, E.Id) || !ElNum(O, TEXT("year"), KodElYearMin, KodElYearMax, E.Year) || !ElLawField(O, E.Law)
			|| !ElNum(O, TEXT("total_seats"), 0, 100000, E.TotalSeats) || !ElNum(O, TEXT("majority"), 0, 100000, E.Majority)
			|| !ElNum(O, TEXT("filled"), 0, 100000, E.Filled) || !ElField(O, TEXT("adults"), 0, KodElBig, E.Adults)
			|| !ElField(O, TEXT("eligible"), 0, KodElBig, E.Eligible) || !ElField(O, TEXT("votes"), 0, KodElBig, E.Votes)
			|| !ElField(O, TEXT("abstained"), 0, KodElBig, E.Abstained) || !ElPairField(O, TEXT("seats"), E.Seats))
		{
			return false;
		}
		return ElObjects(O, TEXT("results"), [&E](const FJsonObject& R)
		{
			FKodDistrictResult D;
			if (!ElNum(R, TEXT("district"), 1, MAX_uint32, D.District) || !ElNum(R, TEXT("seats_total"), 0, 100000, D.SeatsTotal)
				|| !ElField(R, TEXT("eligible"), 0, KodElBig, D.Eligible) || !ElField(R, TEXT("abstained"), 0, KodElBig, D.Abstained)
				|| !ElPairField(R, TEXT("votes"), D.Votes) || !ElPairField(R, TEXT("seats"), D.Seats))
			{
				return false;
			}
			E.Results.Add(MoveTemp(D));
			return true;
		});
	}

	bool ElParse(const FString& Json, FKodElectionsView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root)
		{
			return false;
		}
		const FJsonObject& R = *Root;
		if (!ElNum(R, TEXT("year"), KodElYearMin, KodElYearMax, Out.Year) || !ElNum(R, TEXT("mode"), 0, 1, Out.Mode) || !ElLawField(R, Out.Law)
			|| !ElNum(R, TEXT("term"), 0, 255, Out.Term) || !ElNum(R, TEXT("election_date"), KodElYearMin, KodElYearMax, Out.ElectionDate)
			|| !ElField(R, TEXT("adults"), 0, KodElBig, Out.Adults) || !ElField(R, TEXT("eligible"), 0, KodElBig, Out.Eligible)
			|| !ElNum(R, TEXT("seats"), 0, 100000, Out.Seats) || !ElNum(R, TEXT("groups"), 0, MAX_int32, Out.Groups)
			|| !ElNum(R, TEXT("elections"), 0, MAX_int32, Out.Elections) || !ElNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const bool bLists = ElObjects(R, TEXT("ideologies"), [&Out](const FJsonObject& O)
		{
			FKodIdeology I;
			if (!ElNum(O, TEXT("id"), 1, MAX_uint32, I.Id) || !O.TryGetStringField(TEXT("name"), I.Name) || !ElProfile(O, TEXT("profile"), I.Profile))
			{
				return false;
			}
			Out.Ideologies.Add(MoveTemp(I));
			return true;
		})
		&& ElObjects(R, TEXT("parties"), [&Out](const FJsonObject& O)
		{
			FKodElectionParty P;
			if (!ElNum(O, TEXT("id"), 1, MAX_uint32, P.Id) || !O.TryGetStringField(TEXT("name"), P.Name) || !ElNum(O, TEXT("ideology"), 1, MAX_uint32, P.Ideology)
				|| !ElNum(O, TEXT("founded"), KodElYearMin, KodElYearMax, P.Founded) || !ElProfile(O, TEXT("program"), P.Program)
				|| !ElNum(O, TEXT("campaign"), 0, 100, P.Campaign) || !ElNum(O, TEXT("seats"), 0, 100000, P.Seats) || !ElField(O, TEXT("votes"), 0, KodElBig, P.Votes))
			{
				return false;
			}
			Out.Parties.Add(MoveTemp(P));
			return true;
		})
		&& ElObjects(R, TEXT("districts"), [&Out](const FJsonObject& O)
		{
			FKodElectionDistrict D;
			if (!ElNum(O, TEXT("id"), 1, MAX_uint32, D.Id) || !O.TryGetStringField(TEXT("name"), D.Name) || !ElNum(O, TEXT("seats"), 0, 100000, D.Seats)
				|| !ElField(O, TEXT("adults"), 0, KodElBig, D.Adults) || !ElField(O, TEXT("eligible"), 0, KodElBig, D.Eligible))
			{
				return false;
			}
			Out.Districts.Add(MoveTemp(D));
			return true;
		});
		if (!bLists || !ElNullable(R, TEXT("last"), Out.bHasLast, [&Out](const FJsonObject& O) { return ElElection(O, Out.Last); })
			|| !ElPairField(R, TEXT("projection"), Out.Projection) || !ElIds(R, TEXT("opposition"), Out.Opposition))
		{
			return false;
		}
		if (!ElNullable(R, TEXT("coalition"), Out.bHasCoalition, [&Out](const FJsonObject& O)
		{
			return ElIds(O, TEXT("parties"), Out.Coalition) && ElNum(O, TEXT("formed"), KodElYearMin, KodElYearMax, Out.CoalitionFormed)
				&& ElNum(O, TEXT("seats"), 0, 100000, Out.CoalitionSeats);
		}))
		{
			return false;
		}
		return ElNullable(R, TEXT("proposal"), Out.bHasProposal, [&Out](const FJsonObject& O)
		{
			return ElNum(O, TEXT("year"), KodElYearMin, KodElYearMax, Out.ProposalYear) && ElIds(O, TEXT("parties"), Out.ProposalParties)
				&& O.TryGetBoolField(TEXT("formed"), Out.bProposalFormed)
				&& ElObjects(O, TEXT("answers"), [&Out](const FJsonObject& A)
				{
					FKodCoalitionAnswer Answer;
					if (!ElNum(A, TEXT("party"), 1, MAX_uint32, Answer.Party) || !A.TryGetBoolField(TEXT("accept"), Answer.bAccept) || !ElNum(A, TEXT("reason"), 0, 3, Answer.Reason))
					{
						return false;
					}
					Out.Answers.Add(Answer);
					return true;
				});
		});
	}

	FText ElError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("D'Hondt exists"), LOCTEXT("EDHondt", "Das D'Hondt-Verfahren gibt es erst ab 1878 (Realismus).")},
			{TEXT("Sainte-Lagu"), LOCTEXT("ESainte", "Das Sainte-Laguë-Verfahren gibt es erst ab 1910 (Realismus).")},
			{TEXT("women's suffrage"), LOCTEXT("EWomen", "Frauenwahlrecht gibt es erst ab 1893 (Realismus).")},
			{TEXT("plurality has no threshold"), LOCTEXT("EPluralityThreshold", "Die Mehrheitswahl kennt keine Sperrklausel.")},
			{TEXT("threshold must"), LOCTEXT("EThreshold", "Die Sperrklausel darf höchstens 20 % betragen.")},
			{TEXT("minimum age"), LOCTEXT("EMinAge", "Das Wahlalter muss 18, 21, 25 oder 30 Jahre sein.")},
			{TEXT("programme differs"), LOCTEXT("EProgram", "Das Programm darf je Achse höchstens 40 von der Ideologie abweichen.")},
			{TEXT("party name in use"), LOCTEXT("EPartyName", "Eine Partei mit diesem Namen gibt es bereits.")},
			{TEXT("no parliament"), LOCTEXT("ENoParliament", "Es wurde noch kein Parlament gewählt.")},
			{TEXT("no government"), LOCTEXT("ENoGovernment", "Es gibt keine Regierung.")},
			{TEXT("listed twice"), LOCTEXT("ETwice", "Eine Partei ist doppelt genannt.")},
			{TEXT("at least one party"), LOCTEXT("ENoParty", "Eine Koalition braucht mindestens eine Partei.")},
			{TEXT("no party to elect"), LOCTEXT("ENoParties", "Es gibt keine Partei, die gewählt werden könnte.")},
			{TEXT("within the next 10 years"), LOCTEXT("EDate", "Der Wahltermin muss in den nächsten 10 Jahren liegen.")},
			{TEXT("term must"), LOCTEXT("ETerm", "Die Wahlperiode muss 1 bis 10 Jahre dauern.")},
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
		case 2: return LOCTEXT("EUnknown", "Partei, Ideologie oder Wahlkreis ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Wahldaten konnten nicht aktualisiert werden.");
		}
	}

	uint64 ElSeed(int32 Year, int32 Salt)
	{
		return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ (0xE1EC7ull + static_cast<uint64>(Salt));
	}
}

int32 FKodElectionResult::SeatsOf(uint32 Party) const
{
	const FKodPartyCount* C = Seats.FindByPredicate([Party](const FKodPartyCount& X) { return X.Party == Party; });
	return C ? static_cast<int32>(C->Count) : 0;
}

FText FKodElectionsView::PartyName(uint32 Id) const
{
	const FKodElectionParty* P = FindParty(Id);
	return P ? FText::FromString(P->Name) : FText::FromString(FString::Printf(TEXT("#%u"), Id));
}

int32 FKodElectionsView::LegitimacyPermille() const
{
	return bHasLast && Last.Adults > 0 ? static_cast<int32>(Last.Votes * 1000 / Last.Adults) : 0;
}

FKodElectionsRegistry::~FKodElectionsRegistry()
{
	if (Handle)
	{
		kod_elections_destroy(Handle);
	}
}

bool FKodElectionsRegistry::Create(int32 Year)
{
	KodElections* Fresh = nullptr;
	if (kod_elections_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = ElError(3);
		return false;
	}
	if (Handle)
	{
		kod_elections_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodElectionsRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = ElError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodElectionsView FKodElectionsRegistry::View() const
{
	FKodElectionsView V;
	KodElections* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !ElReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_elections_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Parteien und Wahlen sind nicht verfügbar.");
		return V;
	}
	if (!ElParse(ElUtf8(Bytes), V))
	{
		FKodElectionsView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Wahldaten sind unlesbar.");
		return Broken;
	}
	return V;
}

TArray<FKodPartyCount> FKodElectionsRegistry::Poll(uint64 Seed) const
{
	TArray<FKodPartyCount> Out;
	KodElections* H = Handle;
	TArray<uint8> Bytes;
	TArray<TSharedPtr<FJsonValue>> List;
	if (!H || !ElReadBytes([H, Seed](uint8* Buf, size_t Cap, size_t* Len) { return kod_elections_poll_json(H, Seed, Buf, Cap, Len); }, Bytes)
		|| !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(ElUtf8(Bytes)), List) || !ElPairs(List, Out))
	{
		return TArray<FKodPartyCount>();
	}
	return Out;
}

uint32 FKodElectionsRegistry::FoundParty(const FString& Name, uint32 Ideology)
{
	const FKodElectionsView V = View();
	const FKodIdeology* I = V.FindIdeology(Ideology);
	int8 Program[4] = {0, 0, 0, 0};
	for (int32 A = 0; I && A < Axes && A < I->Profile.Num(); ++A)
	{
		Program[A] = static_cast<int8>(I->Profile[A]);
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = Handle ? kod_elections_found_party(Handle, reinterpret_cast<const uint8*>(Utf8.Get()), static_cast<size_t>(Utf8.Length()),
		Ideology, Program, &Code, &Id) : KOD_STATUS_NULL_POINTER;
	return Finish(Status, Code) ? Id : 0;
}

bool FKodElectionsRegistry::SetProgram(uint32 Party, const TArray<int32>& Program)
{
	int8 P[4] = {0, 0, 0, 0};
	for (int32 A = 0; A < Axes && A < Program.Num(); ++A)
	{
		P[A] = static_cast<int8>(FMath::Clamp(Program[A], -100, 100));
	}
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_set_program(Handle, Party, P, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::Campaign(uint32 Party, uint8 Intensity)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_campaign(Handle, Party, Intensity, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::SetLaw(const FKodElectoralLaw& Law)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_set_law(Handle, Law.System, Law.Threshold, Law.MinAge, Law.bWomen ? 1 : 0, Law.bCensus ? 1 : 0, &Code)
		: KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::SetTerm(uint8 Years)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_set_term(Handle, Years, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::Schedule(int32 Year)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_schedule(Handle, Year, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::Hold()
{
	const FKodElectionsView V = View();
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_hold(Handle, ElSeed(V.Year, V.Elections), &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::ProposeCoalition(const TArray<uint32>& Parties)
{
	uint32 Code = 0;
	if (!Finish(Handle ? kod_elections_propose_coalition(Handle, Parties.GetData(), static_cast<size_t>(Parties.Num()), &Code) : KOD_STATUS_NULL_POINTER, Code))
	{
		return false;
	}
	return View().bProposalFormed;
}

bool FKodElectionsRegistry::DissolveCoalition()
{
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_dissolve_coalition(Handle, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Finish(Handle ? kod_elections_set_mode(Handle, Mode, &Code) : KOD_STATUS_NULL_POINTER, Code);
}

bool FKodElectionsRegistry::SyncToYear(int32 Year)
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
		// An earlier year belongs to another game: start the example parliament again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodElMaxSteps)
	{
		Status = kod_elections_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always gives the same election.
			Status = kod_elections_advance_year(Handle, ElSeed(Y, 0), &Code);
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

bool FKodElectionsRegistry::SaveState(TArray<uint8>& Out) const
{
	KodElections* H = Handle;
	return H && ElReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_elections_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodElectionsRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-11 carry no elections: the example parliament starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodElections* Loaded = nullptr;
	if (kod_elections_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: elections rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodElections*> Hold = MakeShareable(new KodElections*(Loaded), [](KodElections** P) { if (*P) { kod_elections_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_elections_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodElectionsRegistry::SystemName(uint8 System)
{
	switch (System)
	{
	case DHondt: return LOCTEXT("SDHondt", "Verhältniswahl (D'Hondt)");
	case SainteLague: return LOCTEXT("SSainte", "Verhältniswahl (Sainte-Laguë)");
	case Plurality: return LOCTEXT("SPlurality", "Mehrheitswahl");
	default: return LOCTEXT("SUnknown", "unbekannt");
	}
}

FText FKodElectionsRegistry::ReasonName(uint8 Reason)
{
	switch (Reason)
	{
	case Accepted: return LOCTEXT("RAccepted", "stimmt zu");
	case Distance: return LOCTEXT("RDistance", "lehnt ab: Programm zu verschieden");
	case NoMajority: return LOCTEXT("RNoMajority", "lehnt ab: keine Mehrheit");
	case NotInParliament: return LOCTEXT("RNotIn", "lehnt ab: nicht im Parlament");
	default: return LOCTEXT("RUnknown", "unbekannt");
	}
}

FText FKodElectionsRegistry::AxisName(int32 Axis)
{
	switch (Axis)
	{
	case 0: return LOCTEXT("AEconomy", "Wirtschaft (Plan – Markt)");
	case 1: return LOCTEXT("ASociety", "Gesellschaft (progressiv – traditionell)");
	case 2: return LOCTEXT("AAuthority", "Staat (liberal – autoritär)");
	case 3: return LOCTEXT("ANation", "Nation (international – national)");
	default: return LOCTEXT("AUnknown", "?");
	}
}

FText FKodElectionsRegistry::SuffrageText(const FKodElectoralLaw& Law)
{
	const FText Who = Law.bWomen ? LOCTEXT("SufAll", "Männer und Frauen") : LOCTEXT("SufMen", "Männer");
	return Law.bCensus ? FText::Format(LOCTEXT("SufCensus", "{0} ab {1}, mit Zensus"), Who, FText::AsNumber(Law.MinAge))
		: FText::Format(LOCTEXT("SufPlain", "{0} ab {1}"), Who, FText::AsNumber(Law.MinAge));
}

FLinearColor FKodElectionsRegistry::PartyColor(int32 Index)
{
	static const FLinearColor Colors[] = {
		FLinearColor(0.72f, 0.18f, 0.16f), FLinearColor(0.62f, 0.62f, 0.66f), FLinearColor(0.85f, 0.70f, 0.20f),
		FLinearColor(0.30f, 0.55f, 0.25f), FLinearColor(0.62f, 0.44f, 0.26f), FLinearColor(0.25f, 0.42f, 0.70f),
		FLinearColor(0.55f, 0.30f, 0.60f), FLinearColor(0.85f, 0.45f, 0.15f),
	};
	return Colors[((Index % UE_ARRAY_COUNT(Colors)) + UE_ARRAY_COUNT(Colors)) % UE_ARRAY_COUNT(Colors)];
}

#undef LOCTEXT_NAMESPACE
