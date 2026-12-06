// F-12 administration, ministries and public services (#22): C++ adapter over
// kod_administration_* plus presentation state of the ministries panel. All
// rules (bookings, performance, corruption, epochs, sandbox log) live in the
// Rust crate kod-administration; this class forwards commands and reads the
// JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodAdministration;
class FKodPersonRegistry;

/** Portfolio tags (stable). */
namespace KodPortfolio
{
	constexpr uint8 Interior = 0;
	constexpr uint8 Finance = 1;
	constexpr uint8 Justice = 2;
	constexpr uint8 Education = 3;
	constexpr uint8 Health = 4;
	constexpr uint8 Defense = 5;
	constexpr uint8 Foreign = 6;
	constexpr uint8 Economy = 7;
	constexpr uint8 Infrastructure = 8;
	constexpr uint8 Count = 9;
}

/** Number of agency function tags (0..=7); 1 = taxation. */
constexpr uint8 KodFunctionCount = 8;

struct KINGSOFDAWNSIMULATION_API FKodAgencyInfo
{
	uint32 Id = 0;
	FString Name;
	uint8 Function = 0;
	int64 Staff = 0;
	int64 StaffNeeded = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodMinistryInfo
{
	uint32 Id = 0;
	uint8 Portfolio = 0;
	FString Name;
	/** Person id, 0 = vacant. */
	uint32 Minister = 0;
	int64 Budget = 0;
	int32 Founded = 0;
	int64 Paid = 0;
	/** MIN_int32 = never settled. */
	int32 PaidYear = MIN_int32;
	int64 Staff = 0;
	int64 StaffNeeded = 0;
	uint8 Staffing = 0;
	uint8 Funding = 0;
	uint8 CorruptionRisk = 0;
	uint8 Performance = 0;
	/** Yearly staff cost. */
	int64 Cost = 0;
	TArray<FKodAgencyInfo> Agencies;
};

struct KINGSOFDAWNSIMULATION_API FKodCapacityInfo
{
	uint8 Capacity = 0;
	uint8 Staffing = 0;
	uint8 Funding = 0;
	uint8 TaxEnforcement = 0;
	uint8 CorruptionRisk = 0;
	int64 Staff = 0;
	int64 StaffNeeded = 0;
	int64 Budget = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodBookingInfo
{
	int32 Year = 0;
	/** 0 Eröffnung, 1 Einlage, 2 Zahlung. */
	uint8 Kind = 0;
	uint32 Ministry = 0;
	int64 Amount = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodServiceInfo
{
	uint32 Polity = 0;
	int64 Treasury = 0;
	int64 Opening = 0;
	int64 Deposits = 0;
	int64 Payments = 0;
	int64 Salary = 0;
	uint8 Corruption = 0;
	uint8 Federalism = 0;
	uint8 Autonomy = 0;
	TArray<int32> Settled;
	FKodCapacityInfo Capacity;
	TArray<FKodMinistryInfo> Ministries;
	/** Latest bookings, oldest first. */
	TArray<FKodBookingInfo> Journal;

	const FKodMinistryInfo* Ministry(uint32 Id) const { return Ministries.FindByPredicate([Id](const FKodMinistryInfo& M) { return M.Id == Id; }); }
	const FKodMinistryInfo* ByPortfolio(uint8 P) const { return Ministries.FindByPredicate([P](const FKodMinistryInfo& M) { return M.Portfolio == P; }); }
	bool IsSettled(int32 Year) const { return Settled.Contains(Year); }
};

struct KINGSOFDAWNSIMULATION_API FKodAdmLogEntry
{
	/** deposit, corruption, mode. */
	FString Kind;
	uint32 Polity = 0;
	int32 Year = 0;
	FString Reason;
};

enum class EKodAdministrationTab : uint8
{
	Administration,
	Staff,
	Budget,
};

class KINGSOFDAWNSIMULATION_API FKodAdministrationRegistry
{
public:
	FKodAdministrationRegistry() = default;
	~FKodAdministrationRegistry();
	FKodAdministrationRegistry(const FKodAdministrationRegistry&) = delete;
	FKodAdministrationRegistry& operator=(const FKodAdministrationRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for other adapters (legislation applies its effects through it). */
	KodAdministration* GetHandle() const { return Handle; }
	/** Re-reads the snapshot after another adapter changed the registry. */
	void Reload() { Refresh(); }

	/** Year in which commands are issued (founding, settlement, log). */
	void SetYear(int32 NewYear) { Year = NewYear; }
	int32 GetYear() const { return Year; }
	const FKodServiceInfo* Find(uint32 Polity) const { return Services.FindByPredicate([Polity](const FKodServiceInfo& S) { return S.Polity == Polity; }); }
	bool IsSandbox() const { return bSandbox; }
	const TArray<FKodAdmLogEntry>& GetLog() const { return Log; }
	int32 GetErrors() const { return Errors; }
	const FText& GetMessage() const { return Message; }

	EKodAdministrationTab GetTab() const { return Tab; }
	void SetTab(EKodAdministrationTab NewTab);

	static FText PortfolioName(uint8 Portfolio);
	/** Default ministry name of a portfolio ("Innenministerium" …). */
	static FString DefaultMinistryName(uint8 Portfolio);
	static FText FunctionName(uint8 Function);
	static FText FederalismName(uint8 Federalism);
	/** "142 Mio." / "9.600" style amount. */
	static FText MoneyText(int64 Amount);

	// Commands; return true when applied.
	bool Establish(uint32 Polity, int64 Treasury, int64 Salary, uint8 Corruption, uint8 Federalism, uint8 Autonomy);
	bool FoundMinistry(uint32 Polity, uint8 Portfolio, const FString& Name, uint32 StaffNeeded, uint32* OutId = nullptr);
	bool DissolveMinistry(uint32 Ministry);
	bool FoundAgency(uint32 Ministry, const FString& Name, uint8 Function, uint32 StaffNeeded, uint32* OutId = nullptr);
	bool CloseAgency(uint32 Agency);
	bool SetStaff(uint32 Agency, uint32 Staff);
	bool SetBudget(uint32 Ministry, int64 Amount);
	/** Person 0 vacates; with a person registry the person must live and belong to the polity. */
	bool AppointMinister(const FKodPersonRegistry* Persons, uint32 Ministry, uint32 Person);
	bool SetSalary(uint32 Polity, int64 Salary);
	bool SetFederalism(uint32 Polity, uint8 Federalism, uint8 Autonomy);
	/** Books the budgets of the current year; `OutPaid` receives the total. */
	bool Settle(uint32 Polity, int64* OutPaid = nullptr);
	bool Deposit(uint32 Polity, int64 Amount, const FString& Reason);
	bool SetCorruption(uint32 Polity, uint8 Corruption, const FString& Reason);
	bool SetSandbox(bool bOn, const FString& Reason);
	bool Abolish(uint32 Polity);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	void Refresh();

	KodAdministration* Handle = nullptr;
	int32 Year = 1936;
	TArray<FKodServiceInfo> Services;
	TArray<FKodAdmLogEntry> Log;
	bool bSandbox = false;
	int32 Errors = 0;
	EKodAdministrationTab Tab = EKodAdministrationTab::Administration;
	FText Message;
	FOnChanged ChangedDelegate;
};
