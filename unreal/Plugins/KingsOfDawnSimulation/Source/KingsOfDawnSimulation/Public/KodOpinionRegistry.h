#pragma once

#include "CoreMinimal.h"

struct KodOpinion;

/** Why a group's satisfaction moved in the last simulated year (per mille). */
struct KINGSOFDAWNSIMULATION_API FKodOpinionExplain
{
	int32 Year = 0;
	int32 Before = 0;
	/** Target from the opinion vector. */
	int32 Target = 0;
	/** Media effect in per-mille points. */
	int32 Media = 0;
	/** Seeded swing in per-mille points. */
	int32 Swing = 0;
	int32 After = 0;
};

/** An interest group with its opinion vector. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionGroup
{
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	/** Share of the people, per mille. */
	int32 Size = 0;
	int64 Members = 0;
	/** Organisation (union density), per mille. */
	int32 Organisation = 0;
	int32 Satisfaction = 0;
	int32 Radicalism = 0;
	int32 Volatility = 0;
	/** Discontent times organisation and radicalism, per mille. */
	int32 Pressure = 0;
	int32 Target = 0;
	bool bStrike = false;
	/** Worst issue and the group's view of it. */
	uint8 Worst = 0;
	int32 WorstView = 0;
	/** View of every issue (per mille, index = issue). */
	TArray<int32> Opinion;
	/** Weight of every issue (per mille, index = issue). */
	TArray<int32> Weights;
	FKodOpinionExplain Explain;
};

/** A media outlet. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionOutlet
{
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	int32 Reach = 0;
	int32 Slant = 0;
	/** Slant under the press freedom. */
	int32 Effective = 0;
	bool bState = false;
	int32 Since = 0;
};

/** A demand of a group. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionDemand
{
	uint32 Id = 0;
	uint32 Group = 0;
	uint8 Issue = 0;
	int32 Since = 0;
	/** 0 open, 1 granted, 2 rejected. */
	uint8 State = 0;
	int32 Decided = 0;
};

/** A protest or strike. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionProtest
{
	uint32 Id = 0;
	uint32 Group = 0;
	uint32 Region = 0;
	/** 0 demonstration, 1 strike. */
	uint8 Kind = 0;
	uint8 Issue = 0;
	/** 1..4; 0 once ended. */
	int32 Level = 0;
	int32 Peak = 0;
	int64 People = 0;
	int32 Started = 0;
	int32 Ended = 0;
	/** The modelled cause: satisfaction and pressure of the group at the start. */
	int32 CauseSatisfaction = 0;
	int32 CausePressure = 0;
	bool bDialogue = false;
	bool bRepressed = false;
	int64 StrikeDays = 0;
	bool bManual = false;

	bool IsActive() const { return Level > 0 && Ended == 0; }
};

/** A region. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionRegion
{
	uint32 Id = 0;
	FString Name;
	int64 People = 0;
};

/** A yearly record. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionRecord
{
	int32 Year = 0;
	int32 Satisfaction = 0;
	int32 Legitimacy = 0;
	int32 Trust = 0;
	int32 Calm = 0;
	int32 Protests = 0;
	int64 StrikeDays = 0;
};

/** A note of the chronicle (what changed and why). */
struct KINGSOFDAWNSIMULATION_API FKodOpinionNote
{
	int32 Year = 0;
	uint8 Kind = 0;
	uint32 Subject = 0;
	uint32 Group = 0;
	/** Issue tag, 255 if none. */
	int32 Issue = 255;
	int32 Delta = 0;
	FString Reason;
};

/** Snapshot of the opinion registry. */
struct KINGSOFDAWNSIMULATION_API FKodOpinionView
{
	int32 Year = 0;
	uint8 Mode = 0;
	int64 People = 0;
	/** 0 free, 1 restricted, 2 censored. */
	uint8 Freedom = 0;
	int32 MediaEffect = 0;
	int64 StrikeDays = 0;
	int32 CrisisBelow = 0;
	/** First year with unions and strikes in realism. */
	int32 UnionsSince = 0;
	int32 MaxLevel = 4;
	/** Indicators in per mille: I satisfaction, II legitimacy, III trust, IV calm. */
	int32 Satisfaction = 0;
	int32 Legitimacy = 0;
	int32 Trust = 0;
	int32 Calm = 0;
	int32 Unions = 0;
	int32 Business = 0;
	int32 StrikeRisk = 0;
	int32 ActiveProtests = 0;
	bool bCrisis = false;
	/** Conditions per issue (per mille, index = issue). */
	TArray<int32> Conditions;
	/** First year of each media kind in realism (index = kind). */
	TArray<int32> MediaSince;
	TArray<FKodOpinionRegion> Regions;
	TArray<FKodOpinionGroup> Groups;
	TArray<FKodOpinionOutlet> Outlets;
	TArray<FKodOpinionDemand> Demands;
	TArray<FKodOpinionProtest> Protests;
	TArray<FKodOpinionRecord> History;
	TArray<FKodOpinionNote> Notes;
	int32 Errors = 0;
	FText Error;

	const FKodOpinionGroup* FindGroup(uint32 Id) const { return Groups.FindByPredicate([Id](const FKodOpinionGroup& G) { return G.Id == Id; }); }
	const FKodOpinionProtest* FindProtest(uint32 Id) const { return Protests.FindByPredicate([Id](const FKodOpinionProtest& P) { return P.Id == Id; }); }
	const FKodOpinionDemand* FindDemand(uint32 Id) const { return Demands.FindByPredicate([Id](const FKodOpinionDemand& D) { return D.Id == Id; }); }
	const FKodOpinionOutlet* FindOutlet(uint32 Id) const { return Outlets.FindByPredicate([Id](const FKodOpinionOutlet& O) { return O.Id == Id; }); }
	FString GroupName(uint32 Id) const;
	FString RegionName(uint32 Id) const;
	/** Active protest of a group, if any. */
	const FKodOpinionProtest* ActiveProtestOf(uint32 Group) const;
	/** The most severe active protest (highest level, then most people), if any. */
	const FKodOpinionProtest* MostSevere() const;
	int32 OpenDemands() const;
};

/**
 * F-24 public opinion, media and unrest (#34). Interest groups, unions, media
 * outlets, press freedom, trust, demands, protests, strikes, legitimacy and
 * crises live in Rust (kod-opinion); this registry only forwards commands and
 * parses the JSON view. It starts with the fictional example state in the game
 * year, simulates one year per game year and travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodOpinionRegistry
{
public:
	enum EIssue : uint8 { Wages = 0, Prices, Work, Welfare, Rights, Order };
	enum EGroupKind : uint8 { Workers = 0, Farmers, Entrepreneurs, MiddleClass, Clergy, Military, Intellectuals };
	enum EMedia : uint8 { Newspaper = 0, Radio, Television };
	enum EFreedom : uint8 { Free = 0, Restricted, Censored };
	enum EEvent : uint8 { PriceRise = 0, Recession, WageRise, Reform, Scandal, PoliceViolence };
	enum EProtest : uint8 { Demonstration = 0, Strike };
	enum EDemand : uint8 { Open = 0, Granted, Rejected };
	enum ENote : uint8
	{
		NMode = 0, NEvent, NCondition, NProtestStarted, NEscalated, NCalmed, NProtestEnded, NDemandRaised, NGranted, NRejected,
		NDialogue, NRepression, NFreedom, NOutletFounded, NOutletClosed, NCrisisStarted, NCrisisEnded
	};

	FKodOpinionRegistry() = default;
	~FKodOpinionRegistry();
	FKodOpinionRegistry(const FKodOpinionRegistry&) = delete;
	FKodOpinionRegistry& operator=(const FKodOpinionRegistry&) = delete;

	/** Example state in `Year` (the year before is simulated once). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodOpinionView View() const;

	/** Founds a media outlet; returns its id (0: rejected). */
	uint32 FoundOutlet(const FString& Name, uint8 Kind, int32 Reach, int32 Slant, bool bState);
	bool CloseOutlet(uint32 Outlet);
	bool SetPressFreedom(uint8 Freedom);
	bool GrantDemand(uint32 Demand);
	bool RejectDemand(uint32 Demand);
	bool OpenDialogue(uint32 Protest);
	bool Repress(uint32 Protest);
	/** Sandbox: an event happens now. */
	bool TriggerEvent(uint8 Kind);
	/** Sandbox: sets a condition (logged with the reason). */
	bool SetCondition(uint8 Issue, int32 Value, const FString& Reason);
	/** Sandbox: starts a protest; returns its id (0: rejected). */
	uint32 StartProtest(uint32 Group, uint32 Region, uint8 Kind);
	bool SetMode(uint8 Mode);

	/**
	 * Follows the game clock: every new game year is one simulated year
	 * (seeded from the year; at most 200 steps, larger jumps only move the
	 * year). An earlier year or a pending reset (new game, old save) starts the
	 * example state again in `Year`.
	 */
	bool SyncToYear(int32 Year);
	void Reset() { bReseed = true; }

	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText IssueName(uint8 Issue);
	static FText GroupKindName(uint8 Kind);
	static FText MediaName(uint8 Kind);
	static FText FreedomName(uint8 Freedom);
	static FText EventName(uint8 Kind);
	/** Name of a protest level: rally, mass protest, uprising, revolution (strikes: warning, strike, general strike). */
	static FText LevelName(uint8 Kind, int32 Level);
	static FText DemandStateName(uint8 State);
	/** Strike risk class from the pressure: niedrig, mittel, erhöht, hoch. */
	static FText RiskName(int32 Pressure);
	/** One line of the chronicle in German, with its cause. */
	static FText NoteText(const FKodOpinionView& View, const FKodOpinionNote& Note);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodOpinion* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
