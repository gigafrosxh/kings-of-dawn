#include "KodAtlasViewModel.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodAtlasViewTest, "KingsOfDawn.Atlas.MapView",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodAtlasViewTest::RunTest(const FString& Parameters)
{
	FKodAtlas Atlas;
	if (!TestEqual(TEXT("load shipped atlas"), Atlas.LoadFile(FKodAtlas::DefaultPath()), EKodStatus::Ok))
	{
		return false;
	}
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	TestTrue(TEXT("init"), VM->Initialize(MoveTemp(Atlas), 476));
	TestEqual(TEXT("cells"), VM->GetCells().Num(), 10000);
	TestTrue(TEXT("476 has polities"), VM->GetPolities().Num() > 10 && VM->GetYearInfo().OwnedCells > 0);
	TestEqual(TEXT("year label"), FKodAtlasViewModel::YearLabel(476), FString(TEXT("476 n. Chr.")));
	TestEqual(TEXT("BC label"), FKodAtlasViewModel::YearLabel(-99), FString(TEXT("100 v. Chr.")));
	TestEqual(TEXT("24 reference years"), VM->ReferenceYears().Num(), 24);

	// Every owned cell names a polity valid in the year (no interpolation).
	int32 Unknown = 0;
	for (const FKodAtlasCell& C : VM->GetCells())
	{
		Unknown += C.DeFacto && !VM->FindPolity(C.DeFacto) ? 1 : 0;
	}
	TestEqual(TEXT("owners are polities of the year"), Unknown, 0);

	// Rome around 41.9N 12.5E: grid 3.6 x 1.8 degrees.
	const int32 Col = FMath::FloorToInt32((12.5 + 180.0) / 3.6);
	const int32 Row = FMath::FloorToInt32((41.9 + 90.0) / 1.8);
	VM->SetYear(101);
	VM->SelectCell(Row * 100 + Col);
	const FKodAtlasCell& Rome = VM->GetCells()[Row * 100 + Col];
	const FKodAtlasPolity* Ruler = VM->FindPolity(Rome.DeFacto);
	TestTrue(TEXT("Rome ruled in AD 101"), Ruler != nullptr);
	if (Ruler)
	{
		TestTrue(TEXT("by the Roman Empire"), Ruler->Name.Contains(TEXT("Roman")));
		TestEqual(TEXT("provenance source"), Ruler->Source, FString(TEXT("A")));
	}

	// Declared gap: nothing drawn, reason shown.
	VM->SetYear(2026);
	TestTrue(TEXT("2026 gap"), VM->GetYearInfo().Coverage == EKodAtlasCoverage::Gap && VM->GetYearInfo().OwnedCells == 0);
	TestTrue(TEXT("gap reason"), VM->GetGapReason().Contains(TEXT("2024")));

	// Picking matches the map prototype contract: id = row * 100 + col, row 0 = south.
	const FVector2D Size(800.0, 400.0);
	TestEqual(TEXT("south-west"), SKodAtlasMap::CellAtLocal(Size, FVector2D(0.5, 399.5), 100, 100), 0);
	TestEqual(TEXT("north-east"), SKodAtlasMap::CellAtLocal(Size, FVector2D(799.5, 0.5), 100, 100), 9999);
	TestEqual(TEXT("outside"), SKodAtlasMap::CellAtLocal(FVector2D(1000.0, 400.0), FVector2D(50.0, 200.0), 100, 100), INDEX_NONE);

	// Rendering: size and layer switch.
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	VM->SetYear(476);
	VM->RenderPixels(12, Pixels, W, H);
	TestEqual(TEXT("image size"), FIntPoint(W, H), FIntPoint(1200, 600));
	TArray<FColor> DeJure;
	VM->SetLayer(EKodAtlasLayer::DeJure);
	VM->RenderPixels(12, DeJure, W, H);
	TestTrue(TEXT("layers differ"), Pixels != DeJure);

	// Panel texts.
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	const TArray<FText> D = Panel->GetDetailTexts();
	TestEqual(TEXT("detail lines"), D.Num(), 5);
	TestEqual(TEXT("reference year"), D[0].ToString(), FString(TEXT("476 n. Chr.")));
	TestTrue(TEXT("dataset"), D[1].ToString().Contains(TEXT("Cliopatria")));
	TestTrue(TEXT("keyboard focus"), Panel->SupportsKeyboardFocus());

	// #76: credits carry a CC BY attribution with creators, DOI, license and the modifications.
	if (TestTrue(TEXT("sources"), VM->GetSources().Num() > 0))
	{
		const FString& Credit = VM->GetSources()[0].Attribution;
		for (const TCHAR* Part : {TEXT("Ed Chalstrey"), TEXT("10.5281/zenodo.24518977"), TEXT("CC BY 4.0"), TEXT("Verändert:")})
		{
			TestTrue(FString::Printf(TEXT("credit contains %s"), Part), Credit.Contains(Part));
		}
		TestFalse(TEXT("no obligation text"), Credit.Contains(TEXT("credit creators")));
	}
	return true;
}

#endif
