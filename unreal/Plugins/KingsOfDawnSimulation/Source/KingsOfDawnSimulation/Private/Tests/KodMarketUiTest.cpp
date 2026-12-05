#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodMarketRegistry.h"
#include "KodPolityRegistry.h"
#include "KodPopulationRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodMarketUiTest, "KingsOfDawn.Market.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-16 UI smoke test: stocks never negative, bounded price reaction, stock balance, basket inflation, F-19 demand, panel lines. */
bool FKodMarketUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodPopulationRegistry> Pop = MakeShared<FKodPopulationRegistry>();
	TSharedPtr<FKodMarketRegistry> Mkt = MakeShared<FKodMarketRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Pop->Create() && Mkt->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	TestTrue(TEXT("no markets yet"), Mkt->View(State).Markets.IsEmpty());

	// Two markets on two population regions (test data).
	TestEqual(TEXT("regions"), Pop->RegisterFromMap(State, {FKodPopRegionSeed{10, TEXT("Hauptstadt"), 100000}, FKodPopRegionSeed{11, TEXT("Land"), 300000}}, 1936), 2);
	TestEqual(TEXT("markets"), Mkt->OpenMarkets(State, {FKodMarketSeed{10, TEXT("Hauptstadt")}, FKodMarketSeed{11, TEXT("Land")}}, 1936), 2);
	TestEqual(TEXT("only once"), Mkt->OpenMarkets(State, {FKodMarketSeed{10, TEXT("Hauptstadt")}}, 1936), 0);
	FKodMarketView V = Mkt->View(State);
	TestEqual(TEXT("catalogue"), V.Commodities.Num(), 6);
	TestEqual(TEXT("start"), V.Year * 100 + V.Month, 193601);
	TestTrue(TEXT("linked"), V.FindMarket(10) && V.FindMarket(10)->Access.Contains(11u));

	// Household demand from the population: 100 000 × 12 t / 1 000 = 1 200 t grain in market 10.
	TestTrue(TEXT("household orders"), Mkt->SyncPopulation(State, *Pop) > 0);
	TestEqual(TEXT("grain demand"), Mkt->View(State, 10).Situation(1)->Demand, static_cast<uint64>(1200));

	// Stocks never negative: shipping more than the stock is rejected.
	TestTrue(TEXT("seed"), Mkt->Seed(11, 1, 2000));
	TestFalse(TEXT("ship above stock"), Mkt->Ship(11, 10, 1, 5000));
	TestFalse(TEXT("message"), Mkt->GetMessage().IsEmpty());
	TestTrue(TEXT("ship"), Mkt->Ship(11, 10, 1, 1000));
	TestTrue(TEXT("clear"), Mkt->ClearPeriod());
	V = Mkt->View(State, 10);
	const FKodCommoditySituation* G = V.Situation(1);
	if (TestNotNull(TEXT("grain"), G))
	{
		// 1 000 available, 1 200 wanted: everything consumed, part substituted by potatoes (none in stock) → 200 unmet.
		TestEqual(TEXT("stock zero"), G->Stock, static_cast<uint64>(0));
		TestEqual(TEXT("new month demand starts at zero"), G->Demand, static_cast<uint64>(0));
		TestEqual(TEXT("unmet"), G->Last.Unmet, static_cast<uint64>(200));
		TestEqual(TEXT("balance"), G->Last.Closing, static_cast<int64>(G->Last.Opening + G->Last.Seeded + G->Last.Produced + G->Last.Imported + G->Last.ShippedIn - G->Last.ShippedOut - G->Last.ConsumedTotal));
		// Bounded reaction: +10 % at most.
		TestTrue(TEXT("price rises"), G->Price > G->PreviousPrice);
		TestTrue(TEXT("step limit"), G->Price <= G->PreviousPrice * 11 / 10 + 1);
	}
	TestTrue(TEXT("basket inflation"), V.Index > KodMkt::IndexBase && V.InflationBp > 0);
	TestEqual(TEXT("no invariant errors"), V.Errors, 0);
	TestEqual(TEXT("next month"), V.Month, 2);

	// Panel in states mode shows the detail lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetPopulationRegistry(Pop);
	VM->SetMarketRegistry(Mkt);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TestEqual(TEXT("seeds from population"), VM->MarketSeeds(State).Num(), 2);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetPopulationOpen(true);
	Panel->SetMarketOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsMarketOpen());
	TestFalse(TEXT("population closed"), Panel->IsPopulationOpen());
	Mkt->SetMarket(10);
	Mkt->SetCommodity(1);
	Mkt->SetTab(EKodMarketTab::Goods);
	TestTrue(TEXT("overview labels current demand"), KodSlateTest::HasText(Panel, TEXT("Nachfrage Getreide (laufender Monat)")));
	TestFalse(TEXT("overview omits unqualified demand label"), KodSlateTest::HasText(Panel, TEXT("Nachfrage Getreide")));
	const FString Shortage = FString::Printf(TEXT("Knappheit im Vormonat: %s ungedeckt."), *FKodMarketRegistry::UnitsText(200, TEXT("t")).ToString());
	TestTrue(TEXT("overview labels prior month shortage"), KodSlateTest::HasText(Panel, Shortage));
	const TSharedPtr<SWidget> Analysis = KodSlateTest::FindWidget(Panel, [](const TSharedRef<SWidget>& Widget)
	{
		return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, TEXT("Markt analysieren"));
	});
	if (TestTrue(TEXT("market analysis button"), Analysis.IsValid()))
	{
		StaticCastSharedPtr<SButton>(Analysis)->SimulateClick();
		TestTrue(TEXT("analysis labels current demand"), KodSlateTest::HasText(Panel, TEXT("Angebot / Nachfrage (laufender Monat)")));
	}
	TArray<FText> Texts = Panel->GetMarketTexts();
	if (TestEqual(TEXT("lines"), Texts.Num(), 5) && G)
	{
		TestEqual(TEXT("grain price"), Texts[0].ToString(), FKodMarketRegistry::PriceText(G->Price, TEXT("t")).ToString());
		TestEqual(TEXT("steel price"), Texts[1].ToString(), FKodMarketRegistry::PriceText(216, TEXT("t")).ToString());
		TestEqual(TEXT("stock line"), Texts[4].ToString(), FKodMarketRegistry::UnitsText(0, TEXT("t")).ToString());
	}
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Mkt->SetTab(static_cast<EKodMarketTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsMarketOpen());
	}
	Panel->SetMarketOpen(false);
	TestFalse(TEXT("closed"), Panel->IsMarketOpen());
	return true;
}

#endif
