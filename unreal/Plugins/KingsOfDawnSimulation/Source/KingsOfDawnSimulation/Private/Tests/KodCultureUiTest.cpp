#include "HAL/FileManager.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodCultureRegistry.h"
#include "KodGameRegistry.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

// F-20 (#30): culture, religion and language tied to the game (example state in
// the game year, one simulated year per game year, game save), multiple
// membership, changes only through traced processes, religious freedom, and the
// panel of mockup f20 (Kultur erstellen, Religion, Sprachanteile, Institutionen,
// Feiertage).

namespace
{
	struct FKodCultureFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodCultureRegistry> Cu = MakeShared<FKodCultureRegistry>();
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodCultureUiTest");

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
			if (!VM->AttachCulture(Cu))
			{
				return false;
			}
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodCultureFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}
	};

	bool KodCuHasText(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	bool KodCuHasButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}).IsValid();
	}

	// Rows of a value and a button (MakeButton: SBorder around SButton) whose value
	// slot is not vertically centred, so the value sits higher than the button text.
	int32 KodCuMisalignedRows(const TSharedRef<SWidget>& Widget)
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
				if (!IsButton(Slot.GetWidget()) && Slot.GetVerticalAlignment() != VAlign_Center && KodSlateTest::FindWidget(Slot.GetWidget(), [](const TSharedRef<SWidget>& W) { return W->GetType() == TEXT("STextBlock"); }).IsValid())
				{
					++Count;
				}
			}
		}
		FChildren* Children = Widget->GetChildren();
		for (int32 Index = 0; Index < Children->Num(); ++Index)
		{
			Count += KodCuMisalignedRows(Children->GetChildAt(Index));
		}
		return Count;
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodCultureCoreTest, "KingsOfDawn.Culture.Processes",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodCultureCoreTest::RunTest(const FString& Parameters)
{
	FKodCultureFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodCultureRegistry& C = *F.Cu;
	const FKodCultureView V = C.View();
	TestTrue(TEXT("view"), V.Error.IsEmpty() && V.Errors == 0);
	TestEqual(TEXT("culture state in the game year"), V.Year, 1936);
	TestEqual(TEXT("cultures"), V.Cultures.Num(), 3);
	TestEqual(TEXT("languages"), V.Languages.Num(), 3);
	TestEqual(TEXT("religions"), V.Religions.Num(), 3);
	TestEqual(TEXT("regions"), V.Regions.Num(), 4);
	TestEqual(TEXT("people"), V.People, static_cast<int64>(6760000));
	TestEqual(TEXT("steps of the simulated year"), V.StepCount, 4);
	TestEqual(TEXT("state religion"), V.StateReligion, 1u);
	TestEqual(TEXT("official language"), V.Official, TArray<uint32>({1}));
	TestEqual(TEXT("freedom tolerated"), V.Freedom, 700);
	// Multiple membership.
	const FKodCultureRegion& Capital = V.Regions[0];
	TestTrue(TEXT("two cultures"), Capital.Sum(FKodCultureRegistry::Culture) > 1000);
	TestTrue(TEXT("two languages"), Capital.Sum(FKodCultureRegistry::Language) > 1000);
	TestTrue(TEXT("religions at most 100 %"), Capital.Sum(FKodCultureRegistry::Religion) <= 1000);
	// Realism caps the rate.
	TestEqual(TEXT("too fast"), C.StartProcess(4, FKodCultureRegistry::Assimilation, 3, 1, 60), 0u);
	TestTrue(TEXT("rate message"), C.GetMessage().ToString().Contains(TEXT("5 %")));
	// A new culture spreads only through a process, traced per year.
	const uint32 Culture = C.Define(FKodCultureRegistry::Culture, TEXT("Insulanisch"));
	TestTrue(TEXT("defined"), Culture != 0);
	TestEqual(TEXT("name taken"), C.Define(FKodCultureRegistry::Culture, TEXT("Insulanisch")), 0u);
	TestTrue(TEXT("taken message"), C.GetMessage().ToString().Contains(TEXT("vergeben")));
	TestEqual(TEXT("no share yet"), C.View().FindRegion(4)->Share(FKodCultureRegistry::Culture, Culture), 0);
	const uint32 Process = C.StartProcess(4, FKodCultureRegistry::Assimilation, 3, Culture, 40);
	TestTrue(TEXT("process"), Process != 0);
	const int32 Before = C.View().FindRegion(4)->Share(FKodCultureRegistry::Culture, 3);
	TestTrue(TEXT("a year"), C.SyncToYear(1937));
	const FKodCultureView After = C.View();
	const FKodCultureProcess* P = After.FindProcess(Process);
	const int32 Moved = After.FindRegion(4)->Share(FKodCultureRegistry::Culture, Culture);
	TestTrue(TEXT("moved"), Moved > 0);
	TestEqual(TEXT("source lost what the target gained"), Before - After.FindRegion(4)->Share(FKodCultureRegistry::Culture, 3), Moved);
	TestEqual(TEXT("traced"), P ? P->Moved : -1, Moved);
	TestTrue(TEXT("step"), After.Steps.Num() > 0 && After.Steps.Last().Process == Process && After.Steps.Last().Moved == Moved);
	TestTrue(TEXT("stop"), C.StopProcess(Process));
	TestFalse(TEXT("stop twice"), C.StopProcess(Process));
	// Religious freedom.
	TestTrue(TEXT("suppressed"), C.SetFreedom(FKodCultureRegistry::Suppressed));
	TestEqual(TEXT("no conversion away from the state religion"), C.StartProcess(1, FKodCultureRegistry::Conversion, 1, 2, 5), 0u);
	TestTrue(TEXT("suppressed message"), C.GetMessage().ToString().Contains(TEXT("Staatsreligion")));
	TestEqual(TEXT("no temple"), C.FoundInstitution(TEXT("Tempel"), FKodCultureRegistry::Worship, 1, 2, 100), 0u);
	TestTrue(TEXT("conversion to the state religion"), C.StartProcess(4, FKodCultureRegistry::Conversion, 3, 1, 5) != 0);
	TestFalse(TEXT("state church needs a religion"), C.SetStateReligion(0));
	TestTrue(TEXT("free"), C.SetFreedom(FKodCultureRegistry::Free) && C.SetStateReligion(0));
	TestEqual(TEXT("freedom indicator"), C.View().Freedom, 1000);
	// Holidays.
	TestTrue(TEXT("holiday"), C.AddHoliday(TEXT("Inselfest"), 7, 1, FKodCultureRegistry::Culture, Culture) != 0);
	TestEqual(TEXT("bad date"), C.AddHoliday(TEXT("Fehler"), 2, 30, FKodCultureRegistry::StateHoliday, 0), 0u);
	TestEqual(TEXT("consistent"), C.View().Errors, 0);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodCultureGameTest, "KingsOfDawn.Culture.GameSave",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodCultureGameTest::RunTest(const FString& Parameters)
{
	FKodCultureFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	FKodCultureRegistry& C = *F.Cu;
	const uint32 Culture = C.Define(FKodCultureRegistry::Culture, TEXT("Insulanisch"));
	TestTrue(TEXT("process"), C.StartProcess(4, FKodCultureRegistry::Assimilation, 3, Culture, 40) != 0);
	TestTrue(TEXT("save"), F.Game->Save(TEXT("cu"), 0));
	// A year of play: one simulated year with the clock.
	TestTrue(TEXT("jump a year"), F.Game->AdvanceDays(370));
	FKodCultureView V = C.View();
	TestEqual(TEXT("culture follows the game"), V.Year, F.Game->View().Year);
	TestEqual(TEXT("one year of steps"), V.StepCount, 9);
	TestTrue(TEXT("spread"), V.FindRegion(4)->Share(FKodCultureRegistry::Culture, Culture) > 0);
	// Loading the game brings the culture state of the save back.
	TestTrue(TEXT("load"), F.Game->Load(F.Dir / TEXT("saves") / TEXT("cu.kodgame")));
	V = C.View();
	TestEqual(TEXT("year from the save"), V.Year, 1936);
	TestEqual(TEXT("culture kept"), V.Cultures.Num(), 4);
	TestEqual(TEXT("steps from the save"), V.StepCount, 4);
	TestEqual(TEXT("not spread yet"), V.FindRegion(4)->Share(FKodCultureRegistry::Culture, Culture), 0);
	// A new game starts the example state again.
	TestTrue(TEXT("new game"), F.Game->NewGame(true, 0, 1900, 1, 1, false));
	V = C.View();
	TestEqual(TEXT("state in the new year"), V.Year, 1900);
	TestEqual(TEXT("example cultures"), V.Cultures.Num(), 3);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodCulturePanelTest, "KingsOfDawn.Culture.PanelUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodCulturePanelTest::RunTest(const FString& Parameters)
{
	FKodCultureFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	SKodAtlasPanel& P = *F.Panel;
	P.SetCultureOpen(true);
	TestTrue(TEXT("open"), P.IsCultureOpen());
	const TSharedRef<SWidget> Root = F.Panel.ToSharedRef();
	TestTrue(TEXT("title"), KodCuHasText(Root, TEXT("Kultur & Religion")));
	// Mockup elements: tabs, Kultur erstellen, Religion erstellen, Sprache bearbeiten, institutions, holidays.
	for (const TCHAR* Label : {TEXT("Kulturen"), TEXT("Religion"), TEXT("Sprachen"), TEXT("Kultur erstellen"), TEXT("Religion erstellen"), TEXT("Sprache bearbeiten"),
		TEXT("Feiertage"), TEXT("Assimilation fördern"), TEXT("Kulturverein gründen")})
	{
		TestTrue(FString::Printf(TEXT("button %s"), Label), KodCuHasButton(Root, Label));
	}
	for (const TCHAR* Text : {TEXT("Indikatoren"), TEXT("Details"), TEXT("Kulturgruppen"), TEXT("Institutionen"), TEXT("Prozesse"), TEXT("Mehrfachzugehörigkeit"),
		TEXT("Traditionen"), TEXT("Verlauf")})
	{
		TestTrue(FString::Printf(TEXT("text %s"), Text), KodCuHasText(Root, Text));
	}
	const TArray<TPair<FText, FText>> D = P.GetCultureDetails();
	TestEqual(TEXT("details"), D.Num(), 5);
	if (D.Num() == 5)
	{
		TestEqual(TEXT("largest culture"), D[0].Key.ToString(), FString(TEXT("Aurelisch")));
		TestTrue(TEXT("percent"), D[0].Value.ToString().EndsWith(TEXT("%")));
		TestEqual(TEXT("groups"), D[3].Value.ToString(), FString(TEXT("3")));
		TestEqual(TEXT("institutions"), D[4].Value.ToString(), FString(TEXT("4")));
	}
	// Kultur erstellen: a new culture, spread by assimilation in a region.
	const uint32 Culture = P.CreateCultureEntry(FKodCultureRegistry::Culture);
	TestTrue(TEXT("created"), Culture != 0);
	TestEqual(TEXT("selected"), P.GetCultureEntry(), Culture);
	TestTrue(TEXT("only through processes"), KodCuHasText(Root, TEXT("nur über Prozesse")));
	const uint32 Process = P.StartCultureProcess();
	TestTrue(TEXT("assimilation"), Process != 0);
	TestTrue(TEXT("process listed"), KodCuHasText(Root, TEXT("Neue Kultur")) && KodCuHasButton(Root, TEXT("beenden")));
	TestTrue(TEXT("association"), P.FoundCultureInstitution() != 0);
	TestEqual(TEXT("one institution more"), F.Cu->View().OpenInstitutions(), 5);
	TestTrue(TEXT("stop"), P.StopCultureProcess(Process));

	// Religion: freedom, state religion, conversion.
	P.SetCultureTab(1);
	TestTrue(TEXT("religions"), KodCuHasText(Root, TEXT("Sonnenkirche")) && KodCuHasText(Root, TEXT("Religionsfreiheit")));
	TestTrue(TEXT("no religion row"), KodCuHasText(Root, TEXT("Ohne Religion")));
	TestTrue(TEXT("freedom"), P.CycleCultureFreedom());
	TestEqual(TEXT("state church"), F.Cu->View().FreedomLevel, static_cast<uint8>(FKodCultureRegistry::StateChurch));
	TestFalse(TEXT("state religion stays"), P.ToggleCultureStateReligion());
	TestTrue(TEXT("state church message"), KodCuHasText(Root, TEXT("Staatsreligion")));
	const uint32 Religion = P.CreateCultureEntry(FKodCultureRegistry::Religion);
	TestTrue(TEXT("religion created"), Religion != 0);
	TestEqual(TEXT("religion tab"), P.GetCultureTab(), static_cast<uint8>(1));
	TestTrue(TEXT("conversion"), P.StartCultureProcess() != 0);
	TestTrue(TEXT("holiday"), P.AddCultureHoliday() != 0);
	TestTrue(TEXT("holidays shown"), P.IsCultureHolidaysOpen() && KodCuHasText(Root, TEXT("Neue Religion-Tag")));

	// Sprachen: Sprachanteile, Sprache bearbeiten, official status, rate.
	P.EditCultureLanguage();
	TestEqual(TEXT("language tab"), P.GetCultureTab(), static_cast<uint8>(2));
	TestTrue(TEXT("edit section"), P.IsCultureEditOpen() && KodCuHasText(Root, TEXT("Sprachanteile")) && KodCuHasText(Root, TEXT("Amtssprache")));
	P.SelectCultureEntry(2);
	TestTrue(TEXT("official"), P.ToggleCultureOfficial());
	TestEqual(TEXT("two official"), F.Cu->View().Official.Num(), 2);
	P.SelectCultureRegion(3);
	TestTrue(TEXT("acquisition"), P.StartCultureProcess() != 0);
	P.SelectCultureEntry(1);
	TestTrue(TEXT("rate +1"), P.StepCultureRate(1));
	const FKodCultureView V = F.Cu->View();
	const FKodCultureProcess* Acq = V.Processes.FindByPredicate([](const FKodCultureProcess& X) { return X.Kind == FKodCultureRegistry::Acquisition && X.Region == 3 && X.To == 1; });
	TestEqual(TEXT("rate 13"), Acq ? Acq->Rate : 0, 13);
	TestTrue(TEXT("rate limit"), !P.StepCultureRate(100));
	TestTrue(TEXT("school"), KodCuHasButton(Root, TEXT("Schule gründen")));
	TestEqual(TEXT("consistent"), F.Cu->View().Errors, 0);

	// v1.6.1: a value beside a button sits on the button's centre line
	// ("Staatsreligion ja [aufheben]", "Region Hauptstadt [Nächste]").
	P.SetCultureHolidays(true);
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetCultureTab(Tab);
		const int32 Misaligned = KodCuMisalignedRows(Root);
		TestEqual(FString::Printf(TEXT("culture tab %d rows centred beside buttons"), Tab), Misaligned, 0);
	}

	// Every tab fits the side panel (431 px).
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		P.SetCultureTab(Tab);
		P.SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("culture tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
	}
	P.SetCultureOpen(false);
	TestFalse(TEXT("closed"), P.IsCultureOpen());
	return true;
}

#endif
