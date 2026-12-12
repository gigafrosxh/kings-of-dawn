#include "KodAiRegistry.h"

#include "Dom/JsonObject.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodAi"

namespace
{
	const TCHAR* const AiGoalKeys[] = {TEXT("solvency"), TEXT("trade_growth"), TEXT("development"), TEXT("recognition"), TEXT("security")};
	const TCHAR* const AiActionKeys[] = {TEXT("budget"), TEXT("reform"), TEXT("pay_arrears"), TEXT("respond"), TEXT("offer_relations"), TEXT("offer_trade"), TEXT("recognize")};

	template <typename T, int32 N>
	bool AiFromKey(const FString& Key, const TCHAR* const (&Keys)[N], T& Out)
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
	FText AiError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FRule { const TCHAR* Needle; FText Text; };
		const FRule Rules[] = {
			{TEXT("sandbox"), LOCTEXT("Sandbox", "Charakter und Entscheidungsbudget lassen sich nur im Sandkasten ändern.")},
			{TEXT("decision budget"), LOCTEXT("Budget", "Das Entscheidungsbudget liegt zwischen 1 und 8.")},
			{TEXT("months"), LOCTEXT("Months", "Es lassen sich 1 bis 1200 Monate auf einmal simulieren.")},
			{TEXT("diplomatic relations"), LOCTEXT("Relations", "Dafür sind diplomatische Beziehungen nötig.")},
			{TEXT("not open"), LOCTEXT("NotOpen", "Das Angebot ist nicht mehr offen.")},
			{TEXT("already open"), LOCTEXT("AlreadyOpen", "Dieses Angebot ist bereits offen.")},
			{TEXT("already"), LOCTEXT("Already", "Diese Vereinbarung besteht bereits.")},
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
		case 1: return LOCTEXT("Unauthorized", "Dieser Staat wird von der KI gesteuert oder ist nicht berechtigt.");
		case 2: return LOCTEXT("Unknown", "Staat oder Angebot wurde nicht gefunden.");
		case 3: return LOCTEXT("Invalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("Conflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("Failed", "Die Aktion ist fehlgeschlagen.");
		}
	}

	bool AiReadNumber(const FJsonObject& Object, const TCHAR* Key, double Min, double Max, double& Out)
	{
		return Object.TryGetNumberField(Key, Out) && FMath::IsFinite(Out) && Out >= Min && Out <= Max && Out == FMath::FloorToDouble(Out);
	}

	template <typename T>
	bool AiRead(const FJsonObject& Object, const TCHAR* Key, double Min, double Max, T& Out)
	{
		double Value = 0;
		if (!AiReadNumber(Object, Key, Min, Max, Value))
		{
			return false;
		}
		Out = static_cast<T>(Value);
		return true;
	}

	bool AiReadPeriod(const FJsonObject& Object, const TCHAR* Key, int32& Year, int32& Month)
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

	/** A period or null at the end of the calendar (year and month 0, #374). */
	bool AiReadNextPeriod(const FJsonObject& Object, const TCHAR* Key, int32& Year, int32& Month)
	{
		const TSharedPtr<FJsonValue> Value = Object.TryGetField(Key);
		if (Value.IsValid() && Value->IsNull())
		{
			Year = 0;
			Month = 0;
			return true;
		}
		return AiReadPeriod(Object, Key, Year, Month);
	}

	TArray<TSharedPtr<FJsonObject>> AiObjects(const FJsonObject& Root, const TCHAR* Key, bool& bOk)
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

	bool AiReadJson(KodAi* Handle, TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, FString& Out)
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

	constexpr double AiMaxMoney = 1.0e15;
}

FKodAiGoalInfo FKodAiView::TopGoal() const
{
	FKodAiGoalInfo Best;
	for (const FKodAiGoalInfo& Info : Goals)
	{
		if (Info.Priority > Best.Priority)
		{
			Best = Info;
		}
	}
	if (Best.Priority == 0 && Goals.Num() > 0)
	{
		Best = Goals[0];
	}
	return Best;
}

FKodAiRegistry::~FKodAiRegistry()
{
	kod_ai_destroy(Handle);
}

void FKodAiRegistry::Adopt(KodAi* NewHandle)
{
	if (NewHandle && NewHandle != Handle)
	{
		kod_ai_destroy(Handle);
		Handle = NewHandle;
		Message = FText::GetEmpty();
		Changed.Broadcast();
	}
}

bool FKodAiRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = AiError(Status != EKodStatus::Ok ? 3 : Code);
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodAiRegistry::Create(uint32 States, int32 Year, bool bSandbox, bool bPlayer)
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_ai_create(KOD_ABI_VERSION, States, bSandbox ? 1 : 0, Year, 1, bPlayer ? 1 : 0, &Handle)), 0);
}

bool FKodAiRegistry::CreateFixture()
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_ai_create_fixture(KOD_ABI_VERSION, &Handle)), 0);
}

FKodAiView FKodAiRegistry::View(uint32 Polity) const
{
	FKodAiView Out;
	if (!Handle)
	{
		Out.Error = LOCTEXT("Unavailable", "Das KI-Modul ist nicht verfügbar.");
		return Out;
	}
	FString Json;
	TSharedPtr<FJsonObject> Root;
	FString Mode;
	if (!AiReadJson(Handle, [this, Polity](uint8* Buf, size_t Cap, size_t* Len) { return kod_ai_view_json(Handle, Polity, Buf, Cap, Len); }, Json)
		|| !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root
		|| !AiReadPeriod(*Root, TEXT("period"), Out.Year, Out.Month)
		|| !AiReadNextPeriod(*Root, TEXT("next_decision"), Out.NextYear, Out.NextMonth)
		|| !Root->TryGetStringField(TEXT("mode"), Mode))
	{
		Out.Error = LOCTEXT("InvalidView", "Die KI-Ansicht konnte nicht gelesen werden.");
		return Out;
	}
	int32 FiscalMonth = 0;
	bool bOk = AiRead(*Root, TEXT("months"), 0, MAX_uint32, Out.Months)
		&& AiReadNextPeriod(*Root, TEXT("next_fiscal"), Out.NextFiscalYear, FiscalMonth);
	Out.bFiscalAhead = FiscalMonth != 0;
	Out.bSandbox = Mode == TEXT("sandbox");
	for (const TSharedPtr<FJsonObject>& A : AiObjects(*Root, TEXT("agents"), bOk))
	{
		FKodAiAgentInfo Info;
		FString Control, Goal;
		bOk &= AiRead(*A, TEXT("id"), 1, MAX_uint32, Info.Id) && A->TryGetStringField(TEXT("control"), Control)
			&& A->TryGetStringField(TEXT("goal"), Goal) && AiFromKey(Goal, AiGoalKeys, Info.Goal);
		Info.bAi = Control == TEXT("ai");
		Out.Agents.Add(Info);
	}
	if (Root->HasField(TEXT("polity")))
	{
		Out.bHasPolity = true;
		FString Control;
		const TSharedPtr<FJsonObject>* Traits = nullptr;
		const TSharedPtr<FJsonObject>* Budget = nullptr;
		bOk &= AiRead(*Root, TEXT("polity"), 1, MAX_uint32, Out.Polity) && Root->TryGetStringField(TEXT("control"), Control)
			&& AiRead(*Root, TEXT("decisions"), 1, 8, Out.Decisions)
			&& Root->TryGetObjectField(TEXT("traits"), Traits) && Root->TryGetObjectField(TEXT("budget"), Budget);
		Out.bAi = Control == TEXT("ai");
		if (bOk)
		{
			bOk &= AiRead(**Traits, TEXT("thrift"), 0, 100, Out.Thrift) && AiRead(**Traits, TEXT("openness"), 0, 100, Out.Openness)
				&& AiRead(**Traits, TEXT("ambition"), 0, 100, Out.Ambition);
			bOk &= AiRead(**Budget, TEXT("cash"), -AiMaxMoney, AiMaxMoney, Out.Cash) && AiRead(**Budget, TEXT("debt"), -AiMaxMoney, AiMaxMoney, Out.Debt)
				&& AiRead(**Budget, TEXT("arrears"), -AiMaxMoney, AiMaxMoney, Out.Arrears) && AiRead(**Budget, TEXT("output"), 0, AiMaxMoney, Out.Output)
				&& AiRead(**Budget, TEXT("growth_bp"), -100000, 100000, Out.GrowthBp) && AiRead(**Budget, TEXT("revenue"), -AiMaxMoney, AiMaxMoney, Out.Revenue)
				&& AiRead(**Budget, TEXT("spending"), -AiMaxMoney, AiMaxMoney, Out.Spending);
		}
		for (const TSharedPtr<FJsonObject>& G : AiObjects(*Root, TEXT("goals"), bOk))
		{
			FKodAiGoalInfo Info;
			FString Key;
			bOk &= G->TryGetStringField(TEXT("goal"), Key) && AiFromKey(Key, AiGoalKeys, Info.Goal) && AiRead(*G, TEXT("priority"), 0, 100, Info.Priority);
			Out.Goals.Add(Info);
		}
		const TSharedPtr<FJsonObject>* Plan = nullptr;
		if (Root->TryGetObjectField(TEXT("plan"), Plan))
		{
			Out.bHasPlan = true;
			const TSharedPtr<FJsonObject>* Spending = nullptr;
			bOk &= AiRead(**Plan, TEXT("year"), -5000, 5000, Out.PlanYear) && AiRead(**Plan, TEXT("borrowing"), 0, AiMaxMoney, Out.Borrowing)
				&& (*Plan)->TryGetObjectField(TEXT("spending"), Spending);
			if (bOk)
			{
				for (const TPair<FString, TSharedPtr<FJsonValue>>& Line : (*Spending)->Values)
				{
					Out.PlanTotal += static_cast<int64>(Line.Value->AsNumber());
				}
			}
		}
		for (const TSharedPtr<FJsonObject>& K : AiObjects(*Root, TEXT("knowledge"), bOk))
		{
			FKodAiObservation O;
			bOk &= AiRead(*K, TEXT("polity"), 1, MAX_uint32, O.Polity) && AiRead(*K, TEXT("opinion"), -100, 100, O.Opinion)
				&& K->TryGetBoolField(TEXT("relations"), O.bRelations) && K->TryGetBoolField(TEXT("recognized_by"), O.bRecognizedBy)
				&& K->TryGetBoolField(TEXT("trade_agreement"), O.bTradeAgreement) && AiRead(*K, TEXT("trade_factor"), 0, 65535, O.TradeFactor)
				&& AiRead(*K, TEXT("tension"), 0, 100, O.Tension);
			Out.Knowledge.Add(O);
		}
		for (const TSharedPtr<FJsonObject>& P : AiObjects(*Root, TEXT("offers"), bOk))
		{
			FKodAiOffer O;
			FString Kind;
			bOk &= AiRead(*P, TEXT("id"), 1, MAX_uint32, O.Id) && AiRead(*P, TEXT("from"), 1, MAX_uint32, O.From)
				&& AiRead(*P, TEXT("to"), 1, MAX_uint32, O.To) && P->TryGetStringField(TEXT("kind"), Kind)
				&& P->TryGetBoolField(TEXT("recognition"), O.bRecognition);
			O.bTrade = Kind == TEXT("trade");
			O.bRelations = Kind == TEXT("relations");
			bOk &= O.bTrade || O.bRelations || Kind == TEXT("recognition") || Kind == TEXT("other");
			for (const TSharedPtr<FJsonObject>& T : AiObjects(*P, TEXT("terms"), bOk))
			{
				FKodAiOfferTerm Term;
				FString Side;
				bOk &= T->TryGetStringField(TEXT("term"), Term.Term) && T->TryGetStringField(TEXT("side"), Side)
					&& AiRead(*T, TEXT("region"), 0, MAX_uint32, Term.Region);
				const bool bSided = Term.Term == TEXT("recognize") || Term.Term == TEXT("embassy") || Term.Term == TEXT("drop_claim");
				bOk &= bSided ? (Side == TEXT("proposer") || Side == TEXT("addressee"))
					: ((Term.Term == TEXT("relations") || Term.Term == TEXT("trade")) && Side.IsEmpty());
				Term.bProposer = Side == TEXT("proposer");
				O.Terms.Add(Term);
			}
			bOk &= !O.Terms.IsEmpty();
			Out.Offers.Add(O);
		}
	}
	for (const TSharedPtr<FJsonObject>& L : AiObjects(*Root, TEXT("log"), bOk))
	{
		FKodAiDecision D;
		FString Action, Goal, Outcome;
		bOk &= AiReadPeriod(*L, TEXT("period"), D.Year, D.Month) && AiRead(*L, TEXT("polity"), 1, MAX_uint32, D.Polity)
			&& L->TryGetStringField(TEXT("action"), Action) && AiFromKey(Action, AiActionKeys, D.Action)
			&& AiRead(*L, TEXT("target"), 0, MAX_uint32, D.Target) && L->TryGetBoolField(TEXT("flag"), D.bFlag)
			&& L->TryGetStringField(TEXT("goal"), Goal) && AiFromKey(Goal, AiGoalKeys, D.Goal)
			&& AiRead(*L, TEXT("priority"), 0, 100, D.Priority) && AiRead(*L, TEXT("fit"), 0, 100, D.Fit) && AiRead(*L, TEXT("cost"), 0, 100, D.Cost)
			&& AiRead(*L, TEXT("total"), -100, 100, D.Total) && L->TryGetStringField(TEXT("outcome"), Outcome)
			&& AiRead(*L, TEXT("error"), 0, 4, D.Error) && AiRead(*L, TEXT("commands"), 0, 255, D.Commands);
		D.bExecuted = Outcome == TEXT("executed");
		Out.Log.Add(D);
	}
	if (!bOk)
	{
		Out = FKodAiView();
		Out.Error = LOCTEXT("InvalidView", "Die KI-Ansicht konnte nicht gelesen werden.");
	}
	return Out;
}

bool FKodAiRegistry::AdvanceMonths(uint32 Months)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_ai_advance_months(Handle, Months, &Result)), Result);
}

bool FKodAiRegistry::SetControl(uint32 Polity, bool bAi)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_ai_set_control(Handle, Polity, bAi ? 0 : 1, &Result)), Result);
}

bool FKodAiRegistry::SetTraits(uint32 Polity, uint8 Thrift, uint8 Openness, uint8 Ambition)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_ai_set_traits(Handle, Polity, Thrift, Openness, Ambition, &Result)), Result);
}

bool FKodAiRegistry::SetDecisionBudget(uint32 Polity, uint8 Decisions)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_ai_set_decision_budget(Handle, Polity, Decisions, &Result)), Result);
}

bool FKodAiRegistry::Offer(uint32 Polity, uint32 To, bool bTrade)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_ai_offer(Handle, Polity, To, bTrade ? 1 : 0, &Result)), Result);
}

bool FKodAiRegistry::Respond(uint32 Polity, uint32 Proposal, bool bAccept)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_ai_respond(Handle, Polity, Proposal, bAccept ? 1 : 0, &Result)), Result);
}

bool FKodAiRegistry::ReplayCheck(bool& bOutEqual)
{
	uint8 Equal = 0;
	const EKodStatus Status = static_cast<EKodStatus>(kod_ai_replay_check(Handle, &Equal));
	bOutEqual = Equal == 1;
	if (Status != EKodStatus::Ok)
	{
		Message = AiError(3);
		return false;
	}
	Message = FText::GetEmpty();
	return true;
}

FText FKodAiRegistry::GoalName(EKodAiGoal Goal)
{
	switch (Goal)
	{
	case EKodAiGoal::Solvency: return LOCTEXT("GoalSolvency", "Haushaltsdisziplin");
	case EKodAiGoal::TradeGrowth: return LOCTEXT("GoalTrade", "Handelswachstum");
	case EKodAiGoal::Development: return LOCTEXT("GoalDevelopment", "Entwicklung");
	case EKodAiGoal::Recognition: return LOCTEXT("GoalRecognition", "Anerkennung");
	default: return LOCTEXT("GoalSecurity", "Sicherheit");
	}
}

FText FKodAiRegistry::ActionName(EKodAiAction Action)
{
	switch (Action)
	{
	case EKodAiAction::Budget: return LOCTEXT("ActBudget", "Haushalt beschlossen");
	case EKodAiAction::Reform: return LOCTEXT("ActReform", "Steuerreform");
	case EKodAiAction::PayArrears: return LOCTEXT("ActArrears", "Rückstände bezahlt");
	case EKodAiAction::Respond: return LOCTEXT("ActRespond", "Angebot beantwortet");
	case EKodAiAction::OfferRelations: return LOCTEXT("ActRelations", "Beziehungen angeboten");
	case EKodAiAction::OfferTrade: return LOCTEXT("ActTrade", "Handelsabkommen angeboten");
	default: return LOCTEXT("ActRecognize", "Anerkennung erteilt");
	}
}

FText FKodAiRegistry::PeriodText(int32 Year, int32 Month)
{
	static const TCHAR* Months[] = {TEXT("Januar"), TEXT("Februar"), TEXT("März"), TEXT("April"), TEXT("Mai"), TEXT("Juni"), TEXT("Juli"), TEXT("August"), TEXT("September"), TEXT("Oktober"), TEXT("November"), TEXT("Dezember")};
	if (Month < 1 || Month > 12)
	{
		return FText::GetEmpty();
	}
	return FText::FromString(FString::Printf(TEXT("%s %d"), Months[Month - 1], Year));
}

FText FKodAiRegistry::Reason(const FKodAiDecision& D)
{
	return FText::Format(LOCTEXT("Reason", "{0}: Priorität {1} × Eignung {2} % − Kosten {3} = {4}"),
		GoalName(D.Goal), FText::AsNumber(D.Priority), FText::AsNumber(D.Fit), FText::AsNumber(D.Cost), FText::AsNumber(D.Total));
}

FText FKodAiRegistry::DecisionLine(const FKodAiDecision& D)
{
	FText What = ActionName(D.Action);
	if (D.Action == EKodAiAction::Respond)
	{
		What = D.bFlag ? LOCTEXT("ActAccepted", "Angebot angenommen") : LOCTEXT("ActRejected", "Angebot abgelehnt");
	}
	else if (D.Action == EKodAiAction::Reform)
	{
		What = D.bFlag ? LOCTEXT("ActTaxUp", "Verbrauchsteuer erhöht") : LOCTEXT("ActTaxDown", "Verbrauchsteuer gesenkt");
	}
	const FText Target = D.Target != 0 ? FText::Format(LOCTEXT("Target", " · Staat {0}"), FText::AsNumber(D.Target)) : FText::GetEmpty();
	const FText Result = D.bExecuted ? FText::GetEmpty() : LOCTEXT("Failed2", " · abgelehnt");
	return FText::Format(LOCTEXT("Line", "{0} · {1}{2}{3}"), PeriodText(D.Year, D.Month), What, Target, Result);
}

#undef LOCTEXT_NAMESPACE
