#pragma once

#include "CoreMinimal.h"

struct KodJustice;

/** A court level entry (local courts, appeal courts or constitutional court). */
struct KINGSOFDAWNSIMULATION_API FKodCourt
{
	uint32 Id = 0;
	FString Name;
	uint8 Level = 0;
	int32 Houses = 0;
	int32 Judges = 0;
	int64 Capacity = 0;
	int64 Used = 0;
	int64 PendingCriminal = 0;
	int64 PendingCivil = 0;
	int64 FiledCriminal = 0;
	int64 FiledCivil = 0;
	int64 DecidedCriminal = 0;
	int64 DecidedCivil = 0;

	int64 Pending() const { return PendingCriminal + PendingCivil; }
	int64 Decided() const { return DecidedCriminal + DecidedCivil; }
};

/** A fundamental right and its status. */
struct KINGSOFDAWNSIMULATION_API FKodRight
{
	uint8 Kind = 0;
	uint8 Status = 0;
	int32 Since = 0;
};

/** An ordinary rule that restricts rights. */
struct KINGSOFDAWNSIMULATION_API FKodJusticeRule
{
	uint32 Id = 0;
	FString Name;
	TArray<uint8> Restricts;
	int32 Enacted = 0;
	uint8 Status = 0;
	/** Guaranteed rights it restricts while in force (conflict with the constitution). */
	TArray<uint8> Violations;
	bool bEnded = false;
	int32 Ended = 0;
};

/** A constitutional case against a rule. */
struct KINGSOFDAWNSIMULATION_API FKodJusticeCase
{
	uint32 Id = 0;
	uint32 Rule = 0;
	uint32 Court = 0;
	int32 Filed = 0;
	uint8 Verdict = 0;
	bool bDecided = false;
	int32 Decided = 0;
};

/** A decision of a constitutional court. */
struct KINGSOFDAWNSIMULATION_API FKodLegalDecision
{
	uint32 Case = 0;
	uint32 Rule = 0;
	uint32 Court = 0;
	int32 Year = 0;
	uint8 Verdict = 0;
	TArray<uint8> Violated;
};

/** A police agency. */
struct KINGSOFDAWNSIMULATION_API FKodPoliceAgency
{
	uint32 Id = 0;
	FString Name;
	int64 Officers = 0;
};

/** A population group; culture and religion are labels the simulation never reads. */
struct KINGSOFDAWNSIMULATION_API FKodJusticeGroup
{
	uint32 Id = 0;
	FString Name;
	FString Culture;
	FString Religion;
	int64 People = 0;
	int32 Unemployment = 0;
	int32 Poverty = 0;
	int32 Youth = 0;
	int32 Urban = 0;
	int64 Offences = 0;
};

/** Results of the last simulated year. */
struct KINGSOFDAWNSIMULATION_API FKodJusticeReport
{
	int32 Year = 0;
	int64 Offences = 0;
	int64 Solved = 0;
	int64 FiledCriminal = 0;
	int64 FiledCivil = 0;
	int64 DecidedCriminal = 0;
	int64 DecidedCivil = 0;
	int64 Appealed = 0;
	int64 Unheard = 0;
	int32 Clearance = 0;
};

/** Snapshot of the justice registry. */
struct KINGSOFDAWNSIMULATION_API FKodJusticeView
{
	int32 Year = 0;
	uint8 Mode = 0;
	int32 AppealRate = 0;
	int64 Unheard = 0;
	int64 People = 0;
	int64 Officers = 0;
	/** Clearance rate in per mille. */
	int32 Clearance = 0;
	int64 Pending = 0;
	int32 PendingCases = 0;
	uint32 ConstitutionalCourt = 0;
	/** Indicators in per mille: I rights, II norms, III proceedings, IV clearance. */
	int32 RightsScore = 0;
	int32 NormsScore = 0;
	int32 SpeedScore = 0;
	int32 ClearanceScore = 0;
	int32 RuleOfLaw = 0;
	bool bHasDays = false;
	int32 Days = 0;
	TArray<FKodCourt> Courts;
	TArray<FKodRight> Rights;
	TArray<FKodJusticeRule> Rules;
	TArray<FKodJusticeCase> Cases;
	TArray<FKodLegalDecision> Decisions;
	TArray<FKodPoliceAgency> Agencies;
	TArray<FKodJusticeGroup> Groups;
	bool bHasLast = false;
	FKodJusticeReport Last;
	int32 Errors = 0;
	FText Error;

	const FKodCourt* FindCourt(uint32 Id) const { return Courts.FindByPredicate([Id](const FKodCourt& C) { return C.Id == Id; }); }
	const FKodJusticeRule* FindRule(uint32 Id) const { return Rules.FindByPredicate([Id](const FKodJusticeRule& R) { return R.Id == Id; }); }
	/** Court houses of all levels. */
	int32 Houses() const;
	/** Status of a right (guaranteed if unknown). */
	uint8 RightStatus(uint8 Kind) const;
	/** Rules in force that conflict with a guaranteed right. */
	int32 Conflicts() const;
	/** Latest case against a rule, if any. */
	const FKodJusticeCase* CaseOf(uint32 Rule) const;
};

/**
 * F-13 justice, security and civil rights (#23). Courts, case loads,
 * appeals, rights, rules and their constitutional review, police and crime
 * live in Rust (kod-justice); this registry only forwards commands and
 * parses the JSON view. It starts with the fictional example judiciary in
 * the game year, simulates one year per game year and travels with the
 * game save.
 */
class KINGSOFDAWNSIMULATION_API FKodJusticeRegistry
{
public:
	enum ELevel : uint8 { Local = 0, Appeal, Constitutional };
	enum EStatus : uint8 { Guaranteed = 0, Restricted, Suspended };
	enum ERuleStatus : uint8 { InForce = 0, Annulled, Repealed };
	enum EVerdict : uint8 { Pending = 0, VerdictAnnulled, Upheld };
	static constexpr int32 RightCount = 7;
	/** Highest appeal rate in per mille (kod-justice MAX_APPEAL_RATE). */
	static constexpr int32 MaxAppealRate = 500;

	FKodJusticeRegistry() = default;
	~FKodJusticeRegistry();
	FKodJusticeRegistry(const FKodJusticeRegistry&) = delete;
	FKodJusticeRegistry& operator=(const FKodJusticeRegistry&) = delete;

	/** Example judiciary in `Year` (the year before is simulated once). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodJusticeView View() const;

	bool SetJudges(uint32 Court, int32 Judges);
	bool SetRight(uint8 Right, uint8 Status);
	/** Enacts a rule; returns its id (0: rejected). */
	uint32 EnactRule(const FString& Name, const TArray<uint8>& Restricts);
	bool RepealRule(uint32 Rule);
	/** Challenges a rule before the constitutional court; returns the case id (0: rejected). */
	uint32 Challenge(uint32 Rule);
	bool SetOfficers(uint32 Agency, int64 Officers);
	bool SetAppealRate(int32 Permille);
	bool SetMode(uint8 Mode);

	/**
	 * Follows the game clock: every new game year is one simulated year
	 * (seeded from the year; at most 200 steps, larger jumps only move the
	 * year). An earlier year or a pending reset (new game, old save) starts the
	 * example judiciary again in `Year`.
	 */
	bool SyncToYear(int32 Year);
	void Reset() { bReseed = true; }

	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText LevelName(uint8 Level);
	static FText RightName(uint8 Right);
	static FText StatusName(uint8 Status);
	static FText RuleStatusName(uint8 Status);
	static FText VerdictName(uint8 Verdict);
	/** "Versammlungsfreiheit, Pressefreiheit". */
	static FText RightList(const TArray<uint8>& Rights);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodJustice* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
