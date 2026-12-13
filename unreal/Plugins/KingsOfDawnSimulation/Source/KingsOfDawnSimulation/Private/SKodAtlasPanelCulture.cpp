// F-20 (#30): culture and religion panel of the atlas (mockup f20): tabs
// Kulturen, Religion and Sprachen with indicators, details, shares per region,
// the processes that change them, institutions and holidays; actions
// "Kultur erstellen", "Religion erstellen" and "Sprache bearbeiten". Every
// rule lives in kod-culture (FKodCultureRegistry); this file only presents
// and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodCultureRegistry.h"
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
	constexpr float KodCuBarWidth = 220.f;
	/** Indicator bar colour (mockup: muted green). */
	const FLinearColor KodCuBarColor(0.42f, 0.52f, 0.30f, 1.f);
	/** Default rate of a process started in the panel, per mille per year. */
	constexpr int32 KodCuDefaultRate = 10;

	/** Tab index to affiliation kind: Kulturen, Religion, Sprachen. */
	uint8 KodCuKind(uint8 Tab)
	{
		return Tab == 1 ? FKodCultureRegistry::Religion : Tab == 2 ? FKodCultureRegistry::Language : FKodCultureRegistry::Culture;
	}

	FText KodCuYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	FText KodCuPercent(int64 Permille)
	{
		return FText::Format(LOCTEXT("CuPct", "{0} %"), FText::AsNumber(FMath::RoundToInt(static_cast<double>(Permille) / 10.0)));
	}

	FText KodCuPermille(int64 Permille)
	{
		return FText::Format(LOCTEXT("CuPm", "{0} ‰"), FText::AsNumber(Permille));
	}

	TSharedRef<STextBlock> KodCuNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodCuRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(170.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	/** Indicator row: roman numeral, bar, label and value. */
	TSharedRef<SWidget> KodCuBar(const FText& Numeral, const FText& Label, int32 Permille)
	{
		const float Fill = FMath::Max(1.f, KodCuBarWidth * FMath::Clamp(Permille, 0, 1000) / 1000.f);
		return SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(28.f)[SNew(STextBlock).Text(Numeral).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[
					SNew(SBox).WidthOverride(KodCuBarWidth).HeightOverride(12.f)
					[
						SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(0.f).HAlign(HAlign_Left)
						[SNew(SBox).WidthOverride(Fill)[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodCuBarColor)]]
					]
				]
				+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).VAlign(VAlign_Center)
				[SNew(STextBlock).Text(KodCuPercent(Permille)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)]
			]
			+ SVerticalBox::Slot().AutoHeight().Padding(28.f, 1.f, 0.f, 4.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)];
	}

	/** "Assimilation: Vargisch → Aurelisch". */
	FText KodCuProcessLabel(const FKodCultureView& V, const FKodCultureProcess& P)
	{
		const uint8 Kind = P.Kind == FKodCultureRegistry::Assimilation ? FKodCultureRegistry::Culture
			: P.Kind == FKodCultureRegistry::Conversion ? FKodCultureRegistry::Religion : FKodCultureRegistry::Language;
		if (P.Kind == FKodCultureRegistry::Acquisition)
		{
			return FText::Format(LOCTEXT("CuProcAcq", "{0}: {1}"), FKodCultureRegistry::ProcessName(P.Kind), FText::FromString(V.Name(Kind, P.To)));
		}
		return FText::Format(LOCTEXT("CuProcMove", "{0}: {1} → {2}"), FKodCultureRegistry::ProcessName(P.Kind),
			FText::FromString(V.Name(Kind, P.From)), FText::FromString(V.Name(Kind, P.To)));
	}

	/** Whether a process concerns an affiliation kind. */
	bool KodCuProcessOf(const FKodCultureProcess& P, uint8 Kind)
	{
		switch (Kind)
		{
		case FKodCultureRegistry::Culture: return P.Kind == FKodCultureRegistry::Assimilation;
		case FKodCultureRegistry::Religion: return P.Kind == FKodCultureRegistry::Conversion;
		default: return P.Kind == FKodCultureRegistry::Acquisition || P.Kind == FKodCultureRegistry::Shift;
		}
	}

	FText KodCuDate(int32 Month, int32 Day)
	{
		return FText::Format(LOCTEXT("CuDate", "{0}.{1}."), FText::AsNumber(Day), FText::AsNumber(Month));
	}
}

void SKodAtlasPanel::SetCultureOpen(bool bOpen)
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	CloseAllPanels();
	bCulture = bOpen && Cu && Cu->IsValid();
	CultureNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetCultureTab(uint8 Tab)
{
	CultureTab = FMath::Min<uint8>(Tab, 2);
	bCultureEdit = bCultureEdit && CultureTab == 2;
	CultureNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetCultureRegion() const
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return 0;
	}
	const FKodCultureView V = Cu->View();
	if (V.FindRegion(CultureRegion))
	{
		return CultureRegion;
	}
	return V.Regions.Num() > 0 ? V.Regions[0].Id : 0;
}

void SKodAtlasPanel::SelectCultureRegion(uint32 Region)
{
	CultureRegion = Region;
	CultureNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::CycleCultureRegion()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const FKodCultureView V = Cu ? Cu->View() : FKodCultureView();
	if (V.Regions.Num() == 0)
	{
		return;
	}
	const uint32 Current = GetCultureRegion();
	const int32 Index = V.Regions.IndexOfByPredicate([Current](const FKodCultureRegion& R) { return R.Id == Current; });
	SelectCultureRegion(V.Regions[(Index + 1) % V.Regions.Num()].Id);
}

uint32 SKodAtlasPanel::GetCultureEntry() const
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return 0;
	}
	const FKodCultureView V = Cu->View();
	const uint8 Kind = KodCuKind(CultureTab);
	if (V.Find(Kind, CultureEntry[CultureTab]))
	{
		return CultureEntry[CultureTab];
	}
	const FKodCultureEntry* Best = nullptr;
	for (const FKodCultureEntry& E : V.Entries(Kind))
	{
		Best = !Best || E.National > Best->National ? &E : Best;
	}
	return Best ? Best->Id : 0;
}

void SKodAtlasPanel::SelectCultureEntry(uint32 Id)
{
	CultureEntry[CultureTab] = Id;
	CultureNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::CreateCultureEntry(uint8 Kind)
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu || Kind > FKodCultureRegistry::Religion)
	{
		return 0;
	}
	const FKodCultureView V = Cu->View();
	const FString Base = Kind == FKodCultureRegistry::Religion ? TEXT("Neue Religion") : Kind == FKodCultureRegistry::Language ? TEXT("Neue Sprache") : TEXT("Neue Kultur");
	FString Name = Base;
	for (int32 N = 2; V.Entries(Kind).ContainsByPredicate([&Name](const FKodCultureEntry& E) { return E.Name == Name; }); ++N)
	{
		Name = FString::Printf(TEXT("%s %d"), *Base, N);
	}
	const uint32 Id = Cu->Define(Kind, Name);
	if (Id != 0)
	{
		CultureTab = Kind == FKodCultureRegistry::Religion ? 1 : Kind == FKodCultureRegistry::Language ? 2 : 0;
		CultureEntry[CultureTab] = Id;
		CultureNote = FText::Format(LOCTEXT("CuCreated", "{0} definiert. Sie verbreitet sich nur über Prozesse: „{1} fördern“ in einer Region."),
			FText::FromString(Name), FKodCultureRegistry::ProcessName(FKodCultureRegistry::ProcessFor(Kind)));
	}
	else
	{
		CultureNote = Cu->GetMessage();
	}
	Rebuild();
	return Id;
}

void SKodAtlasPanel::EditCultureLanguage()
{
	CultureTab = 2;
	bCultureEdit = true;
	CultureNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::ToggleCultureOfficial()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return false;
	}
	const uint8 Saved = CultureTab;
	CultureTab = 2;
	const uint32 Language = GetCultureEntry();
	CultureTab = Saved;
	const FKodCultureEntry* E = Cu->View().Find(FKodCultureRegistry::Language, Language);
	if (!E)
	{
		return false;
	}
	const bool bNow = !E->bOfficial;
	const FString Name = E->Name;
	const bool bOk = Cu->SetOfficial(Language, bNow);
	CultureNote = bOk ? FText::Format(bNow ? LOCTEXT("CuOfficialOn", "{0} ist Amtssprache.") : LOCTEXT("CuOfficialOff", "{0} ist keine Amtssprache mehr."), FText::FromString(Name))
		: Cu->GetMessage();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::StartCultureProcess()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const FKodCultureView V = Cu ? Cu->View() : FKodCultureView();
	const FKodCultureRegion* R = V.FindRegion(GetCultureRegion());
	const uint32 To = GetCultureEntry();
	if (!Cu || !R || To == 0)
	{
		return 0;
	}
	const uint8 Kind = KodCuKind(CultureTab);
	const uint8 Process = FKodCultureRegistry::ProcessFor(Kind);
	// Assimilation and conversion start from the largest other group of the region.
	const uint32 From = Process == FKodCultureRegistry::Acquisition ? 0 : R->Largest(Kind, To);
	const uint32 Id = Cu->StartProcess(R->Id, Process, From, To, FMath::Min(KodCuDefaultRate, V.MaxRate));
	if (Id != 0)
	{
		const FKodCultureView After = Cu->View();
		const FKodCultureProcess* P = After.FindProcess(Id);
		CultureNote = FText::Format(LOCTEXT("CuStarted", "{0} in {1} gestartet: {2} im Jahr, mit Institutionen und Politik {3}."),
			P ? KodCuProcessLabel(After, *P) : FKodCultureRegistry::ProcessName(Process), FText::FromString(R->Name),
			KodCuPermille(P ? P->Rate : 0), KodCuPermille(P ? P->Effective : 0));
	}
	else
	{
		CultureNote = Cu->GetMessage();
	}
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::StopCultureProcess(uint32 Process)
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const bool bOk = Cu && Cu->StopProcess(Process);
	CultureNote = bOk ? LOCTEXT("CuStopped", "Der Prozess ist beendet. Die bisherigen Veränderungen bleiben im Verlauf.") : Cu ? Cu->GetMessage() : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepCultureRate(int32 Delta)
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const FKodCultureView V = Cu ? Cu->View() : FKodCultureView();
	const uint32 Region = GetCultureRegion();
	const uint32 To = GetCultureEntry();
	const uint8 Kind = KodCuKind(CultureTab);
	const FKodCultureProcess* P = V.Processes.FindByPredicate([Region, To, Kind](const FKodCultureProcess& X)
		{ return X.Region == Region && X.To == To && X.Status == FKodCultureRegistry::Active && KodCuProcessOf(X, Kind); });
	if (!Cu || !P)
	{
		CultureNote = LOCTEXT("CuNoProcess", "In dieser Region läuft kein Prozess dorthin.");
		Rebuild();
		return false;
	}
	const int32 Rate = P->Rate + Delta;
	const bool bOk = Cu->SetRate(P->Id, Rate);
	CultureNote = bOk ? FText::Format(LOCTEXT("CuRateSet", "Prozessrate: {0} im Jahr."), KodCuPermille(Rate)) : Cu->GetMessage();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::FoundCultureInstitution()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const FKodCultureView V = Cu ? Cu->View() : FKodCultureView();
	const FKodCultureRegion* R = V.FindRegion(GetCultureRegion());
	const uint32 Of = GetCultureEntry();
	const uint8 Kind = KodCuKind(CultureTab);
	if (!Cu || !R || Of == 0)
	{
		return 0;
	}
	const uint8 Institution = FKodCultureRegistry::InstitutionFor(Kind);
	FString Name = FString::Printf(TEXT("%s %s %s"), *FKodCultureRegistry::InstitutionName(Institution).ToString(), *V.Name(Kind, Of), *R->Name);
	for (int32 N = 2; V.Institutions.ContainsByPredicate([&Name](const FKodCultureInstitution& I) { return I.Name == Name; }); ++N)
	{
		Name = FString::Printf(TEXT("%s %s %s %d"), *FKodCultureRegistry::InstitutionName(Institution).ToString(), *V.Name(Kind, Of), *R->Name, N);
	}
	// One member per hundred inhabitants of the region.
	const uint32 Id = Cu->FoundInstitution(Name, Institution, R->Id, Of, R->People / 100);
	CultureNote = Id != 0 ? FText::Format(LOCTEXT("CuFounded", "{0} gegründet. Sie stärkt Prozesse zu {1} in {2}."), FText::FromString(Name),
		FText::FromString(V.Name(Kind, Of)), FText::FromString(R->Name)) : Cu->GetMessage();
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::CloseCultureInstitution(uint32 Institution)
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const bool bOk = Cu && Cu->CloseInstitution(Institution);
	CultureNote = bOk ? LOCTEXT("CuClosed", "Die Institution ist geschlossen.") : Cu ? Cu->GetMessage() : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::CycleCultureFreedom()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return false;
	}
	const uint8 Next = static_cast<uint8>((Cu->View().FreedomLevel + 1) % 4);
	const bool bOk = Cu->SetFreedom(Next);
	CultureNote = bOk ? FText::Format(LOCTEXT("CuFreedomSet", "Religionsfreiheit: {0}."), FKodCultureRegistry::FreedomName(Next)) : Cu->GetMessage();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ToggleCultureStateReligion()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return false;
	}
	const uint8 Saved = CultureTab;
	CultureTab = 1;
	const uint32 Religion = GetCultureEntry();
	CultureTab = Saved;
	const FKodCultureView V = Cu->View();
	const uint32 Next = V.StateReligion == Religion ? 0 : Religion;
	const bool bOk = Cu->SetStateReligion(Next);
	CultureNote = bOk ? (Next == 0 ? LOCTEXT("CuNoState", "Es gibt keine Staatsreligion mehr.")
		: FText::Format(LOCTEXT("CuStateSet", "{0} ist Staatsreligion."), FText::FromString(V.Name(FKodCultureRegistry::Religion, Next)))) : Cu->GetMessage();
	Rebuild();
	return bOk;
}

void SKodAtlasPanel::SetCultureHolidays(bool bOpen)
{
	bCultureHolidays = bOpen;
	Rebuild();
}

uint32 SKodAtlasPanel::AddCultureHoliday()
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return 0;
	}
	const FKodCultureView V = Cu->View();
	const uint8 Kind = KodCuKind(CultureTab);
	// Languages have no holidays: on the language tab the holiday belongs to the state.
	const uint8 OfKind = Kind == FKodCultureRegistry::Language ? FKodCultureRegistry::StateHoliday : Kind;
	const uint32 Of = OfKind == FKodCultureRegistry::StateHoliday ? 0 : GetCultureEntry();
	const FString Base = OfKind == FKodCultureRegistry::StateHoliday ? FString(TEXT("Tag des Staates")) : FString::Printf(TEXT("%s-Tag"), *V.Name(Kind, Of));
	FString Name = Base;
	for (int32 N = 2; V.Holidays.ContainsByPredicate([&Name, OfKind, Of](const FKodCultureHoliday& H) { return H.Name == Name && H.OfKind == OfKind && H.Of == Of; }); ++N)
	{
		Name = FString::Printf(TEXT("%s %d"), *Base, N);
	}
	// The first day of the first month without a holiday (else 1 January).
	int32 Month = 1;
	while (Month <= 12 && V.Holidays.ContainsByPredicate([Month](const FKodCultureHoliday& H) { return H.Month == Month; }))
	{
		++Month;
	}
	const uint32 Id = Cu->AddHoliday(Name, Month > 12 ? 1 : Month, 1, OfKind, Of);
	CultureNote = Id != 0 ? FText::Format(LOCTEXT("CuHolidayAdded", "Feiertag „{0}“ am {1} eingetragen."), FText::FromString(Name), KodCuDate(Month > 12 ? 1 : Month, 1))
		: Cu->GetMessage();
	bCultureHolidays = true;
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::RemoveCultureHoliday(uint32 Holiday)
{
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	const bool bOk = Cu && Cu->RemoveHoliday(Holiday);
	CultureNote = bOk ? LOCTEXT("CuHolidayRemoved", "Der Feiertag ist gestrichen.") : Cu ? Cu->GetMessage() : FText::GetEmpty();
	Rebuild();
	return bOk;
}

TArray<TPair<FText, FText>> SKodAtlasPanel::GetCultureDetails() const
{
	TArray<TPair<FText, FText>> Rows;
	FKodCultureRegistry* Cu = ViewModel.IsValid() ? ViewModel->GetCultureRegistry() : nullptr;
	if (!Cu)
	{
		return Rows;
	}
	const FKodCultureView V = Cu->View();
	const uint8 Kind = KodCuKind(CultureTab);
	TArray<FKodCultureEntry> Sorted = V.Entries(Kind);
	Sorted.Sort([](const FKodCultureEntry& A, const FKodCultureEntry& B) { return A.National != B.National ? A.National > B.National : A.Id < B.Id; });
	int32 Others = 0;
	for (int32 I = 0; I < Sorted.Num(); ++I)
	{
		if (I < 2)
		{
			Rows.Add({FText::FromString(Sorted[I].Name), KodCuPercent(Sorted[I].National)});
		}
		else
		{
			Others += Sorted[I].National;
		}
	}
	const int32 Groups = Sorted.FilterByPredicate([](const FKodCultureEntry& E) { return E.National > 0; }).Num();
	switch (Kind)
	{
	case FKodCultureRegistry::Culture:
		Rows.Add({LOCTEXT("CuDOtherCultures", "Andere Kulturen"), KodCuPercent(Others)});
		Rows.Add({LOCTEXT("CuDGroups", "Kulturgruppen"), FText::AsNumber(Groups)});
		break;
	case FKodCultureRegistry::Religion:
	{
		int32 Sum = 0;
		for (const FKodCultureEntry& E : Sorted)
		{
			Sum += E.National;
		}
		Rows.Add({LOCTEXT("CuDOtherReligions", "Andere Religionen"), KodCuPercent(Others)});
		Rows.Add({LOCTEXT("CuDNoReligion", "Ohne Religion"), KodCuPercent(FMath::Max(0, 1000 - Sum))});
		break;
	}
	default:
		Rows.Add({LOCTEXT("CuDOtherLanguages", "Andere Sprachen"), KodCuPercent(Others)});
		Rows.Add({LOCTEXT("CuDOfficial", "Amtssprachen"), FText::AsNumber(V.Official.Num())});
		break;
	}
	Rows.Add({LOCTEXT("CuDInstitutions", "Institutionen"), FText::AsNumber(V.OpenInstitutions())});
	return Rows;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildCulturePanel()
{
	FKodCultureRegistry* Cu = ViewModel->GetCultureRegistry();
	const FKodCultureView V = Cu->View();
	const uint8 Kind = KodCuKind(CultureTab);
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("CuTitle", "Kultur & Religion")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetCultureOpen(false); })]
		]
	];
	// Tabs (mockup: Kulturen, Religion, Sprachen).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("CuTabCultures", "Kulturen"), LOCTEXT("CuTabReligion", "Religion"), LOCTEXT("CuTabLanguages", "Sprachen")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetCultureTab(Index); }, CultureTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodCuNote(V.Error, true)];
		return Box;
	}

	// Indicators I–IV (mockup).
	const TSharedRef<SVerticalBox> Ind = SNew(SVerticalBox);
	Ind->AddSlot().AutoHeight()[KodCuBar(LOCTEXT("CuI", "I"), LOCTEXT("CuIDiversity", "Kulturelle Vielfalt"), V.Diversity)];
	Ind->AddSlot().AutoHeight()[KodCuBar(LOCTEXT("CuII", "II"), LOCTEXT("CuIMulti", "Mehrsprachigkeit (mindestens zwei Sprachen)"), V.Multilingual)];
	Ind->AddSlot().AutoHeight()[KodCuBar(LOCTEXT("CuIII", "III"), LOCTEXT("CuIFreedom", "Religionsfreiheit"), V.Freedom)];
	Ind->AddSlot().AutoHeight()[KodCuBar(LOCTEXT("CuIV", "IV"), LOCTEXT("CuIIntegration", "Integration (Amtssprache gesprochen)"), V.Integration)];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuIndicators", "Indikatoren"), Ind)];

	// Details (mockup: two largest, others, groups, institutions).
	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	for (const TPair<FText, FText>& Row : GetCultureDetails())
	{
		Details->AddSlot().AutoHeight()[KodCuRow(Row.Key, Row.Value)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuDetails", "Details"), Details)];

	// Shares in the selected region; multiple membership lets cultures and languages exceed 100 %.
	const FKodCultureRegion* Region = V.FindRegion(GetCultureRegion());
	const uint32 Selected = GetCultureEntry();
	const TSharedRef<SVerticalBox> Shares = SNew(SVerticalBox);
	if (Region)
	{
		Shares->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(LOCTEXT("CuRegion", "Region"), FText::FromString(Region->Name), false, 170.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuNextRegion", "Nächste"), [this]() { CycleCultureRegion(); }, false, V.Regions.Num() > 1)]
		];
	}
	if (Region)
	{
		Shares->AddSlot().AutoHeight()[KodCuRow(LOCTEXT("CuPeople", "Einwohner"), FText::AsNumber(Region->People))];
	}
	for (const FKodCultureEntry& E : V.Entries(Kind))
	{
		const int32 Local = Region ? Region->Share(Kind, E.Id) : 0;
		Shares->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(FText::FromString(E.Name), [this, Id = E.Id]() { SelectCultureEntry(Id); }, E.Id == Selected)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
			[SNew(SBox).WidthOverride(150.f).HAlign(HAlign_Right)
				[SNew(STextBlock).Text(FText::Format(LOCTEXT("CuShareVal", "hier {0} · ges. {1}"), KodCuPercent(Local), KodCuPercent(E.National)))
					.Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
		];
	}
	if (V.Entries(Kind).Num() == 0)
	{
		Shares->AddSlot().AutoHeight()[KodCuNote(LOCTEXT("CuNoEntries", "Noch nichts definiert."))];
	}
	if (Region && Kind != FKodCultureRegistry::Religion && Region->Sum(Kind) > 1000)
	{
		Shares->AddSlot().AutoHeight().Padding(2.f, 3.f)[KodCuNote(Kind == FKodCultureRegistry::Language
			? FText::Format(LOCTEXT("CuMultiLang", "Mehrfachzugehörigkeit: zusammen {0}, mindestens {1} der Einwohner sprechen zwei Sprachen."),
				KodCuPercent(Region->Sum(Kind)), KodCuPercent(Region->Sum(Kind) - 1000))
			: FText::Format(LOCTEXT("CuMultiCult", "Mehrfachzugehörigkeit: zusammen {0}, mindestens {1} der Einwohner gehören zwei Kulturen an."),
				KodCuPercent(Region->Sum(Kind)), KodCuPercent(Region->Sum(Kind) - 1000)))];
	}
	if (const FKodCultureEntry* E = V.Find(Kind, Selected))
	{
		if (Kind == FKodCultureRegistry::Culture)
		{
			Shares->AddSlot().AutoHeight().Padding(0.f, 3.f, 0.f, 0.f)[KodCuRow(LOCTEXT("CuTraditions", "Traditionen"), E->Traditions.Num() > 0
				? FText::FromString(FString::Join(E->Traditions, TEXT(", "))) : LOCTEXT("CuNone", "–"))];
		}
		else if (Kind == FKodCultureRegistry::Religion)
		{
			const bool bState = V.StateReligion == E->Id;
			Shares->AddSlot().AutoHeight().Padding(0.f, 3.f, 0.f, 0.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(LOCTEXT("CuStateReligion", "Staatsreligion"), bState ? LOCTEXT("CuYes", "ja") : LOCTEXT("CuNo", "nein"), false, 60.f)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(bState ? LOCTEXT("CuStateOff", "aufheben") : LOCTEXT("CuStateOn", "erheben"),
					[this]() { ToggleCultureStateReligion(); })]
			];
		}
		else
		{
			Shares->AddSlot().AutoHeight().Padding(0.f, 3.f, 0.f, 0.f)[KodCuRow(LOCTEXT("CuOfficial", "Amtssprache"), E->bOfficial ? LOCTEXT("CuYes", "ja") : LOCTEXT("CuNo", "nein"))];
		}
	}
	if (Kind == FKodCultureRegistry::Religion)
	{
		Shares->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(LOCTEXT("CuFreedom", "Religionsfreiheit"), FKodCultureRegistry::FreedomName(V.FreedomLevel),
				V.FreedomLevel == FKodCultureRegistry::Suppressed, 100.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuChange", "ändern"), [this]() { CycleCultureFreedom(); }, false, true,
				LOCTEXT("CuFreedomTip", "frei → toleriert → Staatskirche → unterdrückt; Staatskirche und Unterdrückung brauchen eine Staatsreligion"))]
		];
	}
	const FText SharesTitle = Kind == FKodCultureRegistry::Religion ? LOCTEXT("CuReligions", "Religionen")
		: Kind == FKodCultureRegistry::Language ? LOCTEXT("CuLanguageShares", "Sprachanteile") : LOCTEXT("CuCultures", "Kulturen");
	Box->AddSlot().AutoHeight()[Section(SharesTitle, Shares)];

	// "Sprache bearbeiten": official status and the rate of processes toward the language.
	if (bCultureEdit && Kind == FKodCultureRegistry::Language)
	{
		const FKodCultureEntry* E = V.Find(Kind, Selected);
		const TSharedRef<SVerticalBox> Edit = SNew(SVerticalBox);
		Edit->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(LOCTEXT("CuOfficial", "Amtssprache"), E && E->bOfficial ? LOCTEXT("CuYes", "ja") : LOCTEXT("CuNo", "nein"), false, 60.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuToggleOfficial", "umschalten"), [this]() { ToggleCultureOfficial(); }, false, E != nullptr)]
		];
		Edit->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(LOCTEXT("CuRate", "Prozessrate"), FText::Format(LOCTEXT("CuMaxRate", "höchstens {0}"), KodCuPermille(V.MaxRate)), false, 100.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuMinus", "−1 ‰"), [this]() { StepCultureRate(-1); })]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuPlus", "+1 ‰"), [this]() { StepCultureRate(1); })]
		];
		Edit->AddSlot().AutoHeight().Padding(2.f)[KodCuNote(LOCTEXT("CuEditNote",
			"Eine Amtssprache beschleunigt Spracherwerb und Sprachwechsel um ein Viertel und zählt für die Integration."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuEdit", "Sprache bearbeiten"), Edit)];
	}

	// Processes of the tab in the region (the only way shares change) and their trace.
	const TSharedRef<SVerticalBox> Procs = SNew(SVerticalBox);
	int32 Shown = 0;
	for (const FKodCultureProcess& P : V.Processes)
	{
		if (!Region || P.Region != Region->Id || !KodCuProcessOf(P, Kind))
		{
			continue;
		}
		++Shown;
		const bool bActive = P.Status == FKodCultureRegistry::Active;
		Procs->AddSlot().AutoHeight().Padding(0.f, 2.f, 0.f, 0.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(KodCuProcessLabel(V, P)).Font(KodStyle::Font(10, true)).ColorAndOpacity(bActive ? KodStyle::Text : KodStyle::TextDim).WrapTextAt(300.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuStop", "beenden"), [this, Id = P.Id]() { StopCultureProcess(Id); }, false, bActive)]
		];
		Procs->AddSlot().AutoHeight()[KodCuNote(bActive
			? FText::Format(LOCTEXT("CuProcActive", "seit {0} · {1} im Jahr, wirksam {2} · bisher {3} der Einwohner"), KodCuYear(P.Started), KodCuPermille(P.Rate),
				KodCuPermille(P.Effective), KodCuPermille(P.Moved))
			: FText::Format(LOCTEXT("CuProcEnded", "{0} {1} · {2} der Einwohner"), FKodCultureRegistry::StatusName(P.Status), KodCuYear(P.Ended), KodCuPermille(P.Moved)))];
		// Trace: the newest steps of the process.
		TArray<FString> Trace;
		for (int32 I = V.Steps.Num() - 1; I >= 0 && Trace.Num() < 3; --I)
		{
			if (V.Steps[I].Process == P.Id)
			{
				Trace.Add(FString::Printf(TEXT("%d: %d ‰"), V.Steps[I].Year, V.Steps[I].Moved));
			}
		}
		if (Trace.Num() > 0)
		{
			Procs->AddSlot().AutoHeight()[KodCuNote(FText::Format(LOCTEXT("CuTrace", "Verlauf {0}"), FText::FromString(FString::Join(Trace, TEXT(" · ")))))];
		}
	}
	if (Shown == 0)
	{
		Procs->AddSlot().AutoHeight()[KodCuNote(LOCTEXT("CuNoProcesses", "In dieser Region läuft kein Prozess. Zugehörigkeiten ändern sich nur über Prozesse."))];
	}
	const FText StartLabel = Kind == FKodCultureRegistry::Religion ? LOCTEXT("CuStartConversion", "Konversion fördern")
		: Kind == FKodCultureRegistry::Language ? LOCTEXT("CuStartAcquisition", "Spracherwerb fördern") : LOCTEXT("CuStartAssimilation", "Assimilation fördern");
	Procs->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(StartLabel, [this]() { StartCultureProcess(); }, false, Region != nullptr && Selected != 0,
		LOCTEXT("CuStartTip", "Startet in der Region einen Prozess zur gewählten Gruppe (1 % im Jahr)"))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuProcesses", "Prozesse"), Procs)];

	// Institutions of the tab in the region.
	const TSharedRef<SVerticalBox> Inst = SNew(SVerticalBox);
	const uint8 InstKind = FKodCultureRegistry::InstitutionFor(Kind);
	for (const FKodCultureInstitution& I : V.Institutions)
	{
		if (!Region || I.Region != Region->Id || I.Kind != InstKind || I.bClosed)
		{
			continue;
		}
		Inst->AddSlot().AutoHeight()
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(FText::FromString(I.Name), FText::Format(LOCTEXT("CuMembers", "{0} Mitgl."), FText::AsNumber(I.Members)), false, 90.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuClose", "schließen"), [this, Id = I.Id]() { CloseCultureInstitution(Id); })]
		];
	}
	if (Inst->NumSlots() == 0)
	{
		Inst->AddSlot().AutoHeight()[KodCuNote(LOCTEXT("CuNoInst", "Keine Institution dieser Art in der Region."))];
	}
	Inst->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(FText::Format(LOCTEXT("CuFound", "{0} gründen"), FKodCultureRegistry::InstitutionName(InstKind)),
		[this]() { FoundCultureInstitution(); }, false, Region != nullptr && Selected != 0)];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuInstitutions", "Institutionen"), Inst)];

	// Actions (mockup: Kultur erstellen, Religion erstellen, Sprache bearbeiten).
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("CuNewCulture", "Kultur erstellen"), [this]() { CreateCultureEntry(FKodCultureRegistry::Culture); })];
	Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("CuNewReligion", "Religion erstellen"), [this]() { CreateCultureEntry(FKodCultureRegistry::Religion); })];
	Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("CuEditLanguage", "Sprache bearbeiten"), [this]() { EditCultureLanguage(); }, bCultureEdit)];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuActions", "Aktionen"), Actions)];

	// Holidays (footer).
	if (bCultureHolidays)
	{
		const TSharedRef<SVerticalBox> Days = SNew(SVerticalBox);
		for (const FKodCultureHoliday& H : V.Holidays)
		{
			const FText Owner = H.OfKind == FKodCultureRegistry::StateHoliday ? LOCTEXT("CuStateHoliday", "Staat") : FText::FromString(V.Name(H.OfKind, H.Of));
			Days->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodCuRow(FText::Format(LOCTEXT("CuHolidayLabel", "{0} · {1}"), KodCuDate(H.Month, H.Day), FText::FromString(H.Name)), Owner, false, 110.f)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("CuRemove", "×"), [this, Id = H.Id]() { RemoveCultureHoliday(Id); })]
			];
		}
		if (V.Holidays.Num() == 0)
		{
			Days->AddSlot().AutoHeight()[KodCuNote(LOCTEXT("CuNoHolidays", "Keine Feiertage."))];
		}
		Days->AddSlot().AutoHeight().Padding(0.f, 3.f)[MakeButton(Kind == FKodCultureRegistry::Language ? LOCTEXT("CuAddStateHoliday", "Staatsfeiertag hinzufügen")
			: FText::Format(LOCTEXT("CuAddHoliday", "Feiertag für {0} hinzufügen"), FText::FromString(V.Name(Kind, Selected))), [this]() { AddCultureHoliday(); })];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("CuHolidays", "Feiertage"), Days)];
	}

	const FText Message = !CultureNote.IsEmpty() ? CultureNote : Cu->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodCuNote(Message)];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodCuNote(LOCTEXT("CuInconsistent", "Die Kulturdaten sind widersprüchlich."), true)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("CuHolidaysBtn", "Feiertage"), [this]() { SetCultureHolidays(!bCultureHolidays); }, bCultureHolidays, true,
		LOCTEXT("CuHolidaysTip", "Feiertage der Kulturen, Religionen und des Staates"))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
