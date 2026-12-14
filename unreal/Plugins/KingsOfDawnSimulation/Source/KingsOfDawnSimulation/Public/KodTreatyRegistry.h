#pragma once

#include "CoreMinimal.h"

struct KodTreaty;

/** A state that can be party to treaties. */
struct KINGSOFDAWNSIMULATION_API FKodTrParty
{
	uint32 Id = 0;
	FString Name;
	bool bOwn = false;
	/** Relation to the own country: opinion −100..100, trust 0..100. */
	int32 Opinion = 0;
	int32 Trust = 0;
};

/** A clause kind with its epoch rule. */
struct KINGSOFDAWNSIMULATION_API FKodTrKind
{
	uint8 Kind = 0;
	bool bAllowed = false;
	/** First year in realism (0 with bSince false: always). */
	bool bSince = false;
	int32 Since = 0;
	int64 Min = 0;
	int64 Max = 0;
};

/** A clause of a treaty. */
struct KINGSOFDAWNSIMULATION_API FKodTrClause
{
	uint8 Kind = 0;
	int64 Value = 0;
	/** 0: the whole treaty. */
	int32 Years = 0;
	bool bEnds = false;
	int32 Ends = 0;
	bool bEnded = false;
	bool bActive = false;
};

/** Answer of a party. */
struct KINGSOFDAWNSIMULATION_API FKodTrAnswer
{
	uint32 Party = 0;
	bool bApproved = false;
	int32 Year = 0;
};

/** Expected answer of a foreign party to a draft. */
struct KINGSOFDAWNSIMULATION_API FKodTrForecast
{
	uint32 Party = 0;
	int32 Standing = 0;
	bool bWilling = false;
};

/** A treaty. */
struct KINGSOFDAWNSIMULATION_API FKodTrTreaty
{
	uint32 Id = 0;
	FString Title;
	uint32 Proposer = 0;
	TArray<uint32> Parties;
	TArray<FKodTrClause> Clauses;
	/** Term in years, 0: indefinite. */
	int32 Years = 0;
	/** FKodTreatyRegistry::EStatus. */
	uint8 Status = 0;
	int32 Created = 0;
	bool bProposed = false;
	int32 Proposed = 0;
	bool bSince = false;
	int32 Since = 0;
	bool bUntil = false;
	int32 Until = 0;
	bool bEnded = false;
	int32 Ended = 0;
	/** Organization of an accession treaty, 0: none. */
	uint32 Organization = 0;
	TArray<FKodTrAnswer> Ratifications;
	/** Parties that have not answered. */
	TArray<uint32> Open;
	/** Ratifications still needed. */
	int32 Needed = 0;
	/** Party and the year its notice ends. */
	TArray<TPair<uint32, int32>> Leaving;
	TArray<FKodTrForecast> Forecast;

	const FKodTrClause* FindClause(uint8 Kind) const { return Clauses.FindByPredicate([Kind](const FKodTrClause& C) { return C.Kind == Kind; }); }
	bool Includes(uint32 Party) const { return Parties.Contains(Party); }
};

/** A member of an organization. */
struct KINGSOFDAWNSIMULATION_API FKodTrMember
{
	uint32 Party = 0;
	int32 Joined = 0;
	/** Fees paid so far, thousand. */
	int64 Paid = 0;
};

/** An international organization. */
struct KINGSOFDAWNSIMULATION_API FKodTrOrganization
{
	uint32 Id = 0;
	FString Name;
	uint8 Purpose = 0;
	/** Thousand per member and year. */
	int64 Fee = 0;
	/** Per mille of the members that must ratify an accession. */
	int32 Majority = 0;
	int32 Founded = 0;
	int32 Needed = 0;
	/** The own application is waiting for ratification. */
	bool bPending = false;
	TArray<FKodTrMember> Members;

	bool HasMember(uint32 Party) const { return Members.ContainsByPredicate([Party](const FKodTrMember& M) { return M.Party == Party; }); }
};

/** An alliance. */
struct KINGSOFDAWNSIMULATION_API FKodTrAlliance
{
	uint32 Id = 0;
	FString Name;
	uint32 Treaty = 0;
	TArray<uint32> Members;
	int32 Since = 0;
	bool bEnded = false;
	int32 Ended = 0;
};

/** A recorded breach. */
struct KINGSOFDAWNSIMULATION_API FKodTrBreach
{
	uint32 Treaty = 0;
	uint32 Party = 0;
	uint8 Kind = 0;
	int32 Year = 0;
	bool bArbitrated = false;
	/** Thousand. */
	int64 Compensation = 0;
};

/** Snapshot of the treaty registry. */
struct KINGSOFDAWNSIMULATION_API FKodTreatyView
{
	int32 Year = 0;
	uint8 Mode = 0;
	uint32 Own = 0;
	int32 OrganizationSince = 0;
	int32 CurrencySince = 0;
	int32 ArbitrationSince = 0;
	int32 NoticeYears = 0;
	int32 ProposalYears = 0;
	int32 Accept = 0;
	/** Thousand, summed over all years. */
	int64 FeesPaid = 0;
	int64 CompensationPaid = 0;
	int64 CompensationReceived = 0;
	bool bOrganizationsAllowed = false;
	int32 InForce = 0;
	int32 Pending = 0;
	int32 Awaiting = 0;
	int32 Drafts = 0;
	int32 Alliances = 0;
	int32 Memberships = 0;
	int32 Partners = 0;
	/** Thousand per year. */
	int64 Fees = 0;
	int32 Breaches = 0;
	TArray<FKodTrParty> Parties;
	TArray<FKodTrKind> Kinds;
	TArray<FKodTrTreaty> Treaties;
	TArray<FKodTrOrganization> Organizations;
	TArray<FKodTrAlliance> AllianceList;
	TArray<FKodTrBreach> BreachList;
	TArray<FString> Log;
	int32 Errors = 0;
	FText Error;

	const FKodTrTreaty* FindTreaty(uint32 Id) const { return Treaties.FindByPredicate([Id](const FKodTrTreaty& T) { return T.Id == Id; }); }
	const FKodTrTreaty* FindTitle(const FString& Title) const { return Treaties.FindByPredicate([&Title](const FKodTrTreaty& T) { return T.Title == Title; }); }
	const FKodTrOrganization* FindOrganization(uint32 Id) const { return Organizations.FindByPredicate([Id](const FKodTrOrganization& O) { return O.Id == Id; }); }
	const FKodTrAlliance* FindAlliance(uint32 Id) const { return AllianceList.FindByPredicate([Id](const FKodTrAlliance& A) { return A.Id == Id; }); }
	const FKodTrParty* FindParty(uint32 Id) const { return Parties.FindByPredicate([Id](const FKodTrParty& P) { return P.Id == Id; }); }
	const FKodTrKind* FindKind(uint8 Kind) const { return Kinds.FindByPredicate([Kind](const FKodTrKind& K) { return K.Kind == Kind; }); }
	FString PartyName(uint32 Id) const;
	/** "Beispielland / Westbund". */
	FString PartyNames(const TArray<uint32>& Ids) const;
	FString TreatyTitle(uint32 Id) const;
};

/**
 * F-28 treaties, alliances and international organizations (#38). Treaties,
 * clauses, ratification, withdrawal, breaches, alliances, organizations and
 * relations live in Rust (kod-treaty); this registry only forwards commands
 * of the own country and parses the JSON view. It starts with the fictional
 * example world in the game year, simulates one year per game year and
 * travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodTreatyRegistry
{
public:
	enum EKind : uint8 { Trade = 0, Alliance, NonAggression, Rights, MembershipFee, CommonCurrency, Arbitration, KindCount };
	enum EStatus : uint8 { Draft = 0, Ratifying, InForce, Expired, Terminated, Broken, Rejected };
	enum EPurpose : uint8 { General = 0, TradeUnion, Defence, Currency, Court, PurposeCount };
	enum ERight : uint8 { Transit = 0, MilitaryAccess, TradingPost, RightCount };

	FKodTreatyRegistry() = default;
	~FKodTreatyRegistry();
	FKodTreatyRegistry(const FKodTreatyRegistry&) = delete;
	FKodTreatyRegistry& operator=(const FKodTreatyRegistry&) = delete;

	/** Example world in `Year` (six years of history played). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodTreatyView View() const;

	bool SetMode(uint8 Mode);
	/** Drafts a treaty of the own country; returns its id (0: rejected). */
	uint32 DraftTreaty(const FString& Title, const TArray<uint32>& Parties, int32 Years);
	bool SetTitle(uint32 Treaty, const FString& Title);
	bool AddClause(uint32 Treaty, uint8 Kind, int64 Value, int32 Years);
	bool SetClause(uint32 Treaty, int32 Index, int64 Value, int32 Years);
	bool RemoveClause(uint32 Treaty, int32 Index);
	bool Invite(uint32 Treaty, uint32 Party);
	bool SetTerm(uint32 Treaty, int32 Years);
	bool Discard(uint32 Treaty);
	/** Proposes a draft: the foreign parties answer at once. */
	bool Propose(uint32 Treaty);
	/** The own country ratifies or refuses. */
	bool Ratify(uint32 Treaty, bool bApprove);
	/** The own country gives notice. */
	bool Withdraw(uint32 Treaty);
	/** `Party` breaks a treaty in force (recorded). */
	bool Breach(uint32 Treaty, uint32 Party);
	/** The own country founds an organization; returns its id (0: rejected). */
	uint32 FoundOrganization(const FString& Name, uint8 Purpose, int64 Fee, int32 Majority);
	/** The own country applies; returns the accession treaty (0: rejected). */
	uint32 ApplyMembership(uint32 Organization);
	bool LeaveOrganization(uint32 Organization);
	/** Sandbox: relation between two states. */
	bool SetRelation(uint32 A, uint32 B, int32 Opinion, int32 Trust);
	/** Simulates the next year now (the game clock calls SyncToYear instead). */
	bool AdvanceYear();

	/**
	 * Follows the game clock: every new game year is one simulated year (at
	 * most 200 steps, larger jumps only move the year). An earlier year or a
	 * pending reset (new game, old save) starts the example world again.
	 */
	bool SyncToYear(int32 Year);
	void Reset() { bReseed = true; }

	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText KindName(uint8 Kind);
	static FText StatusName(uint8 Status);
	static FText PurposeName(uint8 Purpose);
	static FText RightName(uint8 Right);
	/** "Zollreduktion 8 %", "Durchmarschrecht", "1,2 Mio. / Jahr". */
	static FText ClauseText(const FKodTrClause& Clause);
	/** Value a new clause starts with. */
	static int64 DefaultValue(uint8 Kind);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodTreaty* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
