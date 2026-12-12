// F-42 user experience (#52): C++ adapter over kod_ux_*. Preferences,
// shortcuts, tutorial and notifications live in Rust (kod-ux); this class
// keeps them in the player's settings file and applies them to the
// presentation (number format, UI scale, tooltips, colour mode, frame cap,
// volume, resolution).
#pragma once

#include "CoreMinimal.h"

struct KodUx;
struct FKeyEvent;

/** Player preferences (kod-ux tags). */
struct KINGSOFDAWNSIMULATION_API FKodUxPrefs
{
	/** 0 German, 1 English (number and date format). */
	uint8 Locale = 0;
	int32 Width = 1920;
	int32 Height = 1080;
	/** Percent, 75–150 in steps of 5. */
	int32 UiScale = 100;
	/** 0 standard, 1 protanopia, 2 deuteranopia, 3 tritanopia, 4 high contrast. */
	uint8 ColorMode = 0;
	/** 0 compact, 1 standard, 2 comfortable. */
	uint8 Density = 1;
	bool bTutorial = true;
	bool bTooltips = true;
	/** Bit per category: 1 game, 2 diplomacy, 4 economy, 8 construction. */
	uint8 NotifyMask = 15;
	/** Master, music, effects (0–100). */
	uint8 Volume[3] = {80, 60, 70};
	/** 30, 60, 120 or 0 (unlimited). */
	int32 FrameCap = 60;
	/** 0 low, 1 medium, 2 high. */
	uint8 MapDetail = 1;

	bool operator==(const FKodUxPrefs& O) const;
	bool operator!=(const FKodUxPrefs& O) const { return !(*this == O); }
};

struct KINGSOFDAWNSIMULATION_API FKodUxShortcut
{
	uint8 Action = 0;
	FString Key;
	/** 1 Control, 2 Shift, 4 Alt. */
	uint8 Mods = 0;
};

struct KINGSOFDAWNSIMULATION_API FKodUxNotification
{
	uint32 Id = 0;
	uint8 Category = 0;
	/** year * 10000 + month * 100 + day (astronomical year). */
	int64 Date = 0;
	bool bRead = false;
	FString Text;
};

struct KINGSOFDAWNSIMULATION_API FKodUxView
{
	FText Error;
	FKodUxPrefs Prefs;
	TArray<FKodUxShortcut> Shortcuts;
	/** Current tutorial step, -1 when finished. */
	int32 Step = -1;
	int32 StepsDone = 0;
	int32 Steps = 6;
	int32 Unread = 0;
	/** Oldest first. */
	TArray<FKodUxNotification> Notifications;
};

class KINGSOFDAWNSIMULATION_API FKodUxRegistry
{
public:
	/** Actions with a shortcut (kod-ux tags). */
	enum EAction : uint8 { TogglePause = 0, SpeedUp, SpeedDown, Search, Settings, GameControl, QuickSave, Close, NumActions };
	/** Tutorial steps in order. */
	enum EStep : uint8 { StepMap = 0, StepTime, StepState, StepSearch, StepSettings, StepSave, NumSteps };

	/** `File`: settings file; empty keeps the state in memory only. */
	explicit FKodUxRegistry(FString InFile = DefaultPath());
	~FKodUxRegistry();
	FKodUxRegistry(const FKodUxRegistry&) = delete;
	FKodUxRegistry& operator=(const FKodUxRegistry&) = delete;

	/** Loads the settings file, or starts with the defaults when it is missing or damaged. */
	bool Create();
	bool IsValid() const { return Handle != nullptr; }
	const FKodUxView& View() const { return Cached; }
	const FString& GetFile() const { return File; }

	bool Apply(const FKodUxPrefs& Prefs);
	bool Bind(uint8 Action, const FString& Key, uint8 Mods);
	bool ResetShortcuts();
	/** Action of a key press; -1 when none. */
	int32 ActionFor(const FString& Key, uint8 Mods) const;
	int32 ActionFor(const FKeyEvent& Event) const;
	bool CompleteStep(uint8 Step);
	/** Completes `Step` only when it is the current one (automatic progress). */
	void Reached(uint8 Step);
	bool SkipTutorial();
	bool RestartTutorial();
	/** Adds a notification (dropped when its category is off). */
	bool Notify(uint8 Category, const FText& Text, int64 Date);
	/** 0 = all. */
	bool MarkRead(uint32 Id);
	/** 0 = all. */
	bool Dismiss(uint32 Id);

	/**
	 * Applies the preferences to the running game: culture (number format),
	 * UI scale × density, tooltips, colour mode, map detail, frame cap and
	 * master volume; the window resolution only when `bWindow` (it is kept
	 * by the engine's own settings between starts).
	 */
	void ApplyToApp(bool bWindow) const;

	const FText& GetMessage() const { return Message; }
	bool IsMessageError() const { return bMessageError; }

	static FString DefaultPath();
	static FString CultureName(uint8 Locale);
	static float EffectiveScale(const FKodUxPrefs& Prefs);
	static FText ActionName(uint8 Action);
	static FText StepName(uint8 Step);
	static FText StepHint(uint8 Step);
	static FText CategoryName(uint8 Category);
	static FText ColorModeName(uint8 Mode);
	static FText DensityName(uint8 Density);
	static FText DetailName(uint8 Detail);
	static FText LocaleName(uint8 Locale);
	static FText FrameCapText(int32 Cap);
	static FText ChordText(const FString& Key, uint8 Mods);
	static uint8 ModsOf(const FKeyEvent& Event);
	/** Offered resolutions and UI scales. */
	static const TArray<FIntPoint>& Resolutions();
	static const TArray<int32>& FrameCaps();
	/** Notification date of an astronomical date and its text ("1. Januar 1936"). */
	static int64 EncodeDate(int32 Year, int32 Month, int32 Day);
	static FText DateText(int64 Date);
	/** `Number` in the format of `Locale` (independent of the current culture). */
	static FText FormatNumber(double Number, uint8 Locale, int32 Fraction = 0);

	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, const uint32& Code);
	void Refresh();
	bool Store();
	KodUx* Handle = nullptr;
	FString File;
	FKodUxView Cached;
	FText Message;
	bool bMessageError = false;
	FChanged Changed;
};
