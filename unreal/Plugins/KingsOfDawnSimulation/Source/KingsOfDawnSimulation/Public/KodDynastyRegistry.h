#pragma once

#include "CoreMinimal.h"
#include "Misc/Optional.h"

struct KodDynasty;

/** Member of the family tree (F-09, #19). Optional ids are 0 when absent. */
struct KINGSOFDAWNSIMULATION_API FKodDynastyMember
{
	uint32 Id = 0;
	FString Name;
	/** 0 male, 1 female. */
	uint8 Sex = 0;
	int32 Birth = 0;
	TOptional<int32> Death;
	/** Age now, or at death. */
	int32 Age = 0;
	bool bAlive = false;
	TOptional<uint8> Cause;
	uint32 Dynasty = 0;
	uint32 Father = 0;
	uint32 Mother = 0;
	bool bLegitimate = true;
	TArray<uint32> Spouses;
	TArray<uint32> Children;
	TArray<uint32> Titles;
};

/** One holder of a title. */
struct KINGSOFDAWNSIMULATION_API FKodDynastyTenure
{
	uint32 Member = 0;
	int32 From = 0;
	TOptional<int32> To;
	/** 0 granted, 1 inherited. */
	uint8 Start = 0;
	/** 0 died, 1 abdicated. */
	TOptional<uint8> End;
};

/** A noble title with law, holder, regency, history, heirs and the succession preview. */
struct KINGSOFDAWNSIMULATION_API FKodDynastyTitle
{
	uint32 Id = 0;
	FString Name;
	uint8 Rank = 0;
	uint8 Rule = 0;
	uint32 Polity = 0;
	uint32 Holder = 0;
	uint32 Regent = 0;
	bool bCrisis = false;
	TArray<FKodDynastyTenure> History;
	TArray<uint32> Heirs;
	/** Preview "if the holder died now" (only for held titles). */
	bool bHasPreview = false;
	uint32 PreviewHeir = 0;
	uint32 PreviewRegent = 0;
	bool bPreviewCrisis = false;
};

/** A dynasty (house) and its members in birth order. */
struct KINGSOFDAWNSIMULATION_API FKodDynastyHouse
{
	uint32 Id = 0;
	FString Name;
	int32 Founded = 0;
	TArray<uint32> Members;
};

/** A life event of a biography. */
struct KINGSOFDAWNSIMULATION_API FKodDynastyLifeEvent
{
	int32 Year = 0;
	uint8 Kind = 0;
	uint32 Member = 0;
	uint32 Title = 0;
	TOptional<uint32> Other;
	TOptional<int32> Age;
};

/** Snapshot of the dynasty registry. */
struct KINGSOFDAWNSIMULATION_API FKodDynastyView
{
	FText Error;
	int32 Year = 0;
	TArray<FKodDynastyHouse> Houses;
	TArray<FKodDynastyMember> Members;
	TArray<FKodDynastyTitle> Titles;
	int32 Errors = 0;

	const FKodDynastyMember* FindMember(uint32 Id) const { return Members.FindByPredicate([Id](const FKodDynastyMember& M) { return M.Id == Id; }); }
	const FKodDynastyTitle* FindTitle(uint32 Id) const { return Titles.FindByPredicate([Id](const FKodDynastyTitle& T) { return T.Id == Id; }); }
	const FKodDynastyHouse* FindHouse(uint32 Id) const { return Houses.FindByPredicate([Id](const FKodDynastyHouse& H) { return H.Id == Id; }); }
	/** Name of a member ("–" for 0, "#id" when unknown). */
	FText MemberName(uint32 Id) const;
	/** Head of a house: holder of its highest title, else its eldest living man, else its eldest living member (0: none). */
	uint32 HeadOf(uint32 House) const;
};

/**
 * F-09 dynasties, succession and biographies (#19). Family trees, marriages,
 * titles, succession laws, regencies, abdications and crises live in Rust
 * (kod-dynasty); this registry only forwards commands and parses the JSON
 * view. The registry starts with the fictional seed house moved to the game
 * year, ages with the game clock (one seeded mortality step per game year)
 * and travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodDynastyRegistry
{
public:
	enum ERule : uint8 { Agnatic = 0, Cognatic, Absolute, Seniority, Elective, RuleCount };
	enum ECause : uint8 { CauseAge = 0, CauseIllness, CauseBattle, CauseAccident, CauseMurder, CauseUnknown, CauseCount };
	enum ELifeKind : uint8 { Born = 0, Married, Widowed, Died, Granted, Inherited, Abdicated, RegencyBegan, RegencyEnded, Crisis, RuleChanged };
	/** Age of majority (kod-dynasty MAJORITY_AGE). */
	static constexpr int32 MajorityAge = 16;

	FKodDynastyRegistry() = default;
	~FKodDynastyRegistry();
	FKodDynastyRegistry(const FKodDynastyRegistry&) = delete;
	FKodDynastyRegistry& operator=(const FKodDynastyRegistry&) = delete;

	/** Seed house moved to start in `Year`. */
	bool Create(int32 Year);
	bool IsValid() const { return Handle != nullptr; }

	FKodDynastyView View() const;
	TArray<FKodDynastyLifeEvent> Biography(uint32 Member) const;

	/** Adds a member born now or earlier; returns the id (0: rejected, see GetMessage). */
	uint32 AddMember(const FString& Name, uint8 Sex, int32 Birth, uint32 Dynasty, uint32 Father, uint32 Mother);
	bool Marry(uint32 A, uint32 B);
	bool Die(uint32 Member, uint8 Cause);
	bool Grant(uint32 Title, uint32 Member);
	bool Abdicate(uint32 Title);
	bool SetRule(uint32 Title, uint8 Rule);
	bool SetRegent(uint32 Title, uint32 Regent);

	/**
	 * Follows the game clock: each new game year is one seeded mortality step
	 * (at most 200 steps; larger jumps only move the year). An earlier year or
	 * a pending reset (new game, old save without dynasties) starts the seed
	 * house again in `Year`.
	 */
	bool SyncToYear(int32 Year);
	/** The next sync starts the seed house again (new game). */
	void Reset() { bReseed = true; }

	/** Game save module (#167). */
	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText RankName(uint8 Rank);
	static FText RuleName(uint8 Rule);
	static FText CauseName(uint8 Cause);
	/** One line of a biography, e.g. "1871 · geboren", "1936 · erbt Königreich Aurelien von Konrad I. (65 J.)". */
	static FText LifeEventText(const FKodDynastyLifeEvent& Event, const FKodDynastyView& View);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, uint32 Code);
	KodDynasty* Handle = nullptr;
	bool bReseed = false;
	/** Year of the Rust state, cached so the per-day sync stays cheap (unset: read it). */
	TOptional<int32> KnownYear;
	FText Message;
	FChanged Changed;
};
