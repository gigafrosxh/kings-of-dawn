// Copyright Kings of Dawn contributors.
#pragma once

#include "CoreMinimal.h"

struct KodElections;

/** Electoral law (F-11, #21). */
struct KINGSOFDAWNSIMULATION_API FKodElectoralLaw
{
	/** 0 D'Hondt, 1 Sainte-Laguë, 2 plurality. */
	uint8 System = 0;
	/** National threshold in percent (proportional only). */
	uint8 Threshold = 0;
	/** 18, 21, 25 or 30. */
	uint8 MinAge = 21;
	bool bWomen = false;
	bool bCensus = false;
};

/** Ideology with its value profile (economy, society, authority, nation; −100..100). */
struct KINGSOFDAWNSIMULATION_API FKodIdeology
{
	uint32 Id = 0;
	FString Name;
	TArray<int32> Profile;
};

/** Party with programme, campaign and its result in the last election. */
struct KINGSOFDAWNSIMULATION_API FKodElectionParty
{
	uint32 Id = 0;
	FString Name;
	uint32 Ideology = 0;
	int32 Founded = 0;
	TArray<int32> Program;
	uint8 Campaign = 0;
	int32 Seats = 0;
	int64 Votes = 0;
};

/** District with seats and electorate under the law in force. */
struct KINGSOFDAWNSIMULATION_API FKodElectionDistrict
{
	uint32 Id = 0;
	FString Name;
	int32 Seats = 0;
	int64 Adults = 0;
	int64 Eligible = 0;
};

/** Party and a number (seats, votes or per mille). */
struct KINGSOFDAWNSIMULATION_API FKodPartyCount
{
	uint32 Party = 0;
	int64 Count = 0;
};

/** Result of one district. */
struct KINGSOFDAWNSIMULATION_API FKodDistrictResult
{
	uint32 District = 0;
	int32 SeatsTotal = 0;
	int64 Eligible = 0;
	int64 Abstained = 0;
	TArray<FKodPartyCount> Votes;
	TArray<FKodPartyCount> Seats;
};

/** Held election (the last one constitutes the parliament). */
struct KINGSOFDAWNSIMULATION_API FKodElectionResult
{
	uint32 Id = 0;
	int32 Year = 0;
	FKodElectoralLaw Law;
	int32 TotalSeats = 0;
	int32 Majority = 0;
	int32 Filled = 0;
	int64 Adults = 0;
	int64 Eligible = 0;
	int64 Votes = 0;
	int64 Abstained = 0;
	TArray<FKodPartyCount> Seats;
	TArray<FKodDistrictResult> Results;
	int32 SeatsOf(uint32 Party) const;
};

/** Answer of a party to a coalition proposal. */
struct KINGSOFDAWNSIMULATION_API FKodCoalitionAnswer
{
	uint32 Party = 0;
	bool bAccept = false;
	/** 0 accepted, 1 programme too far, 2 no majority, 3 not in parliament. */
	uint8 Reason = 0;
};

/** Snapshot of the elections registry. */
struct KINGSOFDAWNSIMULATION_API FKodElectionsView
{
	FText Error;
	int32 Year = 0;
	/** 0 realism, 1 sandbox. */
	uint8 Mode = 0;
	FKodElectoralLaw Law;
	int32 Term = 0;
	int32 ElectionDate = 0;
	int64 Adults = 0;
	int64 Eligible = 0;
	int32 Seats = 0;
	TArray<FKodIdeology> Ideologies;
	TArray<FKodElectionParty> Parties;
	TArray<FKodElectionDistrict> Districts;
	int32 Groups = 0;
	int32 Elections = 0;
	bool bHasLast = false;
	FKodElectionResult Last;
	TArray<FKodPartyCount> Projection;
	bool bHasCoalition = false;
	TArray<uint32> Coalition;
	int32 CoalitionFormed = 0;
	int32 CoalitionSeats = 0;
	TArray<uint32> Opposition;
	bool bHasProposal = false;
	int32 ProposalYear = 0;
	TArray<uint32> ProposalParties;
	bool bProposalFormed = false;
	TArray<FKodCoalitionAnswer> Answers;
	int32 Errors = 0;

	const FKodElectionParty* FindParty(uint32 Id) const { return Parties.FindByPredicate([Id](const FKodElectionParty& P) { return P.Id == Id; }); }
	const FKodIdeology* FindIdeology(uint32 Id) const { return Ideologies.FindByPredicate([Id](const FKodIdeology& I) { return I.Id == Id; }); }
	FText PartyName(uint32 Id) const;
	/** Votes cast per adult in per mille (0 without election). */
	int32 LegitimacyPermille() const;
};

/**
 * F-11 parties, ideologies and elections (#21). Ideologies, parties,
 * districts, voter groups, electoral law, seat allocation, polls and
 * coalitions live in Rust (kod-elections); this registry only forwards
 * commands and parses the JSON view. It starts with the fictional example
 * parliament in the game year, holds due elections as the game clock passes
 * the election date and travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodElectionsRegistry
{
public:
	enum ESystem : uint8 { DHondt = 0, SainteLague, Plurality, SystemCount };
	enum EReason : uint8 { Accepted = 0, Distance, NoMajority, NotInParliament };
	static constexpr int32 Axes = 4;
	/** Largest difference per axis between a programme and its ideology (kod-elections PROGRAM_SPREAD). */
	static constexpr int32 ProgramSpread = 40;

	FKodElectionsRegistry() = default;
	~FKodElectionsRegistry();
	FKodElectionsRegistry(const FKodElectionsRegistry&) = delete;
	FKodElectionsRegistry& operator=(const FKodElectionsRegistry&) = delete;

	/** Example parliament with a first election in `Year`. */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodElectionsView View() const;
	/** Opinion poll: vote shares in per mille. */
	TArray<FKodPartyCount> Poll(uint64 Seed) const;

	/** Founds a party on an ideology with its profile as programme; returns the id (0: rejected). */
	uint32 FoundParty(const FString& Name, uint32 Ideology);
	bool SetProgram(uint32 Party, const TArray<int32>& Program);
	bool Campaign(uint32 Party, uint8 Intensity);
	bool SetLaw(const FKodElectoralLaw& Law);
	bool SetTerm(uint8 Years);
	bool Schedule(int32 Year);
	/** Holds an election now (seeded from year and election count). */
	bool Hold();
	/** Proposes a coalition (first party leads); true when it was formed. */
	bool ProposeCoalition(const TArray<uint32>& Parties);
	bool DissolveCoalition();
	bool SetMode(uint8 Mode);

	/**
	 * Follows the game clock: every new game year is one step that holds a due
	 * election (seeded from the year; at most 200 steps, larger jumps hold one
	 * election at most). An earlier year or a pending reset (new game, old save)
	 * starts the example parliament again in `Year`.
	 */
	bool SyncToYear(int32 Year);
	void Reset() { bReseed = true; }

	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText SystemName(uint8 System);
	static FText ReasonName(uint8 Reason);
	static FText AxisName(int32 Axis);
	/** "Männer und Frauen ab 21", "Männer ab 25 mit Zensus". */
	static FText SuffrageText(const FKodElectoralLaw& Law);
	/** Stable colour per party (by position). */
	static FLinearColor PartyColor(int32 Index);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodElections* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
