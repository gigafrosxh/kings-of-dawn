// F-38 (#48): statistics panel of the atlas (mockup f38): world comparison
// with chart, details and comparison states, time series per dashboard,
// rankings and CSV export. Values come from kod-stats (FKodStatsRegistry);
// this file only presents them. Unknown values read "unbekannt".
#include "SKodAtlasPanel.h"

#include "KodAiRegistry.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodStatsRegistry.h"
#include "KodStyle.h"
#include "SKodStatsChart.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	/** Line colours: focus state brass, comparison states distinct and readable on the dark plot. */
	const FLinearColor KodStatsColors[] = {
		FLinearColor(0.86f, 0.66f, 0.30f), FLinearColor(0.40f, 0.65f, 0.90f), FLinearColor(0.55f, 0.80f, 0.45f),
		FLinearColor(0.85f, 0.45f, 0.45f), FLinearColor(0.75f, 0.55f, 0.85f), FLinearColor(0.45f, 0.80f, 0.80f)};

	TSharedRef<STextBlock> KodStatsNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	FText KodStatsMonth(const FIntPoint& P)
	{
		static const TCHAR* const Names[] = {TEXT("Jan"), TEXT("Feb"), TEXT("Mär"), TEXT("Apr"), TEXT("Mai"), TEXT("Jun"),
			TEXT("Jul"), TEXT("Aug"), TEXT("Sep"), TEXT("Okt"), TEXT("Nov"), TEXT("Dez")};
		return FText::FromString(Names[FMath::Clamp(P.Y, 1, 12) - 1]);
	}

	FText KodStatsRangeName(int32 Months)
	{
		return Months <= 12 ? LOCTEXT("StRange12", "12 Monate") : Months <= 60 ? LOCTEXT("StRange60", "5 Jahre") : LOCTEXT("StRange240", "20 Jahre");
	}
}

void SKodAtlasPanel::SetStatsOpen(bool bOpen)
{
	FKodStatsRegistry* Stats = ViewModel.IsValid() ? ViewModel->GetStatsRegistry() : nullptr;
	CloseAllPanels();
	bStats = bOpen && Stats && Stats->IsValid();
	StatsNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetStatsTab(uint8 Tab)
{
	StatsTab = FMath::Min<uint8>(Tab, 2);
	Rebuild();
}

void SKodAtlasPanel::SetStatsMetric(uint8 Metric)
{
	if (Metric < FKodStatsRegistry::MetricCount)
	{
		StatsMetric = Metric;
		StatsDashboard = FKodStatsRegistry::DashboardOf(Metric);
	}
	Rebuild();
}

void SKodAtlasPanel::SetStatsReal(bool bReal)
{
	bStatsReal = bReal;
	Rebuild();
}

void SKodAtlasPanel::SetStatsPerCapita(bool bPerCapita)
{
	bStatsPerCapita = bPerCapita;
	Rebuild();
}

uint8 SKodAtlasPanel::GetStatsViewTag() const
{
	return static_cast<uint8>((bStatsReal ? 1 : 0) + (bStatsPerCapita ? 2 : 0));
}

void SKodAtlasPanel::SetStatsRange(int32 Months)
{
	StatsRange = Months <= 12 ? 12 : Months <= 60 ? 60 : 240;
	Rebuild();
}

void SKodAtlasPanel::SetStatsPolity(uint32 Polity)
{
	StatsPolity = Polity;
	Rebuild();
}

uint32 SKodAtlasPanel::GetStatsPolity() const
{
	FKodStatsRegistry* Stats = ViewModel.IsValid() ? ViewModel->GetStatsRegistry() : nullptr;
	if (!Stats)
	{
		return 0;
	}
	const FKodStatsView All = Stats->View(0, FKodStatsRegistry::Nominal);
	if (StatsPolity != 0 && All.Polities.Contains(StatsPolity))
	{
		return StatsPolity;
	}
	const FKodGameRegistry* Game = ViewModel->GetGameRegistry();
	const uint32 Player = Game && Game->IsValid() ? Game->View().Player : 0;
	if (Player != 0 && All.Polities.Contains(Player))
	{
		return Player;
	}
	return All.Polities.Num() > 0 ? All.Polities[0] : 0;
}

void SKodAtlasPanel::SetStatsDashboard(uint8 Dashboard)
{
	StatsDashboard = FMath::Min<uint8>(Dashboard, FKodStatsRegistry::DashboardCount - 1);
	Rebuild();
}

void SKodAtlasPanel::ToggleStatsCompare(uint32 Polity)
{
	FKodStatsRegistry* Stats = ViewModel.IsValid() ? ViewModel->GetStatsRegistry() : nullptr;
	if (!Stats)
	{
		return;
	}
	TArray<uint32> List = Stats->View(0, FKodStatsRegistry::Nominal).Compare;
	if (List.Contains(Polity))
	{
		List.Remove(Polity);
	}
	else
	{
		List.Add(Polity);
	}
	StatsNote = Stats->SetComparison(List) ? FText::GetEmpty() : Stats->GetMessage();
	Rebuild();
}

FString SKodAtlasPanel::ExportStats()
{
	FKodStatsRegistry* Stats = ViewModel.IsValid() ? ViewModel->GetStatsRegistry() : nullptr;
	const uint32 Focus = GetStatsPolity();
	if (!Stats || Focus == 0)
	{
		StatsNote = LOCTEXT("StNoExport", "Noch keine Statistik zum Exportieren.");
		Rebuild();
		return FString();
	}
	const FKodStatsView V = Stats->View(Focus, GetStatsViewTag());
	if (V.Periods.Num() == 0)
	{
		StatsNote = LOCTEXT("StNoExport", "Noch keine Statistik zum Exportieren.");
		Rebuild();
		return FString();
	}
	TArray<uint32> Polities = {Focus};
	for (uint32 P : V.Compare)
	{
		Polities.AddUnique(P);
	}
	const FIntPoint To = V.Periods.Last();
	const FIntPoint From = V.Periods[FMath::Max(0, V.Periods.Num() - StatsRange)];
	const FString Csv = Stats->ExportCsv(Polities, {StatsMetric}, GetStatsViewTag(), From, To);
	const FString Path = Stats->WriteCsv(Csv, FString::Printf(TEXT("statistik-%u-m%u-%04d-%02d"), Focus, StatsMetric, To.X, To.Y));
	StatsNote = Path.IsEmpty() ? LOCTEXT("StExportFailed", "Der Export konnte nicht geschrieben werden.")
		: FText::Format(LOCTEXT("StExported", "Exportiert: {0}"), FText::FromString(Path));
	Rebuild();
	return Path;
}

TArray<FText> SKodAtlasPanel::GetStatsTexts() const
{
	FKodStatsRegistry* Stats = ViewModel.IsValid() ? ViewModel->GetStatsRegistry() : nullptr;
	const uint32 Focus = GetStatsPolity();
	if (!Stats)
	{
		return {};
	}
	const uint8 Real = bStatsReal ? FKodStatsRegistry::Real : FKodStatsRegistry::Nominal;
	const uint8 RealPc = bStatsReal ? FKodStatsRegistry::RealPerCapita : FKodStatsRegistry::PerCapita;
	const FKodStatsView V = Stats->View(Focus, Real);
	const FKodStatsView Pc = Stats->View(Focus, RealPc);
	return {
		FKodStatsRegistry::ValueText(FKodStatsRegistry::Gdp, V.Latest(FKodStatsRegistry::Gdp), Real),
		FKodStatsRegistry::ValueText(FKodStatsRegistry::Gdp, Pc.Latest(FKodStatsRegistry::Gdp), RealPc),
		FKodStatsRegistry::ValueText(FKodStatsRegistry::Inflation, V.Latest(FKodStatsRegistry::Inflation)),
		FKodStatsRegistry::ValueText(FKodStatsRegistry::GdpGrowth, V.Latest(FKodStatsRegistry::GdpGrowth)),
		FText::Format(LOCTEXT("StCompareN", "{0} Staaten"), FText::AsNumber(V.Compare.Num())),
	};
}

int32 SKodAtlasPanel::GetStatsChartPoints() const
{
	return StatsChart.IsValid() ? StatsChart->KnownPoints() : 0;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildStatsPanel()
{
	FKodStatsRegistry* Stats = ViewModel->GetStatsRegistry();
	const uint32 Focus = GetStatsPolity();
	const uint8 ViewTag = GetStatsViewTag();
	const FKodStatsView V = Stats->View(Focus, ViewTag);
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("StTitle", "Statistiken")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetStatsOpen(false); })]
		]
	];
	// Tabs (mockup: Weltvergleich, Zeitreihen, Ranglisten).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("StTabWorld", "Weltvergleich"), LOCTEXT("StTabSeries", "Zeitreihen"), LOCTEXT("StTabRank", "Ranglisten")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetStatsTab(Index); }, StatsTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty() || V.Periods.Num() == 0 || Focus == 0)
	{
		StatsChart.Reset();
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodStatsNote(!V.Error.IsEmpty() ? V.Error
			: LOCTEXT("StEmpty", "Noch keine Monate erfasst. Die Statistik beginnt mit dem ersten Monat einer laufenden Partie."), !V.Error.IsEmpty())];
		return Box;
	}

	// Focus state: step through the sampled states.
	const int32 FocusIndex = V.Polities.IndexOfByKey(Focus);
	auto StepState = [this, Polities = V.Polities, FocusIndex](int32 Delta)
	{
		return [this, Polities, FocusIndex, Delta]()
		{
			const int32 N = Polities.Num();
			SetStatsPolity(Polities[((FocusIndex + Delta) % N + N) % N]);
		};
	};
	Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
	[
		SNew(SHorizontalBox)
		+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("StPrev", "<"), StepState(-1))]
		+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Center).VAlign(VAlign_Center)
		[SNew(STextBlock).Text(FKodStatsRegistry::PolityName(Focus)).Font(KodStyle::Font(12, true)).ColorAndOpacity(KodStyle::Text)]
		+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("StNext", ">"), StepState(1))]
	];

	// View switches (nominal/real, per capita) and period.
	const bool bMonetary = FKodStatsRegistry::IsMonetary(StatsMetric);
	const TSharedRef<SUniformGridPanel> Switches = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Switches->AddSlot(0, 0)[MakeButton(LOCTEXT("StNominal", "nominal"), [this]() { SetStatsReal(false); }, !bStatsReal)];
	Switches->AddSlot(1, 0)[MakeButton(LOCTEXT("StReal", "real"), [this]() { SetStatsReal(true); }, bStatsReal)];
	Switches->AddSlot(2, 0)[MakeButton(LOCTEXT("StPerCapita", "pro Kopf"), [this]() { SetStatsPerCapita(!bStatsPerCapita); }, bStatsPerCapita)];
	const int32 Ranges[] = {12, 60, 240};
	for (int32 I = 0; I < 3; ++I)
	{
		Switches->AddSlot(I, 1)[MakeButton(KodStatsRangeName(Ranges[I]), [this, R = Ranges[I]]() { SetStatsRange(R); }, StatsRange == Ranges[I])];
	}
	const FIntPoint Last = V.Periods.Last();
	const int32 First = FMath::Max(0, V.Periods.Num() - StatsRange);

	if (StatsTab == 0)
	{
		// Chart: focus state and comparison states, selected metric and view.
		TArray<SKodStatsChart::FSeries> Lines;
		TArray<uint32> Shown = {Focus};
		for (uint32 P : V.Compare)
		{
			Shown.AddUnique(P);
		}
		const TSharedRef<SHorizontalBox> Legend = SNew(SHorizontalBox);
		for (int32 L = 0; L < Shown.Num(); ++L)
		{
			const FKodStatsView S = L == 0 ? V : Stats->View(Shown[L], ViewTag);
			SKodStatsChart::FSeries Line;
			Line.Color = KodStatsColors[L % UE_ARRAY_COUNT(KodStatsColors)];
			if (const FKodStatsMetric* M = S.Find(StatsMetric))
			{
				for (int32 I = First; I < M->Values.Num(); ++I)
				{
					Line.Values.Add(M->Values[I].IsSet() ? TOptional<double>(static_cast<double>(M->Values[I].GetValue())) : TOptional<double>());
				}
			}
			Lines.Add(MoveTemp(Line));
			Legend->AddSlot().AutoWidth().Padding(2.f, 0.f, 8.f, 0.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(FKodStatsRegistry::PolityName(Shown[L])).Font(KodStyle::Font(9, L == 0)).ColorAndOpacity(KodStatsColors[L % UE_ARRAY_COUNT(KodStatsColors)])];
		}
		TArray<FText> Labels;
		for (int32 I = First; I < V.Periods.Num(); ++I)
		{
			Labels.Add(KodStatsMonth(V.Periods[I]));
		}
		const FText Title = FText::Format(LOCTEXT("StHistory", "Verlauf • {0} · {1}{2}"), KodStatsRangeName(StatsRange),
			FKodStatsRegistry::MetricName(StatsMetric),
			bMonetary ? FText::Format(LOCTEXT("StViewSuffix", " ({0})"), FKodStatsRegistry::ViewName(ViewTag)) : FText::GetEmpty());
		const TSharedRef<SVerticalBox> ChartBox = SNew(SVerticalBox);
		ChartBox->AddSlot().AutoHeight()
		[
			SNew(SBox).HeightOverride(150.f)
			[
				SAssignNew(StatsChart, SKodStatsChart).Series(Lines).Labels(Labels)
				.EmptyText(LOCTEXT("StChartEmpty", "Keine bekannten Werte in diesem Zeitraum."))
			]
		];
		ChartBox->AddSlot().AutoHeight().Padding(0.f, 3.f)[Legend];
		ChartBox->AddSlot().AutoHeight()[Switches];
		if (!bMonetary && (bStatsReal || bStatsPerCapita))
		{
			ChartBox->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodStatsNote(LOCTEXT("StViewNa", "Real und pro Kopf gelten nur für Geldbeträge; diese Kennzahl bleibt unverändert."))];
		}
		Box->AddSlot().AutoHeight()[Section(Title, ChartBox)];

		// Details (mockup: BIP, BIP pro Kopf, Inflation, Wachstum, Vergleich).
		const TArray<FText> Texts = GetStatsTexts();
		const FText DetailLabels[] = {LOCTEXT("StDGdp", "BIP"), LOCTEXT("StDGdpPc", "BIP pro Kopf"), LOCTEXT("StDInfl", "Inflation"),
			LOCTEXT("StDGrowth", "Wachstum"), LOCTEXT("StDCompare", "Vergleich")};
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (int32 I = 0; I < Texts.Num() && I < 5; ++I)
		{
			Details->AddSlot().AutoHeight()[Row(DetailLabels[I], Texts[I])];
		}
		Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("StDetails", "Details · {0} {1}"), KodStatsMonth(Last), FText::AsNumber(Last.X, &FNumberFormattingOptions::DefaultNoGrouping())), Details)];

		// Comparison states (at most 5).
		const TSharedRef<SUniformGridPanel> Compare = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		int32 Slot = 0;
		for (uint32 P : V.Polities)
		{
			if (P == Focus)
			{
				continue;
			}
			const bool bOn = V.Compare.Contains(P);
			Compare->AddSlot(Slot % 4, Slot / 4)[MakeButton(FText::AsNumber(P), [this, P]() { ToggleStatsCompare(P); }, bOn,
				bOn || V.Compare.Num() < 5, FKodStatsRegistry::PolityName(P))];
			++Slot;
		}
		Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("StCompareTitle", "Vergleichsländer ({0}/5)"), FText::AsNumber(V.Compare.Num())), Compare)];

		// Actions (mockup: BIP, Bevölkerung, Inflation, Export).
		const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("StActGdp", "BIP"), [this]() { SetStatsMetric(FKodStatsRegistry::Gdp); }, StatsMetric == FKodStatsRegistry::Gdp)];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("StActPop", "Bevölkerung"), [this]() { SetStatsMetric(FKodStatsRegistry::Population); }, StatsMetric == FKodStatsRegistry::Population)];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("StActInfl", "Inflation"), [this]() { SetStatsMetric(FKodStatsRegistry::Inflation); }, StatsMetric == FKodStatsRegistry::Inflation)];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("StActExport", "Export"), [this]() { ExportStats(); })];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("StActions", "Aktionen"), Actions)];
	}
	else if (StatsTab == 1)
	{
		// Dashboards and their metrics with the latest value and source.
		const TSharedRef<SUniformGridPanel> Dash = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		for (uint8 D = 0; D < FKodStatsRegistry::DashboardCount; ++D)
		{
			Dash->AddSlot(D % 4, D / 4)[MakeButton(FKodStatsRegistry::DashboardName(D), [this, D]() { SetStatsDashboard(D); }, StatsDashboard == D)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Dash];
		Box->AddSlot().AutoHeight()[Switches];
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (uint8 M : FKodStatsRegistry::MetricsOf(StatsDashboard))
		{
			const FKodStatsMetric* Metric = V.Find(M);
			const TOptional<int64> Now = Metric && Metric->Values.Num() > 0 ? Metric->Values.Last() : TOptional<int64>();
			const uint8 Shown = Metric && Metric->bMonetary ? ViewTag : FKodStatsRegistry::Nominal;
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(0.5f)
				[MakeButton(FKodStatsRegistry::MetricName(M), [this, M]() { SetStatsMetric(M); SetStatsTab(0); }, StatsMetric == M, true,
					FText::Format(LOCTEXT("StSourceTip", "Quelle: {0}"), FKodStatsRegistry::SourceName(Metric ? Metric->Source : 4)))]
				+ SHorizontalBox::Slot().FillWidth(0.5f).HAlign(HAlign_Right).VAlign(VAlign_Center).Padding(6.f, 0.f, 2.f, 0.f)
				[SNew(STextBlock).Text(FKodStatsRegistry::ValueText(M, Now, Shown)).Font(KodStyle::Font(10, true))
					.ColorAndOpacity(Now.IsSet() ? KodStyle::Text : KodStyle::TextDim)]
			];
		}
		Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("StSeriesTitle", "{0} · {1}"), FKodStatsRegistry::DashboardName(StatsDashboard),
			FKodStatsRegistry::PolityName(Focus)), List)];
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodStatsNote(LOCTEXT("StSourceNote",
			"Werte ohne Datenquelle stehen als „unbekannt“, nie als 0. Wachstum und Inflation vergleichen mit zwölf Monaten zuvor."))];
	}
	else
	{
		// Ranking of the selected metric in the latest month.
		const TSharedRef<SUniformGridPanel> Pick = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		const uint8 Picks[] = {FKodStatsRegistry::Gdp, FKodStatsRegistry::GdpGrowth, FKodStatsRegistry::Revenue,
			FKodStatsRegistry::DebtRatio, FKodStatsRegistry::TradePartners, FKodStatsRegistry::MilitaryShare};
		for (int32 I = 0; I < UE_ARRAY_COUNT(Picks); ++I)
		{
			const uint8 M = Picks[I];
			Pick->AddSlot(I % 3, I / 3)[MakeButton(FKodStatsRegistry::MetricName(M), [this, M]() { SetStatsMetric(M); }, StatsMetric == M)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Pick];
		Box->AddSlot().AutoHeight()[Switches];
		const uint8 Shown = bMonetary ? ViewTag : FKodStatsRegistry::Nominal;
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		int32 Rank = 0;
		for (const TPair<uint32, TOptional<int64>>& Entry : Stats->Ranking(StatsMetric, Shown, Last))
		{
			++Rank;
			const bool bFocus = Entry.Key == Focus;
			List->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 2.f)
				[SNew(SBox).WidthOverride(28.f)[SNew(STextBlock).Text(Entry.Value.IsSet() ? FText::Format(LOCTEXT("StRank", "{0}."), FText::AsNumber(Rank)) : LOCTEXT("StRankNone", "–"))
					.Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
				+ SHorizontalBox::Slot().FillWidth(1.f).Padding(2.f, 2.f)
				[SNew(STextBlock).Text(FKodStatsRegistry::PolityName(Entry.Key)).Font(KodStyle::Font(10, bFocus)).ColorAndOpacity(bFocus ? KodStyle::Brass : KodStyle::Text)]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 2.f)
				[SNew(STextBlock).Text(FKodStatsRegistry::ValueText(StatsMetric, Entry.Value, Shown)).Font(KodStyle::Font(10, true))
					.ColorAndOpacity(Entry.Value.IsSet() ? KodStyle::Text : KodStyle::TextDim)]
			];
		}
		Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("StRankTitle", "Rangliste · {0} · {1} {2}"), FKodStatsRegistry::MetricName(StatsMetric),
			KodStatsMonth(Last), FText::AsNumber(Last.X, &FNumberFormattingOptions::DefaultNoGrouping())), List)];
	}

	const FText Message = !StatsNote.IsEmpty() ? StatsNote : Stats->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodStatsNote(Message)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("StExportCompare", "Vergleich exportieren"), [this]() { ExportStats(); }, false, true,
		LOCTEXT("StExportTip", "CSV der Kennzahl für den Staat und die Vergleichsländer im gewählten Zeitraum"))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
