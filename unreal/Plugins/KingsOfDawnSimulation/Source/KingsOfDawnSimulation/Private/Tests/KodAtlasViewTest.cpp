#include "KodAtlasViewModel.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "Internationalization/Internationalization.h"
#include "KodSlateTestUtils.h"
#include "Misc/App.h"
#include "Misc/ConfigCacheIni.h"
#include "Widgets/Layout/SBorder.h"

namespace
{
	TOptional<FColor> AtlasLegendColor(const TSharedRef<SWidget>& Panel, const FString& Label)
	{
		const TSharedPtr<SWidget> Row = KodSlateTest::FindWidget(Panel, [&Label](const TSharedRef<SWidget>& Widget)
		{
			FChildren* Children = Widget->GetChildren();
			return Widget->GetType() == TEXT("SHorizontalBox") && Children->Num() == 2
				&& Children->GetChildAt(1)->GetType() == TEXT("STextBlock")
				&& KodSlateTest::HasText(Children->GetChildAt(1), Label);
		});
		if (Row.IsValid())
		{
			const TSharedPtr<SWidget> Swatch = KodSlateTest::FindWidget(Row->GetChildren()->GetChildAt(0), [](const TSharedRef<SWidget>& Widget)
			{
				return Widget->GetType() == TEXT("SBorder");
			});
			if (Swatch.IsValid())
			{
				return StaticCastSharedPtr<SBorder>(Swatch)->GetBorderBackgroundColor().GetSpecifiedColor().ToFColor(true);
			}
		}
		return {};
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodGermanNumberTest, "KingsOfDawn.Ui.GermanNumberFormatting",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodGermanNumberTest::RunTest(const FString& Parameters)
{
	FString Locale;
	GConfig->GetString(TEXT("Internationalization"), TEXT("Locale"), Locale, GGameIni);
	TestEqual(TEXT("configured game locale"), Locale, FString(TEXT("de")));
	// The editor keeps its own locale. Game clients must pick up the configured locale at startup.
	const FCulturePtr TargetCulture = FApp::IsGame() ? FCulturePtr() : FInternationalization::Get().GetCulture(Locale);
	TestEqual(TEXT("German thousands separator"), FText::AsNumber(28154, nullptr, TargetCulture).ToString(), FString(TEXT("28.154")));
	return true;
}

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
	TestEqual(TEXT("outside"), SKodAtlasMap::CellAtLocal(Size, FVector2D(-5.0, 200.0), 100, 100), INDEX_NONE);
	// A 1186 x 880 widget (scenario screen) is filled: at zoom 1 the full height shows, centred.
	const FVector2D Tall(1186.0, 880.0);
	TestEqual(TEXT("fill: top centre"), SKodAtlasMap::UvAtLocal(Tall, FVector2D(593.0, 0.0), 1.0, FVector2D(0.5, 0.5)), FVector2D(0.5, 0.0));
	// Zoom 2 around the centre: the widget centre still maps to world UV (0.5, 0.5), the corner to 0.25.
	TestEqual(TEXT("zoomed centre"), SKodAtlasMap::UvAtLocal(Size, FVector2D(400.0, 200.0), 2.0, FVector2D(0.5, 0.5)), FVector2D(0.5, 0.5));
	TestEqual(TEXT("zoomed corner"), SKodAtlasMap::UvAtLocal(Size, FVector2D(0.0, 0.0), 2.0, FVector2D(0.5, 0.5)), FVector2D(0.25, 0.25));

	// Rendering (#86): high-resolution image from the polygons, layers differ.
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	VM->SetYear(476);
	VM->RenderMap(Pixels, W, H);
	TestEqual(TEXT("image size"), FIntPoint(W, H), FIntPoint(4096, 2048));
	TArray<FColor> DeJure;
	VM->SetLayer(EKodAtlasLayer::DeJure);
	VM->RenderMap(DeJure, W, H);
	TestTrue(TEXT("layers differ"), Pixels != DeJure);
	VM->SetLayer(EKodAtlasLayer::DeFacto);

	// Zoom LOD (F-03): no detail while the base image is sharp enough; a zoomed view gets a
	// cut of a finer virtual world image that wraps over the antimeridian.
	TestEqual(TEXT("no LOD at zoom 1"), FKodAtlasViewModel::DetailWindow(0.0, 0.0, 1.0, 1.0, 1600).Width, 0u);
	const FKodAtlasWindow Seam = FKodAtlasViewModel::DetailWindow(-1.0 / 64.0, 0.4, 0.05, 0.05, 1600);
	TestEqual(TEXT("LOD world width"), Seam.FullWidth, 32000u);
	TestEqual(TEXT("LOD 2:1"), Seam.FullHeight, 16000u);
	TestEqual(TEXT("LOD starts west of the seam"), Seam.X0, 31500u);
	TestTrue(TEXT("LOD wraps"), Seam.X0 + Seam.Width > Seam.FullWidth && Seam.Width <= FKodAtlasViewModel::MaxDetailSide);
	TArray<FColor> Detail;
	TestTrue(TEXT("LOD render"), VM->RenderDetail(Seam, Detail));
	TestEqual(TEXT("LOD pixels"), Detail.Num(), static_cast<int32>(Seam.Width * Seam.Height));
	{
		// Same colour as the base image well inside a territory/land area (10° E, 23° N).
		const FKodAtlasWindow Sahara{8192, 4096, (180 + 10) * 8192 / 360 - 32, (90 - 23) * 4096 / 180 - 32, 64, 64};
		TArray<FColor> Cut;
		TestTrue(TEXT("LOD Sahara"), VM->RenderDetail(Sahara, Cut));
		const int32 BaseIndex = ((90 - 23) * 2048 / 180) * 4096 + (180 + 10) * 4096 / 360;
		TestEqual(TEXT("LOD matches base colour"), Cut[32 * 64 + 32], Pixels[BaseIndex]);
	}
	{
		// Terrain mode needs a raster; a 2 x 1 test raster on a separate view model suffices.
		TSharedRef<FKodAtlasViewModel> TerrainVM = MakeShared<FKodAtlasViewModel>(2026);
		FKodAtlas TerrainAtlas;
		TerrainAtlas.LoadFile(FKodAtlas::DefaultPath());
		TerrainVM->Initialize(MoveTemp(TerrainAtlas), 476);
		const TArray<uint8> Samples = {0x10, 0x00, 0xF0, 0xFF};
		TestTrue(TEXT("test raster"), TerrainVM->SetTerrainRaster(Samples, 2, 1));
		TerrainVM->SetMapMode(EKodAtlasMapMode::Terrain);
		TestTrue(TEXT("terrain mode"), TerrainVM->GetMapMode() == EKodAtlasMapMode::Terrain);
		TestFalse(TEXT("no LOD in terrain mode"), TerrainVM->RenderDetail(Seam, Detail));
		// #94: the details name the GEBCO dataset and the view, not Cliopatria borders.
		TSharedRef<SKodAtlasPanel> TerrainPanel = SNew(SKodAtlasPanel).ViewModel(TerrainVM);
		const TArray<FText> TD = TerrainPanel->GetDetailTexts();
		TestTrue(TEXT("terrain dataset"), TD[1].ToString().StartsWith(TEXT("GEBCO")));
		TestTrue(TEXT("terrain view"), TD[2].ToString().Contains(TEXT("GEBCO")));
		TestEqual(TEXT("terrain contents"), TD[4].ToString(), FString(TEXT("Geländehöhen und Meerestiefen")));
	}
	{
		// Climate mode (Köppen-Geiger 1991–2020): needs a raster, renders class colours, no LOD.
		TSharedRef<FKodAtlasViewModel> ClimateVM = MakeShared<FKodAtlasViewModel>(2026);
		FKodAtlas ClimateAtlas;
		ClimateAtlas.LoadFile(FKodAtlas::DefaultPath());
		ClimateVM->Initialize(MoveTemp(ClimateAtlas), 476);
		ClimateVM->SetMapMode(EKodAtlasMapMode::Climate);
		TestTrue(TEXT("no climate mode without raster"), ClimateVM->GetMapMode() == EKodAtlasMapMode::Political);
		TestFalse(TEXT("class id > 30 rejected"), ClimateVM->SetClimateRaster({31, 0}, 2, 1));
		TestTrue(TEXT("climate raster"), ClimateVM->SetClimateRaster({15, 0}, 2, 1)); // west Cfb, east sea
		TestTrue(TEXT("climate source credited"), ClimateVM->GetSources().ContainsByPredicate([](const FKodAtlasSource& S) { return S.Id == TEXT("K"); }));
		ClimateVM->SetMapMode(EKodAtlasMapMode::Climate);
		TestTrue(TEXT("climate mode"), ClimateVM->GetMapMode() == EKodAtlasMapMode::Climate);
		int32 Class = -1;
		TestTrue(TEXT("climate hover west"), ClimateVM->GetClimateClassAtUV(FVector2D(0.25, 0.5), Class) && Class == 15);
		TestEqual(TEXT("Cfb code"), FKodAtlasViewModel::ClimateCode(15), FString(TEXT("Cfb")));
		TArray<FColor> ClimatePixels;
		int32 CW = 0, CH = 0;
		ClimateVM->RenderMap(ClimatePixels, CW, CH);
		TestEqual(TEXT("Cfb colour"), ClimatePixels[1024 * CW + 100], FKodAtlasViewModel::ClimateColor(15));
		TestEqual(TEXT("sea colour"), ClimatePixels[1024 * CW + CW - 100], FColor(26, 46, 68));
		TestFalse(TEXT("no LOD in climate mode"), ClimateVM->RenderDetail(Seam, Detail));
		// #94: the details name the Köppen-Geiger dataset in climate mode.
		TSharedRef<SKodAtlasPanel> ClimatePanel = SNew(SKodAtlasPanel).ViewModel(ClimateVM);
		const TArray<FText> CD = ClimatePanel->GetDetailTexts();
		TestTrue(TEXT("climate dataset"), CD[1].ToString().StartsWith(TEXT("Köppen-Geiger")));
		TestTrue(TEXT("climate view"), CD[2].ToString().StartsWith(TEXT("Klima heute")));
		TestEqual(TEXT("climate contents"), CD[4].ToString(), FString(TEXT("Köppen-Geiger-Klimaklassen")));
		const TOptional<FColor> Sea = AtlasLegendColor(ClimatePanel, TEXT("Meer"));
		if (TestTrue(TEXT("open sea legend swatch"), Sea.IsSet()))
		{
			TestEqual(TEXT("sea swatch matches texture"), Sea.GetValue(), ClimatePixels[1024 * CW + CW - 100]);
		}
	}

	{
		// Economy mode (F-03): synthetic 4 x 2 country raster, west half country 1, east half country 2 (no series).
		TSharedRef<FKodAtlasViewModel> EconVM = MakeShared<FKodAtlasViewModel>(2026);
		FKodAtlas EconAtlas;
		EconAtlas.LoadFile(FKodAtlas::DefaultPath());
		EconVM->Initialize(MoveTemp(EconAtlas), 1955);
		const FString Json = TEXT("{\"countries\":[{\"index\":1,\"iso_a3\":\"AAA\",\"name\":\"Land A\",\"gdppc\":{\"1950\":2500,\"1960\":12000},")
			TEXT("\"languages\":{\"total\":3,\"families\":[[\"Familie Eins\",2],[\"Familie Zwei\",1]]}},")
			TEXT("{\"index\":2,\"iso_a3\":\"BBB\",\"name\":\"Land B\"}]}");
		const TArray<uint8> Index = {1, 1, 2, 2, 1, 1, 2, 2};
		TestFalse(TEXT("index beyond country list rejected"), EconVM->SetCountryLayer({3, 0, 0, 0, 0, 0, 0, 0}, 4, 2, Json));
		TestFalse(TEXT("economy mode needs data"), (EconVM->SetMapMode(EKodAtlasMapMode::Economy), EconVM->GetMapMode() == EKodAtlasMapMode::Economy));
		TestTrue(TEXT("country layer"), EconVM->SetCountryLayer(Index, 4, 2, Json));
		TestTrue(TEXT("economy data"), EconVM->HasEconomyData());
		TestTrue(TEXT("Maddison credited"), EconVM->GetSources().ContainsByPredicate([](const FKodAtlasSource& S) { return S.Id == TEXT("M"); }));
		EconVM->SetMapMode(EKodAtlasMapMode::Economy);
		TestTrue(TEXT("economy mode"), EconVM->GetMapMode() == EKodAtlasMapMode::Economy);
		TestEqual(TEXT("latest published year <= 1955"), EconVM->GetEconomyDataYear(), 1950);
		int32 Country = 0;
		TestTrue(TEXT("country west"), EconVM->GetCountryAtUV(FVector2D(0.1, 0.5), Country) && Country == 1);
		TestEqual(TEXT("gdp class 2500"), FKodAtlasViewModel::GdpClass(2500.0), 1);
		TArray<FColor> EconPixels;
		int32 EW = 0, EH = 0;
		EconVM->RenderMap(EconPixels, EW, EH);
		TestEqual(TEXT("west coloured by 1950 value"), EconPixels[(EH / 2) * EW + EW / 8], FKodAtlasViewModel::GdpClassColor(1));
		TestEqual(TEXT("east without series grey"), EconPixels[(EH / 2) * EW + EW * 5 / 8], FColor(120, 120, 120));
		EconVM->SetYear(1100);
		TestEqual(TEXT("no value before first year"), EconVM->GetEconomyDataYear(), static_cast<int32>(INDEX_NONE));
		TSharedRef<SKodAtlasPanel> EconPanel = SNew(SKodAtlasPanel).ViewModel(EconVM);
		const TArray<FText> ED = EconPanel->GetDetailTexts();
		TestTrue(TEXT("economy dataset"), ED[1].ToString().StartsWith(TEXT("Maddison")));
		TestEqual(TEXT("economy content"), ED[4].ToString(), FString(TEXT("0 heutige Staaten mit Wert")));
		TestFalse(TEXT("no LOD in economy mode"), EconVM->RenderDetail(Seam, Detail));

		// Culture mode (Glottolog): country 1 coloured by its leading family, country 2 without languages grey.
		TestTrue(TEXT("language data"), EconVM->HasLanguageData());
		TestTrue(TEXT("Glottolog credited"), EconVM->GetSources().ContainsByPredicate([](const FKodAtlasSource& S) { return S.Id == TEXT("N"); }));
		EconVM->SetMapMode(EKodAtlasMapMode::Culture);
		TestTrue(TEXT("culture mode"), EconVM->GetMapMode() == EKodAtlasMapMode::Culture);
		TestEqual(TEXT("families parsed"), EconVM->GetCountry(1)->LanguageFamilies.Num(), 2);
		TestEqual(TEXT("language count"), EconVM->GetCountry(1)->LanguageCount, 3);
		EconVM->RenderMap(EconPixels, EW, EH);
		TestEqual(TEXT("west coloured by leading family"), EconPixels[(EH / 2) * EW + EW / 8], EconVM->FamilyColor(TEXT("Familie Eins")));
		TestEqual(TEXT("east without languages grey"), EconPixels[(EH / 2) * EW + EW * 5 / 8], FColor(120, 120, 120));
		const TArray<TPair<FString, int32>> Leading = EconVM->GetLeadingFamilies(8);
		TestTrue(TEXT("legend family"), Leading.Num() == 1 && Leading[0].Key == TEXT("Familie Eins"));
		TSharedRef<SKodAtlasPanel> CulturePanel = SNew(SKodAtlasPanel).ViewModel(EconVM);
		TestTrue(TEXT("culture dataset"), CulturePanel->GetDetailTexts()[1].ToString().StartsWith(TEXT("Glottolog")));
		TestNotEqual(TEXT("distinct family colours"), EconVM->FamilyColor(TEXT("Familie Eins")), EconVM->FamilyColor(TEXT("Familie Zwei")));
		// Ten country interiors have ten different leading families, including ranks beyond eight.
		FString ManyCountries = TEXT("{\"countries\":[");
		TArray<uint8> ManyIndices;
		for (int32 CountryId = 1; CountryId <= 10; ++CountryId)
		{
			ManyCountries += FString::Printf(TEXT("%s{\"index\":%d,\"iso_a3\":\"%03d\",\"name\":\"Land %d\",\"languages\":{\"total\":1,\"families\":[[\"Familie %02d\",1]]}}"),
				CountryId == 1 ? TEXT("") : TEXT(","), CountryId, CountryId, CountryId, CountryId);
			ManyIndices.Add(static_cast<uint8>(CountryId));
		}
		ManyCountries += TEXT("]}");
		if (TestTrue(TEXT("ten-country layer"), EconVM->SetCountryLayer(ManyIndices, 10, 1, ManyCountries)))
		{
			EconVM->RenderMap(EconPixels, EW, EH);
			for (int32 CountryId = 1; CountryId <= 10; ++CountryId)
			{
				const FString Label = FString::Printf(TEXT("Familie %02d (1 Staat)"), CountryId);
				const TOptional<FColor> Family = AtlasLegendColor(CulturePanel, Label);
				if (TestTrue(*FString::Printf(TEXT("swatch for %s"), *Label), Family.IsSet()))
				{
					const int32 X = (CountryId * 2 - 1) * EW / 20;
					TestEqual(TEXT("family swatch matches country interior"), Family.GetValue(), EconPixels[(EH / 2) * EW + X]);
				}
			}
		}
	}

	// Land/sea basemap (#87): known points, every year (also in the 2026 gap).
	auto UV = [](double Lon, double Lat) { return FVector2D((Lon + 180.0) / 360.0, (90.0 - Lat) / 180.0); };
	TestTrue(TEXT("basemap present"), VM->HasLand());
	TestFalse(TEXT("mid Atlantic is sea"), VM->IsLandAtUV(UV(-40.0, 30.0)));
	TestTrue(TEXT("Sahara is land"), VM->IsLandAtUV(UV(10.0, 23.0)));
	TestTrue(TEXT("Australia is land"), VM->IsLandAtUV(UV(134.0, -25.0)));
	TestTrue(TEXT("Amazon is land"), VM->IsLandAtUV(UV(-60.0, -5.0)));

	// Pixel-accurate picking: a click on Rome in AD 101 hits the Roman Empire, not sea.
	VM->SetYear(101);
	const uint32 AtRome = VM->SelectAtUV(UV(12.5, 41.9));
	const FKodAtlasPolity* RomeRuler = VM->FindPolity(AtRome);
	TestNotNull(TEXT("Rome ruled in 101"), RomeRuler);
	if (RomeRuler)
	{
		TestTrue(TEXT("Rome is Roman"), RomeRuler->Name.Contains(TEXT("Roman")));
	}
	TestEqual(TEXT("polity under cursor"), VM->PolityAtUV(UV(12.5, 41.9)), AtRome);
	if (RomeRuler)
	{
		const TSharedRef<SKodAtlasPanel> HoverPanel = SNew(SKodAtlasPanel).ViewModel(VM);
		const TSharedPtr<SWidget> Map = KodSlateTest::FindWidget(HoverPanel, [](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SKodAtlasMap");
		});
		if (TestTrue(TEXT("atlas map widget"), Map.IsValid()))
		{
			const FVector2D Position = UV(12.5, 41.9) * Size;
			const FPointerEvent Move(0, Position, Position, {}, EKeys::Invalid, 0.f, FModifierKeysState());
			Map->OnMouseMove(FGeometry::MakeRoot(Size, FSlateLayoutTransform()), Move);
			TestTrue(TEXT("German name and source in map hover"),
				KodSlateTest::HasText(HoverPanel, FString(TEXT("Römisches Reich · ")) + RomeRuler->Source));
			TestEqual(TEXT("selection details keep dataset name"), HoverPanel->GetSelectionTexts()[1].ToString(), RomeRuler->Name);
		}
	}
	VM->SetYear(476);

	// Panel texts.
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	const TArray<FText> D = Panel->GetDetailTexts();
	TestEqual(TEXT("detail lines"), D.Num(), 5);
	TestEqual(TEXT("reference year"), D[0].ToString(), FString(TEXT("476 n. Chr.")));
	TestTrue(TEXT("dataset"), D[1].ToString().Contains(TEXT("Cliopatria")));
	TestTrue(TEXT("keyboard focus"), Panel->SupportsKeyboardFocus());

	VM->SetMapMode(EKodAtlasMapMode::LandAndSea);
	VM->RenderMap(Pixels, W, H);
	const FVector2D SaharaUV = UV(10.0, 23.0);
	const int32 SaharaPixel = FMath::FloorToInt32(SaharaUV.Y * H) * W + FMath::FloorToInt32(SaharaUV.X * W);
	const TOptional<FColor> NeutralLand = AtlasLegendColor(Panel, TEXT("Land ohne erfassten Staat"));
	if (TestTrue(TEXT("neutral land legend swatch"), NeutralLand.IsSet()))
	{
		TestEqual(TEXT("neutral land swatch matches texture"), NeutralLand.GetValue(), Pixels[SaharaPixel]);
	}
	VM->SetMapMode(EKodAtlasMapMode::Political);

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
