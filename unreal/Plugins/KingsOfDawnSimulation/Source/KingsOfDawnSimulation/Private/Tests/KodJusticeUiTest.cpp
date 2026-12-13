#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGameRegistry.h"
#include "KodJusticeRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"

// F-13 (#23): justice tied to the game (example judiciary in the game year,
// one simulated year per game year, game save), constitutional review of
// rules, capacity of the courts, crime without cultural attribution, and the
// panel of mockup f13 (Gerichte, Fallbestand, Rechtsmittel, Grundrechtsstatus,
// Polizei, Reform vorlegen).

namespace
{
	struct FKodJusticeFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodJusticeRegistry> Ju = MakeShared<FKodJusticeRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodJusticeUiTest");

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
			if (!VM->AttachJustice(Ju))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodJusticeFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodJuHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodJuHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodJusticeCoreTest, "KingsOfDawn.Justice.Review",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodJusticeCoreTest::RunTest(const FString& Parameters)
{
	FKodJusticeFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodJusticeRegistry& J = *F.Ju;
	const FKodJusticeView V = J.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty() && V.Errors == 0);
	TestEqual(TEXT("judiciary in the game year"), V.Year, 1936);
	TestEqual(TEXT("courts"), V.Courts.Num(), 3);
	TestEqual(TEXT("court houses"), V.Houses(), 84);
	TestEqual(TEXT("rights"), V.Rights.Num(), FKodJusticeRegistry::RightCount);
	TestEqual(TEXT("one conflict"), V.Conflicts(), 1);
	TestTrue(TEXT("year simulated"), V.bHasLast && V.Last.Year == 1936);
	TestTrue(TEXT("open cases"), V.Pending > 0);
	TestTrue(TEXT("days"), V.bHasDays && V.Days >= 60 && V.Days < 90);
	TestEqual(TEXT("rule of law is the mean"), V.RuleOfLaw, (V.RightsScore + V.NormsScore + V.SpeedScore + V.ClearanceScore) / 4);
	// Constitutional review needs capacity.
	const uint32 Court = V.ConstitutionalCourt;
	TestTrue(TEXT("court"), Court != 0);
	TestTrue(TEXT("no judges"), J.SetJudges(Court, 0));
	TestTrue(TEXT("challenge"), J.Challenge(3) != 0);
	TestEqual(TEXT("pending"), J.View().PendingCases, 1);
	TestEqual(TEXT("second challenge refused"), J.Challenge(3), 0u);
	TestTrue(TEXT("message"), J.GetMessage().ToString().Contains(TEXT("bereits")));
	TestTrue(TEXT("one judge"), J.SetJudges(Court, 1));
	const FKodJusticeView After = J.View();
	TestEqual(TEXT("annulled"), After.FindRule(3)->Status, static_cast<uint8>(FKodJusticeRegistry::Annulled));
	TestEqual(TEXT("decision"), After.Decisions.Num(), 1);
	TestEqual(TEXT("violated assembly"), After.Decisions.Num() == 1 ? After.Decisions[0].Violated : TArray<uint8>(), TArray<uint8>({1}));
	TestEqual(TEXT("no conflict"), After.Conflicts(), 0);
	TestEqual(TEXT("norms indicator"), After.NormsScore, 1000);
	// A restrictable right: the rule is upheld.
	TestTrue(TEXT("challenge press law"), J.Challenge(2) != 0);
	TestEqual(TEXT("upheld"), J.View().CaseOf(2)->Verdict, static_cast<uint8>(FKodJusticeRegistry::Upheld));
	// Guaranteed press freedom: a new rule conflicts.
	TestTrue(TEXT("guarantee speech"), J.SetRight(0, FKodJusticeRegistry::Guaranteed));
	const uint32 Rule = J.EnactRule(TEXT("Zensurerlass"), {0});
	TestTrue(TEXT("enacted"), Rule != 0);
	TestEqual(TEXT("two conflicts"), J.View().Conflicts(), 2);
	TestTrue(TEXT("repeal"), J.RepealRule(Rule));
	TestEqual(TEXT("repealed"), J.View().FindRule(Rule)->Status, static_cast<uint8>(FKodJusticeRegistry::Repealed));
	TestTrue(TEXT("appeal rate"), J.SetAppealRate(200));
	TestFalse(TEXT("appeal rate too high"), J.SetAppealRate(501));
	TestTrue(TEXT("appeal message"), J.GetMessage().ToString().Contains(TEXT("50 %")));
	// Realism: no constitutional court before 1920.
	FKodJusticeRegistry Old;
	TestTrue(TEXT("1900"), Old.Create(1900));
	TestEqual(TEXT("no constitutional court"), Old.View().ConstitutionalCourt, 0u);
	TestEqual(TEXT("no challenge"), Old.Challenge(3), 0u);
	TestTrue(TEXT("no court message"), Old.GetMessage().ToString().Contains(TEXT("kein Verfassungsgericht")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodJusticeGameTest, "KingsOfDawn.Justice.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodJusticeGameTest::RunTest(const FString& Parameters)
{
	FKodJusticeFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodJusticeRegistry& J = *F.Ju;
	TestTrue(TEXT("challenge"), J.Challenge(3) != 0);
	const int32 Local = J.View().Courts[0].Id;
	TestTrue(TEXT("fewer judges"), J.SetJudges(Local, 100));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("ju"), 0));
	// A year of play: one simulated year with the clock; the backlog grows.
	const int64 Before = J.View().Pending;
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodJusticeView V = J.View();
	TestEqual(TEXT("justice follows the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("year simulated"), V.Last.Year, 1937);
	TestTrue(TEXT("backlog grows without capacity"), V.Pending > Before);
	TestEqual(TEXT("capacity used"), V.Courts[0].Decided(), V.Courts[0].Capacity);
	// Loading the game brings the judiciary of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("ju.kodgame")));
	V = J.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("decision kept"), V.Decisions.Num(), 1);
	TestEqual(TEXT("judges kept"), V.Courts[0].Judges, 100);
	// A new game starts the example judiciary again.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1900, 1, 1, false));
	V = J.View();
	TestEqual(TEXT("judiciary in the new year"), V.Year, 1900);
	TestEqual(TEXT("no constitutional court in 1900"), V.Courts.Num(), 2);
	TestEqual(TEXT("no decisions"), V.Decisions.Num(), 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodJusticePanelTest, "KingsOfDawn.Justice.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodJusticePanelTest::RunTest(const FString& Parameters)
{
	FKodJusticeFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetJusticeOpen(true);
	TestTrue(TEXT("open"), P.IsJusticeOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodJuHasText(Root, TEXT("Justiz & Sicherheit")));
	// Mockup elements: Gerichte, Fallbestand, Rechtsmittel, Grundrechtsstatus, Polizei.
	for (const TCHAR* Label : {TEXT("Gerichte"), TEXT("Grundrechte"), TEXT("Polizei"), TEXT("Rechtsmittel"), TEXT("Polizeibudget"), TEXT("Reform vorlegen")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodJuHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Indikatoren"), TEXT("Details"), TEXT("Fallbestand"), TEXT("Bezirksgerichte"), TEXT("Verfassungsgerichtshof")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodJuHasText(Root, Text));
	}
	const TArray<FText> D = P.GetJusticeDetails();
	TestEqual(TEXT("details"), D.Num(), 5);
	if (D.Num() == 5)
	{
		TestEqual(TEXT("Gerichte"), D[0].ToString(), FString(TEXT("84")));
		TestTrue(TEXT("Offene Fälle"), !D[1].ToString().IsEmpty() && D[1].ToString() != TEXT("0"));
		TestTrue(TEXT("Durchschnittsdauer"), D[2].ToString().EndsWith(TEXT("Tage")));
		TestEqual(TEXT("Polizeikräfte"), D[3].ToString(), FText::AsNumber(15800).ToString());
		TestTrue(TEXT("Rechtsstaat"), D[4].ToString().EndsWith(TEXT("%")));
	}
	// Judges of the selected court.
	const uint32 Local = P.GetJusticeCourt();
	const int32 Judges = F.Ju->View().FindCourt(Local)->Judges;
	TestTrue(TEXT("more judges"), P.StepJusticeJudges(10));
	TestEqual(TEXT("judges +10 %"), F.Ju->View().FindCourt(Local)->Judges, Judges + Judges / 10);

	// Rechtsmittel: the rule in conflict, challenged and annulled.
	P.OpenJusticeRemedies();
	TestEqual(TEXT("rights tab"), P.GetJusticeTab(), static_cast<uint8>(1));
	TestEqual(TEXT("conflicting rule selected"), P.GetJusticeRule(), 3u);
	TestTrue(TEXT("rights status section"), KodJuHasText(Root, TEXT("Grundrechtsstatus")));
	TestTrue(TEXT("conflict shown"), KodJuHasText(Root, TEXT("Verfassungskonflikt")));
	TestTrue(TEXT("challenge"), P.ChallengeJusticeRule());
	TestTrue(TEXT("verdict shown"), KodJuHasText(Root, TEXT("verfassungswidrig")));
	TestEqual(TEXT("annulled"), F.Ju->View().FindRule(3)->Status, static_cast<uint8>(FKodJusticeRegistry::Annulled));
	TestTrue(TEXT("decisions section"), KodJuHasText(Root, TEXT("Entscheidungen")));
	// Grundrechte: cycle a status, enact a rule restricting it.
	P.SelectJusticeRight(5);
	TestTrue(TEXT("cycle"), P.CycleJusticeRight());
	TestEqual(TEXT("equality restrictable"), F.Ju->View().RightStatus(5), static_cast<uint8>(FKodJusticeRegistry::Restricted));
	TestTrue(TEXT("cycle back"), P.CycleJusticeRight() && P.CycleJusticeRight());
	TestEqual(TEXT("equality guaranteed"), F.Ju->View().RightStatus(5), static_cast<uint8>(FKodJusticeRegistry::Guaranteed));
	P.SetJusticeReform(true);
	TestTrue(TEXT("reform section"), KodJuHasText(Root, TEXT("Reform")));
	const uint32 Rule = P.EnactJusticeRule();
	TestTrue(TEXT("enacted"), Rule != 0);
	TestEqual(TEXT("new rule selected"), P.GetJusticeRule(), Rule);
	TestTrue(TEXT("conflict note"), KodJuHasText(Root, TEXT("angefochten")));
	TestTrue(TEXT("repeal"), P.RepealJusticeRule());
	TestTrue(TEXT("appeal rate"), P.StepJusticeAppealRate(10));
	TestEqual(TEXT("appeal rate 9 %"), F.Ju->View().AppealRate, 90);

	// Polizei: budget, crime by social factors only, no culture or religion shown.
	P.SetJusticeTab(2);
	const int64 Officers = F.Ju->View().Officers;
	TestTrue(TEXT("budget"), P.StepJusticeOfficers(10));
	TestEqual(TEXT("officers +10 %"), F.Ju->View().Officers, Officers + Officers / 10);
	TestTrue(TEXT("crime section"), KodJuHasText(Root, TEXT("Kriminalität")));
	TestTrue(TEXT("factors note"), KodJuHasText(Root, TEXT("Kultur und Religion fließen nicht ein")));
	TestFalse(TEXT("no culture labels"), KodJuHasText(Root, TEXT("Aurelisch")) || KodJuHasText(Root, TEXT("Vargisch")));
	TestFalse(TEXT("no religion labels"), KodJuHasText(Root, TEXT("Sonnenkirche")) || KodJuHasText(Root, TEXT("Mondgemeinde")));

	// Every tab fits the side panel (431 px).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetJusticeTab(Tab);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("justice tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}
	P.SetJusticeOpen(false);
	TestFalse(TEXT("closed"), P.IsJusticeOpen());
	return true;
}

#endif
