#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodBudgetRegistry.h"
#include "KodFirmRegistry.h"
#include "KodGeoEditor.h"
#include "KodMarketRegistry.h"
#include "KodPolityRegistry.h"
#include "KodSettlementRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"

namespace
{
	TSharedPtr<SButton> KodFirmButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodFirmUiTest, "KingsOfDawn.Firm.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/**
 * F-17 UI smoke test: state firms paid from the treasury, production limited
 * by labour and capacity, sites from F-21, epoch rule, nationalisation with a
 * traceable ownership change, panel lines and the "Fabrik bauen" action.
 */
bool FKodFirmUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodSettlementRegistry> Set = MakeShared<FKodSettlementRegistry>();
	TSharedPtr<FKodBudgetRegistry> Bud = MakeShared<FKodBudgetRegistry>();
	TSharedPtr<FKodFirmRegistry> Firms = MakeShared<FKodFirmRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Set->Create() && Bud->Create() && Firms->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	TestTrue(TEXT("no firms yet"), Firms->View(State).Firms.IsEmpty());

	// Sites from the settlements (test data): labour is 40 % of the inhabitants, no industry jobs yet.
	Set->FoundSettlements(State, {FKodSettlementSeed{10, TEXT("Hauptstadt"), 1000}, FKodSettlementSeed{11, TEXT("Dorf"), 500}}, 1936);
	Firms->EnsureRecipes(1936, State);
	TestEqual(TEXT("sites"), Firms->SyncSettlements(State, *Set), 2);
	FKodFirmView V = Firms->View(State);
	TestEqual(TEXT("recipes"), V.Recipes.Num(), 4);
	TestEqual(TEXT("catalogue prices"), V.Prices.Num(), 4);
	if (const FKodSiteInfo* Site = V.FindSite(10); TestNotNull(TEXT("site"), Site))
	{
		TestEqual(TEXT("labour"), Site->Labour, static_cast<uint64>(400));
		TestEqual(TEXT("no jobs without industry"), Site->Jobs, static_cast<uint64>(0));
	}

	// Founding without a treasury is refused; with a released line "Sonstiges" the treasury pays the capital.
	TestEqual(TEXT("no treasury"), Firms->FoundStateFirm(TEXT("Staatszeche"), State, 5000, 3, 1936, *Bud), 0u);
	TestFalse(TEXT("reason"), Firms->GetMessage().IsEmpty());
	TestTrue(TEXT("treasury"), Bud->OpenTreasury(State, 20000));
	int64 Lines[KodSpend::Count] = {0, 0, 0, 0, 0, 0, 7000};
	TestTrue(TEXT("plan"), Bud->PlanBudget(State, Lines, 0, 0));
	TestTrue(TEXT("release"), Bud->ReleaseBudget(State));
	const int64 CashBefore = Bud->View(State).Cash;
	const uint32 Mine = Firms->FoundStateFirm(TEXT("Staatszeche"), State, 5000, 3, 1936, *Bud);
	TestNotEqual(TEXT("founded"), Mine, 0u);
	TestEqual(TEXT("capital paid"), Bud->View(State).Cash, CashBefore - 5000);
	TestEqual(TEXT("not over the line"), Firms->FoundStateFirm(TEXT("Zweite Zeche"), State, 5000, 3, 1936, *Bud), 0u);
	TestEqual(TEXT("one firm"), Firms->View(State).Firms.Num(), 1);
	// #196: a long name fills the memo; the core refuses the wage and the payment is still reversed.
	const int64 CashFounded = Bud->View(State).Cash;
	TestEqual(TEXT("refused wage"), Firms->FoundStateFirm(FString::ChrN(100, TEXT('A')), State, 1000, -1, 1936, *Bud), 0u);
	TestEqual(TEXT("payment reversed"), Bud->View(State).Cash, CashFounded);
	TestEqual(TEXT("still one firm"), Firms->View(State).Firms.Num(), 1);

	// Production is limited by labour while the town has no industry jobs.
	const uint32 Shaft = Firms->BuildFacility(Mine, 10, 1, 1);
	TestNotEqual(TEXT("facility"), Shaft, 0u);
	// Building staffs the facility to its jobs (500 for one mine); more workers than jobs are refused.
	TestFalse(TEXT("more than jobs"), Firms->Hire(Shaft, 1000));
	TestTrue(TEXT("hire"), Firms->Hire(Shaft, 500));
	TestTrue(TEXT("month"), Firms->AdvanceMonth());
	V = Firms->View(State, Mine);
	if (TestEqual(TEXT("facilities"), V.Selected.Facilities.Num(), 1))
	{
		TestEqual(TEXT("labour limit"), V.Selected.Facilities[0].Limit, 1);
		TestEqual(TEXT("no batches"), V.Selected.Facilities[0].Batches, static_cast<uint64>(0));
	}
	// With jobs the machines limit production.
	TestTrue(TEXT("jobs"), Firms->SetSite(10, 600, 600));
	TestTrue(TEXT("month 2"), Firms->AdvanceMonth());
	V = Firms->View(State, Mine);
	if (TestEqual(TEXT("facilities 2"), V.Selected.Facilities.Num(), 1))
	{
		TestEqual(TEXT("capacity limit"), V.Selected.Facilities[0].Limit, 0);
		TestEqual(TEXT("full capacity"), V.Selected.Facilities[0].Batches, V.Selected.Facilities[0].Capacity);
		TestEqual(TEXT("utilisation"), V.Selected.Utilisation(), 100);
	}
	// #200: expanding after the month keeps that month's utilisation.
	if (V.Selected.Facilities.Num() == 1 && Firms->Invest(Shaft, 1))
	{
		V = Firms->View(State, Mine);
		TestEqual(TEXT("utilisation after expanding"), V.Selected.Utilisation(), 100);
		TestTrue(TEXT("current capacity grew"), V.Selected.Facilities[0].Capacity > V.Selected.Facilities[0].MonthCapacity);
	}
	else
	{
		AddError(FString::Printf(TEXT("invest: %s"), *Firms->GetMessage().ToString()));
	}
	TestTrue(TEXT("coal sold"), V.Selected.Revenue > 0);
	TestEqual(TEXT("no invariant errors"), V.Errors, 0);

	// Epoch rule: no steelworks in 1700 (realism), but in sandbox.
	FKodFirmRegistry Early;
	TestTrue(TEXT("early"), Early.Create());
	const uint32 Old = Early.FoundFirm(TEXT("Alte Hütte"), State, {{FKodParty{KodFirmTag::Polity, State}, 10000}}, 2, 1700);
	TestNotEqual(TEXT("early firm"), Early.View(State, Old).Selected.AvailabilityOf(4), KodFirmTag::Available);
	TestTrue(TEXT("sandbox"), Early.SetSandbox(true, TEXT("Test")));
	TestEqual(TEXT("epoch lifted"), Early.View(State, Old).Selected.AvailabilityOf(4), KodFirmTag::Available);

	// Nationalisation: a private firm (test data) passes to the state; the treasury pays and the change is logged.
	const uint32 Mill = Firms->FoundFirm(TEXT("Privatsägewerk"), State, {{FKodParty{KodFirmTag::Person, 7}, 800}}, 2, 1936);
	TestNotEqual(TEXT("private firm"), Mill, 0u);
	const int64 CashNat = Bud->View(State).Cash;
	TestTrue(TEXT("nationalised"), Firms->NationaliseFunded(Mill, State, 800, *Bud));
	TestEqual(TEXT("compensation paid"), Bud->View(State).Cash, CashNat - 800);
	V = Firms->View(State, Mill);
	TestEqual(TEXT("state firm"), V.Selected.Kind, KodFirmTag::State);
	// Founding and nationalisation are both logged.
	if (TestEqual(TEXT("ownership logged"), V.Selected.Ownership.Num(), 2))
	{
		const FKodOwnershipChange& Change = V.Selected.Ownership.Last();
		TestEqual(TEXT("from the person"), Change.From.Kind, KodFirmTag::Person);
		TestEqual(TEXT("to the state"), Change.To.Id, State);
		TestEqual(TEXT("price"), Change.Price, static_cast<int64>(800));
	}
	// Over the released line: nothing is paid and the firm stays private.
	const uint32 Shop = Firms->FoundFirm(TEXT("Privatwerkstatt"), State, {{FKodParty{KodFirmTag::Person, 8}, 600}}, 2, 1936);
	const int64 CashOver = Bud->View(State).Cash;
	TestFalse(TEXT("over the line refused"), Firms->NationaliseFunded(Shop, State, 5000, *Bud));
	TestEqual(TEXT("nothing paid"), Bud->View(State).Cash, CashOver);
	TestEqual(TEXT("still private"), Firms->View(State, Shop).Selected.Kind, KodFirmTag::Private);
	// Rejected by the core after payment: the payment is reversed.
	TestFalse(TEXT("already state-owned"), Firms->NationaliseFunded(Mill, State, 100, *Bud));
	TestEqual(TEXT("payment reversed"), Bud->View(State).Cash, CashOver);

	// Panel in states mode shows the detail lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetSettlementRegistry(Set);
	VM->SetBudgetRegistry(Bud);
	VM->SetFirmRegistry(Firms);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetSettlementOpen(true);
	Panel->SetFirmOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsFirmOpen());
	TestFalse(TEXT("settlement closed"), Panel->IsSettlementOpen());
	Firms->SetFirm(Mine);
	Firms->SetTab(EKodFirmTab::Firms);
	const FKodFirmDetail Detail = Firms->View(State, Mine).Selected;
	TArray<FText> Texts = Panel->GetFirmTexts();
	if (TestEqual(TEXT("lines"), Texts.Num(), 5))
	{
		TestEqual(TEXT("firm"), Texts[0].ToString(), FString(TEXT("Staatszeche")));
		TestEqual(TEXT("owners"), Texts[1].ToString(), FString(TEXT("Staat Rotweißland 100 %")));
		TestEqual(TEXT("workers"), Texts[2].ToString(), FText::AsNumber(Detail.Workers()).ToString());
		TestEqual(TEXT("capacity"), Texts[3].ToString(), FString(TEXT("100 %")));
		TestEqual(TEXT("profit"), Texts[4].ToString(), FKodFirmRegistry::MoneyText(Detail.Profit).ToString());
	}
	TestTrue(TEXT("process chain"), KodSlateTest::HasText(Panel, TEXT("Prozesskette")));
	TestTrue(TEXT("nationalise button"), KodSlateTest::HasText(Panel, TEXT("Verstaatlichen")));

	const FString FullShare = FKodFirmRegistry::ShareText(10000).ToString();
	const FString FoundingPrice = FKodFirmRegistry::MoneyText(5000).ToString();
	TestTrue(TEXT("state founding row"), KodSlateTest::HasText(Panel,
		FString::Printf(TEXT("Gründung: %s an Staat Rotweißland für %s"), *FullShare, *FoundingPrice)));

	const FString BookValue = FKodFirmRegistry::MoneyText(FMath::Max<int64>(0, Detail.Equity)).ToString();
	TestTrue(TEXT("privatisation price on its own line"), KodFirmButton(Panel,
		FString::Printf(TEXT("Privatisieren an Belegschaft\n(%s)"), *BookValue)).IsValid());

	if (V.Selected.Ownership.Num() == 2)
	{
		Firms->SetFirm(Mill);
		const FKodOwnershipChange& Change = V.Selected.Ownership.Last();
		const FString Period = FKodMarketRegistry::PeriodText(Change.Year, Change.Month).ToString();
		const FString Seller = FKodFirmRegistry::PartyText(FKodParty{KodFirmTag::Person, 7}).ToString();
		const FString Price = FKodFirmRegistry::MoneyText(800).ToString();
		TestTrue(TEXT("nationalisation row names the state"), KodSlateTest::HasText(Panel,
			FString::Printf(TEXT("%s: %s von %s an Staat Rotweißland für %s"), *Period, *FullShare, *Seller, *Price)));
		Firms->SetFirm(Mine);
	}

	// "Fabrik bauen": a second coal mine in the capital.
	Firms->SetRecipe(1);
	Firms->SetPlace(10);
	const TSharedPtr<SButton> Build = KodFirmButton(Panel, FString::Printf(TEXT("Fabrik bauen: Kohlezeche in Hauptstadt (%s)"), *FKodFirmRegistry::MoneyText(2000).ToString()));
	if (TestTrue(TEXT("build button"), Build.IsValid()))
	{
		Build->SimulateClick();
		TestEqual(TEXT("second facility"), Firms->View(State, Mine).Selected.Facilities.Num(), 2);
	}
	for (uint8 Tab = 0; Tab < 3; ++Tab)
	{
		Firms->SetTab(static_cast<EKodFirmTab>(Tab));
		TestTrue(TEXT("tab builds"), Panel->IsFirmOpen());
	}
	TestTrue(TEXT("input row"), KodSlateTest::HasText(Panel, TEXT("Input")));
	TestTrue(TEXT("output row"), KodSlateTest::HasText(Panel, TEXT("Output")));
	Firms->SetTab(EKodFirmTab::Production);
	TestTrue(TEXT("limit shown"), KodSlateTest::HasText(Panel, TEXT("Produktionsrezepte")));
	Panel->SetFirmOpen(false);
	TestFalse(TEXT("closed"), Panel->IsFirmOpen());
	return true;
}

#endif
