// F-23 (#33): welfare state panel of the atlas (mockup f23): tabs Bildung,
// Gesundheit and Renten with indicators, details, the selected region's
// schools, staff, beds and education levels, epidemics, pension and benefits;
// actions "Schulen", "Gesundheit", "Renten", "Versicherung" and
// "Sozialbudget ändern". Every rule lives in kod-welfare
// (FKodWelfareRegistry); this file only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodStyle.h"
#include "KodWelfareRegistry.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	/** Width of an indicator bar. */
	constexpr float KodWfBarWidth = 220.f;
	/** Indicator bar colour (mockup: muted green). */
	const FLinearColor KodWfBarColor(0.42f, 0.52f, 0.30f, 1.f);
	/** "Schulen": school places and teachers added per click (one teacher per 30 pupils). */
	constexpr int64 KodWfSchoolStep = 10000;
	constexpr int64 KodWfTeacherStep = 334;
	/** "Gesundheit": beds and doctors added per click. */
	constexpr int64 KodWfBedStep = 1000;
	constexpr int64 KodWfDoctorStep = 200;
	/** Training and university places per click. */
	constexpr int64 KodWfPlaceStep = 1000;
	/** Pension step per click. */
	constexpr int64 KodWfPensionStep = 5;
	/** "Versicherung": share and amount of a new health insurance; share step. */
	constexpr int32 KodWfInsuranceShare = 400;
	constexpr int64 KodWfInsuranceAmount = 8;
	constexpr int32 KodWfShareStep = 100;

	FText KodWfPercent(int64 Permille)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("WfPct", "{0} %"), FText::AsNumber(static_cast<double>(Permille) / 10.0, &O));
	}

	FText KodWfMoney(int64 Amount)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("WfMio", "{0} Mio."), FText::AsNumber(static_cast<double>(Amount) / 1.0e6, &O));
	}

	FText KodWfYears(int32 Tenths)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("WfYears", "{0} Jahre"), FText::AsNumber(static_cast<double>(Tenths) / 10.0, &O));
	}

	FText KodWfYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	TSharedRef<STextBlock> KodWfNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodWfRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(170.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	/** Indicator row: roman numeral, bar, label and value. */
	TSharedRef<SWidget> KodWfBar(const FText& Numeral, const FText& Label, int32 Permille)
	{
		const float Fill = FMath::Max(1.f, KodWfBarWidth * FMath::Clamp(Permille, 0, 1000) / 1000.f);
		return SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(28.f)[SNew(STextBlock).Text(Numeral).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[
					SNew(SBox).WidthOverride(KodWfBarWidth).HeightOverride(12.f)
					[
						SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(0.f).HAlign(HAlign_Left)
						[SNew(SBox).WidthOverride(Fill)[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodWfBarColor)]]
					]
				]
				+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).VAlign(VAlign_Center)
				[SNew(STextBlock).Text(KodWfPercent(Permille)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)]
			]
			+ SVerticalBox::Slot().AutoHeight().Padding(28.f, 1.f, 0.f, 4.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)];
	}

	int64 KodWfNeed(int64 People, int64 PerThousand)
	{
		return People * PerThousand / 1000;
	}
}

void SKodAtlasPanel::SetWelfareOpen(bool bOpen)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	CloseAllPanels();
	bWelfare = bOpen && Wf && Wf->IsValid();
	WelfareNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetWelfareTab(uint8 Tab)
{
	WelfareTab = FMath::Min<uint8>(Tab, 2);
	WelfareNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetWelfareRegion() const
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	if (!Wf)
	{
		return 0;
	}
	const FKodWelfareView V = Wf->View();
	if (V.FindRegion(WelfareRegion))
	{
		return WelfareRegion;
	}
	return V.Regions.Num() > 0 ? V.Regions[0].Id : 0;
}

void SKodAtlasPanel::SelectWelfareRegion(uint32 Region)
{
	WelfareRegion = Region;
	WelfareNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::CycleWelfareRegion()
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	const FKodWelfareView V = Wf ? Wf->View() : FKodWelfareView();
	if (V.Regions.Num() == 0)
	{
		return;
	}
	const uint32 Current = GetWelfareRegion();
	const int32 Index = V.Regions.IndexOfByPredicate([Current](const FKodWelfareRegion& R) { return R.Id == Current; });
	SelectWelfareRegion(V.Regions[(Index + 1) % V.Regions.Num()].Id);
}

bool SKodAtlasPanel::BuildWelfareSchools()
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	const uint32 Region = GetWelfareRegion();
	WelfareTab = 0;
	const bool bOk = Wf && Region != 0 && Wf->ChangePlaces(Region, FKodWelfareRegistry::SchoolPlace, KodWfSchoolStep)
		&& Wf->ChangeStaff(Region, FKodWelfareRegistry::Teacher, KodWfTeacherStep);
	WelfareNote = bOk ? FText::Format(LOCTEXT("WfSchoolsBuilt", "{0} Schulplätze und {1} Lehrkräfte mehr in {2}. Die Alphabetisierung steigt erst, wenn die neuen Jahrgänge erwachsen sind."),
		FText::AsNumber(KodWfSchoolStep), FText::AsNumber(KodWfTeacherStep), FText::FromString(Wf->View().RegionName(Region))) : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::BuildWelfareHealth()
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	const uint32 Region = GetWelfareRegion();
	WelfareTab = 1;
	const bool bOk = Wf && Region != 0 && Wf->ChangeBeds(Region, KodWfBedStep) && Wf->ChangeStaff(Region, FKodWelfareRegistry::Doctor, KodWfDoctorStep);
	WelfareNote = bOk ? FText::Format(LOCTEXT("WfHealthBuilt", "{0} Krankenhausbetten und {1} Ärzte mehr in {2}."),
		FText::AsNumber(KodWfBedStep), FText::AsNumber(KodWfDoctorStep), FText::FromString(Wf->View().RegionName(Region))) : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepWelfarePlaces(uint8 Kind, int32 Sign)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	const uint32 Region = GetWelfareRegion();
	const bool bOk = Wf && Region != 0 && Wf->ChangePlaces(Region, Kind, Sign < 0 ? -KodWfPlaceStep : KodWfPlaceStep);
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RaiseWelfarePension(int32 Delta)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	WelfareTab = 2;
	if (!Wf)
	{
		return false;
	}
	const FKodWelfareView V = Wf->View();
	const bool bOk = Wf->SetPension(V.PensionAge, FMath::Max<int64>(0, V.PensionAmount + Delta));
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepWelfarePensionAge(int32 Delta)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	if (!Wf)
	{
		return false;
	}
	const FKodWelfareView V = Wf->View();
	const bool bOk = Wf->SetPension(V.PensionAge + Delta, V.PensionAmount);
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::EnactWelfareInsurance()
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	WelfareTab = 2;
	if (!Wf)
	{
		return 0;
	}
	const FKodWelfareView V = Wf->View();
	uint32 Id = 0;
	if (const FKodWelfareBenefit* B = V.FindKind(FKodWelfareRegistry::Insurance))
	{
		// Insurance exists: insure more people.
		Id = Wf->ChangeBenefit(B->Id, FMath::Min(1000, B->Share + KodWfShareStep), B->Amount) ? B->Id : 0;
	}
	else
	{
		Id = Wf->EnactBenefit(FKodWelfareRegistry::BenefitName(FKodWelfareRegistry::Insurance).ToString(), FKodWelfareRegistry::Insurance,
			KodWfInsuranceShare, KodWfInsuranceAmount);
	}
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::RepealWelfareBenefit(uint32 Benefit)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	const bool bOk = Wf && Wf->RepealBenefit(Benefit);
	WelfareNote = bOk ? LOCTEXT("WfRepealed", "Die Leistung ist aufgehoben; ihr Etat ist frei.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

void SKodAtlasPanel::SetWelfareBudgetOpen(bool bOpen)
{
	bWelfareBudget = bOpen;
	WelfareNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::StepWelfareAllocation(uint8 Area, int32 Sign)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	if (!Wf)
	{
		return false;
	}
	const FKodWelfareView V = Wf->View();
	const FKodWelfareArea* A = V.FindArea(Area);
	if (!A)
	{
		return false;
	}
	// Steps of 5 % of the need (at least 100 000).
	const int64 Step = FMath::Max<int64>(100000, A->Need / 20);
	const bool bOk = Wf->SetAllocation(Area, FMath::Max<int64>(0, A->Allocation + (Sign < 0 ? -Step : Step)));
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::FundWelfareArea(uint8 Area)
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	if (!Wf)
	{
		return false;
	}
	const FKodWelfareView V = Wf->View();
	const FKodWelfareArea* A = V.FindArea(Area);
	const bool bOk = A && Wf->SetAllocation(Area, A->Need);
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::StartWelfareEpidemic()
{
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	const uint32 Region = GetWelfareRegion();
	if (!Wf || Region == 0)
	{
		return 0;
	}
	const FKodWelfareView V = Wf->View();
	const FKodWelfareRegion* R = V.FindRegion(Region);
	const uint32 Id = Wf->StartEpidemic(Region, FString::Printf(TEXT("Grippe %d"), V.Year), 25, 20, R ? FMath::Max<int64>(1, R->People / 10000) : 1);
	WelfareTab = 1;
	WelfareNote = FText::GetEmpty();
	Rebuild();
	return Id;
}

TArray<TPair<FText, FText>> SKodAtlasPanel::GetWelfareDetails() const
{
	TArray<TPair<FText, FText>> Rows;
	FKodWelfareRegistry* Wf = ViewModel.IsValid() ? ViewModel->GetWelfareRegistry() : nullptr;
	if (!Wf)
	{
		return Rows;
	}
	const FKodWelfareView V = Wf->View();
	const FKodWelfareArea* Pensions = V.FindArea(FKodWelfareRegistry::Pensions);
	// Mockup f23: Alphabetisierung, Schulplätze, Lebenserwartung, Krankenhausbetten, Rentenbudget.
	Rows.Add({LOCTEXT("WfDLiteracy", "Alphabetisierung"), KodWfPercent(V.Literacy)});
	Rows.Add({LOCTEXT("WfDSchoolPlaces", "Schulplätze"), FText::AsNumber(V.SchoolPlaces)});
	Rows.Add({LOCTEXT("WfDLife", "Lebenserwartung"), KodWfYears(V.LifeExpectancy)});
	Rows.Add({LOCTEXT("WfDBeds", "Krankenhausbetten"), FText::AsNumber(V.Beds)});
	Rows.Add({LOCTEXT("WfDPensionBudget", "Rentenbudget"), KodWfMoney(Pensions ? Pensions->Allocation : 0)});
	return Rows;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildWelfarePanel()
{
	FKodWelfareRegistry* Wf = ViewModel->GetWelfareRegistry();
	const FKodWelfareView V = Wf->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("WfTitle", "Sozialstaat")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetWelfareOpen(false); })]
		]
	];
	// Tabs (mockup: Bildung, Gesundheit, Renten).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("WfTabEducation", "Bildung"), LOCTEXT("WfTabHealth", "Gesundheit"), LOCTEXT("WfTabPensions", "Renten")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetWelfareTab(Index); }, WelfareTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodWfNote(V.Error, true)];
		return Box;
	}

	// Indicators I–IV (mockup).
	const TSharedRef<SVerticalBox> Ind = SNew(SVerticalBox);
	Ind->AddSlot().AutoHeight()[KodWfBar(LOCTEXT("WfI", "I"), LOCTEXT("WfILiteracy", "Alphabetisierung der Erwachsenen"), V.Literacy)];
	Ind->AddSlot().AutoHeight()[KodWfBar(LOCTEXT("WfII", "II"), LOCTEXT("WfICoverage", "Gesundheitsversorgung"), V.Coverage)];
	Ind->AddSlot().AutoHeight()[KodWfBar(LOCTEXT("WfIII", "III"), LOCTEXT("WfIPension", "Finanzierung der Renten"), V.PensionFunding)];
	Ind->AddSlot().AutoHeight()[KodWfBar(LOCTEXT("WfIV", "IV"), LOCTEXT("WfIBenefits", "Finanzierung der Sozialleistungen"), V.BenefitFunding)];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfIndicators", "Indikatoren"), Ind)];

	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	for (const TPair<FText, FText>& Row : GetWelfareDetails())
	{
		Details->AddSlot().AutoHeight()[KodWfRow(Row.Key, Row.Value)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfDetails", "Details"), Details)];

	const FKodWelfareRegion* Region = V.FindRegion(GetWelfareRegion());
	auto RegionRow = [this, &V, Region](const TSharedRef<SVerticalBox>& Into)
	{
		if (!Region)
		{
			Into->AddSlot().AutoHeight()[KodWfNote(LOCTEXT("WfNoRegion", "Keine Region."))];
			return;
		}
		Into->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodWfRow(LOCTEXT("WfRegion", "Region"), FText::FromString(Region->Name), false, 170.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("WfNextRegion", "Nächste"), [this]() { CycleWelfareRegion(); }, false, V.Regions.Num() > 1)]
		];
		Into->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfPeople", "Einwohner"), FText::AsNumber(Region->People))];
	};
	// A row with a value and two step buttons (− / +).
	auto StepRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, TFunction<void()> Minus, TFunction<void()> Plus, bool bEnabled = true)
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodWfRow(Label, Value, false, 120.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("WfMinus", "−"), MoveTemp(Minus), false, bEnabled)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("WfPlus", "+"), MoveTemp(Plus), false, bEnabled)]
		];
	};
	const FKodWelfareArea* EduArea = V.FindArea(FKodWelfareRegistry::Education);
	const FKodWelfareArea* HealthArea = V.FindArea(FKodWelfareRegistry::Health);
	const FKodWelfareArea* PensionArea = V.FindArea(FKodWelfareRegistry::Pensions);
	const FKodWelfareArea* BenefitArea = V.FindArea(FKodWelfareRegistry::Benefits);
	auto FundingNote = [](const TSharedRef<SVerticalBox>& Into, const FKodWelfareArea* A, const FText& What)
	{
		if (A && A->Cover < 1000)
		{
			Into->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodWfNote(FText::Format(LOCTEXT("WfUnderfunded", "Der Etat für {0} deckt nur {1} des Bedarfs; im nächsten Jahr wirkt nur dieser Anteil."),
				What, KodWfPercent(A->Cover)), true)];
		}
	};

	if (WelfareTab == 0)
	{
		const TSharedRef<SVerticalBox> Edu = SNew(SVerticalBox);
		RegionRow(Edu);
		if (Region)
		{
			Edu->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfChildren", "Kinder im Schulalter"), FText::AsNumber(Region->Children))];
			Edu->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfEnrolment", "Einschulung"), KodWfPercent(Region->Enrolment), Region->Enrolment < 900)];
			Edu->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfSchoolPlacesR", "Schulplätze"), FText::AsNumber(Region->SchoolPlaces))];
			Edu->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfTeachers", "Lehrkräfte (je 30 Schüler)"), FText::AsNumber(Region->Teachers),
				Region->Teachers * 30 < Region->SchoolPlaces)];
			const bool bTraining = V.Mode == 1 || V.PlaceSince.Num() < 2 || V.Year >= V.PlaceSince[1];
			StepRow(Edu, LOCTEXT("WfTraining", "Ausbildungsplätze"), FText::AsNumber(Region->TrainingPlaces),
				[this]() { StepWelfarePlaces(FKodWelfareRegistry::TrainingPlace, -1); }, [this]() { StepWelfarePlaces(FKodWelfareRegistry::TrainingPlace, 1); }, bTraining);
			StepRow(Edu, LOCTEXT("WfUniversity", "Studienplätze"), FText::AsNumber(Region->UniversityPlaces),
				[this]() { StepWelfarePlaces(FKodWelfareRegistry::UniversityPlace, -1); }, [this]() { StepWelfarePlaces(FKodWelfareRegistry::UniversityPlace, 1); });
			Edu->AddSlot().AutoHeight().Padding(2.f, 6.f, 2.f, 1.f)
			[SNew(STextBlock).Text(LOCTEXT("WfLevels", "Bildungsstand der Erwachsenen")).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Brass)];
			for (uint8 Level = 0; Level < 4; ++Level)
			{
				Edu->AddSlot().AutoHeight()[KodWfRow(FKodWelfareRegistry::LevelName(Level),
					FText::Format(LOCTEXT("WfLevelValue", "{0} · Jahrgang heute {1}"), KodWfPercent(Region->Education[Level]), KodWfPercent(Region->Cohort[Level])))];
			}
			Edu->AddSlot().AutoHeight().Padding(2.f, 4.f)[KodWfNote(FText::Format(
				LOCTEXT("WfDelay", "Bildung wirkt verzögert: Der heutige Jahrgang ist ab {0} erwachsen. Jedes Jahr ersetzt ein Jahrgang ein Vierzigstel der Erwachsenen."),
				KodWfYear(V.Year + V.Delay)))];
		}
		FundingNote(Edu, EduArea, FKodWelfareRegistry::AreaName(FKodWelfareRegistry::Education));
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfEducation", "Bildung in der Region"), Edu)];
	}
	else if (WelfareTab == 1)
	{
		const TSharedRef<SVerticalBox> Health = SNew(SVerticalBox);
		RegionRow(Health);
		if (Region)
		{
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfCoverage", "Versorgung"), KodWfPercent(Region->Coverage), Region->Coverage < 500)];
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfBedsR", "Krankenhausbetten"),
				FText::Format(LOCTEXT("WfOfNeed", "{0} von {1}"), FText::AsNumber(Region->Beds), FText::AsNumber(KodWfNeed(Region->People, 5))))];
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfDoctors", "Ärzte"),
				FText::Format(LOCTEXT("WfOfNeed", "{0} von {1}"), FText::AsNumber(Region->Doctors), FText::AsNumber(KodWfNeed(Region->People, 1))))];
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfAccess", "Zugang zur Versorgung"), KodWfPercent(Region->Access))];
			FNumberFormattingOptions One;
			One.MinimumFractionalDigits = 1;
			One.MaximumFractionalDigits = 1;
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfMortality", "Sterblichkeit"),
				FText::Format(LOCTEXT("WfPerMille", "{0} ‰ im Jahr"), FText::AsNumber(Region->Mortality / 10.0, &One)))];
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfLifeR", "Lebenserwartung"), KodWfYears(Region->LifeExpectancy))];
			Health->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfDeaths", "Sterbefälle im Vorjahr"), FText::AsNumber(Region->Deaths))];
			Health->AddSlot().AutoHeight().Padding(2.f, 4.f)[KodWfNote(
				LOCTEXT("WfAggregate", "Sterbefälle sind Gesamtzahlen je Region mit zufälliger Schwankung. Das Modell sagt keinen einzelnen Todesfall voraus."))];
		}
		FundingNote(Health, HealthArea, FKodWelfareRegistry::AreaName(FKodWelfareRegistry::Health));
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfHealth", "Gesundheit in der Region"), Health)];

		const TSharedRef<SVerticalBox> Epi = SNew(SVerticalBox);
		for (const FKodWelfareEpidemic& E : V.Epidemics)
		{
			const FText State = E.bEnded ? FText::Format(LOCTEXT("WfEpiEnded", "{0}–{1}"), KodWfYear(E.Started), KodWfYear(E.Ended))
				: FText::Format(LOCTEXT("WfEpiActive", "seit {0}: {1} erkrankt"), KodWfYear(E.Started), FText::AsNumber(E.Infected));
			Epi->AddSlot().AutoHeight()[KodWfRow(FText::Format(LOCTEXT("WfEpiName", "{0} ({1})"), FText::FromString(E.Name), FText::FromString(V.RegionName(E.Region))),
				FText::Format(LOCTEXT("WfEpiValue", "{0} · {1} Tote"), State, FText::AsNumber(E.Deaths)), !E.bEnded, 200.f)];
		}
		if (V.Epidemics.Num() == 0)
		{
			Epi->AddSlot().AutoHeight()[KodWfNote(LOCTEXT("WfNoEpidemic", "Keine Epidemie."))];
		}
		if (V.Mode == 1)
		{
			Epi->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(LOCTEXT("WfStartEpidemic", "Epidemie auslösen (Sandbox)"), [this]() { StartWelfareEpidemic(); })];
		}
		else
		{
			Epi->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodWfNote(LOCTEXT("WfEpiRealism", "Epidemien brechen zufällig aus, bei guter Versorgung seltener. Versorgung bremst die Ausbreitung und senkt die Sterblichkeit."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfEpidemics", "Epidemien"), Epi)];
	}
	else
	{
		const TSharedRef<SVerticalBox> Pen = SNew(SVerticalBox);
		const bool bPensionEpoch = V.Mode == 1 || V.Year >= V.PensionSince;
		StepRow(Pen, LOCTEXT("WfPensionAge", "Rentenalter"), FText::Format(LOCTEXT("WfAge", "{0} Jahre"), FText::AsNumber(V.PensionAge)),
			[this]() { StepWelfarePensionAge(-1); }, [this]() { StepWelfarePensionAge(1); }, bPensionEpoch);
		StepRow(Pen, LOCTEXT("WfPensionAmount", "Rente je Rentner und Jahr"), FText::AsNumber(V.PensionAmount),
			[this]() { RaiseWelfarePension(-static_cast<int32>(KodWfPensionStep)); }, [this]() { RaiseWelfarePension(static_cast<int32>(KodWfPensionStep)); }, bPensionEpoch);
		Pen->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfRetirees", "Rentner"), FText::AsNumber(V.Retirees))];
		if (PensionArea)
		{
			Pen->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfPensionNeed", "Bedarf / Etat"),
				FText::Format(LOCTEXT("WfNeedAlloc", "{0} / {1}"), KodWfMoney(PensionArea->Need), KodWfMoney(PensionArea->Allocation)))];
		}
		if (!bPensionEpoch)
		{
			Pen->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodWfNote(FText::Format(LOCTEXT("WfPensionEpoch", "Eine staatliche Rente gibt es im Realismus erst ab {0}."), KodWfYear(V.PensionSince)))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfPension", "Rente"), Pen)];

		const TSharedRef<SVerticalBox> Ben = SNew(SVerticalBox);
		for (const FKodWelfareBenefit& B : V.Benefits)
		{
			Ben->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodWfRow(FText::FromString(B.Name), KodWfMoney(B.Cost), B.Funded < 1000, 120.f)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("WfRepeal", "aufheben"), [this, Id = B.Id]() { RepealWelfareBenefit(Id); })]
			];
			Ben->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 3.f)[KodWfNote(FText::Format(LOCTEXT("WfBenefitLine", "{0} · {1} Empfänger · {2} je Jahr · bezahlt {3}"),
				FKodWelfareRegistry::BenefitName(B.Kind), FText::AsNumber(B.Recipients), FText::AsNumber(B.Amount), KodWfPercent(B.Funded)), B.Funded < 1000)];
		}
		if (V.Benefits.Num() == 0)
		{
			Ben->AddSlot().AutoHeight()[KodWfNote(LOCTEXT("WfNoBenefit", "Keine Sozialleistung."))];
		}
		if (BenefitArea)
		{
			Ben->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfBenefitNeed", "Bedarf / Etat"),
				FText::Format(LOCTEXT("WfNeedAlloc", "{0} / {1}"), KodWfMoney(BenefitArea->Need), KodWfMoney(BenefitArea->Allocation)))];
		}
		Ben->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodWfNote(LOCTEXT("WfFundingRule", "Leistungen benötigen Finanzierung: Neue oder höhere Leistungen gibt es nur, wenn der Etat alle Zusagen deckt."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfBenefits", "Sozialleistungen"), Ben)];
	}

	// Actions (mockup: Schulen, Gesundheit, Renten, Versicherung).
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("WfActSchools", "Schulen"), [this]() { BuildWelfareSchools(); }, false, true,
		LOCTEXT("WfActSchoolsTip", "10.000 Schulplätze und 334 Lehrkräfte mehr in der Region"))];
	Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("WfActHealth", "Gesundheit"), [this]() { BuildWelfareHealth(); }, false, true,
		LOCTEXT("WfActHealthTip", "1.000 Krankenhausbetten und 200 Ärzte mehr in der Region"))];
	Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("WfActPensions", "Renten"), [this]() { RaiseWelfarePension(static_cast<int32>(KodWfPensionStep)); }, false, true,
		LOCTEXT("WfActPensionsTip", "Rente je Rentner um 5 erhöhen (braucht Finanzierung)"))];
	Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("WfActInsurance", "Versicherung"), [this]() { EnactWelfareInsurance(); }, false, true,
		LOCTEXT("WfActInsuranceTip", "Krankenversicherung einführen oder 10 % mehr Menschen versichern (braucht Finanzierung)"))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfActions", "Aktionen"), Actions)];

	// Social budget (opened by "Sozialbudget ändern").
	if (bWelfareBudget)
	{
		const TSharedRef<SVerticalBox> Budget = SNew(SVerticalBox);
		Budget->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfTreasury", "Sozialkasse"), KodWfMoney(V.Treasury))];
		Budget->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfRevenue", "Einnahmen je Jahr"), KodWfMoney(V.Revenue))];
		int64 Total = 0;
		for (const FKodWelfareArea& A : V.Areas)
		{
			Total += A.Allocation;
			Budget->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
				[KodWfRow(FKodWelfareRegistry::AreaName(A.Area), FText::Format(LOCTEXT("WfAllocOfNeed", "{0} / {1}"), KodWfMoney(A.Allocation), KodWfMoney(A.Need)), A.Cover < 1000, 110.f)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("WfMinus", "−"), [this, Area = A.Area]() { StepWelfareAllocation(Area, -1); })]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("WfPlus", "+"), [this, Area = A.Area]() { StepWelfareAllocation(Area, 1); })]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)
				[MakeButton(LOCTEXT("WfFund", "= Bedarf"), [this, Area = A.Area]() { FundWelfareArea(Area); }, false, A.Allocation != A.Need,
					LOCTEXT("WfFundTip", "Etat auf den Bedarf des nächsten Jahres setzen"))]
			];
		}
		Budget->AddSlot().AutoHeight()[KodWfRow(LOCTEXT("WfTotal", "Etats zusammen"), KodWfMoney(Total), Total > V.Revenue + V.Treasury)];
		Budget->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodWfNote(LOCTEXT("WfBudgetNote",
			"Jedes Jahr fließen die Einnahmen in die Sozialkasse; jeder Bereich erhält seinen Bedarf bis zur Höhe seines Etats. Reicht die Kasse nicht, wird anteilig gekürzt."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("WfBudget", "Sozialbudget"), Budget)];
	}

	const FText Message = !WelfareNote.IsEmpty() ? WelfareNote : Wf->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodWfNote(Message, WelfareNote.IsEmpty())];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodWfNote(LOCTEXT("WfInconsistent", "Die Sozialdaten sind widersprüchlich."), true)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("WfBudgetBtn", "Sozialbudget ändern"), [this]() { SetWelfareBudgetOpen(!bWelfareBudget); }, bWelfareBudget, true,
		LOCTEXT("WfBudgetTip", "Etats für Bildung, Gesundheit, Renten und Sozialleistungen"))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
