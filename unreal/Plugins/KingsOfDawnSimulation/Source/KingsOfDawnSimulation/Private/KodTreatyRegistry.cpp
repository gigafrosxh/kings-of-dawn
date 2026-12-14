#include "KodTreatyRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodTreaty"

namespace
{
	constexpr int32 KodTrMaxSteps = 200;
	constexpr double KodTrYearMin = -100000.0;
	constexpr double KodTrYearMax = 100000.0;
	constexpr double KodTrBig = 9.0e15;

	bool TrReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString TrUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool TrInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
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
	bool TrNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!TrInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	/** A number or null (null leaves `bSet` false and `Out` untouched). */
	template <typename T>
	bool TrOpt(const FJsonObject& O, const TCHAR* Key, double Min, double Max, bool& bSet, T& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		bSet = !V->IsNull();
		return !bSet || TrNum(O, Key, Min, Max, Out);
	}

	bool TrBool(const FJsonObject& O, const TCHAR* Key, bool& Out)
	{
		return O.TryGetBoolField(Key, Out);
	}

	bool TrObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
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

	bool TrIds(const FJsonObject& O, const TCHAR* Key, TArray<uint32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 X = 0;
			if (!TrInt(V, 1, MAX_uint32, X))
			{
				return false;
			}
			Out.Add(static_cast<uint32>(X));
		}
		return true;
	}

	bool TrParseTreaty(const FJsonObject& C, FKodTrTreaty& X)
	{
		bool bOrganization = false;
		if (!TrNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("title"), X.Title) || !TrNum(C, TEXT("proposer"), 1, MAX_uint32, X.Proposer)
			|| !TrIds(C, TEXT("parties"), X.Parties) || !TrNum(C, TEXT("years"), 0, 1000, X.Years) || !TrNum(C, TEXT("status"), 0, 6, X.Status)
			|| !TrNum(C, TEXT("created"), KodTrYearMin, KodTrYearMax, X.Created) || !TrOpt(C, TEXT("proposed"), KodTrYearMin, KodTrYearMax, X.bProposed, X.Proposed)
			|| !TrOpt(C, TEXT("since"), KodTrYearMin, KodTrYearMax, X.bSince, X.Since) || !TrOpt(C, TEXT("until"), KodTrYearMin, KodTrYearMax, X.bUntil, X.Until)
			|| !TrOpt(C, TEXT("ended"), KodTrYearMin, KodTrYearMax, X.bEnded, X.Ended) || !TrOpt(C, TEXT("organization"), 1, MAX_uint32, bOrganization, X.Organization)
			|| !TrIds(C, TEXT("open"), X.Open) || !TrNum(C, TEXT("needed"), 0, MAX_int32, X.Needed))
		{
			return false;
		}
		if (!bOrganization)
		{
			X.Organization = 0;
		}
		return TrObjects(C, TEXT("clauses"), [&X](const FJsonObject& O)
			{
				FKodTrClause Cl;
				if (!TrNum(O, TEXT("kind"), 0, 6, Cl.Kind) || !TrNum(O, TEXT("value"), 0, MAX_uint32, Cl.Value) || !TrNum(O, TEXT("years"), 0, 1000, Cl.Years)
					|| !TrOpt(O, TEXT("ends"), KodTrYearMin, KodTrYearMax, Cl.bEnds, Cl.Ends) || !TrBool(O, TEXT("ended"), Cl.bEnded) || !TrBool(O, TEXT("active"), Cl.bActive))
				{
					return false;
				}
				X.Clauses.Add(Cl);
				return true;
			})
			&& TrObjects(C, TEXT("ratifications"), [&X](const FJsonObject& O)
			{
				FKodTrAnswer A;
				if (!TrNum(O, TEXT("party"), 1, MAX_uint32, A.Party) || !TrBool(O, TEXT("approved"), A.bApproved) || !TrNum(O, TEXT("year"), KodTrYearMin, KodTrYearMax, A.Year))
				{
					return false;
				}
				X.Ratifications.Add(A);
				return true;
			})
			&& TrObjects(C, TEXT("leaving"), [&X](const FJsonObject& O)
			{
				uint32 Party = 0;
				int32 Until = 0;
				if (!TrNum(O, TEXT("party"), 1, MAX_uint32, Party) || !TrNum(O, TEXT("until"), KodTrYearMin, KodTrYearMax, Until))
				{
					return false;
				}
				X.Leaving.Add({Party, Until});
				return true;
			})
			&& TrObjects(C, TEXT("forecast"), [&X](const FJsonObject& O)
			{
				FKodTrForecast F;
				if (!TrNum(O, TEXT("party"), 1, MAX_uint32, F.Party) || !TrNum(O, TEXT("standing"), -100000, 100000, F.Standing) || !TrBool(O, TEXT("willing"), F.bWilling))
				{
					return false;
				}
				X.Forecast.Add(F);
				return true;
			});
	}

	bool TrParse(const FString& Json, FKodTreatyView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		if (!TrNum(R, TEXT("year"), KodTrYearMin, KodTrYearMax, Out.Year) || !TrNum(R, TEXT("mode"), 0, 1, Out.Mode) || !TrNum(R, TEXT("own"), 1, MAX_uint32, Out.Own)
			|| !TrNum(R, TEXT("organization_since"), KodTrYearMin, KodTrYearMax, Out.OrganizationSince)
			|| !TrNum(R, TEXT("currency_since"), KodTrYearMin, KodTrYearMax, Out.CurrencySince)
			|| !TrNum(R, TEXT("arbitration_since"), KodTrYearMin, KodTrYearMax, Out.ArbitrationSince)
			|| !TrNum(R, TEXT("notice_years"), 0, 1000, Out.NoticeYears) || !TrNum(R, TEXT("proposal_years"), 0, 1000, Out.ProposalYears)
			|| !TrNum(R, TEXT("accept"), -100000, 100000, Out.Accept) || !TrNum(R, TEXT("fees_paid"), 0, KodTrBig, Out.FeesPaid)
			|| !TrNum(R, TEXT("compensation_paid"), 0, KodTrBig, Out.CompensationPaid) || !TrNum(R, TEXT("compensation_received"), 0, KodTrBig, Out.CompensationReceived)
			|| !TrBool(R, TEXT("organizations_allowed"), Out.bOrganizationsAllowed)
			|| !R.TryGetObjectField(TEXT("indicators"), Ind) || !TrNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& I = **Ind;
		if (!TrNum(I, TEXT("in_force"), 0, MAX_int32, Out.InForce) || !TrNum(I, TEXT("pending"), 0, MAX_int32, Out.Pending)
			|| !TrNum(I, TEXT("awaiting"), 0, MAX_int32, Out.Awaiting) || !TrNum(I, TEXT("drafts"), 0, MAX_int32, Out.Drafts)
			|| !TrNum(I, TEXT("alliances"), 0, MAX_int32, Out.Alliances) || !TrNum(I, TEXT("memberships"), 0, MAX_int32, Out.Memberships)
			|| !TrNum(I, TEXT("partners"), 0, MAX_int32, Out.Partners) || !TrNum(I, TEXT("fees"), 0, KodTrBig, Out.Fees)
			|| !TrNum(I, TEXT("breaches"), 0, MAX_int32, Out.Breaches))
		{
			return false;
		}
		return TrObjects(R, TEXT("parties"), [&Out](const FJsonObject& C)
			{
				FKodTrParty X;
				if (!TrNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !TrBool(C, TEXT("own"), X.bOwn)
					|| !TrNum(C, TEXT("opinion"), -100, 100, X.Opinion) || !TrNum(C, TEXT("trust"), 0, 100, X.Trust))
				{
					return false;
				}
				Out.Parties.Add(MoveTemp(X));
				return true;
			})
			&& TrObjects(R, TEXT("clause_kinds"), [&Out](const FJsonObject& C)
			{
				FKodTrKind X;
				if (!TrNum(C, TEXT("kind"), 0, 6, X.Kind) || !TrBool(C, TEXT("allowed"), X.bAllowed) || !TrOpt(C, TEXT("since"), KodTrYearMin, KodTrYearMax, X.bSince, X.Since)
					|| !TrNum(C, TEXT("min"), 0, MAX_uint32, X.Min) || !TrNum(C, TEXT("max"), 0, MAX_uint32, X.Max))
				{
					return false;
				}
				Out.Kinds.Add(X);
				return true;
			})
			&& TrObjects(R, TEXT("treaties"), [&Out](const FJsonObject& C)
			{
				FKodTrTreaty X;
				if (!TrParseTreaty(C, X))
				{
					return false;
				}
				Out.Treaties.Add(MoveTemp(X));
				return true;
			})
			&& TrObjects(R, TEXT("organizations"), [&Out](const FJsonObject& C)
			{
				FKodTrOrganization X;
				if (!TrNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !TrNum(C, TEXT("purpose"), 0, 4, X.Purpose)
					|| !TrNum(C, TEXT("fee"), 0, MAX_uint32, X.Fee) || !TrNum(C, TEXT("majority"), 0, 1000, X.Majority)
					|| !TrNum(C, TEXT("founded"), KodTrYearMin, KodTrYearMax, X.Founded) || !TrNum(C, TEXT("needed"), 0, MAX_int32, X.Needed)
					|| !TrBool(C, TEXT("pending"), X.bPending))
				{
					return false;
				}
				const bool bMembers = TrObjects(C, TEXT("members"), [&X](const FJsonObject& M)
					{
						FKodTrMember Y;
						if (!TrNum(M, TEXT("party"), 1, MAX_uint32, Y.Party) || !TrNum(M, TEXT("joined"), KodTrYearMin, KodTrYearMax, Y.Joined)
							|| !TrNum(M, TEXT("paid"), 0, KodTrBig, Y.Paid))
						{
							return false;
						}
						X.Members.Add(Y);
						return true;
					});
				if (!bMembers)
				{
					return false;
				}
				Out.Organizations.Add(MoveTemp(X));
				return true;
			})
			&& TrObjects(R, TEXT("alliances"), [&Out](const FJsonObject& C)
			{
				FKodTrAlliance X;
				if (!TrNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !TrNum(C, TEXT("treaty"), 1, MAX_uint32, X.Treaty)
					|| !TrIds(C, TEXT("members"), X.Members) || !TrNum(C, TEXT("since"), KodTrYearMin, KodTrYearMax, X.Since)
					|| !TrOpt(C, TEXT("ended"), KodTrYearMin, KodTrYearMax, X.bEnded, X.Ended))
				{
					return false;
				}
				Out.AllianceList.Add(MoveTemp(X));
				return true;
			})
			&& TrObjects(R, TEXT("breaches"), [&Out](const FJsonObject& C)
			{
				FKodTrBreach X;
				if (!TrNum(C, TEXT("treaty"), 1, MAX_uint32, X.Treaty) || !TrNum(C, TEXT("party"), 1, MAX_uint32, X.Party) || !TrNum(C, TEXT("kind"), 0, 6, X.Kind)
					|| !TrNum(C, TEXT("year"), KodTrYearMin, KodTrYearMax, X.Year) || !TrBool(C, TEXT("arbitrated"), X.bArbitrated)
					|| !TrNum(C, TEXT("compensation"), 0, KodTrBig, X.Compensation))
				{
					return false;
				}
				Out.BreachList.Add(X);
				return true;
			})
			&& TrObjects(R, TEXT("log"), [&Out](const FJsonObject& C)
			{
				int32 Year = 0;
				FString Text;
				if (!TrNum(C, TEXT("year"), KodTrYearMin, KodTrYearMax, Year) || !C.TryGetStringField(TEXT("text"), Text))
				{
					return false;
				}
				Out.Log.Add(FString::Printf(TEXT("%d: %s"), Year, *Text));
				return true;
			});
	}

	FText TrError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("only a draft can be changed"), LOCTEXT("EDraft", "Nur ein Entwurf lässt sich ändern.")},
			{TEXT("the own country must be a party"), LOCTEXT("EOwn", "Das eigene Land muss Vertragspartei sein.")},
			{TEXT("a treaty needs 2..=12 parties"), LOCTEXT("EParties", "Ein Vertrag braucht 2 bis 12 Parteien.")},
			{TEXT("parties must be distinct"), LOCTEXT("EDistinct", "Jede Partei darf nur einmal vorkommen.")},
			{TEXT("already a party"), LOCTEXT("EAlready", "Dieser Staat ist schon Vertragspartei.")},
			{TEXT("too many clauses"), LOCTEXT("EClauses", "Ein Vertrag hat höchstens 8 Klauseln.")},
			{TEXT("clause already in the treaty"), LOCTEXT("EDupClause", "Diese Klausel steht schon im Vertrag.")},
			{TEXT("clause value out of range"), LOCTEXT("EValue", "Dieser Wert ist für die Klausel nicht zulässig.")},
			{TEXT("cannot run longer than the treaty"), LOCTEXT("ELonger", "Eine Klausel kann nicht länger laufen als der Vertrag.")},
			{TEXT("term must be"), LOCTEXT("ETerm", "Die Laufzeit muss zwischen 0 (unbefristet) und 99 Jahren liegen.")},
			{TEXT("needs at least one clause"), LOCTEXT("ENoClause", "Ein Vertrag braucht mindestens eine Klausel.")},
			{TEXT("not yet in this epoch"), LOCTEXT("EEpoch", "Das gibt es in dieser Epoche noch nicht (Realismus).")},
			{TEXT("not waiting for ratification"), LOCTEXT("ENotRatifying", "Der Vertrag wartet nicht auf Ratifikation.")},
			{TEXT("already answered"), LOCTEXT("EAnswered", "Diese Partei hat schon geantwortet.")},
			{TEXT("not a party to the treaty"), LOCTEXT("ENotParty", "Das eigene Land ist nicht Vertragspartei.")},
			{TEXT("treaty is not in force"), LOCTEXT("ENotInForce", "Der Vertrag ist nicht in Kraft.")},
			{TEXT("notice already given"), LOCTEXT("ENotice", "Die Kündigung läuft schon.")},
			{TEXT("leave the organization instead"), LOCTEXT("ELeaveOrg", "Ein Beitrittsvertrag endet mit dem Austritt aus der Organisation.")},
			{TEXT("already a member"), LOCTEXT("EMember", "Das Land ist schon Mitglied.")},
			{TEXT("not a member"), LOCTEXT("ENotMember", "Das Land ist nicht Mitglied.")},
			{TEXT("application already pending"), LOCTEXT("EPending", "Der Beitrittsantrag läuft schon.")},
			{TEXT("organization is full"), LOCTEXT("EFull", "Die Organisation hat die Höchstzahl an Mitgliedern.")},
			{TEXT("organization has no members"), LOCTEXT("EEmpty", "Die Organisation hat keine Mitglieder mehr.")},
			{TEXT("majority must"), LOCTEXT("EMajority", "Die Mehrheit muss über der Hälfte liegen.")},
			{TEXT("name already used"), LOCTEXT("EName", "Der Name ist schon vergeben.")},
			{TEXT("only in the sandbox"), LOCTEXT("ESandbox", "Nur im Sandbox-Modus möglich.")},
			{TEXT("mode unchanged"), LOCTEXT("EMode", "Dieser Modus ist schon eingestellt.")},
			{TEXT("text must"), LOCTEXT("EText", "Der Text muss 1 bis 120 Zeichen lang sein.")},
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
		case 2: return LOCTEXT("EUnknown", "Vertrag, Staat, Klausel oder Organisation ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Vertragsdaten konnten nicht aktualisiert werden.");
		}
	}

	const uint8* TrBytes(const FTCHARToUTF8& Utf8)
	{
		return reinterpret_cast<const uint8*>(Utf8.Get());
	}

	uint32 TrU32(int64 Value)
	{
		return static_cast<uint32>(FMath::Clamp<int64>(Value, 0, MAX_uint32));
	}
}

FString FKodTreatyView::PartyName(uint32 Id) const
{
	const FKodTrParty* P = FindParty(Id);
	return P ? P->Name : FString(TEXT("–"));
}

FString FKodTreatyView::PartyNames(const TArray<uint32>& Ids) const
{
	TArray<FString> Names;
	for (uint32 Id : Ids)
	{
		Names.Add(PartyName(Id));
	}
	return FString::Join(Names, TEXT(" / "));
}

FString FKodTreatyView::TreatyTitle(uint32 Id) const
{
	const FKodTrTreaty* T = FindTreaty(Id);
	return T ? T->Title : FString(TEXT("–"));
}

FKodTreatyRegistry::~FKodTreatyRegistry()
{
	if (Handle)
	{
		kod_treaty_destroy(Handle);
	}
}

bool FKodTreatyRegistry::Create(int32 Year)
{
	KodTreaty* Fresh = nullptr;
	if (kod_treaty_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = TrError(3);
		return false;
	}
	if (Handle)
	{
		kod_treaty_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear.Reset();
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodTreatyRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = TrError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodTreatyView FKodTreatyRegistry::View() const
{
	FKodTreatyView V;
	KodTreaty* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !TrReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_treaty_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Die Verträge sind nicht verfügbar.");
		return V;
	}
	if (!TrParse(TrUtf8(Bytes), V))
	{
		FKodTreatyView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Vertragsdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

bool FKodTreatyRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_set_mode(Handle, Mode, &Code), Code);
}

uint32 FKodTreatyRegistry::DraftTreaty(const FString& Title, const TArray<uint32>& Parties, int32 Years)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Title);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_treaty_draft(Handle, TrBytes(Utf8), static_cast<size_t>(Utf8.Length()), Parties.GetData(), static_cast<size_t>(Parties.Num()),
		TrU32(Years), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodTreatyRegistry::SetTitle(uint32 Treaty, const FString& Title)
{
	if (!Handle)
	{
		return false;
	}
	const FTCHARToUTF8 Utf8(*Title);
	uint32 Code = 0;
	return Finish(kod_treaty_set_title(Handle, Treaty, TrBytes(Utf8), static_cast<size_t>(Utf8.Length()), &Code), Code);
}

bool FKodTreatyRegistry::AddClause(uint32 Treaty, uint8 Kind, int64 Value, int32 Years)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_add_clause(Handle, Treaty, Kind, TrU32(Value), TrU32(Years), &Code), Code);
}

bool FKodTreatyRegistry::SetClause(uint32 Treaty, int32 Index, int64 Value, int32 Years)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_set_clause(Handle, Treaty, TrU32(Index), TrU32(Value), TrU32(Years), &Code), Code);
}

bool FKodTreatyRegistry::RemoveClause(uint32 Treaty, int32 Index)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_remove_clause(Handle, Treaty, TrU32(Index), &Code), Code);
}

bool FKodTreatyRegistry::Invite(uint32 Treaty, uint32 Party)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_invite(Handle, Treaty, Party, &Code), Code);
}

bool FKodTreatyRegistry::SetTerm(uint32 Treaty, int32 Years)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_set_term(Handle, Treaty, TrU32(Years), &Code), Code);
}

bool FKodTreatyRegistry::Discard(uint32 Treaty)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_discard(Handle, Treaty, &Code), Code);
}

bool FKodTreatyRegistry::Propose(uint32 Treaty)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_propose(Handle, Treaty, &Code), Code);
}

bool FKodTreatyRegistry::Ratify(uint32 Treaty, bool bApprove)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_ratify(Handle, Treaty, View().Own, bApprove ? 1 : 0, &Code), Code);
}

bool FKodTreatyRegistry::Withdraw(uint32 Treaty)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_withdraw(Handle, Treaty, View().Own, &Code), Code);
}

bool FKodTreatyRegistry::Breach(uint32 Treaty, uint32 Party)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_breach(Handle, Treaty, Party, &Code), Code);
}

uint32 FKodTreatyRegistry::FoundOrganization(const FString& Name, uint8 Purpose, int64 Fee, int32 Majority)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Name);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_treaty_found_organization(Handle, TrBytes(Utf8), static_cast<size_t>(Utf8.Length()), Purpose, TrU32(Fee), TrU32(Majority), View().Own, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

uint32 FKodTreatyRegistry::ApplyMembership(uint32 Organization)
{
	if (!Handle)
	{
		return 0;
	}
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_treaty_apply_membership(Handle, Organization, View().Own, &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodTreatyRegistry::LeaveOrganization(uint32 Organization)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_leave_organization(Handle, Organization, View().Own, &Code), Code);
}

bool FKodTreatyRegistry::SetRelation(uint32 A, uint32 B, int32 Opinion, int32 Trust)
{
	uint32 Code = 0;
	return Handle && Finish(kod_treaty_set_relation(Handle, A, B, Opinion, TrU32(Trust), &Code), Code);
}

bool FKodTreatyRegistry::AdvanceYear()
{
	uint32 Code = 0;
	const bool bOk = Handle && Finish(kod_treaty_advance_year(Handle, &Code), Code);
	KnownYear.Reset();
	return bOk;
}

bool FKodTreatyRegistry::SyncToYear(int32 Year)
{
	if (!Handle || bReseed)
	{
		return Create(Year);
	}
	const int32 Current = KnownYear.IsSet() ? KnownYear.GetValue() : View().Year;
	if (Year == Current)
	{
		KnownYear = Year;
		return true;
	}
	if (Year < Current)
	{
		// An earlier year belongs to another game: start the example world again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodTrMaxSteps)
	{
		Status = kod_treaty_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			Status = kod_treaty_advance_year(Handle, &Code);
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

bool FKodTreatyRegistry::SaveState(TArray<uint8>& Out) const
{
	KodTreaty* H = Handle;
	return H && TrReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_treaty_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodTreatyRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-28 carry no treaties: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodTreaty* Loaded = nullptr;
	if (kod_treaty_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: treaties rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodTreaty*> Hold = MakeShareable(new KodTreaty*(Loaded), [](KodTreaty** P) { if (*P) { kod_treaty_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_treaty_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodTreatyRegistry::KindName(uint8 Kind)
{
	switch (Kind)
	{
	case Trade: return LOCTEXT("KTrade", "Handel");
	case Alliance: return LOCTEXT("KAlliance", "Bündnis");
	case NonAggression: return LOCTEXT("KNonAggression", "Nichtangriff");
	case Rights: return LOCTEXT("KRights", "Rechte");
	case MembershipFee: return LOCTEXT("KFee", "Mitgliedsbeitrag");
	case CommonCurrency: return LOCTEXT("KCurrency", "Gemeinsame Währung");
	case Arbitration: return LOCTEXT("KArbitration", "Schlichtung");
	default: return LOCTEXT("KUnknown", "Klausel");
	}
}

FText FKodTreatyRegistry::StatusName(uint8 Status)
{
	switch (Status)
	{
	case Draft: return LOCTEXT("SDraft", "Entwurf");
	case Ratifying: return LOCTEXT("SRatifying", "Ratifikation");
	case InForce: return LOCTEXT("SInForce", "In Kraft");
	case Expired: return LOCTEXT("SExpired", "Ausgelaufen");
	case Terminated: return LOCTEXT("STerminated", "Gekündigt");
	case Broken: return LOCTEXT("SBroken", "Gebrochen");
	case Rejected: return LOCTEXT("SRejected", "Abgelehnt");
	default: return LOCTEXT("SUnknown", "–");
	}
}

FText FKodTreatyRegistry::PurposeName(uint8 Purpose)
{
	switch (Purpose)
	{
	case General: return LOCTEXT("PGeneral", "Staatenbund");
	case TradeUnion: return LOCTEXT("PTrade", "Handel und Zoll");
	case Defence: return LOCTEXT("PDefence", "Verteidigung");
	case Currency: return LOCTEXT("PCurrency", "Währung");
	case Court: return LOCTEXT("PCourt", "Schiedsgericht");
	default: return LOCTEXT("PUnknown", "–");
	}
}

FText FKodTreatyRegistry::RightName(uint8 Right)
{
	switch (Right)
	{
	case Transit: return LOCTEXT("RTransit", "Durchmarschrecht");
	case MilitaryAccess: return LOCTEXT("RMilitary", "Militärzugang");
	case TradingPost: return LOCTEXT("RTrading", "Handelsniederlassung");
	default: return LOCTEXT("RUnknown", "Recht");
	}
}

FText FKodTreatyRegistry::ClauseText(const FKodTrClause& Clause)
{
	switch (Clause.Kind)
	{
	case Trade: return FText::Format(LOCTEXT("CTrade", "Zollreduktion {0} %"), FText::AsNumber(Clause.Value));
	case Rights: return RightName(static_cast<uint8>(Clause.Value));
	case MembershipFee:
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return Clause.Value >= 1000
			? FText::Format(LOCTEXT("CFeeMio", "{0} Mio. / Jahr"), FText::AsNumber(static_cast<double>(Clause.Value) / 1000.0, &O))
			: FText::Format(LOCTEXT("CFeeTsd", "{0} Tsd. / Jahr"), FText::AsNumber(Clause.Value));
	}
	case Alliance: return LOCTEXT("CAlliance", "Beistand im Angriffsfall");
	case NonAggression: return LOCTEXT("CNonAggression", "Kein Angriff aufeinander");
	case CommonCurrency: return LOCTEXT("CCurrency", "Eine Währung für alle Parteien");
	case Arbitration: return LOCTEXT("CArbitration", "Streit vor ein Schiedsgericht");
	default: return FText::GetEmpty();
	}
}

int64 FKodTreatyRegistry::DefaultValue(uint8 Kind)
{
	switch (Kind)
	{
	case Trade: return 8;
	case Rights: return Transit;
	case MembershipFee: return 500;
	default: return 0;
	}
}

#undef LOCTEXT_NAMESPACE
