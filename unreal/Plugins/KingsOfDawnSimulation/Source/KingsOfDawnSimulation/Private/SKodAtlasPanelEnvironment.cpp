// F-25 (#35): environment and agriculture panel of the atlas (mockup f25):
// tabs Ernte, Klima and Ressourcen with the twelve-month chart ("Verlauf •
// 12 Monate"), details (Ernteprognose, Bodenfeuchte, Wasserreserve,
// Dürregefahr, Emissionen), the selected region's crops, weather, water,
// forest and deposits; actions "Landwirtschaft", "Wasser", "Klima", "Wald" and
// "Maßnahmen planen". Every rule lives in kod-environment
// (FKodEnvironmentRegistry); this file only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodEnvironmentRegistry.h"
#include "KodMarketRegistry.h"
#include "KodPolityRegistry.h"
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
	/** Steps of the measures. */
	constexpr int32 KodEnvShareStep = 100;
	constexpr int64 KodEnvPlantStep = 1000;
	constexpr int64 KodEnvLoggingStep = 500;
	constexpr int64 KodEnvReservoir = 50000;
	constexpr int64 KodEnvExtractionStep = 100;
	/** Loss of a disaster triggered in sandbox, per mille. */
	constexpr int32 KodEnvSandboxLoss = 400;
	/** Chart colour (mockup: warm brass line). */
	const FLinearColor KodEnvLine(0.86f, 0.72f, 0.42f, 1.f);

	FText KodEnvPercent(int64 Permille)
	{
		FNumberFormattingOptions O;
		O.MaximumFractionalDigits = 0;
		return FText::Format(LOCTEXT("EnvPct", "{0} %"), FText::AsNumber(FMath::RoundToDouble(static_cast<double>(Permille) / 10.0), &O));
	}

	/** "1,2 Mio. t", "820 Tsd. t" or "640 t". */
	FText KodEnvTons(int64 Tons)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		if (Tons >= 1000000)
		{
			return FText::Format(LOCTEXT("EnvMioT", "{0} Mio. t"), FText::AsNumber(static_cast<double>(Tons) / 1.0e6, &O));
		}
		if (Tons >= 10000)
		{
			return FText::Format(LOCTEXT("EnvTsdT", "{0} Tsd. t"), FText::AsNumber(Tons / 1000));
		}
		return FText::Format(LOCTEXT("EnvT", "{0} t"), FText::AsNumber(Tons));
	}

	/** Kilotonnes as tonnes text. */
	FText KodEnvKt(int64 Kt)
	{
		return KodEnvTons(Kt * 1000);
	}

	FText KodEnvHa(int64 Hectares)
	{
		return FText::Format(LOCTEXT("EnvHa", "{0} ha"), FText::AsNumber(Hectares));
	}

	/** Thousand m³ as "12,5 Mio. m³". */
	FText KodEnvWater(int64 ThousandM3)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("EnvMioM3", "{0} Mio. m³"), FText::AsNumber(static_cast<double>(ThousandM3) / 1000.0, &O));
	}

	FText KodEnvDegrees(int32 Tenths)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("EnvDeg", "{0} °C"), FText::AsNumber(static_cast<double>(Tenths) / 10.0, &O));
	}

	FText KodEnvYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	TSharedRef<STextBlock> KodEnvNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodEnvRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(170.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	FText KodEnvMonthName(int32 Month)
	{
		static const FText Names[] = {LOCTEXT("EnvJan", "Jan"), LOCTEXT("EnvFeb", "Feb"), LOCTEXT("EnvMar", "Mär"), LOCTEXT("EnvApr", "Apr"),
			LOCTEXT("EnvMay", "Mai"), LOCTEXT("EnvJun", "Jun"), LOCTEXT("EnvJul", "Jul"), LOCTEXT("EnvAug", "Aug"), LOCTEXT("EnvSep", "Sep"),
			LOCTEXT("EnvOct", "Okt"), LOCTEXT("EnvNov", "Nov"), LOCTEXT("EnvDec", "Dez")};
		return Names[FMath::Clamp(Month, 0, 11)];
	}
}

void SKodAtlasPanel::SetEnvironmentOpen(bool bOpen)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	CloseAllPanels();
	bEnvironment = bOpen && Env && Env->IsValid();
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetEnvironmentTab(uint8 Tab)
{
	EnvironmentTab = FMath::Min<uint8>(Tab, 2);
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetEnvironmentRegion() const
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	if (!Env)
	{
		return 0;
	}
	const FKodEnvironmentView V = Env->View();
	if (V.FindRegion(EnvironmentRegion))
	{
		return EnvironmentRegion;
	}
	return V.Regions.Num() > 0 ? V.Regions[0].Id : 0;
}

void SKodAtlasPanel::SelectEnvironmentRegion(uint32 Region)
{
	EnvironmentRegion = Region;
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::CycleEnvironmentRegion()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	if (V.Regions.Num() == 0)
	{
		return;
	}
	const uint32 Current = GetEnvironmentRegion();
	const int32 Index = V.Regions.IndexOfByPredicate([Current](const FKodEnvRegion& R) { return R.Id == Current; });
	SelectEnvironmentRegion(V.Regions[(Index + 1) % V.Regions.Num()].Id);
}

void SKodAtlasPanel::SetEnvironmentPlanOpen(bool bOpen)
{
	bEnvironmentPlan = bOpen;
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::RunEnvironmentAgriculture()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	EnvironmentTab = 0;
	if (!Env || Region == 0)
	{
		return false;
	}
	const FKodEnvironmentView V = Env->View();
	const FKodEnvRegion* R = V.FindRegion(Region);
	bool bOk = false;
	if (R && !R->bRotation)
	{
		bOk = Env->SetRotation(Region, true);
		EnvironmentNote = bOk ? FText::Format(LOCTEXT("EnvRotationOn", "Fruchtwechsel in {0}: Der Boden erholt sich über die Jahre."), FText::FromString(R->Name)) : FText::GetEmpty();
	}
	else if (R)
	{
		bOk = Env->SetFertiliser(Region, FMath::Min(1000, R->Fertiliser + KodEnvShareStep));
		EnvironmentNote = bOk ? FText::Format(LOCTEXT("EnvFertiliserUp", "Mehr Dünger in {0}: höhere Erträge, aber mehr Nitrat im Wasser."), FText::FromString(R->Name)) : FText::GetEmpty();
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RunEnvironmentWater()
{
	EnvironmentTab = 2;
	const bool bOk = StepEnvironmentIrrigation(1);
	if (bOk)
	{
		EnvironmentNote = LOCTEXT("EnvIrrigated", "Mehr Felder werden bewässert: weniger Dürreschäden, solange die Wasserreserve reicht.");
		Rebuild();
	}
	return bOk;
}

bool SKodAtlasPanel::RunEnvironmentClimate()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	EnvironmentTab = 1;
	const bool bOk = Env && Region != 0 && Env->SetFilters(Region, true);
	EnvironmentNote = bOk ? LOCTEXT("EnvFiltersOn", "Abgasfilter: weniger Emissionen und saubere Luft ab dem nächsten Jahr.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RunEnvironmentForest()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	EnvironmentTab = 2;
	if (!Env || Region == 0)
	{
		return false;
	}
	const FKodEnvironmentView V = Env->View();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = R && Env->SetProtected(Region, FMath::Min(1000, R->Protected + KodEnvShareStep)) && Env->SetPlanting(Region, R->Planting + KodEnvPlantStep);
	EnvironmentNote = bOk ? FText::Format(LOCTEXT("EnvForestDone", "{0}: 10 % mehr Wald geschützt und 1.000 ha im Jahr mehr aufgeforstet."), FText::FromString(R->Name)) : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepEnvironmentIrrigation(int32 Sign)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = Env && R && Env->SetIrrigation(Region, FMath::Clamp(R->Irrigation + Sign * KodEnvShareStep, 0, 1000));
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepEnvironmentFertiliser(int32 Sign)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = Env && R && Env->SetFertiliser(Region, FMath::Clamp(R->Fertiliser + Sign * KodEnvShareStep, 0, 1000));
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepEnvironmentLogging(int32 Sign)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = Env && R && Env->SetLogging(Region, FMath::Max<int64>(0, R->Logging + Sign * KodEnvLoggingStep));
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepEnvironmentProtected(int32 Sign)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = Env && R && Env->SetProtected(Region, FMath::Clamp(R->Protected + Sign * KodEnvShareStep, 0, 1000));
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ToggleEnvironmentRotation()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = Env && R && Env->SetRotation(Region, !R->bRotation);
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ToggleEnvironmentFilters()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvRegion* R = V.FindRegion(Region);
	const bool bOk = Env && R && Env->SetFilters(Region, !R->bFilters);
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::BuildEnvironmentReservoir()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const bool bOk = Env && Region != 0 && Env->BuildReservoir(Region, KodEnvReservoir);
	EnvironmentNote = bOk ? LOCTEXT("EnvReservoirBuilt", "Eine Talsperre erweitert die Wasserreserve um 50 Mio. m³; sie füllt sich mit dem Niederschlag.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepEnvironmentExtraction(uint32 Deposit, int32 Sign)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const FKodEnvironmentView V = Env ? Env->View() : FKodEnvironmentView();
	const FKodEnvDeposit* D = V.FindDeposit(Deposit);
	const bool bOk = Env && D && Env->SetExtraction(Deposit, FMath::Max<int64>(0, D->Extraction + Sign * KodEnvExtractionStep));
	EnvironmentNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

int64 SKodAtlasPanel::DeliverEnvironmentHarvest()
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	FKodMarketRegistry* Markets = ViewModel.IsValid() ? ViewModel->GetMarketRegistry() : nullptr;
	FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	EnvironmentTab = 0;
	int64 Grain = 0;
	if (Env && Markets && Polities)
	{
		const FKodMarketView M = Markets->View(Polities->GetActive());
		if (M.Markets.Num() > 0)
		{
			Grain = Env->SupplyMarket(*Markets, M.Markets[0].Id);
			EnvironmentNote = Grain > 0 ? FText::Format(LOCTEXT("EnvDelivered", "{0} Getreide aus der Ernte gehen diesen Monat an den Markt {1}."), KodEnvTons(Grain), FText::FromString(M.Markets[0].Name))
				: Markets->GetMessage();
		}
		else
		{
			EnvironmentNote = LOCTEXT("EnvNoMarket", "Der Staat hat noch keinen Markt (Wirtschaft → Märkte öffnen).");
		}
	}
	Rebuild();
	return Grain;
}

uint32 SKodAtlasPanel::TriggerEnvironmentDisaster(uint8 Kind)
{
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	const uint32 Region = GetEnvironmentRegion();
	const uint32 Id = Env && Region != 0 ? Env->TriggerDisaster(Region, Kind, KodEnvSandboxLoss, TEXT("Sandbox")) : 0;
	EnvironmentTab = 0;
	EnvironmentNote = Id != 0 ? FText::Format(LOCTEXT("EnvTriggered", "{0}: Die nächste Ernte der Region fällt um 40 % geringer aus."), FKodEnvironmentRegistry::DisasterName(Kind)) : FText::GetEmpty();
	Rebuild();
	return Id;
}

TArray<TPair<FText, FText>> SKodAtlasPanel::GetEnvironmentDetails() const
{
	TArray<TPair<FText, FText>> Rows;
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	if (!Env)
	{
		return Rows;
	}
	const FKodEnvironmentView V = Env->View();
	// Mockup f25: Ernteprognose, Bodenfeuchte, Wasserreserve, Dürregefahr, Emissionen.
	Rows.Add({LOCTEXT("EnvDForecast", "Ernteprognose"), KodEnvTons(V.Forecast)});
	Rows.Add({LOCTEXT("EnvDMoisture", "Bodenfeuchte"), KodEnvPercent(V.Moisture)});
	Rows.Add({LOCTEXT("EnvDWater", "Wasserreserve"), KodEnvPercent(V.WaterShare)});
	Rows.Add({LOCTEXT("EnvDDrought", "Dürregefahr"), FKodEnvironmentRegistry::RiskName(V.DroughtRisk)});
	Rows.Add({LOCTEXT("EnvDEmissions", "Emissionen"), KodEnvKt(V.Emissions)});
	return Rows;
}

TArray<double> SKodAtlasPanel::GetEnvironmentChart() const
{
	TArray<double> Values;
	FKodEnvironmentRegistry* Env = ViewModel.IsValid() ? ViewModel->GetEnvironmentRegistry() : nullptr;
	if (!Env)
	{
		return Values;
	}
	const FKodEnvironmentView V = Env->View();
	const FKodEnvRegion* R = V.FindRegion(GetEnvironmentRegion());
	for (int32 M = 0; M < 12; ++M)
	{
		double Sum = 0.0;
		bool bAny = false;
		if (EnvironmentTab == 1)
		{
			// Klima: temperature of the selected region, °C.
			if (R && R->Months.IsValidIndex(M))
			{
				Sum = R->Months[M].Temperature / 10.0;
				bAny = true;
			}
		}
		else
		{
			// Ernte: national harvest forecast (kt); Ressourcen: national water reserve (Mio. m³).
			for (const FKodEnvRegion& X : V.Regions)
			{
				if (X.Months.IsValidIndex(M))
				{
					Sum += EnvironmentTab == 0 ? X.Months[M].Forecast / 1000.0 : X.Months[M].Water / 1000.0;
					bAny = true;
				}
			}
		}
		if (bAny)
		{
			Values.Add(Sum);
		}
	}
	return Values;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildEnvironmentPanel()
{
	FKodEnvironmentRegistry* Env = ViewModel->GetEnvironmentRegistry();
	const FKodEnvironmentView V = Env->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("EnvTitle", "Umwelt & Landwirtschaft")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetEnvironmentOpen(false); })]
		]
	];
	// Tabs (mockup: Ernte, Klima, Ressourcen).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("EnvTabHarvest", "Ernte"), LOCTEXT("EnvTabClimate", "Klima"), LOCTEXT("EnvTabResources", "Ressourcen")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetEnvironmentTab(Index); }, EnvironmentTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodEnvNote(V.Error, true)];
		return Box;
	}

	const FKodEnvRegion* Region = V.FindRegion(GetEnvironmentRegion());

	// Chart "Verlauf • 12 Monate" of the last simulated year.
	{
		TArray<SKodStatsChart::FSeries> Lines;
		SKodStatsChart::FSeries Line;
		Line.Color = KodEnvLine;
		for (const double X : GetEnvironmentChart())
		{
			Line.Values.Add(TOptional<double>(X));
		}
		Lines.Add(MoveTemp(Line));
		TArray<FText> Labels;
		for (int32 M = 0; M < 12; ++M)
		{
			Labels.Add(KodEnvMonthName(M));
		}
		const FText What = EnvironmentTab == 0 ? LOCTEXT("EnvChartHarvest", "Ernteprognose in Tsd. t")
			: EnvironmentTab == 1 ? FText::Format(LOCTEXT("EnvChartTemp", "Temperatur in °C · {0}"), FText::FromString(Region ? Region->Name : FString()))
			: LOCTEXT("EnvChartWater", "Wasserreserve in Mio. m³");
		const TSharedRef<SVerticalBox> Chart = SNew(SVerticalBox);
		Chart->AddSlot().AutoHeight()
		[
			SNew(SBox).HeightOverride(140.f)
			[SNew(SKodStatsChart).Series(Lines).Labels(Labels).EmptyText(LOCTEXT("EnvChartEmpty", "Noch kein simuliertes Jahr."))]
		];
		Chart->AddSlot().AutoHeight().Padding(2.f, 2.f)[KodEnvNote(FText::Format(LOCTEXT("EnvChartNote", "{0} · Jahr {1}"), What, KodEnvYear(V.Year)))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvHistory", "Verlauf • 12 Monate"), Chart)];
	}

	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	for (const TPair<FText, FText>& Row : GetEnvironmentDetails())
	{
		Details->AddSlot().AutoHeight()[KodEnvRow(Row.Key, Row.Value)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvDetails", "Details"), Details)];

	auto RegionRow = [this, &V, Region](const TSharedRef<SVerticalBox>& Into)
	{
		if (!Region)
		{
			Into->AddSlot().AutoHeight()[KodEnvNote(LOCTEXT("EnvNoRegion", "Keine Region."))];
			return;
		}
		Into->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodEnvRow(LOCTEXT("EnvRegion", "Region"), FText::FromString(Region->Name), false, 170.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("EnvNextRegion", "Nächste"), [this]() { CycleEnvironmentRegion(); }, false, V.Regions.Num() > 1)]
		];
	};
	// A row with a value and two step buttons (− / +).
	auto StepRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, TFunction<void()> Minus, TFunction<void()> Plus, bool bEnabled = true)
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodEnvRow(Label, Value, false, 120.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("EnvMinus", "−"), MoveTemp(Minus), false, bEnabled)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("EnvPlus", "+"), MoveTemp(Plus), false, bEnabled)]
		];
	};
	// A row with a value and one button.
	auto ButtonRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, const FText& Button, TFunction<void()> OnClick, bool bEnabled = true)
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodEnvRow(Label, Value, false, 120.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(Button, MoveTemp(OnClick), false, bEnabled)]
		];
	};
	const bool bSandbox = V.Mode == 1;

	// Measures of the region (opened by "Maßnahmen planen"), shown on top.
	if (bEnvironmentPlan && Region)
	{
		const TSharedRef<SVerticalBox> Plan = SNew(SVerticalBox);
		Plan->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvPlanRegion", "Region"), FText::FromString(Region->Name))];
		StepRow(Plan, LOCTEXT("EnvPlanIrrigation", "Bewässerung"), KodEnvPercent(Region->Irrigation),
			[this]() { StepEnvironmentIrrigation(-1); }, [this]() { StepEnvironmentIrrigation(1); });
		StepRow(Plan, LOCTEXT("EnvPlanFertiliser", "Dünger"), KodEnvPercent(Region->Fertiliser),
			[this]() { StepEnvironmentFertiliser(-1); }, [this]() { StepEnvironmentFertiliser(1); }, bSandbox || V.Year >= V.FertiliserSince);
		ButtonRow(Plan, LOCTEXT("EnvPlanRotation", "Fruchtwechsel"), Region->bRotation ? LOCTEXT("EnvYes", "ja") : LOCTEXT("EnvNo", "nein"),
			Region->bRotation ? LOCTEXT("EnvStop", "beenden") : LOCTEXT("EnvStart", "einführen"), [this]() { ToggleEnvironmentRotation(); },
			bSandbox || Region->bRotation || V.Year >= V.RotationSince);
		StepRow(Plan, LOCTEXT("EnvPlanLogging", "Rodung je Jahr"), KodEnvHa(Region->Logging),
			[this]() { StepEnvironmentLogging(-1); }, [this]() { StepEnvironmentLogging(1); });
		StepRow(Plan, LOCTEXT("EnvPlanProtected", "Schutzgebiete"), KodEnvPercent(Region->Protected),
			[this]() { StepEnvironmentProtected(-1); }, [this]() { StepEnvironmentProtected(1); });
		ButtonRow(Plan, LOCTEXT("EnvPlanReservoir", "Wasserspeicher"), KodEnvWater(Region->Capacity), LOCTEXT("EnvBuildReservoir", "Talsperre bauen"),
			[this]() { BuildEnvironmentReservoir(); }, bSandbox || V.Year >= V.ReservoirSince);
		Plan->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(LOCTEXT("EnvPlanNote",
			"Maßnahmen wirken ab dem nächsten Jahr. Fruchtwechsel und Wald halten den Boden fruchtbar; viel Dünger belastet das Wasser. Schutzgebiete werden nie gerodet."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvPlan", "Nachhaltige Maßnahmen"), Plan)];
	}

	if (EnvironmentTab == 0)
	{
		const TSharedRef<SVerticalBox> Harvest = SNew(SVerticalBox);
		RegionRow(Harvest);
		if (Region)
		{
			for (const FKodEnvCrop& C : Region->Crops)
			{
				Harvest->AddSlot().AutoHeight()[KodEnvRow(FKodEnvironmentRegistry::CropName(C.Kind),
					FText::Format(LOCTEXT("EnvCropValue", "{0} · Ernte {1}"), KodEnvHa(C.Area), KodEnvTons(C.Harvest)))];
			}
			if (Region->Crops.Num() == 0)
			{
				Harvest->AddSlot().AutoHeight()[KodEnvNote(LOCTEXT("EnvNoCrops", "Keine Felder."))];
			}
			Harvest->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvHarvestR", "Ernte / möglich"),
				FText::Format(LOCTEXT("EnvOfPotential", "{0} / {1}"), KodEnvTons(Region->Harvest), KodEnvTons(Region->Potential)), Region->Harvest * 10 < Region->Potential * 8)];
			Harvest->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvWeather", "Wetter der Wachstumszeit"), KodEnvPercent(Region->Weather), Region->Weather < 750)];
			Harvest->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvFertility", "Bodenfruchtbarkeit"), KodEnvPercent(Region->Fertility), Region->Fertility < 600)];
			if (Region->PendingLoss > 0)
			{
				Harvest->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(FText::Format(LOCTEXT("EnvPending", "Die nächste Ernte verliert {0} durch eine Katastrophe."), KodEnvPercent(Region->PendingLoss)), true)];
			}
		}
		// Forecast with uncertainty (epoch dependent).
		Harvest->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvRange", "Prognose für das nächste Jahr"),
			FText::Format(LOCTEXT("EnvRangeValue", "{0} bis {1}"), KodEnvTons(V.ForecastLow), KodEnvTons(V.ForecastHigh)))];
		Harvest->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(V.Year < V.MeteorologySince
			? FText::Format(LOCTEXT("EnvUncertainOld", "Ohne Wetterdienst (erst ab {0}) ist die Prognose besonders unsicher: ±{1}."), KodEnvYear(V.MeteorologySince), KodEnvPercent(V.Spread))
			: FText::Format(LOCTEXT("EnvUncertain", "Das Wetter ist unsicher: Die Ernte kann um ±{0} von der Prognose abweichen. Bewässerung verringert die Spanne."), KodEnvPercent(V.Spread)))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvHarvest", "Ernte in der Region"), Harvest)];

		// Market (F-16): the harvest is the supply of grain and potatoes.
		const TSharedRef<SVerticalBox> Market = SNew(SVerticalBox);
		ButtonRow(Market, LOCTEXT("EnvGrainSupply", "Getreide je Monat"), KodEnvTons(V.GrainSupply), LOCTEXT("EnvDeliver", "An den Markt"),
			[this]() { DeliverEnvironmentHarvest(); }, ViewModel->GetMarketRegistry() != nullptr && V.GrainSupply > 0);
		Market->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvPotatoSupply", "Kartoffeln je Monat"), KodEnvTons(V.PotatoSupply))];
		Market->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(LOCTEXT("EnvMarketNote", "Eine schlechte Ernte senkt das Angebot am Markt und treibt die Preise."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvMarket", "Angebot am Markt"), Market)];

		const TSharedRef<SVerticalBox> Disasters = SNew(SVerticalBox);
		int32 Shown = 0;
		for (int32 I = V.Disasters.Num() - 1; I >= 0 && Shown < 5; --I, ++Shown)
		{
			const FKodEnvDisaster& D = V.Disasters[I];
			Disasters->AddSlot().AutoHeight()[KodEnvRow(FText::Format(LOCTEXT("EnvDisasterName", "{0} {1}"), FKodEnvironmentRegistry::DisasterName(D.Kind), KodEnvYear(D.Year)),
				FText::Format(LOCTEXT("EnvDisasterValue", "{0} · −{1}{2}"), FText::FromString(V.RegionName(D.Region)), KodEnvPercent(D.Loss),
					D.bManual ? LOCTEXT("EnvManual", " (Sandbox)") : FText::GetEmpty()), true, 200.f)];
		}
		if (V.Disasters.Num() == 0)
		{
			Disasters->AddSlot().AutoHeight()[KodEnvNote(LOCTEXT("EnvNoDisaster", "Keine Naturkatastrophe."))];
		}
		if (bSandbox)
		{
			const TSharedRef<SUniformGridPanel> Trigger = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			Trigger->AddSlot(0, 0)[MakeButton(LOCTEXT("EnvTriggerDrought", "Dürre (Sandbox)"), [this]() { TriggerEnvironmentDisaster(FKodEnvironmentRegistry::Drought); })];
			Trigger->AddSlot(1, 0)[MakeButton(LOCTEXT("EnvTriggerFlood", "Hochwasser (Sandbox)"), [this]() { TriggerEnvironmentDisaster(FKodEnvironmentRegistry::Flood); })];
			Disasters->AddSlot().AutoHeight().Padding(0.f, 3.f)[Trigger];
		}
		else
		{
			Disasters->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(LOCTEXT("EnvDisasterRealism", "Dürren und Hochwasser folgen aus dem Wetter; Stürme, Schädlinge und Waldbrände treten zufällig auf."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvDisasters", "Naturkatastrophen"), Disasters)];
	}
	else if (EnvironmentTab == 1)
	{
		const TSharedRef<SVerticalBox> Climate = SNew(SVerticalBox);
		RegionRow(Climate);
		if (Region)
		{
			Climate->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvClimate", "Klima"), FKodEnvironmentRegistry::ClimateName(Region->Climate))];
			int32 Rain = 0;
			for (const FKodEnvMonth& M : Region->Months)
			{
				Rain += M.Precipitation;
			}
			Climate->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvRain", "Niederschlag im Vorjahr"), FText::Format(LOCTEXT("EnvMm", "{0} mm"), FText::AsNumber(Rain)))];
			Climate->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvDroughtR", "Dürregefahr"), FText::Format(LOCTEXT("EnvRiskValue", "{0} ({1})"),
				FKodEnvironmentRegistry::RiskName(Region->DroughtRisk), KodEnvPercent(Region->DroughtRisk)), Region->DroughtRisk >= 350)];
			Climate->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvEmissionsR", "Emissionen der Region"), KodEnvKt(Region->Emissions))];
			Climate->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvAirR", "Luftbelastung"), KodEnvPercent(Region->Air), Region->Air > 300)];
			ButtonRow(Climate, LOCTEXT("EnvFilters", "Abgasfilter"), Region->bFilters ? LOCTEXT("EnvYes", "ja") : LOCTEXT("EnvNo", "nein"),
				Region->bFilters ? LOCTEXT("EnvRemove", "abbauen") : LOCTEXT("EnvFit", "einbauen"), [this]() { ToggleEnvironmentFilters(); },
				bSandbox || Region->bFilters || V.Year >= V.FiltersSince);
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvClimateRegion", "Klima in der Region"), Climate)];

		const TSharedRef<SVerticalBox> Pollution = SNew(SVerticalBox);
		Pollution->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvEmissionsN", "Emissionen im Vorjahr"), KodEnvKt(V.Emissions))];
		Pollution->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvAirN", "Luftbelastung"), KodEnvPercent(V.Air), V.Air > 300)];
		Pollution->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvWaterPol", "Gewässerbelastung"), KodEnvPercent(V.WaterPollution), V.WaterPollution > 300)];
		Pollution->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvWarming", "Erwärmung im Modell"), FText::Format(LOCTEXT("EnvPlusDeg", "+{0}"), KodEnvDegrees(V.Warming)), V.Warming >= 10)];
		Pollution->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(V.Year < V.MeasuredSince
			? FText::Format(LOCTEXT("EnvModelOld", "Emissionen sind ein Modellwert aus Förderung, Verbrennung und Rodung im Spiel. Gemessen wird erst ab {0}; dies sind keine historischen Werte."), KodEnvYear(V.MeasuredSince))
			: LOCTEXT("EnvModel", "Emissionen sind ein Modellwert aus Förderung, Verbrennung und Rodung im Spiel, keine historischen Messwerte."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvPollution", "Emissionen und Belastung"), Pollution)];
	}
	else
	{
		const TSharedRef<SVerticalBox> Land = SNew(SVerticalBox);
		RegionRow(Land);
		if (Region)
		{
			Land->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvWaterR", "Wasserreserve"),
				FText::Format(LOCTEXT("EnvWaterValue", "{0} von {1}"), KodEnvWater(Region->Water), KodEnvWater(Region->Capacity)), Region->WaterShare < 300)];
			Land->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvIrrigationR", "Bewässerte Felder"), KodEnvPercent(Region->Irrigation))];
			Land->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvForestR", "Wald"), FText::Format(LOCTEXT("EnvForestValue", "{0} · {1} geschützt"), KodEnvHa(Region->Forest), KodEnvPercent(Region->Protected)))];
			Land->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvLoggingR", "Rodung / Aufforstung je Jahr"),
				FText::Format(LOCTEXT("EnvLoggingValue", "{0} / {1}"), KodEnvHa(Region->Logging), KodEnvHa(Region->Planting)), Region->Logging > 0 && Region->Unprotected < Region->Logging * 10)];
			Land->AddSlot().AutoHeight()[KodEnvRow(LOCTEXT("EnvFreeR", "Freies Land"), KodEnvHa(Region->Free))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvLand", "Wasser und Wald"), Land)];

		const TSharedRef<SVerticalBox> Deposits = SNew(SVerticalBox);
		for (const FKodEnvDeposit& D : V.Deposits)
		{
			const FText Left = D.bExhausted ? FText::Format(LOCTEXT("EnvExhausted", "erschöpft seit {0}"), KodEnvYear(D.Exhausted))
				: D.YearsLeft < 0 ? LOCTEXT("EnvNotMined", "keine Förderung")
				: FText::Format(LOCTEXT("EnvYearsLeft", "reicht {0} {0}|plural(one=Jahr,other=Jahre)"), FText::AsNumber(D.YearsLeft));
			const bool bEpoch = bSandbox || !V.ResourceSince.IsValidIndex(D.Kind) || V.Year >= V.ResourceSince[D.Kind];
			Deposits->AddSlot().AutoHeight().Padding(0.f, 3.f, 0.f, 0.f)[KodEnvRow(FText::Format(LOCTEXT("EnvDepositName", "{0} ({1})"), FText::FromString(D.Name), FKodEnvironmentRegistry::ResourceName(D.Kind)),
				FText::Format(LOCTEXT("EnvDepositValue", "{0} · {1}"), KodEnvKt(D.Reserve), Left), D.bExhausted || (D.YearsLeft >= 0 && D.YearsLeft < 10), 200.f)];
			StepRow(Deposits, LOCTEXT("EnvExtraction", "Förderung je Jahr"), KodEnvKt(D.Extraction),
				[this, Id = D.Id]() { StepEnvironmentExtraction(Id, -1); }, [this, Id = D.Id]() { StepEnvironmentExtraction(Id, 1); }, !D.bExhausted && bEpoch);
		}
		if (V.Deposits.Num() == 0)
		{
			Deposits->AddSlot().AutoHeight()[KodEnvNote(LOCTEXT("EnvNoDeposit", "Keine Lagerstätte."))];
		}
		Deposits->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodEnvNote(LOCTEXT("EnvDepositNote", "Lagerstätten sind endlich: Jedes Jahr sinkt der Vorrat um die Förderung, bei null ist die Lagerstätte erschöpft."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvDeposits", "Bodenschätze"), Deposits)];
	}

	// Actions (mockup: Landwirtschaft, Wasser, Klima, Wald).
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("EnvActAgri", "Landwirtschaft"), [this]() { RunEnvironmentAgriculture(); }, false, true,
		LOCTEXT("EnvActAgriTip", "Fruchtwechsel einführen, sonst 10 % mehr Dünger (ab 1913)"))];
	Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("EnvActWater", "Wasser"), [this]() { RunEnvironmentWater(); }, false, true,
		LOCTEXT("EnvActWaterTip", "10 % mehr Felder bewässern"))];
	Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("EnvActClimate", "Klima"), [this]() { RunEnvironmentClimate(); }, false, true,
		LOCTEXT("EnvActClimateTip", "Abgasfilter einbauen (ab 1960): 30 % weniger Emissionen"))];
	Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("EnvActForest", "Wald"), [this]() { RunEnvironmentForest(); }, false, true,
		LOCTEXT("EnvActForestTip", "10 % mehr Wald unter Schutz und 1.000 ha im Jahr aufforsten"))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("EnvActions", "Aktionen"), Actions)];

	const FText Message = !EnvironmentNote.IsEmpty() ? EnvironmentNote : Env->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodEnvNote(Message, EnvironmentNote.IsEmpty())];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodEnvNote(LOCTEXT("EnvInconsistent", "Die Umweltdaten sind widersprüchlich."), true)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("EnvPlanBtn", "Maßnahmen planen"), [this]() { SetEnvironmentPlanOpen(!bEnvironmentPlan); }, bEnvironmentPlan, true,
		LOCTEXT("EnvPlanTip", "Bewässerung, Dünger, Fruchtwechsel, Rodung, Schutzgebiete und Wasserspeicher der Region"))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
