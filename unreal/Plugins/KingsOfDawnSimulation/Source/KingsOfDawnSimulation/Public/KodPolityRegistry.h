// F-05 polities, territories and national identity (#15): C++ adapter over
// kod_polity_* plus presentation state. All rules live in the Rust crate
// kod-polity; this class forwards commands and reads the JSON snapshot.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodPolity;

/** One polity from the snapshot. */
struct KINGSOFDAWNSIMULATION_API FKodPolityInfo
{
	uint32 Id = 0;
	FString Name;
	/** 0 Monarchie, 1 Republik, 2 Bundesstaat, 3 Theokratie, 4 Staatenbund, 5 Sonstige. */
	uint8 Form = 0;
	uint32 Color = 0;
	/** 0 souverän, 1 Exil, 2 aufgelöst. */
	uint8 Status = 0;
	uint32 Capital = 0;
	uint32 Seat = 0;
	/** 0 Abstammung, 1 Geburtsort, 2 gemischt. */
	uint8 Citizenship = 2;
	int64 Assets = 0;
	int64 Debts = 0;
	TArray<uint32> Territory;
	TArray<FString> Languages;
	FString Anthem;
	uint32 Overlord = 0;
	/** 0 none, 1 Kolonie, 2 Protektorat, 3 Vasall. */
	uint8 Relation = 0;
	TArray<uint32> RecognizedBy;
};

enum class EKodPolityTab : uint8
{
	Overview,
	Identity,
	Territory,
};

class KINGSOFDAWNSIMULATION_API FKodPolityRegistry
{
public:
	FKodPolityRegistry() = default;
	~FKodPolityRegistry();
	FKodPolityRegistry(const FKodPolityRegistry&) = delete;
	FKodPolityRegistry& operator=(const FKodPolityRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	/** State for the game save (kod_polity_save, #167). */
	bool SaveState(TArray<uint8>& Out) const;
	/**
	 * Checks a saved state (nullptr: none saved, an empty registry) and returns
	 * the step that replaces the registry with it; empty when rejected.
	 */
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	const TArray<FKodPolityInfo>& GetPolities() const { return Polities; }
	const FKodPolityInfo* Find(uint32 Id) const { return Polities.FindByPredicate([Id](const FKodPolityInfo& P) { return P.Id == Id; }); }
	/** Owner polity of a territory (province id), 0 = none. */
	uint32 OwnerOf(uint32 Territory) const;
	int32 GetErrors() const { return Errors; }
	const FText& GetMessage() const { return Message; }

	uint32 GetActive() const { return Active; }
	void SetActive(uint32 Id);
	EKodPolityTab GetTab() const { return Tab; }
	void SetTab(EKodPolityTab NewTab);

	static FText FormName(uint8 Form);
	static FText StatusName(uint8 Status);
	static FText CitizenshipName(uint8 Rule);

	// Commands; return true when applied. Territories are F-04 province ids.
	bool RegisterTerritories(const TArray<uint32>& Ids);
	/** Founds on `Territory`, or in exile when it is empty. Makes the new polity active. */
	bool Found(const FString& Name, uint8 Form, uint32 Color, const TArray<uint32>& Territory);
	bool Secede(const TArray<uint32>& Territory, const FString& Name);
	bool RenameActive(const FString& Name);
	bool DissolveActive();
	/** Merges `From` into the active polity. */
	bool MergeIntoActive(uint32 From);
	bool TransferToActive(const TArray<uint32>& Territory);
	bool SetCapital(uint32 Territory);
	bool SetFormColorCitizenship(uint8 Form, uint32 Color, uint8 Citizenship);
	/** Languages comma-separated; empty anthem = none; holidays kept. */
	bool SetIdentity(const FString& LanguagesCsv, const FString& Anthem);
	bool Recognize(uint32 By, bool bRecognized);
	bool SetRelation(uint32 Overlord, uint8 Kind);

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	void Refresh();

	KodPolity* Handle = nullptr;
	TArray<FKodPolityInfo> Polities;
	TMap<uint32, uint32> Owners;
	int32 Errors = 0;
	uint32 Active = 0;
	EKodPolityTab Tab = EKodPolityTab::Overview;
	FText Message;
	FOnChanged ChangedDelegate;
};
