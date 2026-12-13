// F-09 (#19): dynasties panel of the atlas (mockup f09): family tree with
// details and actions, succession (titles, heir list, regency, history,
// "Nachfolge simulieren") and biographies. Every rule lives in kod-dynasty
// (FKodDynastyRegistry); this file only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodDynastyRegistry.h"
#include "KodStyle.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	TSharedRef<STextBlock> KodDynNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	FText KodDynYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	/** "1871–1936" or "* 1871". */
	FText KodDynLife(const FKodDynastyMember& M)
	{
		return M.Death.IsSet() ? FText::Format(LOCTEXT("DyLifeDead", "{0}–{1}"), KodDynYear(M.Birth), KodDynYear(M.Death.GetValue()))
			: FText::Format(LOCTEXT("DyLifeAlive", "* {0}, {1} J."), KodDynYear(M.Birth), FText::AsNumber(M.Age));
	}

	/** House name without "Haus " for generated children. */
	FString KodDynSurname(const FKodDynastyView& V, uint32 House)
	{
		const FKodDynastyHouse* H = V.FindHouse(House);
		FString Name = H ? H->Name : FString();
		Name.RemoveFromStart(TEXT("Haus "));
		Name.RemoveFromStart(TEXT("von "));
		return Name;
	}
}

void SKodAtlasPanel::SetDynastyOpen(bool bOpen)
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	CloseAllPanels();
	bDynasty = bOpen && Dyn && Dyn->IsValid();
	bDynastyPreview = false;
	DynastyNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetDynastyTab(uint8 Tab)
{
	DynastyTab = FMath::Min<uint8>(Tab, 2);
	Rebuild();
}

uint32 SKodAtlasPanel::GetDynastyHouse() const
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	if (!Dyn)
	{
		return 0;
	}
	const FKodDynastyView V = Dyn->View();
	if (V.FindHouse(DynastyHouse))
	{
		return DynastyHouse;
	}
	return V.Houses.Num() > 0 ? V.Houses[0].Id : 0;
}

void SKodAtlasPanel::SetDynastyHouse(uint32 House)
{
	DynastyHouse = House;
	DynastyMember = 0;
	bDynastyPreview = false;
	Rebuild();
}

uint32 SKodAtlasPanel::GetDynastyMember() const
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	if (!Dyn)
	{
		return 0;
	}
	const FKodDynastyView V = Dyn->View();
	if (V.FindMember(DynastyMember))
	{
		return DynastyMember;
	}
	const uint32 Head = V.HeadOf(GetDynastyHouse());
	return Head != 0 ? Head : (V.Members.Num() > 0 ? V.Members[0].Id : 0);
}

void SKodAtlasPanel::SelectDynastyMember(uint32 Member)
{
	DynastyMember = Member;
	DynastyNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetDynastyTitle() const
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	if (!Dyn)
	{
		return 0;
	}
	const FKodDynastyView V = Dyn->View();
	if (V.FindTitle(DynastyTitle))
	{
		return DynastyTitle;
	}
	// The highest title of the house's head, else the first title.
	const FKodDynastyMember* Head = V.FindMember(V.HeadOf(GetDynastyHouse()));
	const FKodDynastyTitle* Best = nullptr;
	for (const FKodDynastyTitle& T : V.Titles)
	{
		if (Head && T.Holder == Head->Id && (!Best || T.Rank > Best->Rank))
		{
			Best = &T;
		}
	}
	return Best ? Best->Id : (V.Titles.Num() > 0 ? V.Titles[0].Id : 0);
}

void SKodAtlasPanel::SelectDynastyTitle(uint32 Title)
{
	DynastyTitle = Title;
	bDynastyPreview = false;
	DynastyNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SimulateDynastySuccession()
{
	bDynastyPreview = true;
	DynastyTab = 1;
	Rebuild();
}

bool SKodAtlasPanel::CycleDynastyRule()
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	const uint32 TitleId = GetDynastyTitle();
	const FKodDynastyView V = Dyn ? Dyn->View() : FKodDynastyView();
	const FKodDynastyTitle* T = V.FindTitle(TitleId);
	if (!Dyn || !T)
	{
		DynastyNote = LOCTEXT("DyNoTitle", "Kein Titel gewählt.");
		Rebuild();
		return false;
	}
	const uint8 Next = static_cast<uint8>((T->Rule + 1) % FKodDynastyRegistry::RuleCount);
	const bool bOk = Dyn->SetRule(TitleId, Next);
	bDynastyPreview = false;
	DynastyNote = bOk ? FText::Format(LOCTEXT("DyRuleSet", "{0} folgt jetzt: {1}"), FText::FromString(T->Name), FKodDynastyRegistry::RuleName(Next))
		: Dyn->GetMessage();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::GrantDynastyTitle()
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	const uint32 TitleId = GetDynastyTitle();
	const uint32 Member = GetDynastyMember();
	if (!Dyn || TitleId == 0 || Member == 0)
	{
		DynastyNote = LOCTEXT("DyNoGrant", "Titel und Person wählen.");
		Rebuild();
		return false;
	}
	const bool bOk = Dyn->Grant(TitleId, Member);
	const FKodDynastyView V = Dyn->View();
	DynastyNote = bOk ? FText::Format(LOCTEXT("DyGranted", "{0} erhält {1}."), V.MemberName(Member),
		FText::FromString(V.FindTitle(TitleId) ? V.FindTitle(TitleId)->Name : FString())) : Dyn->GetMessage();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::AddDynastyChild()
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	const FKodDynastyView V = Dyn ? Dyn->View() : FKodDynastyView();
	const FKodDynastyMember* Parent = V.FindMember(GetDynastyMember());
	if (!Dyn || !Parent)
	{
		DynastyNote = LOCTEXT("DyNoParent", "Zuerst eine Person im Stammbaum wählen.");
		Rebuild();
		return 0;
	}
	const FKodDynastyMember* Spouse = Parent->Spouses.Num() > 0 ? V.FindMember(Parent->Spouses[0]) : nullptr;
	const uint32 Father = Parent->Sex == 0 ? Parent->Id : (Spouse && Spouse->Sex == 0 ? Spouse->Id : 0);
	const uint32 Mother = Parent->Sex == 1 ? Parent->Id : (Spouse && Spouse->Sex == 1 ? Spouse->Id : 0);
	const FKodDynastyMember* Line = V.FindMember(Father != 0 ? Father : Mother);
	const uint32 House = Line && Line->Dynasty != 0 ? Line->Dynasty : Parent->Dynasty;
	static const TCHAR* const Sons[] = {TEXT("Heinrich"), TEXT("Wilhelm"), TEXT("Albrecht"), TEXT("Georg"), TEXT("Maximilian"), TEXT("Johann")};
	static const TCHAR* const Daughters[] = {TEXT("Luise"), TEXT("Charlotte"), TEXT("Viktoria"), TEXT("Mathilde"), TEXT("Auguste"), TEXT("Helene")};
	const int32 N = V.Members.Num();
	const uint8 Sex = static_cast<uint8>(N % 2);
	const FString Given = Sex == 0 ? Sons[(N / 2) % 6] : Daughters[(N / 2) % 6];
	const FString Surname = KodDynSurname(V, House);
	const uint32 Id = Dyn->AddMember(Surname.IsEmpty() ? Given : Given + TEXT(" ") + Surname, Sex, V.Year, House, Father, Mother);
	DynastyNote = Id != 0 ? FText::Format(LOCTEXT("DyChild", "{0} wurde {1} geboren."), Dyn->View().MemberName(Id), KodDynYear(V.Year)) : Dyn->GetMessage();
	if (Id != 0)
	{
		DynastyMember = Id;
	}
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::AbdicateDynastyTitle()
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	const uint32 TitleId = GetDynastyTitle();
	if (!Dyn || TitleId == 0)
	{
		return false;
	}
	const bool bOk = Dyn->Abdicate(TitleId);
	bDynastyPreview = false;
	const FKodDynastyView V = Dyn->View();
	const FKodDynastyTitle* T = V.FindTitle(TitleId);
	DynastyNote = !bOk ? Dyn->GetMessage()
		: T && T->Holder != 0 ? FText::Format(LOCTEXT("DyAbdicated", "Abdankung: {0} folgt nach."), V.MemberName(T->Holder))
		: LOCTEXT("DyAbdicatedCrisis", "Abdankung: kein rechtmäßiger Erbe – Nachfolgekrise.");
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::SetDynastyRegent()
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	const uint32 TitleId = GetDynastyTitle();
	const uint32 Member = GetDynastyMember();
	if (!Dyn || TitleId == 0 || Member == 0)
	{
		return false;
	}
	const bool bOk = Dyn->SetRegent(TitleId, Member);
	DynastyNote = bOk ? FText::Format(LOCTEXT("DyRegentSet", "{0} führt die Regentschaft."), Dyn->View().MemberName(Member)) : Dyn->GetMessage();
	Rebuild();
	return bOk;
}

TArray<FText> SKodAtlasPanel::GetDynastyDetails() const
{
	FKodDynastyRegistry* Dyn = ViewModel.IsValid() ? ViewModel->GetDynastyRegistry() : nullptr;
	if (!Dyn)
	{
		return {};
	}
	const FKodDynastyView V = Dyn->View();
	const FKodDynastyHouse* House = V.FindHouse(GetDynastyHouse());
	const FKodDynastyTitle* T = V.FindTitle(GetDynastyTitle());
	return {
		House ? FText::FromString(House->Name) : LOCTEXT("DyNone", "–"),
		V.MemberName(V.HeadOf(House ? House->Id : 0)),
		T ? FKodDynastyRegistry::RuleName(T->Rule) : LOCTEXT("DyNone", "–"),
		T && T->Regent != 0 ? V.MemberName(T->Regent) : LOCTEXT("DyNoRegent", "Nicht besetzt"),
		FText::AsNumber(T ? T->Heirs.Num() : 0),
	};
}

TSharedRef<SWidget> SKodAtlasPanel::BuildDynastyPanel()
{
	FKodDynastyRegistry* Dyn = ViewModel->GetDynastyRegistry();
	const FKodDynastyView V = Dyn->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("DyTitle", "Dynastien")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetDynastyOpen(false); })]
		]
	];
	// Tabs (mockup: Stammbaum, Erbfolge, Biografie).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("DyTabTree", "Stammbaum"), LOCTEXT("DyTabSuccession", "Erbfolge"), LOCTEXT("DyTabBio", "Biografie")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetDynastyTab(Index); }, DynastyTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty() || V.Houses.Num() == 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodDynNote(!V.Error.IsEmpty() ? V.Error
			: LOCTEXT("DyEmpty", "Noch keine Dynastie. Gründe ein Haus, um Stammbaum und Erbfolge zu führen."), !V.Error.IsEmpty())];
		return Box;
	}
	const uint32 HouseId = GetDynastyHouse();
	const FKodDynastyHouse* House = V.FindHouse(HouseId);
	const uint32 Selected = GetDynastyMember();
	const FKodDynastyMember* Sel = V.FindMember(Selected);
	const uint32 TitleId = GetDynastyTitle();
	const FKodDynastyTitle* Title = V.FindTitle(TitleId);

	if (DynastyTab == 0)
	{
		// House switch.
		const int32 HouseIndex = V.Houses.IndexOfByPredicate([HouseId](const FKodDynastyHouse& H) { return H.Id == HouseId; });
		auto StepHouse = [this, Ids = [&V]() { TArray<uint32> L; for (const FKodDynastyHouse& H : V.Houses) { L.Add(H.Id); } return L; }(), HouseIndex](int32 Delta)
		{
			return [this, Ids, HouseIndex, Delta]()
			{
				const int32 N = Ids.Num();
				SetDynastyHouse(Ids[((HouseIndex + Delta) % N + N) % N]);
			};
		};
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("DyPrev", "<"), StepHouse(-1))]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Center).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(FText::FromString(House->Name)).Font(KodStyle::Font(12, true)).ColorAndOpacity(KodStyle::Text)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("DyNext", ">"), StepHouse(1))]
		];

		// Family tree: roots are members without parents in this house; descendants indented by generation.
		const TSharedRef<SVerticalBox> Tree = SNew(SVerticalBox);
		TSet<uint32> Shown;
		TFunction<void(uint32, int32)> AddLine;
		AddLine = [&](uint32 Id, int32 Depth)
		{
			const FKodDynastyMember* M = V.FindMember(Id);
			if (!M || Shown.Contains(Id) || Depth > 12)
			{
				return;
			}
			Shown.Add(Id);
			FString Prefix;
			for (int32 D = 1; D < Depth; ++D)
			{
				Prefix += TEXT("   ");
			}
			if (Depth > 0)
			{
				Prefix += TEXT("- ");
			}
			FText Spouse = FText::GetEmpty();
			if (M->Spouses.Num() > 0)
			{
				Spouse = FText::Format(LOCTEXT("DySpouse", "  & {0}"), V.MemberName(M->Spouses[0]));
			}
			const FText Label = FText::Format(LOCTEXT("DyTreeLine", "{0}{1} ({2}){3}"), FText::FromString(Prefix), FText::FromString(M->Name), KodDynLife(*M), Spouse);
			const bool bHolder = M->Titles.Num() > 0;
			const FText Tip = bHolder ? FText::Format(LOCTEXT("DyTreeTip", "Titelträger: {0}"), FText::FromString(V.FindTitle(M->Titles[0]) ? V.FindTitle(M->Titles[0])->Name : FString()))
				: FText::GetEmpty();
			Tree->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(Label, [this, Id]() { SelectDynastyMember(Id); }, Id == Selected, true, Tip)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f)
				[SNew(STextBlock).Text(bHolder ? LOCTEXT("DyHolderMark", "Titel") : !M->bAlive ? LOCTEXT("DyDeadMark", "verst.") : FText::GetEmpty())
					.Font(KodStyle::Font(9, true)).ColorAndOpacity(bHolder ? KodStyle::Brass : KodStyle::TextDim)]
			];
			TArray<const FKodDynastyMember*> Kids;
			for (uint32 C : M->Children)
			{
				if (const FKodDynastyMember* K = V.FindMember(C))
				{
					Kids.Add(K);
				}
			}
			Kids.Sort([](const FKodDynastyMember& A, const FKodDynastyMember& B) { return A.Birth < B.Birth || (A.Birth == B.Birth && A.Id < B.Id); });
			for (const FKodDynastyMember* K : Kids)
			{
				AddLine(K->Id, Depth + 1);
			}
		};
		for (uint32 Id : House->Members)
		{
			const FKodDynastyMember* M = V.FindMember(Id);
			const FKodDynastyMember* F = M ? V.FindMember(M->Father) : nullptr;
			const FKodDynastyMember* Mo = M ? V.FindMember(M->Mother) : nullptr;
			const bool bRoot = M && (!F || F->Dynasty != HouseId) && (!Mo || Mo->Dynasty != HouseId);
			if (bRoot)
			{
				AddLine(Id, 0);
			}
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyHierarchy", "Hierarchie / Struktur"), Tree)];

		// Details (mockup: Haus, Oberhaupt, Erbfolge, Regent, Ansprüche).
		const TArray<FText> D = GetDynastyDetails();
		const FText DetailLabels[] = {LOCTEXT("DyDHouse", "Haus"), LOCTEXT("DyDHead", "Oberhaupt"), LOCTEXT("DyDLaw", "Erbfolge"),
			LOCTEXT("DyDRegent", "Regent"), LOCTEXT("DyDClaims", "Ansprüche")};
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (int32 I = 0; I < D.Num() && I < 5; ++I)
		{
			Details->AddSlot().AutoHeight()[Row(DetailLabels[I], D[I])];
		}
		if (Sel)
		{
			Details->AddSlot().AutoHeight()[Row(LOCTEXT("DyDSelected", "Auswahl"), FText::Format(LOCTEXT("DyDSelVal", "{0} ({1})"), FText::FromString(Sel->Name), KodDynLife(*Sel)))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyDetails", "Details"), Details)];

		// Actions (mockup: Mitglied hinzufügen, Titel zuweisen, Erbenliste).
		const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		const bool bVacant = Title && Title->Holder == 0;
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("DyAdd", "Mitglied hinzufügen"), [this]() { AddDynastyChild(); }, false, Sel && Sel->bAlive,
			LOCTEXT("DyAddTip", "Kind der gewählten Person (und ihres Ehepartners), geboren im laufenden Jahr"))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("DyGrant", "Titel zuweisen"), [this]() { GrantDynastyTitle(); }, false, bVacant && Sel && Sel->bAlive,
			LOCTEXT("DyGrantTip", "Vergibt den gewählten unbesetzten Titel an die gewählte Person (Wahl oder Ende einer Nachfolgekrise)"))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("DyHeirs", "Erbenliste"), [this]() { SetDynastyTab(1); })];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("DyBio", "Biografie"), [this]() { SetDynastyTab(2); })];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyActions", "Aktionen"), Actions)];
	}
	else if (DynastyTab == 1)
	{
		// Titles.
		const TSharedRef<SVerticalBox> Titles = SNew(SVerticalBox);
		for (const FKodDynastyTitle& T : V.Titles)
		{
			const FText Label = FText::Format(LOCTEXT("DyTitleLine", "{0} · {1}"), FText::FromString(T.Name),
				T.Holder != 0 ? V.MemberName(T.Holder) : LOCTEXT("DyVacant", "unbesetzt"));
			Titles->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(Label, [this, Id = T.Id]() { SelectDynastyTitle(Id); }, T.Id == TitleId)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f)
				[SNew(STextBlock).Text(T.bCrisis ? LOCTEXT("DyCrisisMark", "Krise") : FText::GetEmpty()).Font(KodStyle::Font(9, true)).ColorAndOpacity(KodStyle::Warning)]
			];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyTitles", "Titel"), Titles)];
		if (!Title)
		{
			Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodDynNote(LOCTEXT("DyNoTitles", "Noch keine Titel."))];
		}
		else
		{
			const FKodDynastyMember* Holder = V.FindMember(Title->Holder);
			const TSharedRef<SVerticalBox> Info = SNew(SVerticalBox);
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyRank", "Rang"), FKodDynastyRegistry::RankName(Title->Rank))];
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyLaw", "Erbfolgegesetz"), FKodDynastyRegistry::RuleName(Title->Rule))];
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyHolder", "Träger"), Holder ? FText::Format(LOCTEXT("DyHolderVal", "{0} ({1} J.)"),
				FText::FromString(Holder->Name), FText::AsNumber(Holder->Age)) : LOCTEXT("DyVacant", "unbesetzt"), Holder == nullptr)];
			// Regency (mockup: Regentschaft).
			const bool bMinor = Holder && Holder->Age < FKodDynastyRegistry::MajorityAge;
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyRegency", "Regentschaft"), Title->Regent != 0
				? FText::Format(LOCTEXT("DyRegencyVal", "{0} bis zur Volljährigkeit"), V.MemberName(Title->Regent))
				: bMinor ? LOCTEXT("DyRegencyMissing", "fehlt – minderjähriger Träger") : LOCTEXT("DyNoRegent", "Nicht besetzt"), bMinor && Title->Regent == 0)];
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyState", "Lage"), Title->bCrisis ? LOCTEXT("DyCrisis", "Nachfolgekrise") : LOCTEXT("DyStable", "gesichert"), Title->bCrisis)];
			Box->AddSlot().AutoHeight()[Section(FText::FromString(Title->Name), Info)];

			// Heir list.
			const TSharedRef<SVerticalBox> Heirs = SNew(SVerticalBox);
			int32 Rank = 0;
			for (uint32 H : Title->Heirs)
			{
				const FKodDynastyMember* M = V.FindMember(H);
				++Rank;
				Heirs->AddSlot().AutoHeight()
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().AutoWidth().Padding(2.f)
					[SNew(SBox).WidthOverride(24.f)[SNew(STextBlock).Text(FText::Format(LOCTEXT("DyHeirRank", "{0}."), FText::AsNumber(Rank))).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]]
					+ SHorizontalBox::Slot().FillWidth(1.f)
					[MakeButton(M ? FText::Format(LOCTEXT("DyHeirLine", "{0} ({1} J.)"), FText::FromString(M->Name), FText::AsNumber(M->Age)) : V.MemberName(H),
						[this, H]() { SelectDynastyMember(H); }, H == Selected)]
				];
			}
			if (Title->Heirs.Num() == 0)
			{
				Heirs->AddSlot().AutoHeight().Padding(2.f)[KodDynNote(Title->Rule == FKodDynastyRegistry::Elective
					? LOCTEXT("DyElective", "Wahlmonarchie: kein Erbe von Rechts wegen, der Titel wird neu vergeben.")
					: LOCTEXT("DyNoHeirs", "Kein rechtmäßiger Erbe – beim Tod des Trägers droht eine Nachfolgekrise."), true)];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyHeirList", "Erbenliste"), Heirs)];

			// Succession preview.
			if (bDynastyPreview)
			{
				const TSharedRef<SVerticalBox> Sim = SNew(SVerticalBox);
				if (Title->bHasPreview)
				{
					Sim->AddSlot().AutoHeight()[Row(LOCTEXT("DySimHeir", "Nachfolger"), Title->PreviewHeir != 0 ? V.MemberName(Title->PreviewHeir) : LOCTEXT("DyNobody", "niemand"), Title->PreviewHeir == 0)];
					Sim->AddSlot().AutoHeight()[Row(LOCTEXT("DySimRegent", "Regent"), Title->PreviewRegent != 0 ? V.MemberName(Title->PreviewRegent) : LOCTEXT("DyNotNeeded", "nicht nötig"))];
					Sim->AddSlot().AutoHeight()[Row(LOCTEXT("DySimCrisis", "Krise"), Title->bPreviewCrisis ? LOCTEXT("DyYes", "ja") : LOCTEXT("DyNo", "nein"), Title->bPreviewCrisis)];
				}
				Sim->AddSlot().AutoHeight().Padding(2.f)[KodDynNote(Title->bHasPreview
					? LOCTEXT("DySimNote", "Nur Vorschau, falls der Träger jetzt stirbt – nichts wurde geändert.")
					: LOCTEXT("DySimVacant", "Der Titel ist unbesetzt; es gibt keinen Träger, dessen Nachfolge sich simulieren ließe."))];
				Box->AddSlot().AutoHeight()[Section(LOCTEXT("DySim", "Nachfolge simulieren"), Sim)];
			}

			// Title history (never shortened).
			const TSharedRef<SVerticalBox> History = SNew(SVerticalBox);
			for (const FKodDynastyTenure& Ten : Title->History)
			{
				const FText Span = Ten.To.IsSet() ? FText::Format(LOCTEXT("DySpan", "{0}–{1}"), KodDynYear(Ten.From), KodDynYear(Ten.To.GetValue()))
					: FText::Format(LOCTEXT("DySpanOpen", "seit {0}"), KodDynYear(Ten.From));
				const FText How = FText::Format(LOCTEXT("DyHow", "{0}{1}"), Ten.Start == 1 ? LOCTEXT("DyInherited", "geerbt") : LOCTEXT("DyGrantedHow", "verliehen"),
					!Ten.End.IsSet() ? FText::GetEmpty() : Ten.End.GetValue() == 1 ? LOCTEXT("DyEndAbd", ", abgedankt") : LOCTEXT("DyEndDied", ", gestorben"));
				History->AddSlot().AutoHeight()[Row(Span, FText::Format(LOCTEXT("DyHistVal", "{0} ({1})"), V.MemberName(Ten.Member), How))];
			}
			if (Title->History.Num() == 0)
			{
				History->AddSlot().AutoHeight().Padding(2.f)[KodDynNote(LOCTEXT("DyNoHistory", "Noch nie vergeben."))];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyHistory", "Titelhistorie"), History)];

			const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("DySimulate", "Nachfolge simulieren"), [this]() { SimulateDynastySuccession(); }, bDynastyPreview)];
			Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("DyAbdicate", "Abdanken"), [this]() { AbdicateDynastyTitle(); }, false, Holder != nullptr,
				LOCTEXT("DyAbdicateTip", "Der Träger dankt ab; der erste Erbe folgt sofort nach"))];
			Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("DyGrant", "Titel zuweisen"), [this]() { GrantDynastyTitle(); }, false, Holder == nullptr && Sel && Sel->bAlive,
				LOCTEXT("DyGrantTip", "Vergibt den gewählten unbesetzten Titel an die gewählte Person (Wahl oder Ende einer Nachfolgekrise)"))];
			Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("DySetRegent", "Als Regent einsetzen"), [this]() { SetDynastyRegent(); }, false,
				bMinor && Sel && Sel->bAlive && Sel->Age >= FKodDynastyRegistry::MajorityAge && Sel->Id != Title->Holder,
				LOCTEXT("DySetRegentTip", "Die gewählte erwachsene Person führt die Regentschaft für den minderjährigen Träger"))];
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyActions", "Aktionen"), Actions)];
		}
	}
	else
	{
		// Biography of the selected member.
		if (!Sel)
		{
			Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodDynNote(LOCTEXT("DyNoSel", "Wähle eine Person im Stammbaum."))];
		}
		else
		{
			const TSharedRef<SVerticalBox> Info = SNew(SVerticalBox);
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyBLife", "Leben"), KodDynLife(*Sel))];
			const FKodDynastyHouse* SelHouse = V.FindHouse(Sel->Dynasty);
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyBHouse", "Haus"), SelHouse ? FText::FromString(SelHouse->Name) : LOCTEXT("DyNone", "–"))];
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyBParents", "Eltern"), FText::Format(LOCTEXT("DyBParentsVal", "{0} und {1}"), V.MemberName(Sel->Father), V.MemberName(Sel->Mother)))];
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyBSpouse", "Ehe"), Sel->Spouses.Num() > 0 ? V.MemberName(Sel->Spouses[0]) : LOCTEXT("DyUnmarried", "ledig oder verwitwet"))];
			Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyBChildren", "Kinder"), FText::AsNumber(Sel->Children.Num()))];
			if (!Sel->bAlive && Sel->Cause.IsSet())
			{
				Info->AddSlot().AutoHeight()[Row(LOCTEXT("DyBCause", "Todesursache"), FKodDynastyRegistry::CauseName(Sel->Cause.GetValue()))];
			}
			Box->AddSlot().AutoHeight()[Section(FText::FromString(Sel->Name), Info)];
			const TSharedRef<SVerticalBox> Events = SNew(SVerticalBox);
			for (const FKodDynastyLifeEvent& E : Dyn->Biography(Sel->Id))
			{
				Events->AddSlot().AutoHeight().Padding(2.f, 1.f)
				[SNew(STextBlock).Text(FKodDynastyRegistry::LifeEventText(E, V)).Font(KodStyle::Font(10))
					.ColorAndOpacity(E.Kind == FKodDynastyRegistry::Crisis ? KodStyle::Warning : KodStyle::Text).AutoWrapText(true).WrapTextAt(380.f)];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("DyEvents", "Lebensereignisse"), Events)];
		}
	}

	const FText Message = !DynastyNote.IsEmpty() ? DynastyNote : Dyn->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodDynNote(Message)];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodDynNote(LOCTEXT("DyInconsistent", "Die Dynastiedaten sind widersprüchlich."), true)];
	}
	// Footer (mockup: Erbfolge ändern).
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("DyChangeLaw", "Erbfolge ändern"), [this]() { CycleDynastyRule(); }, false, Title != nullptr,
		Title ? FText::Format(LOCTEXT("DyChangeLawTip", "{0}: nächstes Erbfolgegesetz (derzeit {1})"), FText::FromString(Title->Name), FKodDynastyRegistry::RuleName(Title->Rule))
			: FText::GetEmpty())];
	return Box;
}

#undef LOCTEXT_NAMESPACE
