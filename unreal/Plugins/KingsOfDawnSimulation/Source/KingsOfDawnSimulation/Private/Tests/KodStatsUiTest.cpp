#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodSimulationHandle.h"
#include "KodStatsRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"

// F-38 (#48): statistics sampled from the game, the panel of mockup f38,
// rankings, CSV export and the statistics in the game save.

namespace
{
	struct FKodStatsFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodStatsRegistry> Stats = MakeShared<FKodStatsRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodStatsUiTest");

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
			if (!VM->AttachStats(Stats))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		/** Lets one month pass (the game closes it and the statistics sample it). */
		bool NextMonth() const
		{
			const FKodGameView Before = Game->View();
			for (int32 Day = 0; Day < 32; ++Day)
			{
				if (!Game->AdvanceDays(1))
				{
					return false;
				}
				if (Game->View().Month != Before.Month)
				{
					return true;
				}
			}
			return false;
		}

		~FKodStatsFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodStatsHasPart(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodStatsHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodStatsSamplingTest, "KingsOfDawn.Stats.Sampling",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodStatsSamplingTest::RunTest(const FString& Parameters)
{
	FKodStatsFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodStatsRegistry& S = *F.Stats;
	TestTrue(TEXT("first month sampled at once"), S.LastPeriod().IsSet() && S.LastPeriod().GetValue() == FIntPoint(1936, 1));
	for (int32 M = 0; M < 13; ++M)
	{
		if (!TestTrue(TEXT("month passes"), F.NextMonth()))
		{
			return false;
		}
	}
	const FKodStatsView V = S.View(1, FKodStatsRegistry::Nominal);
	TestEqual(TEXT("14 months"), V.Periods.Num(), 14);
	TestEqual(TEXT("6 states"), V.Polities.Num(), 6);
	TestEqual(TEXT("all metrics"), V.Metrics.Num(), static_cast<int32>(FKodStatsRegistry::MetricCount));
	TestTrue(TEXT("GDP from the world"), V.Latest(FKodStatsRegistry::Gdp).IsSet() && V.Latest(FKodStatsRegistry::Gdp).GetValue() > 0);
	TestTrue(TEXT("growth after twelve months"), V.Latest(FKodStatsRegistry::GdpGrowth).IsSet());
	TestFalse(TEXT("growth unknown in the first year"), V.Find(FKodStatsRegistry::GdpGrowth)->Values[11].IsSet());
	// Not in the game world: unknown, shown as such, never 0.
	TestFalse(TEXT("population unknown"), V.Latest(FKodStatsRegistry::Population).IsSet());
	TestFalse(TEXT("inflation unknown"), V.Latest(FKodStatsRegistry::Inflation).IsSet());
	TestFalse(TEXT("environment unknown"), V.Latest(FKodStatsRegistry::Emissions).IsSet());
	TestEqual(TEXT("unknown text"), FKodStatsRegistry::ValueText(FKodStatsRegistry::Population, TOptional<int64>()).ToString(), FString(TEXT("unbekannt")));
	TestEqual(TEXT("per capita unknown without population"), S.View(1, FKodStatsRegistry::PerCapita).Latest(FKodStatsRegistry::Gdp).IsSet(), false);
	// Ranking: every state, best first.
	const TArray<TPair<uint32, TOptional<int64>>> Rank = S.Ranking(FKodStatsRegistry::Gdp, FKodStatsRegistry::Nominal, V.Periods.Last());
	TestEqual(TEXT("ranking size"), Rank.Num(), 6);
	for (int32 I = 1; I < Rank.Num(); ++I)
	{
		TestTrue(TEXT("descending"), Rank[I - 1].Value.GetValue() >= Rank[I].Value.GetValue());
	}
	// Export rows are the series.
	const FString Csv = S.ExportCsv({1, 2}, {FKodStatsRegistry::Gdp, FKodStatsRegistry::Population}, FKodStatsRegistry::Nominal, V.Periods[0], V.Periods.Last());
	TArray<FString> Lines;
	Csv.ParseIntoArrayLines(Lines);
	TestEqual(TEXT("csv rows"), Lines.Num(), 1 + 14 * 2 * 2);
	TestEqual(TEXT("csv header"), Lines[0], FString(TEXT("period,polity,metric,view,value")));
	TestEqual(TEXT("csv first value"), Lines[1], FString::Printf(TEXT("1936-01,1,3,0,%lld"), V.Find(FKodStatsRegistry::Gdp)->Values[0].GetValue()));
	TestEqual(TEXT("csv unknown is empty"), Lines[2], FString(TEXT("1936-01,1,0,0,")));
	// Comparison: at most five states.
	TestTrue(TEXT("compare"), S.SetComparison({2, 3, 4, 5, 6}));
	TestFalse(TEXT("sixth refused"), S.SetComparison({2, 3, 4, 5, 6, 1}));
	TestEqual(TEXT("message"), S.GetMessage().ToString(), FString(TEXT("Höchstens 5 Vergleichsstaaten.")));

	// Saved and loaded with the game.
	if (!TestTrue(TEXT("save"), F.Game->Save(TEXT("Statistik"), 0)))
	{
		return false;
	}
	// Monthly autosaves are listed too: take the manual save.
	const TArray<FKodSaveInfo> Saves = F.Game->ListSaves();
	const FKodSaveInfo* Manual = Saves.FindByPredicate([](const FKodSaveInfo& I) { return I.Name == TEXT("Statistik"); });
	const FString SavePath = Manual ? Manual->Path : FString();
	TestTrue(TEXT("one more month"), F.NextMonth());
	TestEqual(TEXT("15 months"), S.View(1, 0).Periods.Num(), 15);
	if (!TestFalse(TEXT("manual save listed"), SavePath.IsEmpty()) || !TestTrue(FString::Printf(TEXT("load %s"), *SavePath), F.Game->Load(SavePath) || (AddError(F.Game->GetMessage().ToString() + TEXT(" | ") + FKodSimulationHandle::LastError()), false)))
	{
		return false;
	}
	const FKodStatsView Back = S.View(1, FKodStatsRegistry::Nominal);
	TestEqual(TEXT("months of the save"), Back.Periods.Num(), 14);
	TestEqual(TEXT("comparison of the save"), Back.Compare.Num(), 5);
	TestEqual(TEXT("same GDP"), Back.Latest(FKodStatsRegistry::Gdp), V.Latest(FKodStatsRegistry::Gdp));
	// A new game starts the statistics over.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1950, 3, 1, false));
	const FKodStatsView Fresh = S.View(1, FKodStatsRegistry::Nominal);
	TestEqual(TEXT("one month of the new game"), Fresh.Periods.Num(), 1);
	TestTrue(TEXT("new game month"), Fresh.Periods.Num() == 1 && Fresh.Periods[0] == FIntPoint(1950, 3));
	TestEqual(TEXT("comparison cleared"), Fresh.Compare.Num(), 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodStatsPanelTest, "KingsOfDawn.Stats.Panel",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodStatsPanelTest::RunTest(const FString& Parameters)
{
	FKodStatsFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	for (int32 M = 0; M < 13; ++M)
	{
		F.NextMonth();
	}
	SKodAtlasPanel& P = *F.Panel;
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	P.SetStatsOpen(true);
	TestTrue(TEXT("open"), P.IsStatsOpen());
	// Mockup f38: tabs, history, details, actions, export; controls BIP, pro Kopf, Inflation, Vergleichsländer, Zeitraum, CSV.
	for (const TCHAR* Label : {TEXT("Weltvergleich"), TEXT("Zeitreihen"), TEXT("Ranglisten"), TEXT("BIP"), TEXT("Bevölkerung"), TEXT("Inflation"),
		TEXT("Export"), TEXT("Vergleich exportieren"), TEXT("pro Kopf"), TEXT("real"), TEXT("nominal"), TEXT("12 Monate"), TEXT("5 Jahre"), TEXT("20 Jahre")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodStatsHasButton(Root, Label));
	}
	for (const TCHAR* Part : {TEXT("Verlauf • 12 Monate · BIP (nominal)"), TEXT("BIP pro Kopf"), TEXT("Wachstum"), TEXT("Vergleichsländer (0/5)"), TEXT("Aktionen")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Part), KodSlateTest::HasText(Root, Part));
	}
	const uint32 Focus = P.GetStatsPolity();
	TestTrue(TEXT("focus state"), Focus >= 1 && Focus <= 6);
	TArray<FText> Texts = P.GetStatsTexts();
	if (!TestEqual(TEXT("five details"), Texts.Num(), 5))
	{
		return false;
	}
	TestTrue(TEXT("GDP known"), Texts[0].ToString() != TEXT("unbekannt") && Texts[0].ToString().EndsWith(TEXT("Taler")));
	TestEqual(TEXT("GDP per capita unknown"), Texts[1].ToString(), FString(TEXT("unbekannt")));
	TestEqual(TEXT("inflation unknown"), Texts[2].ToString(), FString(TEXT("unbekannt")));
	TestTrue(TEXT("growth in percent"), Texts[3].ToString().EndsWith(TEXT("%")));
	TestEqual(TEXT("no comparison"), Texts[4].ToString(), FString(TEXT("0 Staaten")));
	TestEqual(TEXT("12 points of the focus"), P.GetStatsChartPoints(), 12);

	// Comparison states draw their own lines.
	const uint32 Other = Focus == 2 ? 3 : 2;
	P.ToggleStatsCompare(Other);
	TestEqual(TEXT("one comparison"), P.GetStatsTexts()[4].ToString(), FString(TEXT("1 Staaten")));
	TestEqual(TEXT("two lines"), P.GetStatsChartPoints(), 24);
	P.SetStatsRange(240);
	TestEqual(TEXT("whole period"), P.GetStatsChartPoints(), 28);
	// Per capita: unknown without population, the chart says so instead of drawing zeros.
	P.SetStatsPerCapita(true);
	TestEqual(TEXT("view tag"), static_cast<int32>(P.GetStatsViewTag()), 2);
	TestEqual(TEXT("no points per capita"), P.GetStatsChartPoints(), 0);
	P.SetStatsPerCapita(false);

	// Export writes the comparison as CSV.
	const FString Path = P.ExportStats();
	FString Csv;
	TestTrue(TEXT("export written"), !Path.IsEmpty() && FFileHelper::LoadFileToString(Csv, *Path));
	TArray<FString> Lines;
	Csv.ParseIntoArrayLines(Lines);
	TestEqual(TEXT("rows: 14 months × 2 states"), Lines.Num(), 1 + 14 * 2);
	TestTrue(TEXT("export note"), KodStatsHasPart(Root, TEXT("Exportiert: ")));
	IFileManager::Get().Delete(*Path);

	// Time series: dashboards with their metrics and sources.
	P.SetStatsTab(1);
	for (const TCHAR* Label : {TEXT("Bevölkerung"), TEXT("Produktion"), TEXT("Haushalt"), TEXT("Handel"), TEXT("Gesundheit"), TEXT("Bildung"), TEXT("Militär"), TEXT("Umwelt")})
	{
		TestTrue(FString::Printf(TEXT("dashboard %s"), Label), KodStatsHasButton(Root, Label));
	}
	P.SetStatsDashboard(FKodStatsRegistry::DBudget);
	TestTrue(TEXT("budget metrics"), KodStatsHasButton(Root, TEXT("Staatsschulden")) && KodStatsHasButton(Root, TEXT("Schuldenquote")));
	P.SetStatsDashboard(FKodStatsRegistry::DEnvironment);
	TestTrue(TEXT("environment unknown"), KodSlateTest::HasText(Root, TEXT("unbekannt")));

	// Rankings: every state with a rank.
	P.SetStatsTab(2);
	P.SetStatsMetric(FKodStatsRegistry::Gdp);
	TestTrue(TEXT("ranking title"), KodSlateTest::HasText(Root, TEXT("Rangliste · BIP · Feb 1937")));
	TestTrue(TEXT("first rank"), KodSlateTest::HasText(Root, TEXT("1.")) && KodSlateTest::HasText(Root, TEXT("6.")));
	P.SetStatsMetric(FKodStatsRegistry::DebtRatio);
	TestEqual(TEXT("metric selected"), static_cast<int32>(P.GetStatsMetric()), static_cast<int32>(FKodStatsRegistry::DebtRatio));

	// Every tab fits the side panel; with the extra top-bar button, side panel and top bar
	// still fit side by side at 1080p and 150 % (as KingsOfDawn.Ux.Accessibility).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetStatsTab(Tab);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
		const float Width = 470.f + 20.f + static_cast<float>(P.GetClockBarSize().X);
		TestTrue(FString::Printf(TEXT("tab %d: top bar at 1080p, 150 %% (%.0f)"), Tab, Width * 1.5f), Width * 1.5f <= 1920.f);
	}

	// The top bar opens it; the command centre lists it.
	P.SetStatsOpen(false);
	TestTrue(TEXT("top bar button"), KodStatsHasButton(Root, TEXT("Statistiken")));
	return true;
}

#endif
