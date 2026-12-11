#include "KodDiplomacyRegistry.h"

#include "Dom/JsonObject.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodDiplomacy"

namespace
{
	const TCHAR* const StatusKeys[] = {TEXT("no_relations"), TEXT("hostile"), TEXT("crisis"), TEXT("tense"), TEXT("neutral"), TEXT("cordial"), TEXT("friendly")};
	const TCHAR* const InterestKeys[] = {TEXT("none"), TEXT("low"), TEXT("medium"), TEXT("high")};
	const TCHAR* const BlockKeys[] = {TEXT(""), TEXT("no_relations"), TEXT("not_recognized"), TEXT("crisis"), TEXT("hostile")};
	const TCHAR* const ProposalKeys[] = {TEXT("open"), TEXT("accepted"), TEXT("rejected"), TEXT("withdrawn"), TEXT("countered"), TEXT("expired")};
	const TCHAR* const TermKeys[] = {TEXT("recognize"), TEXT("relations"), TEXT("embassy"), TEXT("trade"), TEXT("drop_claim")};
	const TCHAR* const SideKeys[] = {TEXT("proposer"), TEXT("addressee")};

	template <typename T, int32 N>
	bool DipFromKey(const FString& Key, const TCHAR* const (&Keys)[N], T& Out)
	{
		for (int32 Index = 0; Index < N; ++Index)
		{
			if (Key == Keys[Index])
			{
				Out = static_cast<T>(Index);
				return true;
			}
		}
		return false;
	}

	/** German text for a rejected command (Rust message mapped, otherwise by code). */
	FText DiplomacyError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FRule { const TCHAR* Needle; FText Text; };
		const FRule Rules[] = {
			{TEXT("permanent embassies"), LOCTEXT("Epoch", "Ständige Botschaften gibt es in dieser Epoche noch nicht.")},
			{TEXT("mutual recognition"), LOCTEXT("Mutual", "Ein Vertrag setzt die gegenseitige Anerkennung voraus.")},
			{TEXT("during a crisis"), LOCTEXT("Crisis", "Während einer diplomatischen Krise sind keine Verträge möglich.")},
			{TEXT("hostile relations"), LOCTEXT("Hostile", "Mit einem feindlich gesinnten Staat sind keine Verträge möglich.")},
			{TEXT("diplomatic relations"), LOCTEXT("Relations", "Dafür sind diplomatische Beziehungen nötig.")},
			{TEXT("does not recognize"), LOCTEXT("Recognition", "Der Gaststaat erkennt den entsendenden Staat nicht an.")},
			{TEXT("no accreditation"), LOCTEXT("Accreditation", "Für eine Botschaft muss zuerst eine Akkreditierung vereinbart werden.")},
			{TEXT("itself"), LOCTEXT("Self", "Ein Staat kann nicht mit sich selbst verhandeln.")},
			{TEXT("not open"), LOCTEXT("NotOpen", "Das Angebot ist nicht mehr offen.")},
			{TEXT("unchanged"), LOCTEXT("Unchanged", "Die Anerkennung ist bereits so gesetzt.")},
			{TEXT("already contested"), LOCTEXT("Contested", "Für diese Region ist bereits ein Gebietsanspruch erhoben.")},
			{TEXT("embassy already open"), LOCTEXT("EmbassyOpen", "Diese Botschaft ist bereits eröffnet.")},
			{TEXT("already open"), LOCTEXT("AlreadyOpen", "Dieses Angebot ist bereits offen.")},
			{TEXT("already"), LOCTEXT("Already", "Diese Vereinbarung besteht bereits.")},
			{TEXT("no such claim"), LOCTEXT("NoClaim", "Dieser Gebietsanspruch besteht nicht.")},
			{TEXT("terms"), LOCTEXT("Terms", "Ein Angebot braucht 1 bis 8 Bedingungen.")},
			{TEXT("duplicate term"), LOCTEXT("Duplicate", "Jede Bedingung darf nur einmal vorkommen.")},
			{TEXT("open month"), LOCTEXT("Period", "Nur der aktuell offene Monat kann abgeschlossen werden.")},
		};
		for (const FRule& Rule : Rules)
		{
			if (Rust.Contains(Rule.Needle))
			{
				return Rule.Text;
			}
		}
		switch (Code)
		{
		case 1: return LOCTEXT("Unauthorized", "Dazu ist dieser Staat nicht berechtigt.");
		case 2: return LOCTEXT("Unknown", "Das Angebot oder die Botschaft wurde nicht gefunden.");
		case 3: return LOCTEXT("Invalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("Conflict", "Die Aktion widerspricht dem aktuellen diplomatischen Zustand.");
		default: return LOCTEXT("Failed", "Die diplomatische Aktion ist fehlgeschlagen.");
		}
	}

	bool DipReadNumber(const FJsonObject& Object, const TCHAR* Key, double Min, double Max, double& Out)
	{
		return Object.TryGetNumberField(Key, Out) && FMath::IsFinite(Out) && Out >= Min && Out <= Max && Out == FMath::FloorToDouble(Out);
	}

	bool DipReadU32(const FJsonObject& Object, const TCHAR* Key, uint32& Out)
	{
		double Value = 0;
		if (!DipReadNumber(Object, Key, 0, MAX_uint32, Value))
		{
			return false;
		}
		Out = static_cast<uint32>(Value);
		return true;
	}

	bool DipReadU8(const FJsonObject& Object, const TCHAR* Key, uint8& Out)
	{
		double Value = 0;
		if (!DipReadNumber(Object, Key, 0, MAX_uint8, Value))
		{
			return false;
		}
		Out = static_cast<uint8>(Value);
		return true;
	}

	bool DipReadPeriod(const FJsonObject& Object, const TCHAR* Key, int32& Year, int32& Month)
	{
		const TArray<TSharedPtr<FJsonValue>>* Values = nullptr;
		if (!Object.TryGetArrayField(Key, Values) || Values->Num() != 2)
		{
			return false;
		}
		Year = static_cast<int32>((*Values)[0]->AsNumber());
		Month = static_cast<int32>((*Values)[1]->AsNumber());
		return Month >= 1 && Month <= 12;
	}

	TArray<TSharedPtr<FJsonObject>> DipObjects(const FJsonObject& Root, const TCHAR* Key, bool& bOk)
	{
		TArray<TSharedPtr<FJsonObject>> Out;
		const TArray<TSharedPtr<FJsonValue>>* Values = nullptr;
		if (!Root.TryGetArrayField(Key, Values))
		{
			bOk = false;
			return Out;
		}
		for (const TSharedPtr<FJsonValue>& Value : *Values)
		{
			const TSharedPtr<FJsonObject> Object = Value.IsValid() ? Value->AsObject() : nullptr;
			if (!Object)
			{
				bOk = false;
				continue;
			}
			Out.Add(Object);
		}
		return Out;
	}

	/** Reads an embassy object or null. */
	bool DipReadEmbassy(const FJsonObject& Object, const TCHAR* Key, FKodEmbassyInfo& Out)
	{
		const TSharedPtr<FJsonValue> Value = Object.TryGetField(Key);
		if (!Value.IsValid())
		{
			return false;
		}
		if (Value->IsNull())
		{
			return true;
		}
		const TSharedPtr<FJsonObject> Embassy = Value->AsObject();
		Out.bOpen = true;
		return Embassy && DipReadU32(*Embassy, TEXT("envoy"), Out.Envoy) && DipReadPeriod(*Embassy, TEXT("since"), Out.SinceYear, Out.SinceMonth);
	}

	/** Reads a claim object or null. */
	bool DipReadClaim(const FJsonObject& Object, const TCHAR* Key, FKodClaimInfo& Out)
	{
		const TSharedPtr<FJsonValue> Value = Object.TryGetField(Key);
		if (!Value.IsValid())
		{
			return false;
		}
		if (Value->IsNull())
		{
			return true;
		}
		const TSharedPtr<FJsonObject> Claim = Value->AsObject();
		const TArray<TSharedPtr<FJsonValue>>* Regions = nullptr;
		if (!Claim || !DipReadU8(*Claim, TEXT("tension"), Out.Tension) || !Claim->TryGetArrayField(TEXT("regions"), Regions))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& Region : *Regions)
		{
			Out.Regions.Add(static_cast<uint32>(Region->AsNumber()));
		}
		return true;
	}

	bool DipReadJson(KodDiplomacy* Handle, TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, FString& Out)
	{
		size_t Length = 0;
		if (!Handle || Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		TArray<uint8> Bytes;
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		if (Call(Bytes.GetData(), Length, &Length) != KOD_STATUS_OK)
		{
			return false;
		}
		const FUTF8ToTCHAR Converted(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), static_cast<int32>(Length));
		Out = FString(Converted.Length(), Converted.Get());
		return true;
	}
}

FKodDiplomacyRegistry::~FKodDiplomacyRegistry()
{
	kod_diplomacy_destroy(Handle);
}

bool FKodDiplomacyRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = DiplomacyError(Status != EKodStatus::Ok ? 3 : Code);
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodDiplomacyRegistry::Create(int32 Year, bool bSandbox)
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_diplomacy_create(KOD_ABI_VERSION, bSandbox ? 1 : 0, Year, 1, &Handle)), 0);
}

bool FKodDiplomacyRegistry::CreateFixture()
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_diplomacy_create_fixture(KOD_ABI_VERSION, &Handle)), 0);
}

FKodDiplomacyView FKodDiplomacyRegistry::View(uint32 Polity) const
{
	FKodDiplomacyView Out;
	if (!Handle)
	{
		Out.Error = LOCTEXT("Unavailable", "Das Diplomatiemodul ist nicht verfügbar.");
		return Out;
	}
	FString Json;
	TSharedPtr<FJsonObject> Root;
	if (!DipReadJson(Handle, [this, Polity](uint8* Buf, size_t Cap, size_t* Len) { return kod_diplomacy_view_json(Handle, Polity, Buf, Cap, Len); }, Json)
		|| !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root
		|| !DipReadPeriod(*Root, TEXT("period"), Out.Year, Out.Month))
	{
		Out.Error = LOCTEXT("InvalidView", "Die Diplomatieansicht konnte nicht gelesen werden.");
		return Out;
	}
	FString Mode;
	double EmbassyYear = 0;
	bool bOk = Root->TryGetStringField(TEXT("mode"), Mode)
		&& Root->TryGetBoolField(TEXT("embassies_available"), Out.bEmbassiesAvailable)
		&& DipReadNumber(*Root, TEXT("embassy_year"), -10000, 10000, EmbassyYear)
		&& DipReadU32(*Root, TEXT("polity"), Out.Polity);
	Out.bSandbox = Mode == TEXT("sandbox");
	Out.EmbassyYear = static_cast<int32>(EmbassyYear);
	for (const TSharedPtr<FJsonObject>& Object : DipObjects(*Root, TEXT("partners"), bOk))
	{
		FKodDiplomacyPartner P;
		double Opinion = 0;
		FString Status, Interest, Block;
		bOk &= DipReadU32(*Object, TEXT("partner"), P.Partner)
			&& DipReadNumber(*Object, TEXT("opinion"), -100, 100, Opinion)
			&& DipReadU8(*Object, TEXT("trust"), P.Trust)
			&& Object->TryGetBoolField(TEXT("relations"), P.bRelations)
			&& Object->TryGetBoolField(TEXT("trade_agreement"), P.bTradeAgreement)
			&& Object->TryGetStringField(TEXT("status"), Status) && DipFromKey(Status, StatusKeys, P.Status)
			&& DipReadU32(*Object, TEXT("trade_factor"), P.TradeFactor)
			&& Object->TryGetStringField(TEXT("trade_interest"), Interest) && DipFromKey(Interest, InterestKeys, P.TradeInterest)
			&& Object->TryGetStringField(TEXT("treaty_block"), Block) && DipFromKey(Block, BlockKeys, P.TreatyBlock)
			&& Object->TryGetBoolField(TEXT("recognizes"), P.bRecognizes)
			&& Object->TryGetBoolField(TEXT("recognized_by"), P.bRecognizedBy)
			&& Object->TryGetBoolField(TEXT("accredited_out"), P.bAccreditedOut)
			&& Object->TryGetBoolField(TEXT("accredited_in"), P.bAccreditedIn)
			&& DipReadU8(*Object, TEXT("tension"), P.Tension)
			&& DipReadEmbassy(*Object, TEXT("embassy_out"), P.EmbassyOut)
			&& DipReadEmbassy(*Object, TEXT("embassy_in"), P.EmbassyIn)
			&& DipReadClaim(*Object, TEXT("claim_out"), P.ClaimOut)
			&& DipReadClaim(*Object, TEXT("claim_in"), P.ClaimIn);
		P.Opinion = static_cast<int32>(Opinion);
		Out.Partners.Add(MoveTemp(P));
	}
	for (const TSharedPtr<FJsonObject>& Object : DipObjects(*Root, TEXT("proposals"), bOk))
	{
		FKodDiplomacyProposal P;
		FString Status;
		bOk &= DipReadU32(*Object, TEXT("id"), P.Id)
			&& DipReadU32(*Object, TEXT("from"), P.From)
			&& DipReadU32(*Object, TEXT("to"), P.To)
			&& DipReadU32(*Object, TEXT("negotiation"), P.Negotiation)
			&& DipReadU32(*Object, TEXT("counters"), P.Counters)
			&& DipReadPeriod(*Object, TEXT("created"), P.CreatedYear, P.CreatedMonth)
			&& Object->TryGetStringField(TEXT("status"), Status) && DipFromKey(Status, ProposalKeys, P.Status)
			&& Object->TryGetBoolField(TEXT("demand"), P.bDemand);
		for (const TSharedPtr<FJsonObject>& TermObject : DipObjects(*Object, TEXT("terms"), bOk))
		{
			FKodDiplomacyTerm Term;
			FString Kind, Side;
			bOk &= TermObject->TryGetStringField(TEXT("kind"), Kind) && DipFromKey(Kind, TermKeys, Term.Kind);
			if (TermObject->TryGetStringField(TEXT("side"), Side))
			{
				bOk &= DipFromKey(Side, SideKeys, Term.Side);
			}
			if (Term.Kind == EKodTermKind::DropClaim)
			{
				bOk &= DipReadU32(*TermObject, TEXT("region"), Term.Region);
			}
			P.Terms.Add(Term);
		}
		Out.Proposals.Add(MoveTemp(P));
	}
	if (!bOk)
	{
		Out = FKodDiplomacyView();
		Out.Error = LOCTEXT("IncompleteView", "Die Diplomatiedaten sind unvollständig.");
	}
	return Out;
}

bool FKodDiplomacyRegistry::SetRecognition(uint32 By, uint32 Target, bool bRecognized)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_set_recognition(Handle, By, Target, bRecognized ? 1 : 0, &Result)), Result);
}

bool FKodDiplomacyRegistry::SeverRelations(uint32 By, uint32 Partner)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_sever_relations(Handle, By, Partner, &Result)), Result);
}

bool FKodDiplomacyRegistry::OpenEmbassy(uint32 By, uint32 Host, uint32 Envoy)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_open_embassy(Handle, By, Host, Envoy, &Result)), Result);
}

bool FKodDiplomacyRegistry::CloseEmbassy(uint32 By, uint32 Sender, uint32 Host)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_close_embassy(Handle, By, Sender, Host, &Result)), Result);
}

bool FKodDiplomacyRegistry::RaiseDispute(uint32 By, uint32 Against, uint32 Region)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_raise_dispute(Handle, By, Against, Region, &Result)), Result);
}

bool FKodDiplomacyRegistry::Propose(uint32 By, uint32 To, const TArray<FKodDiplomacyTerm>& Terms, uint32 Counters, uint32* OutId)
{
	TArray<uint8> Kinds, Sides;
	TArray<uint32> Regions;
	for (const FKodDiplomacyTerm& Term : Terms)
	{
		Kinds.Add(static_cast<uint8>(Term.Kind));
		Sides.Add(static_cast<uint8>(Term.Side));
		Regions.Add(Term.Region);
	}
	uint32 Id = 0, Result = 0;
	const bool bOk = Finish(static_cast<EKodStatus>(kod_diplomacy_propose(Handle, By, To, Kinds.GetData(), Sides.GetData(), Regions.GetData(),
		static_cast<size_t>(Terms.Num()), Counters, &Id, &Result)), Result);
	if (bOk && OutId)
	{
		*OutId = Id;
	}
	return bOk;
}

bool FKodDiplomacyRegistry::Respond(uint32 By, uint32 Proposal, bool bAccept)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_respond(Handle, By, Proposal, bAccept ? 1 : 0, &Result)), Result);
}

bool FKodDiplomacyRegistry::Withdraw(uint32 By, uint32 Proposal)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_withdraw(Handle, By, Proposal, &Result)), Result);
}

bool FKodDiplomacyRegistry::AdvanceMonth(const FKodDiplomacyView& OpenPeriod)
{
	if (OpenPeriod.Month < 1 || OpenPeriod.Month > 12)
	{
		Message = LOCTEXT("NoPeriod", "Kein offener Monat.");
		return false;
	}
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_diplomacy_advance_month(Handle, OpenPeriod.Year, static_cast<uint8>(OpenPeriod.Month), &Result)), Result);
}

FText FKodDiplomacyRegistry::StatusName(EKodDiplomaticStatus Status)
{
	switch (Status)
	{
	case EKodDiplomaticStatus::NoRelations: return LOCTEXT("StNone", "Keine Beziehungen");
	case EKodDiplomaticStatus::Hostile: return LOCTEXT("StHostile", "Feindlich");
	case EKodDiplomaticStatus::Crisis: return LOCTEXT("StCrisis", "Krise");
	case EKodDiplomaticStatus::Tense: return LOCTEXT("StTense", "Angespannt");
	case EKodDiplomaticStatus::Neutral: return LOCTEXT("StNeutral", "Neutral");
	case EKodDiplomaticStatus::Cordial: return LOCTEXT("StCordial", "Freundlich");
	default: return LOCTEXT("StFriendly", "Sehr freundlich");
	}
}

FText FKodDiplomacyRegistry::InterestName(EKodTradeInterest Interest)
{
	switch (Interest)
	{
	case EKodTradeInterest::None: return LOCTEXT("InNone", "Embargo");
	case EKodTradeInterest::Low: return LOCTEXT("InLow", "Niedrig");
	case EKodTradeInterest::Medium: return LOCTEXT("InMedium", "Mittel");
	default: return LOCTEXT("InHigh", "Hoch");
	}
}

FText FKodDiplomacyRegistry::BlockName(EKodTreatyBlock Block)
{
	switch (Block)
	{
	case EKodTreatyBlock::None: return LOCTEXT("BlNone", "Möglich");
	case EKodTreatyBlock::NoRelations: return LOCTEXT("BlRelations", "Keine Beziehungen");
	case EKodTreatyBlock::NotRecognized: return LOCTEXT("BlRecognition", "Keine gegenseitige Anerkennung");
	case EKodTreatyBlock::Crisis: return LOCTEXT("BlCrisis", "Diplomatische Krise");
	default: return LOCTEXT("BlHostile", "Feindliche Beziehungen");
	}
}

FText FKodDiplomacyRegistry::ProposalStatusName(EKodProposalStatus Status)
{
	switch (Status)
	{
	case EKodProposalStatus::Open: return LOCTEXT("PrOpen", "Offen");
	case EKodProposalStatus::Accepted: return LOCTEXT("PrAccepted", "Angenommen");
	case EKodProposalStatus::Rejected: return LOCTEXT("PrRejected", "Abgelehnt");
	case EKodProposalStatus::Withdrawn: return LOCTEXT("PrWithdrawn", "Zurückgezogen");
	case EKodProposalStatus::Countered: return LOCTEXT("PrCountered", "Gegenangebot erhalten");
	default: return LOCTEXT("PrExpired", "Abgelaufen");
	}
}

FText FKodDiplomacyRegistry::TermText(const FKodDiplomacyTerm& Term, uint32 From, uint32 To)
{
	const uint32 Actor = Term.Side == EKodTermSide::Proposer ? From : To;
	const uint32 Other = Term.Side == EKodTermSide::Proposer ? To : From;
	switch (Term.Kind)
	{
	case EKodTermKind::Recognize: return FText::Format(LOCTEXT("TermRecognize", "Staat {0} erkennt Staat {1} an"), Actor, Other);
	case EKodTermKind::Relations: return LOCTEXT("TermRelations", "Diplomatische Beziehungen aufnehmen");
	case EKodTermKind::Embassy: return FText::Format(LOCTEXT("TermEmbassy", "Staat {1} akkreditiert eine Botschaft von Staat {0}"), Actor, Other);
	case EKodTermKind::Trade: return LOCTEXT("TermTrade", "Handelsabkommen");
	default: return FText::Format(LOCTEXT("TermDropClaim", "Staat {0} verzichtet auf Region {1}"), Actor, FText::FromString(FString::Printf(TEXT("%u"), Term.Region)));
	}
}

#undef LOCTEXT_NAMESPACE
