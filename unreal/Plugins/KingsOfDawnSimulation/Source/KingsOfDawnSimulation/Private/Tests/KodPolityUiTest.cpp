#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodPolityUiTest, "KingsOfDawn.Polity.StatesUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-05 UI smoke test: two seed provinces, founding, exile, merge, recognition, states map. */
bool FKodPolityUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Reg = MakeShared<FKodPolityRegistry>();
	if (!TestTrue(TEXT("editor"), Geo->CreateSeed(false)) || !TestTrue(TEXT("registry"), Reg->Create()))
	{
		return false;
	}
	Geo->CreateUnit(1, TEXT("Westmark"), 0);
	const uint32 West = Geo->GetActiveUnit();
	Geo->ToggleCell(0);
	Geo->ToggleCell(1);
	Geo->AssignSelection();
	Geo->CreateUnit(1, TEXT("Ostmark"), 0);
	const uint32 East = Geo->GetActiveUnit();
	Geo->ToggleCell(4);
	Geo->AssignSelection();

	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Reg);
	TestEqual(TEXT("provinces"), VM->ProvinceIds().Num(), 2);
	TestTrue(TEXT("register"), Reg->RegisterTerritories(VM->ProvinceIds()));

	// Founding needs territory or exile; occupied territory is rejected.
	TestTrue(TEXT("found"), Reg->Found(TEXT("Nordland"), 1, 0xAA3333, {West}));
	const uint32 North = Reg->GetActive();
	TestFalse(TEXT("occupied"), Reg->Found(TEXT("Doppelt"), 1, 0x33AA33, {West}));
	TestFalse(TEXT("message"), Reg->GetMessage().IsEmpty());
	TestTrue(TEXT("exile"), Reg->Found(TEXT("Exilrat"), 0, 0x3333AA, {}));
	const uint32 Exile = Reg->GetActive();
	TestEqual(TEXT("exile status"), static_cast<int32>(Reg->Find(Exile)->Status), 1);

	// Possession and recognition independent; transfer makes the exile sovereign.
	TestTrue(TEXT("recognize"), Reg->Recognize(North, true));
	TestTrue(TEXT("transfer"), Reg->TransferToActive({East}));
	TestEqual(TEXT("sovereign"), static_cast<int32>(Reg->Find(Exile)->Status), 0);
	TestTrue(TEXT("recognition kept"), Reg->Find(Exile)->RecognizedBy.Contains(North));
	TestTrue(TEXT("identity"), Reg->SetIdentity(TEXT("Deutsch, Latein"), TEXT("Morgenrot")));
	TestEqual(TEXT("languages"), Reg->Find(Exile)->Languages.Num(), 2);

	// Merge: North into the active (former exile) polity.
	TestTrue(TEXT("merge"), Reg->MergeIntoActive(North));
	TestEqual(TEXT("territory after merge"), Reg->Find(Exile)->Territory.Num(), 2);
	TestEqual(TEXT("north dissolved"), static_cast<int32>(Reg->Find(North)->Status), 2);
	TestEqual(TEXT("no invariant errors"), Reg->GetErrors(), 0);

	// States map: owned cell in polity colour, panel builds in states mode.
	VM->SetMapMode(EKodAtlasMapMode::States);
	TestTrue(TEXT("states mode"), VM->GetMapMode() == EKodAtlasMapMode::States);
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	VM->RenderMap(Pixels, W, H);
	const uint32 C = Reg->Find(Exile)->Color;
	const FColor Expected((C >> 16) & 0xFF, (C >> 8) & 0xFF, C & 0xFF);
	const FColor Got = Pixels[(H / 8) * W + W / 16];
	TestTrue(TEXT("polity colour (plain or highlighted)"), Got.R >= Expected.R && Got.G >= Expected.G && Got.B >= Expected.B && Got != FColor(168, 158, 128, 255));
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	TestTrue(TEXT("states details"), Panel->GetDetailTexts()[2].ToString().StartsWith(TEXT("Staaten")));
	TestEqual(TEXT("states content"), Panel->GetDetailTexts()[4].ToString(), FString(TEXT("1 Staaten im Spielstand")));
	return true;
}

#endif
