#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodPolityRegistry.h"
#include "KodSettlementRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"

namespace
{
	TSharedPtr<SButton> KodGameButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodGameUiTest, "KingsOfDawn.Game.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodGameUiTest::RunTest(const FString& Parameters)
{
	const auto Ai = MakeShared<FKodAiRegistry>();
	if (!TestTrue(TEXT("AI world"), Ai->Create(6, 1936, true)))
	{
		return false;
	}
	const auto Game = MakeShared<FKodGameRegistry>(Ai);
	const FString Dir = FPaths::ProjectSavedDir() / TEXT("KodGameUiTest");
	IFileManager::Get().DeleteDirectory(*Dir, false, true);
	Game->SetSaveDirectory(Dir);
	const auto VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetAiRegistry(Ai);
	VM->SetGameRegistry(Game);
	const TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);

	auto Click = [this, &Panel](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodGameButton(Panel, Label);
		if (!TestTrue(FString::Printf(TEXT("enabled button %s"), Label), Button.IsValid() && Button->IsEnabled()))
		{
			return false;
		}
		Button->SimulateClick();
		return true;
	};
	auto Has = [&Panel](const TCHAR* Label) { return KodSlateTest::HasText(Panel, Label); };
	auto HasPart = [&Panel](const TCHAR* Part)
	{
		return KodSlateTest::FindWidget(Panel, [Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	};
	auto Text = [&Panel](int32 Index)
	{
		const TArray<FText> Texts = Panel->GetGameTexts();
		return Texts.IsValidIndex(Index) ? Texts[Index].ToString() : FString();
	};

	// The top bar opens the game panel (mockup F-39: date, pause, run, faster, speed, System).
	TestTrue(TEXT("top bar"), Has(TEXT("Pause")) && Has(TEXT("Start")) && Has(TEXT("»")) && Has(TEXT("×1")));
	if (!Click(TEXT("System")))
	{
		return false;
	}
	TestTrue(TEXT("panel open"), Panel->IsGameOpen());
	TestTrue(TEXT("mockup tabs"), Has(TEXT("Spielmodus")) && Has(TEXT("Zeit")) && Has(TEXT("Spielstände")));
	TestTrue(TEXT("mockup sections"), Has(TEXT("Zeit / Auswahl")) && Has(TEXT("Details")) && Has(TEXT("Aktionen")));
	TestTrue(TEXT("speed buttons"), Has(TEXT("1×")) && Has(TEXT("5×")));
	if (!TestEqual(TEXT("detail rows"), Panel->GetGameTexts().Num(), 5))
	{
		return false;
	}
	TestEqual(TEXT("mode"), Text(0), FString(TEXT("Sandkasten")));
	TestEqual(TEXT("date"), Text(1), FString(TEXT("1. Januar 1936")));
	TestEqual(TEXT("speed"), Text(2), FString(TEXT("1× · 1 Tage/s")));
	TestEqual(TEXT("paused"), Text(3), FString(TEXT("Ja")));
	TestEqual(TEXT("autosave"), Text(4), FString(TEXT("Monatlich")));

	// 3× runs the clock at five days per second; pause stops it.
	if (!Click(TEXT("3×")))
	{
		return false;
	}
	TestEqual(TEXT("speed 3"), Text(2), FString(TEXT("3× · 5 Tage/s")));
	TestEqual(TEXT("running"), Text(3), FString(TEXT("Nein")));
	TestEqual(TEXT("one second"), Game->Tick(1.f), 5u);
	TestEqual(TEXT("date after a second"), Text(1), FString(TEXT("6. Januar 1936")));
	if (!Click(TEXT("Pause")))
	{
		return false;
	}
	TestEqual(TEXT("paused again"), Text(3), FString(TEXT("Ja")));
	TestEqual(TEXT("no time while paused"), Game->Tick(1.f), 0u);

	// Steps and sandbox jumps.
	if (!Click(TEXT("+30 Tage")) || !Click(TEXT("Sprung +1 Jahr")))
	{
		return false;
	}
	TestEqual(TEXT("date after steps"), Text(1), FString(TEXT("5. Februar 1937")));

	// Saves: manual save, fork, list, load.
	Panel->SetGameTab(2);
	TestTrue(TEXT("fork needs a save"), KodGameButton(Panel, TEXT("Abzweigung speichern")).IsValid() && !KodGameButton(Panel, TEXT("Abzweigung speichern"))->IsEnabled());
	if (!Click(TEXT("Spiel speichern")))
	{
		return false;
	}
	TestTrue(TEXT("saved note"), HasPart(TEXT("Spielstand „Spielstand 1“ gespeichert")));
	TestTrue(TEXT("save listed"), HasPart(TEXT("Spielstand 1 · Manuell · 5. Februar 1937")));
	TestTrue(TEXT("autosave listed"), HasPart(TEXT("Autosave")));
	if (!Click(TEXT("Abzweigung speichern")))
	{
		return false;
	}
	TestTrue(TEXT("fork listed"), HasPart(TEXT("Abzweigung Spielstand 1 · Abzweigung")));
	const FString SavedHash = Game->View().Hash;
	Panel->SetGameTab(1);
	if (!Click(TEXT("+30 Tage")))
	{
		return false;
	}
	TestNotEqual(TEXT("state moved on"), Game->View().Hash, SavedHash);
	Panel->SetGameTab(2);
	if (!Click(TEXT("Laden")))
	{
		return false;
	}
	TestEqual(TEXT("loaded state"), Game->View().Hash, SavedHash);
	TestTrue(TEXT("loaded note"), HasPart(TEXT("geladen")));
	Panel->SetGameTab(1);
	TestEqual(TEXT("loaded date"), Text(1), FString(TEXT("5. Februar 1937")));

	// Game mode: take over a state, then a new realism game without date jumps.
	Panel->SetGameTab(0);
	if (!Click(TEXT("Staat 1 übernehmen")))
	{
		return false;
	}
	TestTrue(TEXT("player state"), HasPart(TEXT("Spieler · Staat 1")));
	if (!Click(TEXT("Realismus")) || !Click(TEXT("Neues Spiel starten")))
	{
		return false;
	}
	TestTrue(TEXT("new game note"), HasPart(TEXT("Neues Spiel gestartet")));
	Panel->SetGameTab(1);
	TestEqual(TEXT("realism"), Text(0), FString(TEXT("Realismus")));
	TestEqual(TEXT("new game date"), Text(1), FString(TEXT("1. Januar 1936")));
	TestTrue(TEXT("no jumps in realism"), KodGameButton(Panel, TEXT("Sprung +1 Jahr")).IsValid() && !KodGameButton(Panel, TEXT("Sprung +1 Jahr"))->IsEnabled());
	TestEqual(TEXT("AI world follows"), Ai->View(0).Agents.Num(), 20);

	Panel->SetGameOpen(false);
	TestFalse(TEXT("panel closed"), Panel->IsGameOpen());
	IFileManager::Get().DeleteDirectory(*Dir, false, true);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodGameModulesTest, "KingsOfDawn.Game.SavesSettlements",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** #167: founded states and their settlements (buildings, orders, funds) are saved and loaded with the game; a load is all or nothing. */
bool FKodGameModulesTest::RunTest(const FString& Parameters)
{
	const auto Ai = MakeShared<FKodAiRegistry>();
	const auto Polities = MakeShared<FKodPolityRegistry>();
	const auto Set = MakeShared<FKodSettlementRegistry>();
	if (!TestTrue(TEXT("create"), Ai->Create(6, 1936, true) && Polities->Create() && Set->Create()))
	{
		return false;
	}
	FKodGameRegistry Game(Ai);
	const FString Dir = FPaths::ProjectSavedDir() / TEXT("KodGameModulesTest");
	IFileManager::Get().DeleteDirectory(*Dir, false, true);
	Game.SetSaveDirectory(Dir);
	Game.AddSaveModule({TEXT("polity"), [Polities](TArray<uint8>& Out) { return Polities->SaveState(Out); },
		[Polities](const TArray<uint8>* Bytes) { return Polities->PrepareRestore(Bytes); }});
	Game.AddSaveModule({TEXT("settlement"), [Set](TArray<uint8>& Out) { return Set->SaveState(Out); },
		[Set](const TArray<uint8>* Bytes) { return Set->PrepareRestore(Bytes); }});

	// Test data: a founded state with a town, funds and a paid building order.
	TestTrue(TEXT("found state"), Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {}));
	const uint32 State = Polities->GetActive();
	TestEqual(TEXT("found town"), Set->FoundSettlements(State, {FKodSettlementSeed{10, TEXT("Hauptstadt"), 450}}, 1936), 1);
	TestTrue(TEXT("funds"), Set->SetFunds(State, 200000));
	TestTrue(TEXT("wood"), Set->SetGoods(State, 5, 5000));
	TestTrue(TEXT("steel"), Set->SetGoods(State, 2, 500));
	TestTrue(TEXT("order"), Set->BuildOnPalette(State, 10, 1));
	const FKodSettlementView Before = Set->View(State, 10);
	TestEqual(TEXT("order queued"), Before.Selected.Queue.Num(), 1);
	TestTrue(TEXT("save"), Game.Save(TEXT("Mit Siedlung"), 0));
	const FString Path = Dir / TEXT("mit-siedlung.kodgame");

	// Changes after the save: a second state, the town dissolved with it.
	TestTrue(TEXT("second state"), Polities->Found(TEXT("Blauland"), 2, 0x0033A0, {}));
	TestTrue(TEXT("dissolve first"), [&]() { Polities->SetActive(State); return Polities->DissolveActive(); }());
	TestTrue(TEXT("advance"), Set->AdvanceMonth());

	TestTrue(TEXT("load"), Game.Load(Path));
	TestEqual(TEXT("states restored"), Polities->GetPolities().Num(), 1);
	TestTrue(TEXT("state back"), Polities->Find(State) != nullptr && Polities->Find(State)->Name == TEXT("Rotweißland"));
	TestEqual(TEXT("active state"), Polities->GetActive(), State);
	const FKodSettlementView After = Set->View(State, 10);
	TestEqual(TEXT("town back"), After.Settlements.Num(), 1);
	TestEqual(TEXT("order back"), After.Selected.Queue.Num(), 1);
	TestEqual(TEXT("funds back"), After.Funds, Before.Funds);
	TestTrue(TEXT("goods back"), !Before.Goods.IsEmpty() && After.Goods == Before.Goods);

	// A save from v1.0.0-rc.1 without modules starts both registries empty.
	FKodGameRegistry Plain(Ai);
	Plain.SetSaveDirectory(Dir);
	TestTrue(TEXT("save without modules"), Plain.Save(TEXT("Ohne"), 0));
	TestTrue(TEXT("load without modules"), Game.Load(Dir / TEXT("ohne.kodgame")));
	TestTrue(TEXT("no states"), Polities->GetPolities().IsEmpty());
	TestTrue(TEXT("no towns"), Set->View(State).Settlements.IsEmpty());

	// Invalid module data: nothing changes (states, towns, world).
	TestTrue(TEXT("reload"), Game.Load(Path));
	FKodGameRegistry Bad(Ai);
	Bad.SetSaveDirectory(Dir);
	Bad.AddSaveModule({TEXT("settlement"), [Polities](TArray<uint8>& Out) { return Polities->SaveState(Out); }, nullptr});
	TestTrue(TEXT("save mismatched module"), Bad.Save(TEXT("Falsch"), 0));
	const FString HashBefore = Game.View().Hash;
	TestTrue(TEXT("advance world"), Game.AdvanceDays(40));
	const FString HashAdvanced = Game.View().Hash;
	TestFalse(TEXT("rejected"), Game.Load(Dir / TEXT("falsch.kodgame")));
	TestTrue(TEXT("rejection message"), Game.GetMessage().ToString().Contains(TEXT("settlement")));
	TestEqual(TEXT("world unchanged"), Game.View().Hash, HashAdvanced);
	TestNotEqual(TEXT("world advanced"), HashAdvanced, HashBefore);
	TestEqual(TEXT("states unchanged"), Polities->GetPolities().Num(), 1);
	TestEqual(TEXT("towns unchanged"), Set->View(State, 10).Settlements.Num(), 1);
	IFileManager::Get().DeleteDirectory(*Dir, false, true);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodGameForkNamesTest, "KingsOfDawn.Game.ForkNames",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** #379: every fork gets its own name and file; a save never overwrites another save. */
bool FKodGameForkNamesTest::RunTest(const FString& Parameters)
{
	const auto Ai = MakeShared<FKodAiRegistry>();
	if (!TestTrue(TEXT("AI world"), Ai->Create(6, 1936, true)))
	{
		return false;
	}
	FKodGameRegistry Game(Ai);
	const FString Dir = FPaths::ProjectSavedDir() / TEXT("KodGameForkNamesTest");
	IFileManager::Get().DeleteDirectory(*Dir, false, true);
	Game.SetSaveDirectory(Dir);
	auto Names = [&Game]()
	{
		TArray<FString> Out;
		for (const FKodSaveInfo& S : Game.ListSaves())
		{
			if (S.Kind != 1)
			{
				Out.Add(S.Name);
			}
		}
		Out.Sort();
		return Out;
	};

	// Two forks from the same save.
	TestTrue(TEXT("save"), Game.Save(Game.NextSaveName(), 0));
	const FString Stem = Dir / TEXT("spielstand-1.kodgame");
	TestEqual(TEXT("first fork name"), Game.NextForkName(TEXT("Spielstand 1")), FString(TEXT("Abzweigung Spielstand 1")));
	TestTrue(TEXT("fork 1"), Game.Save(Game.NextForkName(TEXT("Spielstand 1")), 2));
	const FString Fork1Hash = Game.View().Hash;
	TestTrue(TEXT("load stem"), Game.Load(Stem));
	TestTrue(TEXT("play on"), Game.AdvanceDays(40));
	TestEqual(TEXT("second fork name"), Game.NextForkName(TEXT("Spielstand 1")), FString(TEXT("Abzweigung Spielstand 1 (2)")));
	TestTrue(TEXT("fork 2"), Game.Save(Game.NextForkName(TEXT("Spielstand 1")), 2));
	TestEqual(TEXT("three saves"), Names(), TArray<FString>({TEXT("Abzweigung Spielstand 1"), TEXT("Abzweigung Spielstand 1 (2)"), TEXT("Spielstand 1")}));
	TestTrue(TEXT("first fork kept"), Game.Load(Dir / TEXT("abzweigung-spielstand-1.kodgame")));
	TestEqual(TEXT("first fork state"), Game.View().Hash, Fork1Hash);

	// Long names stay within 64 bytes and unique.
	const FString Long = FString::ChrN(60, TEXT('x'));
	const FString A = Game.NextForkName(Long);
	TestTrue(TEXT("long fork fits"), FTCHARToUTF8(*A).Length() <= 64);
	TestTrue(TEXT("long fork saved"), Game.Save(A, 2));
	const FString B = Game.NextForkName(Long);
	TestNotEqual(TEXT("long forks differ"), A, B);
	TestTrue(TEXT("second long fits"), FTCHARToUTF8(*B).Length() <= 64 && B.EndsWith(TEXT(" (2)")));

	// Names that map to the same file keep both saves; the same name updates its save.
	TestTrue(TEXT("Rom 1"), Game.Save(TEXT("Rom 1"), 0));
	TestTrue(TEXT("Rom-1"), Game.Save(TEXT("Rom-1"), 0));
	TestTrue(TEXT("both kept"), Names().Contains(TEXT("Rom 1")) && Names().Contains(TEXT("Rom-1")));
	const int32 Count = Game.ListSaves().Num();
	TestTrue(TEXT("Rom 1 again"), Game.Save(TEXT("Rom 1"), 0));
	TestEqual(TEXT("same name updates"), Game.ListSaves().Num(), Count);
	TestEqual(TEXT("one Rom 1"), Names().FilterByPredicate([](const FString& N) { return N == TEXT("Rom 1"); }).Num(), 1);
	// A manual save never takes an autosave slot.
	TestTrue(TEXT("autosave name"), Game.SetAutosave(1) && Game.AdvanceDays(40) && Game.GetLastAutosave() != 0);
	const FString AutoName = FString::Printf(TEXT("Autosave %d"), Game.GetLastAutosave());
	TestTrue(TEXT("manual named like autosave"), Game.Save(AutoName, 0));
	TestEqual(TEXT("autosave kept"), FKodGameRegistry::ReadInfo(Dir / FString::Printf(TEXT("autosave-%d.kodgame"), Game.GetLastAutosave())).Kind, static_cast<uint8>(1));
	IFileManager::Get().DeleteDirectory(*Dir, false, true);
	return true;
}

#endif
