#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodHistoricalPolityNames.h"
#include "KodScenarioViewModel.h"
#include "KodSlateTestUtils.h"
#include "Misc/AutomationTest.h"
#include "SKodScenarioPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodScenarioAtlasTest, "KingsOfDawn.Scenario.AtlasSelection",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodScenarioAtlasTest::RunTest(const FString& Parameters)
{
	using KodHistoricalPolityNames::DisplayName;
	TestEqual(TEXT("Han dynasty display name"), DisplayName(TEXT("Han Dynasty")).ToString(), FString(TEXT("Han-Dynastie")));
	TestEqual(TEXT("Visigothic kingdom display name"), DisplayName(TEXT("Visigothic Kingdom")).ToString(), FString(TEXT("Westgotenreich")));
	TestEqual(TEXT("unmapped name fallback"), DisplayName(TEXT("Kidarites")).ToString(), FString(TEXT("Kidarites")));

	// #79: the scenario selection uses the shipped atlas, not the M0 fixture.
	FKodAtlas Atlas;
	if (!TestEqual(TEXT("load shipped atlas"), Atlas.LoadFile(FKodAtlas::DefaultPath()), EKodStatus::Ok))
	{
		return false;
	}
	TSharedRef<FKodAtlasViewModel> Map = MakeShared<FKodAtlasViewModel>(2026);
	TestTrue(TEXT("map init"), Map->Initialize(MoveTemp(Atlas), 2026));
	TSharedRef<FKodScenarioViewModel> VM = MakeShared<FKodScenarioViewModel>(2026, Map->GetAtlas());
	if (!TestTrue(TEXT("setup created"), VM->IsValid()))
	{
		return false;
	}
	TestEqual(TEXT("dataset"), VM->GetView().DatasetId, FString(TEXT("kod.atlas.cliopatria")));
	TestTrue(TEXT("year 1066"), VM->SelectYear(1066));
	const TArray<FKodPolityItem> Polities = VM->GetView().Polities; // copy: commands rebuild the view
	TestTrue(TEXT("historical polities in 1066"), Polities.Num() > 100);
	const FKodPolityItem* Byzantium = Polities.FindByPredicate([](const FKodPolityItem& P) { return P.Name.Contains(TEXT("Byzantine")); });
	TestNotNull(TEXT("Byzantine Empire offered"), Byzantium);
	TestFalse(TEXT("no fixture polities"), Polities.ContainsByPredicate([](const FKodPolityItem& P) { return P.Name.StartsWith(TEXT("Test")); }));
	TestFalse(TEXT("no de jure composites"), Polities.ContainsByPredicate([](const FKodPolityItem& P) { return P.Name.StartsWith(TEXT("(")); }));
	TestTrue(TEXT("quality reconstructed"), Polities.Num() > 0 && Polities[0].Quality == TEXT("reconstructed"));
	const TSharedRef<SKodScenarioPanel> Panel = SNew(SKodScenarioPanel).ViewModel(VM);
	TestTrue(TEXT("German name in scenario selection"), KodSlateTest::HasText(Panel, TEXT("Byzantinisches Reich")));

	// Map click on Constantinople (41.0N, 29.0E) selects its ruler.
	Map->SetYear(1066);
	const int32 Col = FMath::FloorToInt32((29.0 + 180.0) / 3.6);
	const int32 Row = FMath::FloorToInt32((41.0 + 90.0) / 1.8);
	const uint32 Ruler = Map->GetCells()[Row * 100 + Col].DeFacto;
	TestTrue(TEXT("Constantinople ruled"), Ruler != 0);
	const FKodPolityItem* Clicked = Polities.FindByPredicate([Ruler](const FKodPolityItem& P) { return FKodAtlasViewModel::AtlasPolityOf(P.Id) == Ruler; });
	if (TestNotNull(TEXT("ruler is selectable"), Clicked))
	{
		// Copy before selecting: the view (and its polity array) is rebuilt by commands.
		const uint32 ClickedId = Clicked->Id;
		const FString ClickedName = Clicked->Name;
		AddInfo(FString::Printf(TEXT("cell %d ruled by %s"), Row * 100 + Col, *ClickedName));
		TestTrue(TEXT("ruler is Byzantium"), ClickedName.Contains(TEXT("Byzantine")));
		TestTrue(TEXT("select ruler"), VM->SelectPolity(ClickedId));
		TestEqual(TEXT("selected"), VM->GetView().SelectedPolity, ClickedId);
		TestEqual(TEXT("scenario details keep dataset name"), Panel->GetDetailTexts()[2].ToString(), ClickedName);
	}

	// Saves reference the atlas dataset and load against it.
	TArray<uint8> Bytes;
	TestTrue(TEXT("save"), VM->Save(Bytes));
	TSharedRef<FKodScenarioViewModel> Loaded = MakeShared<FKodScenarioViewModel>(2026, Map->GetAtlas());
	TestTrue(TEXT("load with atlas"), Loaded->Load(Bytes));
	TestEqual(TEXT("loaded selection"), Loaded->GetView().SelectedPolity, VM->GetView().SelectedPolity);
	TSharedRef<FKodScenarioViewModel> Fixture = MakeShared<FKodScenarioViewModel>(2026);
	TestFalse(TEXT("fixture setup rejects atlas save"), Fixture->Load(Bytes));
	return true;
}

#endif
