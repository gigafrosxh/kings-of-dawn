// F-19 population, demography and migration (#29): C++ adapter over
// kod_population_* plus presentation state of the population panel. All
// rules (aggregated cohorts, births, deaths, ageing, urbanisation, labour,
// households, migration with sender and receiver check, provenance marks)
// live in the Rust crate kod-population; this class forwards commands and
// reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodPopulation;
class FKodBudgetRegistry;

/** Age bands, occupations and education levels (stable tags of the core). */
namespace KodPop
{
	constexpr int32 AgeBands = 7;
	constexpr int32 Sectors = 3;
	constexpr int32 Occupations = 6;
	constexpr int32 Educations = 4;
	/** Lower bound of each age band in years (last band open). */
	constexpr int32 AgeFrom[AgeBands] = {0, 15, 25, 35, 45, 55, 65};
	/** Region id of "abroad" in migrations. */
	constexpr uint32 Abroad = 0;
}

/** Last closed year of a polity or region. */
struct KINGSOFDAWNSIMULATION_API FKodDemographicFlow
{
	uint64 Start = 0;
	/** Persons added by seeding during the year. */
	uint64 Seeded = 0;
	uint64 Births = 0;
	uint64 Deaths = 0;
	/** Crude rates in per mille of the start population. */
	int32 BirthRate = 0;
	int32 DeathRate = 0;
	uint64 InInternal = 0;
	uint64 OutInternal = 0;
	uint64 InExternal = 0;
	uint64 OutExternal = 0;
	int64 NetMigration = 0;
	uint64 Urbanised = 0;
	/** -1 while no year was closed. */
	int64 End = -1;
};

struct KINGSOFDAWNSIMULATION_API FKodPopRegionInfo
{
	uint32 Id = 0;
	FString Name;
	uint64 Population = 0;
	int32 BirthRate = 0;
	int32 Urbanisation = 0;
	int32 LivingStandard = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodMigrationInfo
{
	int32 Year = 0;
	uint32 From = 0;
	uint32 To = 0;
	uint64 Amount = 0;
	bool bInternal = false;
};

/** Snapshot of a polity (Region 0) or one region at the current year. */
struct KINGSOFDAWNSIMULATION_API FKodPopulationView
{
	bool bValid = false;
	int32 Year = 0;
	uint32 Polity = 0;
	uint32 Region = 0;
	uint64 Population = 0;
	/** Male and female persons per age band (band 0 = 0–14). */
	uint64 Males[KodPop::AgeBands] = {};
	uint64 Females[KodPop::AgeBands] = {};
	uint64 Urban = 0;
	int32 UrbanBp = 0;
	uint64 LabourForce = 0;
	/** Child, agriculture, industry, services, unemployed, retired. */
	uint64 Occupations[KodPop::Occupations] = {};
	/** None, primary, secondary, tertiary. */
	uint64 Education[KodPop::Educations] = {};
	uint64 Households = 0;
	int64 Income = 0;
	int64 Wealth = 0;
	/** Income per person in percent of subsistence (0 without subsistence). */
	int32 LivingStandard = 0;
	bool bEstimated = false;
	FKodDemographicFlow LastYear;
	TArray<FKodPopRegionInfo> Regions;
	TArray<FKodMigrationInfo> Migrations;
	TArray<FString> Sources;
	int32 Errors = 0;
	const FKodPopRegionInfo* FindRegion(uint32 Id) const { return Regions.FindByPredicate([Id](const FKodPopRegionInfo& R) { return R.Id == Id; }); }
};

/** One region to register from the map (F-04 province). */
struct KINGSOFDAWNSIMULATION_API FKodPopRegionSeed
{
	uint32 Id = 0;
	FString Name;
	/** Inhabitants from the F-04 unit; 0 = register without cohorts. */
	uint64 Population = 0;
};

enum class EKodPopulationTab : uint8
{
	Demography,
	Migration,
	Occupations,
};

class KINGSOFDAWNSIMULATION_API FKodPopulationRegistry
{
public:
	/** Source note of the model defaults (estimated, not a historical record). */
	static const TCHAR* ModelSource;

	FKodPopulationRegistry() = default;
	~FKodPopulationRegistry();
	FKodPopulationRegistry(const FKodPopulationRegistry&) = delete;
	FKodPopulationRegistry& operator=(const FKodPopulationRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	KodPopulation* GetHandle() const { return Handle; }

	/** Snapshot of a polity (Region 0) or one region. */
	FKodPopulationView View(uint32 Polity, uint32 Region = 0) const;
	const FText& GetMessage() const { return Message; }

	EKodPopulationTab GetTab() const { return Tab; }
	void SetTab(EKodPopulationTab NewTab);
	/** Region shown by the panel (0 = whole polity). */
	uint32 GetRegion() const { return SelectedRegion; }
	void SetRegion(uint32 Region);

	static FText OccupationName(int32 Occupation);
	static FText EducationName(int32 Education);
	/** "0–14", "65+". */
	static FText AgeBandName(int32 Band);
	/** "6,76 Mio.", "812.000"; bSigned adds "+" to positive values. */
	static FText PersonsText(int64 Persons, bool bSigned = false);
	/** "18 ‰". */
	static FText PerMilleText(int32 PerMille);
	/** "57,6 %" from basis points. */
	static FText ShareText(int32 Bp);

	// Commands; return true when applied.
	/** Current year of an empty registry (scenario start). */
	bool SetStartYear(int32 Year);
	bool AddRegion(uint32 Region, uint32 Polity, const FString& Name);
	bool SetPolity(uint32 Region, uint32 Polity);
	bool SeedPyramid(uint32 Region, const uint64 (&Males)[KodPop::AgeBands], const uint64 (&Females)[KodPop::AgeBands], int32 UrbanBp,
		const int32 (&SectorsBp)[KodPop::Sectors], uint8 Education, uint32 Culture, uint32 Religion, bool bSurveyed, const FString& Source);
	bool SetRates(uint32 Region, int32 BirthRate, const int32 (&Mortality)[KodPop::AgeBands], int32 Urbanisation);
	bool SetEconomy(uint32 Region, const int32 (&SectorsBp)[KodPop::Sectors], uint8 Education, const int64 (&Wages)[KodPop::Sectors], int64 Subsistence, int32 HouseholdSize);
	/** Moves persons between regions (KodPop::Abroad = abroad). */
	bool Migrate(uint32 From, uint32 To, uint64 Amount, uint32 Culture = 0, uint32 Religion = 0);
	/** Closes the current year (deaths, births, ageing, urbanisation, labour status). */
	bool AdvanceYear();
	/** F-15: income tax base of the polity for the current year = yearly household income. */
	bool SyncBudget(uint32 Polity, FKodBudgetRegistry& Budget, int64* OutBase = nullptr);
	/**
	 * Registers the provinces of a polity and seeds each with inhabitants from
	 * the model defaults (age structure, rates, economy; marked estimated).
	 * Starts the registry at Year when it is still empty. Returns the number of
	 * new regions.
	 */
	int32 RegisterFromMap(uint32 Polity, const TArray<FKodPopRegionSeed>& Seeds, int32 Year);
	/** Splits Persons into the model age structure (half male, rest female). */
	static void ModelPyramid(uint64 Persons, uint64 (&Males)[KodPop::AgeBands], uint64 (&Females)[KodPop::AgeBands]);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);

	KodPopulation* Handle = nullptr;
	EKodPopulationTab Tab = EKodPopulationTab::Demography;
	uint32 SelectedRegion = 0;
	FText Message;
	FOnChanged ChangedDelegate;
};
