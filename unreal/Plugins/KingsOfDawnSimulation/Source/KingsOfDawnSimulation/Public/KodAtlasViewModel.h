// F-02 atlas map state (#12): year, layer, raster, selection. No Slate, no UObjects,
// so it can be tested headless. All data comes from the Rust atlas via FKodAtlas.
#pragma once

#include "CoreMinimal.h"
#include "KodAtlas.h"

/** Which territory layer the map colours. */
enum class EKodAtlasLayer : uint8
{
	/** Herrschaft: de facto control. */
	DeFacto,
	/** Anspruch: de jure claims (composite entities such as empires). */
	DeJure,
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

	const TArray<FKodAtlasCell>& GetCells() const { return Cells; }
	const FKodAtlasYear& GetYearInfo() const { return YearInfo; }
	const TArray<FKodAtlasPolity>& GetPolities() const { return Polities; }
	const TArray<FKodAtlasSource>& GetSources() const { return Sources; }
	const FString& GetGapReason() const { return GapReason; }
	const FKodAtlasPolity* FindPolity(uint32 Id) const;

	/** Selects a cell (id = row * Cols + col, row 0 = south); INDEX_NONE clears. */
	void SelectCell(int32 CellId);
	int32 GetSelectedCell() const { return SelectedCell; }

	/** Selects the point at map UV (0..1, v = 0 north): pixel-accurate polity, plus its grid cell.
	 *  Returns the de facto polity there (0 = none). */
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

	/** Reference years of the F-02 acceptance: 100 BC, AD 1, 101 ... 2001, 2024, current year. */
	TArray<int32> ReferenceYears() const;

	/** "476 n. Chr." / "100 v. Chr." for an astronomical year. */
	static FString YearLabel(int32 AstronomicalYear);
	/** Stable, muted colour of a polity id. */
	static FColor PolityColor(uint32 PolityId);
	/** Map image ImageWidth x ImageHeight from the atlas polygons (#86) on the land/sea basemap
	 *  (#87): sea, coastlines, neutral land, polity colours with border lines, highlight and
	 *  selection in gold. */
	void RenderMap(TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const;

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
