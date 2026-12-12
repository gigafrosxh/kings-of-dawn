#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"

namespace
{
	TSharedPtr<SButton> KodAiButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodAiUiTest, "KingsOfDawn.Ai.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodAiUiTest::RunTest(const FString& Parameters)
{
	const auto Geo = MakeShared<FKodGeoEditor>();
	const auto Polities = MakeShared<FKodPolityRegistry>();
	const auto Ai = MakeShared<FKodAiRegistry>();
	if (!TestTrue(TEXT("registries"), Geo->CreateSeed(false) && Polities->Create() && Ai->Create(6, 1936, true))
		|| !TestTrue(TEXT("polity"), Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {})))
	{
		return false;
	}
	const auto VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetAiRegistry(Ai);
	VM->SetMapMode(EKodAtlasMapMode::States);
	const TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);

	auto Click = [this, &Panel](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodAiButton(Panel, Label);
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

	Polities->SetTab(EKodPolityTab::Overview);
	if (!Click(TEXT("Autonome Staaten")))
	{
		return false;
	}
	TestTrue(TEXT("panel open from state actions"), Panel->IsAiOpen());
	TestTrue(TEXT("mockup tabs"), Has(TEXT("KI-Ziele")) && Has(TEXT("Entscheidungen")) && Has(TEXT("Debug")));
	TestTrue(TEXT("mockup sections"), Has(TEXT("Indikatoren")) && Has(TEXT("Details")) && Has(TEXT("Aktionen")));
	TestTrue(TEXT("mockup actions"), Has(TEXT("Ziele")) && Has(TEXT("Optionen")) && Has(TEXT("Begründung")) && Has(TEXT("Replay")));
	TestTrue(TEXT("state picker"), Has(TEXT("Staat: Staat 1")));
	TestTrue(TEXT("sandbox scope"), HasPart(TEXT("Sandkasten")) && HasPart(TEXT("6 Staaten")));
	TArray<FText> Texts = Panel->GetAiTexts();
	if (!TestEqual(TEXT("detail rows"), Texts.Num(), 5))
	{
		return false;
	}
	TestEqual(TEXT("state"), Texts[0].ToString(), FString(TEXT("Staat 1")));
	TestTrue(TEXT("budget in millions"), Texts[3].ToString().EndsWith(TEXT("Mio. Taler")) && !Texts[3].ToString().StartsWith(TEXT("0")));
	TestEqual(TEXT("next decision"), Texts[4].ToString(), FString(TEXT("1. Februar 1936")));

	// "Simulation prüfen" runs one year; the next decision moves on.
	if (!Click(TEXT("Simulation prüfen")))
	{
		return false;
	}
	TestTrue(TEXT("year note"), HasPart(TEXT("Zwölf Monate simuliert")));
	Texts = Panel->GetAiTexts();
	TestEqual(TEXT("next decision after a year"), Texts.Num() == 5 ? Texts[4].ToString() : FString(), FString(TEXT("1. Februar 1937")));

	// Replay reruns all commands and reports identical decisions.
	if (!Click(TEXT("Replay")))
	{
		return false;
	}
	TestTrue(TEXT("replay identical"), HasPart(TEXT("Replay identisch: 12 Monate")));

	// "Begründung" opens the log with reasons (priority × fit − cost).
	if (!Click(TEXT("Begründung")))
	{
		return false;
	}
	TestTrue(TEXT("log section"), Has(TEXT("Simulationsprotokoll")));
	TestTrue(TEXT("budget decision"), HasPart(TEXT("Haushalt beschlossen")));
	TestTrue(TEXT("reason shown"), HasPart(TEXT("Priorität")) && HasPart(TEXT("Eignung")) && HasPart(TEXT("Kosten")));

	// Options: sandbox decision budget and handing a state to the player.
	Panel->SetAiTab(0);
	if (!Click(TEXT("Optionen")) || !Click(TEXT("Weniger Entscheidungen")))
	{
		return false;
	}
	TestEqual(TEXT("decision budget lowered"), Ai->View(1).Decisions, static_cast<uint8>(2));
	if (!Click(TEXT("Steuerung übernehmen")))
	{
		return false;
	}
	TestFalse(TEXT("state 1 player-controlled"), Ai->View(1).bAi);
	TestTrue(TEXT("player scope"), HasPart(TEXT("Spieler-gesteuert")) && Has(TEXT("Der KI übergeben")));
	// #293: no AI dates for a player-controlled state.
	Panel->SetAiTab(0);
	TestTrue(TEXT("player decides"), Has(TEXT("Spieler entscheidet")));
	Texts = Panel->GetAiTexts();
	TestEqual(TEXT("no AI date for the player"), Texts.Num() == 5 ? Texts[4].ToString() : FString(), FString(TEXT("Spieler entscheidet")));

	// The player state acts through the same commands: offer relations to a contact.
	Panel->SetAiTab(1);
	TestTrue(TEXT("own actions"), Has(TEXT("Eigene Aktionen")));
	const FKodAiView Before = Ai->View(1);
	const FKodAiObservation* Contact = Before.Knowledge.FindByPredicate([](const FKodAiObservation& K) { return !K.bRelations; });
	if (Contact && TestTrue(TEXT("offer button"), Click(*FString::Printf(TEXT("Staat %u: Beziehungen anbieten"), Contact->Polity))))
	{
		TestTrue(TEXT("offer pending"), Ai->View(1).Offers.ContainsByPredicate([Contact](const FKodAiOffer& O) { return O.From == 1 && O.To == Contact->Polity; }));
		// #370: the view carries every term of the offer.
		TestTrue(TEXT("offer terms"), Ai->View(1).Offers.ContainsByPredicate([Contact](const FKodAiOffer& O)
			{ return O.From == 1 && O.To == Contact->Polity && !O.Terms.IsEmpty() && O.Terms[0].Term == TEXT("relations"); }));
	}

	// Debug: character and limited knowledge.
	Panel->SetAiTab(2);
	TestTrue(TEXT("debug rows"), Has(TEXT("Sparsamkeit / Offenheit / Ehrgeiz")) && Has(TEXT("Wissen (nur Kontakte, keine fremden Bücher)")));

	Panel->SetAiOpen(false);
	TestFalse(TEXT("panel closed"), Panel->IsAiOpen());
	return true;
}

#endif
