#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodTreatyRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

// F-28 (#38): treaties, alliances and international organizations tied to the
// game (example world in the game year, one year per game year, game save);
// ratification before entry into force, expiring clauses, documented breaches
// acting on relations, organizations; and the panel of mockup f28 (Verträge,
// Bündnisse, Organisationen, Übersicht / Auswahl, Details, Vertrag, Parteien,
// Laufzeit, Status, Klausel hinzufügen, Partei einladen, Austritt, Vertrag
// vorschlagen, Vertragstitel, Ratifizieren).

namespace
{
	struct FKodTreatyFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodTreatyRegistry> Tr = MakeShared<FKodTreatyRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodTreatyUiTest");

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
			if (!VM->AttachTreaty(Tr))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodTreatyFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodTrHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodTrHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	// Rows of a value and a button (MakeButton: SBorder around SButton) whose value
	// slot is not vertically centred.
	int32 KodTrMisalignedRows(const TSharedRef<SWidget>& Widget)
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
			Count += KodTrMisalignedRows(Children->GetChildAt(Index));
		}
		return Count;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodTreatyCoreTest, "KingsOfDawn.Treaty.Rules",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodTreatyCoreTest::RunTest(const FString& Parameters)
{
	FKodTreatyRegistry R;
	if (!TestTrue(TEXT("create"), R.Create(1936)))
	{
		return false;
	}
	FKodTreatyView V = R.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty());
	TestEqual(TEXT("consistent"), V.Errors, 0);
	TestEqual(TEXT("states"), V.Parties.Num(), 5);
	TestEqual(TEXT("in force"), V.InForce, 3);
	TestEqual(TEXT("offer waiting"), V.Awaiting, 1);
	TestEqual(TEXT("clause kinds"), V.Kinds.Num(), 7);
	const uint32 Own = V.Own;
	// A new treaty binds nobody until every party ratified.
	const uint32 West = V.FindTitle(TEXT("Handelsabkommen mit dem Westbund"))->Parties[1];
	const uint32 Id = R.DraftTreaty(TEXT("Rechtehilfeabkommen"), {Own, West}, 4);
	TestTrue(TEXT("draft"), Id != 0);
	TestFalse(TEXT("no clause yet"), R.Propose(Id));
	TestTrue(TEXT("message"), R.GetMessage().ToString().Contains(TEXT("mindestens eine Klausel")));
	TestTrue(TEXT("transit"), R.AddClause(Id, FKodTreatyRegistry::Rights, FKodTreatyRegistry::Transit, 2));
	TestTrue(TEXT("trading post"), R.SetClause(Id, 0, FKodTreatyRegistry::TradingPost, 2));
	TestFalse(TEXT("too long"), R.SetClause(Id, 0, FKodTreatyRegistry::TradingPost, 5));
	TestTrue(TEXT("propose"), R.Propose(Id));
	V = R.View();
	TestEqual(TEXT("ratifying"), V.FindTreaty(Id)->Status, static_cast<uint8>(FKodTreatyRegistry::Ratifying));
	TestEqual(TEXT("own answer open"), V.FindTreaty(Id)->Open.Num(), 1);
	TestTrue(TEXT("ratify"), R.Ratify(Id, true));
	V = R.View();
	TestEqual(TEXT("in force"), V.FindTreaty(Id)->Status, static_cast<uint8>(FKodTreatyRegistry::InForce));
	TestEqual(TEXT("until"), V.FindTreaty(Id)->Until, 1940);
	// The clause ends after two years, the treaty goes on.
	TestTrue(TEXT("two years"), R.SyncToYear(1938));
	V = R.View();
	TestTrue(TEXT("clause ended"), V.FindTreaty(Id)->Clauses[0].bEnded);
	TestEqual(TEXT("treaty expired with its last clause"), V.FindTreaty(Id)->Status, static_cast<uint8>(FKodTreatyRegistry::Expired));
	// Breach without arbitration: void, recorded, relations suffer.
	const FKodTrTreaty* South = V.FindTitle(TEXT("Bündnis des Südens"));
	const uint32 Ally = South->Parties[1];
	const int32 Opinion = V.FindParty(Ally)->Opinion;
	const int32 Trust = V.FindParty(Ally)->Trust;
	TestTrue(TEXT("breach"), R.Breach(South->Id, Ally));
	V = R.View();
	TestEqual(TEXT("broken"), V.FindTreaty(South->Id)->Status, static_cast<uint8>(FKodTreatyRegistry::Broken));
	TestEqual(TEXT("recorded"), V.BreachList.Last().Party, Ally);
	TestFalse(TEXT("not arbitrated"), V.BreachList.Last().bArbitrated);
	TestTrue(TEXT("opinion down"), V.FindParty(Ally)->Opinion < Opinion && V.FindParty(Ally)->Trust < Trust);
	TestEqual(TEXT("alliance ended"), V.Alliances, 0);
	// Epoch rules: no organizations, currency unions or arbitration in 1700.
	FKodTreatyRegistry Old;
	TestTrue(TEXT("1700"), Old.Create(1700));
	const FKodTreatyView O = Old.View();
	TestEqual(TEXT("no organizations"), O.Organizations.Num(), 0);
	TestFalse(TEXT("no arbitration"), O.FindKind(FKodTreatyRegistry::Arbitration)->bAllowed);
	TestEqual(TEXT("1700 consistent"), O.Errors, 0);
	TestEqual(TEXT("organization not yet"), Old.FoundOrganization(TEXT("Bund"), FKodTreatyRegistry::General, 100, 666), 0u);
	TestTrue(TEXT("sandbox"), Old.SetMode(1));
	TestTrue(TEXT("organization in the sandbox"), Old.FoundOrganization(TEXT("Bund"), FKodTreatyRegistry::General, 100, 666) != 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodTreatyGameTest, "KingsOfDawn.Treaty.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodTreatyGameTest::RunTest(const FString& Parameters)
{
	FKodTreatyFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodTreatyRegistry& R = *F.Tr;
	FKodTreatyView V = R.View();
	const FKodTrTreaty* Offer = V.FindTitle(TEXT("Schiedsabkommen mit dem Westbund"));
	TestTrue(TEXT("offer"), Offer != nullptr);
	TestTrue(TEXT("ratify the offer"), R.Ratify(Offer->Id, true));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("tr"), 0));
	// Two years of play: the trade agreement (1933, five years) ends in 1938.
	TestTrue(TEXT("jump two years"), F.Game->AdvanceDays(740));
	V = R.View();
	TestEqual(TEXT("treaties follow the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("trade agreement expired"), V.FindTitle(TEXT("Handelsabkommen mit dem Westbund"))->Status, static_cast<uint8>(FKodTreatyRegistry::Expired));
	// Loading the game brings the treaties of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("tr.kodgame")));
	V = R.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("ratified offer kept"), V.FindTitle(TEXT("Schiedsabkommen mit dem Westbund"))->Status, static_cast<uint8>(FKodTreatyRegistry::InForce));
	TestEqual(TEXT("in force"), V.InForce, 4);
	// A new game starts the example again; in 1830 there is no international organization.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1830, 1, 1, false));
	V = R.View();
	TestEqual(TEXT("state in the new year"), V.Year, 1830);
	TestEqual(TEXT("no organizations"), V.Organizations.Num(), 0);
	TestEqual(TEXT("example again"), V.InForce, 3);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodTreatyPanelTest, "KingsOfDawn.Treaty.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodTreatyPanelTest::RunTest(const FString& Parameters)
{
	FKodTreatyFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	FKodTreatyRegistry& R = *F.Tr;
	P.SetTreatyOpen(true);
	TestTrue(TEXT("open"), P.IsTreatyOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodTrHasText(Root, TEXT("Verträge & Bündnisse")));
	// Mockup elements.
	for (const TCHAR* Label : {TEXT("Verträge"), TEXT("Bündnisse"), TEXT("Organisationen"), TEXT("Klausel hinzufügen"), TEXT("Partei einladen"), TEXT("Austritt")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodTrHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Übersicht / Auswahl"), TEXT("Details"), TEXT("Vertrag"), TEXT("Parteien"), TEXT("Laufzeit"), TEXT("Status"), TEXT("Aktionen"),
		TEXT("Vertragsbrüche"), TEXT("Fischereiabkommen")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodTrHasText(Root, Text));
	}
	// Accession treaties belong to the organizations, not to the treaty list (#414).
	TestFalse(TEXT("accession hidden"), KodTrHasButton(Root, TEXT("Beitritt Westbund zu Liga der Staaten")));
	TestTrue(TEXT("own treaty listed"), KodTrHasButton(Root, TEXT("Nichtangriffspakt mit dem Nordreich")));
	// The offer waiting for the own answer comes first: "Ratifizieren".
	const FKodTreatyView V0 = R.View();
	const uint32 Offer = V0.FindTitle(TEXT("Schiedsabkommen mit dem Westbund"))->Id;
	TestEqual(TEXT("offer selected"), P.GetTreatySelected(), Offer);
	TestTrue(TEXT("ratify button"), KodTrHasButton(Root, TEXT("Ratifizieren")));
	TestTrue(TEXT("ratify"), P.RatifyTreaty(true));
	TestTrue(TEXT("in force note"), KodTrHasText(Root, TEXT("ist in Kraft")));
	// The draft of the mockup: trade agreement, 5 years, tariff reduction 8 %.
	const uint32 Draft = V0.FindTitle(TEXT("Handelsabkommen mit der Ostmark"))->Id;
	P.SelectTreaty(Draft);
	TestTrue(TEXT("tariff"), KodTrHasText(Root, TEXT("Zollreduktion 8 %")));
	TestTrue(TEXT("term"), KodTrHasText(Root, TEXT("5 Jahre")));
	TestTrue(TEXT("draft"), KodTrHasText(Root, TEXT("Entwurf")));
	TestTrue(TEXT("title box"), KodTrHasText(Root, TEXT("Vertragstitel")));
	TestTrue(TEXT("forecast"), KodTrHasText(Root, TEXT("erwartet")));
	TestTrue(TEXT("title"), P.SetTreatyTitle(TEXT("Zollabkommen Ostmark")));
	TestTrue(TEXT("term up"), P.StepTreatyTerm(1));
	TestTrue(TEXT("tariff up"), P.StepTreatyClause(0, 1));
	FKodTreatyView V = R.View();
	TestEqual(TEXT("renamed"), V.FindTreaty(Draft)->Title, FString(TEXT("Zollabkommen Ostmark")));
	TestEqual(TEXT("six years"), V.FindTreaty(Draft)->Years, 6);
	TestEqual(TEXT("nine per cent"), V.FindTreaty(Draft)->Clauses[0].Value, static_cast<int64>(9));
	// "Klausel hinzufügen" lists the kinds; arbitration is allowed in 1936.
	P.SetTreatyPicker(1);
	TestTrue(TEXT("clause list"), KodTrHasText(Root, TEXT("Schlichtung")) && KodTrHasButton(Root, TEXT("Hinzufügen")));
	TestTrue(TEXT("add arbitration"), P.AddTreatyClause(FKodTreatyRegistry::Arbitration));
	TestEqual(TEXT("two clauses"), R.View().FindTreaty(Draft)->Clauses.Num(), 2);
	// "Partei einladen" lists the other states.
	P.SetTreatyPicker(2);
	TestTrue(TEXT("party list"), KodTrHasButton(Root, TEXT("Einladen")) && KodTrHasText(Root, TEXT("Vertrauen")));
	TestEqual(TEXT("picker"), P.GetTreatyPicker(), static_cast<uint8>(2));
	// "Vertrag vorschlagen": the Ostmark answers, then the own ratification makes it law.
	TestTrue(TEXT("propose button"), KodTrHasButton(Root, TEXT("Vertrag vorschlagen")));
	TestTrue(TEXT("propose"), P.ProposeTreaty());
	V = R.View();
	TestEqual(TEXT("waits for us"), V.FindTreaty(Draft)->Status, static_cast<uint8>(FKodTreatyRegistry::Ratifying));
	TestTrue(TEXT("ratify draft"), P.RatifyTreaty(true));
	TestEqual(TEXT("in force"), R.View().FindTreaty(Draft)->Status, static_cast<uint8>(FKodTreatyRegistry::InForce));
	// "Austritt" gives notice.
	TestTrue(TEXT("withdraw"), P.WithdrawTreaty());
	TestTrue(TEXT("notice"), KodTrHasText(Root, TEXT("tritt")));
	// New draft and discard.
	const uint32 Fresh = P.NewTreatyDraft(FKodTreatyRegistry::NonAggression);
	TestTrue(TEXT("new draft"), Fresh != 0 && R.View().FindTreaty(Fresh)->Clauses.Num() == 1);
	TestTrue(TEXT("discard"), P.DiscardTreaty());
	// Alliances and organizations.
	P.SetTreatyTab(1);
	TestTrue(TEXT("alliance texts"), KodTrHasText(Root, TEXT("Bündnis des Südens")) && KodTrHasText(Root, TEXT("Mitglieder")) && KodTrHasButton(Root, TEXT("Bündnis entwerfen")));
	P.SetTreatyTab(2);
	TestTrue(TEXT("organization texts"), KodTrHasText(Root, TEXT("Liga der Staaten")) && KodTrHasText(Root, TEXT("Aufnahme")) && KodTrHasButton(Root, TEXT("Organisation gründen")));
	const FKodTrOrganization* Union = R.View().Organizations.FindByPredicate([](const FKodTrOrganization& O) { return O.Name == TEXT("Zollunion des Nordens"); });
	TestTrue(TEXT("union"), Union != nullptr);
	P.SelectTreatyOrganization(Union->Id);
	TestTrue(TEXT("apply button"), KodTrHasButton(Root, TEXT("Beitritt beantragen")));
	TestTrue(TEXT("apply"), P.ApplyTreatyMembership());
	TestEqual(TEXT("consistent"), R.View().Errors, 0);

	// Every row with a button is centred and every tab fits the side panel (431 px).
	auto CheckLayout = [&](const FString& What)
	{
		TestEqual(FString::Printf(TEXT("%s rows centred beside buttons"), *What), KodTrMisalignedRows(Root), 0);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("%s fits the side panel (%.0f)"), *What, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	};
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetTreatyTab(Tab);
		CheckLayout(FString::Printf(TEXT("treaty tab %d"), Tab));
	}
	P.SetTreatyTab(0);
	const uint32 Edit = P.NewTreatyDraft(FKodTreatyRegistry::Trade);
	P.SelectTreaty(Edit);
	for (uint8 Picker = 1; Picker <= 2; ++Picker)
	{
		P.SetTreatyPicker(Picker);
		CheckLayout(FString::Printf(TEXT("treaty picker %d"), Picker));
	}
	P.SetTreatyOpen(false);
	TestFalse(TEXT("closed"), P.IsTreatyOpen());
	return true;
}

#endif
