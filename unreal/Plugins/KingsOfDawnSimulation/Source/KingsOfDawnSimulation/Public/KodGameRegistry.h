#pragma once

#include "CoreMinimal.h"

class FKodAiRegistry;

/** F-39 game view: clock, rules, control and save state (#49). */
struct KINGSOFDAWNSIMULATION_API FKodGameView
{
	FText Error;
	int32 Year = 0;
	int32 Month = 1;
	int32 Day = 1;
	bool bBc = false;
	int32 EraYear = 0;
	bool bPaused = true;
	uint8 Speed = 1;
	bool bSandbox = false;
	/** 0 simple (8 states), 1 standard (20), 2 full (64). */
	uint8 Complexity = 1;
	uint32 States = 0;
	/** 0 off, 1 monthly, 2 yearly. */
	uint8 Autosave = 1;
	/** State run by the player; 0 = observer mode. */
	uint32 Player = 0;
	uint32 Commands = 0;
	uint32 Months = 0;
	FString Hash;
	FString SaveName;
};

/** A save file as listed in the save browser. */
struct KINGSOFDAWNSIMULATION_API FKodSaveInfo
{
	FString Path;
	FString Name;
	/** 0 manual, 1 auto, 2 fork. */
	uint8 Kind = 0;
	FString Parent;
	int32 Year = 0;
	int32 Month = 1;
	int32 Day = 1;
	bool bBc = false;
	int32 EraYear = 0;
	bool bSandbox = false;
	FString Hash;
	/** Damaged or foreign file. */
	bool bBroken = false;
	FText Error;
};

/**
 * A registry whose state travels with the game save (#167): `Save` writes
 * its state (the module's own kod_*_save bytes); `Prepare` checks the bytes
 * of a loaded save (nullptr: the save holds none, start empty) and returns
 * the step that applies them, or an empty function when they are rejected.
 * A load applies all modules or none.
 */
struct FKodSaveModule
{
	FString Key;
	TFunction<bool(TArray<uint8>&)> Save;
	TFunction<TFunction<void()>(const TArray<uint8>*)> Prepare;
};

/**
 * F-39 game session (#49) on the AI registry's handle: the AI panel and the
 * game controls share one world. The real-time driver (Tick) lets days pass
 * while the game runs: speed 1–5 = 1, 2, 5, 10 or 30 days per second.
 */
class KINGSOFDAWNSIMULATION_API FKodGameRegistry
{
public:
	explicit FKodGameRegistry(TSharedRef<FKodAiRegistry> InAi);

	/** New game replacing the current world (date in astronomical years). */
	bool NewGame(bool bSandbox, uint8 Complexity, int32 Year, uint8 Month, uint8 Day, bool bPlay);
	bool IsValid() const;
	/** Cached view (refreshed after every command). */
	const FKodGameView& View() const { return Cached; }

	bool SetPaused(bool bPaused);
	bool SetSpeed(uint8 Speed);
	bool AdvanceDays(uint32 Days);
	/** Sandbox only; era year (no year zero). */
	bool JumpTo(bool bBc, int32 EraYear, uint8 Month, uint8 Day);
	/** 0 = observer mode. */
	bool SetObserver(uint32 Polity);
	bool SetAutosave(uint8 Policy);
	bool ReplayCheck(bool& bOutEqual);

	/** Saves under `Name` in the save folder (Kind 0 manual, 2 fork). */
	bool Save(const FString& Name, uint8 Kind);
	bool Load(const FString& Path);
	static FKodSaveInfo ReadInfo(const FString& Path);
	TArray<FKodSaveInfo> ListSaves() const;
	/** Next free "Spielstand N" name. */
	FString NextSaveName() const;
	/** Free fork name of `Current`: "Abzweigung <Current>", else with " (2)", " (3)" … (at most 64 bytes, #379). */
	FString NextForkName(const FString& Current) const;
	/** Adds a registry saved and loaded with the game (key: a-z, 0-9, _). */
	void AddSaveModule(FKodSaveModule Module);

	/** Real-time driver; returns the days that passed. */
	uint32 Tick(float DeltaSeconds);
	static double DaysPerSecond(uint8 Speed);

	void SetSaveDirectory(const FString& Dir) { SaveDir = Dir; }
	const FString& GetSaveDirectory() const { return SaveDir; }
	const FText& GetMessage() const { return Message; }
	/** True when the message reports a rejected command. */
	bool IsMessageError() const { return bMessageError; }
	/** Slot of the latest autosave (0 none). */
	uint8 GetLastAutosave() const { return LastAutosave; }

	/** "1. Januar 1936", "31. Dezember 1 v. Chr.". */
	static FText DateText(int32 Day, int32 Month, bool bBc, int32 EraYear);
	static FText DateText(const FKodGameView& V) { return DateText(V.Day, V.Month, V.bBc, V.EraYear); }
	static FText SpeedText(uint8 Speed);
	static FText AutosaveName(uint8 Policy);
	static FText ComplexityName(uint8 Complexity);
	static FText KindName(uint8 Kind);

	DECLARE_MULTICAST_DELEGATE(FChanged);
	/** Clock or settings changed (not broadcast for plain day steps). */
	FChanged& OnChanged() { return Changed; }
	/** A new game replaced the world (before OnChanged; F-38 statistics start over). */
	FChanged& OnNewGame() { return NewGameStarted; }

private:
	bool Finish(int32 Status, const uint32& Code);
	void Refresh();
	void Autosave(uint8 Slot);
	void Notify(bool bWorld);
	/** Hands every module's current state to the session before a save. */
	bool PushModules();
	TSharedRef<FKodAiRegistry> Ai;
	TArray<FKodSaveModule> Modules;
	FKodGameView Cached;
	FString SaveDir;
	FText Message;
	bool bMessageError = false;
	double Pending = 0.0;
	uint8 LastAutosave = 0;
	FChanged Changed;
	FChanged NewGameStarted;
};
