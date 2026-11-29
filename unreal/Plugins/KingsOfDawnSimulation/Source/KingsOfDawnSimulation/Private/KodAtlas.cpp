#include "KodAtlas.h"

#include "KingsOfDawnSimulationLog.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "kod_ffi.h"

static_assert(sizeof(FKodAtlasCell) >= sizeof(uint32) * 2 + 1, "FKodAtlasCell layout");
static_assert(KOD_ATLAS_COVERED == static_cast<uint32>(EKodAtlasCoverage::Covered), "coverage out of sync");
static_assert(KOD_ATLAS_UNDECLARED == static_cast<uint32>(EKodAtlasCoverage::Undeclared), "coverage out of sync");

namespace
{
	EKodStatus AtlasStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }
}

FKodAtlas::~FKodAtlas()
{
	Reset();
}

FKodAtlas::FKodAtlas(FKodAtlas&& Other) noexcept
	: Atlas(Other.Atlas)
{
	Other.Atlas = nullptr;
}

FKodAtlas& FKodAtlas::operator=(FKodAtlas&& Other) noexcept
{
	if (this != &Other)
	{
		Reset();
		Atlas = Other.Atlas;
		Other.Atlas = nullptr;
	}
	return *this;
}

void FKodAtlas::Reset()
{
	if (Atlas)
	{
		kod_atlas_destroy(Atlas);
		Atlas = nullptr;
	}
}

FString FKodAtlas::DefaultPath()
{
	return FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Atlas"), TEXT("cliopatria.koda"));
}

EKodStatus FKodAtlas::LoadFile(const FString& Path)
{
	TArray<uint8> Bytes;
	if (!FFileHelper::LoadFileToArray(Bytes, *Path))
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas file not found: %s"), *Path);
		return EKodStatus::NotFound;
	}
	return LoadBytes(Bytes);
}

EKodStatus FKodAtlas::LoadBytes(const TArray<uint8>& Bytes)
{
	Reset();
	KodAtlas* Loaded = nullptr;
	const KodStatus Status = kod_atlas_open(KOD_ABI_VERSION, Bytes.GetData(), static_cast<size_t>(Bytes.Num()), &Loaded);
	if (Status == KOD_STATUS_OK)
	{
		Atlas = Loaded;
	}
	return AtlasStatus(Status);
}

EKodStatus FKodAtlas::Info(uint32& OutAssertions, uint32& OutBorders, uint32& OutSources, FString& OutChecksum) const
{
	KodAtlasInfo Info{};
	const KodStatus Status = kod_atlas_info(Atlas, &Info);
	if (Status == KOD_STATUS_OK)
	{
		OutAssertions = Info.assertions;
		OutBorders = Info.borders;
		OutSources = Info.sources;
		OutChecksum = FString::Printf(TEXT("%016llx%016llx"), Info.checksum.hi, Info.checksum.lo);
	}
	return AtlasStatus(Status);
}

EKodStatus FKodAtlas::Raster(int32 Year, uint32 Cols, uint32 Rows, TArray<FKodAtlasCell>& OutCells, FKodAtlasYear& OutYear) const
{
	size_t Count = 0;
	KodAtlasYear YearInfo{};
	TArray<KodAtlasCell> Raw;
	Raw.SetNumZeroed(static_cast<int32>(Cols * Rows));
	const KodStatus Status = kod_atlas_raster(Atlas, Year, Cols, Rows, Raw.GetData(), static_cast<size_t>(Raw.Num()), &Count, &YearInfo);
	if (Status != KOD_STATUS_OK)
	{
		return AtlasStatus(Status);
	}
	OutCells.SetNum(static_cast<int32>(Count));
	for (int32 i = 0; i < OutCells.Num(); ++i)
	{
		OutCells[i] = FKodAtlasCell{Raw[i].de_facto, Raw[i].de_jure, Raw[i].flags};
	}
	OutYear = FKodAtlasYear{static_cast<EKodAtlasCoverage>(YearInfo.coverage), YearInfo.polities, YearInfo.owned_cells, YearInfo.conflict_cells};
	return EKodStatus::Ok;
}

EKodStatus FKodAtlas::YearJson(int32 Year, FString& OutJson) const
{
	size_t Len = 0;
	KodStatus Status = kod_atlas_year_json(Atlas, Year, nullptr, 0, &Len);
	if (Status != KOD_STATUS_BUFFER_TOO_SMALL && Status != KOD_STATUS_OK)
	{
		return AtlasStatus(Status);
	}
	TArray<uint8> Buffer;
	Buffer.SetNumUninitialized(static_cast<int32>(Len));
	Status = kod_atlas_year_json(Atlas, Year, Buffer.GetData(), Len, &Len);
	if (Status == KOD_STATUS_OK)
	{
		const FUTF8ToTCHAR Converted(reinterpret_cast<const ANSICHAR*>(Buffer.GetData()), static_cast<int32>(Len));
		OutJson = FString(Converted.Length(), Converted.Get());
	}
	return AtlasStatus(Status);
}

EKodStatus FKodAtlas::Render(int32 Year, bool bDeJure, uint32 Width, uint32 Height, TArray<uint32>& OutIds) const
{
	size_t Count = 0;
	OutIds.SetNumUninitialized(static_cast<int32>(Width * Height));
	const KodStatus Status = kod_atlas_render(Atlas, Year, bDeJure ? KOD_ATLAS_LAYER_DE_JURE : KOD_ATLAS_LAYER_DE_FACTO,
		Width, Height, OutIds.GetData(), static_cast<size_t>(OutIds.Num()), &Count);
	if (Status != KOD_STATUS_OK)
	{
		OutIds.Reset();
	}
	return AtlasStatus(Status);
}

EKodStatus FKodAtlas::RenderWindow(int32 Year, bool bDeJure, const FKodAtlasWindow& W, TArray<uint32>& OutIds) const
{
	size_t Count = 0;
	OutIds.SetNumUninitialized(static_cast<int32>(W.Width * W.Height));
	const KodStatus Status = kod_atlas_render_window(Atlas, Year, bDeJure ? KOD_ATLAS_LAYER_DE_JURE : KOD_ATLAS_LAYER_DE_FACTO,
		W.FullWidth, W.FullHeight, W.X0, W.Y0, W.Width, W.Height, OutIds.GetData(), static_cast<size_t>(OutIds.Num()), &Count);
	if (Status != KOD_STATUS_OK)
	{
		OutIds.Reset();
	}
	return AtlasStatus(Status);
}

EKodStatus FKodAtlas::RenderLandWindow(const FKodAtlasWindow& W, TArray<uint8>& OutMask) const
{
	size_t Count = 0;
	OutMask.SetNumUninitialized(static_cast<int32>(W.Width * W.Height));
	const KodStatus Status = kod_atlas_render_land_window(Atlas, W.FullWidth, W.FullHeight, W.X0, W.Y0, W.Width, W.Height,
		OutMask.GetData(), static_cast<size_t>(OutMask.Num()), &Count);
	if (Status != KOD_STATUS_OK)
	{
		OutMask.Reset();
	}
	return AtlasStatus(Status);
}

EKodStatus FKodAtlas::RenderLand(uint32 Width, uint32 Height, TArray<uint8>& OutMask) const
{
	size_t Count = 0;
	OutMask.SetNumUninitialized(static_cast<int32>(Width * Height));
	const KodStatus Status = kod_atlas_render_land(Atlas, Width, Height, OutMask.GetData(), static_cast<size_t>(OutMask.Num()), &Count);
	if (Status != KOD_STATUS_OK)
	{
		OutMask.Reset();
	}
	return AtlasStatus(Status);
}
