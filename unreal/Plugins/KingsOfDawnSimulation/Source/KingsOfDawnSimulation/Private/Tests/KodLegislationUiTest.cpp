#include "KodAdministrationRegistry.h"
#include "KodAtlasStartupChecks.h"
#include "KodAtlasViewModel.h"
#include "KodConstitutionRegistry.h"
#include "KodGeoEditor.h"
#include "KodLegislationRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodLegislationStartupCheckTest, "KingsOfDawn.Atlas.StartupChecks.Legislation",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodLegislationStartupCheckTest::RunTest(const FString& Parameters)
{
	constexpr uint32 State = 1;
	for (const int32 Year : {476, 1914})
	{
		AddInfo(FString::Printf(TEXT("Startup year %d"), Year));
		FKodConstitutionRegistry Constitution;
		FKodLegislationRegistry Legislation;
		if (!TestTrue(TEXT("create registries"), Constitution.Create() && Legislation.Create()))
		{
			continue;
		}
		Constitution.SetYear(Year);
		Legislation.SetYear(Year);
		if (!TestTrue(TEXT("establish federal constitution"), Constitution.Establish(State, 4))
			|| !TestTrue(TEXT("seed legislation check"), KodAtlasStartupChecks::SeedLegislation(Legislation, &Constitution, State))
			|| !TestEqual(TEXT("law and follow-up draft"), Legislation.GetLaws().Num(), 2))
		{
			continue;
		}

		const FKodLawInfo& Law = Legislation.GetLaws()[0];
		const FKodLawInfo& Draft = Legislation.GetLaws()[1];
		TestEqual(TEXT("sandbox mode"), Legislation.IsSandbox(), Year == 476);
		TestEqual(TEXT("logged mode changes"), Legislation.GetLogCount(), Year == 476 ? 1 : 0);
		TestTrue(TEXT("law enacted"), Law.IsEnacted());
		TestFalse(TEXT("law not yet in force in the 1 January snapshot"), Law.bInForce);
		TestEqual(TEXT("effective date"), Law.Effective, FString::Printf(TEXT("%04d-07-01"), Year));
		TestEqual(TEXT("schooling before 1 July"), Legislation.Policy(State, 6, 30).Schooling, -1);
		const FKodPolicyInfo JulyPolicy = Legislation.Policy(State, 7, 1);
		TestEqual(TEXT("income tax from 1 July"), JulyPolicy.IncomeTax, 25);
		TestEqual(TEXT("minimum wage from 1 July"), JulyPolicy.MinimumWage, int64{8});
		TestEqual(TEXT("schooling from 1 July"), JulyPolicy.Schooling, 8);
		TestEqual(TEXT("conscription from 1 July"), JulyPolicy.Conscription, 6);
		TestTrue(TEXT("second law remains a draft"), Draft.IsDraft());
		TestEqual(TEXT("follow-up title"), Draft.Title, FString(TEXT("Schulgesetz-Novelle")));
		TestEqual(TEXT("follow-up effective date"), Draft.Effective, FString::Printf(TEXT("%04d-09-01"), Year + 1));
		TestTrue(TEXT("draft repeals the first law"), Draft.Repeals.Contains(Law.Id));
		const FKodLawPreview Preview = Legislation.Preview(Draft.Id, nullptr);
		TestTrue(TEXT("draft preview valid"), Preview.bValid);
		TestEqual(TEXT("draft raises schooling"), Preview.After.Schooling, 9);
		TestEqual(TEXT("no norm conflicts"), Preview.Conflicts.Num(), 0);
		TestTrue(TEXT("no conflict message"), Legislation.GetMessage().IsEmpty());
		TestEqual(TEXT("no invariant errors"), Legislation.GetErrors(), 0);

		const uint32 LawId = Law.Id;
		Legislation.SetYear(Year + 1);
		const FKodLawInfo* ActiveLaw = Legislation.Find(LawId);
		TestTrue(TEXT("law in force in the following 1 January snapshot"), ActiveLaw && ActiveLaw->bInForce);
	}
	return true;
}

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
	TestEqual(TEXT("invalid date is localized"), Leg->GetMessage().ToString(), FString(TEXT("Das angegebene Datum ist ungültig.")));
	Leg->SetYear(1716);
	TestFalse(TEXT("schooling before realism threshold"), Leg->Draft(State, TEXT("Schulgesetz"), {KodTestClause(KodLawParam::Schooling, 8, 5)}, {}, 1716, 7, 1));
	TestEqual(TEXT("schooling error is localized"), Leg->GetMessage().ToString(), FString(TEXT("Schulpflicht ist im Realismusmodus erst ab 1717 zulässig.")));
	Leg->SetYear(1936);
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
	// With no selected law both creation actions are visible.
	const TSharedPtr<FKodLegislationRegistry> EmptyLaws = MakeShared<FKodLegislationRegistry>();
	if (TestTrue(TEXT("empty registry"), EmptyLaws->Create()))
	{
		VM->SetLegislationRegistry(EmptyLaws);
		Panel->SetLegislationOpen(true);
		TestTrue(TEXT("save inputs as draft button"), KodSlateTest::HasText(Panel, TEXT("Eingaben als Entwurf speichern")));
		TestTrue(TEXT("create with default title button"), KodSlateTest::HasText(Panel, TEXT("Entwurf mit Standardtitel anlegen")));
		TestFalse(TEXT("old ambiguous label"), KodSlateTest::HasText(Panel, TEXT("Neuer Entwurf")));
	}
	Panel->SetLegislationOpen(false);
	TestEqual(TEXT("no invariant errors"), Leg->GetErrors(), 0);
	return true;
}

#endif
