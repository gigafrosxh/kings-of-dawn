#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodResearchRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

// F-26 (#36): research, inventions and knowledge transfer tied to the game
// (example country in the game year, one seeded year per game year, game
// save); prerequisites, no cycles, early invention, patents and licences; and
// the panel of mockup f26 (Technologien, Institute, Patente, Hierarchie /
// Struktur, Forschungsplätze, Budget, Aktiv, Fortschritt, Restzeit, Industrie,
// Medizin, Verkehr, Grundlagen, Forschung starten).

namespace
{
	struct FKodResearchFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodResearchRegistry> Res = MakeShared<FKodResearchRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodResearchUiTest");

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
			if (!VM->AttachResearch(Res))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodResearchFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodResHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodResHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	// Rows of a value and a button (MakeButton: SBorder around SButton) whose value
	// slot is not vertically centred.
	int32 KodResMisalignedRows(const TSharedRef<SWidget>& Widget)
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
			Count += KodResMisalignedRows(Children->GetChildAt(Index));
		}
		return Count;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodResearchCoreTest, "KingsOfDawn.Research.Rules",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodResearchCoreTest::RunTest(const FString& Parameters)
{
	FKodResearchRegistry R;
	if (!TestTrue(TEXT("create"), R.Create(1936)))
	{
		return false;
	}
	FKodResearchView V = R.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty());
	TestEqual(TEXT("catalogue"), V.Total, 43);
	TestEqual(TEXT("slots"), V.Slots, 3);
	TestEqual(TEXT("all busy"), V.Active, 3);
	TestEqual(TEXT("foreign states"), V.Foreign.Num(), 3);
	TestEqual(TEXT("consistent"), V.Errors, 0);
	const uint32 Ai = V.FindKey(TEXT("ai"))->Id;
	const uint32 Writing = V.FindKey(TEXT("writing"))->Id;
	const uint32 Computer = V.FindKey(TEXT("computer"))->Id;
	const uint32 Antibiotics = V.FindKey(TEXT("antibiotics"))->Id;
	TestEqual(TEXT("own patent"), V.FindTech(Antibiotics)->PatentHolder, static_cast<int64>(0));
	// Prerequisites: a locked technology cannot be started.
	const uint32 Lab = R.FoundInstitution(TEXT("Prüflabor"), FKodResearchRegistry::IndustrialLab);
	TestTrue(TEXT("lab"), Lab != 0);
	TestFalse(TEXT("locked"), R.StartResearch(Lab, Ai));
	TestTrue(TEXT("missing message"), R.GetMessage().ToString().Contains(TEXT("Voraussetzungen")));
	// A research centre needs computers in realism.
	TestEqual(TEXT("no research centre yet"), R.FoundInstitution(TEXT("Zentrum"), FKodResearchRegistry::ResearchCentre), 0u);
	// Computers are open but patented abroad: research or licence.
	TestTrue(TEXT("research computers"), R.StartResearch(Lab, Computer));
	TestEqual(TEXT("researching"), R.View().FindTech(Computer)->Status, static_cast<uint8>(FKodResearchRegistry::Researching));
	TestTrue(TEXT("cancel"), R.CancelResearch(Lab));
	TestTrue(TEXT("licence"), R.BuyLicence(Computer));
	V = R.View();
	TestEqual(TEXT("known by licence"), V.FindTech(Computer)->Source, static_cast<uint8>(FKodResearchRegistry::Licence));
	TestTrue(TEXT("licence paid"), V.Licences > 0);
	TestTrue(TEXT("research centre allowed"), R.FoundInstitution(TEXT("Zentrum"), FKodResearchRegistry::ResearchCentre) != 0);
	// No cycles, not even in the sandbox.
	TestFalse(TEXT("graph locked in realism"), R.SetPrerequisites(Writing, {Ai}));
	TestTrue(TEXT("sandbox"), R.SetMode(1));
	TestFalse(TEXT("known keeps known prerequisites"), R.SetPrerequisites(Writing, {Ai}));
	const uint32 Telescope = R.AddTechnology(TEXT("telescope"), TEXT("Fernrohr"), FKodResearchRegistry::Basics, 1608, 500, {Writing}, -1, true);
	TestTrue(TEXT("new technology"), Telescope != 0);
	const uint32 Microscope = R.AddTechnology(TEXT("microscope"), TEXT("Mikroskop"), FKodResearchRegistry::Medicine, 1620, 500, {Telescope}, -1, false);
	TestTrue(TEXT("second technology"), Microscope != 0);
	TestFalse(TEXT("cycle refused"), R.SetPrerequisites(Telescope, {Microscope}));
	TestTrue(FString::Printf(TEXT("cycle message: %s"), *R.GetMessage().ToString()), R.GetMessage().ToString().Contains(TEXT("Kreis")));
	TestTrue(TEXT("grant"), R.GrantTechnology(Telescope));
	// Alternative history: early invention in 476 with the prerequisites known, at a surcharge.
	FKodResearchRegistry Early;
	TestTrue(TEXT("early"), Early.Create(476));
	const FKodResearchView E = Early.View();
	TestTrue(TEXT("early project"), E.Technologies.ContainsByPredicate([](const FKodResTech& T)
		{ return T.Status == FKodResearchRegistry::Researching && T.Early > 0 && T.Surcharge > 0 && T.Missing.Num() == 0; }));
	TestEqual(TEXT("no patents in 476"), E.Patents.Num(), 0);
	// No patents before 1474 in realism.
	FKodResearchRegistry Medieval;
	TestTrue(TEXT("medieval"), Medieval.Create(1400) && Medieval.SyncToYear(1460));
	TestEqual(TEXT("still no patents"), Medieval.View().Patents.Num(), 0);
	TestTrue(TEXT("knowledge grows"), Medieval.View().Known > 10);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodResearchGameTest, "KingsOfDawn.Research.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodResearchGameTest::RunTest(const FString& Parameters)
{
	FKodResearchFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodResearchRegistry& R = *F.Res;
	TestTrue(TEXT("budget"), R.SetBudget(1500));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("res"), 0));
	// A year of play: one simulated year with the clock.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodResearchView V = R.View();
	TestEqual(TEXT("research follows the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("one more record"), V.History.Num(), 2);
	// Seeded from the year: the same game year brings the same progress.
	FKodResearchRegistry Twin;
	TestTrue(TEXT("twin"), Twin.Create(1936) && Twin.SetBudget(1500) && Twin.SyncToYear(V.Year));
	TestEqual(TEXT("same knowledge"), Twin.View().Known, V.Known);
	TestEqual(TEXT("same spending"), Twin.View().Spent, V.Spent);
	// Loading the game brings the research of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("res.kodgame")));
	V = R.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("budget kept"), V.Budget, 1500);
	TestEqual(TEXT("records from the save"), V.History.Num(), 1);
	// A new game starts the example again; in 1830 there are no railways yet.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1830, 1, 1, false));
	V = R.View();
	TestEqual(TEXT("state in the new year"), V.Year, 1830);
	TestEqual(TEXT("example budget"), V.Budget, 1000);
	TestTrue(TEXT("steam engine known"), V.FindKey(TEXT("steam_engine"))->Status == FKodResearchRegistry::Known);
	TestTrue(TEXT("no computer"), V.FindKey(TEXT("computer"))->Status == FKodResearchRegistry::Locked);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodResearchPanelTest, "KingsOfDawn.Research.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodResearchPanelTest::RunTest(const FString& Parameters)
{
	FKodResearchFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetResearchOpen(true);
	TestTrue(TEXT("open"), P.IsResearchOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodResHasText(Root, TEXT("Forschung")));
	// Mockup elements: tabs, hierarchy, details, actions, "Forschung starten".
	for (const TCHAR* Label : {TEXT("Technologien"), TEXT("Institute"), TEXT("Patente"), TEXT("Industrie"), TEXT("Medizin"), TEXT("Verkehr"), TEXT("Grundlagen"), TEXT("Forschung starten")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodResHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Hierarchie / Struktur"), TEXT("Details"), TEXT("Forschungsplätze"), TEXT("Budget"), TEXT("Aktiv"), TEXT("Fortschritt"), TEXT("Restzeit"),
		TEXT("Aktionen"), TEXT("Kunststoffe"), TEXT("Alternativgeschichte")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodResHasText(Root, Text));
	}
	TestEqual(TEXT("details"), P.GetResearchDetails().Num(), 5);
	TestTrue(TEXT("project selected"), P.GetResearchInstitution() != 0);
	FKodResearchRegistry& R = *F.Res;
	// All institutes busy: "Forschung starten" explains why.
	TestFalse(TEXT("no idle institute"), P.StartResearchInField());
	TestTrue(TEXT("busy note"), KodResHasText(Root, TEXT("Alle Institute forschen")));
	// Institute tab: found a laboratory, then start research in a field.
	P.SetResearchTab(1);
	TestTrue(TEXT("institute texts"), KodResHasText(Root, TEXT("Institut gründen")) && KodResHasButton(Root, TEXT("Gründen")) && KodResHasText(Root, TEXT("Bildung")));
	const uint32 Lab = P.FoundResearchInstitution(FKodResearchRegistry::IndustrialLab);
	TestTrue(TEXT("founded"), Lab != 0);
	TestEqual(TEXT("four slots"), R.View().Slots, 4);
	TestTrue(TEXT("budget up"), P.StepResearchBudget(1));
	TestEqual(TEXT("budget"), R.View().Budget, 1100);
	TestTrue(TEXT("education up"), P.StepResearchEducation(1));
	P.SetResearchField(FKodResearchRegistry::Basics);
	TestEqual(TEXT("technology tab"), P.GetResearchTab(), static_cast<uint8>(0));
	TestTrue(TEXT("start computers"), P.StartResearchInField());
	const FKodResearchView V = R.View();
	TestEqual(TEXT("computers researched"), V.FindKey(TEXT("computer"))->Status, static_cast<uint8>(FKodResearchRegistry::Researching));
	TestEqual(TEXT("selected lab"), P.GetResearchInstitution(), Lab);
	TestTrue(TEXT("started note"), KodResHasText(Root, TEXT("wird jetzt erforscht")));
	TestTrue(TEXT("cancel"), P.CancelResearchProject(Lab));
	// No licence bought yet: the costs read "0", not "0 Tsd." (#411).
	P.SetResearchTab(2);
	TestFalse(TEXT("no zero thousands (#411)"), KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget)
	{
		return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString() == TEXT("0 Tsd.");
	}).IsValid());
	P.SetResearchTab(0);
	// Licence for computers from the patent abroad.
	TestTrue(TEXT("licence button"), KodResHasButton(Root, TEXT("Lizenz kaufen")));
	TestTrue(TEXT("licence"), P.BuyResearchLicence(V.FindKey(TEXT("computer"))->Id));
	TestTrue(TEXT("licence note"), KodResHasText(Root, TEXT("Lizenz für Computer erworben")));
	// Patents tab: own and foreign patents, knowledge transfer.
	P.SetResearchTab(2);
	TestTrue(TEXT("patent texts"), KodResHasText(Root, TEXT("Patente in Kraft")) && KodResHasText(Root, TEXT("eigenes Patent")) && KodResHasText(Root, TEXT("Wissenstransfer"))
		&& KodResHasText(Root, TEXT("Nordreich")));
	TestEqual(TEXT("consistent"), R.View().Errors, 0);

	// Every row with a button is centred and every tab fits the side panel (431 px).
	for (uint8 Field = 0; Field < 4; ++Field)
	{
		P.SetResearchField(Field);
		for (uint8 Tab = 0; Tab < 3; ++Tab)
		{
			P.SetResearchTab(Tab);
			TestEqual(FString::Printf(TEXT("research field %d tab %d rows centred beside buttons"), Field, Tab), KodResMisalignedRows(Root), 0);
			P.SlatePrepass(1.f);
			const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
			if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
			{
				TestTrue(FString::Printf(TEXT("research field %d tab %d fits the side panel (%.0f)"), Field, Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
			}
		}
	}
	// Sandbox shows "Gewähren".
	TestTrue(TEXT("sandbox"), R.SetMode(1));
	P.SetResearchField(FKodResearchRegistry::Industry);
	TestTrue(TEXT("grant button"), KodResHasButton(Root, TEXT("Gewähren")));
	P.SetResearchOpen(false);
	TestFalse(TEXT("closed"), P.IsResearchOpen());
	return true;
}

#endif
