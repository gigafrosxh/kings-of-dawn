#pragma once

#include "CoreMinimal.h"

struct KodEnvironment;
class FKodMarketRegistry;

/** A crop on a region's fields. */
struct KINGSOFDAWNSIMULATION_API FKodEnvCrop
{
	uint8 Kind = 0;
	int64 Area = 0;
	/** Harvest of the last year, tonnes. */
	int64 Harvest = 0;
};

/** One month of the last simulated year. */
struct KINGSOFDAWNSIMULATION_API FKodEnvMonth
{
	/** Tenths of a degree Celsius. */
	int32 Temperature = 0;
	/** Millimetres. */
	int32 Precipitation = 0;
	/** Soil moisture, per mille. */
	int32 Moisture = 0;
	/** Water reserve, thousand m³. */
	int64 Water = 0;
	/** Harvest forecast at month end, tonnes. */
	int64 Forecast = 0;
};

/** A region (climate cell). */
struct KINGSOFDAWNSIMULATION_API FKodEnvRegion
{
	uint32 Id = 0;
	FString Name;
	uint8 Climate = 0;
	int64 Area = 0;
	int64 Cropland = 0;
	int64 Free = 0;
	int32 Fertility = 0;
	int32 Moisture = 0;
	int64 Water = 0;
	int64 Capacity = 0;
	int32 WaterShare = 0;
	int32 Irrigation = 0;
	int32 Fertiliser = 0;
	bool bRotation = false;
	int64 Forest = 0;
	int64 Unprotected = 0;
	int64 Logging = 0;
	int64 Planting = 0;
	int32 Protected = 0;
	bool bFilters = false;
	int32 Air = 0;
	int32 WaterPollution = 0;
	int32 PendingLoss = 0;
	int64 Harvest = 0;
	int64 Potential = 0;
	int64 Forecast = 0;
	/** Spread of the forecast, per mille. */
	int32 Spread = 0;
	int32 DroughtRisk = 0;
	int32 Weather = 0;
	/** Kt (model). */
	int64 Emissions = 0;
	TArray<FKodEnvCrop> Crops;
	TArray<FKodEnvMonth> Months;
};

/** An exhaustible deposit. */
struct KINGSOFDAWNSIMULATION_API FKodEnvDeposit
{
	uint32 Id = 0;
	uint32 Region = 0;
	FString Name;
	uint8 Kind = 0;
	/** Kt. */
	int64 Reserve = 0;
	int64 Initial = 0;
	int64 Extraction = 0;
	int64 Extracted = 0;
	/** -1: no extraction. */
	int64 YearsLeft = -1;
	bool bExhausted = false;
	int32 Exhausted = 0;
};

/** A natural disaster. */
struct KINGSOFDAWNSIMULATION_API FKodEnvDisaster
{
	uint32 Id = 0;
	uint32 Region = 0;
	uint8 Kind = 0;
	int32 Year = 0;
	int32 Loss = 0;
	bool bManual = false;
};

/** National record of a simulated year. */
struct KINGSOFDAWNSIMULATION_API FKodEnvRecord
{
	int32 Year = 0;
	int64 Harvest = 0;
	int64 Potential = 0;
	int32 Weather = 0;
	int64 Emissions = 0;
	int64 Forest = 0;
	int32 Water = 0;
	int32 Fertility = 0;
	int32 Warming = 0;
	int32 Disasters = 0;
};

/** Snapshot of the environment registry. */
struct KINGSOFDAWNSIMULATION_API FKodEnvironmentView
{
	int32 Year = 0;
	uint8 Mode = 0;
	/** Model warming, tenths of a degree. */
	int32 Warming = 0;
	int64 Cumulative = 0;
	/** Spread of the national forecast, per mille. */
	int32 Spread = 0;
	int32 MeteorologySince = 0;
	int32 MeasuredSince = 0;
	int32 FertiliserSince = 0;
	int32 RotationSince = 0;
	int32 ReservoirSince = 0;
	int32 FiltersSince = 0;
	int64 Harvest = 0;
	int64 Forecast = 0;
	int64 ForecastLow = 0;
	int64 ForecastHigh = 0;
	int32 Moisture = 0;
	int32 WaterShare = 0;
	int32 DroughtRisk = 0;
	int64 Emissions = 0;
	int32 Air = 0;
	int32 WaterPollution = 0;
	int64 Forest = 0;
	int32 ForestShare = 0;
	int32 Protected = 0;
	int32 Fertility = 0;
	int64 Cropland = 0;
	int32 ActiveDeposits = 0;
	int32 ExhaustedDeposits = 0;
	/** Market supply per month from the last harvest, tonnes. */
	int64 GrainSupply = 0;
	int64 PotatoSupply = 0;
	/** First year of each crop in realism (index = kind). */
	TArray<int32> CropSince;
	/** First year of extraction of each resource in realism (index = kind). */
	TArray<int32> ResourceSince;
	TArray<FKodEnvRegion> Regions;
	TArray<FKodEnvDeposit> Deposits;
	TArray<FKodEnvDisaster> Disasters;
	TArray<FKodEnvRecord> History;
	TArray<FString> Log;
	int32 Errors = 0;
	FText Error;

	const FKodEnvRegion* FindRegion(uint32 Id) const { return Regions.FindByPredicate([Id](const FKodEnvRegion& R) { return R.Id == Id; }); }
	const FKodEnvDeposit* FindDeposit(uint32 Id) const { return Deposits.FindByPredicate([Id](const FKodEnvDeposit& D) { return D.Id == Id; }); }
	FString RegionName(uint32 Id) const;
};

/**
 * F-25 environment, climate and agriculture (#35). Weather, soil, harvests
 * and forecasts, water, forests, deposits, emissions and disasters live in
 * Rust (kod-environment); this registry only forwards commands and parses the
 * JSON view. It starts with the fictional example state in the game year,
 * simulates one year per game year and travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodEnvironmentRegistry
{
public:
	enum EClimate : uint8 { Oceanic = 0, Continental, Mediterranean, Alpine, Arid };
	enum ECrop : uint8 { Wheat = 0, Rye, Barley, Potato, Maize, SugarBeet };
	enum EResource : uint8 { Coal = 0, IronOre, Copper, Oil, Gas };
	enum EDisaster : uint8 { Drought = 0, Flood, Storm, Wildfire, Pest };
	enum EGood : uint8 { Grain = 0, Potatoes };
	/** Commodities of the game's market catalogue (F-16). */
	static constexpr uint32 MarketGrain = 1;
	static constexpr uint32 MarketPotatoes = 6;

	FKodEnvironmentRegistry() = default;
	~FKodEnvironmentRegistry();
	FKodEnvironmentRegistry(const FKodEnvironmentRegistry&) = delete;
	FKodEnvironmentRegistry& operator=(const FKodEnvironmentRegistry&) = delete;

	/** Example state in `Year` (the year before is simulated once). */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodEnvironmentView View() const;

	bool SetCrop(uint32 Region, uint8 Kind, int64 Area);
	bool SetIrrigation(uint32 Region, int32 Share);
	bool SetFertiliser(uint32 Region, int32 Level);
	bool SetRotation(uint32 Region, bool bOn);
	bool SetLogging(uint32 Region, int64 Hectares);
	bool SetPlanting(uint32 Region, int64 Hectares);
	bool SetProtected(uint32 Region, int32 Share);
	bool SetFilters(uint32 Region, bool bOn);
	bool BuildReservoir(uint32 Region, int64 Capacity);
	bool SetExtraction(uint32 Deposit, int64 Extraction);
	/** Sandbox: a disaster hits the next harvest; returns its id (0: rejected). */
	uint32 TriggerDisaster(uint32 Region, uint8 Kind, int32 Loss, const FString& Reason);
	bool SetMode(uint8 Mode);
	/** Simulates the next year now (the game clock calls SyncToYear instead). */
	bool AdvanceYear(uint64 Seed);
	/** Market supply per month of a good from the last harvest, tonnes. */
	int64 MonthlySupply(uint8 Good) const;
	/**
	 * F-16: places the monthly grain and potato supply of the last harvest as
	 * production on `Market` of `Markets`. Returns the grain placed (0: none).
	 */
	int64 SupplyMarket(FKodMarketRegistry& Markets, uint32 Market) const;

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

	static FText ClimateName(uint8 Climate);
	static FText CropName(uint8 Kind);
	static FText ResourceName(uint8 Kind);
	static FText DisasterName(uint8 Kind);
	/** "Niedrig", "Mittel" or "Hoch". */
	static FText RiskName(int32 Risk);
	/** Seed of a game year. */
	static uint64 SeedOf(int32 Year);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodEnvironment* Handle = nullptr;
	bool bReseed = false;
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
