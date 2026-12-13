#pragma once

#include "CoreMinimal.h"

struct KodWelfare;

/** Allocation, need and funding of one area of the social budget. */
struct KINGSOFDAWNSIMULATION_API FKodWelfareArea
{
	uint8 Area = 0;
	int64 Allocation = 0;
	int64 Need = 0;
	/** Paid share of the last year, per mille. */
	int32 Funded = 1000;
	/** Allocation against need, per mille (capped). */
	int32 Cover = 1000;
};

/** A social benefit. */
struct KINGSOFDAWNSIMULATION_API FKodWelfareBenefit
{
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	int32 Share = 0;
	int64 Amount = 0;
	int64 Recipients = 0;
	int64 Cost = 0;
	int32 Since = 0;
	int32 Funded = 1000;
};

/** A region with education and health capacity. */
struct KINGSOFDAWNSIMULATION_API FKodWelfareRegion
{
	uint32 Id = 0;
	FString Name;
	int64 People = 0;
	int64 Children = 0;
	int64 Elderly = 0;
	/** Adults by highest level (none, school, vocational, university), per mille. */
	int32 Education[4] = {0, 0, 0, 0};
	/** The cohort enrolled now (arrives after the delay), per mille. */
	int32 Cohort[4] = {0, 0, 0, 0};
	int32 Literacy = 0;
	int32 Enrolment = 0;
	int64 SchoolPlaces = 0;
	int64 TrainingPlaces = 0;
	int64 UniversityPlaces = 0;
	int64 Teachers = 0;
	int64 Beds = 0;
	int64 Doctors = 0;
	int32 Access = 0;
	int32 Coverage = 0;
	/** Deaths per 10 000 and year. */
	int32 Mortality = 0;
	/** Tenths of years. */
	int32 LifeExpectancy = 0;
	/** Deaths of the last simulated year (aggregate). */
	int64 Deaths = 0;
};

/** An epidemic. */
struct KINGSOFDAWNSIMULATION_API FKodWelfareEpidemic
{
	uint32 Id = 0;
	FString Name;
	uint32 Region = 0;
	int32 R0 = 0;
	int32 Lethality = 0;
	int64 Infected = 0;
	int64 Recovered = 0;
	int64 Deaths = 0;
	int32 Started = 0;
	bool bEnded = false;
	int32 Ended = 0;
};

/** National record of a simulated year. */
struct KINGSOFDAWNSIMULATION_API FKodWelfareRecord
{
	int32 Year = 0;
	int32 Literacy = 0;
	int32 Coverage = 0;
	int32 LifeExpectancy = 0;
	int64 Deaths = 0;
	int64 EpidemicDeaths = 0;
	int64 Treasury = 0;
};

/** Snapshot of the welfare registry. */
struct KINGSOFDAWNSIMULATION_API FKodWelfareView
{
	int32 Year = 0;
	uint8 Mode = 0;
	int64 People = 0;
	int64 Treasury = 0;
	int64 Revenue = 0;
	/** Years between enrolment and adulthood. */
	int32 Delay = 0;
	/** Indicators in per mille: I literacy, II health coverage, III pension funding, IV benefit funding. */
	int32 Literacy = 0;
	int32 Coverage = 0;
	int32 PensionFunding = 0;
	int32 BenefitFunding = 0;
	int32 LifeExpectancy = 0;
	int32 Mortality = 0;
	int32 Enrolment = 0;
	int64 SchoolPlaces = 0;
	int64 Beds = 0;
	int64 Retirees = 0;
	int32 ActiveEpidemics = 0;
	TArray<FKodWelfareArea> Areas;
	int32 PensionAge = 65;
	int64 PensionAmount = 0;
	int32 PensionSince = 0;
	TArray<FKodWelfareBenefit> Benefits;
	/** First year of each benefit kind in realism (index = kind). */
	TArray<int32> KindSince;
	/** First year of each place kind in realism (index = kind). */
	TArray<int32> PlaceSince;
	TArray<FKodWelfareRegion> Regions;
	TArray<FKodWelfareEpidemic> Epidemics;
	TArray<FKodWelfareRecord> History;
	TArray<FString> Log;
	int32 Errors = 0;
	FText Error;

	const FKodWelfareArea* FindArea(uint8 Area) const { return Areas.FindByPredicate([Area](const FKodWelfareArea& A) { return A.Area == Area; }); }
	const FKodWelfareRegion* FindRegion(uint32 Id) const { return Regions.FindByPredicate([Id](const FKodWelfareRegion& R) { return R.Id == Id; }); }
	const FKodWelfareBenefit* FindBenefit(uint32 Id) const { return Benefits.FindByPredicate([Id](const FKodWelfareBenefit& B) { return B.Id == Id; }); }
	const FKodWelfareBenefit* FindKind(uint8 Kind) const { return Benefits.FindByPredicate([Kind](const FKodWelfareBenefit& B) { return B.Kind == Kind; }); }
	FString RegionName(uint32 Id) const;
};

/**
 * F-23 education, health and welfare state (#33). Schools, vocational
 * training, universities, literacy with delayed effect, hospital beds,
 * doctors, access, mortality, epidemics, pensions, benefits and the social
 * budget live in Rust (kod-welfare); this registry only forwards commands
 * and parses the JSON view. It starts with the fictional example state in
 * the game year, simulates one year per game year and travels with the game
 * save.
 */
class KINGSOFDAWNSIMULATION_API FKodWelfareRegistry
{
public:
	enum EArea : uint8 { Education = 0, Health, Pensions, Benefits };
	enum ELevel : uint8 { NoSchool = 0, School, Vocational, University };
	enum EPlace : uint8 { SchoolPlace = 0, TrainingPlace, UniversityPlace };
	enum EStaff : uint8 { Teacher = 0, Doctor };
	enum EBenefit : uint8 { Assistance = 0, Insurance, Unemployment, Child };

	FKodWelfareRegistry() = default;
	~FKodWelfareRegistry();
	FKodWelfareRegistry(const FKodWelfareRegistry&) = delete;
	FKodWelfareRegistry& operator=(const FKodWelfareRegistry&) = delete;

	/** Example state in `Year` (the year before is simulated once). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodWelfareView View() const;

	bool ChangePlaces(uint32 Region, uint8 Kind, int64 Delta);
	bool ChangeStaff(uint32 Region, uint8 Staff, int64 Delta);
	bool ChangeBeds(uint32 Region, int64 Delta);
	bool SetAccess(uint32 Region, int32 Access, const FString& Reason);
	bool SetAllocation(uint8 Area, int64 Amount);
	bool SetRevenue(int64 Amount);
	bool Deposit(int64 Amount, const FString& Reason);
	bool SetPension(int32 Age, int64 Amount);
	/** Enacts a benefit; returns its id (0: rejected). */
	uint32 EnactBenefit(const FString& Name, uint8 Kind, int32 Share, int64 Amount);
	bool ChangeBenefit(uint32 Benefit, int32 Share, int64 Amount);
	bool RepealBenefit(uint32 Benefit);
	/** Starts an epidemic (sandbox); returns its id (0: rejected). */
	uint32 StartEpidemic(uint32 Region, const FString& Name, int32 R0, int32 Lethality, int64 Infected);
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

	static FText AreaName(uint8 Area);
	static FText LevelName(uint8 Level);
	static FText BenefitName(uint8 Kind);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodWelfare* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
