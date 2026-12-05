#include "KodAtlasStartupChecks.h"
#include "KodAtlasViewModel.h"
#include "KodConstitutionRegistry.h"
#include "KodGeoEditor.h"
#include "KodPersonRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"
#include "Widgets/Text/STextBlock.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodConstitutionStartupCheckTest, "KingsOfDawn.Atlas.StartupChecks.Constitution",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodConstitutionStartupCheckTest::RunTest(const FString& Parameters)
{
	for (const int32 Year : {476, 1914})
	{
		const FString Label = FString::Printf(TEXT("%d: "), Year);
		FKodConstitutionRegistry Constitutions;
		if (!TestTrue(Label + TEXT("create registry"), Constitutions.Create()))
		{
			continue;
		}
		Constitutions.SetYear(Year);
		constexpr uint32 State = 1;
		if (!TestTrue(Label + TEXT("seed constitution check"), KodAtlasStartupChecks::SeedConstitution(Constitutions, State)))
		{
			continue;
		}
		const FKodConstitutionInfo* Constitution = Constitutions.Find(State);
		if (TestNotNull(Label + TEXT("constitution"), Constitution))
		{
			TestTrue(Label + TEXT("reform adopted"), Constitution->Amendments.ContainsByPredicate(
				[](const FKodAmendmentInfo& Info) { return Info.Change.Text == TEXT("Neutralität") && Info.Status == TEXT("adopted"); }));
			TestTrue(Label + TEXT("article in constitution"), Constitution->Articles.ContainsByPredicate(
				[](const FKodArticle& Article) { return Article.Title == TEXT("Neutralität"); }));
		}
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodConstitutionUiTest, "KingsOfDawn.Constitution.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-07 UI smoke test: template, powers, reform by procedure, sandbox log, person authorization, panel lines, close button (#119). */
bool FKodConstitutionUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodPersonRegistry> Persons = MakeShared<FKodPersonRegistry>();
	TSharedPtr<FKodConstitutionRegistry> Consts = MakeShared<FKodConstitutionRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Persons->Create() && Consts->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();
	Consts->SetYear(1936);

	// Federal republic (template 4); a second constitution is refused.
	TestTrue(TEXT("establish"), Consts->Establish(State, 4));
	TestFalse(TEXT("only one constitution"), Consts->Establish(State, 0));
	TestEqual(TEXT("unmapped conflict uses German fallback"), Consts->GetMessage().ToString(),
		FString(TEXT("Die Verfassungsaktion steht im Konflikt mit dem aktuellen Stand.")));
	const FKodConstitutionInfo* C = Consts->Find(State);
	if (!TestNotNull(TEXT("constitution"), C))
	{
		return false;
	}
	TestEqual(TEXT("name"), C->Name, FString(TEXT("Bundesstaat")));
	TestTrue(TEXT("legislature declares war"), Consts->MayOrgan(State, KodOrgan::Legislature, 2));
	TestFalse(TEXT("head of state does not"), Consts->MayOrgan(State, KodOrgan::HeadOfState, 2));

	// Reform: the head of state may not propose; the legislature may, and the votes decide.
	TestFalse(TEXT("head cannot amend"), Consts->Propose(State, KodOrgan::HeadOfState, FKodConstChange::Grant(KodOrgan::HeadOfState, 2)));
	TestFalse(TEXT("unauthorized message"), Consts->GetMessage().IsEmpty());
	uint32 A = 0;
	TestTrue(TEXT("propose"), Consts->Propose(State, KodOrgan::Legislature, FKodConstChange::Grant(KodOrgan::HeadOfState, 2), &A));
	TestTrue(TEXT("decide (rejected)"), Consts->Decide(A, 60, 70));
	TestFalse(TEXT("67 % not reached"), Consts->MayOrgan(State, KodOrgan::HeadOfState, 2));
	TestTrue(TEXT("propose again"), Consts->Propose(State, KodOrgan::Legislature, FKodConstChange::Grant(KodOrgan::HeadOfState, 2), &A));
	TestFalse(TEXT("votes must match procedure"), Consts->Decide(A, 80, -1));
	TestEqual(TEXT("procedure error is localized"), Consts->GetMessage().ToString(),
		FString(TEXT("Die angegebenen Abstimmungen passen nicht zum Reformverfahren.")));
	TestTrue(TEXT("decide (adopted)"), Consts->Decide(A, 80, 55));
	TestTrue(TEXT("adopted power"), Consts->MayOrgan(State, KodOrgan::HeadOfState, 2));

	// Sandbox override is refused in realism mode and logged in sandbox mode.
	TestFalse(TEXT("override in realism"), Consts->Override(State, FKodConstChange::Form(2, TEXT("Freistaat")), TEXT("Test")));
	TestTrue(TEXT("sandbox"), Consts->SetSandbox(true, TEXT("Test")));
	TestTrue(TEXT("override"), Consts->Override(State, FKodConstChange::Form(2, TEXT("Freistaat")), TEXT("Test")));
	TestEqual(TEXT("log entries"), Consts->GetLog().Num(), 2);
	TestTrue(TEXT("logged override"), Consts->GetLog().Last().bOverride);
	TestEqual(TEXT("no invariant errors"), Consts->GetErrors(), 0);

	// Persons act through their offices (F-08): the ruler is head of state.
	TestTrue(TEXT("generate"), Persons->Generate(3, State, 1936, 2));
	TestTrue(TEXT("ruler office"), Persons->CreateOffice(State, 0, TEXT("Bundespräsident"), 1));
	const uint32 Ruler = Persons->GetPersons()[0].Id;
	const uint32 Citizen = Persons->GetPersons()[1].Id;
	TestTrue(TEXT("appoint"), Persons->Appoint(Persons->OfficeOf(State, 0), Ruler, 1936));
	TestEqual(TEXT("ruler appoints the government"), Consts->MayPerson(*Persons, Ruler, State, 1, KodOrgan::Government), KodOrgan::HeadOfState);
	TestEqual(TEXT("citizen without office"), Consts->MayPerson(*Persons, Citizen, State, 0, 0), static_cast<uint8>(255));

	// Constitution panel in states mode shows the detail lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetPersonRegistry(Persons);
	VM->SetConstitutionRegistry(Consts);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetPersonEditorOpen(true);
	Panel->SetConstitutionOpen(true);
	TestTrue(TEXT("panel open"), Panel->IsConstitutionOpen());
	TestFalse(TEXT("character editor closed"), Panel->IsPersonEditorOpen());
	const TArray<FText> Lines = Panel->GetConstitutionTexts();
	if (TestEqual(TEXT("detail lines"), Lines.Num(), 5))
	{
		TestEqual(TEXT("form"), Lines[0].ToString(), FString(TEXT("Freistaat")));
		TestTrue(TEXT("legislature"), Lines[1].ToString().Contains(TEXT("Nationalrat")));
		TestEqual(TEXT("courts"), Lines[3].ToString(), FString(TEXT("Eigenständig")));
		TestEqual(TEXT("term"), Lines[4].ToString(), FString(TEXT("6 Jahre")));
	}

	// #119: the close button is at least as wide as its label plus the button padding.
	TSharedRef<SWidget> Close = Panel->MakeCloseButton([]() {});
	Close->SlatePrepass(1.f);
	TSharedRef<STextBlock> Label = SNew(STextBlock).Text(FText::FromString(TEXT("X")));
	Label->SlatePrepass(1.f);
	TestTrue(TEXT("close button fits its label"), Close->GetDesiredSize().X >= Label->GetDesiredSize().X + 8.f);
	TestTrue(TEXT("close button min width"), Close->GetDesiredSize().X >= 30.f);
	Panel->SetConstitutionOpen(false);
	return true;
}

#endif
