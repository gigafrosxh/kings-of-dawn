#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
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

#endif
