#include "KodUxRegistry.h"

#include "Dom/JsonObject.h"
#include "Engine/Engine.h"
#include "Framework/Application/SlateApplication.h"
#include "GameFramework/GameUserSettings.h"
#include "HAL/FileManager.h"
#include "Input/Events.h"
#include "Internationalization/Culture.h"
#include "Internationalization/Internationalization.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodColorModes.h"
#include "KodGameRegistry.h"
#include "KodSimulationHandle.h"
#include "Misc/App.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodUx"

namespace
{
	struct FUxUtf8
	{
		explicit FUxUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	/** German text for a rejected command (Rust message mapped, otherwise by code). */
	FText UxError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FRule { const TCHAR* Needle; FText Text; };
		const FRule Rules[] = {
			{TEXT("resolution"), LOCTEXT("Resolution", "Diese Auflösung wird nicht unterstützt.")},
			{TEXT("ui scale"), LOCTEXT("Scale", "Die UI-Skalierung liegt zwischen 75 % und 150 % (in Schritten von 5 %).")},
			{TEXT("volume"), LOCTEXT("Volume", "Die Lautstärke liegt zwischen 0 und 100.")},
			{TEXT("frame cap"), LOCTEXT("FrameCap", "Die Bildrate ist 30, 60, 120 oder unbegrenzt.")},
			{TEXT("chord already used"), LOCTEXT("ChordUsed", "Diese Taste ist schon einer anderen Aktion zugeordnet.")},
			{TEXT("key:"), LOCTEXT("Key", "Diese Taste kann nicht zugeordnet werden.")},
			{TEXT("not the current tutorial step"), LOCTEXT("NotStep", "Das ist nicht der aktuelle Tutorial-Schritt.")},
			{TEXT("tutorial finished"), LOCTEXT("TutorialDone", "Das Tutorial ist schon abgeschlossen.")},
			{TEXT("notification text"), LOCTEXT("NoteText", "Eine Meldung hat 1 bis 200 Zeichen.")},
			{TEXT("notification"), LOCTEXT("NoteUnknown", "Die Meldung wurde nicht gefunden.")},
		};
		for (const FRule& Rule : Rules)
		{
			if (Rust.Contains(Rule.Needle))
			{
				return Rule.Text;
			}
		}
		switch (Code)
		{
		case 2: return LOCTEXT("Unknown", "Der Eintrag wurde nicht gefunden.");
		case 3: return LOCTEXT("Invalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("Conflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("Failed", "Die Aktion ist fehlgeschlagen.");
		}
	}

	bool UxReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	template <typename T>
	bool UxRead(const FJsonObject& Object, const TCHAR* Key, double Min, double Max, T& Out)
	{
		double Value = 0;
		if (!Object.TryGetNumberField(Key, Value) || !FMath::IsFinite(Value) || Value < Min || Value > Max || Value != FMath::FloorToDouble(Value))
		{
			return false;
		}
		Out = static_cast<T>(Value);
		return true;
	}

	bool UxParse(const FString& Json, FKodUxView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root)
		{
			return false;
		}
		FKodUxPrefs& P = Out.Prefs;
		FString Locale;
		const TArray<TSharedPtr<FJsonValue>>* Notify = nullptr;
		const TArray<TSharedPtr<FJsonValue>>* Volume = nullptr;
		const TArray<TSharedPtr<FJsonValue>>* Shortcuts = nullptr;
		const TArray<TSharedPtr<FJsonValue>>* Notes = nullptr;
		if (!Root->TryGetStringField(TEXT("locale"), Locale) || !UxRead(*Root, TEXT("width"), 1, 65535, P.Width)
			|| !UxRead(*Root, TEXT("height"), 1, 65535, P.Height) || !UxRead(*Root, TEXT("ui_scale"), 75, 150, P.UiScale)
			|| !UxRead(*Root, TEXT("color_mode"), 0, 4, P.ColorMode) || !UxRead(*Root, TEXT("density"), 0, 2, P.Density)
			|| !Root->TryGetBoolField(TEXT("tutorial"), P.bTutorial) || !Root->TryGetBoolField(TEXT("tooltips"), P.bTooltips)
			|| !Root->TryGetArrayField(TEXT("notify"), Notify) || Notify->Num() != 4
			|| !Root->TryGetArrayField(TEXT("volume"), Volume) || Volume->Num() != 3
			|| !UxRead(*Root, TEXT("frame_cap"), 0, 120, P.FrameCap) || !UxRead(*Root, TEXT("map_detail"), 0, 2, P.MapDetail)
			|| !Root->TryGetArrayField(TEXT("shortcuts"), Shortcuts) || !UxRead(*Root, TEXT("step"), -1, 5, Out.Step)
			|| !UxRead(*Root, TEXT("steps_done"), 0, 6, Out.StepsDone) || !UxRead(*Root, TEXT("steps"), 1, 6, Out.Steps)
			|| !UxRead(*Root, TEXT("unread"), 0, 64, Out.Unread) || !Root->TryGetArrayField(TEXT("notifications"), Notes))
		{
			return false;
		}
		P.Locale = Locale == TEXT("en") ? 1 : 0;
		P.NotifyMask = 0;
		for (int32 I = 0; I < 4; ++I)
		{
			bool bOn = false;
			if (!(*Notify)[I].IsValid() || !(*Notify)[I]->TryGetBool(bOn))
			{
				return false;
			}
			P.NotifyMask |= bOn ? (1 << I) : 0;
		}
		for (int32 I = 0; I < 3; ++I)
		{
			int32 V = 0;
			if (!(*Volume)[I].IsValid() || !(*Volume)[I]->TryGetNumber(V) || V < 0 || V > 100)
			{
				return false;
			}
			P.Volume[I] = static_cast<uint8>(V);
		}
		for (const TSharedPtr<FJsonValue>& V : *Shortcuts)
		{
			const TSharedPtr<FJsonObject>* O = nullptr;
			FKodUxShortcut S;
			if (!V.IsValid() || !V->TryGetObject(O) || !UxRead(**O, TEXT("action"), 0, 7, S.Action)
				|| !(*O)->TryGetStringField(TEXT("key"), S.Key) || !UxRead(**O, TEXT("mods"), 0, 7, S.Mods))
			{
				return false;
			}
			Out.Shortcuts.Add(S);
		}
		for (const TSharedPtr<FJsonValue>& V : *Notes)
		{
			const TSharedPtr<FJsonObject>* O = nullptr;
			FKodUxNotification N;
			if (!V.IsValid() || !V->TryGetObject(O) || !UxRead(**O, TEXT("id"), 1, MAX_uint32, N.Id)
				|| !UxRead(**O, TEXT("category"), 0, 3, N.Category) || !UxRead(**O, TEXT("date"), -1e15, 1e15, N.Date)
				|| !(*O)->TryGetBoolField(TEXT("read"), N.bRead) || !(*O)->TryGetStringField(TEXT("text"), N.Text))
			{
				return false;
			}
			Out.Notifications.Add(N);
		}
		return true;
	}
}

bool FKodUxPrefs::operator==(const FKodUxPrefs& O) const
{
	return Locale == O.Locale && Width == O.Width && Height == O.Height && UiScale == O.UiScale && ColorMode == O.ColorMode
		&& Density == O.Density && bTutorial == O.bTutorial && bTooltips == O.bTooltips && NotifyMask == O.NotifyMask
		&& Volume[0] == O.Volume[0] && Volume[1] == O.Volume[1] && Volume[2] == O.Volume[2] && FrameCap == O.FrameCap
		&& MapDetail == O.MapDetail;
}

FKodUxRegistry::FKodUxRegistry(FString InFile)
	: File(MoveTemp(InFile))
{
}

FKodUxRegistry::~FKodUxRegistry()
{
	if (Handle)
	{
		kod_ux_destroy(Handle);
	}
}

FString FKodUxRegistry::DefaultPath()
{
	return FPaths::ProjectSavedDir() / TEXT("KingsOfDawn") / TEXT("settings.kodux");
}

bool FKodUxRegistry::Create()
{
	if (Handle)
	{
		return true;
	}
	TArray<uint8> Bytes;
	if (!File.IsEmpty() && IFileManager::Get().FileExists(*File) && FFileHelper::LoadFileToArray(Bytes, *File))
	{
		if (kod_ux_load(KOD_ABI_VERSION, Bytes.GetData(), Bytes.Num(), &Handle) != KOD_STATUS_OK)
		{
			// A damaged settings file never blocks the game: defaults, and the file is replaced on the next change.
			UE_LOG(LogKodSimulation, Warning, TEXT("Settings file %s rejected (%s); defaults used"), *File, *FKodSimulationHandle::LastError());
			Handle = nullptr;
			Message = LOCTEXT("Damaged", "Die Einstellungsdatei war beschädigt; es gelten die Standardwerte.");
			bMessageError = true;
		}
	}
	if (!Handle && kod_ux_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_ux_create failed: %s"), *FKodSimulationHandle::LastError());
		Handle = nullptr;
		return false;
	}
	Refresh();
	return true;
}

void FKodUxRegistry::Refresh()
{
	FKodUxView Out;
	TArray<uint8> Bytes;
	KodUx* H = Handle;
	if (!H || !UxReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_ux_view_json(H, Buf, Cap, Len); }, Bytes)
		|| !UxParse(FString(FUTF8ToTCHAR(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num()).Length(),
			FUTF8ToTCHAR(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num()).Get()), Out))
	{
		Out = FKodUxView();
		Out.Error = LOCTEXT("InvalidView", "Die Einstellungen konnten nicht gelesen werden.");
	}
	Cached = MoveTemp(Out);
}

bool FKodUxRegistry::Store()
{
	if (File.IsEmpty() || !Handle)
	{
		return true;
	}
	TArray<uint8> Bytes;
	KodUx* H = Handle;
	if (!UxReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_ux_save(H, Buf, Cap, Len); }, Bytes))
	{
		return false;
	}
	// Written next to the target, then moved over it: a crash never leaves half a file.
	IFileManager::Get().MakeDirectory(*FPaths::GetPath(File), true);
	const FString Temp = File + TEXT(".tmp");
	return FFileHelper::SaveArrayToFile(Bytes, *Temp) && IFileManager::Get().Move(*File, *Temp, true, true);
}

bool FKodUxRegistry::Finish(int32 Status, const uint32& Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = UxError(Status != KOD_STATUS_OK ? 3 : Code);
		bMessageError = true;
		Changed.Broadcast();
		return false;
	}
	Refresh();
	if (!Store())
	{
		Message = LOCTEXT("WriteFailed", "Die Einstellungen konnten nicht gespeichert werden.");
		bMessageError = true;
	}
	else
	{
		Message = FText::GetEmpty();
		bMessageError = false;
	}
	Changed.Broadcast();
	return true;
}

bool FKodUxRegistry::Apply(const FKodUxPrefs& P)
{
	uint32 Code = 0;
	const auto Narrow = [](int32 V) { return static_cast<uint16>(FMath::Clamp(V, 0, 65535)); };
	return Finish(kod_ux_apply(Handle, P.Locale, Narrow(P.Width), Narrow(P.Height), Narrow(P.UiScale), P.ColorMode, P.Density,
		P.bTutorial ? 1 : 0, P.bTooltips ? 1 : 0, P.NotifyMask, P.Volume[0], P.Volume[1], P.Volume[2], Narrow(P.FrameCap), P.MapDetail, &Code), Code);
}

bool FKodUxRegistry::Bind(uint8 Action, const FString& Key, uint8 Mods)
{
	uint32 Code = 0;
	const FUxUtf8 K(Key);
	return Finish(kod_ux_bind(Handle, Action, K.Ptr(), K.Len(), Mods, &Code), Code);
}

bool FKodUxRegistry::ResetShortcuts()
{
	uint32 Code = 0;
	return Finish(kod_ux_reset_shortcuts(Handle, &Code), Code);
}

int32 FKodUxRegistry::ActionFor(const FString& Key, uint8 Mods) const
{
	uint8 Action = 255;
	const FUxUtf8 K(Key);
	if (!Handle || Key.IsEmpty() || kod_ux_action_for(Handle, K.Ptr(), K.Len(), Mods, &Action) != KOD_STATUS_OK || Action == 255)
	{
		return -1;
	}
	return Action;
}

uint8 FKodUxRegistry::ModsOf(const FKeyEvent& Event)
{
	// Command on macOS counts as Control, like the platform's own shortcuts.
	return ((Event.IsControlDown() || Event.IsCommandDown()) ? 1 : 0) | (Event.IsShiftDown() ? 2 : 0) | (Event.IsAltDown() ? 4 : 0);
}

int32 FKodUxRegistry::ActionFor(const FKeyEvent& Event) const
{
	return ActionFor(Event.GetKey().GetFName().ToString(), ModsOf(Event));
}

bool FKodUxRegistry::CompleteStep(uint8 Step)
{
	uint32 Code = 0;
	return Finish(kod_ux_complete_step(Handle, Step, &Code), Code);
}

void FKodUxRegistry::Reached(uint8 Step)
{
	if (Handle && Cached.Prefs.bTutorial && Cached.Step == Step)
	{
		CompleteStep(Step);
	}
}

bool FKodUxRegistry::SkipTutorial()
{
	uint32 Code = 0;
	return Finish(kod_ux_skip_tutorial(Handle, &Code), Code);
}

bool FKodUxRegistry::RestartTutorial()
{
	uint32 Code = 0;
	return Finish(kod_ux_restart_tutorial(Handle, &Code), Code);
}

bool FKodUxRegistry::Notify(uint8 Category, const FText& Text, int64 Date)
{
	uint32 Code = 0;
	// Long texts are shortened to the 200 bytes a notification keeps, on a character boundary.
	FString S = Text.ToString().TrimStartAndEnd();
	while (FTCHARToUTF8(*S).Length() > 200)
	{
		S.LeftChopInline(1);
	}
	const FUxUtf8 T(S);
	return Finish(kod_ux_notify(Handle, Category, T.Ptr(), T.Len(), Date, &Code), Code);
}

bool FKodUxRegistry::MarkRead(uint32 Id)
{
	uint32 Code = 0;
	return Finish(kod_ux_mark_read(Handle, Id, &Code), Code);
}

bool FKodUxRegistry::Dismiss(uint32 Id)
{
	uint32 Code = 0;
	return Finish(kod_ux_dismiss(Handle, Id, &Code), Code);
}

FString FKodUxRegistry::CultureName(uint8 Locale)
{
	return Locale == 1 ? TEXT("en") : TEXT("de");
}

float FKodUxRegistry::EffectiveScale(const FKodUxPrefs& P)
{
	const float Density = P.Density == 0 ? 0.9f : (P.Density == 2 ? 1.1f : 1.f);
	return P.UiScale / 100.f * Density;
}

void FKodUxRegistry::ApplyToApp(bool bWindow) const
{
	const FKodUxPrefs& P = Cached.Prefs;
	KodColorModes::Current = P.ColorMode;
	KodColorModes::MapDetail = P.MapDetail;
	FInternationalization::Get().SetCurrentCulture(CultureName(P.Locale));
	if (FSlateApplication::IsInitialized())
	{
		FSlateApplication::Get().SetApplicationScale(EffectiveScale(P));
		FSlateApplication::Get().SetAllowTooltips(P.bTooltips);
	}
	if (GEngine)
	{
		GEngine->SetMaxFPS(static_cast<float>(P.FrameCap));
		if (bWindow && !GIsEditor)
		{
			if (UGameUserSettings* Settings = GEngine->GetGameUserSettings())
			{
				Settings->SetScreenResolution(FIntPoint(P.Width, P.Height));
				Settings->ApplyResolutionSettings(false);
				Settings->SaveSettings();
			}
		}
	}
	FApp::SetVolumeMultiplier(P.Volume[0] / 100.f);
}

const TArray<FIntPoint>& FKodUxRegistry::Resolutions()
{
	static const TArray<FIntPoint> List = {{1280, 720}, {1600, 900}, {1920, 1080}, {2560, 1440}, {3840, 2160}};
	return List;
}

const TArray<int32>& FKodUxRegistry::FrameCaps()
{
	static const TArray<int32> List = {30, 60, 120, 0};
	return List;
}

FText FKodUxRegistry::FormatNumber(double Number, uint8 Locale, int32 Fraction)
{
	FNumberFormattingOptions Options;
	Options.SetMinimumFractionalDigits(Fraction).SetMaximumFractionalDigits(Fraction);
	return FText::AsNumber(Number, &Options, FInternationalization::Get().GetCulture(CultureName(Locale)));
}

int64 FKodUxRegistry::EncodeDate(int32 Year, int32 Month, int32 Day)
{
	return static_cast<int64>(Year) * 10000 + Month * 100 + Day;
}

FText FKodUxRegistry::DateText(int64 Date)
{
	const int64 Rest = ((Date % 10000) + 10000) % 10000;
	const int64 Year = (Date - Rest) / 10000;
	const int32 Month = static_cast<int32>(Rest / 100), Day = static_cast<int32>(Rest % 100);
	if (Month < 1 || Month > 12 || Day < 1 || Day > 31)
	{
		return FText::GetEmpty();
	}
	// Astronomical year 0 is 1 v. Chr.
	return FKodGameRegistry::DateText(Day, Month, Year <= 0, static_cast<int32>(Year <= 0 ? 1 - Year : Year));
}

FText FKodUxRegistry::ActionName(uint8 Action)
{
	switch (Action)
	{
	case TogglePause: return LOCTEXT("ActPause", "Pause / Weiter");
	case SpeedUp: return LOCTEXT("ActFaster", "Schneller");
	case SpeedDown: return LOCTEXT("ActSlower", "Langsamer");
	case Search: return LOCTEXT("ActSearch", "Befehlszentrale (Suche)");
	case Settings: return LOCTEXT("ActSettings", "Einstellungen");
	case GameControl: return LOCTEXT("ActGame", "Spielsteuerung");
	case QuickSave: return LOCTEXT("ActQuickSave", "Schnellspeichern");
	case Close: return LOCTEXT("ActClose", "Fenster schließen");
	default: return FText::GetEmpty();
	}
}

FText FKodUxRegistry::StepName(uint8 Step)
{
	switch (Step)
	{
	case StepMap: return LOCTEXT("StepMap", "Karte");
	case StepTime: return LOCTEXT("StepTime", "Zeit");
	case StepState: return LOCTEXT("StepState", "Staat");
	case StepSearch: return LOCTEXT("StepSearch", "Suche");
	case StepSettings: return LOCTEXT("StepSettings", "Einstellungen");
	case StepSave: return LOCTEXT("StepSave", "Speichern");
	default: return FText::GetEmpty();
	}
}

FText FKodUxRegistry::StepHint(uint8 Step)
{
	switch (Step)
	{
	case StepMap: return LOCTEXT("HintMap", "Ziehen verschiebt die Karte, das Mausrad zoomt; ← und → wechseln das Jahr.");
	case StepTime: return LOCTEXT("HintTime", "Oben startest und pausierst du die Zeit; » erhöht die Geschwindigkeit.");
	case StepState: return LOCTEXT("HintState", "Klicke einen Staat auf der Karte an; rechts erscheinen seine Daten und Fenster.");
	case StepSearch: return LOCTEXT("HintSearch", "Die Befehlszentrale (Strg+F oder „Suche“) findet Fenster, Befehle und Staaten.");
	case StepSettings: return LOCTEXT("HintSettings", "Unter „Einstellungen“ stellst du Sprache, Skalierung, Farbmodus und Tasten ein.");
	case StepSave: return LOCTEXT("HintSave", "Speichere das Spiel unter System → Spielstände oder mit F5.");
	default: return FText::GetEmpty();
	}
}

FText FKodUxRegistry::CategoryName(uint8 Category)
{
	switch (Category)
	{
	case 0: return LOCTEXT("CatGame", "Spiel");
	case 1: return LOCTEXT("CatDiplomacy", "Diplomatie");
	case 2: return LOCTEXT("CatEconomy", "Wirtschaft");
	case 3: return LOCTEXT("CatConstruction", "Bau");
	default: return FText::GetEmpty();
	}
}

FText FKodUxRegistry::ColorModeName(uint8 Mode)
{
	switch (Mode)
	{
	case 0: return LOCTEXT("ColStandard", "Standard");
	case 1: return LOCTEXT("ColProtan", "Protanopie (Rot)");
	case 2: return LOCTEXT("ColDeutan", "Deuteranopie (Grün)");
	case 3: return LOCTEXT("ColTritan", "Tritanopie (Blau)");
	case 4: return LOCTEXT("ColContrast", "Hoher Kontrast");
	default: return FText::GetEmpty();
	}
}

FText FKodUxRegistry::DensityName(uint8 Density)
{
	switch (Density)
	{
	case 0: return LOCTEXT("DenCompact", "Kompakt");
	case 2: return LOCTEXT("DenComfort", "Großzügig");
	default: return LOCTEXT("DenStandard", "Standard");
	}
}

FText FKodUxRegistry::DetailName(uint8 Detail)
{
	switch (Detail)
	{
	case 0: return LOCTEXT("DetLow", "Niedrig");
	case 2: return LOCTEXT("DetHigh", "Hoch");
	default: return LOCTEXT("DetMedium", "Mittel");
	}
}

FText FKodUxRegistry::LocaleName(uint8 Locale)
{
	return Locale == 1 ? LOCTEXT("LocEn", "English") : LOCTEXT("LocDe", "Deutsch");
}

FText FKodUxRegistry::FrameCapText(int32 Cap)
{
	return Cap == 0 ? LOCTEXT("FpsUnlimited", "Unbegrenzt") : FText::Format(LOCTEXT("Fps", "{0} Bilder/s"), FText::AsNumber(Cap));
}

FText FKodUxRegistry::ChordText(const FString& Key, uint8 Mods)
{
	FString Out;
	if (Mods & 1)
	{
		Out += TEXT("Strg+");
	}
	if (Mods & 2)
	{
		Out += TEXT("Umschalt+");
	}
	if (Mods & 4)
	{
		Out += TEXT("Alt+");
	}
	const FKey K(*Key);
	return FText::FromString(Out + (K.IsValid() ? K.GetDisplayName(false).ToString() : Key));
}

#undef LOCTEXT_NAMESPACE
