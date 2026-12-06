// F-16 commodities, markets and prices (#26): C++ adapter over kod_market_*
// plus presentation state of the market panel. All rules (stock balance,
// substitution, damped price finding, basket index, market access, barter)
// live in the Rust crate kod-market; this class forwards commands and reads
// the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodMarket;
class FKodPopulationRegistry;

/** Stable tags of the core. */
namespace KodMkt
{
	constexpr int32 Consumers = 4;
	/** Category: raw, food, intermediate, goods. */
	constexpr uint8 Raw = 0;
	constexpr uint8 Food = 1;
	constexpr uint8 Intermediate = 2;
	constexpr uint8 Goods = 3;
	/** Supply source. */
	constexpr uint8 Production = 0;
	constexpr uint8 Import = 1;
	/** Consumer. */
	constexpr uint8 Households = 0;
	constexpr uint8 Industry = 1;
	constexpr uint8 State = 2;
	constexpr uint8 Export = 3;
	/** Index value of the base (100 %). */
	constexpr int64 IndexBase = 10000;
}

struct KINGSOFDAWNSIMULATION_API FKodCommodityInfo
{
	uint32 Id = 0;
	FString Name;
	uint8 Category = 0;
	FString Unit;
	int64 BasePrice = 0;
	uint64 BasketWeight = 0;
	uint32 Substitute = 0;
	int32 SubstitutionBp = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodMarketInfo
{
	uint32 Id = 0;
	FString Name;
	bool bMoney = true;
	TArray<uint32> Access;
	int64 Index = KodMkt::IndexBase;
	int64 InflationBp = 0;
};

/** Stock balance of the last closed month. */
struct KINGSOFDAWNSIMULATION_API FKodStockBalance
{
	uint64 Opening = 0;
	uint64 Seeded = 0;
	uint64 Produced = 0;
	uint64 Imported = 0;
	uint64 ShippedIn = 0;
	uint64 ShippedOut = 0;
	uint64 Demanded = 0;
	int64 Substituted = 0;
	uint64 Consumed[KodMkt::Consumers] = {};
	uint64 ConsumedTotal = 0;
	uint64 Unmet = 0;
	/** -1 without a closed month. */
	int64 Closing = -1;
};

/** Situation of one commodity in the scope (market or polity). */
struct KINGSOFDAWNSIMULATION_API FKodCommoditySituation
{
	uint32 Commodity = 0;
	uint64 Stock = 0;
	int64 Price = 0;
	int64 PreviousPrice = 0;
	uint64 Supply = 0;
	uint64 Demand = 0;
	FKodStockBalance Last;
};

struct KINGSOFDAWNSIMULATION_API FKodIndexPoint
{
	int32 Year = 0;
	int32 Month = 0;
	int64 Index = KodMkt::IndexBase;
};

/** Snapshot of a polity (Market 0) or one market. */
struct KINGSOFDAWNSIMULATION_API FKodMarketView
{
	bool bValid = false;
	int32 Year = 0;
	int32 Month = 0;
	bool bSandbox = false;
	uint32 Numeraire = 0;
	uint32 Market = 0;
	TArray<FKodCommodityInfo> Commodities;
	TArray<FKodMarketInfo> Markets;
	TArray<FKodCommoditySituation> Summary;
	int64 Index = KodMkt::IndexBase;
	int64 InflationBp = 0;
	/** Last closed month; Year 0 = none. */
	int32 LastYear = 0;
	int32 LastMonth = 0;
	TArray<FKodIndexPoint> History;
	int32 Errors = 0;
	const FKodCommodityInfo* FindCommodity(uint32 Id) const { return Commodities.FindByPredicate([Id](const FKodCommodityInfo& C) { return C.Id == Id; }); }
	const FKodMarketInfo* FindMarket(uint32 Id) const { return Markets.FindByPredicate([Id](const FKodMarketInfo& M) { return M.Id == Id; }); }
	const FKodCommoditySituation* Situation(uint32 Id) const { return Summary.FindByPredicate([Id](const FKodCommoditySituation& S) { return S.Commodity == Id; }); }
};

/** One market to open from the map (population region or province). */
struct KINGSOFDAWNSIMULATION_API FKodMarketSeed
{
	uint32 Id = 0;
	FString Name;
};

enum class EKodMarketTab : uint8
{
	Goods,
	Prices,
	Stocks,
};

class KINGSOFDAWNSIMULATION_API FKodMarketRegistry
{
public:
	FKodMarketRegistry() = default;
	~FKodMarketRegistry();
	FKodMarketRegistry(const FKodMarketRegistry&) = delete;
	FKodMarketRegistry& operator=(const FKodMarketRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for read-only links of other domains (F-21). */
	KodMarket* GetHandle() const { return Handle; }

	/** Snapshot of a polity (Market 0) or one market. */
	FKodMarketView View(uint32 Polity, uint32 Market = 0) const;
	const FText& GetMessage() const { return Message; }

	EKodMarketTab GetTab() const { return Tab; }
	void SetTab(EKodMarketTab NewTab);
	/** Market shown by the panel (0 = all markets of the polity). */
	uint32 GetMarket() const { return SelectedMarket; }
	void SetMarket(uint32 Market);
	/** Commodity selected in the panel (0 = first). */
	uint32 GetCommodity() const { return SelectedCommodity; }
	void SetCommodity(uint32 Commodity);

	static FText CategoryName(uint8 Category);
	static FText ConsumerName(uint8 Consumer);
	/** "48 KDS / t" (money) or "1,25 Getreide / t" (barter, relative to the numeraire). */
	static FText PriceText(int64 Price, const FString& Unit, bool bMoney = true, int64 NumerairePrice = 0, const FString& Numeraire = FString());
	/** "124.000 t". */
	static FText UnitsText(uint64 Units, const FString& Unit);
	/** "104,5" from an index (10 000 = 100). */
	static FText IndexText(int64 Index);
	/** "+4,5 %" from basis points. */
	static FText ChangeText(int64 Bp);
	/** "März 1936". */
	static FText PeriodText(int32 Year, int32 Month);

	// Commands; return true when applied.
	bool SetStart(int32 Year, int32 Month);
	bool AddCommodity(uint32 Id, const FString& Name, uint8 Category, const FString& Unit, int64 BasePrice, uint64 BasketWeight);
	bool SetSubstitute(uint32 Commodity, uint32 Substitute, int32 ShareBp);
	bool AddMarket(uint32 Id, const FString& Name, uint32 Polity, bool bMoney);
	bool SetAccess(uint32 A, uint32 B, bool bOpen);
	bool SetMoney(uint32 Market, bool bMoney);
	bool Seed(uint32 Market, uint32 Commodity, uint64 Amount);
	bool Supply(uint32 Market, uint32 Commodity, uint64 Amount, uint8 Source);
	bool Demand(uint32 Market, uint32 Commodity, uint64 Amount, uint8 Consumer);
	bool Ship(uint32 From, uint32 To, uint32 Commodity, uint64 Amount);
	/** Settles all markets and starts the next month. */
	bool ClearPeriod();
	bool SetSandbox(bool bOn, const FString& Reason);
	/** F-19: household demand of the month from the population; returns the number of orders. */
	int32 SyncPopulation(uint32 Polity, const FKodPopulationRegistry& Population);
	/**
	 * Opens the game's commodity catalogue (if empty) and one market per seed,
	 * linked in a chain; money markets unless the epoch rules demand barter.
	 * Starts the registry at the year when it is still empty. Returns the
	 * number of new markets.
	 */
	int32 OpenMarkets(uint32 Polity, const TArray<FKodMarketSeed>& Seeds, int32 Year);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);

	KodMarket* Handle = nullptr;
	EKodMarketTab Tab = EKodMarketTab::Goods;
	uint32 SelectedMarket = 0;
	uint32 SelectedCommodity = 0;
	FText Message;
	FOnChanged ChangedDelegate;
};
