#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodWelfareRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

// F-23 (#33): education, health and welfare state tied to the game (example
// state in the game year, one simulated year per game year, game save);
// benefits need funding, education acts with delay, health lowers mortality
// as an aggregate; and the panel of mockup f23 (Bildung, Gesundheit, Renten,
// Alphabetisierung, Schulplätze, Rentenbudget, Schulen, Versicherung,
// Sozialbudget ändern).

namespace
{
	struct FKodWelfareFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodWelfareRegistry> Wf = MakeShared<FKodWelfareRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodWelfareUiTest");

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
			if (!VM->AttachWelfare(Wf))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodWelfareFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodWfHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodWfHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	// Rows of a value and a button (MakeButton: SBorder around SButton) whose value
	// slot is not vertically centred (as v1.6.1 for the culture panel).
	int32 KodWfMisalignedRows(const TSharedRef<SWidget>& Widget)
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
			Count += KodWfMisalignedRows(Children->GetChildAt(Index));
		}
		return Count;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodWelfareCoreTest, "KingsOfDawn.Welfare.Rules",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodWelfareCoreTest::RunTest(const FString& Parameters)
{
	FKodWelfareFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodWelfareRegistry& W = *F.Wf;
	const FKodWelfareView V = W.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty() && V.Errors == 0);
	TestEqual(TEXT("welfare state in the game year"), V.Year, 1936);
	TestEqual(TEXT("regions"), V.Regions.Num(), 4);
	TestEqual(TEXT("people"), V.People, static_cast<int64>(6760000));
	TestEqual(TEXT("areas"), V.Areas.Num(), 4);
	TestEqual(TEXT("benefits"), V.Benefits.Num(), 2);
	TestEqual(TEXT("pension"), V.PensionAmount, static_cast<int64>(40));
	TestEqual(TEXT("beds"), V.Beds, static_cast<int64>(18400));
	TestEqual(TEXT("delay"), V.Delay, 10);
	TestTrue(TEXT("literacy"), V.Literacy > 800 && V.Literacy < 950);
	TestTrue(TEXT("one simulated year"), V.History.Num() == 1);
	// Benefits need funding.
	TestEqual(TEXT("no child benefit without funding"), W.EnactBenefit(TEXT("Kindergeld"), FKodWelfareRegistry::Child, 1000, 10), 0u);
	TestTrue(TEXT("funding message"), W.GetMessage().ToString().Contains(TEXT("Finanzierung")));
	TestFalse(TEXT("no higher pension without funding"), W.SetPension(65, 80));
	TestFalse(TEXT("allocation below commitments"), W.SetAllocation(FKodWelfareRegistry::Benefits, 1));
	TestTrue(TEXT("commitments message"), W.GetMessage().ToString().Contains(TEXT("Zusagen")) || W.GetMessage().ToString().Contains(TEXT("zugesagten")));
	const FKodWelfareView Before = W.View();
	const FKodWelfareArea* Benefits = Before.FindArea(FKodWelfareRegistry::Benefits);
	TestTrue(TEXT("more money"), Benefits && W.SetAllocation(FKodWelfareRegistry::Benefits, Benefits->Allocation + 10000000));
	const uint32 Child = W.EnactBenefit(TEXT("Kindergeld"), FKodWelfareRegistry::Child, 1000, 10);
	TestTrue(TEXT("funded child benefit"), Child != 0);
	TestEqual(TEXT("recipients are the children"), W.View().FindBenefit(Child)->Recipients, static_cast<int64>(899000));
	// Education with delay; health lowers mortality at once.
	const FKodWelfareRegion East = *W.View().FindRegion(4);
	TestTrue(TEXT("schools"), W.ChangePlaces(4, FKodWelfareRegistry::SchoolPlace, 50000) && W.ChangeStaff(4, FKodWelfareRegistry::Teacher, 2000));
	TestTrue(TEXT("beds"), W.ChangeBeds(4, 2000) && W.ChangeStaff(4, FKodWelfareRegistry::Doctor, 500));
	const FKodWelfareRegion Built = *W.View().FindRegion(4);
	TestTrue(TEXT("enrolment up"), Built.Enrolment > East.Enrolment);
	TestTrue(TEXT("mortality down"), Built.Mortality < East.Mortality && Built.LifeExpectancy > East.LifeExpectancy);
	TestEqual(TEXT("literacy unchanged now"), Built.Literacy, East.Literacy);
	for (const FKodWelfareArea& A : W.View().Areas)
	{
		W.SetAllocation(A.Area, A.Need);
	}
	TestTrue(TEXT("five years"), W.SyncToYear(1941));
	TestEqual(TEXT("literacy unchanged before the cohorts arrive"), W.View().FindRegion(4)->Literacy, East.Literacy);
	// From 1947 the cohorts enrolled in the new schools arrive.
	TestTrue(TEXT("two decades"), W.SyncToYear(1956));
	TestTrue(FString::Printf(TEXT("literacy rises later (%d > %d)"), W.View().FindRegion(4)->Literacy, East.Literacy), W.View().FindRegion(4)->Literacy > East.Literacy + 10);
	TestTrue(TEXT("deaths are aggregate counts"), W.View().FindRegion(4)->Deaths > 0);
	// Overrides only in sandbox.
	TestEqual(TEXT("no epidemic by hand in realism"), W.StartEpidemic(1, TEXT("Grippe"), 25, 20, 100), 0u);
	TestTrue(TEXT("sandbox message"), W.GetMessage().ToString().Contains(TEXT("Sandbox")));
	TestTrue(TEXT("sandbox"), W.SetMode(1));
	TestTrue(TEXT("epidemic"), W.StartEpidemic(1, TEXT("Grippe"), 25, 20, 100) != 0);
	TestTrue(TEXT("logged"), W.View().Log.Num() >= 2);
	TestEqual(TEXT("consistent"), W.View().Errors, 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodWelfareGameTest, "KingsOfDawn.Welfare.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodWelfareGameTest::RunTest(const FString& Parameters)
{
	FKodWelfareFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodWelfareRegistry& W = *F.Wf;
	TestTrue(TEXT("beds"), W.ChangeBeds(2, 1000));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("wf"), 0));
	// A year of play: one simulated year with the clock.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodWelfareView V = W.View();
	TestEqual(TEXT("welfare follows the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("one more record"), V.History.Num(), 2);
	// Loading the game brings the welfare state of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("wf.kodgame")));
	V = W.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("beds kept"), V.Beds, static_cast<int64>(19400));
	TestEqual(TEXT("records from the save"), V.History.Num(), 1);
	// A new game starts the example state again; in 1900 there is no pension yet.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1880, 1, 1, false));
	V = W.View();
	TestEqual(TEXT("state in the new year"), V.Year, 1880);
	TestEqual(TEXT("no pension before 1889"), V.PensionAmount, static_cast<int64>(0));
	TestEqual(TEXT("example beds"), V.Beds, static_cast<int64>(18400));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodWelfarePanelTest, "KingsOfDawn.Welfare.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodWelfarePanelTest::RunTest(const FString& Parameters)
{
	FKodWelfareFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetWelfareOpen(true);
	TestTrue(TEXT("open"), P.IsWelfareOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodWfHasText(Root, TEXT("Sozialstaat")));
	// Mockup elements: tabs, details, actions, "Sozialbudget ändern".
	for (const TCHAR* Label : {TEXT("Bildung"), TEXT("Gesundheit"), TEXT("Renten"), TEXT("Schulen"), TEXT("Versicherung"), TEXT("Sozialbudget ändern"), TEXT("Nächste")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodWfHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Indikatoren"), TEXT("Details"), TEXT("Alphabetisierung"), TEXT("Schulplätze"), TEXT("Lebenserwartung"), TEXT("Krankenhausbetten"),
		TEXT("Rentenbudget"), TEXT("Aktionen"), TEXT("Bildungsstand"), TEXT("verzögert")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodWfHasText(Root, Text));
	}
	TestEqual(TEXT("details"), P.GetWelfareDetails().Num(), 5);
	// Schulen: places and teachers in the selected region.
	FKodWelfareRegistry& W = *F.Wf;
	const int64 Places = W.View().FindRegion(P.GetWelfareRegion())->SchoolPlaces;
	TestTrue(TEXT("schools"), P.BuildWelfareSchools());
	TestEqual(TEXT("places"), W.View().FindRegion(P.GetWelfareRegion())->SchoolPlaces, Places + 10000);
	TestTrue(TEXT("schools note"), KodWfHasText(Root, TEXT("erst, wenn")));
	P.CycleWelfareRegion();
	TestEqual(TEXT("next region"), P.GetWelfareRegion(), 2u);
	TestTrue(TEXT("training"), P.StepWelfarePlaces(FKodWelfareRegistry::TrainingPlace, 1));
	// Gesundheit.
	TestTrue(TEXT("health"), P.BuildWelfareHealth());
	TestEqual(TEXT("health tab"), P.GetWelfareTab(), static_cast<uint8>(1));
	TestTrue(TEXT("health texts"), KodWfHasText(Root, TEXT("Versorgung")) && KodWfHasText(Root, TEXT("keinen einzelnen Todesfall")) && KodWfHasText(Root, TEXT("Epidemien")));
	TestFalse(TEXT("no epidemic button in realism"), KodWfHasButton(Root, TEXT("Epidemie auslösen (Sandbox)")));
	// Renten and Versicherung need funding.
	TestFalse(TEXT("pension without funding"), P.RaiseWelfarePension(100));
	TestEqual(TEXT("pension tab"), P.GetWelfareTab(), static_cast<uint8>(2));
	TestTrue(TEXT("funding message"), KodWfHasText(Root, TEXT("Finanzierung")));
	TestEqual(TEXT("more insured needs money"), P.EnactWelfareInsurance(), 0u);
	P.SetWelfareBudgetOpen(true);
	TestTrue(TEXT("budget"), P.IsWelfareBudgetOpen() && KodWfHasText(Root, TEXT("Sozialkasse")) && KodWfHasButton(Root, TEXT("= Bedarf")));
	for (int32 Step = 0; Step < 6; ++Step)
	{
		P.StepWelfareAllocation(FKodWelfareRegistry::Benefits, 1);
	}
	TestTrue(TEXT("insured more"), P.EnactWelfareInsurance() != 0);
	TestEqual(TEXT("insurance share"), W.View().FindKind(FKodWelfareRegistry::Insurance)->Share, 500);
	TestTrue(TEXT("fund education"), P.FundWelfareArea(FKodWelfareRegistry::Education));
	TestEqual(TEXT("education funded"), W.View().FindArea(FKodWelfareRegistry::Education)->Cover, 1000);
	TestTrue(TEXT("benefit rows"), KodWfHasText(Root, TEXT("Sozialhilfe")) && KodWfHasButton(Root, TEXT("aufheben")));
	TestTrue(TEXT("repeal"), P.RepealWelfareBenefit(1));
	TestEqual(TEXT("consistent"), W.View().Errors, 0);

	// Every row with a button is centred and every tab fits the side panel (431 px).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetWelfareTab(Tab);
		TestEqual(FString::Printf(TEXT("welfare tab %d rows centred beside buttons"), Tab), KodWfMisalignedRows(Root), 0);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("welfare tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}
	// Sandbox shows the epidemic button.
	TestTrue(TEXT("sandbox"), W.SetMode(1));
	P.SetWelfareTab(1);
	TestTrue(TEXT("epidemic button"), KodWfHasButton(Root, TEXT("Epidemie auslösen (Sandbox)")));
	TestTrue(TEXT("epidemic"), P.StartWelfareEpidemic() != 0);
	P.SetWelfareOpen(false);
	TestFalse(TEXT("closed"), P.IsWelfareOpen());
	return true;
}

#endif
