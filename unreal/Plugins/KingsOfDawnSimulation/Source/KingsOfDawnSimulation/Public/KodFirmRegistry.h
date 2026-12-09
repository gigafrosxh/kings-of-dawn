// F-17 firms, production and supply chains (#27): C++ adapter over kod_firm_*
// plus presentation state of the firms panel. All rules (production limited
// by capacity, labour, inputs and funds, wages, interest, insolvency with
// booked write-offs, ownership changes) live in the Rust crate kod-firm; this
// class forwards commands and reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodFirm;
class FKodSettlementRegistry;
class FKodMarketRegistry;
class FKodBudgetRegistry;

/** Stable tags of the core. */
namespace KodFirmTag
{
	/** Party kinds: polity, person, workers (id 0), market (id 0), bank. */
	constexpr uint8 Polity = 0;
	constexpr uint8 Person = 1;
	constexpr uint8 Workers = 2;
	constexpr uint8 Market = 3;
	constexpr uint8 Bank = 4;
	/** Firm kinds: state, private, cooperative, mixed. */
	constexpr uint8 State = 0;
	constexpr uint8 Private = 1;
	constexpr uint8 Cooperative = 2;
	constexpr uint8 Mixed = 3;
	/** Status: active, insolvent. */
	constexpr uint8 Active = 0;
	constexpr uint8 Insolvent = 1;
	/** Availability: available, epoch, funds, insolvent. */
	constexpr uint8 Available = 0;
}

struct KINGSOFDAWNSIMULATION_API FKodRecipeInfo
{
	uint32 Id = 0;
	FString Name;
	TArray<TPair<uint32, uint64>> Inputs;
	TArray<TPair<uint32, uint64>> Outputs;
	uint64 Workers = 0;
	uint64 BatchesPerMachine = 0;
	int64 MachineCost = 0;
	int32 FromYear = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodFirmSummary
{
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	uint8 Status = 0;
	int64 Cash = 0;
	int64 Equity = 0;
	int64 Profit = 0;
	int32 Facilities = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodFacilityInfo
{
	uint32 Id = 0;
	uint32 Settlement = 0;
	uint32 Recipe = 0;
	uint32 Machines = 0;
	uint64 Capacity = 0;
	uint64 Jobs = 0;
	uint64 Hired = 0;
	uint64 Workers = 0;
	uint64 Batches = 0;
	/** Machine capacity of the last month (#200); Capacity is the current one. */
	uint64 MonthCapacity = 0;
	/** -1 before the first month; else capacity, labour, inputs, funds, epoch. */
	int32 Limit = -1;
};

struct KINGSOFDAWNSIMULATION_API FKodParty
{
	uint8 Kind = 0;
	uint32 Id = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodFirmOwner
{
	FKodParty Party;
	int32 ShareBp = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodFirmLoan
{
	uint32 Id = 0;
	FKodParty Creditor;
	int64 Principal = 0;
	int32 RateBp = 0;
	int64 Interest = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodOwnershipChange
{
	int32 Year = 0;
	int32 Month = 0;
	FKodParty From;
	FKodParty To;
	int32 ShareBp = 0;
	int64 Price = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodFirmBooking
{
	int32 Year = 0;
	int32 Month = 0;
	uint8 Kind = 0;
	FKodParty Party;
	uint32 Commodity = 0;
	uint64 Units = 0;
	int64 Amount = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodSiteInfo
{
	uint32 Settlement = 0;
	uint64 Labour = 0;
	uint64 Jobs = 0;
	uint64 Workforce = 0;
};

/** Selected firm in detail. */
struct KINGSOFDAWNSIMULATION_API FKodFirmDetail
{
	bool bValid = false;
	uint32 Id = 0;
	FString Name;
	uint8 Kind = 0;
	uint8 Status = 0;
	int64 Wage = 0;
	TArray<FKodFirmOwner> Owners;
	TArray<TPair<uint32, uint64>> Stock;
	TArray<FKodFacilityInfo> Facilities;
	TArray<FKodFirmLoan> Loans;
	/** Balance sheet at market prices. */
	int64 Cash = 0, Inventory = 0, MachineValue = 0, Assets = 0, Debt = 0, Equity = 0;
	/** Income statement of the last month. */
	int64 Revenue = 0, InputCost = 0, Wages = 0, Interest = 0, Profit = 0;
	/** Recipe and availability. */
	TArray<TPair<uint32, uint8>> Palette;
	TArray<FKodOwnershipChange> Ownership;
	TArray<FKodFirmBooking> Bookings;
	uint64 Workers() const;
	/** Batches of the last month over capacity, percent (0 without capacity). */
	int32 Utilisation() const;
	uint8 AvailabilityOf(uint32 Recipe) const;
};

/** Snapshot of a polity and its selected firm. */
struct KINGSOFDAWNSIMULATION_API FKodFirmView
{
	bool bValid = false;
	int32 Year = 0;
	int32 Month = 0;
	bool bSandbox = false;
	TArray<FKodRecipeInfo> Recipes;
	TArray<TPair<uint32, int64>> Prices;
	TArray<FKodSiteInfo> Sites;
	TArray<FKodFirmSummary> Firms;
	FKodFirmDetail Selected;
	int32 Errors = 0;
	const FKodRecipeInfo* FindRecipe(uint32 Id) const { return Recipes.FindByPredicate([Id](const FKodRecipeInfo& R) { return R.Id == Id; }); }
	const FKodSiteInfo* FindSite(uint32 Id) const { return Sites.FindByPredicate([Id](const FKodSiteInfo& S) { return S.Settlement == Id; }); }
	/** Price of a commodity, -1 without price. */
	int64 PriceOf(uint32 Commodity) const;
};

enum class EKodFirmTab : uint8
{
	Firms,
	Production,
	Chains,
};

class KINGSOFDAWNSIMULATION_API FKodFirmRegistry
{
public:
	FKodFirmRegistry() = default;
	~FKodFirmRegistry();
	FKodFirmRegistry(const FKodFirmRegistry&) = delete;
	FKodFirmRegistry& operator=(const FKodFirmRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }

	/** Snapshot of a polity and a firm (0 = the panel's selection, else the first). */
	FKodFirmView View(uint32 Polity, uint32 Firm = 0) const;
	const FText& GetMessage() const { return Message; }

	EKodFirmTab GetTab() const { return Tab; }
	void SetTab(EKodFirmTab NewTab);
	uint32 GetFirm() const { return SelectedFirm; }
	void SetFirm(uint32 Firm);
	/** Recipe picked for the next facility (0 = first). */
	uint32 GetRecipe() const { return SelectedRecipe; }
	void SetRecipe(uint32 Recipe);
	/** Settlement picked for the next facility (0 = first site). */
	uint32 GetPlace() const { return SelectedPlace; }
	void SetPlace(uint32 Settlement);

	static FText KindName(uint8 Kind);
	static FText LimitText(int32 Limit, const FKodRecipeInfo* Recipe);
	static FText AvailabilityText(uint8 Availability);
	static FText BookingName(uint8 Kind);
	static FText PartyText(const FKodParty& Party);
	/** Name of a commodity of the game's market catalogue. */
	static FText CommodityName(uint32 Commodity);
	/** "30 Kohle + 10 Holz" (or "–" when empty). */
	static FText GoodsText(const TArray<TPair<uint32, uint64>>& Goods);
	static FText MoneyText(int64 Amount);
	static FText ShareText(int32 ShareBp);

	// Commands; return true when applied.
	bool SetStart(int32 Year, int32 Month);
	bool AddRecipe(const FKodRecipeInfo& Recipe);
	bool Found(uint32 Id, const FString& Name, uint32 Polity, const TArray<TPair<FKodParty, int64>>& Owners, int64 Wage);
	bool SetSite(uint32 Settlement, uint64 Labour, uint64 Jobs);
	/** Price of a commodity in a polity's market. */
	bool SetPrice(uint32 Polity, uint32 Commodity, int64 Price);
	/** Builds a facility; returns its id (0 if rejected). */
	uint32 BuildFacility(uint32 Firm, uint32 Settlement, uint32 Recipe, uint32 Machines);
	bool Invest(uint32 Facility, uint32 Machines);
	bool CloseFacility(uint32 Facility);
	bool Hire(uint32 Facility, uint64 Workers);
	bool SetWage(uint32 Firm, int64 Wage);
	bool Borrow(uint32 Firm, const FKodParty& Creditor, int64 Amount, int32 RateBp);
	bool Repay(uint32 Loan, int64 Amount);
	bool TransferShares(uint32 Firm, const FKodParty& From, const FKodParty& To, int32 ShareBp, int64 Price);
	bool Privatise(uint32 Firm, const FKodParty& Buyer, int64 Price);
	bool Nationalise(uint32 Firm, uint32 Polity, int64 Price);
	bool Liquidate(uint32 Firm);
	/** Produces, trades and pays for one month and starts the next. */
	bool AdvanceMonth();
	bool SetSandbox(bool bOn, const FString& Reason);
	/** F-21/F-19: labour and industry jobs of the polity's settlements; returns the number of sites. */
	int32 SyncSettlements(uint32 Polity, const FKodSettlementRegistry& Settlements);
	/** F-16: prices of the polity's markets. */
	bool SyncMarket(uint32 Polity, const FKodMarketRegistry& Markets);
	/**
	 * Adds the game's recipes (if none) and starts the registry at the year
	 * while it is still empty; gives the polity the catalogue prices while it
	 * has none. Recipes use the goods of the game's market catalogue (game
	 * values, not historical figures).
	 */
	void EnsureRecipes(int32 Year, uint32 Polity);
	/** Founds a firm with a free id (recipes added first); returns its id, 0 if rejected. */
	uint32 FoundFirm(const FString& Name, uint32 Polity, const TArray<TPair<FKodParty, int64>>& Owners, int64 Wage, int32 Year);

	/**
	 * Founds a state firm whose capital the polity pays from its treasury
	 * (F-15, line "Sonstiges"); without the payment no firm is founded, and a
	 * rejected founding reverses the payment. Returns the firm's id, 0 if rejected.
	 */
	uint32 FoundStateFirm(const FString& Name, uint32 Polity, int64 Capital, int64 Wage, int32 Year, FKodBudgetRegistry& Budget);
	/** Nationalises a firm; the polity pays the compensation from its treasury (F-15) and a rejection reverses it. */
	bool NationaliseFunded(uint32 Firm, uint32 Polity, int64 Price, FKodBudgetRegistry& Budget);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	/** Code by reference: read only after the FFI call in the Status argument ran (#170). */
	bool Finish(EKodStatus Status, const uint32& Code);
	/** Reverses the payment booked after journal entry `After`; the message keeps the reason (and a failed reversal). */
	bool RefundPayment(FKodBudgetRegistry& Budget, uint32 Polity, uint32 After, const FString& Memo, FText Why);

	KodFirm* Handle = nullptr;
	EKodFirmTab Tab = EKodFirmTab::Firms;
	uint32 SelectedFirm = 0;
	uint32 SelectedRecipe = 0;
	uint32 SelectedPlace = 0;
	/** Polities whose prices were seeded or synchronised (catalogue prices are seeded once). */
	TSet<uint32> PricedPolities;
	uint32 NextFirmId = 1;
	FText Message;
	FOnChanged ChangedDelegate;
};
