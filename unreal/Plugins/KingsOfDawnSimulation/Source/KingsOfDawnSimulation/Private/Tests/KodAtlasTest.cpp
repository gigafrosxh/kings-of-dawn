#include "KodAtlas.h"
#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodAtlasShippedTest, "KingsOfDawn.Atlas.Shipped",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodAtlasShippedTest::RunTest(const FString& Parameters)
{
	const FString Path = FKodAtlas::DefaultPath();
	if (!FPaths::FileExists(Path))
	{
		AddError(FString::Printf(TEXT("%s missing: run scripts/build-atlas.sh"), *Path));
		return false;
	}
	FKodAtlas Atlas;
	if (!TestEqual(TEXT("load"), Atlas.LoadFile(Path), EKodStatus::Ok))
	{
		return false;
	}
	uint32 Assertions = 0, Borders = 0, Sources = 0;
	FString Checksum;
	TestEqual(TEXT("info"), Atlas.Info(Assertions, Borders, Sources, Checksum), EKodStatus::Ok);
	TestTrue(TEXT("has data"), Assertions > 1000 && Borders > 1000 && Sources >= 1);

	TArray<FKodAtlasCell> Cells;
	FKodAtlasYear Year;
	TestEqual(TEXT("raster 476"), Atlas.Raster(476, 100, 100, Cells, Year), EKodStatus::Ok);
	TestEqual(TEXT("cells"), Cells.Num(), 10000);
	TestTrue(TEXT("476 covered"), Year.Coverage == EKodAtlasCoverage::Covered && Year.OwnedCells > 0);

	TestEqual(TEXT("raster 2026"), Atlas.Raster(2026, 100, 100, Cells, Year), EKodStatus::Ok);
	TestTrue(TEXT("2026 is a declared gap, nothing interpolated"), Year.Coverage == EKodAtlasCoverage::Gap && Year.OwnedCells == 0);

	FString Json;
	TestEqual(TEXT("json"), Atlas.YearJson(476, Json), EKodStatus::Ok);
	TestTrue(TEXT("json has credits"), Json.Contains(TEXT("\"sources\":[{\"id\":\"A\"")));
	TestEqual(TEXT("bad grid"), Atlas.Raster(476, 7, 100, Cells, Year), EKodStatus::InvalidArgument);
	return true;
}

#endif
