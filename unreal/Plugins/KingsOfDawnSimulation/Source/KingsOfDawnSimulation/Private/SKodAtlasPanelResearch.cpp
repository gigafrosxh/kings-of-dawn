// F-26 (#36): research panel of the atlas (mockup f26): tabs Technologien,
// Institute and Patente, "Hierarchie / Struktur" (research slots and the field
// each one works on), details (Forschungsplätze, Budget, Aktiv, Fortschritt,
// Restzeit), actions Industrie, Medizin, Verkehr, Grundlagen and "Forschung
// starten". Every rule lives in kod-research (FKodResearchRegistry); this file
// only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodResearchRegistry.h"
#include "KodStyle.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	/** Steps of budget and education, per mille. */
	constexpr int32 KodResStep = 100;
	/** Known technologies of a field shown before the frontier. */
	constexpr int32 KodResKnownShown = 2;
	/** Locked technologies of a field shown after the frontier. */
	constexpr int32 KodResLockedShown = 3;

	FText KodResPercent(int64 Permille)
	{
		FNumberFormattingOptions O;
		O.MaximumFractionalDigits = 0;
		return FText::Format(LOCTEXT("ResPct", "{0} %"), FText::AsNumber(FMath::RoundToDouble(static_cast<double>(Permille) / 10.0), &O));
	}

	/** Thousands as "14,0 Mio." or "820 Tsd."; nothing as "0" (#411). */
	FText KodResMoney(int64 Thousand)
	{
		if (Thousand == 0)
		{
			return FText::AsNumber(0);
		}
		if (Thousand >= 1000)
		{
			FNumberFormattingOptions O;
			O.MinimumFractionalDigits = 1;
			O.MaximumFractionalDigits = 1;
			return FText::Format(LOCTEXT("ResMio", "{0} Mio."), FText::AsNumber(static_cast<double>(Thousand) / 1000.0, &O));
		}
		return FText::Format(LOCTEXT("ResTsd", "{0} Tsd."), FText::AsNumber(Thousand));
	}

	/** "1830" or "1200 v. Chr.". */
	FText KodResYear(int32 Year)
	{
		const FText Number = FText::AsNumber(FMath::Abs(Year), &FNumberFormattingOptions::DefaultNoGrouping());
		return Year < 0 ? FText::Format(LOCTEXT("ResBc", "{0} v. Chr."), Number) : Number;
	}

	FText KodResPoints(int64 Points)
	{
		return FText::Format(LOCTEXT("ResPoints", "{0} Punkte"), FText::AsNumber(Points));
	}

	TSharedRef<STextBlock> KodResNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodResRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(160.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	/** The least capable idle institution that can research `Tech` (big ones stay free). */
	const FKodResInstitution* KodResIdleFor(const FKodResearchView& V, const FKodResTech& Tech)
	{
		const FKodResInstitution* At = nullptr;
		for (const FKodResInstitution& I : V.Institutions)
		{
			if (!I.bProject && static_cast<int32>(I.Kind) >= Tech.Institution && (!At || I.Kind < At->Kind))
			{
				At = &I;
			}
		}
		return At;
	}

	FText KodResNames(const FKodResearchView& V, const TArray<uint32>& Ids)
	{
		TArray<FString> Names;
		for (uint32 Id : Ids)
		{
			Names.Add(V.TechName(Id));
		}
		return FText::FromString(FString::Join(Names, TEXT(", ")));
	}
}

void SKodAtlasPanel::SetResearchOpen(bool bOpen)
{
	FKodResearchRegistry* Res = ViewModel.IsValid() ? ViewModel->GetResearchRegistry() : nullptr;
	CloseAllPanels();
	bResearch = bOpen && Res && Res->IsValid();
	ResearchNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetResearchTab(uint8 Tab)
{
	ResearchTab = FMath::Min<uint8>(Tab, 2);
	ResearchNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetResearchField(uint8 Field)
{
	ResearchField = FMath::Min<uint8>(Field, FKodResearchRegistry::FieldCount - 1);
	ResearchTab = 0;
	ResearchNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetResearchInstitution() const
{
	FKodResearchRegistry* Res = ViewModel.IsValid() ? ViewModel->GetResearchRegistry() : nullptr;
	if (!Res)
	{
		return 0;
	}
	const FKodResearchView V = Res->View();
	if (V.FindInstitution(ResearchInstitution))
	{
		return ResearchInstitution;
	}
	for (const FKodResInstitution& I : V.Institutions)
	{
		if (I.bProject)
		{
			return I.Id;
		}
	}
	return V.Institutions.Num() > 0 ? V.Institutions[0].Id : 0;
}

void SKodAtlasPanel::SelectResearchInstitution(uint32 Institution)
{
	ResearchInstitution = Institution;
	ResearchNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::StartResearchInField()
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	if (!Res)
	{
		return false;
	}
	uint32 Institution = 0;
	const uint32 Tech = FKodResearchRegistry::PickInField(Res->View(), ResearchField, Institution);
	const bool bOk = Res->StartInField(ResearchField);
	if (bOk)
	{
		ResearchInstitution = Institution;
		const FKodResearchView V = Res->View();
		ResearchNote = FText::Format(LOCTEXT("ResStarted", "{0} wird jetzt erforscht."), FText::FromString(V.TechName(Tech)));
	}
	else
	{
		ResearchNote = FText::GetEmpty();
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StartResearchTech(uint32 Tech)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	if (!Res)
	{
		return false;
	}
	const FKodResearchView V = Res->View();
	const FKodResTech* T = V.FindTech(Tech);
	const FKodResInstitution* At = T ? KodResIdleFor(V, *T) : nullptr;
	if (!At)
	{
		ResearchNote = T && T->Institution >= 0
			? FText::Format(LOCTEXT("ResNoIdleKind", "Kein freies Institut kann das erforschen: Es braucht mindestens eine {0}."), FKodResearchRegistry::KindName(static_cast<uint8>(T->Institution)))
			: LOCTEXT("ResNoIdle", "Alle Institute forschen schon. Gründe ein neues oder brich ein Projekt ab.");
		Rebuild();
		return false;
	}
	const uint32 Institution = At->Id;
	const bool bOk = Res->StartResearch(Institution, Tech);
	if (bOk)
	{
		ResearchInstitution = Institution;
	}
	ResearchNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::CancelResearchProject(uint32 Institution)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	const bool bOk = Res && Res->CancelResearch(Institution);
	ResearchNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::BuyResearchLicence(uint32 Tech)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	if (!Res)
	{
		return false;
	}
	const bool bOk = Res->BuyLicence(Tech);
	ResearchNote = bOk ? FText::Format(LOCTEXT("ResLicenced", "Lizenz für {0} erworben."), FText::FromString(Res->View().TechName(Tech))) : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::GrantResearchTech(uint32 Tech)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	const bool bOk = Res && Res->GrantTechnology(Tech);
	ResearchNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::FoundResearchInstitution(uint8 Kind)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	if (!Res)
	{
		return 0;
	}
	const FKodResearchView V = Res->View();
	// "Universität 2", "Universität 3", ...: the first free number of the kind.
	FString Name;
	for (int32 N = 1; N < 100; ++N)
	{
		Name = FText::Format(LOCTEXT("ResNewName", "{0} {1}"), FKodResearchRegistry::KindName(Kind), FText::AsNumber(N)).ToString();
		if (!V.Institutions.ContainsByPredicate([&Name](const FKodResInstitution& I) { return I.Name == Name; }))
		{
			break;
		}
	}
	const uint32 Id = Res->FoundInstitution(Name, Kind);
	if (Id != 0)
	{
		ResearchInstitution = Id;
		ResearchNote = FText::Format(LOCTEXT("ResFounded", "{0} gegründet."), FText::FromString(Name));
	}
	else
	{
		ResearchNote = FText::GetEmpty();
	}
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::StepResearchBudget(int32 Sign)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	const bool bOk = Res && Res->SetBudget(FMath::Clamp(Res->View().Budget + Sign * KodResStep, 0, 2000));
	ResearchNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepResearchEducation(int32 Sign)
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	const bool bOk = Res && Res->SetEducation(FMath::Clamp(Res->View().Education + Sign * KodResStep, 0, 1000));
	ResearchNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

TArray<TPair<FText, FText>> SKodAtlasPanel::GetResearchDetails() const
{
	TArray<TPair<FText, FText>> Rows;
	FKodResearchRegistry* Res = ViewModel.IsValid() ? ViewModel->GetResearchRegistry() : nullptr;
	if (!Res)
	{
		return Rows;
	}
	const FKodResearchView V = Res->View();
	const FKodResInstitution* I = V.FindInstitution(GetResearchInstitution());
	const bool bProject = I && I->bProject;
	Rows.Add({LOCTEXT("ResDSlots", "Forschungsplätze"), FText::AsNumber(V.Slots)});
	Rows.Add({LOCTEXT("ResDBudget", "Budget"), FText::Format(LOCTEXT("ResPerYear", "{0} / Jahr"), KodResMoney(V.BudgetMoney))});
	Rows.Add({LOCTEXT("ResDActive", "Aktiv"), bProject ? FText::FromString(V.TechName(I->Tech)) : LOCTEXT("ResDIdle", "–")});
	Rows.Add({LOCTEXT("ResDProgress", "Fortschritt"), bProject ? FText::Format(LOCTEXT("ResPctInt", "{0} %"), FText::AsNumber(I->Percent())) : LOCTEXT("ResDNone", "–")});
	Rows.Add({LOCTEXT("ResDLeft", "Restzeit"), bProject && I->Days >= 0
		? FText::Format(LOCTEXT("ResDays", "{0} {0}|plural(one=Tag,other=Tage)"), FText::AsNumber(I->Days)) : LOCTEXT("ResDNo", "–")});
	return Rows;
}

TArray<uint32> SKodAtlasPanel::GetResearchList() const
{
	TArray<uint32> Ids;
	FKodResearchRegistry* Res = ViewModel.IsValid() ? ViewModel->GetResearchRegistry() : nullptr;
	if (!Res)
	{
		return Ids;
	}
	const FKodResearchView V = Res->View();
	TArray<const FKodResTech*> Field;
	for (const FKodResTech& T : V.Technologies)
	{
		if (T.Field == ResearchField)
		{
			Field.Add(&T);
		}
	}
	Field.StableSort([](const FKodResTech& A, const FKodResTech& B) { return A.Year < B.Year; });
	// The newest known ones, everything open and the next locked ones.
	int32 KnownCount = 0;
	for (const FKodResTech* T : Field)
	{
		KnownCount += T->Status == FKodResearchRegistry::Known ? 1 : 0;
	}
	int32 KnownSeen = 0, Locked = 0;
	for (const FKodResTech* T : Field)
	{
		if (T->Status == FKodResearchRegistry::Known)
		{
			if (++KnownSeen > KnownCount - KodResKnownShown)
			{
				Ids.Add(T->Id);
			}
		}
		else if (T->Status == FKodResearchRegistry::Locked)
		{
			if (Locked++ < KodResLockedShown)
			{
				Ids.Add(T->Id);
			}
		}
		else
		{
			Ids.Add(T->Id);
		}
	}
	return Ids;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildResearchPanel()
{
	FKodResearchRegistry* Res = ViewModel->GetResearchRegistry();
	const FKodResearchView V = Res->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("ResTitle", "Forschung")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetResearchOpen(false); })]
		]
	];
	// Tabs (mockup: Technologien, Institute, Patente).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("ResTabTech", "Technologien"), LOCTEXT("ResTabInst", "Institute"), LOCTEXT("ResTabPatents", "Patente")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetResearchTab(Index); }, ResearchTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodResNote(V.Error, true)];
		return Box;
	}
	const bool bSandbox = V.Mode == 1;
	const uint32 Selected = GetResearchInstitution();

	// Hierarchy (mockup): the research slots on top, below them the field each one works on.
	{
		const TSharedRef<SVerticalBox> Tree = SNew(SVerticalBox);
		Tree->AddSlot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 2.f)
		[
			SNew(SBox).WidthOverride(200.f)
			[
				SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(8.f, 4.f)).HAlign(HAlign_Center)
				.ToolTipText(LOCTEXT("ResSlotsTip", "Forschungsplätze: jedes Institut forscht an einem Projekt."))
				[SNew(STextBlock).Text(FText::AsNumber(V.Slots)).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)]
			]
		];
		Tree->AddSlot().AutoHeight().HAlign(HAlign_Center)[SNew(SBox).WidthOverride(1.f).HeightOverride(8.f)[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Brass)]];
		const TSharedRef<SUniformGridPanel> Children = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		int32 Column = 0, Line = 0;
		for (const FKodResInstitution& I : V.Institutions)
		{
			const FKodResTech* T = I.bProject ? V.FindTech(I.Tech) : nullptr;
			const FText Label = T ? FKodResearchRegistry::FieldName(T->Field) : LOCTEXT("ResFree", "frei");
			const FText Tip = T ? FText::Format(LOCTEXT("ResChildTip", "{0}: {1} · {2} %"), FText::FromString(I.Name), FText::FromString(T->Name), FText::AsNumber(I.Percent()))
				: FText::Format(LOCTEXT("ResChildFree", "{0}: kein Projekt"), FText::FromString(I.Name));
			Children->AddSlot(Column, Line)[MakeButton(Label, [this, Id = I.Id]() { SelectResearchInstitution(Id); }, I.Id == Selected, true, Tip)];
			if (++Column == 3)
			{
				Column = 0;
				++Line;
			}
		}
		if (V.Institutions.Num() == 0)
		{
			Tree->AddSlot().AutoHeight()[KodResNote(LOCTEXT("ResNoInst", "Kein Institut. Gründe eines unter „Institute“."))];
		}
		else
		{
			Tree->AddSlot().AutoHeight()[Children];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResHierarchy", "Hierarchie / Struktur"), Tree)];
	}

	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	for (const TPair<FText, FText>& Row : GetResearchDetails())
	{
		Details->AddSlot().AutoHeight()[KodResRow(Row.Key, Row.Value)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResDetails", "Details"), Details)];

	// A row with a value and one button.
	auto ButtonRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, const FText& Button, TFunction<void()> OnClick, bool bEnabled = true, bool bWarn = false, const FText& Tip = FText::GetEmpty())
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodResRow(Label, Value, bWarn, 150.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(Button, MoveTemp(OnClick), false, bEnabled, Tip)]
		];
	};
	// A row with a value and two step buttons (− / +).
	auto StepRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, TFunction<void()> Minus, TFunction<void()> Plus)
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodResRow(Label, Value, false, 120.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("ResMinus", "−"), MoveTemp(Minus))]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("ResPlus", "+"), MoveTemp(Plus))]
		];
	};

	if (ResearchTab == 0)
	{
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const uint32 Id : GetResearchList())
		{
			const FKodResTech* T = V.FindTech(Id);
			if (!T)
			{
				continue;
			}
			const FText Label = FText::Format(LOCTEXT("ResTechLabel", "{0} ({1})"), FText::FromString(T->Name), KodResYear(T->Year));
			switch (T->Status)
			{
			case FKodResearchRegistry::Known:
				List->AddSlot().AutoHeight()[KodResRow(Label, FText::Format(LOCTEXT("ResKnownValue", "seit {0} · {1}"), KodResYear(T->KnownYear), FKodResearchRegistry::SourceName(T->Source)))];
				break;
			case FKodResearchRegistry::Researching:
			{
				const FKodResInstitution* I = V.FindInstitution(V.ResearchedBy(T->Id));
				List->AddSlot().AutoHeight()[KodResRow(Label, FText::Format(LOCTEXT("ResResearchingValue", "in Forschung · {0} %"), FText::AsNumber(I ? I->Percent() : 0)))];
				break;
			}
			case FKodResearchRegistry::Available:
			{
				FText Value = KodResPoints(T->CostNow);
				if (T->Early > 0)
				{
					Value = FText::Format(LOCTEXT("ResEarlyValue", "{0} · {1} {1}|plural(one=Jahr,other=Jahre) früh"), Value, FText::AsNumber(T->Early));
				}
				else if (T->Discount > 0)
				{
					Value = FText::Format(LOCTEXT("ResAbroadValue", "{0} · im Ausland bekannt"), Value);
				}
				const bool bForeignPatent = T->PatentHolder > 0;
				const FText Tip = T->Institution >= 0
					? FText::Format(LOCTEXT("ResNeedsKind", "Braucht mindestens eine {0}."), FKodResearchRegistry::KindName(static_cast<uint8>(T->Institution)))
					: FText::GetEmpty();
				ButtonRow(List, Label, Value, LOCTEXT("ResResearch", "Erforschen"), [this, Id]() { StartResearchTech(Id); }, true, T->Early > 0, Tip);
				if (bForeignPatent)
				{
					ButtonRow(List, LOCTEXT("ResPatentAbroad", "Patent im Ausland"), FText::FromString(V.ForeignName(static_cast<uint32>(T->PatentHolder))),
						LOCTEXT("ResLicence", "Lizenz kaufen"), [this, Id]() { BuyResearchLicence(Id); }, true, false,
						FText::Format(LOCTEXT("ResLicenceTip", "Kostet einmalig {0}"), KodResMoney(T->CostNow * 10)));
				}
				if (bSandbox)
				{
					ButtonRow(List, LOCTEXT("ResSandboxGrant", "Sandbox"), FText::GetEmpty(), LOCTEXT("ResGrant", "Gewähren"), [this, Id]() { GrantResearchTech(Id); });
				}
				break;
			}
			default:
				List->AddSlot().AutoHeight()[KodResRow(Label, FText::Format(LOCTEXT("ResMissingValue", "fehlt: {0}"), KodResNames(V, T->Missing)), false, 200.f)];
				break;
			}
		}
		if (List->NumSlots() == 0)
		{
			List->AddSlot().AutoHeight()[KodResNote(LOCTEXT("ResNoTech", "Keine Technologie in diesem Bereich."))];
		}
		List->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodResNote(bSandbox
			? LOCTEXT("ResSandboxNote", "Sandbox: Erfindungen sind ohne Aufschlag vor ihrer Zeit möglich, solange die Voraussetzungen bekannt sind.")
			: FText::Format(LOCTEXT("ResEarlyNote", "Alternativgeschichte: Mit allen Voraussetzungen lässt sich auch vor dem historischen Jahr forschen; jedes Jahr Vorsprung kostet mehr (höchstens +{0})."), KodResPercent(V.EarlyMax)))];
		Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("ResTechSection", "Technologien · {0}"), FKodResearchRegistry::FieldName(ResearchField)), List)];
	}
	else if (ResearchTab == 1)
	{
		const TSharedRef<SVerticalBox> Inst = SNew(SVerticalBox);
		for (const FKodResInstitution& I : V.Institutions)
		{
			const FText Label = FText::Format(LOCTEXT("ResInstLabel", "{0} ({1})"), FText::FromString(I.Name), FKodResearchRegistry::KindName(I.Kind));
			if (I.bProject)
			{
				ButtonRow(Inst, Label, FText::Format(LOCTEXT("ResInstProject", "{0} · {1} %"), FText::FromString(V.TechName(I.Tech)), FText::AsNumber(I.Percent())),
					LOCTEXT("ResCancel", "Abbrechen"), [this, Id = I.Id]() { CancelResearchProject(Id); }, true, false,
					LOCTEXT("ResCancelTip", "Der bisherige Fortschritt geht verloren."));
			}
			else
			{
				ButtonRow(Inst, Label, LOCTEXT("ResInstIdle", "frei"), LOCTEXT("ResSelect", "Wählen"), [this, Id = I.Id]() { SelectResearchInstitution(Id); }, true, true);
			}
		}
		if (V.Institutions.Num() == 0)
		{
			Inst->AddSlot().AutoHeight()[KodResNote(LOCTEXT("ResNoInstList", "Kein Institut."))];
		}
		Inst->AddSlot().AutoHeight()[KodResRow(LOCTEXT("ResPointsTotal", "Forschungspunkte je Jahr"), FText::AsNumber(V.Points))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResInstitutions", "Institute"), Inst)];

		const TSharedRef<SVerticalBox> Money = SNew(SVerticalBox);
		StepRow(Money, LOCTEXT("ResBudgetLevel", "Forschungsbudget"), KodResPercent(V.Budget), [this]() { StepResearchBudget(-1); }, [this]() { StepResearchBudget(1); });
		StepRow(Money, LOCTEXT("ResEducation", "Bildung der Bevölkerung"), KodResPercent(V.Education), [this]() { StepResearchEducation(-1); }, [this]() { StepResearchEducation(1); });
		Money->AddSlot().AutoHeight()[KodResRow(LOCTEXT("ResSpent", "Bisher ausgegeben"), KodResMoney(V.Spent))];
		Money->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodResNote(LOCTEXT("ResMoneyNote", "Mehr Budget beschleunigt jedes Institut; Bildung hilft der eigenen Forschung und der Übernahme von Wissen aus dem Ausland."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResMoney", "Budget und Bildung"), Money)];

		const TSharedRef<SVerticalBox> Found = SNew(SVerticalBox);
		for (const FKodResKind& K : V.Kinds)
		{
			const FText Value = FText::Format(LOCTEXT("ResKindValue", "{0} P./Jahr · {1}"), FText::AsNumber(K.Points), KodResMoney(K.Upkeep * V.Budget / 1000));
			const FText Tip = K.bAllowed ? LOCTEXT("ResFoundTip", "Neues Institut dieser Art gründen")
				: FText::Format(LOCTEXT("ResKindNeeds", "Braucht zuerst: {0}"), FText::FromString(V.TechName(K.Requires)));
			ButtonRow(Found, FKodResearchRegistry::KindName(K.Kind), Value, LOCTEXT("ResFound", "Gründen"), [this, Kind = K.Kind]() { FoundResearchInstitution(Kind); }, K.bAllowed, false, Tip);
		}
		Found->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodResNote(LOCTEXT("ResFoundNote", "Klosterschulen und Universitäten brauchen die Schrift, Akademien den Buchdruck, Industrielabore die Elektrizität, Forschungszentren den Computer."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResFoundSection", "Institut gründen"), Found)];
	}
	else
	{
		const TSharedRef<SVerticalBox> Patents = SNew(SVerticalBox);
		int32 Shown = 0;
		for (const FKodResPatent& P : V.Patents)
		{
			if (!P.bActive)
			{
				continue;
			}
			++Shown;
			const FText Label = FText::FromString(V.TechName(P.Tech));
			const FText Holder = P.Holder == 0 ? LOCTEXT("ResOwn", "eigenes Patent") : FText::FromString(V.ForeignName(P.Holder));
			const FText Value = FText::Format(LOCTEXT("ResPatentValue", "{0} · bis {1}"), Holder, KodResYear(P.Expires));
			const FKodResTech* T = V.FindTech(P.Tech);
			if (P.Holder != 0 && T && T->Status != FKodResearchRegistry::Known)
			{
				ButtonRow(Patents, Label, Value, LOCTEXT("ResLicenceShort", "Lizenz"), [this, Id = P.Tech]() { BuyResearchLicence(Id); },
					T->Missing.Num() == 0, false, T->Missing.Num() == 0 ? FText::Format(LOCTEXT("ResLicenceTip2", "Kostet einmalig {0}"), KodResMoney(T->CostNow * 10))
					: FText::Format(LOCTEXT("ResLicenceMissing", "Fehlt erst: {0}"), KodResNames(V, T->Missing)));
			}
			else
			{
				Patents->AddSlot().AutoHeight()[KodResRow(Label, Value, false, 200.f)];
			}
		}
		if (Shown == 0)
		{
			Patents->AddSlot().AutoHeight()[KodResNote(V.Year < V.PatentSince && !bSandbox
				? FText::Format(LOCTEXT("ResNoPatentEra", "Patente gibt es erst ab {0}."), KodResYear(V.PatentSince))
				: LOCTEXT("ResNoPatent", "Kein Patent in Kraft."))];
		}
		Patents->AddSlot().AutoHeight()[KodResRow(LOCTEXT("ResRoyalties", "Lizenzeinnahmen bisher"), KodResMoney(V.Royalties))];
		Patents->AddSlot().AutoHeight()[KodResRow(LOCTEXT("ResLicences", "Lizenzkosten bisher"), KodResMoney(V.Licences))];
		Patents->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodResNote(FText::Format(LOCTEXT("ResPatentNote",
			"Ein Patent gilt {0} Jahre. Ausländische Patente bremsen die Übernahme; nutzt das Ausland eigene Patente, fließen Lizenzgebühren."), FText::AsNumber(V.PatentYears)))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResPatents", "Patente in Kraft"), Patents)];

		const TSharedRef<SVerticalBox> Transfer = SNew(SVerticalBox);
		for (const FKodResTech& T : V.Technologies)
		{
			if (T.Diffusion >= 0 && T.Status != FKodResearchRegistry::Known)
			{
				Transfer->AddSlot().AutoHeight()[KodResRow(FText::FromString(T.Name), KodResPercent(T.Diffusion))];
			}
		}
		if (V.Spreading == 0)
		{
			Transfer->AddSlot().AutoHeight()[KodResNote(LOCTEXT("ResNoTransfer", "Gerade verbreitet sich kein Wissen aus dem Ausland."))];
		}
		for (const FKodResForeign& F : V.Foreign)
		{
			Transfer->AddSlot().AutoHeight()[KodResRow(FText::FromString(F.Name),
				FText::Format(LOCTEXT("ResForeignValue", "{0} {0}|plural(one=Technik,other=Techniken) voraus"), FText::AsNumber(F.Ahead)), F.Ahead > 0)];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResTransfer", "Wissenstransfer"), Transfer)];
	}

	// Actions (mockup: Industrie, Medizin, Verkehr, Grundlagen): the field of the list and of "Forschung starten".
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const uint8 Order[] = {FKodResearchRegistry::Industry, FKodResearchRegistry::Medicine, FKodResearchRegistry::Transport, FKodResearchRegistry::Basics};
	for (int32 Index = 0; Index < 4; ++Index)
	{
		const uint8 Field = Order[Index];
		Actions->AddSlot(Index % 2, Index / 2)[MakeButton(FKodResearchRegistry::FieldName(Field), [this, Field]() { SetResearchField(Field); }, ResearchField == Field)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("ResActions", "Aktionen"), Actions)];

	const FText Message = !ResearchNote.IsEmpty() ? ResearchNote : Res->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodResNote(Message, ResearchNote.IsEmpty())];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodResNote(LOCTEXT("ResInconsistent", "Die Forschungsdaten sind widersprüchlich."), true)];
	}
	uint32 Pick = 0;
	const bool bCanStart = FKodResearchRegistry::PickInField(V, ResearchField, Pick) != 0;
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("ResStart", "Forschung starten"), [this]() { StartResearchInField(); }, false, true,
		bCanStart ? FText::Format(LOCTEXT("ResStartTip", "Die früheste erforschbare Technologie im Bereich {0} auf einem freien Institut"), FKodResearchRegistry::FieldName(ResearchField))
			: LOCTEXT("ResStartNone", "Gerade kann kein freies Institut in diesem Bereich forschen."))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
