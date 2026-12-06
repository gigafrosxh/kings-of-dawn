#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodMarketRegistry.h"
#include "KodPolityRegistry.h"
#include "KodSettlementRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"

namespace
{
	bool ContainsText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodSettlementUiTest, "KingsOfDawn.Settlement.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-21 UI smoke test: costs paid at once, capacity only after completion, no building on invalid terrain, epoch rule, movement, panel lines. */
bool FKodSettlementUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodSettlementRegistry> Set = MakeShared<FKodSettlementRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Set->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	TestTrue(TEXT("no settlements yet"), Set->View(State).Settlements.IsEmpty());

	// Two settlements (test data) with the game catalogue.
	TestEqual(TEXT("found"), Set->FoundSettlements(State, {FKodSettlementSeed{10, TEXT("Hauptstadt"), 450}, FKodSettlementSeed{11, TEXT("Dorf"), 800}}, 1936), 2);
	TestEqual(TEXT("only once"), Set->FoundSettlements(State, {FKodSettlementSeed{10, TEXT("Hauptstadt"), 450}}, 1936), 0);
	FKodSettlementView V = Set->View(State, 10);
	TestEqual(TEXT("catalogue"), V.Types.Num(), 8);
	TestEqual(TEXT("start"), V.Year * 100 + V.Month, 193601);
	TestEqual(TEXT("land"), V.Selected.Land.Num(), 3);

	// Building costs money and materials at once.
	TestTrue(TEXT("funds"), Set->SetFunds(State, 100000));
	TestTrue(TEXT("wood"), Set->SetGoods(State, 5, 5000));
	TestTrue(TEXT("steel"), Set->SetGoods(State, 2, 500));
	TestTrue(TEXT("order housing"), Set->BuildOnPalette(State, 10, 1));
	V = Set->View(State, 10);
	TestEqual(TEXT("paid"), V.Funds, static_cast<int64>(98000));
	TestEqual(TEXT("queued"), V.Selected.Queue.Num(), 1);

	// No building on invalid terrain: housing not in the marsh, nothing on the ocean.
	TestFalse(TEXT("marsh"), Set->Build(10, 1, KodSet::Marsh));
	TestFalse(TEXT("message"), Set->GetMessage().IsEmpty());
	TestFalse(TEXT("ocean"), Set->Build(10, 1, KodSet::Ocean));

	// Capacity only after completion (six months).
	for (int32 Month = 0; Month < 5; ++Month)
	{
		TestTrue(TEXT("month"), Set->AdvanceMonth());
	}
	TestEqual(TEXT("no capacity while building"), Set->View(State, 10).Selected.HousingCapacity, static_cast<uint64>(0));
	TestTrue(TEXT("sixth month"), Set->AdvanceMonth());
	V = Set->View(State, 10);
	TestEqual(TEXT("capacity after completion"), V.Selected.HousingCapacity, static_cast<uint64>(500));
	TestEqual(TEXT("housing capacity"), V.Selected.Capacity[KodSet::Housing], static_cast<uint64>(500));
	// People without a home in the village move to the vacant places of the capital.
	TestEqual(TEXT("moved in"), V.Selected.Population, static_cast<uint64>(500));
	TestEqual(TEXT("moved out"), V.FindSettlement(11)->Population, static_cast<uint64>(750));
	TestEqual(TEXT("movement"), V.Movements.Num(), 1);
	TestEqual(TEXT("no invariant errors"), V.Errors, 0);

	// Not enough funds: rejected with a reason, nothing changes.
	TestTrue(TEXT("no funds"), Set->SetFunds(State, 0));
	TestFalse(TEXT("rejected"), Set->BuildOnPalette(State, 10, 2));
	TestFalse(TEXT("reason"), Set->GetMessage().IsEmpty());
	TestEqual(TEXT("funds palette"), Set->View(State, 10).Selected.FindPalette(2)->Availability, static_cast<uint8>(4));

	// Epoch rule: no factory in 1700 (realism), but in sandbox.
	FKodSettlementRegistry Early;
	TestTrue(TEXT("early"), Early.Create());
	Early.FoundSettlements(State, {FKodSettlementSeed{1, TEXT("Altstadt"), 100}}, 1700);
	TestEqual(TEXT("epoch"), Early.View(State, 1).Selected.FindPalette(2)->Availability, static_cast<uint8>(2));
	TestTrue(TEXT("sandbox"), Early.SetSandbox(true, TEXT("Test")));
	TestNotEqual(TEXT("epoch lifted"), Early.View(State, 1).Selected.FindPalette(2)->Availability, static_cast<uint8>(2));

	// Panel in states mode shows the detail lines of the mockup.
	TestTrue(TEXT("funds again"), Set->SetFunds(State, 100000));
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetSettlementRegistry(Set);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetMarketOpen(true);
	Panel->SetSettlementOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsSettlementOpen());
	TestFalse(TEXT("market closed"), Panel->IsMarketOpen());
	Set->SetSettlement(10);
	Set->SetBuilding(2);
	Set->SetTab(EKodSettlementTab::Cities);
	TArray<FText> Texts = Panel->GetSettlementTexts();
	if (TestEqual(TEXT("lines"), Texts.Num(), 5))
	{
		TestEqual(TEXT("city"), Texts[0].ToString(), FString(TEXT("Hauptstadt")));
		TestEqual(TEXT("people"), Texts[1].ToString(), FText::AsNumber(500).ToString());
		TestEqual(TEXT("load"), Texts[2].ToString(), FString(TEXT("100 %")));
		TestEqual(TEXT("slots"), Texts[3].ToString(), FString(TEXT("0 von 1 Bauplatz belegt")));
		TestEqual(TEXT("build time"), Texts[4].ToString(), FString(TEXT("12 Monate")));
	}
	TestTrue(TEXT("order overview"), KodSlateTest::HasText(Panel, TEXT("Auftragsübersicht")));
	const TSharedPtr<SWidget> Commission = KodSlateTest::FindWidget(Panel, [](const TSharedRef<SWidget>& Widget)
	{
		return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, TEXT("Bau in Auftrag geben: Fabrik"));
	});
	if (TestTrue(TEXT("commission button"), Commission.IsValid()))
	{
		StaticCastSharedPtr<SButton>(Commission)->SimulateClick();
		TestEqual(TEXT("factory queued"), Set->View(State, 10).Selected.Queue.Num(), 1);
		TestTrue(TEXT("queue shown"), KodSlateTest::HasText(Panel, TEXT("Bauwarteschlange (1)")));
		// #179: a second factory waits for the only slot: 12 months left plus 12 months of building.
		TestTrue(TEXT("completion after queue"), ContainsText(Panel, TEXT("Fertigstellung voraussichtlich in 24 Monaten")));
		// #180: progress in the dative.
		TestTrue(TEXT("queue progress"), ContainsText(Panel, TEXT("0 von 12 Monaten · im Bau")));
		// #179: the palette row shows the capacity.
		Set->SetTab(EKodSettlementTab::Palette);
		const FString Capacity = FKodSettlementRegistry::CapacityText(KodSet::Industry, 400).ToString();
		TestTrue(TEXT("palette capacity"), KodSlateTest::FindWidget(Panel, [&Capacity](const TSharedRef<SWidget>& Widget)
		{
			const FString Text = Widget->GetType() == TEXT("STextBlock") ? StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString() : FString();
			return Text.StartsWith(TEXT("Fabrik")) && Text.Contains(Capacity);
		}).IsValid());
	}
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Set->SetTab(static_cast<EKodSettlementTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsSettlementOpen());
	}
	TestTrue(TEXT("housing tab"), KodSlateTest::HasText(Panel, TEXT("Landnutzung")));
	// #180: the movement rule matches the core (a tenth, at least one person).
	TestTrue(TEXT("move rule"), ContainsText(Panel, TEXT("mindestens eine Person")));
	Set->SetTab(EKodSettlementTab::Cities);
	TestTrue(TEXT("sandbox button (#177)"), KodSlateTest::HasText(Panel, TEXT("Sandkasten")));
	Panel->SetSettlementOpen(false);
	TestFalse(TEXT("closed"), Panel->IsSettlementOpen());

	// #171: the new owner of a province takes its settlement over.
	Polities->Found(TEXT("Blauland"), 2, 0x0033A0, {});
	const uint32 NewOwner = Polities->GetActive();
	if (TestNotEqual(TEXT("second polity"), NewOwner, State))
	{
		TestEqual(TEXT("taken over"), Set->FoundSettlements(NewOwner, {FKodSettlementSeed{10, TEXT("Hauptstadt"), 450}}, 1936), 1);
		TestTrue(TEXT("new owner"), Set->View(NewOwner, 10).Selected.bValid);
		TestTrue(TEXT("old owner lost it"), Set->View(State).FindSettlement(10) == nullptr);
	}
	// #180/#181: number and case of the panel texts; year 0 is 1 v. Chr.
	TestEqual(TEXT("dative one"), FKodSettlementRegistry::MonthsDativeText(1).ToString(), FString(TEXT("1 Monat")));
	TestEqual(TEXT("dative"), FKodSettlementRegistry::MonthsDativeText(12).ToString(), FString(TEXT("12 Monaten")));
	TestEqual(TEXT("year 0"), FKodMarketRegistry::PeriodText(0, 1).ToString(), FString(TEXT("Januar 1 v. Chr.")));
	TestEqual(TEXT("100 BC"), FKodMarketRegistry::PeriodText(-99, 3).ToString(), FString(TEXT("März 100 v. Chr.")));
	TestEqual(TEXT("AD"), FKodMarketRegistry::PeriodText(1936, 1).ToString(), FString(TEXT("Januar 1936")));
	return true;
}

#endif
