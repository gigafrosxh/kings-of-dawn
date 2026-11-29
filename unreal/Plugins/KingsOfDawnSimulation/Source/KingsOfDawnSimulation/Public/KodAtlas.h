// Read-only access to the shipped F-02 historical atlas (#12) via kod_ffi.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodAtlas;

/** One map cell of a year (mirrors KodAtlasCell). */
struct KINGSOFDAWNSIMULATION_API FKodAtlasCell
{
	/** De facto ruler (polity id), 0 = none. */
	uint32 DeFacto = 0;
	/** First de jure claimant, 0 = none. */
	uint32 DeJure = 0;
	/** Bit 0 uncertain (hatched), bit 1 claimed, bit 2 conflict. */
	uint8 Flags = 0;
};

/** Coverage of a year; nothing is ever interpolated. */
enum class EKodAtlasCoverage : uint32
{
	Covered = 0,
	Gap = 1,
	Undeclared = 2,
};

/** Summary of one rasterised year. */
struct KINGSOFDAWNSIMULATION_API FKodAtlasYear
{
	EKodAtlasCoverage Coverage = EKodAtlasCoverage::Undeclared;
	uint32 Polities = 0;
	uint32 OwnedCells = 0;
	uint32 ConflictCells = 0;
};

/**
 * Move-only owner of a loaded atlas. Immutable after loading, so it may be
 * read from any thread; loading a large file should happen off the game thread.
 */
/** Cut of a virtual world image (zoom LOD, F-03); see kod_atlas_render_window. */
struct FKodAtlasWindow
{
	uint32 FullWidth = 0;
	uint32 FullHeight = 0;
	uint32 X0 = 0;
	uint32 Y0 = 0;
	uint32 Width = 0;
	uint32 Height = 0;
};

class KINGSOFDAWNSIMULATION_API FKodAtlas
{
public:
	FKodAtlas() = default;
	~FKodAtlas();
	FKodAtlas(FKodAtlas&& Other) noexcept;
	FKodAtlas& operator=(FKodAtlas&& Other) noexcept;
	FKodAtlas(const FKodAtlas&) = delete;
	FKodAtlas& operator=(const FKodAtlas&) = delete;

	/** Default location of the shipped atlas: Content/Atlas/cliopatria.koda. */
	static FString DefaultPath();

	/** Loads and validates an atlas file (license rules included). */
	EKodStatus LoadFile(const FString& Path);
	EKodStatus LoadBytes(const TArray<uint8>& Bytes);
	bool IsValid() const { return Atlas != nullptr; }
	/** Raw handle for other kod_ffi calls that read the atlas (e.g. scenario setup). */
	const KodAtlas* GetHandle() const { return Atlas; }

	/** Assertion/border/source counts and the content checksum (hex). */
	EKodStatus Info(uint32& OutAssertions, uint32& OutBorders, uint32& OutSources, FString& OutChecksum) const;

	/** Raster of `Year` (astronomical) on a Cols x Rows grid, row 0 = south. */
	EKodStatus Raster(int32 Year, uint32 Cols, uint32 Rows, TArray<FKodAtlasCell>& OutCells, FKodAtlasYear& OutYear) const;

	/** High-resolution polity id image of `Year` (#86): Width x Height, row 0 = 90° N; 0 = none.
	 *  `bDeJure` selects the claim layer. */
	EKodStatus Render(int32 Year, bool bDeJure, uint32 Width, uint32 Height, TArray<uint32>& OutIds) const;

	/** Land mask of the basemap (#87): 1 = land, 0 = sea; all 0 without basemap. */
	EKodStatus RenderLand(uint32 Width, uint32 Height, TArray<uint8>& OutMask) const;

	/** Zoom LOD (F-03): Window.Width x Window.Height cut of the image a virtual
	 *  FullWidth x FullHeight render would give; columns wrap at the antimeridian. */
	EKodStatus RenderWindow(int32 Year, bool bDeJure, const struct FKodAtlasWindow& Window, TArray<uint32>& OutIds) const;
	EKodStatus RenderLandWindow(const struct FKodAtlasWindow& Window, TArray<uint8>& OutMask) const;

	/** JSON snapshot of `Year`: coverage, gap reason, polities with provenance, credits. */
	EKodStatus YearJson(int32 Year, FString& OutJson) const;

private:
	void Reset();
	KodAtlas* Atlas = nullptr;
};
