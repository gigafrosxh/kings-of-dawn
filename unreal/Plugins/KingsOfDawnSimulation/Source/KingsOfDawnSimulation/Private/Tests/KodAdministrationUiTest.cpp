#include "KodAdministrationRegistry.h"
#include "KodAtlasViewModel.h"
#include "KodConstitutionRegistry.h"
#include "KodGeoEditor.h"
#include "KodPersonRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodAdministrationUiTest, "KingsOfDawn.Administration.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-12 UI smoke test: budget booking, staff and performance, minister change, sandbox deposit, panel lines; F-07 draft text. */
bool FKodAdministrationUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodPersonRegistry> Persons = MakeShared<FKodPersonRegistry>();
	TSharedPtr<FKodAdministrationRegistry> Adm = MakeShared<FKodAdministrationRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Persons->Create() && Adm->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	Adm->SetYear(1936);

	// Civil service with 100 000 in the treasury and salary 10; one interior ministry.
	TestTrue(TEXT("establish"), Adm->Establish(State, 100000, 10, 0, 0, 0));
	TestFalse(TEXT("only one civil service"), Adm->Establish(State, 0, 0, 0, 0, 0));
	uint32 Interior = 0;
	TestTrue(TEXT("found"), Adm->FoundMinistry(State, KodPortfolio::Interior, TEXT("Innenministerium"), 1000, &Interior));
	const FKodServiceInfo* S = Adm->Find(State);
	if (!TestNotNull(TEXT("service"), S) || !TestEqual(TEXT("one ministry"), S->Ministries.Num(), 1))
	{
		return false;
	}
	const uint32 Central = S->Ministries[0].Agencies[0].Id;
	TestTrue(TEXT("staff"), Adm->SetStaff(Central, 1000));
	TestTrue(TEXT("budget"), Adm->SetBudget(Interior, 10000));
	TestEqual(TEXT("budget not booked yet"), Adm->Find(State)->Treasury, static_cast<int64>(100000));

	// Budget is booked: the treasury pays it once per year.
	int64 Paid = 0;
	TestTrue(TEXT("settle"), Adm->Settle(State, &Paid));
	TestEqual(TEXT("paid"), Paid, static_cast<int64>(10000));
	TestEqual(TEXT("treasury"), Adm->Find(State)->Treasury, static_cast<int64>(90000));
	TestFalse(TEXT("year once"), Adm->Settle(State));
	TestEqual(TEXT("full performance"), static_cast<int32>(Adm->Find(State)->Capacity.Capacity), 100);

	// Missing staff lowers performance and moves no money.
	TestTrue(TEXT("dismiss"), Adm->SetStaff(Central, 600));
	TestEqual(TEXT("staffing"), static_cast<int32>(Adm->Find(State)->Capacity.Staffing), 60);
	TestTrue(TEXT("performance lower"), Adm->Find(State)->Capacity.Capacity < 100);
	TestEqual(TEXT("treasury unchanged"), Adm->Find(State)->Treasury, static_cast<int64>(90000));

	// A minister of the polity changes responsibility only.
	TestTrue(TEXT("generate"), Persons->Generate(7, State, 1936, 2));
	const uint32 Person = Persons->GetPersons()[0].Id;
	const int64 TreasuryBefore = Adm->Find(State)->Treasury;
	TestTrue(TEXT("appoint"), Adm->AppointMinister(Persons.Get(), Interior, Person));
	TestEqual(TEXT("minister"), Adm->Find(State)->Ministry(Interior)->Minister, Person);
	TestEqual(TEXT("no money moved"), Adm->Find(State)->Treasury, TreasuryBefore);
	TestFalse(TEXT("unknown person"), Adm->AppointMinister(Persons.Get(), Interior, 999));

	// Deposits are sandbox overrides and logged.
	TestFalse(TEXT("deposit in realism"), Adm->Deposit(State, 5000, TEXT("Test")));
	TestTrue(TEXT("sandbox"), Adm->SetSandbox(true, TEXT("Test")));
	TestTrue(TEXT("deposit"), Adm->Deposit(State, 5000, TEXT("Test")));
	TestEqual(TEXT("log"), Adm->GetLog().Num(), 2);
	TestEqual(TEXT("no invariant errors"), Adm->GetErrors(), 0);

	// Ministries panel in states mode shows the indicator and detail lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetPersonRegistry(Persons);
	VM->SetAdministrationRegistry(Adm);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetPersonEditorOpen(true);
	Panel->SetAdministrationOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsAdministrationOpen());
	TestFalse(TEXT("character editor closed"), Panel->IsPersonEditorOpen());
	const TArray<FText> Lines = Panel->GetAdministrationTexts();
	if (TestEqual(TEXT("lines"), Lines.Num(), 6))
	{
		TestEqual(TEXT("staffing line"), Lines[1].ToString(), FString(TEXT("60 %")));
		TestEqual(TEXT("funding line"), Lines[2].ToString(), FString(TEXT("100 %")));
		TestEqual(TEXT("tax without tax agency"), Lines[3].ToString(), FString(TEXT("0 %")));
	}
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Adm->SetTab(static_cast<EKodAdministrationTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsAdministrationOpen());
	}
	Panel->SetAdministrationOpen(false);

	// F-07: an empty article title gets a placeholder instead of a dangling colon.
	const FString Draft = FKodConstitutionRegistry::ChangeText(FKodConstChange::AddArticle(TEXT(""), TEXT(""))).ToString();
	TestFalse(TEXT("no dangling colon"), Draft.EndsWith(TEXT(": ")) || Draft.EndsWith(TEXT(":")));
	TestEqual(TEXT("titled draft"), FKodConstitutionRegistry::ChangeText(FKodConstChange::AddArticle(TEXT("Neutralität"), TEXT("x"))).ToString(), FString(TEXT("Artikel hinzufügen: Neutralität")));
	return true;
}

#endif
