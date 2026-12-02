#include "KodAdministrationRegistry.h"
#include "KodAtlasViewModel.h"
#include "KodBudgetRegistry.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodBudgetUiTest, "KingsOfDawn.Budget.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-15 UI smoke test: financed budgets only, no unfunded spending, coupons when due, F-12 funding, panel lines. */
bool FKodBudgetUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodAdministrationRegistry> Adm = MakeShared<FKodAdministrationRegistry>();
	TSharedPtr<FKodBudgetRegistry> Bud = MakeShared<FKodBudgetRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Adm->Create() && Bud->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	Adm->SetYear(1936);
	Bud->SetYear(1936);
	TestFalse(TEXT("no treasury yet"), Bud->View(State).bOpen);
	TestFalse(TEXT("invalid currency"), Bud->OpenTreasury(State, 0, TEXT("kd")));
	TestTrue(TEXT("open"), Bud->OpenTreasury(State, 1000));
	TestFalse(TEXT("only once"), Bud->OpenTreasury(State, 1000));

	// Progressive income tax; base 10 000 → 2 400 due at 100 % enforcement.
	TestTrue(TEXT("rule"), Bud->SetTaxBrackets(State, KodTax::Income, {TPair<int64, int32>(0, 0), TPair<int64, int32>(1000, 1000), TPair<int64, int32>(5000, 4000)}));
	TestFalse(TEXT("rate above 100 %"), Bud->SetTaxRate(State, KodTax::Land, 10001));
	TestTrue(TEXT("base"), Bud->SetTaxBase(State, KodTax::Income, 10000));
	TestTrue(TEXT("collect"), Bud->CollectTaxes(State, nullptr));
	TestFalse(TEXT("collect once"), Bud->CollectTaxes(State, nullptr));
	TestEqual(TEXT("revenue"), Bud->View(State).Revenue, static_cast<int64>(2400));

	// Unfinanced budget is not released; spending needs a line and cash.
	int64 Lines[KodSpend::Count] = {500, 9000, 0, 0, 0, 0, 0};
	TestTrue(TEXT("plan"), Bud->PlanBudget(State, Lines, 0, 1000));
	TestFalse(TEXT("unfinanced"), Bud->ReleaseBudget(State));
	TestFalse(TEXT("message"), Bud->GetMessage().IsEmpty());
	Lines[KodSpend::Military] = 3000;
	TestTrue(TEXT("plan 2"), Bud->PlanBudget(State, Lines, 0, 1000));
	TestTrue(TEXT("release"), Bud->ReleaseBudget(State));
	TestFalse(TEXT("no line"), Bud->Spend(State, KodSpend::Health, 1, TEXT("Test")));
	TestTrue(TEXT("spend"), Bud->Spend(State, KodSpend::Military, 3000, TEXT("Test")));
	uint32 Bond = 0;
	TestFalse(TEXT("above borrowing"), Bud->IssueBond(State, 2000, 500, 2));
	TestTrue(TEXT("bond"), Bud->IssueBond(State, 1000, 500, 2, &Bond));
	FKodBudgetView V = Bud->View(State);
	TestEqual(TEXT("cash"), V.Cash, static_cast<int64>(1000 + 2400 - 3000 + 1000));
	TestEqual(TEXT("deficit"), V.Balance, static_cast<int64>(-600));
	TestEqual(TEXT("debt"), V.Debt, static_cast<int64>(1000));
	// The coupon (issued 1 Jan 1936) is due on 1 Jan 1937, not in 1936.
	TestTrue(TEXT("service 1936"), Bud->ServiceDebt(State));
	TestEqual(TEXT("no interest yet"), Bud->View(State).Interest, static_cast<int64>(0));
	Bud->SetYear(1937);
	TestTrue(TEXT("service 1937"), Bud->ServiceDebt(State));
	TestEqual(TEXT("coupon paid"), Bud->View(State).Interest, static_cast<int64>(50));
	Bud->SetYear(1936);

	// F-12: funding moves the line "administration" into the treasury of the civil service.
	TestTrue(TEXT("establish"), Adm->Establish(State, 0, 10, 0, 0, 0));
	TestTrue(TEXT("fund"), Bud->FundAdministration(State, *Adm, 500));
	TestEqual(TEXT("administration treasury"), Adm->Find(State)->Treasury, static_cast<int64>(500));
	TestFalse(TEXT("line used up"), Bud->FundAdministration(State, *Adm, 1));
	TestEqual(TEXT("nothing booked"), Adm->Find(State)->Treasury, static_cast<int64>(500));

	// Panel in states mode shows the detail lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetAdministrationRegistry(Adm);
	VM->SetBudgetRegistry(Bud);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetAdministrationOpen(true);
	Panel->SetBudgetOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsBudgetOpen());
	TestFalse(TEXT("ministries closed"), Panel->IsAdministrationOpen());
	const TArray<FText> Texts = Panel->GetBudgetTexts();
	if (TestEqual(TEXT("lines"), Texts.Num(), 5))
	{
		TestEqual(TEXT("revenue line"), Texts[0].ToString(), FKodBudgetRegistry::MoneyText(2400, TEXT("KDS")).ToString());
		TestEqual(TEXT("balance line"), Texts[2].ToString(), FKodBudgetRegistry::MoneyText(-1100, TEXT("KDS"), true).ToString());
		TestEqual(TEXT("debt line"), Texts[3].ToString(), FKodBudgetRegistry::MoneyText(1000, TEXT("KDS")).ToString());
	}
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Bud->SetTab(static_cast<EKodBudgetTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsBudgetOpen());
	}
	Panel->SetBudgetOpen(false);
	TestEqual(TEXT("no invariant errors"), Bud->View(State).Errors, 0);
	return true;
}

#endif
