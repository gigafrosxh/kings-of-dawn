#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodGeoEditorUiTest, "KingsOfDawn.Geography.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-04 UI smoke test on the synthetic seed world (8 x 4, row 0 = "##..##.."). */
bool FKodGeoEditorUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	if (!TestTrue(TEXT("seed editor"), Geo->CreateSeed(false)))
	{
		return false;
	}
	TestEqual(TEXT("land mask"), Geo->GetLand().Num(), 32);
	TestFalse(TEXT("sea not selectable"), Geo->ToggleCell(2));
	const int32 UnknownBefore = Geo->GetUnknownLandCells();

	// Verwaltung: province + district; Grenzen: select and take over.
	TestTrue(TEXT("province"), Geo->CreateUnit(1, TEXT("Nordmark"), 0));
	const uint32 Province = Geo->GetActiveUnit();
	TestTrue(TEXT("district"), Geo->CreateUnit(2, TEXT("Westtal"), Province));
	const uint32 District = Geo->GetActiveUnit();
	for (int32 Cell : {0, 1, 8, 9})
	{
		TestTrue(TEXT("select land"), Geo->ToggleCell(Cell));
	}
	TestTrue(TEXT("area"), Geo->SelectionAreaKm2() > 0.0);
	TestTrue(TEXT("assign"), Geo->AssignSelection());
	TestEqual(TEXT("owner"), Geo->GetOwners()[8], District);
	TestEqual(TEXT("delta"), Geo->GetChangedCells().Num(), 4);
	TestEqual(TEXT("unknown cells"), Geo->GetUnknownLandCells(), UnknownBefore - 4);

	// Teilen, then Rückgängig restores the owner.
	Geo->ToggleCell(8);
	Geo->ToggleCell(9);
	TestTrue(TEXT("split"), Geo->SplitActive(TEXT("Südtal")));
	TestNotEqual(TEXT("split owner"), Geo->GetOwners()[8], District);
	const FKodGeoUnit* Province1 = Geo->FindUnit(Province);
	TestTrue(TEXT("province keeps all cells"), Province1 && Province1->Cells == 4);
	TestTrue(TEXT("undo"), Geo->Undo());
	TestEqual(TEXT("undo owner"), Geo->GetOwners()[8], District);

	// Rejected command keeps the state and reports a message.
	Geo->SetActiveUnit(Province);
	Geo->ToggleCell(4);
	TestFalse(TEXT("province with districts owns no cells"), Geo->AssignSelection());
	TestFalse(TEXT("message"), Geo->GetMessage().IsEmpty());
	TestEqual(TEXT("no change"), Geo->GetOwners()[4], 0u);
	TestEqual(TEXT("no invariant errors"), Geo->GetErrors(), 0);

	// Admin map mode and panel with the editor attached.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetMapMode(EKodAtlasMapMode::Admin);
	TestTrue(TEXT("admin needs editor"), VM->GetMapMode() != EKodAtlasMapMode::Admin);
	VM->SetGeoEditor(Geo);
	VM->SetMapMode(EKodAtlasMapMode::Admin);
	TestTrue(TEXT("admin mode"), VM->GetMapMode() == EKodAtlasMapMode::Admin);
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	VM->RenderMap(Pixels, W, H);
	// Centre of cell 1 (row 0, column 1) is owned by the district.
	const FColor Owned = Pixels[(H / 8) * W + W * 3 / 16];
	TestTrue(TEXT("owned cell coloured"), Owned != FColor(168, 158, 128, 255) && Owned != FColor(26, 46, 68, 255));
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	TestTrue(TEXT("admin details"), Panel->GetDetailTexts()[2].ToString().StartsWith(TEXT("Provinzeditor")));
	return true;
}

#endif
