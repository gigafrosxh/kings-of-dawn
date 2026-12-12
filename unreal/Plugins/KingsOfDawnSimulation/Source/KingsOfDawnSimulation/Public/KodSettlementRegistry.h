// F-21 city building, housing and buildings (#31): C++ adapter over
// kod_settlement_* plus presentation state of the city building panel. All
// rules (costs, build time, capacity after completion, terrain, land use,
// build queue, population movement) live in the Rust crate kod-settlement;
// this class forwards commands and reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodSettlement;
class FKodPopulationRegistry;
class FKodBudgetRegistry;
class FKodMarketRegistry;
class FKodGeoEditor;

/** Stable tags of the core. */
namespace KodSet
{
	constexpr int32 Categories = 7;
	/** Terrain: plains, hills, mountains, forest, desert, marsh, coast, ocean, ice. */
	constexpr uint8 Plains = 0;
	constexpr uint8 Hills = 1;
	constexpr uint8 Mountains = 2;
	constexpr uint8 Forest = 3;
	constexpr uint8 Desert = 4;
	constexpr uint8 Marsh = 5;
	constexpr uint8 Coast = 6;
	constexpr uint8 Ocean = 7;
	constexpr uint8 Ice = 8;
	/** Category: housing, industry, administration, school, hospital, market, monument. */
	constexpr uint8 Housing = 0;
	constexpr uint8 Industry = 1;
	constexpr uint8 Administration = 2;
	constexpr uint8 School = 3;
	constexpr uint8 Hospital = 4;
	constexpr uint8 Market = 5;
	constexpr uint8 Monument = 6;
	/** Availability: available, terrain, epoch, land, funds, goods, queue full. */
	constexpr uint8 Available = 0;
}

struct KINGSOFDAWNSIMULATION_API FKodBuildingTypeInfo
{
	uint32 Id = 0;
	FString Name;
	uint8 Category = 0;
	int64 Cost = 0;
	TArray<TPair<uint32, uint64>> Inputs;
	int32 Months = 0;
	uint64 LandHa = 0;
	uint64 Capacity = 0;
	uint16 Terrains = 0;
	int32 FromYear = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodSettlementSummary
{
	uint32 Id = 0;
	FString Name;
	uint32 Region = 0;
	uint8 Kind = 0;
	uint64 Population = 0;
	uint64 Housing = 0;
	uint64 Homeless = 0;
	int32 Queue = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodLandInfo
{
	uint8 Terrain = 0;
	uint64 TotalHa = 0;
	uint64 UsedHa = 0;
	uint64 FreeHa = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodConstructionInfo
{
	uint32 Order = 0;
	uint32 Type = 0;
	uint8 Terrain = 0;
	int32 Months = 0;
	int32 MonthsLeft = 0;
	int64 Paid = 0;
	bool bActive = false;
};

struct KINGSOFDAWNSIMULATION_API FKodPaletteInfo
{
	uint32 Type = 0;
	uint8 Availability = 0;
	/** -1 = no terrain. */
	int32 Terrain = -1;
};

struct KINGSOFDAWNSIMULATION_API FKodBuildingCount
{
	uint32 Type = 0;
	uint8 Terrain = 0;
	int32 Count = 0;
};

/** Selected settlement in detail. */
struct KINGSOFDAWNSIMULATION_API FKodSettlementDetail
{
	bool bValid = false;
	uint32 Id = 0;
	FString Name;
	uint32 Region = 0;
	uint8 Kind = 0;
	int32 Slots = 0;
	uint64 Population = 0;
	uint64 HousingCapacity = 0;
	uint64 Housed = 0;
	uint64 Homeless = 0;
	uint64 Vacant = 0;
	uint64 Capacity[KodSet::Categories] = {};
	TArray<FKodBuildingCount> Buildings;
	TArray<FKodLandInfo> Land;
	TArray<FKodConstructionInfo> Queue;
	TArray<FKodPaletteInfo> Palette;
	const FKodPaletteInfo* FindPalette(uint32 Type) const { return Palette.FindByPredicate([Type](const FKodPaletteInfo& P) { return P.Type == Type; }); }
};

struct KINGSOFDAWNSIMULATION_API FKodSettlementMove
{
	int32 Year = 0;
	int32 Month = 0;
	uint32 From = 0;
	uint32 To = 0;
	uint64 People = 0;
};

/** Snapshot of a polity and its selected settlement. */
struct KINGSOFDAWNSIMULATION_API FKodSettlementView
{
	bool bValid = false;
	int32 Year = 0;
	int32 Month = 0;
	bool bSandbox = false;
	TArray<FKodBuildingTypeInfo> Types;
	int64 Funds = 0;
	TArray<TPair<uint32, uint64>> Goods;
	TArray<FKodSettlementSummary> Settlements;
	FKodSettlementDetail Selected;
	TArray<FKodSettlementMove> Movements;
	int32 Errors = 0;
	const FKodBuildingTypeInfo* FindType(uint32 Id) const { return Types.FindByPredicate([Id](const FKodBuildingTypeInfo& T) { return T.Id == Id; }); }
	const FKodSettlementSummary* FindSettlement(uint32 Id) const { return Settlements.FindByPredicate([Id](const FKodSettlementSummary& S) { return S.Id == Id; }); }
};

/** One settlement to found from the map (population region or province). */
struct KINGSOFDAWNSIMULATION_API FKodSettlementSeed
{
	uint32 Id = 0;
	FString Name;
	uint64 Population = 0;
};

enum class EKodSettlementTab : uint8
{
	Cities,
	Palette,
	Housing,
};

class KINGSOFDAWNSIMULATION_API FKodSettlementRegistry
{
public:
	FKodSettlementRegistry() = default;
	~FKodSettlementRegistry();
	FKodSettlementRegistry(const FKodSettlementRegistry&) = delete;
	FKodSettlementRegistry& operator=(const FKodSettlementRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for adapters of other domains (F-17 reads labour and jobs). */
	KodSettlement* GetHandle() const { return Handle; }
	/** State for the game save (kod_settlement_save, #167). */
	bool SaveState(TArray<uint8>& Out) const;
	/**
	 * Checks a saved state (nullptr: none saved, an empty registry) and returns
	 * the step that replaces the registry with it; empty when rejected.
	 */
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	/** Snapshot of a polity and a settlement (0 = the panel's selection, else the first). */
	FKodSettlementView View(uint32 Polity, uint32 Settlement = 0) const;
	const FText& GetMessage() const { return Message; }

	EKodSettlementTab GetTab() const { return Tab; }
	void SetTab(EKodSettlementTab NewTab);
	uint32 GetSettlement() const { return SelectedSettlement; }
	void SetSettlement(uint32 Settlement);
	/** Building type picked for the next order (0 = first). */
	uint32 GetBuilding() const { return SelectedBuilding; }
	void SetBuilding(uint32 Building);

	static FText CategoryName(uint8 Category);
	static FText TerrainName(uint8 Terrain);
	static FText KindName(uint8 Kind);
	static FText AvailabilityText(uint8 Availability);
	static FText MonthsText(int32 Months);
	/** Dative after "in"/"von": "1 Monat", "12 Monaten" (#180). */
	static FText MonthsDativeText(int32 Months);
	static FText MoneyText(int64 Amount);
	/** "500 Einwohner" etc. by category. */
	static FText CapacityText(uint8 Category, uint64 Capacity);

	// Commands; return true when applied.
	bool SetStart(int32 Year, int32 Month);
	bool AddBuildingType(const FKodBuildingTypeInfo& Type);
	bool Found(uint32 Id, const FString& Name, uint32 Polity, uint32 Region, uint64 Population, const TArray<TPair<uint8, uint64>>& Land);
	/** Founds in a map unit: land from the terrain of its cells (default land without cells or map). */
	bool FoundInUnit(uint32 Id, const FString& Name, uint32 Polity, uint32 Unit, uint64 Population, const FKodGeoEditor* Geo);
	bool AddLand(uint32 Settlement, uint8 Terrain, uint64 Hectares);
	bool SetPopulation(uint32 Settlement, uint64 Population);
	bool SetFunds(uint32 Polity, int64 Funds);
	bool SetGoods(uint32 Polity, uint32 Commodity, uint64 Units);
	bool Build(uint32 Settlement, uint32 Building, uint8 Terrain);
	/** Orders a building on the first allowed terrain with free land (palette); false with a message otherwise. */
	bool BuildOnPalette(uint32 Polity, uint32 Settlement, uint32 Building);
	/** Hands a settlement to another polity (province changed owner). */
	bool Transfer(uint32 Settlement, uint32 Polity);
	bool Cancel(uint32 Order);
	bool Prioritise(uint32 Order);
	bool Demolish(uint32 Settlement, uint32 Building, uint8 Terrain);
	/** Builds for one month, moves people, starts the next month. */
	bool AdvanceMonth();
	bool SetSandbox(bool bOn, const FString& Reason);
	/** F-19: inhabitants of the settlements from their population regions; returns the number set. */
	int32 SyncPopulation(uint32 Polity, const FKodPopulationRegistry& Population);
	/** F-15: funds from the cash of the polity's treasury. */
	bool SyncBudget(uint32 Polity, const FKodBudgetRegistry& Budget);
	/** F-16: goods from the stocks of the polity's markets. */
	bool SyncMarket(uint32 Polity, const FKodMarketRegistry& Markets);
	/**
	 * Adds the game's building catalogue (if empty) and founds one settlement per
	 * seed (map unit). Its land follows the terrain of the unit's cells in `Geo`;
	 * without cells or map the game's default land applies (plains, hills,
	 * forest). Starts the registry at the year when it is still empty. Returns
	 * the number founded.
	 */
	int32 FoundSettlements(uint32 Polity, const TArray<FKodSettlementSeed>& Seeds, int32 Year, const FKodGeoEditor* Geo = nullptr);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	/**
	 * Code by reference: it is read only inside, after the FFI call in the
	 * Status argument ran (argument evaluation order is unspecified, #170).
	 */
	bool Finish(EKodStatus Status, const uint32& Code);

	KodSettlement* Handle = nullptr;
	EKodSettlementTab Tab = EKodSettlementTab::Cities;
	uint32 SelectedSettlement = 0;
	uint32 SelectedBuilding = 0;
	FText Message;
	FOnChanged ChangedDelegate;
};
