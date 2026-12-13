#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodOpinionRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

// F-24 (#34): public opinion, media and unrest tied to the game (example state
// in the game year, one simulated year per game year, game save); protests
// from modelled causes, explainable changes, groups that never react the same,
// escalation and de-escalation; and the panel of mockup f24 (Stimmung, Medien,
// Unruhen, Zufriedenheit, Gewerkschaften, Streikrisiko, Pressefreiheit,
// Gruppen, Forderungen, Zeitungen, Ereignisse, Dialog eröffnen).

namespace
{
	struct FKodOpinionFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodOpinionRegistry> Op = MakeShared<FKodOpinionRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodOpinionUiTest");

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
			if (!VM->AttachOpinion(Op))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodOpinionFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodOpHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodOpHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	// Rows of a value and a button (MakeButton: SBorder around SButton) whose value
	// slot is not vertically centred.
	int32 KodOpMisalignedRows(const TSharedRef<SWidget>& Widget)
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
			Count += KodOpMisalignedRows(Children->GetChildAt(Index));
		}
		return Count;
	}

	/** Id of the active protest of a group (0 if none). */
	uint32 KodOpActive(const FKodOpinionRegistry& Op, uint32 Group)
	{
		const FKodOpinionView V = Op.View();
		const FKodOpinionProtest* P = V.ActiveProtestOf(Group);
		return P ? P->Id : 0;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodOpinionCoreTest, "KingsOfDawn.Opinion.Rules",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodOpinionCoreTest::RunTest(const FString& Parameters)
{
	FKodOpinionFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodOpinionRegistry& O = *F.Op;
	const FKodOpinionView V = O.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty() && V.Errors == 0);
	TestEqual(TEXT("opinion state in the game year"), V.Year, 1936);
	TestEqual(TEXT("regions"), V.Regions.Num(), 4);
	TestEqual(TEXT("people"), V.People, static_cast<int64>(6760000));
	TestEqual(TEXT("groups"), V.Groups.Num(), 7);
	TestEqual(TEXT("outlets"), V.Outlets.Num(), 4);
	TestEqual(TEXT("conditions"), V.Conditions.Num(), 6);
	TestTrue(TEXT("unions"), V.Unions > 150 && V.Unions < 250);
	TestEqual(TEXT("one simulated year"), V.History.Num(), 1);
	// Explainable: after = before + (target + media - before) / 2 + swing.
	for (const FKodOpinionGroup& G : V.Groups)
	{
		const FKodOpinionExplain& E = G.Explain;
		TestEqual(FString::Printf(TEXT("%s explained"), *G.Name), E.After,
			FMath::Clamp(E.Before + (E.Target + E.Media - E.Before) / 2 + E.Swing, 0, 1000));
		TestEqual(FString::Printf(TEXT("%s current"), *G.Name), E.After, G.Satisfaction);
		TestTrue(FString::Printf(TEXT("%s swing within volatility"), *G.Name), FMath::Abs(E.Swing) <= G.Volatility);
	}
	// Realism: no overrides.
	TestFalse(TEXT("no event by hand in realism"), O.TriggerEvent(FKodOpinionRegistry::Recession));
	TestTrue(TEXT("sandbox message"), O.GetMessage().ToString().Contains(TEXT("Sandbox")));
	// Censorship: critics silenced, trust and rights fall, only state outlets.
	const int32 Rights = V.Conditions[FKodOpinionRegistry::Rights];
	TestTrue(TEXT("censorship"), O.SetPressFreedom(FKodOpinionRegistry::Censored));
	FKodOpinionView C = O.View();
	TestTrue(TEXT("trust falls"), C.Trust < V.Trust);
	TestEqual(TEXT("rights fall"), C.Conditions[FKodOpinionRegistry::Rights], Rights - 300);
	TestTrue(TEXT("critics capped"), C.Outlets.ContainsByPredicate([](const FKodOpinionOutlet& Out) { return Out.Slant < 0 && Out.Effective == 0; }));
	TestEqual(TEXT("no private paper"), O.FoundOutlet(TEXT("Freie Stimme"), FKodOpinionRegistry::Newspaper, 100, -500, false), 0u);
	TestTrue(TEXT("censorship message"), O.GetMessage().ToString().Contains(TEXT("staatliche")));
	TestTrue(TEXT("free again"), O.SetPressFreedom(FKodOpinionRegistry::Free));
	// Protests from modelled causes, escalation and de-escalation (sandbox).
	TestTrue(TEXT("sandbox"), O.SetMode(1));
	TestTrue(TEXT("wages"), O.SetCondition(FKodOpinionRegistry::Wages, 100, TEXT("Test")));
	TestTrue(TEXT("prices"), O.SetCondition(FKodOpinionRegistry::Prices, 100, TEXT("Test")));
	TestTrue(TEXT("work"), O.SetCondition(FKodOpinionRegistry::Work, 150, TEXT("Test")));
	int32 Peak = 0;
	for (int32 Year = 1937; Year <= 1950; ++Year)
	{
		TestTrue(TEXT("year"), O.SyncToYear(Year));
		const FKodOpinionView Y = O.View();
		for (const FKodOpinionProtest& P : Y.Protests)
		{
			if (P.Group == 1)
			{
				Peak = FMath::Max(Peak, P.Peak);
			}
		}
	}
	FKodOpinionView Hot = O.View();
	const FKodOpinionProtest* Workers = Hot.Protests.FindByPredicate([](const FKodOpinionProtest& P) { return P.Group == 1 && !P.bManual; });
	TestNotNull(TEXT("workers protest on their own"), Workers);
	if (Workers)
	{
		TestTrue(TEXT("cause recorded"), Workers->CausePressure >= 100 && Workers->CauseSatisfaction < 500);
		TestEqual(TEXT("organised workers strike"), Workers->Kind, static_cast<uint8>(FKodOpinionRegistry::Strike));
		TestTrue(TEXT("cause is a living condition"), Workers->Issue <= FKodOpinionRegistry::Work);
	}
	TestTrue(TEXT("escalated"), Peak >= 2);
	TestTrue(TEXT("demands raised"), Hot.OpenDemands() > 0);
	TestTrue(TEXT("chronicle"), Hot.Notes.ContainsByPredicate([](const FKodOpinionNote& N) { return N.Kind == FKodOpinionRegistry::NProtestStarted; }));
	// Repression lowers the level at once; dialogue and concessions end the strike.
	uint32 Strike = KodOpActive(O, 1);
	if (Strike == 0)
	{
		Strike = O.StartProtest(1, 1, FKodOpinionRegistry::Strike);
	}
	TestTrue(TEXT("strike"), Strike != 0);
	const int32 Level = O.View().FindProtest(Strike) ? O.View().FindProtest(Strike)->Level : 0;
	TestTrue(TEXT("repress"), O.Repress(Strike));
	{
		const FKodOpinionView R = O.View();
		TestEqual(TEXT("level down"), R.FindProtest(Strike) ? R.FindProtest(Strike)->Level : -1, Level - 1);
	}
	TestFalse(TEXT("repress twice"), O.Repress(Strike));
	for (uint8 Issue : {FKodOpinionRegistry::Wages, FKodOpinionRegistry::Prices, FKodOpinionRegistry::Work})
	{
		O.SetCondition(Issue, 800, TEXT("Zugeständnis"));
	}
	for (int32 Year = 1951; Year <= 1980 && KodOpActive(O, 1) != 0; ++Year)
	{
		const uint32 Active = KodOpActive(O, 1);
		const FKodOpinionView D = O.View();
		if (D.FindProtest(Active) && !D.FindProtest(Active)->bDialogue)
		{
			TestTrue(TEXT("dialogue"), O.OpenDialogue(Active));
		}
		O.SyncToYear(Year);
	}
	TestEqual(TEXT("strike over"), KodOpActive(O, 1), 0u);
	TestEqual(TEXT("consistent"), O.View().Errors, 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodOpinionGameTest, "KingsOfDawn.Opinion.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodOpinionGameTest::RunTest(const FString& Parameters)
{
	FKodOpinionFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodOpinionRegistry& O = *F.Op;
	TestTrue(TEXT("restricted"), O.SetPressFreedom(FKodOpinionRegistry::Restricted));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("op"), 0));
	// A year of play: one simulated year with the clock.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodOpinionView V = O.View();
	TestEqual(TEXT("opinion follows the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("one more record"), V.History.Num(), 2);
	// Loading the game brings the opinion state of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("op.kodgame")));
	V = O.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("freedom kept"), V.Freedom, static_cast<uint8>(FKodOpinionRegistry::Restricted));
	TestEqual(TEXT("records from the save"), V.History.Num(), 1);
	// A new game starts the example state again; no radio before 1920.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1900, 1, 1, false));
	V = O.View();
	TestEqual(TEXT("state in the new year"), V.Year, 1900);
	TestEqual(TEXT("free press again"), V.Freedom, static_cast<uint8>(FKodOpinionRegistry::Free));
	TestEqual(TEXT("newspapers only"), V.Outlets.Num(), 3);
	TestEqual(TEXT("unions from"), V.UnionsSince, 1824);
	TestTrue(TEXT("unions in 1900"), V.Unions > 0);
	// Antiquity: no unions, no strike risk, workers not unionised.
	TestTrue(TEXT("new game 476"), F.Game->NewGame(true, 0, 476, 1, 1, false));
	V = O.View();
	TestEqual(TEXT("no unions in 476"), V.Unions, 0);
	TestEqual(TEXT("no strike risk in 476"), V.StrikeRisk, 0);
	TestFalse(TEXT("workers cannot strike in 476"), V.Groups.ContainsByPredicate([](const FKodOpinionGroup& G) { return G.bStrike; }));
	TestTrue(TEXT("no strikes in 476"), !V.Protests.ContainsByPredicate([](const FKodOpinionProtest& P) { return P.Kind == FKodOpinionRegistry::Strike; }));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodOpinionPanelTest, "KingsOfDawn.Opinion.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodOpinionPanelTest::RunTest(const FString& Parameters)
{
	FKodOpinionFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetOpinionOpen(true);
	TestTrue(TEXT("open"), P.IsOpinionOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodOpHasText(Root, TEXT("Öffentliche Meinung")));
	// Mockup elements: tabs, actions, "Dialog eröffnen".
	for (const TCHAR* Label : {TEXT("Stimmung"), TEXT("Medien"), TEXT("Unruhen"), TEXT("Gruppen"), TEXT("Forderungen"), TEXT("Zeitungen"), TEXT("Ereignisse"),
		TEXT("Dialog eröffnen"), TEXT("ansehen")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodOpHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Indikatoren"), TEXT("Details"), TEXT("Zufriedenheit"), TEXT("Gewerkschaften"), TEXT("Unternehmer"), TEXT("Streikrisiko"),
		TEXT("Pressefreiheit"), TEXT("Legitimität"), TEXT("Interessengruppen"), TEXT("Meinung zu den Lebensbedingungen"), TEXT("Eigensinn"), TEXT("Aktionen")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodOpHasText(Root, Text));
	}
	TestEqual(TEXT("details"), P.GetOpinionDetails().Num(), 5);
	FKodOpinionRegistry& O = *F.Op;
	// Gruppen: next group.
	const uint32 First = P.GetOpinionGroup();
	P.CycleOpinionGroup();
	TestTrue(TEXT("next group"), P.GetOpinionGroup() != First);
	// Forderungen.
	P.SetOpinionDemandsOpen(true);
	TestTrue(TEXT("demands open"), P.IsOpinionDemandsOpen() && KodOpHasText(Root, TEXT("Eine Gruppe fordert")));
	{
		const FKodOpinionView V = O.View();
		const FKodOpinionDemand* D = V.Demands.FindByPredicate([](const FKodOpinionDemand& X) { return X.State == 0; });
		if (TestNotNull(TEXT("open demand in the fixture"), D))
		{
			const uint32 Id = D->Id;
			TestTrue(TEXT("grant buttons"), KodOpHasButton(Root, TEXT("gewähren")) && KodOpHasButton(Root, TEXT("ablehnen")));
			TestTrue(TEXT("grant"), P.GrantOpinionDemand(Id));
			const FKodOpinionView G = O.View();
			TestEqual(TEXT("granted"), G.FindDemand(Id) ? G.FindDemand(Id)->State : 9, static_cast<uint8>(FKodOpinionRegistry::Granted));
			TestFalse(TEXT("grant twice"), P.GrantOpinionDemand(Id));
		}
	}
	// Medien: Zeitungen, press freedom, closing.
	const uint32 Paper = P.FoundOpinionNewspaper();
	TestTrue(TEXT("newspaper"), Paper != 0);
	TestEqual(TEXT("media tab"), P.GetOpinionTab(), static_cast<uint8>(1));
	TestTrue(TEXT("media texts"), KodOpHasText(Root, TEXT("Medienlandschaft")) && KodOpHasText(Root, TEXT("Neue Zeitung")) && KodOpHasButton(Root, TEXT("Zensiert")));
	TestTrue(TEXT("censor"), P.SetOpinionFreedom(FKodOpinionRegistry::Censored));
	TestTrue(TEXT("capped shown"), KodOpHasText(Root, TEXT("gedämpft")));
	TestTrue(TEXT("state paper under censorship"), P.FoundOpinionNewspaper() != 0);
	TestTrue(TEXT("close"), P.CloseOpinionOutlet(Paper));
	TestTrue(TEXT("free"), P.SetOpinionFreedom(FKodOpinionRegistry::Free));
	// Ereignisse: the chronicle explains the changes.
	P.SetOpinionEventsOpen(true);
	TestTrue(TEXT("chronicle"), KodOpHasText(Root, TEXT("Ereignisse und Ursachen")) && KodOpHasText(Root, TEXT("Pressefreiheit:")));
	TestFalse(TEXT("no event buttons in realism"), KodOpHasButton(Root, TEXT("Polizeigewalt")));
	// Unruhen: a protest with its cause; dialogue and repression.
	TestTrue(TEXT("sandbox"), O.SetMode(1));
	P.SelectOpinionGroup(1);
	uint32 Protest = KodOpActive(O, 1);
	if (Protest == 0)
	{
		Protest = P.StartOpinionProtest();
	}
	TestTrue(TEXT("protest"), Protest != 0);
	P.SetOpinionTab(2);
	TestTrue(TEXT("unrest texts"), KodOpHasText(Root, TEXT("Proteste und Streiks")) && KodOpHasText(Root, TEXT("Ursache:")) && KodOpHasButton(Root, TEXT("unterdrücken")));
	TestTrue(TEXT("dialogue"), P.OpenOpinionDialogue());
	TestTrue(TEXT("dialogue note"), KodOpHasText(Root, TEXT("Dialog mit")));
	TestFalse(TEXT("dialogue twice"), P.DialogueOpinionProtest(KodOpActive(O, 1)));
	TestTrue(TEXT("event in sandbox"), P.TriggerOpinionEvent(FKodOpinionRegistry::PoliceViolence));
	TestTrue(TEXT("event buttons in sandbox"), KodOpHasButton(Root, TEXT("Polizeigewalt")) && KodOpHasText(Root, TEXT("Ereignis: Polizeigewalt")));
	TestEqual(TEXT("consistent"), O.View().Errors, 0);

	// Every row with a button is centred and every tab fits the side panel (431 px).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetOpinionTab(Tab);
		TestEqual(FString::Printf(TEXT("opinion tab %d rows centred beside buttons"), Tab), KodOpMisalignedRows(Root), 0);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("opinion tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}
	P.SetOpinionOpen(false);
	TestFalse(TEXT("closed"), P.IsOpinionOpen());
	return true;
}

#endif
