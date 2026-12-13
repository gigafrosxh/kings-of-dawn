// F-13 (#23): justice and security panel of the atlas (mockup f13): courts
// with indicators, details and case load; fundamental rights, rules and their
// constitutional review (Rechtsmittel); police and crime; and reforms
// ("Reform vorlegen"). Every rule lives in kod-justice (FKodJusticeRegistry);
// this file only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodJusticeRegistry.h"
#include "KodStyle.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	/** Width of an indicator bar. */
	constexpr float KodJuBarWidth = 220.f;
	/** Indicator bar colour (mockup: muted green). */
	const FLinearColor KodJuBarColor(0.42f, 0.52f, 0.30f, 1.f);

	FText KodJuYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	FText KodJuPercent(int64 Permille)
	{
		return FText::Format(LOCTEXT("JuPct", "{0} %"), FText::AsNumber(FMath::RoundToInt(static_cast<double>(Permille) / 10.0)));
	}

	TSharedRef<STextBlock> KodJuNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodJuRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(160.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	/** Indicator row: roman numeral, bar, label and value. */
	TSharedRef<SWidget> KodJuBar(const FText& Numeral, const FText& Label, int32 Permille)
	{
		const float Fill = FMath::Max(1.f, KodJuBarWidth * FMath::Clamp(Permille, 0, 1000) / 1000.f);
		return SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(28.f)[SNew(STextBlock).Text(Numeral).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[
					SNew(SBox).WidthOverride(KodJuBarWidth).HeightOverride(12.f)
					[
						SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(0.f).HAlign(HAlign_Left)
						[SNew(SBox).WidthOverride(Fill)[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodJuBarColor)]]
					]
				]
				+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).VAlign(VAlign_Center)
				[SNew(STextBlock).Text(KodJuPercent(Permille)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)]
			]
			+ SVerticalBox::Slot().AutoHeight().Padding(28.f, 1.f, 0.f, 4.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)];
	}

	FText KodJuDays(const FKodJusticeView& V)
	{
		return V.bHasDays ? FText::Format(LOCTEXT("JuDaysVal", "{0} Tage"), FText::AsNumber(V.Days))
			: LOCTEXT("JuNoCapacity", "kein Gericht entscheidet");
	}

	/** Offences per 100 000 inhabitants. */
	int64 KodJuPer100k(int64 Count, int64 People)
	{
		return People > 0 ? Count * 100000 / People : 0;
	}
}

void SKodAtlasPanel::SetJusticeOpen(bool bOpen)
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	CloseAllPanels();
	bJustice = bOpen && Ju && Ju->IsValid();
	JusticeNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetJusticeTab(uint8 Tab)
{
	JusticeTab = FMath::Min<uint8>(Tab, 2);
	JusticeNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetJusticeCourt() const
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	if (!Ju)
	{
		return 0;
	}
	const FKodJusticeView V = Ju->View();
	if (V.FindCourt(JusticeCourt))
	{
		return JusticeCourt;
	}
	return V.Courts.Num() > 0 ? V.Courts[0].Id : 0;
}

void SKodAtlasPanel::SelectJusticeCourt(uint32 Court)
{
	JusticeCourt = Court;
	JusticeNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::StepJusticeJudges(int32 Percent)
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	const FKodJusticeView V = Ju ? Ju->View() : FKodJusticeView();
	const FKodCourt* C = V.FindCourt(GetJusticeCourt());
	if (!Ju || !C)
	{
		return false;
	}
	const int32 Step = FMath::Max(1, C->Judges * FMath::Abs(Percent) / 100);
	const int32 Judges = FMath::Max(0, C->Judges + (Percent < 0 ? -Step : Step));
	const bool bOk = Ju->SetJudges(C->Id, Judges);
	JusticeNote = bOk ? FText::Format(LOCTEXT("JuJudgesSet", "{0}: {1} Richter, {2} Fälle im Jahr."), FText::FromString(C->Name), FText::AsNumber(Judges),
		FText::AsNumber(Ju->View().FindCourt(C->Id) ? Ju->View().FindCourt(C->Id)->Capacity : 0)) : Ju->GetMessage();
	Rebuild();
	return bOk;
}

void SKodAtlasPanel::SelectJusticeRight(uint8 Right)
{
	JusticeRight = FMath::Min<uint8>(Right, FKodJusticeRegistry::RightCount - 1);
	JusticeNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::CycleJusticeRight()
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	if (!Ju)
	{
		return false;
	}
	const uint8 Next = static_cast<uint8>((Ju->View().RightStatus(JusticeRight) + 1) % 3);
	const bool bOk = Ju->SetRight(JusticeRight, Next);
	JusticeNote = bOk ? FText::Format(LOCTEXT("JuRightSet", "{0} ist jetzt {1}."), FKodJusticeRegistry::RightName(JusticeRight), FKodJusticeRegistry::StatusName(Next))
		: Ju->GetMessage();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::GetJusticeRule() const
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	if (!Ju)
	{
		return 0;
	}
	const FKodJusticeView V = Ju->View();
	if (V.FindRule(JusticeRule))
	{
		return JusticeRule;
	}
	const FKodJusticeRule* Conflict = V.Rules.FindByPredicate([](const FKodJusticeRule& R) { return R.Violations.Num() > 0; });
	return Conflict ? Conflict->Id : (V.Rules.Num() > 0 ? V.Rules[0].Id : 0);
}

void SKodAtlasPanel::SelectJusticeRule(uint32 Rule)
{
	JusticeRule = Rule;
	JusticeNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::OpenJusticeRemedies()
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	const FKodJusticeView V = Ju ? Ju->View() : FKodJusticeView();
	const FKodJusticeRule* Conflict = V.Rules.FindByPredicate([](const FKodJusticeRule& R) { return R.Violations.Num() > 0; });
	JusticeRule = Conflict ? Conflict->Id : GetJusticeRule();
	JusticeTab = 1;
	JusticeNote = Conflict ? FText::Format(LOCTEXT("JuRemedyHint", "{0} verstößt gegen {1}: Rechtsmittel beim Verfassungsgericht einlegen."),
		FText::FromString(Conflict->Name), FKodJusticeRegistry::RightList(Conflict->Violations))
		: LOCTEXT("JuNoConflict", "Keine Norm verstößt gegen ein garantiertes Grundrecht.");
	Rebuild();
}

bool SKodAtlasPanel::ChallengeJusticeRule()
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	const uint32 Rule = GetJusticeRule();
	if (!Ju || Rule == 0)
	{
		return false;
	}
	const uint32 Case = Ju->Challenge(Rule);
	const FKodJusticeView V = Ju->View();
	const FKodJusticeCase* C = V.CaseOf(Rule);
	const FKodJusticeRule* R = V.FindRule(Rule);
	if (Case != 0 && C && R)
	{
		JusticeNote = C->Verdict == FKodJusticeRegistry::Pending
			? LOCTEXT("JuFiledPending", "Rechtsmittel eingelegt. Dem Verfassungsgericht fehlt in diesem Jahr die Kapazität; es entscheidet, sobald es kann.")
			: FText::Format(LOCTEXT("JuDecided", "Das Verfassungsgericht hat entschieden: {0} ist {1}."), FText::FromString(R->Name),
				FKodJusticeRegistry::VerdictName(C->Verdict));
	}
	else
	{
		JusticeNote = Ju->GetMessage();
	}
	Rebuild();
	return Case != 0;
}

bool SKodAtlasPanel::RepealJusticeRule()
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	const uint32 Rule = GetJusticeRule();
	const bool bOk = Ju && Rule != 0 && Ju->RepealRule(Rule);
	JusticeNote = bOk ? LOCTEXT("JuRepealed", "Die Norm ist aufgehoben.") : Ju ? Ju->GetMessage() : FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::EnactJusticeRule()
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	if (!Ju)
	{
		return 0;
	}
	const FKodJusticeView V = Ju->View();
	FString Name = FString::Printf(TEXT("Verordnung über %s"), *FKodJusticeRegistry::RightName(JusticeRight).ToString());
	for (int32 N = 2; V.Rules.ContainsByPredicate([&Name](const FKodJusticeRule& R) { return R.Name == Name; }); ++N)
	{
		Name = FString::Printf(TEXT("Verordnung über %s (%d)"), *FKodJusticeRegistry::RightName(JusticeRight).ToString(), N);
	}
	const uint32 Id = Ju->EnactRule(Name, {JusticeRight});
	if (Id != 0)
	{
		JusticeRule = Id;
		const FKodJusticeRule* R = Ju->View().FindRule(Id);
		JusticeNote = R && R->Violations.Num() > 0
			? FText::Format(LOCTEXT("JuEnactedConflict", "{0} erlassen. Sie schränkt ein garantiertes Recht ein und kann angefochten werden."), FText::FromString(Name))
			: FText::Format(LOCTEXT("JuEnacted", "{0} erlassen."), FText::FromString(Name));
	}
	else
	{
		JusticeNote = Ju->GetMessage();
	}
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::StepJusticeOfficers(int32 Percent)
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	const FKodJusticeView V = Ju ? Ju->View() : FKodJusticeView();
	if (!Ju || V.Agencies.Num() == 0)
	{
		JusticeNote = LOCTEXT("JuNoAgency", "Es gibt keine Polizeibehörde.");
		Rebuild();
		return false;
	}
	const FKodPoliceAgency& A = V.Agencies[0];
	const int64 Step = FMath::Max<int64>(1, A.Officers * FMath::Abs(Percent) / 100);
	const int64 Officers = FMath::Max<int64>(0, A.Officers + (Percent < 0 ? -Step : Step));
	const bool bOk = Ju->SetOfficers(A.Id, Officers);
	JusticeNote = bOk ? FText::Format(LOCTEXT("JuOfficersSet", "{0}: {1} Beamte, Aufklärungsquote {2}."), FText::FromString(A.Name), FText::AsNumber(Officers),
		KodJuPercent(Ju->View().Clearance)) : Ju->GetMessage();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepJusticeAppealRate(int32 DeltaPermille)
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	if (!Ju)
	{
		return false;
	}
	const int32 Rate = Ju->View().AppealRate + DeltaPermille;
	const bool bOk = Ju->SetAppealRate(Rate);
	JusticeNote = bOk ? FText::Format(LOCTEXT("JuAppealSet", "Berufungsquote: {0} der erstinstanzlichen Entscheidungen."), KodJuPercent(Rate)) : Ju->GetMessage();
	Rebuild();
	return bOk;
}

void SKodAtlasPanel::SetJusticeReform(bool bOpen)
{
	bJusticeReform = bOpen;
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetJusticeDetails() const
{
	FKodJusticeRegistry* Ju = ViewModel.IsValid() ? ViewModel->GetJusticeRegistry() : nullptr;
	const FKodJusticeView V = Ju ? Ju->View() : FKodJusticeView();
	return {
		FText::AsNumber(V.Houses()),
		FText::AsNumber(V.Pending),
		KodJuDays(V),
		FText::AsNumber(V.Officers),
		KodJuPercent(V.RuleOfLaw),
	};
}

TSharedRef<SWidget> SKodAtlasPanel::BuildJusticePanel()
{
	FKodJusticeRegistry* Ju = ViewModel->GetJusticeRegistry();
	const FKodJusticeView V = Ju->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("JuTitle", "Justiz & Sicherheit")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetJusticeOpen(false); })]
		]
	];
	// Tabs (mockup: Gerichte, Grundrechte, Polizei).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("JuTabCourts", "Gerichte"), LOCTEXT("JuTabRights", "Grundrechte"), LOCTEXT("JuTabPolice", "Polizei")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetJusticeTab(Index); }, JusticeTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodJuNote(V.Error, true)];
		return Box;
	}

	if (JusticeTab == 0)
	{
		// Indicators I–IV (mockup); the rule of law is their mean.
		const TSharedRef<SVerticalBox> Ind = SNew(SVerticalBox);
		Ind->AddSlot().AutoHeight()[KodJuBar(LOCTEXT("JuI", "I"), LOCTEXT("JuIRights", "Grundrechte in Kraft"), V.RightsScore)];
		Ind->AddSlot().AutoHeight()[KodJuBar(LOCTEXT("JuII", "II"), LOCTEXT("JuINorms", "Normen ohne Verfassungskonflikt"), V.NormsScore)];
		Ind->AddSlot().AutoHeight()[KodJuBar(LOCTEXT("JuIII", "III"), LOCTEXT("JuISpeed", "Verfahrensdauer (bis 90 Tage voll)"), V.SpeedScore)];
		Ind->AddSlot().AutoHeight()[KodJuBar(LOCTEXT("JuIV", "IV"), LOCTEXT("JuIClearance", "Aufklärungsquote (höchstens 80 %)"), V.ClearanceScore)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuIndicators", "Indikatoren"), Ind)];

		// Details (mockup: Gerichte, Offene Fälle, Durchschnittsdauer, Polizeikräfte, Rechtsstaat).
		const TArray<FText> D = GetJusticeDetails();
		const FText Labels[] = {LOCTEXT("JuDCourts", "Gerichte"), LOCTEXT("JuDPending", "Offene Fälle"), LOCTEXT("JuDDays", "Durchschnittsdauer"),
			LOCTEXT("JuDPolice", "Polizeikräfte"), LOCTEXT("JuDRule", "Rechtsstaat")};
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (int32 I = 0; I < D.Num() && I < 5; ++I)
		{
			Details->AddSlot().AutoHeight()[KodJuRow(Labels[I], D[I], (I == 2 && V.SpeedScore < 500) || (I == 4 && V.RuleOfLaw < 500))];
		}
		if (V.Unheard > 0)
		{
			Details->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuDUnheard", "Ohne zuständiges Gericht"), FText::AsNumber(V.Unheard), true)];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuDetails", "Details"), Details)];

		// Case load (Fallbestand) per court level.
		const TSharedRef<SVerticalBox> Load = SNew(SVerticalBox);
		const uint32 SelectedId = GetJusticeCourt();
		for (const FKodCourt& C : V.Courts)
		{
			const bool bOver = C.Level != FKodJusticeRegistry::Constitutional && C.Capacity < C.Pending();
			Load->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(FText::FromString(C.Name), [this, Id = C.Id]() { SelectJusticeCourt(Id); }, C.Id == SelectedId)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
				[SNew(SBox).WidthOverride(120.f).HAlign(HAlign_Right)
					[SNew(STextBlock).Text(FText::Format(LOCTEXT("JuCourtOpen", "{0} offen"), FText::AsNumber(C.Level == FKodJusticeRegistry::Constitutional
						? V.Cases.FilterByPredicate([&C](const FKodJusticeCase& K) { return K.Court == C.Id && K.Verdict == FKodJusticeRegistry::Pending; }).Num()
						: C.Pending()))).Font(KodStyle::Font(10)).ColorAndOpacity(bOver ? KodStyle::Warning : KodStyle::TextDim)]]
			];
		}
		if (const FKodCourt* C = V.FindCourt(SelectedId))
		{
			Load->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 0.f)[KodJuRow(LOCTEXT("JuLevel", "Instanz"), FKodJusticeRegistry::LevelName(C->Level))];
			Load->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuHouses", "Gerichtsorte"), FText::AsNumber(C->Houses))];
			Load->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[KodJuRow(LOCTEXT("JuJudges", "Richter"), FText::AsNumber(C->Judges), C->Judges == 0, 120.f)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("JuMinus10", "−10 %"), [this]() { StepJusticeJudges(-10); }, false, C->Judges > 0)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("JuPlus10", "+10 %"), [this]() { StepJusticeJudges(10); })]
			];
			Load->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuCapacity", "Kapazität"), FText::Format(LOCTEXT("JuCapacityVal", "{0} Fälle im Jahr"), FText::AsNumber(C->Capacity)), C->Capacity == 0)];
			if (C->Level == FKodJusticeRegistry::Constitutional)
			{
				Load->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuUsed", "Entscheidungen dieses Jahr"), FText::AsNumber(C->Used))];
			}
			else
			{
				Load->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuFiled", "Eingänge (Straf / Zivil)"), FText::Format(LOCTEXT("JuPair", "{0} / {1}"), FText::AsNumber(C->FiledCriminal), FText::AsNumber(C->FiledCivil)))];
				Load->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuDecidedRow", "Erledigt (Straf / Zivil)"), FText::Format(LOCTEXT("JuPair", "{0} / {1}"), FText::AsNumber(C->DecidedCriminal), FText::AsNumber(C->DecidedCivil)))];
				Load->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuPendingRow", "Offen (Straf / Zivil)"), FText::Format(LOCTEXT("JuPair", "{0} / {1}"), FText::AsNumber(C->PendingCriminal), FText::AsNumber(C->PendingCivil)), C->Capacity < C->Pending())];
			}
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuCaseLoad", "Fallbestand"), Load)];

		// Actions (mockup: Rechtsmittel, Grundrechte, Polizeibudget).
		const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("JuRemedies", "Rechtsmittel"), [this]() { OpenJusticeRemedies(); }, false, true,
			LOCTEXT("JuRemediesTip", "Zeigt die erste Norm, die gegen ein garantiertes Grundrecht verstößt, zur Anfechtung beim Verfassungsgericht"))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("JuRightsBtn", "Grundrechte"), [this]() { SetJusticeTab(1); })];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("JuBudget", "Polizeibudget"), [this]() { SetJusticeTab(2); })];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuActions", "Aktionen"), Actions)];
	}
	else if (JusticeTab == 1)
	{
		// Status of the fundamental rights.
		const TSharedRef<SVerticalBox> Rights = SNew(SVerticalBox);
		for (const FKodRight& R : V.Rights)
		{
			Rights->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(FKodJusticeRegistry::RightName(R.Kind), [this, K = R.Kind]() { SelectJusticeRight(K); }, R.Kind == JusticeRight)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
				[SNew(SBox).WidthOverride(100.f).HAlign(HAlign_Right)[SNew(STextBlock).Text(FKodJusticeRegistry::StatusName(R.Status)).Font(KodStyle::Font(10, true))
					.ColorAndOpacity(R.Status == FKodJusticeRegistry::Suspended ? KodStyle::Warning : R.Status == FKodJusticeRegistry::Guaranteed ? KodStyle::Text : KodStyle::TextDim)]]
			];
		}
		Rights->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(LOCTEXT("JuCycleRight", "Status ändern"), [this]() { CycleJusticeRight(); }, false, true,
			LOCTEXT("JuCycleRightTip", "garantiert → einschränkbar → ausgesetzt; garantierte Rechte darf keine Norm einschränken"))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuRightsStatus", "Grundrechtsstatus"), Rights)];

		// Rules and their conformity with the constitution.
		const TSharedRef<SVerticalBox> Rules = SNew(SVerticalBox);
		const uint32 RuleId = GetJusticeRule();
		for (const FKodJusticeRule& R : V.Rules)
		{
			const bool bConflict = R.Violations.Num() > 0;
			Rules->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(FText::FromString(R.Name), [this, Id = R.Id]() { SelectJusticeRule(Id); }, R.Id == RuleId)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
				[SNew(SBox).WidthOverride(130.f).HAlign(HAlign_Right)[SNew(STextBlock).Text(bConflict ? LOCTEXT("JuConflict", "Verfassungskonflikt")
					: FKodJusticeRegistry::RuleStatusName(R.Status)).Font(KodStyle::Font(10)).ColorAndOpacity(bConflict ? KodStyle::Warning : KodStyle::TextDim)]]
			];
		}
		if (V.Rules.Num() == 0)
		{
			Rules->AddSlot().AutoHeight()[KodJuNote(LOCTEXT("JuNoRules", "Keine Norm schränkt Grundrechte ein."))];
		}
		if (const FKodJusticeRule* R = V.FindRule(RuleId))
		{
			Rules->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 0.f)[KodJuRow(LOCTEXT("JuEnactedRow", "Erlassen"), KodJuYear(R->Enacted))];
			Rules->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuRestricts", "Schränkt ein"), FKodJusticeRegistry::RightList(R->Restricts))];
			Rules->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuRuleStatus", "Status"), R->bEnded
				? FText::Format(LOCTEXT("JuEndedVal", "{0} ({1})"), FKodJusticeRegistry::RuleStatusName(R->Status), KodJuYear(R->Ended))
				: FKodJusticeRegistry::RuleStatusName(R->Status))];
			Rules->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuViolates", "Verstößt gegen"), FKodJusticeRegistry::RightList(R->Violations), R->Violations.Num() > 0)];
			if (const FKodJusticeCase* C = V.CaseOf(R->Id))
			{
				Rules->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuCase", "Verfahren"), C->bDecided
					? FText::Format(LOCTEXT("JuCaseDecided", "{0} ({1})"), FKodJusticeRegistry::VerdictName(C->Verdict), KodJuYear(C->Decided))
					: FText::Format(LOCTEXT("JuCasePending", "anhängig seit {0}"), KodJuYear(C->Filed)), C->Verdict == FKodJusticeRegistry::Pending)];
			}
			const bool bInForce = R->Status == FKodJusticeRegistry::InForce;
			const TSharedRef<SUniformGridPanel> Act = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			Act->AddSlot(0, 0)[MakeButton(LOCTEXT("JuChallenge", "Rechtsmittel einlegen"), [this]() { ChallengeJusticeRule(); }, false,
				bInForce && V.ConstitutionalCourt != 0, V.ConstitutionalCourt != 0
					? LOCTEXT("JuChallengeTip", "Verfassungsbeschwerde: das Verfassungsgericht prüft die Norm, sobald es Kapazität hat")
					: LOCTEXT("JuChallengeNoCourt", "Es gibt kein Verfassungsgericht"))];
			Act->AddSlot(1, 0)[MakeButton(LOCTEXT("JuRepeal", "Norm aufheben"), [this]() { RepealJusticeRule(); }, false, bInForce)];
			Rules->AddSlot().AutoHeight().Padding(0.f, 3.f)[Act];
			if (V.ConstitutionalCourt == 0)
			{
				Rules->AddSlot().AutoHeight()[KodJuNote(LOCTEXT("JuNoReview", "Ohne Verfassungsgericht kann keine Norm angefochten werden (Realismus: ab 1920)."), true)];
			}
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuNorms", "Normenkontrolle"), Rules)];

		if (V.Decisions.Num() > 0)
		{
			const TSharedRef<SVerticalBox> Dec = SNew(SVerticalBox);
			for (int32 I = V.Decisions.Num() - 1; I >= FMath::Max(0, V.Decisions.Num() - 5); --I)
			{
				const FKodLegalDecision& D = V.Decisions[I];
				const FKodJusticeRule* R = V.FindRule(D.Rule);
				Dec->AddSlot().AutoHeight()[KodJuRow(FText::Format(LOCTEXT("JuDecLabel", "{0} · {1}"), KodJuYear(D.Year), R ? FText::FromString(R->Name) : FText::AsNumber(D.Rule)),
					FKodJusticeRegistry::VerdictName(D.Verdict), false, 180.f)];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuDecisions", "Entscheidungen"), Dec)];
		}
	}
	else
	{
		// Police.
		const TSharedRef<SVerticalBox> Police = SNew(SVerticalBox);
		for (const FKodPoliceAgency& A : V.Agencies)
		{
			Police->AddSlot().AutoHeight()[KodJuRow(FText::FromString(A.Name), FText::Format(LOCTEXT("JuOfficersVal", "{0} Beamte"), FText::AsNumber(A.Officers)))];
		}
		if (V.Agencies.Num() == 0)
		{
			Police->AddSlot().AutoHeight()[KodJuNote(LOCTEXT("JuNoAgency", "Es gibt keine Polizeibehörde."), true)];
		}
		Police->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuPer100k", "Beamte je 100.000"), FText::AsNumber(KodJuPer100k(V.Officers, V.People)))];
		Police->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuClearance", "Aufklärungsquote"), KodJuPercent(V.Clearance))];
		const TSharedRef<SUniformGridPanel> Budget = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Budget->AddSlot(0, 0)[MakeButton(LOCTEXT("JuBudgetMinus", "Polizeibudget −10 %"), [this]() { StepJusticeOfficers(-10); }, false, V.Officers > 0)];
		Budget->AddSlot(1, 0)[MakeButton(LOCTEXT("JuBudgetPlus", "Polizeibudget +10 %"), [this]() { StepJusticeOfficers(10); }, false, V.Agencies.Num() > 0)];
		Police->AddSlot().AutoHeight().Padding(0.f, 3.f)[Budget];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuPolice", "Polizei"), Police)];

		// Crime as an aggregate of social and legal factors.
		const TSharedRef<SVerticalBox> Crime = SNew(SVerticalBox);
		if (V.bHasLast)
		{
			Crime->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuOffences", "Straftaten"), FText::Format(LOCTEXT("JuOffencesVal", "{0} ({1} je 100.000)"),
				FText::AsNumber(V.Last.Offences), FText::AsNumber(KodJuPer100k(V.Last.Offences, V.People))))];
			Crime->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuSolved", "Aufgeklärt und angeklagt"), FText::AsNumber(V.Last.Solved))];
			Crime->AddSlot().AutoHeight()[KodJuRow(LOCTEXT("JuAppealed", "Berufungen"), FText::AsNumber(V.Last.Appealed))];
		}
		for (const FKodJusticeGroup& G : V.Groups)
		{
			Crime->AddSlot().AutoHeight().Padding(0.f, 3.f, 0.f, 0.f)[KodJuRow(FText::FromString(G.Name), FText::Format(LOCTEXT("JuGroupVal", "{0} je 100.000"),
				FText::AsNumber(KodJuPer100k(G.Offences, G.People))))];
			Crime->AddSlot().AutoHeight()[KodJuNote(FText::Format(LOCTEXT("JuGroupFactors", "Arbeitslosigkeit {0} · Armut {1} · junge Erwachsene {2} · Stadt {3}"),
				KodJuPercent(G.Unemployment), KodJuPercent(G.Poverty), KodJuPercent(G.Youth), KodJuPercent(G.Urban)))];
		}
		Crime->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 0.f)[KodJuNote(LOCTEXT("JuCrimeNote",
			"Kriminalität folgt nur sozialen Faktoren (Arbeitslosigkeit, Armut, Anteil junger Erwachsener, Verstädterung) und rechtlichen Faktoren (Aufklärungsquote, Rechtsstaat). Kultur und Religion fließen nicht ein."))];
		Box->AddSlot().AutoHeight()[Section(V.bHasLast ? FText::Format(LOCTEXT("JuCrimeTitle", "Kriminalität · {0}"), KodJuYear(V.Last.Year)) : LOCTEXT("JuCrimeTitleNone", "Kriminalität"), Crime)];
	}

	// Reform ("Reform vorlegen"): judges, appeal rate, a new rule.
	if (bJusticeReform)
	{
		const FKodCourt* C = V.FindCourt(GetJusticeCourt());
		const TSharedRef<SVerticalBox> Reform = SNew(SVerticalBox);
		Reform->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f)[KodJuRow(C ? FText::Format(LOCTEXT("JuReformJudges", "Richter · {0}"), FText::FromString(C->Name)) : LOCTEXT("JuReformNoCourt", "Richter"),
				C ? FText::AsNumber(C->Judges) : LOCTEXT("JuNone", "–"), false, 80.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("JuMinus10", "−10 %"), [this]() { StepJusticeJudges(-10); }, false, C && C->Judges > 0)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("JuPlus10", "+10 %"), [this]() { StepJusticeJudges(10); }, false, C != nullptr)]
		];
		Reform->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f)[KodJuRow(LOCTEXT("JuAppealRate", "Berufungsquote"), KodJuPercent(V.AppealRate), false, 80.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("JuMinus1", "−1 %"), [this]() { StepJusticeAppealRate(-10); }, false, V.AppealRate > 0)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("JuPlus1", "+1 %"), [this]() { StepJusticeAppealRate(10); }, false,
				V.AppealRate < FKodJusticeRegistry::MaxAppealRate)]
		];
		Reform->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(FText::Format(LOCTEXT("JuEnact", "Norm erlassen: schränkt {0} ein"), FKodJusticeRegistry::RightName(JusticeRight)),
			[this]() { EnactJusticeRule(); }, false, true, LOCTEXT("JuEnactTip", "Recht unter Grundrechte wählen"))];
		Reform->AddSlot().AutoHeight().Padding(2.f)[KodJuNote(LOCTEXT("JuReformNote",
			"Richter wirken auf die Kapazität des laufenden Jahres beim Verfassungsgericht und auf den nächsten Jahresschritt der übrigen Gerichte."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("JuReform", "Reform"), Reform)];
	}

	const FText Message = !JusticeNote.IsEmpty() ? JusticeNote : Ju->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodJuNote(Message)];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodJuNote(LOCTEXT("JuInconsistent", "Die Justizdaten sind widersprüchlich."), true)];
	}
	// Footer (mockup: Reform vorlegen).
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("JuReformBtn", "Reform vorlegen"), [this]() { SetJusticeReform(!bJusticeReform); }, bJusticeReform, true,
		LOCTEXT("JuReformTip", "Richter, Berufungsquote und neue Normen"))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
