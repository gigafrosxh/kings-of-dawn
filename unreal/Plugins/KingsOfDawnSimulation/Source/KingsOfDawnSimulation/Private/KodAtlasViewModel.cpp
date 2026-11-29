#include "KodAtlasViewModel.h"

#include "Dom/JsonObject.h"
#include "kod_ffi.h"
#include "KingsOfDawnSimulationLog.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

FKodAtlasViewModel::FKodAtlasViewModel(int32 CurrentYear)
	: Year(CurrentYear)
	, MaxYear(CurrentYear)
{
}

bool FKodAtlasViewModel::Initialize(FKodAtlas&& InAtlas, int32 InYear)
{
	Atlas = MoveTemp(InAtlas);
	Year = FMath::Clamp(InYear, MinYear, MaxYear);
	return Refresh();
}

bool FKodAtlasViewModel::SetYear(int32 NewYear)
{
	const int32 Clamped = FMath::Clamp(NewYear, MinYear, MaxYear);
	if (Clamped == Year && Cells.Num() > 0)
	{
		return true;
	}
	Year = Clamped;
	return Refresh();
}

void FKodAtlasViewModel::SetLayer(EKodAtlasLayer NewLayer)
{
	if (Layer != NewLayer)
	{
		Layer = NewLayer;
		Changed.Broadcast();
	}
}

void FKodAtlasViewModel::SetHighlightPolity(uint32 AtlasPolityId)
{
	if (HighlightPolity != AtlasPolityId)
	{
		HighlightPolity = AtlasPolityId;
		Changed.Broadcast();
	}
}

uint32 FKodAtlasViewModel::AtlasPolityOf(uint32 ScenarioPolityId)
{
	return ScenarioPolityId % KOD_SCENARIO_RUN_ID_STRIDE;
}

void FKodAtlasViewModel::SelectCell(int32 CellId)
{
	SelectedCell = CellId >= 0 && CellId < Cells.Num() ? CellId : INDEX_NONE;
	Changed.Broadcast();
}

const FKodAtlasPolity* FKodAtlasViewModel::FindPolity(uint32 Id) const
{
	return Id == 0 ? nullptr : Polities.FindByPredicate([Id](const FKodAtlasPolity& P) { return P.Id == Id; });
}

TArray<int32> FKodAtlasViewModel::ReferenceYears() const
{
	TArray<int32> Years = {-99};
	for (int32 Century = 0; Century <= 20; ++Century)
	{
		Years.Add(1 + 100 * Century);
	}
	Years.Add(2024);
	Years.AddUnique(MaxYear);
	return Years;
}

FString FKodAtlasViewModel::YearLabel(int32 AstronomicalYear)
{
	return AstronomicalYear <= 0
		? FString::Printf(TEXT("%d v. Chr."), 1 - AstronomicalYear)
		: FString::Printf(TEXT("%d n. Chr."), AstronomicalYear);
}

FColor FKodAtlasViewModel::PolityColor(uint32 PolityId)
{
	// Golden-ratio hue steps keep neighbouring ids apart; muted like an old map.
	const uint32 Hash = PolityId * 2654435761u;
	const float Hue = static_cast<float>(Hash % 3600u) / 10.f;
	const float Sat = 0.38f + static_cast<float>((Hash >> 12) % 20u) / 100.f;
	const float Val = 0.52f + static_cast<float>((Hash >> 20) % 20u) / 100.f;
	return FLinearColor(Hue, Sat, Val).HSVToLinearRGB().ToFColor(true);
}

bool FKodAtlasViewModel::Refresh()
{
	if (!Atlas.IsValid())
	{
		return false;
	}
	if (Atlas.Raster(Year, Cols, Rows, Cells, YearInfo) != EKodStatus::Ok)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas raster failed for %d"), Year);
		return false;
	}
	FString Json;
	if (Atlas.YearJson(Year, Json) != EKodStatus::Ok)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas year JSON failed for %d"), Year);
		return false;
	}
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return false;
	}
	GapReason.Reset();
	Root->TryGetStringField(TEXT("gap"), GapReason);
	Polities.Reset();
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("polities")))
	{
		const TSharedPtr<FJsonObject>& O = V->AsObject();
		FKodAtlasPolity P;
		P.Id = static_cast<uint32>(O->GetIntegerField(TEXT("id")));
		P.Name = O->GetStringField(TEXT("name"));
		P.Layer = O->GetStringField(TEXT("layer"));
		P.Source = O->GetStringField(TEXT("source"));
		P.Record = O->GetStringField(TEXT("record"));
		P.License = O->GetStringField(TEXT("license"));
		Polities.Add(MoveTemp(P));
	}
	Sources.Reset();
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("sources")))
	{
		const TSharedPtr<FJsonObject>& O = V->AsObject();
		Sources.Add({O->GetStringField(TEXT("id")), O->GetStringField(TEXT("name")), O->GetStringField(TEXT("version")), O->GetStringField(TEXT("attribution"))});
	}
	if (!Cells.IsValidIndex(SelectedCell))
	{
		SelectedCell = INDEX_NONE;
	}
	if (Land.Num() == 0)
	{
		TArray<uint8> Mask;
		if (Atlas.RenderLand(ImageWidth, ImageHeight, Mask) == EKodStatus::Ok && Mask.Contains(1))
		{
			Land = MoveTemp(Mask);
		}
	}
	RenderIds();
	Changed.Broadcast();
	return true;
}

int32 FKodAtlasViewModel::PixelIndex(const FVector2D& UV) const
{
	if (UV.X < 0.0 || UV.X >= 1.0 || UV.Y < 0.0 || UV.Y >= 1.0)
	{
		return INDEX_NONE;
	}
	const int32 X = FMath::Clamp(FMath::FloorToInt32(UV.X * ImageWidth), 0, static_cast<int32>(ImageWidth) - 1);
	const int32 Y = FMath::Clamp(FMath::FloorToInt32(UV.Y * ImageHeight), 0, static_cast<int32>(ImageHeight) - 1);
	return Y * static_cast<int32>(ImageWidth) + X;
}

uint32 FKodAtlasViewModel::PolityAtUV(const FVector2D& UV, bool bDeJure) const
{
	const TArray<uint32>& Ids = bDeJure ? IdsDeJure : IdsDeFacto;
	const int32 I = PixelIndex(UV);
	return Ids.IsValidIndex(I) ? Ids[I] : 0;
}

bool FKodAtlasViewModel::IsLandAtUV(const FVector2D& UV) const
{
	const int32 I = PixelIndex(UV);
	return Land.Num() == 0 || (Land.IsValidIndex(I) && Land[I] != 0);
}

uint32 FKodAtlasViewModel::SelectAtUV(const FVector2D& UV)
{
	if (PixelIndex(UV) == INDEX_NONE)
	{
		bHasSelectedPoint = false;
		SelectedPolity = 0;
		SelectedCell = INDEX_NONE;
		Changed.Broadcast();
		return 0;
	}
	SelectedLonLat = FVector2D(UV.X * 360.0 - 180.0, 90.0 - UV.Y * 180.0);
	bHasSelectedPoint = true;
	SelectedPolity = PolityAtUV(UV);
	const int32 Col = FMath::Clamp(FMath::FloorToInt32(UV.X * Cols), 0, static_cast<int32>(Cols) - 1);
	const int32 Row = FMath::Clamp(static_cast<int32>(Rows) - 1 - FMath::FloorToInt32(UV.Y * Rows), 0, static_cast<int32>(Rows) - 1);
	SelectedCell = Row * static_cast<int32>(Cols) + Col;
	Changed.Broadcast();
	return SelectedPolity;
}

bool FKodAtlasViewModel::RenderIds()
{
	const bool bOk = Atlas.Render(Year, false, ImageWidth, ImageHeight, IdsDeFacto) == EKodStatus::Ok
		&& Atlas.Render(Year, true, ImageWidth, ImageHeight, IdsDeJure) == EKodStatus::Ok;
	if (!bOk)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas render failed for %d"), Year);
	}
	if (bHasSelectedPoint)
	{
		const FVector2D UV((SelectedLonLat.X + 180.0) / 360.0, (90.0 - SelectedLonLat.Y) / 180.0);
		SelectedPolity = PolityAtUV(UV);
	}
	return bOk;
}

void FKodAtlasViewModel::RenderMap(TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const
{
	OutWidth = static_cast<int32>(ImageWidth);
	OutHeight = static_cast<int32>(ImageHeight);
	const int32 W = OutWidth, H = OutHeight;
	OutPixels.SetNumUninitialized(W * H);
	const TArray<uint32>& Ids = Layer == EKodAtlasLayer::DeFacto ? IdsDeFacto : IdsDeJure;
	const bool bIds = Ids.Num() == W * H;
	const bool bLand = Land.Num() == W * H;
	const FColor Sea(26, 46, 68), SeaNearCoast(34, 60, 84), Coast(58, 50, 38), Neutral(168, 158, 128);
	const FColor Gold(235, 190, 90);
	auto IsLand = [&](int32 I) { return !bLand || Land[I] != 0; };
	auto IdAt = [&](int32 I) { return bIds && IsLand(I) ? Ids[I] : 0u; };
	// Colour cache: a handful of hundred polities per year.
	TMap<uint32, FColor> Colors;
	uint32 LastId = 0;
	FColor LastColor;
	for (int32 Y = 0; Y < H; ++Y)
	{
		for (int32 X = 0; X < W; ++X)
		{
			const int32 I = Y * W + X;
			const int32 R = X + 1 < W ? I + 1 : I, L = X > 0 ? I - 1 : I, D = Y + 1 < H ? I + W : I, U = Y > 0 ? I - W : I;
			FColor C;
			if (!IsLand(I))
			{
				C = (IsLand(R) || IsLand(L) || IsLand(D) || IsLand(U)) ? SeaNearCoast : Sea;
			}
			else
			{
				const bool bCoast = !IsLand(R) || !IsLand(L) || !IsLand(D) || !IsLand(U);
				const uint32 Id = IdAt(I);
				if (Id == 0)
				{
					C = bCoast ? Coast : Neutral;
				}
				else
				{
					if (Id != LastId)
					{
						FColor* Cached = Colors.Find(Id);
						LastColor = Cached ? *Cached : Colors.Add(Id, PolityColor(Id));
						LastId = Id;
					}
					C = LastColor;
					const bool bEdge = IdAt(R) != Id || IdAt(L) != Id || IdAt(D) != Id || IdAt(U) != Id;
					const bool bMarked = Id == HighlightPolity || Id == SelectedPolity;
					if (bMarked)
					{
						C = FColor(FMath::Min(255, C.R + 60), FMath::Min(255, C.G + 55), FMath::Min(255, C.B + 30));
					}
					if (bEdge)
					{
						C = bMarked ? Gold : (bCoast ? Coast : FColor(C.R * 2 / 5, C.G * 2 / 5, C.B * 2 / 5));
					}
				}
			}
			C.A = 255;
			OutPixels[I] = C;
		}
	}
}
