#include "KodAdministrationRegistry.h"
#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodLegislationRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodLegislationUiTest, "KingsOfDawn.Legislation.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

namespace
{
FKodLawClauseInfo KodTestClause(uint8 Param, int64 Value, uint8 Addressee)
{
	FKodLawClauseInfo C;
	C.Parameter = Param;
	C.Value = Value;
	C.Addressee = Addressee;
	return C;
}
}

/** F-10 UI smoke test: invalid parameters rejected, effect only from the date, F-12 salary floor, panel lines. */
bool FKodLegislationUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodAdministrationRegistry> Adm = MakeShared<FKodAdministrationRegistry>();
	TSharedPtr<FKodLegislationRegistry> Leg = MakeShared<FKodLegislationRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Adm->Create() && Leg->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	Adm->SetYear(1936);
	Leg->SetYear(1936);
	// Civil service with salary 10 per post and year.
	TestTrue(TEXT("establish"), Adm->Establish(State, 100000, 10, 0, 0, 0));

	// Invalid parameters are rejected by the Rust core.
	TestFalse(TEXT("tax above 100 %"), Leg->Draft(State, TEXT("Ungültig"), {KodTestClause(KodLawParam::IncomeTax, 150, 5)}, {}, 1936, 7, 1));
	TestFalse(TEXT("invalid date"), Leg->Draft(State, TEXT("Ungültig"), {KodTestClause(KodLawParam::IncomeTax, 25, 5)}, {}, 1936, 13, 1));
	TestEqual(TEXT("no law"), Leg->GetLaws().Num(), 0);

	// A law passed for 1 July 1936 changes nothing before that date.
	uint32 Law = 0;
	TestTrue(TEXT("draft"), Leg->Draft(State, TEXT("Arbeits- und Steuergesetz"), {KodTestClause(KodLawParam::IncomeTax, 25, 5), KodTestClause(KodLawParam::MinimumWage, 8, 2)}, {}, 1936, 7, 1, &Law));
	TestTrue(TEXT("introduce"), Leg->Introduce(nullptr, Law, 2));
	TestTrue(TEXT("vote"), Leg->Vote(Law, 120, 80, 5));
	TestEqual(TEXT("enacted"), Leg->Find(Law)->Status, FString(TEXT("enacted")));
	TestEqual(TEXT("not yet in force (1 Jan)"), Leg->Policy(State).MinimumWage, static_cast<int64>(-1));
	TestEqual(TEXT("in force from 1 Jul"), Leg->Policy(State, 7, 1).MinimumWage, static_cast<int64>(8));
	TestEqual(TEXT("tax from 1 Jul"), Leg->Policy(State, 7, 1).IncomeTax, 25);

	// Preview: the minimum wage raises the civil-service salary (floor = wage x 250).
	const FKodLawPreview Pv = Leg->Preview(Law, Adm.Get());
	if (TestTrue(TEXT("preview"), Pv.bValid && Pv.bCivilService))
	{
		TestEqual(TEXT("salary floor"), Pv.SalaryFloor, static_cast<int64>(2000));
		TestEqual(TEXT("salary after"), Pv.SalaryAfter, static_cast<int64>(2000));
	}

	// The view model applies laws in force to F-12 when the year moves past the date.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetAdministrationRegistry(Adm);
	VM->SetLegislationRegistry(Leg);
	VM->SetMapMode(EKodAtlasMapMode::States);
	VM->SyncLaws();
	TestEqual(TEXT("salary unchanged before the date"), Adm->Find(State)->Salary, static_cast<int64>(10));
	VM->SetYear(1937);
	TestEqual(TEXT("law in force 1937"), Leg->Policy(State).MinimumWage, static_cast<int64>(8));
	TestEqual(TEXT("salary raised to the floor"), Adm->Find(State)->Salary, static_cast<int64>(2000));
	VM->SetYear(1936);

	// Panel: opens instead of the other editors and shows the mockup's detail lines.
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetAdministrationOpen(true);
	Panel->SetLegislationOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsLegislationOpen());
	TestFalse(TEXT("ministries closed"), Panel->IsAdministrationOpen());
	const TArray<FText> Lines = Panel->GetLegislationTexts();
	if (TestEqual(TEXT("lines"), Lines.Num(), 5))
	{
		TestEqual(TEXT("income tax"), Lines[0].ToString(), FString(TEXT("25 %")));
		TestEqual(TEXT("schooling unregulated"), Lines[2].ToString(), FString(TEXT("–")));
		TestEqual(TEXT("effective"), Lines[4].ToString(), FString(TEXT("1. Juli 1936")));
	}
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Leg->SetTab(static_cast<EKodLegislationTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsLegislationOpen());
	}
	Panel->SetLegislationOpen(false);
	TestEqual(TEXT("no invariant errors"), Leg->GetErrors(), 0);
	return true;
}

#endif
