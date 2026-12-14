// F-02 atlas map state (#12): year, layer, raster, selection. No Slate, no UObjects,
// so it can be tested headless. All data comes from the Rust atlas via FKodAtlas.
#pragma once

#include "CoreMinimal.h"
#include "KodAtlas.h"

class FKodGeoEditor;
class FKodPolityRegistry;
class FKodSymbolRegistry;
class FKodPersonRegistry;
class FKodConstitutionRegistry;
class FKodAdministrationRegistry;
class FKodLegislationRegistry;
class FKodBudgetRegistry;
class FKodPopulationRegistry;
struct FKodPopRegionSeed;
class FKodMarketRegistry;
struct FKodMarketSeed;
class FKodSettlementRegistry;
class FKodFirmRegistry;
class FKodCurrencyRegistry;
class FKodNetworkRegistry;
class FKodDiplomacyRegistry;
class FKodAiRegistry;
class FKodGameRegistry;
class FKodUxRegistry;
class FKodStatsRegistry;
class FKodDynastyRegistry;
class FKodElectionsRegistry;
class FKodJusticeRegistry;
class FKodCultureRegistry;
class FKodWelfareRegistry;
class FKodOpinionRegistry;
class FKodEnvironmentRegistry;
class FKodResearchRegistry;
class FKodTreatyRegistry;
struct FKodSettlementSeed;

/** Which territory layer the map colours. */
enum class EKodAtlasLayer : uint8
{
	/** Herrschaft: de facto control. */
	DeFacto,
	/** Anspruch: de jure claims (composite entities such as empires). */
	DeJure,
};
/** Rendering mode; only modes backed by shipped data are selectable. */
enum class EKodAtlasMapMode : uint8
{
	Political,
	LandAndSea,
	Terrain,
	/** Present-day Köppen-Geiger climate 1991–2020 (Beck et al. 2023), not historical. */
	Climate,
	/** GDP per capita of present-day countries (Maddison Project Database 2023), not historical borders. */
	Economy,
	/** Language families of present-day countries by number of Glottolog languages, not speakers. */
	Culture,
	/** F-04 province editor: administrative units on the editor's cell grid. */
	Admin,
	/** F-05 polities on the provinces of the F-04 editor. */
	States,
};

/** A present-day country of the country layer (Natural Earth Admin 0) with its published series. */
struct KINGSOFDAWNSIMULATION_API FKodAtlasCountry
{
	FString Code; // ISO 3166-1 alpha-3 (Natural Earth fallback for -99)
	FString Name;
	/** GDP per capita in 2011 international dollars by year, only published values. */
	TMap<int32, double> GdpPerCapita;
	/** Up to three language families with the most Glottolog languages in the country, descending. */
	TArray<TPair<FString, int32>> LanguageFamilies;
	int32 LanguageCount = 0;
};

/** A polity valid in the current year, with provenance. */
struct KINGSOFDAWNSIMULATION_API FKodAtlasPolity
{
	uint32 Id = 0;
	FString Name;
	FString Layer; // de_facto | de_jure | none
	FString Source;
	FString Record;
	FString License;
};

/** Credits line of one source. */
struct KINGSOFDAWNSIMULATION_API FKodAtlasSource
{
	FString Id;
	FString Name;
	FString Version;
	FString Attribution;
};

class KINGSOFDAWNSIMULATION_API FKodAtlasViewModel : public TSharedFromThis<FKodAtlasViewModel>
{
public:
	/** Grid of the map cells (shared with the map prototype #60 and the F-02 acceptance). */
	static constexpr uint32 Cols = 100;
	static constexpr uint32 Rows = 100;
	/** Resolution of the rendered map image (#86), equirectangular, row 0 = 90° N. */
	static constexpr uint32 ImageWidth = 4096;
	static constexpr uint32 ImageHeight = 2048;
	/** Earliest year of the Cliopatria data (3400 BC, astronomical). */
	static constexpr int32 MinYear = -3399;

	/** `CurrentYear` is supplied by the host; nothing reads the clock here. */
	explicit FKodAtlasViewModel(int32 CurrentYear);
	~FKodAtlasViewModel();

	/** Takes ownership of a loaded atlas and shows `Year`. */
	bool Initialize(FKodAtlas&& InAtlas, int32 Year);
	bool IsReady() const { return Atlas.IsValid(); }
	const FKodAtlas& GetAtlas() const { return Atlas; }

	/** Atlas polity drawn highlighted (gold edge, brighter); 0 = none. */
	void SetHighlightPolity(uint32 AtlasPolityId);
	uint32 GetHighlightPolity() const { return HighlightPolity; }
	/** Atlas polity of a scenario polity id (separate data runs share one atlas polity). */
	static uint32 AtlasPolityOf(uint32 ScenarioPolityId);

	int32 GetYear() const { return Year; }
	int32 GetMaxYear() const { return MaxYear; }
	bool SetYear(int32 NewYear);
	bool StepYear(int32 Delta) { return SetYear(Year + Delta); }

	EKodAtlasLayer GetLayer() const { return Layer; }
	void SetLayer(EKodAtlasLayer NewLayer);
	EKodAtlasMapMode GetMapMode() const { return MapMode; }
	void SetMapMode(EKodAtlasMapMode NewMode);
	/** Takes north-up, west-to-east GEBCO int16 metre samples from the shipped raster. */
	bool SetTerrainRaster(const TArray<uint8>& LittleEndianSamples, int32 Width, int32 Height);
	bool HasTerrainRaster() const { return TerrainWidth > 0 && TerrainHeight > 0 && TerrainHeights.Num() == TerrainWidth * TerrainHeight; }
	/** Takes north-up, west-to-east Köppen-Geiger class ids (0 = sea, 1..30) from the shipped raster. */
	bool SetClimateRaster(const TArray<uint8>& ClassIds, int32 Width, int32 Height);
	bool HasClimateRaster() const { return ClimateWidth > 0 && ClimateHeight > 0 && ClimateClasses.Num() == ClimateWidth * ClimateHeight; }
	/** Climate class at map UV (0 = sea); false when no raster or outside the map. */
	bool GetClimateClassAtUV(const FVector2D& UV, int32& OutClass) const;
	/** Köppen-Geiger symbol, German description and Beck et al. (2023) colour of class 1..30. */
	static FString ClimateCode(int32 ClassId);
	static FString ClimateName(int32 ClassId);
	static FColor TerrainColor(int16 Height);
	static FColor ClimateColor(int32 ClassId);
	/** Takes the country index raster (0 = none, 1..N) and countries.json from scripts/build-country-data.py. */
	bool SetCountryLayer(const TArray<uint8>& CountryIndex, int32 Width, int32 Height, const FString& CountriesJson);
	bool HasCountryLayer() const { return CountryWidth > 0 && CountryHeight > 0 && CountryIndex.Num() == CountryWidth * CountryHeight; }
	/** True when at least one country has a Maddison series (economy mode selectable). */
	bool HasEconomyData() const;
	/** Latest Maddison year <= the selected year with any value; INDEX_NONE if none. */
	int32 GetEconomyDataYear() const;
	/** Country index at map UV (0 = none); false when no layer or outside the map. */
	bool GetCountryAtUV(const FVector2D& UV, int32& OutIndex) const;
	const FKodAtlasCountry* GetCountry(int32 Index) const { return Countries.IsValidIndex(Index - 1) ? &Countries[Index - 1] : nullptr; }
	/** Legend class 0..4 of a GDP per capita value (<1k, <3k, <10k, <30k, >=30k) and its colour. */
	static int32 GdpClass(double Value);
	static FColor GdpClassColor(int32 Class);
	/** Attaches the F-04 province editor (admin mode selectable while attached). */
	void SetGeoEditor(TSharedPtr<FKodGeoEditor> Editor);
	FKodGeoEditor* GetGeoEditor() const { return GeoEditor.Get(); }
	/** Attaches the F-05 polity registry (states mode needs it and a province editor). */
	void SetPolityRegistry(TSharedPtr<FKodPolityRegistry> Registry);
	FKodPolityRegistry* GetPolityRegistry() const { return PolityRegistry.Get(); }
	/** Attaches the F-06 symbol registry (flags/arms/anthems per polity). */
	void SetSymbolRegistry(TSharedPtr<FKodSymbolRegistry> Registry);
	FKodSymbolRegistry* GetSymbolRegistry() const { return SymbolRegistry.Get(); }
	/** Attaches the F-08 person registry (character editor in states mode). */
	void SetPersonRegistry(TSharedPtr<FKodPersonRegistry> Registry);
	FKodPersonRegistry* GetPersonRegistry() const { return PersonRegistry.Get(); }
	/** Attaches the F-07 constitution registry (constitution panel in states mode; follows the year). */
	void SetConstitutionRegistry(TSharedPtr<FKodConstitutionRegistry> Registry);
	FKodConstitutionRegistry* GetConstitutionRegistry() const { return ConstitutionRegistry.Get(); }
	/** Attaches the F-12 administration registry (ministries panel in states mode; follows the year). */
	void SetAdministrationRegistry(TSharedPtr<FKodAdministrationRegistry> Registry);
	FKodAdministrationRegistry* GetAdministrationRegistry() const { return AdministrationRegistry.Get(); }
	/** Attaches the F-10 legislation registry (legislation panel; follows the year and applies laws in force to F-12). */
	void SetLegislationRegistry(TSharedPtr<FKodLegislationRegistry> Registry);
	FKodLegislationRegistry* GetLegislationRegistry() const { return LegislationRegistry.Get(); }
	/** Applies the laws in force at the current year to every civil service (F-10 → F-12). */
	void SyncLaws();
	/** Attaches the F-15 budget registry (budget panel; follows the year). */
	void SetBudgetRegistry(TSharedPtr<FKodBudgetRegistry> Registry);
	FKodBudgetRegistry* GetBudgetRegistry() const { return BudgetRegistry.Get(); }
	/** Attaches the F-19 population registry (population panel; keeps its own year). */
	void SetPopulationRegistry(TSharedPtr<FKodPopulationRegistry> Registry);
	FKodPopulationRegistry* GetPopulationRegistry() const { return PopulationRegistry.Get(); }
	/** Provinces of a polity with name and F-04 inhabitants, for registering them as population regions. */
	TArray<FKodPopRegionSeed> PopulationSeeds(uint32 Polity) const;
	/** Attaches the F-16 market registry (market panel; keeps its own month). */
	void SetMarketRegistry(TSharedPtr<FKodMarketRegistry> Registry);
	FKodMarketRegistry* GetMarketRegistry() const { return MarketRegistry.Get(); }
	/** Markets to open for a polity: its population regions, else its provinces. */
	TArray<FKodMarketSeed> MarketSeeds(uint32 Polity) const;
	/** Attaches the F-21 settlement registry (city building panel; keeps its own month). */
	void SetSettlementRegistry(TSharedPtr<FKodSettlementRegistry> Registry);
	FKodSettlementRegistry* GetSettlementRegistry() const { return SettlementRegistry.Get(); }
	/** F-17 firms, production and supply chains (#27). */
	void SetFirmRegistry(TSharedPtr<FKodFirmRegistry> Registry);
	FKodFirmRegistry* GetFirmRegistry() const { return FirmRegistry.Get(); }

	void SetCurrencyRegistry(TSharedPtr<FKodCurrencyRegistry> Registry);
	FKodCurrencyRegistry* GetCurrencyRegistry() const { return CurrencyRegistry.Get(); }
	void SetNetworkRegistry(TSharedPtr<FKodNetworkRegistry> Registry);
	FKodNetworkRegistry* GetNetworkRegistry() const { return NetworkRegistry.Get(); }
	/** F-27 relations, recognition and negotiations (#37). */
	void SetDiplomacyRegistry(TSharedPtr<FKodDiplomacyRegistry> Registry);
	FKodDiplomacyRegistry* GetDiplomacyRegistry() const { return DiplomacyRegistry.Get(); }
	void SetAiRegistry(TSharedPtr<FKodAiRegistry> Registry);
	FKodAiRegistry* GetAiRegistry() const { return AiRegistry.Get(); }
	/** F-39 game session (#49) on the AI registry's world. */
	void SetGameRegistry(TSharedPtr<FKodGameRegistry> Registry);
	FKodGameRegistry* GetGameRegistry() const { return GameRegistry.Get(); }
	/** F-42 player preferences, shortcuts, tutorial and notifications (#52). */
	void SetUxRegistry(TSharedPtr<FKodUxRegistry> Registry);
	FKodUxRegistry* GetUxRegistry() const { return UxRegistry.Get(); }
	/** F-38 statistics (#48), sampled once per game month. */
	void SetStatsRegistry(TSharedPtr<FKodStatsRegistry> Registry);
	FKodStatsRegistry* GetStatsRegistry() const { return StatsRegistry.Get(); }
	/** Records the game's current month if it follows the last sampled one; an earlier month (other game) clears the series first. */
	void SampleStats();
	/** Sets the statistics and ties them to the game: save module "stats", a sample per month change, cleared by a new game. Needs the game registry. */
	bool AttachStats(TSharedPtr<FKodStatsRegistry> Registry);
	/** F-09 dynasties (#19). */
	void SetDynastyRegistry(TSharedPtr<FKodDynastyRegistry> Registry);
	FKodDynastyRegistry* GetDynastyRegistry() const { return DynastyRegistry.Get(); }
	/** Moves the dynasties to the game year (one seeded mortality step per year). */
	void SyncDynasty();
	/** Sets the dynasties and ties them to the game: seed house in the game year, save module "dynasty", ageing with the clock, restart on a new game. Needs the game registry. */
	bool AttachDynasty(TSharedPtr<FKodDynastyRegistry> Registry);
	/** F-11 parties, ideologies and elections (#21). */
	void SetElectionsRegistry(TSharedPtr<FKodElectionsRegistry> Registry);
	FKodElectionsRegistry* GetElectionsRegistry() const { return ElectionsRegistry.Get(); }
	/** Moves the elections to the game year (due elections are held). */
	void SyncElections();
	/** Sets the elections and ties them to the game: example parliament in the game year, save module "elections", elections on their date, restart on a new game. Needs the game registry. */
	bool AttachElections(TSharedPtr<FKodElectionsRegistry> Registry);
	/** F-13 justice, security and civil rights (#23). */
	void SetJusticeRegistry(TSharedPtr<FKodJusticeRegistry> Registry);
	FKodJusticeRegistry* GetJusticeRegistry() const { return JusticeRegistry.Get(); }
	/** Moves the judiciary to the game year (one simulated year per game year). */
	void SyncJustice();
	/** Sets the judiciary and ties it to the game: example judiciary in the game year, save module "justice", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachJustice(TSharedPtr<FKodJusticeRegistry> Registry);
	/** F-20 culture, religion and language (#30). */
	void SetCultureRegistry(TSharedPtr<FKodCultureRegistry> Registry);
	FKodCultureRegistry* GetCultureRegistry() const { return CultureRegistry.Get(); }
	/** Moves the culture state to the game year (one simulated year per game year). */
	void SyncCulture();
	/** Sets the culture state and ties it to the game: example state in the game year, save module "culture", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachCulture(TSharedPtr<FKodCultureRegistry> Registry);
	/** F-23 education, health and welfare state (#33). */
	void SetWelfareRegistry(TSharedPtr<FKodWelfareRegistry> Registry);
	FKodWelfareRegistry* GetWelfareRegistry() const { return WelfareRegistry.Get(); }
	/** Moves the welfare state to the game year (one simulated year per game year). */
	void SyncWelfare();
	/** Sets the welfare state and ties it to the game: example state in the game year, save module "welfare", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachWelfare(TSharedPtr<FKodWelfareRegistry> Registry);
	/** F-24 public opinion, media and unrest (#34). */
	void SetOpinionRegistry(TSharedPtr<FKodOpinionRegistry> Registry);
	FKodOpinionRegistry* GetOpinionRegistry() const { return OpinionRegistry.Get(); }
	/** Moves the opinion state to the game year (one simulated year per game year). */
	void SyncOpinion();
	/** Sets the opinion state and ties it to the game: example state in the game year, save module "opinion", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachOpinion(TSharedPtr<FKodOpinionRegistry> Registry);
	/** F-25 environment, climate and agriculture (#35). */
	void SetEnvironmentRegistry(TSharedPtr<FKodEnvironmentRegistry> Registry);
	FKodEnvironmentRegistry* GetEnvironmentRegistry() const { return EnvironmentRegistry.Get(); }
	/** Moves the environment to the game year (one simulated year per game year). */
	void SyncEnvironment();
	/** Sets the environment and ties it to the game: example state in the game year, save module "environment", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachEnvironment(TSharedPtr<FKodEnvironmentRegistry> Registry);
	/** F-26 research, inventions and knowledge transfer (#36). */
	void SetResearchRegistry(TSharedPtr<FKodResearchRegistry> Registry);
	FKodResearchRegistry* GetResearchRegistry() const { return ResearchRegistry.Get(); }
	/** Moves research to the game year (one simulated year per game year). */
	void SyncResearch();
	/** Sets research and ties it to the game: example country in the game year, save module "research", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachResearch(TSharedPtr<FKodResearchRegistry> Registry);
	/** F-28 treaties, alliances and international organizations (#38). */
	void SetTreatyRegistry(TSharedPtr<FKodTreatyRegistry> Registry);
	FKodTreatyRegistry* GetTreatyRegistry() const { return TreatyRegistry.Get(); }
	/** Moves the treaties to the game year (one simulated year per game year). */
	void SyncTreaty();
	/** Sets the treaties and ties them to the game: example world in the game year, save module "treaty", a simulated year per game year, restart on a new game. Needs the game registry. */
	bool AttachTreaty(TSharedPtr<FKodTreatyRegistry> Registry);
	/** Settlements to found for a polity: its population regions, else its provinces. */
	TArray<FKodSettlementSeed> SettlementSeeds(uint32 Polity) const;
	/** Top-level province of an F-04 unit (the unit itself for provinces), 0 = none. */
	uint32 ProvinceOf(uint32 Unit) const;
	/** All F-04 provinces (territory ids of F-05). */
	TArray<uint32> ProvinceIds() const;
	/** Colour of an administrative unit: its province's hue, varied per sub-unit. */
	FColor AdminUnitColor(uint32 Unit) const;
	/** True when at least one country has Glottolog language data (culture mode selectable). */
	bool HasLanguageData() const;
	/** Colour of a language family: distinct palette for the 12 families leading in most
	 *  countries (legend order), a stable muted hash colour for all others. */
	FColor FamilyColor(const FString& Family) const;
	/** Families leading in the most countries, descending (legend of the culture mode). */
	TArray<TPair<FString, int32>> GetLeadingFamilies(int32 MaxCount = MAX_int32) const;

	const TArray<FKodAtlasCell>& GetCells() const { return Cells; }
	const FKodAtlasYear& GetYearInfo() const { return YearInfo; }
	const TArray<FKodAtlasPolity>& GetPolities() const { return Polities; }
	const TArray<FKodAtlasSource>& GetSources() const { return Sources; }
	const FString& GetGapReason() const { return GapReason; }
	const FKodAtlasPolity* FindPolity(uint32 Id) const;
	/** Name search in the active political layer and current year. */
	TArray<uint32> SearchPolities(const FString& Query, int32 MaxResults = 8) const;
	/** Selects a polity using the same selection state as a map click. */
	bool SelectPolity(uint32 Id);
	uint32 GetSelectedPolity() const { return SelectedPolity; }
	/** Bounds of a polity in the active layer, with longitude wrapped at the antimeridian. */
	bool GetPolityBounds(uint32 Id, FVector2D& OutCenterUV, FVector2D& OutExtentUV) const;

	/** Selects a cell (id = row * Cols + col, row 0 = south); INDEX_NONE clears. */
	void SelectCell(int32 CellId);
	int32 GetSelectedCell() const { return SelectedCell; }

	/** Selects the point at map UV (0..1, v = 0 north): active-layer polity, plus its grid cell.
	 *  Returns the active-layer polity there (0 = none). */
	uint32 SelectAtUV(const FVector2D& UV);
	/** De facto / de jure polity at map UV (pixel-accurate, #86). */
	uint32 PolityAtUV(const FVector2D& UV, bool bDeJure = false) const;
	/** Selected map position in degrees (lon, lat); valid when HasSelectedPoint(). */
	FVector2D GetSelectedLonLat() const { return SelectedLonLat; }
	bool HasSelectedPoint() const { return bHasSelectedPoint; }
	/** True when the atlas carries a land/sea basemap (#87). */
	bool HasLand() const { return Land.Num() > 0; }
	/** Land at map UV (always true without basemap). */
	bool IsLandAtUV(const FVector2D& UV) const;
	/** GEBCO elevation at map UV, in metres; false when no raster or outside the map. */
	bool GetTerrainElevationAtUV(const FVector2D& UV, int32& OutMetres) const;

	/** Reference years of the F-02 acceptance: 100 BC, AD 1, 101 ... 2001, 2024, current year. */
	TArray<int32> ReferenceYears() const;

	/** "476 n. Chr." / "100 v. Chr." for an astronomical year. */
	static FString YearLabel(int32 AstronomicalYear);
	/** Stable, muted colour of a polity id. */
	static FColor PolityColor(uint32 PolityId);
	/** Map image ImageWidth x ImageHeight from the atlas polygons (#86) on the land/sea basemap
	 *  (#87); geography mode omits polity fills but retains sea, coastlines and neutral land. */
	void RenderMap(TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const;

	/** Zoom LOD (F-03): largest virtual world width and cut side for detail renders. */
	static constexpr uint32 MaxDetailFullWidth = 4096 * 32;
	static constexpr uint32 MaxDetailSide = 2048;
	/** Cut of the world (UV, v = 0 at 90° N) for a view `PixelsX` screen pixels wide, at one
	 *  image pixel per screen pixel. Width 0 when the base image is already as sharp. */
	static FKodAtlasWindow DetailWindow(double MinU, double MinV, double SpanU, double SpanV, int32 PixelsX);
	/** Renders `Window` straight from the polygons in the current mode, layer and marks;
	 *  false for terrain mode, an empty window or a render error. */
	bool RenderDetail(const FKodAtlasWindow& Window, TArray<FColor>& OutPixels) const;

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return Changed; }

private:
	bool Refresh();
	bool RenderIds();
	int32 PixelIndex(const FVector2D& UV) const;

	FKodAtlas Atlas;
	int32 Year = 0;
	int32 MaxYear = 0;
	EKodAtlasLayer Layer = EKodAtlasLayer::DeFacto;
	EKodAtlasMapMode MapMode = EKodAtlasMapMode::Political;
	TArray<int16> TerrainHeights;
	int32 TerrainWidth = 0;
	int32 TerrainHeight = 0;
	TArray<uint8> ClimateClasses;
	int32 ClimateWidth = 0;
	int32 ClimateHeight = 0;
	TArray<uint8> CountryIndex;
	int32 CountryWidth = 0;
	int32 CountryHeight = 0;
	TArray<FKodAtlasCountry> Countries;
	TMap<FString, int32> FamilyRanks;
	TSharedPtr<FKodGeoEditor> GeoEditor;
	FDelegateHandle GeoChangedHandle;
	TSharedPtr<FKodPolityRegistry> PolityRegistry;
	FDelegateHandle PolityChangedHandle;
	TSharedPtr<FKodSymbolRegistry> SymbolRegistry;
	FDelegateHandle SymbolChangedHandle;
	TSharedPtr<FKodPersonRegistry> PersonRegistry;
	FDelegateHandle PersonChangedHandle;
	TSharedPtr<FKodConstitutionRegistry> ConstitutionRegistry;
	FDelegateHandle ConstitutionChangedHandle;
	TSharedPtr<FKodAdministrationRegistry> AdministrationRegistry;
	FDelegateHandle AdministrationChangedHandle;
	TSharedPtr<FKodLegislationRegistry> LegislationRegistry;
	FDelegateHandle LegislationChangedHandle;
	TSharedPtr<FKodBudgetRegistry> BudgetRegistry;
	FDelegateHandle BudgetChangedHandle;
	TSharedPtr<FKodPopulationRegistry> PopulationRegistry;
	FDelegateHandle PopulationChangedHandle;
	TSharedPtr<FKodMarketRegistry> MarketRegistry;
	FDelegateHandle MarketChangedHandle;
	TSharedPtr<FKodSettlementRegistry> SettlementRegistry;
	FDelegateHandle SettlementChangedHandle;
	TSharedPtr<FKodFirmRegistry> FirmRegistry;
	FDelegateHandle FirmChangedHandle;
	TSharedPtr<FKodCurrencyRegistry> CurrencyRegistry;
	FDelegateHandle CurrencyChangedHandle;
	TSharedPtr<FKodNetworkRegistry> NetworkRegistry;
	FDelegateHandle NetworkChangedHandle;
	TSharedPtr<FKodDiplomacyRegistry> DiplomacyRegistry;
	FDelegateHandle DiplomacyChangedHandle;
	TSharedPtr<FKodAiRegistry> AiRegistry;
	FDelegateHandle AiChangedHandle;
	TSharedPtr<FKodGameRegistry> GameRegistry;
	FDelegateHandle GameChangedHandle;
	TSharedPtr<FKodUxRegistry> UxRegistry;
	FDelegateHandle UxChangedHandle;
	TSharedPtr<FKodStatsRegistry> StatsRegistry;
	FDelegateHandle StatsChangedHandle;
	TSharedPtr<FKodDynastyRegistry> DynastyRegistry;
	FDelegateHandle DynastyChangedHandle;
	TSharedPtr<FKodElectionsRegistry> ElectionsRegistry;
	FDelegateHandle ElectionsChangedHandle;
	TSharedPtr<FKodJusticeRegistry> JusticeRegistry;
	FDelegateHandle JusticeChangedHandle;
	TSharedPtr<FKodCultureRegistry> CultureRegistry;
	FDelegateHandle CultureChangedHandle;
	TSharedPtr<FKodWelfareRegistry> WelfareRegistry;
	FDelegateHandle WelfareChangedHandle;
	TSharedPtr<FKodOpinionRegistry> OpinionRegistry;
	FDelegateHandle OpinionChangedHandle;
	TSharedPtr<FKodEnvironmentRegistry> EnvironmentRegistry;
	FDelegateHandle EnvironmentChangedHandle;
	TSharedPtr<FKodResearchRegistry> ResearchRegistry;
	FDelegateHandle ResearchChangedHandle;
	TSharedPtr<FKodTreatyRegistry> TreatyRegistry;
	FDelegateHandle TreatyChangedHandle;
	/** Renders without the F-42 colour mode. */
	void RenderMapRaw(TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const;
	bool RenderDetailRaw(const FKodAtlasWindow& Window, TArray<FColor>& OutPixels) const;
	void AddRasterSources();
	TArray<FKodAtlasCell> Cells;
	FKodAtlasYear YearInfo;
	TArray<FKodAtlasPolity> Polities;
	TArray<FKodAtlasSource> Sources;
	FString GapReason;
	int32 SelectedCell = INDEX_NONE;
	uint32 HighlightPolity = 0;
	uint32 SelectedPolity = 0;
	FVector2D SelectedLonLat = FVector2D::ZeroVector;
	bool bHasSelectedPoint = false;
	TArray<uint32> IdsDeFacto;
	TArray<uint32> IdsDeJure;
	TArray<uint8> Land;
	FOnChanged Changed;
};
