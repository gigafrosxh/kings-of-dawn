// F-08 persons, offices and careers (#18): C++ adapter over kod_person_*
// plus presentation state of the character editor. All rules (living persons
// only, seats, one ruler per polity, judges separate) live in the Rust crate
// kod-person; this class forwards commands and reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodPerson;
struct FSlateDynamicImageBrush;

/** One step of a career. */
struct KINGSOFDAWNSIMULATION_API FKodCareerInfo
{
	uint32 Office = 0;
	FString Title;
	uint32 Polity = 0;
	uint8 Kind = 0;
	int32 From = 0;
	/** INT32_MIN while held. */
	int32 To = MIN_int32;
};

/** One person from the snapshot. */
struct KINGSOFDAWNSIMULATION_API FKodPersonInfo
{
	uint32 Id = 0;
	FString Name;
	int32 Birth = 0;
	/** MIN_int32 while alive. */
	int32 Death = MIN_int32;
	uint32 Origin = 0;
	uint32 Portrait = 0;
	uint8 Education = 0;
	uint8 Profession = 0;
	/** Verwaltung, Diplomatie, Militär, Wirtschaft, Wissenschaft. */
	uint8 Skills[5] = {0, 0, 0, 0, 0};
	uint8 Charisma = 0;
	uint8 Loyalty = 0;
	TArray<uint8> Traits;
	TArray<uint8> Beliefs;
	bool bHistorical = false;
	FString Source;
	FString Record;
	TArray<uint32> Offices;
	TArray<FKodCareerInfo> Career;

	bool IsAlive() const { return Death == MIN_int32; }
};

/** One office from the snapshot. */
struct KINGSOFDAWNSIMULATION_API FKodOfficeInfo
{
	uint32 Id = 0;
	uint32 Polity = 0;
	/** 0 Herrscher, 1 Minister, 2 Richter, 3 Beamter, 4 General, 5 Unternehmer, 6 Forschung. */
	uint8 Kind = 0;
	FString Title;
	uint8 Seats = 1;
	TArray<uint32> Holders;
};

/** Editable attributes (mirror of KodPersonDraft). */
struct KINGSOFDAWNSIMULATION_API FKodPersonDraft
{
	FString Name;
	int32 Birth = 1900;
	uint32 Origin = 0;
	uint32 Portrait = 0;
	uint8 Education = 0;
	uint8 Profession = 0;
	uint8 Skills[5] = {50, 50, 50, 50, 50};
	uint8 Charisma = 50;
	uint8 Loyalty = 50;
	uint32 Traits = 0;
	uint32 Beliefs = 0;
	/** Both empty = fictional. */
	FString Source;
	FString Record;

	static FKodPersonDraft From(const FKodPersonInfo& P);
};

enum class EKodPersonTab : uint8
{
	Profile,
	Offices,
	Skills,
};

class KINGSOFDAWNSIMULATION_API FKodPersonRegistry
{
public:
	FKodPersonRegistry() = default;
	~FKodPersonRegistry();
	FKodPersonRegistry(const FKodPersonRegistry&) = delete;
	FKodPersonRegistry& operator=(const FKodPersonRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for read-only checks of other adapters (constitution). */
	KodPerson* GetHandle() const { return Handle; }

	const TArray<FKodPersonInfo>& GetPersons() const { return Persons; }
	const TArray<FKodOfficeInfo>& GetOffices() const { return Offices; }
	const FKodPersonInfo* Find(uint32 Id) const { return Persons.FindByPredicate([Id](const FKodPersonInfo& P) { return P.Id == Id; }); }
	const FKodOfficeInfo* FindOffice(uint32 Id) const { return Offices.FindByPredicate([Id](const FKodOfficeInfo& O) { return O.Id == Id; }); }
	/** Office of `Polity` and `Kind`, 0 = none (first one). */
	uint32 OfficeOf(uint32 Polity, uint8 Kind) const;
	/** Title of the first current office, or the profession. */
	FText RoleOf(const FKodPersonInfo& P) const;
	int32 GetErrors() const { return Errors; }
	const FText& GetMessage() const { return Message; }

	uint32 GetActive() const { return Active; }
	void SetActive(uint32 Id);
	EKodPersonTab GetTab() const { return Tab; }
	void SetTab(EKodPersonTab NewTab);

	static FText OfficeKindName(uint8 Kind);
	static FText EducationName(uint8 Education);
	static FText ProfessionName(uint8 Profession);
	static FText TraitName(uint8 Trait);
	static FText BeliefName(uint8 Belief);
	static FText SkillName(int32 Index);

	/** RGBA portrait from kod-person (procedural, no external images). */
	static TArray<uint8> RenderPortrait(uint32 Seed, int32 Width, int32 Height);

	// Commands; return true when applied. Year = game year of the action.
	bool Add(const FKodPersonDraft& Draft);
	bool Edit(uint32 Person, const FKodPersonDraft& Draft);
	bool Die(uint32 Person, int32 Year);
	bool Remove(uint32 Person);
	/** Fictional adults alive in `Year`; the first becomes active. */
	bool Generate(uint64 Seed, uint32 Origin, int32 Year, int32 Count);
	bool CreateOffice(uint32 Polity, uint8 Kind, const FString& Title, uint8 Seats);
	bool Appoint(uint32 Office, uint32 Person, int32 Year);
	bool Dismiss(uint32 Office, uint32 Person, int32 Year);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	void Refresh();

	KodPerson* Handle = nullptr;
	TArray<FKodPersonInfo> Persons;
	TArray<FKodOfficeInfo> Offices;
	int32 Errors = 0;
	uint32 Active = 0;
	EKodPersonTab Tab = EKodPersonTab::Profile;
	FText Message;
	FOnChanged ChangedDelegate;
};
