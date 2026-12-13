#pragma once

#include "CoreMinimal.h"

struct KodResearch;

/** A technology of the graph. */
struct KINGSOFDAWNSIMULATION_API FKodResTech
{
	uint32 Id = 0;
	FString Key;
	FString Name;
	uint8 Field = 0;
	/** Historical year of the invention. */
	int32 Year = 0;
	/** Research points. */
	int64 Cost = 0;
	/** Cost now: early surcharge and discount for knowledge from abroad included. */
	int64 CostNow = 0;
	/** Years before the historical date (0: not early). */
	int32 Early = 0;
	/** Per mille. */
	int32 Surcharge = 0;
	int32 Discount = 0;
	/** A foreign state already knows it. */
	bool bAbroad = false;
	bool bPatentable = false;
	/** FKodResearchRegistry::EStatus. */
	uint8 Status = 3;
	/** Least institution kind, -1: any. */
	int32 Institution = -1;
	TArray<uint32> Prerequisites;
	TArray<uint32> Missing;
	bool bKnown = false;
	int32 KnownYear = 0;
	uint8 Source = 0;
	/** Holder of a patent in force: -1 none, 0 own, otherwise the foreign state. */
	int64 PatentHolder = -1;
	/** Knowledge transfer progress, per mille (-1: none). */
	int32 Diffusion = -1;
};

/** An institution kind with its output in this budget and education. */
struct KINGSOFDAWNSIMULATION_API FKodResKind
{
	uint8 Kind = 0;
	int64 Output = 0;
	int64 Points = 0;
	/** Thousand per year. */
	int64 Upkeep = 0;
	/** Technology it needs in realism (0: none). */
	uint32 Requires = 0;
	bool bAllowed = false;
};

/** A research institution. */
struct KINGSOFDAWNSIMULATION_API FKodResInstitution
{
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	int32 Founded = 0;
	/** Research points per year. */
	int64 Points = 0;
	/** Thousand per year. */
	int64 Upkeep = 0;
	bool bProject = false;
	uint32 Tech = 0;
	int64 Progress = 0;
	int64 ProjectCost = 0;
	int32 Started = 0;
	/** Days to go (-1: no progress). */
	int64 Days = -1;

	/** Progress of the project, per cent. */
	int32 Percent() const { return ProjectCost > 0 ? static_cast<int32>(FMath::Clamp<int64>(Progress * 100 / ProjectCost, 0, 100)) : 0; }
};

/** A foreign state that invents and patents. */
struct KINGSOFDAWNSIMULATION_API FKodResForeign
{
	uint32 Id = 0;
	FString Name;
	/** Years ahead of the historical path (negative: behind). */
	int32 Lead = 0;
	int32 Known = 0;
	/** Technologies it knows and we do not. */
	int32 Ahead = 0;
};

/** A patent. */
struct KINGSOFDAWNSIMULATION_API FKodResPatent
{
	uint32 Id = 0;
	uint32 Tech = 0;
	/** 0: our own. */
	uint32 Holder = 0;
	int32 Granted = 0;
	int32 Expires = 0;
	bool bActive = false;
};

/** Record of a simulated year. */
struct KINGSOFDAWNSIMULATION_API FKodResRecord
{
	int32 Year = 0;
	int32 Known = 0;
	int64 Points = 0;
	int32 Learned = 0;
};

/** Snapshot of the research registry. */
struct KINGSOFDAWNSIMULATION_API FKodResearchView
{
	int32 Year = 0;
	uint8 Mode = 0;
	int32 PatentSince = 0;
	int32 PatentYears = 0;
	int32 EarlyMax = 0;
	/** Per mille of normal. */
	int32 Budget = 0;
	int32 Education = 0;
	/** Thousand, summed over all years. */
	int64 Spent = 0;
	int64 Royalties = 0;
	int64 Licences = 0;
	int32 Known = 0;
	int32 Total = 0;
	int32 Available = 0;
	int32 Slots = 0;
	int32 Active = 0;
	int64 Points = 0;
	/** Thousand per year. */
	int64 BudgetMoney = 0;
	int32 OwnPatents = 0;
	int32 ForeignPatents = 0;
	int32 Spreading = 0;
	TArray<FKodResKind> Kinds;
	TArray<FKodResTech> Technologies;
	TArray<FKodResInstitution> Institutions;
	TArray<FKodResForeign> Foreign;
	TArray<FKodResPatent> Patents;
	TArray<FKodResRecord> History;
	TArray<FString> Log;
	int32 Errors = 0;
	FText Error;

	const FKodResTech* FindTech(uint32 Id) const { return Technologies.FindByPredicate([Id](const FKodResTech& T) { return T.Id == Id; }); }
	const FKodResTech* FindKey(const FString& Key) const { return Technologies.FindByPredicate([&Key](const FKodResTech& T) { return T.Key == Key; }); }
	const FKodResInstitution* FindInstitution(uint32 Id) const { return Institutions.FindByPredicate([Id](const FKodResInstitution& I) { return I.Id == Id; }); }
	FString TechName(uint32 Id) const;
	FString ForeignName(uint32 Id) const;
	/** Technology being researched, 0: none. */
	uint32 ResearchedBy(uint32 Tech) const;
};

/**
 * F-26 research, inventions and knowledge transfer (#36). The technology
 * graph, institutions, research progress, knowledge transfer, foreign
 * inventions and patents live in Rust (kod-research); this registry only
 * forwards commands and parses the JSON view. It starts with the fictional
 * example country in the game year, simulates one year per game year and
 * travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodResearchRegistry
{
public:
	enum EField : uint8 { Basics = 0, Industry, Medicine, Transport, FieldCount };
	enum EKind : uint8 { Workshop = 0, Monastery, University, Academy, IndustrialLab, ResearchCentre, KindCount };
	enum EStatus : uint8 { Known = 0, Researching, Available, Locked };
	enum ESource : uint8 { Start = 0, Research, Transfer, Licence, Grant };

	FKodResearchRegistry() = default;
	~FKodResearchRegistry();
	FKodResearchRegistry(const FKodResearchRegistry&) = delete;
	FKodResearchRegistry& operator=(const FKodResearchRegistry&) = delete;

	/** Example country in `Year` (the year before is simulated once). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodResearchView View() const;

	/** Returns the id of the new institution (0: rejected). */
	uint32 FoundInstitution(const FString& Name, uint8 Kind);
	bool CloseInstitution(uint32 Institution);
	bool SetBudget(int32 Level);
	bool SetEducation(int32 Level);
	bool StartResearch(uint32 Institution, uint32 Tech);
	bool CancelResearch(uint32 Institution);
	bool BuyLicence(uint32 Tech);
	/** Sandbox: knows the technology at once. */
	bool GrantTechnology(uint32 Tech);
	/** Sandbox: new prerequisites (cycles are refused). */
	bool SetPrerequisites(uint32 Tech, const TArray<uint32>& Prerequisites);
	/** Sandbox: adds a technology; returns its id (0: rejected). */
	uint32 AddTechnology(const FString& Key, const FString& Name, uint8 Field, int32 Year, int64 Cost, const TArray<uint32>& Prerequisites, int32 Institution, bool bPatentable);
	bool SetMode(uint8 Mode);
	/** Simulates the next year now (the game clock calls SyncToYear instead). */
	bool AdvanceYear(uint64 Seed);
	/**
	 * Starts research in `Field` on the best idle institution: the available
	 * technology of the field with the earliest historical year it can take.
	 */
	bool StartInField(uint8 Field);
	/** Technology StartInField would pick, with its institution (0: none). */
	static uint32 PickInField(const FKodResearchView& V, uint8 Field, uint32& OutInstitution);

	/**
	 * Follows the game clock: every new game year is one simulated year
	 * (seeded from the year; at most 200 steps, larger jumps only move the
	 * year). An earlier year or a pending reset (new game, old save) starts the
	 * example country again in `Year`.
	 */
	bool SyncToYear(int32 Year);
	void Reset() { bReseed = true; }

	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText FieldName(uint8 Field);
	static FText KindName(uint8 Kind);
	static FText StatusName(uint8 Status);
	static FText SourceName(uint8 Source);
	/** Seed of a game year. */
	static uint64 SeedOf(int32 Year);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodResearch* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
