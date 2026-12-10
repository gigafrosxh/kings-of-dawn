#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodCurrency;
class FKodMarketRegistry;

// Tags from kod_ffi.h.
enum class EKodCurrencyRegime : uint8
{
	Metal, GoldStandard, Commodity, Flexible, Peg, Union, Barter
};

enum class EKodCurrencyReserve : uint8
{
	Gold, Silver, ForeignExchange
};

struct FKodCurrencyPolicy
{
	EKodCurrencyRegime Regime = EKodCurrencyRegime::Flexible;
	uint32 Value = 0; // Metal parity or commodity ID.
	EKodCurrencyReserve Metal = EKodCurrencyReserve::Gold;
	FString Anchor;
	FString AnchorRate = TEXT("1");
};

struct FKodCurrencyReserveInfo
{
	EKodCurrencyReserve Asset = EKodCurrencyReserve::Gold;
	FString Currency;
	int64 Amount = 0;
};

struct FKodCurrencyPayments
{
	int32 Year = 0;
	int32 Month = 0;
	FString Currency;
	int64 Trade = 0;
	int64 ReportedCapital = 0;
	int64 SettlementCapital = 0;
	int64 CapitalAccount = 0;
	int64 ReserveChange = 0;
	int64 Total = 0;
};

struct FKodCurrencyView
{
	FText Error;
	int32 Year = 0;
	int32 Month = 0;
	bool bSandbox = false;
	bool bBarterAvailable = false;
	bool bCanSetQuote = false;
	bool bSupplyAdjustable = false;
	FText SetQuoteReason;
	bool bHasPolity = false;
	FString Code;
	FString Name;
	TArray<FString> AdoptableCodes;
	TArray<EKodCurrencyRegime> AvailableRegimes;
	FKodCurrencyPolicy Policy;
	double Quote = 0;
	int64 MoneySupply = 0;
	int64 CirculationInventory = 0;
	int64 Balance = 0;
	TArray<TPair<FString, int64>> Wallet;
	uint16 PolicyRateBp = 0;
	TArray<FKodCurrencyReserveInfo> Reserves;
	TOptional<FKodCurrencyPayments> Payments;
};

/** Owns the standalone Rust registry and forwards monetary policy commands. */
class KINGSOFDAWNSIMULATION_API FKodCurrencyRegistry
{
public:
	FKodCurrencyRegistry() = default;
	~FKodCurrencyRegistry();
	FKodCurrencyRegistry(const FKodCurrencyRegistry&) = delete;
	FKodCurrencyRegistry& operator=(const FKodCurrencyRegistry&) = delete;

	bool Create(int32 Year, bool bSandbox = false);
	FKodCurrencyView View(uint32 Polity) const;

	bool CreateCurrency(uint32 Polity, const FString& Code, const FString& Name);
	bool AdoptCurrency(uint32 Polity, const FString& Code);
	bool AdoptBarter(uint32 Polity);
	bool SetRegime(const FString& Code, const FKodCurrencyPolicy& Policy, const FKodMarketRegistry* Markets = nullptr);
	bool SetPolicyRate(const FString& Code, uint16 RateBp);
	bool SetReserve(const FString& Code, EKodCurrencyReserve Asset, const FString& AssetCurrency, int64 Amount);
	bool IssueCurrency(const FString& Code, int64 Amount);
	bool AllocateCurrency(uint32 Polity, int64 Amount);
	bool SetQuote(const FString& Code, const FString& Rate);
	bool Exchange(uint32 Polity, const FString& From, const FString& To, int64 Amount);
	bool Reform(uint32 Polity, const FString& Successor, const FString& Rate);
	bool FormUnion(const FString& Code, const TArray<uint32>& Members);
	bool AdvanceMonth(const FKodCurrencyView& OpenPeriod);
	bool AdvanceMonth(const FKodCurrencyView& OpenPeriod, uint32 Polity, int64 Trade, int64 Capital);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	KodCurrency* Handle = nullptr;
	FText Message;
	FChanged Changed;
};
