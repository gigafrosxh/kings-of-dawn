#include "KodAtlasViewModel.h"
#include "KodBudgetRegistry.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "KodPopulationRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodPopulationUiTest, "KingsOfDawn.Population.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-19 UI smoke test: balance per year, no negative cohorts, internal migration cancels out nationally, provenance marks, F-15 tax base, panel lines. */
bool FKodPopulationUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodBudgetRegistry> Bud = MakeShared<FKodBudgetRegistry>();
	TSharedPtr<FKodPopulationRegistry> Pop = MakeShared<FKodPopulationRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Bud->Create() && Pop->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	TestTrue(TEXT("no regions yet"), Pop->View(State).Regions.IsEmpty());

	// Model pyramid: deterministic rounding keeps every person.
	uint64 M[KodPop::AgeBands], F[KodPop::AgeBands];
	FKodPopulationRegistry::ModelPyramid(1234567, M, F);
	uint64 Sum = 0;
	for (int32 i = 0; i < KodPop::AgeBands; ++i)
	{
		Sum += M[i] + F[i];
	}
	TestEqual(TEXT("pyramid keeps persons"), Sum, static_cast<uint64>(1234567));

	// Two regions with model cohorts (test data, marked estimated).
	const TArray<FKodPopRegionSeed> Seeds = {FKodPopRegionSeed{10, TEXT("Hauptstadt"), 100000}, FKodPopRegionSeed{11, TEXT("Land"), 300000}};
	TestEqual(TEXT("registered"), Pop->RegisterFromMap(State, Seeds, 1936), 2);
	TestEqual(TEXT("only once"), Pop->RegisterFromMap(State, Seeds, 1936), 0);
	TestFalse(TEXT("duplicate message"), Pop->GetMessage().IsEmpty());
	FKodPopulationView V = Pop->View(State);
	TestEqual(TEXT("start year"), V.Year, 1936);
	TestEqual(TEXT("population"), V.Population, static_cast<uint64>(400000));
	TestTrue(TEXT("estimated"), V.bEstimated);
	TestTrue(TEXT("source note"), V.Sources.Contains(FString(FKodPopulationRegistry::ModelSource)));
	TestEqual(TEXT("regions"), V.Regions.Num(), 2);
	TestTrue(TEXT("labour force"), V.LabourForce > 0 && V.LabourForce < V.Population);

	// Migration is validated on sender and receiver.
	TestFalse(TEXT("same region"), Pop->Migrate(10, 10, 1));
	TestFalse(TEXT("sender too small"), Pop->Migrate(10, 11, 200000));
	TestFalse(TEXT("unknown receiver"), Pop->Migrate(10, 99, 1));
	TestTrue(TEXT("internal"), Pop->Migrate(11, 10, 5000));
	TestTrue(TEXT("immigration"), Pop->Migrate(KodPop::Abroad, 10, 2000));
	TestEqual(TEXT("receiver"), Pop->View(State, 10).Population, static_cast<uint64>(107000));
	TestEqual(TEXT("sender"), Pop->View(State, 11).Population, static_cast<uint64>(295000));

	// One closed year: balance holds, internal migration cancels out nationally, no negative cohorts.
	TestTrue(TEXT("advance"), Pop->AdvanceYear());
	V = Pop->View(State);
	const FKodDemographicFlow& L = V.LastYear;
	TestEqual(TEXT("year"), V.Year, 1937);
	TestTrue(TEXT("births and deaths"), L.Births > 0 && L.Deaths > 0);
	TestEqual(TEXT("internal cancels"), L.InInternal, L.OutInternal);
	TestEqual(TEXT("net migration"), L.NetMigration, static_cast<int64>(2000));
	TestEqual(TEXT("seeded"), L.Seeded, static_cast<uint64>(400000));
	TestEqual(TEXT("balance"), L.End, static_cast<int64>(L.Start + L.Seeded + L.Births - L.Deaths + L.InExternal - L.OutExternal));
	TestEqual(TEXT("end is population"), L.End, static_cast<int64>(V.Population));
	TestEqual(TEXT("no invariant errors"), V.Errors, 0);

	// F-15: household income becomes the income tax base of the treasury.
	Bud->SetYear(1937);
	TestTrue(TEXT("treasury"), Bud->OpenTreasury(State, 0));
	int64 Base = 0;
	TestTrue(TEXT("sync budget"), Pop->SyncBudget(State, *Bud, &Base));
	TestTrue(TEXT("base from income"), Base > 0 && Base == V.Income);
	TestEqual(TEXT("budget base"), Bud->View(State).Base[KodTax::Income], Base);

	// Panel in states mode shows the detail lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1937);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetBudgetRegistry(Bud);
	VM->SetPopulationRegistry(Pop);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetBudgetOpen(true);
	Panel->SetPopulationOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsPopulationOpen());
	TestFalse(TEXT("budget closed"), Panel->IsBudgetOpen());
	TArray<FText> Texts = Panel->GetPopulationTexts();
	if (TestEqual(TEXT("lines"), Texts.Num(), 5))
	{
		TestEqual(TEXT("inhabitants"), Texts[0].ToString(), FKodPopulationRegistry::PersonsText(static_cast<int64>(V.Population)).ToString());
		TestEqual(TEXT("birth rate"), Texts[1].ToString(), FKodPopulationRegistry::PerMilleText(L.BirthRate).ToString());
		TestEqual(TEXT("net migration line"), Texts[3].ToString(), FKodPopulationRegistry::PersonsText(2000, true).ToString());
		TestEqual(TEXT("urban line"), Texts[4].ToString(), FKodPopulationRegistry::ShareText(V.UrbanBp).ToString());
	}
	// Region scope: the receiving region shows its own inflow.
	Pop->SetRegion(10);
	Texts = Panel->GetPopulationTexts();
	TestTrue(TEXT("region net migration"), Texts.Num() == 5 && Texts[3].ToString() == FKodPopulationRegistry::PersonsText(Pop->View(State, 10).LastYear.NetMigration, true).ToString());
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Pop->SetTab(static_cast<EKodPopulationTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsPopulationOpen());
	}
	Panel->SetPopulationOpen(false);
	TestFalse(TEXT("closed"), Panel->IsPopulationOpen());
	return true;
}

#endif
