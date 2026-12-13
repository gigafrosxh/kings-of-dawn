// F-24 (#34): public opinion panel of the atlas (mockup f24): tabs Stimmung,
// Medien and Unruhen with indicators, details (Zufriedenheit, Gewerkschaften,
// Unternehmer, Streikrisiko, Pressefreiheit), interest groups with their
// opinion vector and the explanation of the last change, demands, media and
// press freedom, protests and strikes with their causes; actions "Gruppen",
// "Forderungen", "Zeitungen", "Ereignisse" and "Dialog eröffnen". Every rule
// lives in kod-opinion (FKodOpinionRegistry); this file only presents and
// forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodOpinionRegistry.h"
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
	constexpr float KodOpBarWidth = 220.f;
	/** Indicator bar colour (mockup: muted green). */
	const FLinearColor KodOpBarColor(0.42f, 0.52f, 0.30f, 1.f);
	/** "Zeitungen": reach of a new newspaper (‰). */
	constexpr int32 KodOpPaperReach = 150;
	/** Chronicle lines shown by "Ereignisse". */
	constexpr int32 KodOpNotes = 12;

	FText KodOpPercent(int64 Permille)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("OpPct", "{0} %"), FText::AsNumber(static_cast<double>(Permille) / 10.0, &O));
	}

	FText KodOpPoints(int32 Permille)
	{
		FNumberFormattingOptions O;
		O.MinimumFractionalDigits = 1;
		O.MaximumFractionalDigits = 1;
		O.AlwaysSign = true;
		return FText::AsNumber(static_cast<double>(Permille) / 10.0, &O);
	}

	FText KodOpYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	TSharedRef<STextBlock> KodOpNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodOpRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(170.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	/** Indicator row: roman numeral, bar, label and value. */
	TSharedRef<SWidget> KodOpBar(const FText& Numeral, const FText& Label, int32 Permille)
	{
		const float Fill = FMath::Max(1.f, KodOpBarWidth * FMath::Clamp(Permille, 0, 1000) / 1000.f);
		return SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(28.f)[SNew(STextBlock).Text(Numeral).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[
					SNew(SBox).WidthOverride(KodOpBarWidth).HeightOverride(12.f)
					[
						SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(0.f).HAlign(HAlign_Left)
						[SNew(SBox).WidthOverride(Fill)[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodOpBarColor)]]
					]
				]
				+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).VAlign(VAlign_Center)
				[SNew(STextBlock).Text(KodOpPercent(Permille)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)]
			]
			+ SVerticalBox::Slot().AutoHeight().Padding(28.f, 1.f, 0.f, 4.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)];
	}
}

void SKodAtlasPanel::SetOpinionOpen(bool bOpen)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	CloseAllPanels();
	bOpinion = bOpen && Op && Op->IsValid();
	OpinionNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetOpinionTab(uint8 Tab)
{
	OpinionTab = FMath::Min<uint8>(Tab, 2);
	OpinionNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetOpinionGroup() const
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	if (!Op)
	{
		return 0;
	}
	const FKodOpinionView V = Op->View();
	if (V.FindGroup(OpinionGroup))
	{
		return OpinionGroup;
	}
	return V.Groups.Num() > 0 ? V.Groups[0].Id : 0;
}

void SKodAtlasPanel::SelectOpinionGroup(uint32 Group)
{
	OpinionGroup = Group;
	OpinionTab = 0;
	OpinionNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::CycleOpinionGroup()
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	const FKodOpinionView V = Op ? Op->View() : FKodOpinionView();
	if (V.Groups.Num() == 0)
	{
		return;
	}
	const uint32 Current = GetOpinionGroup();
	const int32 Index = V.Groups.IndexOfByPredicate([Current](const FKodOpinionGroup& G) { return G.Id == Current; });
	SelectOpinionGroup(V.Groups[(Index + 1) % V.Groups.Num()].Id);
}

void SKodAtlasPanel::SetOpinionDemandsOpen(bool bOpen)
{
	bOpinionDemands = bOpen;
	OpinionNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetOpinionEventsOpen(bool bOpen)
{
	bOpinionEvents = bOpen;
	OpinionNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::GrantOpinionDemand(uint32 Demand)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	const bool bOk = Op && Op->GrantDemand(Demand);
	OpinionNote = bOk ? LOCTEXT("OpGrantedNote", "Forderung gewährt: Die Lage der Gruppe bessert sich; Gruppen mit der gegenteiligen Sicht verlieren.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RejectOpinionDemand(uint32 Demand)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	const bool bOk = Op && Op->RejectDemand(Demand);
	OpinionNote = bOk ? LOCTEXT("OpRejectedNote", "Forderung abgelehnt: Die Gruppe radikalisiert sich.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::FoundOpinionNewspaper()
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	OpinionTab = 1;
	if (!Op)
	{
		return 0;
	}
	const FKodOpinionView V = Op->View();
	FString Name;
	for (int32 N = V.Outlets.Num() + 1; N < V.Outlets.Num() + 100; ++N)
	{
		Name = FString::Printf(TEXT("Neue Zeitung %d"), N);
		if (!V.Outlets.ContainsByPredicate([&Name](const FKodOpinionOutlet& O) { return O.Name == Name; }))
		{
			break;
		}
	}
	// Under censorship only the state may publish.
	const uint32 Id = Op->FoundOutlet(Name, FKodOpinionRegistry::Newspaper, KodOpPaperReach, 0, V.Freedom == FKodOpinionRegistry::Censored);
	OpinionNote = FText::GetEmpty();
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::CloseOpinionOutlet(uint32 Outlet)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	const bool bOk = Op && Op->CloseOutlet(Outlet);
	OpinionNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::SetOpinionFreedom(uint8 Freedom)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	OpinionTab = 1;
	const bool bOk = Op && Op->SetPressFreedom(Freedom);
	OpinionNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::OpenOpinionDialogue()
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	if (!Op)
	{
		return false;
	}
	const FKodOpinionView V = Op->View();
	const FKodOpinionProtest* P = V.MostSevere();
	OpinionTab = 2;
	if (!P)
	{
		OpinionNote = LOCTEXT("OpNoProtest", "Es gibt keinen Protest, mit dem ein Dialog möglich wäre.");
		Rebuild();
		return false;
	}
	return DialogueOpinionProtest(P->Id);
}

bool SKodAtlasPanel::DialogueOpinionProtest(uint32 Protest)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	OpinionTab = 2;
	const bool bOk = Op && Op->OpenDialogue(Protest);
	if (bOk)
	{
		const FKodOpinionView V = Op->View();
		const FKodOpinionProtest* P = V.FindProtest(Protest);
		OpinionNote = FText::Format(LOCTEXT("OpDialogueNote", "Dialog mit {0} eröffnet: Die Radikalität sinkt; im nächsten Jahr beruhigt sich der Protest eher."),
			FText::FromString(V.GroupName(P ? P->Group : 0)));
	}
	else
	{
		OpinionNote = FText::GetEmpty();
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RepressOpinionProtest(uint32 Protest)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	OpinionTab = 2;
	const bool bOk = Op && Op->Repress(Protest);
	OpinionNote = bOk ? LOCTEXT("OpRepressNote", "Der Protest wurde unterdrückt: Er schwächt sich ab, doch die Gruppe radikalisiert sich und die Legitimität sinkt.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::StartOpinionProtest()
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	if (!Op)
	{
		return 0;
	}
	const FKodOpinionView V = Op->View();
	const FKodOpinionGroup* G = V.FindGroup(GetOpinionGroup());
	OpinionTab = 2;
	const uint32 Id = G && V.Regions.Num() > 0
		? Op->StartProtest(G->Id, V.Regions[0].Id, G->bStrike && G->Organisation >= 150 ? FKodOpinionRegistry::Strike : FKodOpinionRegistry::Demonstration) : 0;
	OpinionNote = FText::GetEmpty();
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::TriggerOpinionEvent(uint8 Kind)
{
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	const bool bOk = Op && Op->TriggerEvent(Kind);
	OpinionNote = FText::GetEmpty();
	bOpinionEvents = bOk || bOpinionEvents;
	Rebuild();
	return bOk;
}

TArray<TPair<FText, FText>> SKodAtlasPanel::GetOpinionDetails() const
{
	TArray<TPair<FText, FText>> Rows;
	FKodOpinionRegistry* Op = ViewModel.IsValid() ? ViewModel->GetOpinionRegistry() : nullptr;
	if (!Op)
	{
		return Rows;
	}
	const FKodOpinionView V = Op->View();
	// Mockup f24: Zufriedenheit, Gewerkschaften, Unternehmer, Streikrisiko, Pressefreiheit.
	Rows.Add({LOCTEXT("OpDSatisfaction", "Zufriedenheit"), KodOpPercent(V.Satisfaction)});
	// Realism: no unions and no strikes before their time.
	Rows.Add({LOCTEXT("OpDUnions", "Gewerkschaften"), V.Mode == 0 && V.Year < V.UnionsSince
		? FText::Format(LOCTEXT("OpNoUnions", "keine (ab {0})"), KodOpYear(V.UnionsSince)) : KodOpPercent(V.Unions)});
	Rows.Add({LOCTEXT("OpDBusiness", "Unternehmer"), KodOpPercent(V.Business)});
	Rows.Add({LOCTEXT("OpDRisk", "Streikrisiko"), FKodOpinionRegistry::RiskName(V.StrikeRisk)});
	Rows.Add({LOCTEXT("OpDFreedom", "Pressefreiheit"), FKodOpinionRegistry::FreedomName(V.Freedom)});
	return Rows;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildOpinionPanel()
{
	FKodOpinionRegistry* Op = ViewModel->GetOpinionRegistry();
	const FKodOpinionView V = Op->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("OpTitle", "Öffentliche Meinung")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetOpinionOpen(false); })]
		]
	];
	// Tabs (mockup: Stimmung, Medien, Unruhen).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("OpTabMood", "Stimmung"), LOCTEXT("OpTabMedia", "Medien"), LOCTEXT("OpTabUnrest", "Unruhen")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetOpinionTab(Index); }, OpinionTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodOpNote(V.Error, true)];
		return Box;
	}

	// Indicators I–IV.
	const TSharedRef<SVerticalBox> Ind = SNew(SVerticalBox);
	Ind->AddSlot().AutoHeight()[KodOpBar(LOCTEXT("OpI", "I"), LOCTEXT("OpISatisfaction", "Zufriedenheit der Bevölkerung"), V.Satisfaction)];
	Ind->AddSlot().AutoHeight()[KodOpBar(LOCTEXT("OpII", "II"), LOCTEXT("OpILegitimacy", "Legitimität der Regierung"), V.Legitimacy)];
	Ind->AddSlot().AutoHeight()[KodOpBar(LOCTEXT("OpIII", "III"), LOCTEXT("OpITrust", "Vertrauen in die Medien"), V.Trust)];
	Ind->AddSlot().AutoHeight()[KodOpBar(LOCTEXT("OpIV", "IV"), LOCTEXT("OpICalm", "Ruhe im Land"), V.Calm)];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpIndicators", "Indikatoren"), Ind)];

	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	for (const TPair<FText, FText>& Row : GetOpinionDetails())
	{
		Details->AddSlot().AutoHeight()[KodOpRow(Row.Key, Row.Value)];
	}
	if (V.bCrisis)
	{
		Details->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(LOCTEXT("OpCrisis", "Politische Krise: Die Legitimität ist zu gering oder eine Revolution läuft."), true)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpDetails", "Details"), Details)];

	// A row with a label, a value and buttons; the value slot is centred beside them.
	auto ButtonRow = [](const TSharedRef<SVerticalBox>& Into, const TSharedRef<SWidget>& Value, const TArray<TSharedRef<SWidget>>& Buttons)
	{
		const TSharedRef<SHorizontalBox> Row = SNew(SHorizontalBox);
		Row->AddSlot().FillWidth(1.f).VAlign(VAlign_Center)[Value];
		for (int32 Index = 0; Index < Buttons.Num(); ++Index)
		{
			Row->AddSlot().AutoWidth().VAlign(VAlign_Center).Padding(Index == 0 ? 6.f : 2.f, 0.f, 0.f, 0.f)[Buttons[Index]];
		}
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)[Row];
	};
	auto DemandsSection = [this, &V, &ButtonRow](uint32 OnlyGroup) -> TSharedRef<SWidget>
	{
		const TSharedRef<SVerticalBox> Dem = SNew(SVerticalBox);
		int32 Shown = 0;
		for (const FKodOpinionDemand& D : V.Demands)
		{
			if (D.State != FKodOpinionRegistry::Open || (OnlyGroup != 0 && D.Group != OnlyGroup))
			{
				continue;
			}
			++Shown;
			const FKodOpinionGroup* G = V.FindGroup(D.Group);
			const int32 View = G && G->Opinion.IsValidIndex(D.Issue) ? G->Opinion[D.Issue] : 0;
			ButtonRow(Dem, KodOpRow(FText::FromString(V.GroupName(D.Group)),
				FText::Format(LOCTEXT("OpDemandValue", "{0} ({1})"), FKodOpinionRegistry::IssueName(D.Issue), KodOpPercent(View)), View < 300, 120.f),
				{MakeButton(LOCTEXT("OpGrant", "gewähren"), [this, Id = D.Id]() { GrantOpinionDemand(Id); }, false, true,
					LOCTEXT("OpGrantTip", "Die Lage bei diesem Thema für die Gruppe verbessern (Gruppen mit der gegenteiligen Sicht verlieren)")),
				 MakeButton(LOCTEXT("OpReject", "ablehnen"), [this, Id = D.Id]() { RejectOpinionDemand(Id); }, false, true,
					LOCTEXT("OpRejectTip", "Die Forderung ablehnen: Die Gruppe radikalisiert sich"))});
		}
		if (Shown == 0)
		{
			Dem->AddSlot().AutoHeight()[KodOpNote(LOCTEXT("OpNoDemand", "Keine offenen Forderungen."))];
		}
		Dem->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(FText::Format(
			LOCTEXT("OpDemandRule", "Eine Gruppe fordert, sobald ihre Sicht auf ein Thema unter {0} fällt."), KodOpPercent(450)))];
		return Dem;
	};

	if (OpinionTab == 0)
	{
		// Groups (mockup: "Gruppen"): satisfaction per group; select to see why.
		const TSharedRef<SVerticalBox> Groups = SNew(SVerticalBox);
		const uint32 Selected = GetOpinionGroup();
		for (const FKodOpinionGroup& G : V.Groups)
		{
			ButtonRow(Groups, KodOpRow(FText::FromString(G.Name),
				FText::Format(LOCTEXT("OpGroupValue", "{0} · Druck {1}"), KodOpPercent(G.Satisfaction), KodOpPercent(G.Pressure)), G.Satisfaction < 400, 150.f),
				{MakeButton(LOCTEXT("OpShow", "ansehen"), [this, Id = G.Id]() { SelectOpinionGroup(Id); }, G.Id == Selected)});
		}
		if (V.Groups.Num() == 0)
		{
			Groups->AddSlot().AutoHeight()[KodOpNote(LOCTEXT("OpNoGroups", "Keine Interessengruppen."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpGroups", "Interessengruppen"), Groups)];

		if (const FKodOpinionGroup* G = V.FindGroup(Selected))
		{
			const TSharedRef<SVerticalBox> Grp = SNew(SVerticalBox);
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpKind", "Art"), FKodOpinionRegistry::GroupKindName(G->Kind))];
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpMembers", "Mitglieder"), FText::Format(LOCTEXT("OpMembersValue", "{0} ({1})"),
				FText::AsNumber(G->Members), KodOpPercent(G->Size)))];
			Grp->AddSlot().AutoHeight()[KodOpRow(G->bStrike ? LOCTEXT("OpUnion", "Gewerkschaftlich organisiert") : LOCTEXT("OpOrganised", "Organisiert"), KodOpPercent(G->Organisation))];
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpRadicalism", "Radikalität"), KodOpPercent(G->Radicalism), G->Radicalism > 500)];
			Grp->AddSlot().AutoHeight().Padding(2.f, 6.f, 2.f, 1.f)
			[SNew(STextBlock).Text(LOCTEXT("OpVector", "Meinung zu den Lebensbedingungen")).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Brass)];
			for (int32 Issue = 0; Issue < G->Opinion.Num(); ++Issue)
			{
				if (G->Weights.IsValidIndex(Issue) && G->Weights[Issue] > 0)
				{
					Grp->AddSlot().AutoHeight()[KodOpRow(FKodOpinionRegistry::IssueName(static_cast<uint8>(Issue)),
						FText::Format(LOCTEXT("OpViewValue", "{0} · Gewicht {1}"), KodOpPercent(G->Opinion[Issue]), KodOpPercent(G->Weights[Issue])),
						G->Opinion[Issue] < 450)];
				}
			}
			// Why satisfaction moved: previous value, target, media, swing.
			const FKodOpinionExplain& E = G->Explain;
			Grp->AddSlot().AutoHeight().Padding(2.f, 6.f, 2.f, 1.f)
			[SNew(STextBlock).Text(FText::Format(LOCTEXT("OpWhy", "Warum {0}?"), KodOpPercent(G->Satisfaction))).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Brass)];
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpBefore", "Vorjahr"), KodOpPercent(E.Before))];
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpTarget", "Ziel aus der Meinung"), KodOpPercent(E.Target))];
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpMediaEffect", "Medien"), FText::Format(LOCTEXT("OpPts", "{0} Punkte"), KodOpPoints(E.Media)))];
			Grp->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpSwing", "Eigensinn der Gruppe"), FText::Format(LOCTEXT("OpPts", "{0} Punkte"), KodOpPoints(E.Swing)))];
			Grp->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(FText::Format(
				LOCTEXT("OpWhyRule", "Jedes Jahr bewegt sich die Zufriedenheit halb zum Ziel samt Medien und schwankt zufällig um bis zu {0} Punkte. So reagiert keine Gruppe zweimal gleich."),
				FText::AsNumber(G->Volatility / 10.0)))];
			Box->AddSlot().AutoHeight()[Section(FText::FromString(G->Name), Grp)];
		}
	}
	else if (OpinionTab == 1)
	{
		const TSharedRef<SVerticalBox> Free = SNew(SVerticalBox);
		const TSharedRef<SUniformGridPanel> Levels = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		for (uint8 F = 0; F < 3; ++F)
		{
			Levels->AddSlot(F, 0)[MakeButton(FKodOpinionRegistry::FreedomName(F), [this, F]() { SetOpinionFreedom(F); }, V.Freedom == F)];
		}
		Free->AddSlot().AutoHeight()[Levels];
		Free->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpTrust", "Vertrauen in die Medien"), KodOpPercent(V.Trust), V.Trust < 500)];
		Free->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpEffect", "Wirkung auf die Zufriedenheit"), FText::Format(LOCTEXT("OpPts", "{0} Punkte"), KodOpPoints(V.MediaEffect)))];
		Free->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(LOCTEXT("OpFreedomRule",
			"Einschränkung und Zensur dämpfen Kritik, senken aber das Vertrauen und die Bürgerrechte. Unter Zensur darf nur der Staat neue Medien gründen."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpFreedom", "Pressefreiheit"), Free)];

		const TSharedRef<SVerticalBox> Media = SNew(SVerticalBox);
		for (const FKodOpinionOutlet& O : V.Outlets)
		{
			ButtonRow(Media, KodOpRow(FText::FromString(O.Name), FText::Format(LOCTEXT("OpOutletValue", "{0} · {1}"),
				FKodOpinionRegistry::MediaName(O.Kind), KodOpPercent(O.Reach)), false, 150.f),
				{MakeButton(LOCTEXT("OpClose", "schließen"), [this, Id = O.Id]() { CloseOpinionOutlet(Id); }, false, true,
					LOCTEXT("OpCloseTip", "Das Medium schließen (bei privaten Medien sinken die Bürgerrechte)"))});
			const FText Slant = O.Effective > 100 ? LOCTEXT("OpFriendly", "regierungsnah") : O.Effective < -100 ? LOCTEXT("OpCritical", "kritisch") : LOCTEXT("OpNeutral", "ausgewogen");
			Media->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 3.f)[KodOpNote(FText::Format(LOCTEXT("OpOutletLine", "{0}{1} · seit {2}{3}"), Slant,
				O.Effective != O.Slant ? LOCTEXT("OpCapped", " (gedämpft)") : FText::GetEmpty(), KodOpYear(O.Since),
				O.bState ? LOCTEXT("OpStateOwned", " · staatlich") : FText::GetEmpty()))];
		}
		if (V.Outlets.Num() == 0)
		{
			Media->AddSlot().AutoHeight()[KodOpNote(LOCTEXT("OpNoMedia", "Keine Medien."))];
		}
		if (V.Mode == 0 && V.MediaSince.Num() == 3 && V.Year < V.MediaSince[2])
		{
			Media->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(FText::Format(LOCTEXT("OpMediaEpoch", "Im Realismus: Zeitungen ab {0}, Rundfunk ab {1}, Fernsehen ab {2}."),
				KodOpYear(V.MediaSince[0]), KodOpYear(V.MediaSince[1]), KodOpYear(V.MediaSince[2])))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpMediaLandscape", "Medienlandschaft"), Media)];
	}
	else
	{
		const TSharedRef<SVerticalBox> Unrest = SNew(SVerticalBox);
		Unrest->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpLegitimacy", "Legitimität"), KodOpPercent(V.Legitimacy), V.Legitimacy < V.CrisisBelow + 100)];
		Unrest->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpRisk", "Streikrisiko"), FText::Format(LOCTEXT("OpRiskValue", "{0} ({1})"),
			FKodOpinionRegistry::RiskName(V.StrikeRisk), KodOpPercent(V.StrikeRisk)))];
		Unrest->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpStrikeDays", "Streiktage im Vorjahr"), FText::AsNumber(V.StrikeDays))];
		Unrest->AddSlot().AutoHeight()[KodOpRow(LOCTEXT("OpCrisisRow", "Politische Krise"), V.bCrisis ? LOCTEXT("OpYes", "ja") : LOCTEXT("OpNo", "nein"), V.bCrisis)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpLegitimacySection", "Legitimität"), Unrest)];

		const TSharedRef<SVerticalBox> Prot = SNew(SVerticalBox);
		int32 Active = 0;
		for (const FKodOpinionProtest& P : V.Protests)
		{
			if (!P.IsActive())
			{
				continue;
			}
			++Active;
			Prot->AddSlot().AutoHeight()[KodOpRow(FText::FromString(V.GroupName(P.Group)), FText::Format(LOCTEXT("OpProtestValue", "{0} · {1}"),
				FKodOpinionRegistry::LevelName(P.Kind, P.Level), FText::AsNumber(P.People)), P.Level >= 3)];
			Prot->AddSlot().AutoHeight().Padding(2.f, 0.f)[KodOpNote(FText::Format(
				LOCTEXT("OpCause", "Ursache: {0} · Zufriedenheit {1}, Druck {2} · seit {3} in {4}{5}"), FKodOpinionRegistry::IssueName(P.Issue),
				KodOpPercent(P.CauseSatisfaction), KodOpPercent(P.CausePressure), KodOpYear(P.Started), FText::FromString(V.RegionName(P.Region)),
				P.bManual ? LOCTEXT("OpManual", " · von Hand (Sandbox)") : FText::GetEmpty()), P.Level >= 3)];
			ButtonRow(Prot, SNew(SBox),
				{MakeButton(LOCTEXT("OpDialogue", "Dialog"), [this, Id = P.Id]() { DialogueOpinionProtest(Id); }, P.bDialogue, !P.bDialogue,
					LOCTEXT("OpDialogueTip", "Verhandeln: senkt die Radikalität; der Protest beruhigt sich eher")),
				 MakeButton(LOCTEXT("OpRepress", "unterdrücken"), [this, Id = P.Id]() { RepressOpinionProtest(Id); }, P.bRepressed, !P.bRepressed,
					LOCTEXT("OpRepressTip", "Schwächt den Protest sofort, radikalisiert aber und kostet Legitimität"))});
		}
		if (Active == 0)
		{
			Prot->AddSlot().AutoHeight()[KodOpNote(LOCTEXT("OpNoProtests", "Keine Proteste oder Streiks."))];
		}
		Prot->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(LOCTEXT("OpProtestRule",
			"Proteste entstehen nur aus Unzufriedenheit, Organisation und Radikalität einer Gruppe. Jedes Jahr eskalieren oder beruhigen sie sich: Druck und Unterdrückung treiben sie, Zufriedenheit, Dialog und Zugeständnisse dämpfen sie."))];
		if (V.Mode == 1)
		{
			Prot->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(LOCTEXT("OpStartProtest", "Protest der Gruppe auslösen (Sandbox)"), [this]() { StartOpinionProtest(); })];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpProtests", "Proteste und Streiks"), Prot)];

		const TSharedRef<SVerticalBox> Past = SNew(SVerticalBox);
		for (int32 Index = V.Protests.Num() - 1, Shown = 0; Index >= 0 && Shown < 5; --Index)
		{
			const FKodOpinionProtest& P = V.Protests[Index];
			if (P.IsActive())
			{
				continue;
			}
			++Shown;
			Past->AddSlot().AutoHeight()[KodOpRow(FText::FromString(V.GroupName(P.Group)), FText::Format(LOCTEXT("OpPastValue", "{0}–{1} · bis {2}"),
				KodOpYear(P.Started), KodOpYear(P.Ended), FKodOpinionRegistry::LevelName(P.Kind, P.Peak)))];
		}
		if (Past->NumSlots() > 0)
		{
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpPast", "Beendet"), Past)];
		}
	}

	if (bOpinionDemands)
	{
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpDemands", "Forderungen"), DemandsSection(0))];
	}
	if (bOpinionEvents)
	{
		const TSharedRef<SVerticalBox> Chron = SNew(SVerticalBox);
		for (int32 Index = V.Notes.Num() - 1, Shown = 0; Index >= 0 && Shown < KodOpNotes; --Index, ++Shown)
		{
			const FKodOpinionNote& N = V.Notes[Index];
			Chron->AddSlot().AutoHeight().Padding(2.f, 1.f)[KodOpNote(FText::Format(LOCTEXT("OpNoteLine", "{0}: {1}"), KodOpYear(N.Year), FKodOpinionRegistry::NoteText(V, N)))];
		}
		if (V.Notes.Num() == 0)
		{
			Chron->AddSlot().AutoHeight()[KodOpNote(LOCTEXT("OpNoNotes", "Noch keine Ereignisse."))];
		}
		if (V.Mode == 1)
		{
			const TSharedRef<SUniformGridPanel> Events = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			for (uint8 E = 0; E < 6; ++E)
			{
				Events->AddSlot(E % 2, E / 2)[MakeButton(FKodOpinionRegistry::EventName(E), [this, E]() { TriggerOpinionEvent(E); })];
			}
			Chron->AddSlot().AutoHeight().Padding(0.f, 3.f)[Events];
		}
		else
		{
			Chron->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodOpNote(LOCTEXT("OpEventsRealism", "Im Realismus treten Ereignisse zufällig auf; im Sandbox-Modus lassen sie sich auslösen."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpEvents", "Ereignisse und Ursachen"), Chron)];
	}

	// Actions (mockup: Gruppen, Forderungen, Zeitungen, Ereignisse).
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("OpActGroups", "Gruppen"), [this]() { CycleOpinionGroup(); }, false, V.Groups.Num() > 0,
		LOCTEXT("OpActGroupsTip", "Die nächste Interessengruppe mit ihrer Meinung ansehen"))];
	Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("OpActDemands", "Forderungen"), [this]() { SetOpinionDemandsOpen(!bOpinionDemands); }, bOpinionDemands, true,
		FText::Format(LOCTEXT("OpActDemandsTip", "{0} offene Forderungen gewähren oder ablehnen"), FText::AsNumber(V.OpenDemands())))];
	Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("OpActPapers", "Zeitungen"), [this]() { FoundOpinionNewspaper(); }, false, true,
		LOCTEXT("OpActPapersTip", "Eine ausgewogene Zeitung gründen (unter Zensur staatlich)"))];
	Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("OpActEvents", "Ereignisse"), [this]() { SetOpinionEventsOpen(!bOpinionEvents); }, bOpinionEvents, true,
		LOCTEXT("OpActEventsTip", "Was sich geändert hat und warum"))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("OpActions", "Aktionen"), Actions)];

	const FText Message = !OpinionNote.IsEmpty() ? OpinionNote : Op->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodOpNote(Message, OpinionNote.IsEmpty())];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodOpNote(LOCTEXT("OpInconsistent", "Die Meinungsdaten sind widersprüchlich."), true)];
	}
	const FKodOpinionProtest* Severe = V.MostSevere();
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("OpDialogueBtn", "Dialog eröffnen"), [this]() { OpenOpinionDialogue(); }, false, Severe && !Severe->bDialogue,
		Severe ? FText::Format(LOCTEXT("OpDialogueBtnTip", "Dialog mit {0} ({1})"), FText::FromString(V.GroupName(Severe->Group)), FKodOpinionRegistry::LevelName(Severe->Kind, Severe->Level))
			: LOCTEXT("OpDialogueNone", "Es gibt keinen Protest."))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
