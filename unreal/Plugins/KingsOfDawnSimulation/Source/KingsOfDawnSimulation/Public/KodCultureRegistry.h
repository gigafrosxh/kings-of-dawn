#pragma once

#include "CoreMinimal.h"

struct KodCulture;

/** A culture, language or religion with its national share. */
struct KINGSOFDAWNSIMULATION_API FKodCultureEntry
{
	uint32 Id = 0;
	FString Name;
	int32 Defined = 0;
	/** National share in per mille (people-weighted; multiple membership counts). */
	int32 National = 0;
	/** Cultures only. */
	TArray<FString> Traditions;
	/** Languages only. */
	bool bOfficial = false;
};

/** Share of a culture, language or religion in a region. */
struct KINGSOFDAWNSIMULATION_API FKodCultureShare
{
	uint8 Kind = 0;
	uint32 Id = 0;
	int32 Permille = 0;
};

/** A region with its people and affiliation shares. */
struct KINGSOFDAWNSIMULATION_API FKodCultureRegion
{
	uint32 Id = 0;
	FString Name;
	int64 People = 0;
	TArray<FKodCultureShare> Shares;

	int32 Share(uint8 Kind, uint32 Of) const;
	/** Sum of the shares of a kind (above 1000 with multiple membership). */
	int32 Sum(uint8 Kind) const;
	/** Largest share of a kind other than `Except`, 0 if none. */
	uint32 Largest(uint8 Kind, uint32 Except) const;
};

/** A school, place of worship or cultural association. */
struct KINGSOFDAWNSIMULATION_API FKodCultureInstitution
{
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	uint32 Region = 0;
	uint32 Of = 0;
	int64 Members = 0;
	int32 Founded = 0;
	bool bClosed = false;
	int32 Closed = 0;
};

/** A holiday of a culture (OfKind 0), a religion (2) or the state (255). */
struct KINGSOFDAWNSIMULATION_API FKodCultureHoliday
{
	uint32 Id = 0;
	FString Name;
	int32 Month = 1;
	int32 Day = 1;
	uint8 OfKind = 255;
	uint32 Of = 0;
};

/** A process that changes shares in a region. */
struct KINGSOFDAWNSIMULATION_API FKodCultureProcess
{
	uint32 Id = 0;
	uint32 Region = 0;
	uint8 Kind = 0;
	uint32 From = 0;
	uint32 To = 0;
	int32 Rate = 0;
	/** Rate with institutions and policy, before the yearly swing. */
	int32 Effective = 0;
	int32 Started = 0;
	uint8 Status = 0;
	int32 Moved = 0;
	bool bEnded = false;
	int32 Ended = 0;
};

/** One simulated year of one process. */
struct KINGSOFDAWNSIMULATION_API FKodCultureStep
{
	int32 Year = 0;
	uint32 Process = 0;
	int32 Rate = 0;
	int32 Moved = 0;
};

/** Snapshot of the culture registry. */
struct KINGSOFDAWNSIMULATION_API FKodCultureView
{
	int32 Year = 0;
	uint8 Mode = 0;
	int64 People = 0;
	int32 MaxRate = 0;
	/** Indicators in per mille: I diversity, II multilingualism, III religious freedom, IV integration. */
	int32 Diversity = 0;
	int32 Multilingual = 0;
	int32 Freedom = 0;
	int32 Integration = 0;
	uint8 FreedomLevel = 0;
	uint32 StateReligion = 0;
	TArray<uint32> Official;
	TArray<FKodCultureEntry> Cultures;
	TArray<FKodCultureEntry> Languages;
	TArray<FKodCultureEntry> Religions;
	TArray<FKodCultureRegion> Regions;
	TArray<FKodCultureInstitution> Institutions;
	TArray<FKodCultureHoliday> Holidays;
	TArray<FKodCultureProcess> Processes;
	/** The newest steps (at most 60). */
	TArray<FKodCultureStep> Steps;
	int32 StepCount = 0;
	int32 Errors = 0;
	FText Error;

	/** Entries of a kind (0 cultures, 1 languages, 2 religions). */
	const TArray<FKodCultureEntry>& Entries(uint8 Kind) const;
	const FKodCultureEntry* Find(uint8 Kind, uint32 Id) const;
	const FKodCultureRegion* FindRegion(uint32 Id) const { return Regions.FindByPredicate([Id](const FKodCultureRegion& R) { return R.Id == Id; }); }
	const FKodCultureProcess* FindProcess(uint32 Id) const { return Processes.FindByPredicate([Id](const FKodCultureProcess& P) { return P.Id == Id; }); }
	/** Name of an entry ("–" if unknown; "keine Religion" for religion 0). */
	FString Name(uint8 Kind, uint32 Id) const;
	int32 OpenInstitutions() const;
	int32 ActiveProcesses() const;
};

/**
 * F-20 culture, religion and language (#30). Cultures, languages, religions,
 * traditions, institutions, holidays, affiliation shares and the processes
 * that change them live in Rust (kod-culture); this registry only forwards
 * commands and parses the JSON view. It starts with the fictional example
 * state in the game year, simulates one year per game year and travels with
 * the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodCultureRegistry
{
public:
	enum EKind : uint8 { Culture = 0, Language, Religion };
	enum EInstitution : uint8 { School = 0, Worship, Association };
	enum EFreedom : uint8 { Free = 0, Tolerated, StateChurch, Suppressed };
	enum EProcess : uint8 { Assimilation = 0, Acquisition, Shift, Conversion };
	enum EStatus : uint8 { Active = 0, Completed, Stopped };
	static constexpr uint8 StateHoliday = 255;

	FKodCultureRegistry() = default;
	~FKodCultureRegistry();
	FKodCultureRegistry(const FKodCultureRegistry&) = delete;
	FKodCultureRegistry& operator=(const FKodCultureRegistry&) = delete;

	/** Example state in `Year` (the year before is simulated once). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodCultureView View() const;

	/** Defines a culture, language or religion; returns its id (0: rejected). */
	uint32 Define(uint8 Kind, const FString& Name);
	bool AddTradition(uint32 Culture, const FString& Name);
	/** Starts a process; returns its id (0: rejected). */
	uint32 StartProcess(uint32 Region, uint8 Kind, uint32 From, uint32 To, int32 Rate);
	bool SetRate(uint32 Process, int32 Rate);
	bool StopProcess(uint32 Process);
	/** Founds an institution; returns its id (0: rejected). */
	uint32 FoundInstitution(const FString& Name, uint8 Kind, uint32 Region, uint32 Of, int64 Members);
	bool CloseInstitution(uint32 Institution);
	/** Adds a holiday; returns its id (0: rejected). */
	uint32 AddHoliday(const FString& Name, int32 Month, int32 Day, uint8 OfKind, uint32 Of);
	bool RemoveHoliday(uint32 Holiday);
	bool SetFreedom(uint8 Freedom);
	bool SetStateReligion(uint32 Religion);
	bool SetOfficial(uint32 Language, bool bOfficial);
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

	static FText KindName(uint8 Kind);
	static FText InstitutionName(uint8 Kind);
	static FText FreedomName(uint8 Freedom);
	static FText ProcessName(uint8 Kind);
	static FText StatusName(uint8 Status);
	/** Institution kind serving an affiliation kind (school for languages ...). */
	static uint8 InstitutionFor(uint8 Kind);
	/** Process kind that moves toward an entry of an affiliation kind. */
	static uint8 ProcessFor(uint8 Kind);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodCulture* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
