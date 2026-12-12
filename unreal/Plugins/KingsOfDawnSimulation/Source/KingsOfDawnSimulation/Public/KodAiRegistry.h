#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodAi;

// Tags and keys from kod_ffi.h (kod_ai_*).
enum class EKodAiGoal : uint8 { Solvency, TradeGrowth, Development, Recognition, Security };
enum class EKodAiAction : uint8 { Budget, Reform, PayArrears, Respond, OfferRelations, OfferTrade, Recognize };

struct FKodAiGoalInfo
{
	EKodAiGoal Goal = EKodAiGoal::Solvency;
	uint8 Priority = 0;
};

/** One logged decision with its reason (utility = priority × fit / 100 − cost). */
struct FKodAiDecision
{
	int32 Year = 0;
	int32 Month = 0;
	uint32 Polity = 0;
	EKodAiAction Action = EKodAiAction::Budget;
	uint32 Target = 0;
	bool bFlag = false;
	EKodAiGoal Goal = EKodAiGoal::Solvency;
	uint8 Priority = 0;
	uint8 Fit = 0;
	uint8 Cost = 0;
	int32 Total = 0;
	bool bExecuted = false;
	uint32 Error = 0;
	uint32 Commands = 0;
};

/** What the agent knows about a contact. */
struct FKodAiObservation
{
	uint32 Polity = 0;
	int32 Opinion = 0;
	bool bRelations = false;
	bool bRecognizedBy = false;
	bool bTradeAgreement = false;
	uint32 TradeFactor = 0;
	uint32 Tension = 0;
};

/** One binding term of an offer (#370). */
struct FKodAiOfferTerm
{
	/** relations, trade, recognize, embassy or drop_claim. */
	FString Term;
	/** The proposer is the side acting (recognizing, sending, waiving). */
	bool bProposer = false;
	/** Contested region of a claim waiver (0 otherwise). */
	uint32 Region = 0;
};

struct FKodAiOffer
{
	uint32 Id = 0;
	uint32 From = 0;
	uint32 To = 0;
	bool bTrade = false;
	/** The offer also asks for recognition (#329). */
	bool bRecognition = false;
	/** The offer establishes relations (else, without trade, it asks for recognition, #331, or only for accreditations or claim waivers, #355). */
	bool bRelations = false;
	/** All terms in order, shown before the offer is answered (#370). */
	TArray<FKodAiOfferTerm> Terms;
};

struct FKodAiAgentInfo
{
	uint32 Id = 0;
	bool bAi = true;
	EKodAiGoal Goal = EKodAiGoal::Solvency;
};

/** Snapshot of the AI world for one polity. */
struct FKodAiView
{
	FText Error;
	bool bSandbox = false;
	int32 Year = 0;
	int32 Month = 0;
	uint32 Months = 0;
	/** Next decision month; 0 at the end of the calendar (#374). */
	int32 NextYear = 0;
	int32 NextMonth = 0;
	/** Year of the next budget, if one lies ahead (#374). */
	int32 NextFiscalYear = 0;
	/** A budget lies ahead; false at the end of the calendar (#374). */
	bool bFiscalAhead = false;
	TArray<FKodAiAgentInfo> Agents;

	bool bHasPolity = false;
	uint32 Polity = 0;
	bool bAi = true;
	uint8 Thrift = 0;
	uint8 Openness = 0;
	uint8 Ambition = 0;
	uint8 Decisions = 0;
	TArray<FKodAiGoalInfo> Goals;
	int64 Cash = 0;
	int64 Debt = 0;
	int64 Arrears = 0;
	int64 Output = 0;
	int32 GrowthBp = 0;
	int64 Revenue = 0;
	int64 Spending = 0;
	bool bHasPlan = false;
	int32 PlanYear = 0;
	int64 PlanTotal = 0;
	int64 Borrowing = 0;
	TArray<FKodAiObservation> Knowledge;
	TArray<FKodAiOffer> Offers;
	TArray<FKodAiDecision> Log;

	/** Goal with the highest priority (first on ties). */
	FKodAiGoalInfo TopGoal() const;
};

/** Owns the Rust AI world (F-35) and forwards its commands. */
class KINGSOFDAWNSIMULATION_API FKodAiRegistry
{
public:
	FKodAiRegistry() = default;
	~FKodAiRegistry();
	FKodAiRegistry(const FKodAiRegistry&) = delete;
	FKodAiRegistry& operator=(const FKodAiRegistry&) = delete;

	/** World of `States` test polities; polity 1 player-controlled when `bPlayer`. */
	bool Create(uint32 States, int32 Year, bool bSandbox = false, bool bPlayer = false);
	/** Seed fixture: 20 AI states, realism, January 1936. */
	bool CreateFixture();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for read-only use by other registries (F-38 statistics sample the world). */
	KodAi* GetHandle() const { return Handle; }
	FKodAiView View(uint32 Polity) const;

	bool AdvanceMonths(uint32 Months);
	bool SetControl(uint32 Polity, bool bAi);
	bool SetTraits(uint32 Polity, uint8 Thrift, uint8 Openness, uint8 Ambition);
	bool SetDecisionBudget(uint32 Polity, uint8 Decisions);
	/** Player offer: relations and mutual recognition, or a trade agreement. */
	bool Offer(uint32 Polity, uint32 To, bool bTrade);
	bool Respond(uint32 Polity, uint32 Proposal, bool bAccept);
	/** Reruns all commands from the start world; true if the result is identical. */
	bool ReplayCheck(bool& bOutEqual);

	static FText GoalName(EKodAiGoal Goal);
	static FText ActionName(EKodAiAction Action);
	/** "Februar 1936"-style month text. */
	static FText PeriodText(int32 Year, int32 Month);
	/** Reason line of a decision: goal, priority × fit − cost = total. */
	static FText Reason(const FKodAiDecision& Decision);
	/** Short line of a decision: month, action, target, result. */
	static FText DecisionLine(const FKodAiDecision& Decision);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	friend class FKodGameRegistry;
	/** Takes ownership of a new handle (F-39 new game, load). */
	void Adopt(KodAi* NewHandle);
	// Code by reference: read only after the FFI call in the same argument
	// list wrote it (see FKodNetworkRegistry, #244).
	bool Finish(EKodStatus Status, const uint32& Code);
	KodAi* Handle = nullptr;
	FText Message;
	FChanged Changed;
};
