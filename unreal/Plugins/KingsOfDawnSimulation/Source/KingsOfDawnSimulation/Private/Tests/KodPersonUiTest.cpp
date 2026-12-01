#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodPersonRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodPersonUiTest, "KingsOfDawn.Person.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-08 UI smoke test: create, appoint by the rules, death ends offices, source status, character editor lines. */
bool FKodPersonUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodPersonRegistry> Persons = MakeShared<FKodPersonRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Persons->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 State = Polities->GetActive();

	FKodPersonDraft D;
	D.Name = TEXT("Alma Steiner");
	D.Birth = 1872;
	D.Origin = State;
	D.Charisma = 64;
	D.Loyalty = 78;
	TestTrue(TEXT("add"), Persons->Add(D));
	const uint32 Alma = Persons->GetActive();
	D.Name = TEXT("Bern Holzer");
	D.Birth = 1925;
	TestTrue(TEXT("add second"), Persons->Add(D));
	const uint32 Bern = Persons->GetActive();

	TestTrue(TEXT("ruler office"), Persons->CreateOffice(State, 0, TEXT("Bundespräsident"), 1));
	TestFalse(TEXT("second ruler office rejected"), Persons->CreateOffice(State, 0, TEXT("Zweiter"), 1));
	const uint32 Ruler = Persons->OfficeOf(State, 0);
	TestTrue(TEXT("appoint"), Persons->Appoint(Ruler, Alma, 1928));
	TestFalse(TEXT("seat taken"), Persons->Appoint(Ruler, Bern, 1936));
	TestFalse(TEXT("message"), Persons->GetMessage().IsEmpty());
	TestTrue(TEXT("minister office"), Persons->CreateOffice(State, 1, TEXT("Minister"), 5));
	TestFalse(TEXT("under 16"), Persons->Appoint(Persons->OfficeOf(State, 1), Bern, 1936));
	TestTrue(TEXT("16 or older"), Persons->Appoint(Persons->OfficeOf(State, 1), Bern, 1941));
	TestEqual(TEXT("role from office"), Persons->RoleOf(*Persons->Find(Alma)).ToString(), FString(TEXT("Bundespräsident")));

	TestTrue(TEXT("death"), Persons->Die(Alma, 1956));
	TestTrue(TEXT("death ends office"), Persons->FindOffice(Ruler)->Holders.IsEmpty());
	TestFalse(TEXT("dead cannot take office"), Persons->Appoint(Ruler, Alma, 1957));
	TestEqual(TEXT("career closed"), Persons->Find(Alma)->Career[0].To, 1956);

	FKodPersonDraft H = FKodPersonDraft::From(*Persons->Find(Bern));
	H.Source = TEXT("Beispielquelle");
	TestFalse(TEXT("historical needs record"), Persons->Edit(Bern, H));
	H.Record = TEXT("S. 12");
	TestTrue(TEXT("historical with source"), Persons->Edit(Bern, H));
	TestTrue(TEXT("source status"), Persons->Find(Bern)->bHistorical);

	TestTrue(TEXT("generate"), Persons->Generate(42, State, 1936, 5));
	TestEqual(TEXT("persons"), Persons->GetPersons().Num(), 7);
	TestEqual(TEXT("no invariant errors"), Persons->GetErrors(), 0);
	TestEqual(TEXT("portrait pixels"), FKodPersonRegistry::RenderPortrait(7, 110, 140).Num(), 110 * 140 * 4);

	// Character editor in states mode shows the profile lines of the mockup.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetPersonRegistry(Persons);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	Panel->SetPersonEditorOpen(true);
	TestTrue(TEXT("editor open"), Panel->IsPersonEditorOpen());
	Persons->SetActive(Alma);
	const TArray<FText> Lines = Panel->GetPersonTexts();
	if (TestEqual(TEXT("profile lines"), Lines.Num(), 5))
	{
		TestEqual(TEXT("name"), Lines[0].ToString(), FString(TEXT("Alma Steiner")));
		TestEqual(TEXT("birth"), Lines[1].ToString(), FString(TEXT("1872")));
		TestEqual(TEXT("loyalty"), Lines[3].ToString(), FString(TEXT("78 %")));
		TestEqual(TEXT("charisma"), Lines[4].ToString(), FString(TEXT("64 %")));
	}
	Panel->SetPersonEditorOpen(false);
	return true;
}

#endif
