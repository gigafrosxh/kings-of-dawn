// F-07 constitutions and forms of government (#17): C++ adapter over
// kod_constitution_* plus presentation state of the constitution panel. All
// rules (powers, procedures, epochs, sandbox log) live in the Rust crate
// kod-constitution; this class forwards commands and reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodConstitution;
class FKodPersonRegistry;

/** Organs (stable tags). */
namespace KodOrgan
{
	constexpr uint8 HeadOfState = 0;
	constexpr uint8 Government = 1;
	constexpr uint8 Legislature = 2;
	constexpr uint8 Court = 3;
	constexpr uint8 People = 4;
	constexpr uint8 Count = 5;
}

/** Number of power tags (0..=11). */
constexpr uint8 KodPowerCount = 12;

struct KINGSOFDAWNSIMULATION_API FKodConstOffice
{
	uint8 Holder = 0;
	FString Title;
	/** Years; 0 = for life. */
	uint8 Term = 0;
	uint8 Appointment = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodProcedure
{
	/** 0 Dekret, 1 Legislative, 2 Volksabstimmung, 3 beides. */
	uint8 Kind = 0;
	uint8 Legislature = 0;
	uint8 Referendum = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodArticle
{
	uint32 Id = 0;
	FString Title;
	FString Text;
};

/** Change as in KodConstitutionChange (see kod_ffi.h for the field table). */
struct KINGSOFDAWNSIMULATION_API FKodConstChange
{
	uint8 Kind = 9;
	uint8 Holder = 0;
	uint8 Value = 0;
	uint8 Term = 0;
	uint32 Number = 0;
	FString Text;
	FString Body;

	static FKodConstChange AddArticle(const FString& Title, const FString& Text);
	static FKodConstChange Grant(uint8 Holder, uint8 Power);
	static FKodConstChange Revoke(uint8 Holder, uint8 Power);
	static FKodConstChange Form(uint8 Form, const FString& Name);
	static FKodConstChange Adopt(uint8 Template);
	static FKodConstChange Procedure(uint8 Kind, uint8 Legislature, uint8 Referendum);
};

struct KINGSOFDAWNSIMULATION_API FKodAmendmentInfo
{
	uint32 Id = 0;
	uint8 By = 0;
	int32 Proposed = 0;
	/** pending, adopted, rejected, withdrawn. */
	FString Status;
	FKodProcedure Procedure;
	FKodConstChange Change;
	bool IsPending() const { return Status == TEXT("pending"); }
};

struct KINGSOFDAWNSIMULATION_API FKodConstitutionInfo
{
	uint32 Polity = 0;
	uint8 Form = 0;
	FString Name;
	uint8 Legislature = 0;
	int32 Seats = 0;
	bool bCourtIndependent = false;
	int32 Enacted = 0;
	FKodProcedure Procedure;
	TArray<FKodConstOffice> Offices;
	/** Effective powers per organ (emergency included), indexed by organ tag. */
	TArray<uint8> Powers[KodOrgan::Count];
	uint8 EmergencyMaxYears = 0;
	uint8 EmergencyTo = 0;
	bool bEmergencyActive = false;
	TArray<FKodArticle> Articles;
	TArray<FKodAmendmentInfo> Amendments;

	const FKodConstOffice* Office(uint8 Holder) const { return Offices.FindByPredicate([Holder](const FKodConstOffice& O) { return O.Holder == Holder; }); }
	bool Has(uint8 Holder, uint8 Power) const { return Holder < KodOrgan::Count && Powers[Holder].Contains(Power); }
	/** First organ holding the power, 255 if none. */
	uint8 OrganWith(uint8 Power) const;
	const FKodAmendmentInfo* FirstPending() const { return Amendments.FindByPredicate([](const FKodAmendmentInfo& A) { return A.IsPending(); }); }
};

struct KINGSOFDAWNSIMULATION_API FKodConstLogEntry
{
	bool bOverride = false;
	uint32 Polity = 0;
	int32 Year = 0;
	FString Reason;
};

enum class EKodConstitutionTab : uint8
{
	Form,
	Powers,
	Articles,
};

class KINGSOFDAWNSIMULATION_API FKodConstitutionRegistry
{
public:
	FKodConstitutionRegistry() = default;
	~FKodConstitutionRegistry();
	FKodConstitutionRegistry(const FKodConstitutionRegistry&) = delete;
	FKodConstitutionRegistry& operator=(const FKodConstitutionRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for read-only checks of other adapters (legislation). */
	KodConstitution* GetHandle() const { return Handle; }

	/** Year of the snapshot (effective powers and emergency depend on it). */
	void SetYear(int32 Year);
	int32 GetYear() const { return Year; }
	const FKodConstitutionInfo* Find(uint32 Polity) const { return Constitutions.FindByPredicate([Polity](const FKodConstitutionInfo& C) { return C.Polity == Polity; }); }
	bool IsSandbox() const { return bSandbox; }
	const TArray<FKodConstLogEntry>& GetLog() const { return Log; }
	int32 GetErrors() const { return Errors; }
	const FText& GetMessage() const { return Message; }

	EKodConstitutionTab GetTab() const { return Tab; }
	void SetTab(EKodConstitutionTab NewTab);

	static FText OrganName(uint8 Holder);
	static FText PowerName(uint8 Power);
	static FText TemplateName(uint8 Template);
	static FText FormName(uint8 Form);
	static FText AppointmentName(uint8 Appointment);
	static FText LegislatureName(uint8 Kind);
	static FText ProcedureText(const FKodProcedure& P);
	static FText ChangeText(const FKodConstChange& C);
	static FText TermText(uint8 Term);

	// Commands; return true when applied.
	bool Establish(uint32 Polity, uint8 Template);
	/** Proposes by `By`; `OutId` receives the amendment. */
	bool Propose(uint32 Polity, uint8 By, const FKodConstChange& Change, uint32* OutId = nullptr);
	/** Votes in percent, -1 where the procedure needs none. */
	bool Decide(uint32 Amendment, int32 LegislatureYes, int32 ReferendumYes);
	bool Withdraw(uint32 Amendment);
	bool DeclareEmergency(uint32 Polity, uint8 By, uint8 Years);
	bool EndEmergency(uint32 Polity);
	bool Override(uint32 Polity, const FKodConstChange& Change, const FString& Reason);
	bool SetSandbox(bool bOn, const FString& Reason);
	bool Abolish(uint32 Polity);
	/** Read-only: may the organ use the power in the snapshot year? */
	bool MayOrgan(uint32 Polity, uint8 By, uint8 Power) const;
	/** Read-only: may the person act through their offices? Organ tag or 255. */
	uint8 MayPerson(const FKodPersonRegistry& Persons, uint32 Person, uint32 Polity, uint8 ActionKind, uint8 Arg) const;

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	void Refresh();

	KodConstitution* Handle = nullptr;
	int32 Year = 1936;
	TArray<FKodConstitutionInfo> Constitutions;
	TArray<FKodConstLogEntry> Log;
	bool bSandbox = false;
	int32 Errors = 0;
	EKodConstitutionTab Tab = EKodConstitutionTab::Form;
	FText Message;
	FOnChanged ChangedDelegate;
};
