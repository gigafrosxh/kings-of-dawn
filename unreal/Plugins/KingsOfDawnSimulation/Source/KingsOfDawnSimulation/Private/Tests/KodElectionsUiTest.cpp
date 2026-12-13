#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodElectionsRegistry.h"
#include "KodGameRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"

// F-11 (#21): parties and elections tied to the game (example parliament in
// the game year, elections on their date, game save), seats by the chosen
// method, balanced votes, suffrage by law, coalitions by consent, and the
// panel of mockup f11 (Parlament, Parteien, Umfragen, Wahl konfigurieren).

namespace
{
	struct FKodElectionsFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodElectionsRegistry> El = MakeShared<FKodElectionsRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodElectionsUiTest");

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
			if (!VM->AttachElections(El))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodElectionsFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodElHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodElHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	int64 KodElSum(const TArray<FKodPartyCount>& L)
	{
		int64 S = 0;
		for (const FKodPartyCount& C : L)
		{
			S += C.Count;
		}
		return S;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodElectionsCoreTest, "KingsOfDawn.Elections.Parliament",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodElectionsCoreTest::RunTest(const FString& Parameters)
{
	FKodElectionsFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodElectionsRegistry& E = *F.El;
	const FKodElectionsView V = E.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty() && V.Errors == 0);
	TestEqual(TEXT("parliament in the game year"), V.Year, 1936);
	TestEqual(TEXT("parties"), V.Parties.Num(), 5);
	TestEqual(TEXT("ideologies"), V.Ideologies.Num(), 6);
	TestEqual(TEXT("districts"), V.Districts.Num(), 4);
	TestTrue(TEXT("elected"), V.bHasLast);
	TestEqual(TEXT("seats"), V.Last.TotalSeats, 165);
	TestEqual(TEXT("majority"), V.Last.Majority, 83);
	TestEqual(TEXT("all seats filled"), static_cast<int32>(KodElSum(V.Last.Seats)), 165);
	// Votes are balanced per district and nationally.
	for (const FKodDistrictResult& R : V.Last.Results)
	{
		TestEqual(TEXT("district balance"), KodElSum(R.Votes) + R.Abstained, R.Eligible);
		TestEqual(TEXT("district seats"), static_cast<int32>(KodElSum(R.Seats)), R.SeatsTotal);
	}
	TestEqual(TEXT("national balance"), V.Last.Votes + V.Last.Abstained, V.Last.Eligible);
	TestEqual(TEXT("D'Hondt in 1936"), V.Last.Law.System, static_cast<uint8>(FKodElectionsRegistry::DHondt));
	// Eligibility follows the law.
	FKodElectoralLaw L = V.Law;
	L.bWomen = false;
	TestTrue(TEXT("men only"), E.SetLaw(L));
	TestEqual(TEXT("half the adults"), E.View().Eligible, V.Adults / 2 * 92 / 100);
	L.MinAge = 30;
	L.bCensus = true;
	TestTrue(TEXT("census"), E.SetLaw(L));
	TestTrue(TEXT("fewer voters"), E.View().Eligible < V.Eligible / 4);
	TestTrue(TEXT("hold"), E.Hold());
	TestEqual(TEXT("eligible as by law"), E.View().Last.Eligible, E.View().Eligible);
	// Seats follow the method: plurality gives each district to one party.
	L = E.View().Law;
	L.System = FKodElectionsRegistry::Plurality;
	L.Threshold = 0;
	TestTrue(TEXT("plurality"), E.SetLaw(L));
	TestTrue(TEXT("hold plurality"), E.Hold());
	for (const FKodDistrictResult& R : E.View().Last.Results)
	{
		TestEqual(TEXT("one winner per district"), R.Seats.Num(), 1);
	}
	L.Threshold = 5;
	TestFalse(TEXT("no threshold under plurality"), E.SetLaw(L));
	TestTrue(TEXT("message"), E.GetMessage().ToString().Contains(TEXT("Sperrklausel")));
	// Realism: no women's suffrage before 1893.
	FKodElectionsRegistry Old;
	TestTrue(TEXT("1850"), Old.Create(1850));
	FKodElectoralLaw OldLaw = Old.View().Law;
	TestEqual(TEXT("plurality in 1850"), OldLaw.System, static_cast<uint8>(FKodElectionsRegistry::Plurality));
	OldLaw.bWomen = true;
	TestFalse(TEXT("women 1850"), Old.SetLaw(OldLaw));
	TestTrue(TEXT("epoch message"), Old.GetMessage().ToString().Contains(TEXT("1893")));
	TestTrue(TEXT("sandbox"), Old.SetMode(1) && Old.SetLaw(OldLaw));
	// Coalitions need consent.
	FKodElectionsRegistry C;
	TestTrue(TEXT("create"), C.Create(1936));
	TestFalse(TEXT("too far apart"), C.ProposeCoalition({1, 2}));
	TestEqual(TEXT("refusal reason"), C.View().Answers.Num() == 2 ? C.View().Answers[1].Reason : 255, static_cast<uint8>(FKodElectionsRegistry::Distance));
	TestFalse(TEXT("no majority"), C.ProposeCoalition({2, 4}));
	TestTrue(TEXT("formed"), C.ProposeCoalition({2, 4, 5}));
	TestTrue(TEXT("majority"), C.View().CoalitionSeats >= 83);
	TestEqual(TEXT("opposition"), C.View().Opposition, TArray<uint32>({1, 3}));
	// Polls sum to 1000 per mille.
	TestEqual(TEXT("poll"), KodElSum(C.Poll(7)), static_cast<int64>(1000));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodElectionsGameTest, "KingsOfDawn.Elections.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodElectionsGameTest::RunTest(const FString& Parameters)
{
	FKodElectionsFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodElectionsRegistry& E = *F.El;
	TestTrue(TEXT("coalition"), E.ProposeCoalition({2, 4, 5}));
	TestTrue(TEXT("early election next year"), E.Schedule(1937));
	TestTrue(TEXT("save"), F.Game->Save(TEXT("el"), 0));
	// The clock reaches the election date: an election is held and the government ends.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodElectionsView V = E.View();
	TestEqual(TEXT("elections follow the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("second election"), V.Elections, 2);
	TestEqual(TEXT("held in 1937"), V.Last.Year, 1937);
	TestFalse(TEXT("government ended"), V.bHasCoalition);
	TestEqual(TEXT("next date"), V.ElectionDate, 1941);
	// Loading the game brings the parliament of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("el.kodgame")));
	V = E.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("one election"), V.Elections, 1);
	TestTrue(TEXT("coalition kept"), V.bHasCoalition && V.Coalition == TArray<uint32>({2, 4, 5}));
	TestEqual(TEXT("date kept"), V.ElectionDate, 1937);
	// A new game starts the example parliament again.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1900, 1, 1, false));
	V = E.View();
	TestEqual(TEXT("parliament in the new year"), V.Year, 1900);
	TestFalse(TEXT("no government"), V.bHasCoalition);
	TestTrue(TEXT("epoch law in 1900"), V.Law.System == FKodElectionsRegistry::DHondt && V.Law.bWomen);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodElectionsPanelTest, "KingsOfDawn.Elections.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodElectionsPanelTest::RunTest(const FString& Parameters)
{
	FKodElectionsFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetElectionsOpen(true);
	TestTrue(TEXT("open"), P.IsElectionsOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodElHasText(Root, TEXT("Parteien & Wahlen")));
	// Mockup elements: Parlament, Sitzverteilung, Wahltermin, Umfrage, Koalition bilden.
	for (const TCHAR* Label : {TEXT("Parlament"), TEXT("Parteien"), TEXT("Umfragen"), TEXT("Partei gründen"), TEXT("Wahl ansetzen"),
		TEXT("Koalition"), TEXT("Wahl konfigurieren")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodElHasButton(Root, Label));
	}
	TestTrue(TEXT("seat distribution"), KodElHasText(Root, TEXT("Sitzverteilung · 1936")));
	TestTrue(TEXT("coalition section"), KodElHasText(Root, TEXT("Koalition bilden")));
	const TArray<FText> D = P.GetElectionsDetails();
	TestEqual(TEXT("details"), D.Num(), 5);
	if (D.Num() == 5)
	{
		TestTrue(TEXT("Sitze"), D[0].ToString().StartsWith(TEXT("165")));
		TestEqual(TEXT("Mehrheit"), D[1].ToString(), FString(TEXT("83")));
		TestEqual(TEXT("Wahltermin"), D[2].ToString(), FString(TEXT("1940")));
		TestTrue(TEXT("Legitimität"), D[3].ToString().EndsWith(TEXT("%")));
		TestTrue(TEXT("Wahlrecht"), D[4].ToString().Contains(TEXT("D'Hondt")) && D[4].ToString().Contains(TEXT("Männer und Frauen ab 21")));
	}
	TestTrue(TEXT("no government yet"), KodElHasText(Root, TEXT("keine – Koalition bilden")));

	// Koalition bilden: refused, then formed.
	P.ToggleCoalitionPartner(1);
	P.ToggleCoalitionPartner(2);
	TestEqual(TEXT("draft"), P.GetCoalitionDraft().Num(), 2);
	TestFalse(TEXT("refused"), P.FormCoalition());
	TestTrue(TEXT("refusal shown"), KodElHasText(Root, TEXT("Programm zu verschieden")));
	P.ToggleCoalitionPartner(1);
	P.ToggleCoalitionPartner(2);
	for (uint32 Party : {2u, 4u, 5u})
	{
		P.ToggleCoalitionPartner(Party);
	}
	TestTrue(TEXT("formed"), P.FormCoalition());
	TestTrue(TEXT("government shown"), KodElHasText(Root, TEXT("Volkspartei, Bauernbund, Nationale Sammlung")));
	TestTrue(TEXT("dissolve"), P.DissolveElectionsCoalition());

	// Parteien: programme within the ideology, campaign, new party.
	P.SetElectionsTab(1);
	P.SelectElectionsParty(3);
	TestTrue(TEXT("programme section"), KodElHasText(Root, TEXT("Wahlprogramm")));
	TestTrue(TEXT("shift"), P.ShiftElectionsProgram(0, 10));
	TestTrue(TEXT("shift 2"), P.ShiftElectionsProgram(0, 10));
	TestTrue(TEXT("shift 3"), P.ShiftElectionsProgram(0, 10));
	TestTrue(TEXT("shift 4"), P.ShiftElectionsProgram(0, 10));
	TestFalse(TEXT("beyond the ideology"), P.ShiftElectionsProgram(0, 10));
	TestTrue(TEXT("campaign"), P.StepElectionsCampaign());
	TestEqual(TEXT("campaign 25"), F.El->View().FindParty(3)->Campaign, static_cast<uint8>(25));
	const uint32 New = P.FoundElectionsParty();
	TestTrue(TEXT("founded"), New == 6 && F.El->View().Parties.Num() == 6);

	// Umfragen: a poll on opening, projection, districts.
	P.SetElectionsTab(2);
	TestEqual(TEXT("poll rows"), P.GetElectionsPollCount(), 6);
	TestTrue(TEXT("projection"), KodElHasText(Root, TEXT("Sitzprojektion")));
	TestTrue(TEXT("districts"), KodElHasText(Root, TEXT("Hauptstadt")));

	// Wahl konfigurieren: law section, census and an election.
	P.SetElectionsConfig(true);
	TestTrue(TEXT("law section"), KodElHasText(Root, TEXT("Wahlgesetz")));
	TestTrue(TEXT("census"), P.ToggleElectionsCensus());
	TestTrue(TEXT("threshold"), P.StepElectionsThreshold(1));
	TestFalse(TEXT("term 0"), P.StepElectionsTerm(-4));
	TestTrue(TEXT("term 5"), P.StepElectionsTerm(1));
	TestTrue(TEXT("Wahl ansetzen"), P.CallElection());
	TestEqual(TEXT("second election"), F.El->View().Elections, 2);
	TestTrue(TEXT("new party in parliament or not, all seats given"), F.El->View().Last.Filled == 165);

	// Every tab fits the side panel (431 px, as statistics and dynasties).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetElectionsTab(Tab);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("elections tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}

	// The command centre lists it; closing works.
	P.SetElectionsOpen(false);
	TestFalse(TEXT("closed"), P.IsElectionsOpen());
	return true;
}

#endif
