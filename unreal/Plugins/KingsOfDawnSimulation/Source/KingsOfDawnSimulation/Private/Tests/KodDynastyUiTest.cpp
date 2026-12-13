#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodDynastyRegistry.h"
#include "KodGameRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"

// F-09 (#19): dynasties tied to the game (seed house in the game year,
// ageing with the clock, game save), succession by law, and the panel of
// mockup f09 (Stammbaum, Erbfolge, Biografie, Nachfolge simulieren).

namespace
{
	struct FKodDynastyFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodDynastyRegistry> Dyn = MakeShared<FKodDynastyRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodDynastyUiTest");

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
			if (!VM->AttachDynasty(Dyn))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodDynastyFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodDynHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodDynHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodDynastyCoreTest, "KingsOfDawn.Dynasty.Succession",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodDynastyCoreTest::RunTest(const FString& Parameters)
{
	FKodDynastyFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodDynastyRegistry& D = *F.Dyn;
	FKodDynastyView V = D.View();
	TestTrue(TEXT("view without error"), V.Error.IsEmpty());
	TestEqual(TEXT("seed house in the game year"), V.Year, 1936);
	TestEqual(TEXT("two houses"), V.Houses.Num(), 2);
	TestEqual(TEXT("nine members"), V.Members.Num(), 9);
	TestEqual(TEXT("three titles"), V.Titles.Num(), 3);
	TestEqual(TEXT("consistent"), V.Errors, 0);
	const FKodDynastyTitle* Kingdom = V.FindTitle(1);
	if (!TestNotNull(TEXT("kingdom"), Kingdom))
	{
		return false;
	}
	TestEqual(TEXT("male preference heirs"), Kingdom->Heirs, TArray<uint32>{3, 7, 8, 5, 9, 4});
	TestTrue(TEXT("preview without crisis"), Kingdom->bHasPreview && Kingdom->PreviewHeir == 3 && !Kingdom->bPreviewCrisis);
	TestEqual(TEXT("head of house"), V.HeadOf(1), 1u);

	// A cycle in the tree is refused with a readable message.
	TestFalse(TEXT("married widow-to-be refused"), D.Marry(2, 5));
	TestTrue(TEXT("message"), D.GetMessage().ToString().Contains(TEXT("verheiratet")));
	TestFalse(TEXT("siblings refused"), D.Marry(4, 5));
	TestTrue(TEXT("kin message"), D.GetMessage().ToString().Contains(TEXT("Verwandte")));

	// Death triggers succession; the title history stays intact.
	TestTrue(TEXT("king dies"), D.Die(1, FKodDynastyRegistry::CauseAge));
	V = D.View();
	Kingdom = V.FindTitle(1);
	TestEqual(TEXT("Friedrich inherits"), Kingdom->Holder, 3u);
	TestEqual(TEXT("history kept"), Kingdom->History.Num(), 2);
	TestTrue(TEXT("first tenure closed by death"), Kingdom->History[0].Member == 1 && Kingdom->History[0].End.Get(9) == 0 && Kingdom->History[0].To.Get(0) == 1936);
	TestTrue(TEXT("second tenure inherited"), Kingdom->History[1].Start == 1 && !Kingdom->History[1].To.IsSet());
	// The minor grandson needs a regent: his mother.
	TestTrue(TEXT("Friedrich dies"), D.Die(3, FKodDynastyRegistry::CauseBattle));
	V = D.View();
	Kingdom = V.FindTitle(1);
	TestEqual(TEXT("Karl (11) inherits"), Kingdom->Holder, 7u);
	TestEqual(TEXT("mother is regent"), Kingdom->Regent, 6u);
	const FKodDynastyTitle* Duchy = V.FindTitle(3);
	TestTrue(TEXT("elective duchy in crisis"), Duchy && Duchy->Holder == 0 && Duchy->bCrisis);

	// Biography of the late king.
	const TArray<FKodDynastyLifeEvent> Bio = D.Biography(1);
	TestTrue(TEXT("biography born first"), Bio.Num() >= 3 && Bio[0].Kind == FKodDynastyRegistry::Born);
	TestTrue(TEXT("biography ends with death"), Bio.Num() > 0 && Bio.Last().Kind == FKodDynastyRegistry::Died);
	TestEqual(TEXT("death line"), FKodDynastyRegistry::LifeEventText(Bio.Last(), V).ToString(), FString(TEXT("1936 · stirbt: Alter (65 J.)")));

	// Ageing with the game clock: one seeded step per year, reproducible.
	TArray<uint8> Before;
	TestTrue(TEXT("save state"), D.SaveState(Before));
	TestTrue(TEXT("five years"), D.SyncToYear(1941));
	const FKodDynastyView After = D.View();
	TestEqual(TEXT("year moved"), After.Year, 1941);
	TestEqual(TEXT("still consistent"), After.Errors, 0);
	TFunction<void()> Restore = D.PrepareRestore(&Before);
	if (TestTrue(TEXT("restore prepared"), static_cast<bool>(Restore)))
	{
		Restore();
	}
	TestEqual(TEXT("restored year"), D.View().Year, 1936);
	TestTrue(TEXT("same five years again"), D.SyncToYear(1941));
	const FKodDynastyView Again = D.View();
	bool bSame = Again.Members.Num() == After.Members.Num();
	for (int32 I = 0; bSame && I < Again.Members.Num(); ++I)
	{
		bSame = Again.Members[I].Death == After.Members[I].Death;
	}
	TestTrue(TEXT("same deaths for the same years"), bSame);

	// An old save without dynasties starts the seed house in the loaded year.
	TFunction<void()> Old = D.PrepareRestore(nullptr);
	Old();
	TestTrue(TEXT("reseed"), D.SyncToYear(1950));
	TestEqual(TEXT("seed house in 1950"), D.View().Year, 1950);
	TestEqual(TEXT("fresh members"), D.View().Members.Num(), 9);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodDynastyGameTest, "KingsOfDawn.Dynasty.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodDynastyGameTest::RunTest(const FString& Parameters)
{
	FKodDynastyFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodDynastyRegistry& D = *F.Dyn;
	TestTrue(TEXT("abdication"), D.Abdicate(2));
	TestEqual(TEXT("Otto holds the county"), D.View().FindTitle(2)->Holder, 9u);
	const FKodGameView Start = F.Game->View();
	TestEqual(TEXT("game year"), Start.Year, 1936);
	TestTrue(TEXT("save"), F.Game->Save(TEXT("dyn"), 0));
	// A year of play ages the house with the clock.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	TestEqual(TEXT("dynasty follows the game"), D.View().Year, F.Game->View().Year);
	// Loading the game brings the dynasty state of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("dyn.kodgame")));
	const FKodDynastyView V = D.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("abdication kept"), V.FindTitle(2) ? V.FindTitle(2)->Holder : 0u, 9u);
	// A new game starts the seed house again.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1900, 1, 1, false));
	TestEqual(TEXT("seed house in the new year"), D.View().Year, 1900);
	TestEqual(TEXT("county back with Ludwig"), D.View().FindTitle(2)->Holder, 5u);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodDynastyPanelTest, "KingsOfDawn.Dynasty.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodDynastyPanelTest::RunTest(const FString& Parameters)
{
	FKodDynastyFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetDynastyOpen(true);
	TestTrue(TEXT("open"), P.IsDynastyOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodDynHasText(Root, TEXT("Dynastien")));
	for (const TCHAR* Label : {TEXT("Stammbaum"), TEXT("Erbfolge"), TEXT("Biografie"), TEXT("Mitglied hinzufügen"), TEXT("Titel zuweisen"),
		TEXT("Erbenliste"), TEXT("Erbfolge ändern")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodDynHasButton(Root, Label));
	}
	TestTrue(TEXT("tree section"), KodDynHasText(Root, TEXT("Hierarchie / Struktur")));
	TestTrue(TEXT("tree shows the founder"), KodDynHasText(Root, TEXT("Konrad I. Aurelian")));
	TestTrue(TEXT("tree shows the grandson"), KodDynHasText(Root, TEXT("Karl Aurelian")));
	const TArray<FText> Details = P.GetDynastyDetails();
	if (TestEqual(TEXT("five details"), Details.Num(), 5))
	{
		TestEqual(TEXT("Haus"), Details[0].ToString(), FString(TEXT("Haus Aurelian")));
		TestEqual(TEXT("Oberhaupt"), Details[1].ToString(), FString(TEXT("Konrad I. Aurelian")));
		TestEqual(TEXT("Erbfolge"), Details[2].ToString(), FString(TEXT("Primogenitur (Männervorrang)")));
		TestEqual(TEXT("Regent"), Details[3].ToString(), FString(TEXT("Nicht besetzt")));
		TestEqual(TEXT("Ansprüche"), Details[4].ToString(), FString(TEXT("6")));
	}

	// Mitglied hinzufügen: a child of Friedrich and Sophie born in 1936.
	P.SelectDynastyMember(3);
	const uint32 Child = P.AddDynastyChild();
	TestTrue(TEXT("child added"), Child != 0);
	const FKodDynastyView AfterChild = F.Dyn->View();
	const FKodDynastyMember* C = AfterChild.FindMember(Child);
	TestTrue(TEXT("child of both parents"), C && C->Father == 3 && C->Mother == 6 && C->Birth == 1936 && C->Dynasty == 1);
	TestTrue(TEXT("child in the tree"), C && KodDynHasText(Root, C->Name));

	// Erbfolge: heir list, simulation without change, law change.
	P.SetDynastyTab(1);
	TestTrue(TEXT("heir list"), KodDynHasText(Root, TEXT("Erbenliste")));
	TestTrue(TEXT("simulate button"), KodDynHasButton(Root, TEXT("Nachfolge simulieren")));
	TestTrue(TEXT("first heir listed"), KodDynHasText(Root, TEXT("Friedrich Aurelian")));
	TArray<uint8> Before;
	F.Dyn->SaveState(Before);
	P.SimulateDynastySuccession();
	TestTrue(TEXT("preview shown"), P.IsDynastyPreviewShown() && KodDynHasText(Root, TEXT("nichts wurde geändert")));
	TArray<uint8> AfterSim;
	F.Dyn->SaveState(AfterSim);
	TestTrue(TEXT("simulation changes nothing"), Before == AfterSim);
	TestTrue(TEXT("law changed"), P.CycleDynastyRule());
	TestEqual(TEXT("absolute primogeniture"), F.Dyn->View().FindTitle(1)->Rule, static_cast<uint8>(FKodDynastyRegistry::Absolute));
	TestEqual(TEXT("eldest daughter first"), F.Dyn->View().FindTitle(1)->Heirs[0], 4u);

	// Elective duchy: vacancy after death, crisis, grant ends it.
	F.Dyn->Die(3, FKodDynastyRegistry::CauseIllness);
	P.SelectDynastyTitle(3);
	TestTrue(TEXT("crisis shown"), KodDynHasText(Root, TEXT("Nachfolgekrise")));
	P.SelectDynastyMember(5);
	TestTrue(TEXT("grant"), P.GrantDynastyTitle());
	TestTrue(TEXT("crisis over"), !F.Dyn->View().FindTitle(3)->bCrisis);
	TestTrue(TEXT("history row"), KodDynHasText(Root, TEXT("verliehen, gestorben")));

	// Biografie of Friedrich.
	P.SelectDynastyMember(3);
	P.SetDynastyTab(2);
	TestTrue(TEXT("life events"), KodDynHasText(Root, TEXT("Lebensereignisse")));
	TestTrue(TEXT("death recorded"), KodDynHasText(Root, TEXT("stirbt: Krankheit")));
	TestTrue(TEXT("cause row"), KodDynHasText(Root, TEXT("Todesursache")));

	// Every tab fits the side panel (431 px, as the statistics, #394), also with the
	// spouse beside the founder and three generations of indentation.
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SelectDynastyMember(1);
		P.SetDynastyTab(Tab);
		if (Tab == 1)
		{
			P.SimulateDynastySuccession();
		}
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("dynasty tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}

	P.SetDynastyOpen(false);
	TestFalse(TEXT("closed"), P.IsDynastyOpen());
	return true;
}

#endif
