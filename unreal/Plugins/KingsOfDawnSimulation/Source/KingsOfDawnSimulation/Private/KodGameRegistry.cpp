#include "KodGameRegistry.h"

#include "Dom/JsonObject.h"
#include "HAL/FileManager.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAiRegistry.h"
#include "KodSimulationHandle.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodGame"

namespace
{
	/** German text for a rejected game command (Rust message mapped, otherwise by code). */
	FText GameError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FRule { const TCHAR* Needle; FText Text; };
		const FRule Rules[] = {
			{TEXT("speed"), LOCTEXT("Speed", "Die Geschwindigkeit liegt zwischen 1 und 5.")},
			{TEXT("jump target must be later"), LOCTEXT("JumpLater", "Ein Datumssprung führt nur in die Zukunft.")},
			{TEXT("jump at most"), LOCTEXT("JumpFar", "Ein Datumssprung reicht höchstens 100 Jahre.")},
			{TEXT("no year zero"), LOCTEXT("YearZero", "Ein Jahr null gibt es nicht.")},
			{TEXT("supported range"), LOCTEXT("Range", "Dieses Datum liegt außerhalb des unterstützten Zeitraums.")},
			{TEXT("not run by the player"), LOCTEXT("NotPlayer", "Dieser Staat wird nicht vom Spieler gesteuert.")},
			{TEXT("save name"), LOCTEXT("Name", "Der Name eines Spielstands hat 1 bis 64 Zeichen.")},
			{TEXT("checksum"), LOCTEXT("Corrupt", "Der Spielstand ist beschädigt (Prüfsumme).")},
			{TEXT("state hash"), LOCTEXT("HashMismatch", "Der Spielstand ist beschädigt: Die Wiedergabe ergibt einen anderen Zustand.")},
			{TEXT("does not replay"), LOCTEXT("Replay", "Der Spielstand ist beschädigt: Das Befehlsprotokoll passt nicht.")},
			{TEXT("unsupported save schema"), LOCTEXT("Schema", "Der Spielstand stammt aus einer neueren Version.")},
			{TEXT("not a game save"), LOCTEXT("Foreign", "Die Datei ist kein Spielstand von Kings of Dawn.")},
			{TEXT("read failed"), LOCTEXT("Read", "Der Spielstand konnte nicht gelesen werden.")},
			{TEXT("write failed"), LOCTEXT("Write", "Der Spielstand konnte nicht geschrieben werden.")},
			{TEXT("save modules"), LOCTEXT("Modules", "Die Spieldaten konnten nicht in den Spielstand übernommen werden.")},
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
		case 1: return LOCTEXT("Unauthorized", "Ein Datumssprung ist nur im Sandkasten erlaubt.");
		case 2: return LOCTEXT("Unknown", "Der Staat wurde nicht gefunden.");
		case 3: return LOCTEXT("Invalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("Conflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("Failed", "Die Aktion ist fehlgeschlagen.");
		}
	}

	bool GameReadJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, FString& Out)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		TArray<uint8> Bytes;
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		if (Call(Bytes.GetData(), Length, &Length) != KOD_STATUS_OK)
		{
			return false;
		}
		const FUTF8ToTCHAR Converted(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), static_cast<int32>(Length));
		Out = FString(Converted.Length(), Converted.Get());
		return true;
	}

	template <typename T>
	bool GameRead(const FJsonObject& Object, const TCHAR* Key, double Min, double Max, T& Out)
	{
		double Value = 0;
		if (!Object.TryGetNumberField(Key, Value) || !FMath::IsFinite(Value) || Value < Min || Value > Max || Value != FMath::FloorToDouble(Value))
		{
			return false;
		}
		Out = static_cast<T>(Value);
		return true;
	}

	bool GameReadDate(const FJsonObject& Root, int32& Year, int32& Month, int32& Day, bool& bBc, int32& EraYear)
	{
		FString Era;
		const bool bOk = GameRead(Root, TEXT("year"), -100000, 100000, Year) && GameRead(Root, TEXT("month"), 1, 12, Month)
			&& GameRead(Root, TEXT("day"), 1, 31, Day) && GameRead(Root, TEXT("era_year"), 1, 100001, EraYear)
			&& Root.TryGetStringField(TEXT("era"), Era) && (Era == TEXT("bc") || Era == TEXT("ad"));
		bBc = Era == TEXT("bc");
		return bOk;
	}

}

FKodGameRegistry::FKodGameRegistry(TSharedRef<FKodAiRegistry> InAi)
	: Ai(InAi)
	, SaveDir(FPaths::ProjectSavedDir() / TEXT("SaveGames") / TEXT("KingsOfDawn"))
{
	Refresh();
}

bool FKodGameRegistry::IsValid() const
{
	return Ai->Handle != nullptr && Cached.Error.IsEmpty();
}

bool FKodGameRegistry::Finish(int32 Status, const uint32& Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = GameError(Status != KOD_STATUS_OK ? 3 : Code);
		bMessageError = true;
		return false;
	}
	Message = FText::GetEmpty();
	bMessageError = false;
	return true;
}

void FKodGameRegistry::Refresh()
{
	FKodGameView Out;
	FString Json;
	TSharedPtr<FJsonObject> Root;
	KodAi* Handle = Ai->Handle;
	FString Mode, Complexity, Hash;
	if (!Handle || !GameReadJson([Handle](uint8* Buf, size_t Cap, size_t* Len) { return kod_game_view_json(Handle, Buf, Cap, Len); }, Json)
		|| !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root
		|| !GameReadDate(*Root, Out.Year, Out.Month, Out.Day, Out.bBc, Out.EraYear)
		|| !Root->TryGetBoolField(TEXT("paused"), Out.bPaused) || !GameRead(*Root, TEXT("speed"), 1, 5, Out.Speed)
		|| !Root->TryGetStringField(TEXT("mode"), Mode) || !Root->TryGetStringField(TEXT("complexity"), Complexity)
		|| !GameRead(*Root, TEXT("states"), 0, 64, Out.States) || !GameRead(*Root, TEXT("autosave"), 0, 2, Out.Autosave)
		|| !GameRead(*Root, TEXT("player"), 0, MAX_uint32, Out.Player) || !GameRead(*Root, TEXT("commands"), 0, MAX_uint32, Out.Commands)
		|| !GameRead(*Root, TEXT("months"), 0, MAX_uint32, Out.Months) || !Root->TryGetStringField(TEXT("hash"), Out.Hash))
	{
		Out.Error = Handle ? LOCTEXT("InvalidView", "Die Spielansicht konnte nicht gelesen werden.") : LOCTEXT("Unavailable", "Kein Spiel geladen.");
		Cached = Out;
		return;
	}
	Out.bSandbox = Mode == TEXT("sandbox");
	Out.Complexity = Complexity == TEXT("simple") ? 0 : (Complexity == TEXT("full") ? 2 : 1);
	Root->TryGetStringField(TEXT("save"), Out.SaveName);
	Cached = Out;
}

void FKodGameRegistry::Notify(bool bWorld)
{
	Refresh();
	if (bWorld)
	{
		// The world changed (month close, new game, load): the AI panel and
		// the atlas follow.
		Ai->Changed.Broadcast();
	}
	Changed.Broadcast();
}

bool FKodGameRegistry::NewGame(bool bSandbox, uint8 Complexity, int32 Year, uint8 Month, uint8 Day, bool bPlay)
{
	KodAi* Handle = nullptr;
	const int32 Status = kod_game_create(KOD_ABI_VERSION, bSandbox ? 1 : 0, Complexity, Year, Month, Day, bPlay ? 1 : 0, &Handle);
	if (!Finish(Status, 0) || !Handle)
	{
		return false;
	}
	Pending = 0.0;
	LastAutosave = 0;
	Ai->Adopt(Handle);
	NewGameStarted.Broadcast();
	Notify(true);
	return true;
}

bool FKodGameRegistry::SetPaused(bool bPaused)
{
	uint32 Code = 0;
	const bool bOk = Ai->Handle && Finish(kod_game_set_paused(Ai->Handle, bPaused ? 1 : 0, &Code), Code);
	Pending = 0.0;
	Notify(false);
	return bOk;
}

bool FKodGameRegistry::SetSpeed(uint8 Speed)
{
	uint32 Code = 0;
	const bool bOk = Ai->Handle && Finish(kod_game_set_speed(Ai->Handle, Speed, &Code), Code);
	Notify(false);
	return bOk;
}

void FKodGameRegistry::AddSaveModule(FKodSaveModule Module)
{
	Modules.Add(MoveTemp(Module));
}

bool FKodGameRegistry::PushModules()
{
	if (!Ai->Handle || kod_game_clear_modules(Ai->Handle) != KOD_STATUS_OK)
	{
		return false;
	}
	for (const FKodSaveModule& Module : Modules)
	{
		TArray<uint8> Bytes;
		const FTCHARToUTF8 K(*Module.Key);
		if (!Module.Save || !Module.Save(Bytes) || Bytes.IsEmpty()
			|| kod_game_set_module(Ai->Handle, reinterpret_cast<const uint8*>(K.Get()), K.Length(), Bytes.GetData(), Bytes.Num()) != KOD_STATUS_OK)
		{
			UE_LOG(LogKodSimulation, Warning, TEXT("Game save: module %s not saved: %s"), *Module.Key, *FKodSimulationHandle::LastError());
			return false;
		}
	}
	return true;
}

void FKodGameRegistry::Autosave(uint8 Slot)
{
	if (Slot == 0)
	{
		return;
	}
	if (!PushModules())
	{
		Message = LOCTEXT("ModulesNotSaved", "Die Spieldaten konnten nicht in den Spielstand übernommen werden.");
		bMessageError = true;
		return;
	}
	const FString Name = FString::Printf(TEXT("Autosave %d"), Slot);
	const FString Path = SaveDir / FString::Printf(TEXT("autosave-%d.kodgame"), Slot);
	IFileManager::Get().MakeDirectory(*SaveDir, true);
	const FTCHARToUTF8 P(*Path);
	const FTCHARToUTF8 N(*Name);
	if (kod_game_save_file(Ai->Handle, reinterpret_cast<const uint8*>(P.Get()), P.Length(), reinterpret_cast<const uint8*>(N.Get()), N.Length(), 1) == KOD_STATUS_OK)
	{
		LastAutosave = Slot;
	}
	else
	{
		Message = GameError(3);
		bMessageError = true;
	}
}

bool FKodGameRegistry::AdvanceDays(uint32 Days)
{
	if (!Ai->Handle)
	{
		return false;
	}
	const uint32 MonthsBefore = Cached.Months;
	uint32 Code = 0;
	uint8 Slot = 0;
	const bool bOk = Finish(kod_game_advance_days(Ai->Handle, Days, &Code, &Slot), Code);
	if (bOk)
	{
		Autosave(Slot);
	}
	Refresh();
	Notify(Cached.Months != MonthsBefore);
	return bOk;
}

bool FKodGameRegistry::JumpTo(bool bBc, int32 EraYear, uint8 Month, uint8 Day)
{
	if (!Ai->Handle || EraYear < 0)
	{
		return false;
	}
	uint32 Code = 0;
	uint8 Slot = 0;
	const bool bOk = Finish(kod_game_jump_to(Ai->Handle, bBc ? 1 : 0, static_cast<uint32>(EraYear), Month, Day, &Code, &Slot), Code);
	if (bOk)
	{
		Autosave(Slot);
	}
	Notify(bOk);
	return bOk;
}

bool FKodGameRegistry::SetObserver(uint32 Polity)
{
	uint32 Code = 0;
	const bool bOk = Ai->Handle && Finish(kod_game_set_observer(Ai->Handle, Polity, &Code), Code);
	Notify(bOk);
	return bOk;
}

bool FKodGameRegistry::SetAutosave(uint8 Policy)
{
	uint32 Code = 0;
	const bool bOk = Ai->Handle && Finish(kod_game_set_autosave(Ai->Handle, Policy, &Code), Code);
	Notify(false);
	return bOk;
}

bool FKodGameRegistry::ReplayCheck(bool& bOutEqual)
{
	bOutEqual = false;
	return Ai->ReplayCheck(bOutEqual);
}

bool FKodGameRegistry::Save(const FString& Name, uint8 Kind)
{
	if (!Ai->Handle)
	{
		return false;
	}
	// File name from the save name: ASCII letters and digits, the rest as '-'.
	FString File;
	for (const TCHAR C : Name)
	{
		File.AppendChar(C < 128 && FChar::IsAlnum(C) ? FChar::ToLower(C) : TEXT('-'));
	}
	if (File.IsEmpty() || FTCHARToUTF8(*Name).Length() > 64)
	{
		Message = LOCTEXT("NameRule", "Der Name eines Spielstands hat 1 bis 64 Zeichen.");
		bMessageError = true;
		return false;
	}
	if (!PushModules())
	{
		Message = LOCTEXT("ModulesNotSaved", "Die Spieldaten konnten nicht in den Spielstand übernommen werden.");
		bMessageError = true;
		Notify(false);
		return false;
	}
	IFileManager::Get().MakeDirectory(*SaveDir, true);
	// A file is reused only by a save of the same name and kind (manual or fork,
	// not autosave); another save is never overwritten (#379).
	FString Path = SaveDir / (File + TEXT(".kodgame"));
	for (int32 N = 2; IFileManager::Get().FileExists(*Path); ++N)
	{
		const FKodSaveInfo Old = ReadInfo(Path);
		if (!Old.bBroken && Old.Name == Name && Old.Kind != 1 && (Old.Kind == 2) == (Kind == 2))
		{
			break;
		}
		Path = SaveDir / FString::Printf(TEXT("%s-%d.kodgame"), *File, N);
	}
	const FTCHARToUTF8 P(*Path);
	const FTCHARToUTF8 N(*Name);
	const bool bOk = Finish(kod_game_save_file(Ai->Handle, reinterpret_cast<const uint8*>(P.Get()), P.Length(), reinterpret_cast<const uint8*>(N.Get()), N.Length(), Kind), 0);
	if (bOk)
	{
		Message = FText::Format(Kind == 2 ? LOCTEXT("Forked", "Abzweigung „{0}“ gespeichert.") : LOCTEXT("Saved", "Spielstand „{0}“ gespeichert."), FText::FromString(Name));
	}
	Notify(false);
	return bOk;
}

bool FKodGameRegistry::Load(const FString& Path)
{
	KodAi* Handle = nullptr;
	const FTCHARToUTF8 P(*Path);
	if (!Finish(kod_game_load_file(KOD_ABI_VERSION, reinterpret_cast<const uint8*>(P.Get()), P.Length(), &Handle), 0) || !Handle)
	{
		return false;
	}
	// Every module first checks its saved state; only when all accept do the
	// world and the registries change (#167).
	TArray<TFunction<void()>> Steps;
	for (const FKodSaveModule& Module : Modules)
	{
		const FTCHARToUTF8 K(*Module.Key);
		const uint8* Key = reinterpret_cast<const uint8*>(K.Get());
		size_t Len = 0;
		uint8 bFound = 0;
		TArray<uint8> Bytes;
		int32 Status = kod_game_module(Handle, Key, K.Length(), nullptr, 0, &Len, &bFound);
		if (bFound && Status == KOD_STATUS_BUFFER_TOO_SMALL)
		{
			Bytes.SetNumUninitialized(static_cast<int32>(Len));
			Status = kod_game_module(Handle, Key, K.Length(), Bytes.GetData(), Len, &Len, &bFound);
		}
		TFunction<void()> Step = (Status == KOD_STATUS_OK && Module.Prepare) ? Module.Prepare(bFound ? &Bytes : nullptr) : TFunction<void()>();
		if (!Step)
		{
			kod_ai_destroy(Handle);
			Message = FText::Format(LOCTEXT("ModuleRejected", "Der Spielstand enthält ungültige Spieldaten ({0}) und wurde nicht geladen."), FText::FromString(Module.Key));
			bMessageError = true;
			Notify(false);
			return false;
		}
		Steps.Add(MoveTemp(Step));
	}
	for (const TFunction<void()>& Step : Steps)
	{
		Step();
	}
	Pending = 0.0;
	Ai->Adopt(Handle);
	Refresh();
	Message = FText::Format(LOCTEXT("Loaded", "Spielstand „{0}“ geladen."), FText::FromString(Cached.SaveName));
	Notify(true);
	return true;
}

FKodSaveInfo FKodGameRegistry::ReadInfo(const FString& Path)
{
	FKodSaveInfo Out;
	Out.Path = Path;
	Out.Name = FPaths::GetBaseFilename(Path);
	FString Json;
	TSharedPtr<FJsonObject> Root;
	const FTCHARToUTF8 P(*Path);
	FString Kind, Mode;
	const bool bRead = GameReadJson([&P](uint8* Buf, size_t Cap, size_t* Len)
	{
		return kod_game_read_manifest(reinterpret_cast<const uint8*>(P.Get()), P.Length(), Buf, Cap, Len);
	}, Json);
	if (!bRead || !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root
		|| !Root->TryGetStringField(TEXT("name"), Out.Name) || !Root->TryGetStringField(TEXT("kind"), Kind)
		|| !GameReadDate(*Root, Out.Year, Out.Month, Out.Day, Out.bBc, Out.EraYear)
		|| !Root->TryGetStringField(TEXT("mode"), Mode) || !Root->TryGetStringField(TEXT("hash"), Out.Hash))
	{
		Out.bBroken = true;
		Out.Error = GameError(3);
		return Out;
	}
	Out.Kind = Kind == TEXT("auto") ? 1 : (Kind == TEXT("fork") ? 2 : 0);
	Root->TryGetStringField(TEXT("parent"), Out.Parent);
	Out.bSandbox = Mode == TEXT("sandbox");
	return Out;
}

TArray<FKodSaveInfo> FKodGameRegistry::ListSaves() const
{
	TArray<FString> Files;
	IFileManager::Get().FindFiles(Files, *(SaveDir / TEXT("*.kodgame")), true, false);
	Files.Sort();
	TArray<FKodSaveInfo> Out;
	for (const FString& File : Files)
	{
		Out.Add(ReadInfo(SaveDir / File));
	}
	return Out;
}

FString FKodGameRegistry::NextSaveName() const
{
	const TArray<FKodSaveInfo> Saves = ListSaves();
	for (int32 N = 1;; ++N)
	{
		const FString Name = FString::Printf(TEXT("Spielstand %d"), N);
		if (!Saves.ContainsByPredicate([&Name](const FKodSaveInfo& S) { return S.Name == Name; }))
		{
			return Name;
		}
	}
}

FString FKodGameRegistry::NextForkName(const FString& Current) const
{
	const TArray<FKodSaveInfo> Saves = ListSaves();
	for (int32 N = 1;; ++N)
	{
		const FString Suffix = N == 1 ? FString() : FString::Printf(TEXT(" (%d)"), N);
		// Shorten the base until the name fits 64 bytes (UTF-8).
		FString Base = TEXT("Abzweigung ") + Current;
		while (!Base.IsEmpty() && FTCHARToUTF8(*(Base + Suffix)).Length() > 64)
		{
			Base.LeftChopInline(1);
		}
		const FString Name = Base.TrimEnd() + Suffix;
		if (!Saves.ContainsByPredicate([&Name](const FKodSaveInfo& S) { return S.Name == Name; }))
		{
			return Name;
		}
	}
}

double FKodGameRegistry::DaysPerSecond(uint8 Speed)
{
	static const double Rates[] = {1.0, 2.0, 5.0, 10.0, 30.0};
	return Rates[FMath::Clamp<int32>(Speed, 1, 5) - 1];
}

uint32 FKodGameRegistry::Tick(float DeltaSeconds)
{
	if (!Ai->Handle || Cached.bPaused || !Cached.Error.IsEmpty())
	{
		Pending = 0.0;
		return 0;
	}
	// A long frame never runs more than one second of game time.
	Pending += DaysPerSecond(Cached.Speed) * FMath::Clamp(static_cast<double>(DeltaSeconds), 0.0, 1.0);
	const uint32 Days = static_cast<uint32>(FMath::FloorToDouble(Pending));
	if (Days == 0)
	{
		return 0;
	}
	Pending -= Days;
	if (!AdvanceDays(Days))
	{
		// The end of the supported range (or an error) stops the clock.
		SetPaused(true);
		return 0;
	}
	return Days;
}

FText FKodGameRegistry::DateText(int32 Day, int32 Month, bool bBc, int32 EraYear)
{
	static const TCHAR* const Months[] = {TEXT("Januar"), TEXT("Februar"), TEXT("März"), TEXT("April"), TEXT("Mai"), TEXT("Juni"),
		TEXT("Juli"), TEXT("August"), TEXT("September"), TEXT("Oktober"), TEXT("November"), TEXT("Dezember")};
	const FText MonthName = FText::FromString(Months[FMath::Clamp(Month, 1, 12) - 1]);
	const FText YearText = FText::AsNumber(EraYear, &FNumberFormattingOptions::DefaultNoGrouping());
	return bBc ? FText::Format(LOCTEXT("DateBc", "{0}. {1} {2} v. Chr."), FText::AsNumber(Day), MonthName, YearText)
		: FText::Format(LOCTEXT("DateAd", "{0}. {1} {2}"), FText::AsNumber(Day), MonthName, YearText);
}

FText FKodGameRegistry::SpeedText(uint8 Speed)
{
	return FText::Format(LOCTEXT("SpeedValue", "{0}×"), FText::AsNumber(Speed));
}

FText FKodGameRegistry::AutosaveName(uint8 Policy)
{
	switch (Policy)
	{
	case 0: return LOCTEXT("AutoOff", "Aus");
	case 2: return LOCTEXT("AutoYearly", "Jährlich");
	default: return LOCTEXT("AutoMonthly", "Monatlich");
	}
}

FText FKodGameRegistry::ComplexityName(uint8 Complexity)
{
	switch (Complexity)
	{
	case 0: return LOCTEXT("CxSimple", "Einfach (8 Staaten)");
	case 2: return LOCTEXT("CxFull", "Voll (64 Staaten)");
	default: return LOCTEXT("CxStandard", "Standard (20 Staaten)");
	}
}

FText FKodGameRegistry::KindName(uint8 Kind)
{
	switch (Kind)
	{
	case 1: return LOCTEXT("KindAuto", "Autosave");
	case 2: return LOCTEXT("KindFork", "Abzweigung");
	default: return LOCTEXT("KindManual", "Manuell");
	}
}

#undef LOCTEXT_NAMESPACE
