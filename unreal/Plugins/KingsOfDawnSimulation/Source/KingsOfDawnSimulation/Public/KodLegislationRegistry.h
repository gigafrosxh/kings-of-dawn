// F-10 legislation and law editor (#20): C++ adapter over kod_legislation_*
// plus presentation state of the legislation panel. All rules (parameters,
// votes, effective dates, norm conflicts, effects on F-12) live in the Rust
// crate kod-legislation; this class forwards commands and reads the JSON
// snapshot and preview.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodLegislation;
class FKodAdministrationRegistry;
class FKodConstitutionRegistry;

/** Parameter tags (stable). */
namespace KodLawParam
{
	constexpr uint8 IncomeTax = 0;
	constexpr uint8 MinimumWage = 1;
	constexpr uint8 Schooling = 2;
	constexpr uint8 Conscription = 3;
	constexpr uint8 Count = 4;
}

struct KINGSOFDAWNSIMULATION_API FKodLawClauseInfo
{
	uint8 Parameter = 0;
	int64 Value = 0;
	/** 0 alle, 1 Arbeiter, 2 Arbeitgeber, 3 Kinder, 4 junge Männer, 5 Steuerpflichtige. */
	uint8 Addressee = 0;
	/** 0 = national. */
	uint32 Province = 0;
	uint8 Enforcement = 50;
	/** 0 keine, 1 Geldstrafe, 2 Haft (Monate). */
	uint8 Sanction = 0;
	int64 SanctionValue = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodLawInfo
{
	uint32 Id = 0;
	uint32 Polity = 0;
	FString Title;
	/** draft, introduced, enacted, rejected, withdrawn, repealed. */
	FString Status;
	bool bInForce = false;
	bool bSandbox = false;
	/** "YYYY-MM-DD". */
	FString Effective;
	FString Until;
	int32 VoteYes = -1;
	int32 VoteNo = -1;
	TArray<uint32> Repeals;
	TArray<FKodLawClauseInfo> Clauses;
	bool IsDraft() const { return Status == TEXT("draft"); }
	bool IsIntroduced() const { return Status == TEXT("introduced"); }
	bool IsEnacted() const { return Status == TEXT("enacted") || Status == TEXT("repealed"); }
};

/** Policy in force; -1 = not regulated. */
struct KINGSOFDAWNSIMULATION_API FKodPolicyInfo
{
	int32 IncomeTax = -1;
	int64 MinimumWage = -1;
	int32 Schooling = -1;
	int32 Conscription = -1;
	int64 Get(uint8 Param) const;
};

/** Impact preview of a law on its effective date. */
struct KINGSOFDAWNSIMULATION_API FKodLawPreview
{
	bool bValid = false;
	bool bCivilService = false;
	int64 Salary = 0;
	int64 SalaryFloor = -1;
	int64 SalaryAfter = 0;
	int64 Staff = 0;
	int64 CostNow = 0;
	int64 CostAfter = 0;
	int32 TaxEnforcement = 0;
	int32 EffectiveTax = -1;
	FKodPolicyInfo After;
	TArray<uint32> Conflicts;
};

enum class EKodLegislationTab : uint8
{
	Drafts,
	Active,
	Constitution,
};

class KINGSOFDAWNSIMULATION_API FKodLegislationRegistry
{
public:
	FKodLegislationRegistry() = default;
	~FKodLegislationRegistry();
	FKodLegislationRegistry(const FKodLegislationRegistry&) = delete;
	FKodLegislationRegistry& operator=(const FKodLegislationRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for other adapters (the budget reads the income tax in force). */
	KodLegislation* GetHandle() const { return Handle; }

	/** Current date of the panel (the atlas year, 1 January); policy and in-force flags follow it. */
	void SetYear(int32 Year);
	int32 GetYear() const { return Year; }
	const TArray<FKodLawInfo>& GetLaws() const { return Laws; }
	const FKodLawInfo* Find(uint32 Law) const { return Laws.FindByPredicate([Law](const FKodLawInfo& L) { return L.Id == Law; }); }
	/** Policy in force for a polity at the current date. */
	FKodPolicyInfo Policy(uint32 Polity, int32 Month = 1, int32 Day = 1) const;
	FKodLawPreview Preview(uint32 Law, const FKodAdministrationRegistry* Administration) const;
	bool IsSandbox() const { return bSandbox; }
	int32 GetLogCount() const { return LogCount; }
	int32 GetErrors() const { return Errors; }
	const FText& GetMessage() const { return Message; }

	EKodLegislationTab GetTab() const { return Tab; }
	void SetTab(EKodLegislationTab NewTab);

	static FText ParamName(uint8 Param);
	/** "25 %", "8 / Tag", "8 Jahre", "6 Monate"; "–" for -1. */
	static FText ValueText(uint8 Param, int64 Value);
	static FText StatusText(const FString& Status);
	/** "1. Juli 1936" from "1936-07-01". */
	static FText DateText(const FString& IsoDate);
	static FText DateText(int32 Y, int32 Month, int32 Day);
	/** Highest value of a parameter (validation lives in Rust; the slider range only). */
	static int64 ParamMax(uint8 Param);

	// Commands; return true when applied.
	bool Draft(uint32 Polity, const FString& Title, const TArray<FKodLawClauseInfo>& Clauses, const TArray<uint32>& Repeals, int32 EffYear, int32 Month, int32 Day, uint32* OutLaw = nullptr);
	bool Edit(uint32 Law, const FString& Title, const TArray<FKodLawClauseInfo>& Clauses, const TArray<uint32>& Repeals, int32 EffYear, int32 Month, int32 Day);
	/** Introduces by organ `By`; with a constitution the organ needs the legislate power. */
	bool Introduce(const FKodConstitutionRegistry* Constitution, uint32 Law, uint8 By);
	bool Vote(uint32 Law, int32 Yes, int32 No, int32 Abstain);
	bool Withdraw(uint32 Law);
	bool Override(uint32 Law, const FString& Reason);
	bool SetSandbox(bool bOn, const FString& Reason);
	/** Applies the laws in force to the civil service of the polity (F-12 salary floor). */
	bool SyncAdministration(FKodAdministrationRegistry& Administration, uint32 Polity);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	void Refresh();

	KodLegislation* Handle = nullptr;
	int32 Year = 1936;
	TArray<FKodLawInfo> Laws;
	bool bSandbox = false;
	int32 LogCount = 0;
	int32 Errors = 0;
	EKodLegislationTab Tab = EKodLegislationTab::Drafts;
	FText Message;
	FOnChanged ChangedDelegate;
};
