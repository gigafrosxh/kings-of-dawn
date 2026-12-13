#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodEnvironmentRegistry.h"
#include "KodGameRegistry.h"
#include "KodMarketRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

// F-25 (#35): environment, climate and agriculture tied to the game (example
// state in the game year, one seeded year per game year, game save); a
// harvest shock lowers the market supply, deposits run out, measures follow
// the epoch; and the panel of mockup f25 (Ernte, Klima, Ressourcen, Verlauf •
// 12 Monate, Ernteprognose, Bodenfeuchte, Wasserreserve, Dürregefahr,
// Emissionen, Landwirtschaft, Wasser, Klima, Wald, Maßnahmen planen).

namespace
{
	struct FKodEnvironmentFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodEnvironmentRegistry> Env = MakeShared<FKodEnvironmentRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodEnvironmentUiTest");

		bool Init()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
			if (!Ai->Create(6, 1936, true))
			{
				return false;
			}
			Game = MakeShared<FKodGameRegistry>(Ai);
			Game->SetSaveDirectory(Dir / TEXT("saves"));
			FKodAtlas Atlas;
			Atlas.LoadFile(FKodAtlas::DefaultPath());
			VM->Initialize(MoveTemp(Atlas), 1936);
			VM->SetAiRegistry(Ai);
			VM->SetGameRegistry(Game);
			if (!VM->AttachEnvironment(Env))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodEnvironmentFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodEnvHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodEnvHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	// Rows of a value and a button (MakeButton: SBorder around SButton) whose value
	// slot is not vertically centred (as v1.6.1 for the culture panel).
	int32 KodEnvMisalignedRows(const TSharedRef<SWidget>& Widget)
	{
		int32 Count = 0;
		if (Widget->GetType() == TEXT("SHorizontalBox"))
		{
			const SHorizontalBox& Row = static_cast<const SHorizontalBox&>(Widget.Get());
			auto IsButton = [](const TSharedRef<SWidget>& W)
			{
				return W->GetType() == TEXT("SBorder") && W->GetChildren()->Num() == 1 && W->GetChildren()->GetChildAt(0)->GetType() == TEXT("SButton");
			};
			bool bButton = false;
			for (int32 Index = 0; Index < Row.NumSlots(); ++Index)
			{
				bButton |= IsButton(Row.GetSlot(Index).GetWidget());
			}
			for (int32 Index = 0; bButton && Index < Row.NumSlots(); ++Index)
			{
				const SHorizontalBox::FSlot& Slot = Row.GetSlot(Index);
				if (!IsButton(Slot.GetWidget()) && Slot.GetVerticalAlignment() != VAlign_Center
					&& KodSlateTest::FindWidget(Slot.GetWidget(), [](const TSharedRef<SWidget>& W) { return W->GetType() == TEXT("STextBlock"); }).IsValid())
				{
					++Count;
				}
			}
		}
		FChildren* Children = Widget->GetChildren();
		for (int32 Index = 0; Index < Children->Num(); ++Index)
		{
			Count += KodEnvMisalignedRows(Children->GetChildAt(Index));
		}
		return Count;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodEnvironmentCoreTest, "KingsOfDawn.Environment.Rules",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodEnvironmentCoreTest::RunTest(const FString& Parameters)
{
	FKodEnvironmentFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodEnvironmentRegistry& E = *F.Env;
	const FKodEnvironmentView V = E.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty() && V.Errors == 0);
	TestEqual(TEXT("environment in the game year"), V.Year, 1936);
	TestEqual(TEXT("regions"), V.Regions.Num(), 4);
	TestEqual(TEXT("deposits"), V.Deposits.Num(), 5);
	TestEqual(TEXT("cropland"), V.Cropland, static_cast<int64>(740000));
	TestEqual(TEXT("model emissions"), V.Emissions, static_cast<int64>(8370));
	TestEqual(TEXT("twelve months"), V.Regions[0].Months.Num(), 12);
	TestTrue(TEXT("forecast range"), V.ForecastLow < V.Forecast && V.Forecast < V.ForecastHigh);
	TestEqual(TEXT("one simulated year"), V.History.Num(), 1);
	// Realism: disasters only in sandbox; filters from 1960.
	TestEqual(TEXT("no disaster by hand in realism"), E.TriggerDisaster(1, FKodEnvironmentRegistry::Drought, 500, TEXT("Test")), 0u);
	TestTrue(TEXT("sandbox message"), E.GetMessage().ToString().Contains(TEXT("Sandbox")));
	TestFalse(TEXT("no filters in 1936"), E.SetFilters(1, true));
	TestTrue(TEXT("filters message"), E.GetMessage().ToString().Contains(TEXT("1960")));
	// Protected forest is never logged.
	TestTrue(TEXT("protect"), E.SetProtected(2, 1000));
	TestEqual(TEXT("logging stops"), E.View().FindRegion(2)->Logging, static_cast<int64>(0));
	TestFalse(TEXT("no logging in protected forest"), E.SetLogging(2, 100));
	TestTrue(TEXT("forest message"), E.GetMessage().ToString().Contains(TEXT("Schutzgebiete")));
	// Harvest shock lowers the market supply (sandbox drought in every region).
	const int64 Before = E.MonthlySupply(FKodEnvironmentRegistry::Grain);
	TestTrue(TEXT("supply"), Before > 0 && V.GrainSupply == Before);
	TestTrue(TEXT("sandbox"), E.SetMode(1));
	for (uint32 Region = 1; Region <= 4; ++Region)
	{
		TestTrue(TEXT("drought"), E.TriggerDisaster(Region, FKodEnvironmentRegistry::Drought, 600, TEXT("Test")) != 0);
	}
	TestTrue(TEXT("forecast drops"), E.View().Forecast < V.Forecast * 6 / 10);
	TestTrue(TEXT("a year"), E.SyncToYear(1937));
	TestTrue(TEXT("supply drops"), E.MonthlySupply(FKodEnvironmentRegistry::Grain) * 2 < Before);
	// The old copper mine runs out.
	const FKodEnvironmentView Late = E.View();
	const FKodEnvDeposit* Copper = Late.Deposits.FindByPredicate([](const FKodEnvDeposit& D) { return D.Kind == FKodEnvironmentRegistry::Copper; });
	TestTrue(TEXT("copper exhausted"), Copper && Copper->bExhausted && Copper->Reserve == 0);
	TestFalse(TEXT("no extraction from an exhausted deposit"), Copper && E.SetExtraction(Copper->Id, 10));
	TestTrue(TEXT("logged"), E.View().Log.Num() >= 2);
	TestEqual(TEXT("consistent"), E.View().Errors, 0);
	// F-16: the harvest goes to a market as production.
	FKodMarketRegistry Markets;
	TestTrue(TEXT("market"), Markets.Create() && Markets.OpenMarkets(990001, {FKodMarketSeed{990101, TEXT("Prüfmarkt")}}, 1937) == 1);
	const int64 Grain = E.SupplyMarket(Markets, 990101);
	TestTrue(TEXT("delivered"), Grain > 0);
	const FKodMarketView M = Markets.View(990001, 990101);
	TestTrue(TEXT("market supply"), M.Situation(FKodEnvironmentRegistry::MarketGrain) && M.Situation(FKodEnvironmentRegistry::MarketGrain)->Supply == static_cast<uint64>(Grain));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodEnvironmentGameTest, "KingsOfDawn.Environment.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodEnvironmentGameTest::RunTest(const FString& Parameters)
{
	FKodEnvironmentFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodEnvironmentRegistry& E = *F.Env;
	TestTrue(TEXT("irrigation"), E.SetIrrigation(1, 300));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("env"), 0));
	// A year of play: one simulated year with the clock.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodEnvironmentView V = E.View();
	TestEqual(TEXT("environment follows the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("one more record"), V.History.Num(), 2);
	// Seeded from the year: the same game year brings the same weather.
	FKodEnvironmentRegistry Twin;
	TestTrue(TEXT("twin"), Twin.Create(1936) && Twin.SetIrrigation(1, 300) && Twin.SyncToYear(V.Year));
	TestEqual(TEXT("same weather"), Twin.View().Regions[1].Months[6].Temperature, V.Regions[1].Months[6].Temperature);
	TestEqual(TEXT("same harvest"), Twin.View().Harvest, V.Harvest);
	// Loading the game brings the environment of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("env.kodgame")));
	V = E.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("irrigation kept"), V.FindRegion(1)->Irrigation, 300);
	TestEqual(TEXT("records from the save"), V.History.Num(), 1);
	// A new game starts the example again; in 1880 there is no fertiliser and no oil.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1880, 1, 1, false));
	V = E.View();
	TestEqual(TEXT("state in the new year"), V.Year, 1880);
	TestEqual(TEXT("no fertiliser before 1913"), V.FindRegion(1)->Fertiliser, 0);
	TestEqual(TEXT("example irrigation"), V.FindRegion(1)->Irrigation, 0);
	const FKodEnvDeposit* Gas = V.Deposits.FindByPredicate([](const FKodEnvDeposit& D) { return D.Kind == FKodEnvironmentRegistry::Gas; });
	TestTrue(TEXT("no gas extraction before 1900"), Gas && Gas->Extraction == 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodEnvironmentPanelTest, "KingsOfDawn.Environment.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodEnvironmentPanelTest::RunTest(const FString& Parameters)
{
	FKodEnvironmentFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetEnvironmentOpen(true);
	TestTrue(TEXT("open"), P.IsEnvironmentOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodEnvHasText(Root, TEXT("Umwelt & Landwirtschaft")));
	// Mockup elements: tabs, chart, details, actions, "Maßnahmen planen".
	for (const TCHAR* Label : {TEXT("Ernte"), TEXT("Klima"), TEXT("Ressourcen"), TEXT("Landwirtschaft"), TEXT("Wasser"), TEXT("Wald"), TEXT("Maßnahmen planen"), TEXT("Nächste"), TEXT("An den Markt")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodEnvHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Verlauf • 12 Monate"), TEXT("Details"), TEXT("Ernteprognose"), TEXT("Bodenfeuchte"), TEXT("Wasserreserve"), TEXT("Dürregefahr"),
		TEXT("Emissionen"), TEXT("Aktionen"), TEXT("Weizen"), TEXT("unsicher")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodEnvHasText(Root, Text));
	}
	TestEqual(TEXT("details"), P.GetEnvironmentDetails().Num(), 5);
	TestEqual(TEXT("chart of twelve months"), P.GetEnvironmentChart().Num(), 12);
	FKodEnvironmentRegistry& E = *F.Env;
	// Landwirtschaft: rotation is on, so more fertiliser.
	const int32 Fert = E.View().FindRegion(P.GetEnvironmentRegion())->Fertiliser;
	TestTrue(TEXT("agriculture"), P.RunEnvironmentAgriculture());
	TestEqual(TEXT("more fertiliser"), E.View().FindRegion(P.GetEnvironmentRegion())->Fertiliser, Fert + 100);
	TestTrue(TEXT("fertiliser note"), KodEnvHasText(Root, TEXT("Nitrat")));
	P.CycleEnvironmentRegion();
	TestEqual(TEXT("next region"), P.GetEnvironmentRegion(), 2u);
	// Wasser.
	TestTrue(TEXT("water"), P.RunEnvironmentWater());
	TestEqual(TEXT("resources tab"), P.GetEnvironmentTab(), static_cast<uint8>(2));
	TestEqual(TEXT("irrigated"), E.View().FindRegion(2)->Irrigation, 100);
	TestTrue(TEXT("resource texts"), KodEnvHasText(Root, TEXT("Bodenschätze")) && KodEnvHasText(Root, TEXT("Kohlerevier Nord")) && KodEnvHasText(Root, TEXT("erschöpft")));
	// Wald.
	TestTrue(TEXT("forest"), P.RunEnvironmentForest());
	TestEqual(TEXT("protected"), E.View().FindRegion(2)->Protected, 100);
	// Klima: filters only from 1960.
	TestFalse(TEXT("no filters in 1936"), P.RunEnvironmentClimate());
	TestEqual(TEXT("climate tab"), P.GetEnvironmentTab(), static_cast<uint8>(1));
	TestTrue(TEXT("epoch message"), KodEnvHasText(Root, TEXT("1960")));
	TestTrue(TEXT("model note"), KodEnvHasText(Root, TEXT("Modellwert")) && KodEnvHasText(Root, TEXT("keine historischen")));
	TestEqual(TEXT("temperature chart"), P.GetEnvironmentChart().Num(), 12);
	// Maßnahmen planen.
	P.SetEnvironmentPlanOpen(true);
	TestTrue(TEXT("plan"), P.IsEnvironmentPlanOpen() && KodEnvHasText(Root, TEXT("Nachhaltige Maßnahmen")) && KodEnvHasButton(Root, TEXT("Talsperre bauen")));
	TestTrue(TEXT("logging"), P.StepEnvironmentLogging(1));
	TestTrue(TEXT("reservoir"), P.BuildEnvironmentReservoir());
	// The harvest to the market without a market of the state: a note, no crash.
	TestEqual(TEXT("no market yet"), P.DeliverEnvironmentHarvest(), static_cast<int64>(0));
	TestEqual(TEXT("consistent"), E.View().Errors, 0);

	// Every row with a button is centred and every tab fits the side panel (431 px).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetEnvironmentTab(Tab);
		TestEqual(FString::Printf(TEXT("environment tab %d rows centred beside buttons"), Tab), KodEnvMisalignedRows(Root), 0);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("environment tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}
	// Sandbox shows the disaster buttons.
	TestTrue(TEXT("sandbox"), E.SetMode(1));
	P.SetEnvironmentTab(0);
	TestTrue(TEXT("disaster button"), KodEnvHasButton(Root, TEXT("Dürre (Sandbox)")));
	TestTrue(TEXT("drought"), P.TriggerEnvironmentDisaster(FKodEnvironmentRegistry::Drought) != 0);
	TestTrue(TEXT("pending loss"), KodEnvHasText(Root, TEXT("nächste Ernte")));
	P.SetEnvironmentOpen(false);
	TestFalse(TEXT("closed"), P.IsEnvironmentOpen());
	return true;
}

#endif
