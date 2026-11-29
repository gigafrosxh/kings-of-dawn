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

uint32 FKodAtlasViewModel::OwnerOf(int32 CellId) const
{
	if (!Cells.IsValidIndex(CellId))
	{
		return 0;
	}
	return Layer == EKodAtlasLayer::DeFacto ? Cells[CellId].DeFacto : Cells[CellId].DeJure;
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
	Changed.Broadcast();
	return true;
}

void FKodAtlasViewModel::RenderPixels(int32 Scale, TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const
{
	// Equirectangular 360° x 180°: cells are twice as wide as high.
	const int32 CellW = FMath::Max(2, Scale);
	const int32 CellH = FMath::Max(1, Scale / 2);
	OutWidth = static_cast<int32>(Cols) * CellW;
	OutHeight = static_cast<int32>(Rows) * CellH;
	OutPixels.SetNumUninitialized(OutWidth * OutHeight);
	const FColor Sea(10, 14, 18);
	const FColor Grid(16, 21, 26);
	const FColor Conflict(200, 40, 30);
	const FColor Selection(235, 190, 90);
	for (int32 Row = 0; Row < static_cast<int32>(Rows); ++Row)
	{
		for (int32 Col = 0; Col < static_cast<int32>(Cols); ++Col)
		{
			const int32 Id = Row * Cols + Col;
			const uint32 Owner = OwnerOf(Id);
			const FKodAtlasCell& Cell = Cells.IsValidIndex(Id) ? Cells[Id] : FKodAtlasCell();
			const bool bUncertain = (Cell.Flags & 1) != 0;
			const bool bConflict = Layer == EKodAtlasLayer::DeFacto && (Cell.Flags & 4) != 0;
			const bool bSelected = Id == SelectedCell;
			const bool bHighlight = HighlightPolity != 0 && Cell.DeFacto == HighlightPolity;
			const uint32 West = Col > 0 ? OwnerOf(Id - 1) : Owner;
			const uint32 East = Col + 1 < static_cast<int32>(Cols) ? OwnerOf(Id + 1) : Owner;
			const uint32 South = Row > 0 ? OwnerOf(Id - static_cast<int32>(Cols)) : Owner;
			const uint32 North = Row + 1 < static_cast<int32>(Rows) ? OwnerOf(Id + static_cast<int32>(Cols)) : Owner;
			FColor Base = Owner ? PolityColor(Owner) : Sea;
			if (bHighlight)
			{
				Base = FColor(FMath::Min(255, Base.R + 70), FMath::Min(255, Base.G + 60), FMath::Min(255, Base.B + 30));
			}
			const FColor Dark(Base.R / 2, Base.G / 2, Base.B / 2);
			// Image row 0 is north, grid row 0 is south.
			const int32 Y0 = (static_cast<int32>(Rows) - 1 - Row) * CellH;
			for (int32 Dy = 0; Dy < CellH; ++Dy)
			{
				for (int32 Dx = 0; Dx < CellW; ++Dx)
				{
					const bool bTop = Dy == 0, bBottom = Dy == CellH - 1, bLeft = Dx == 0, bRight = Dx == CellW - 1;
					const bool bEdge = bTop || bBottom || bLeft || bRight;
					FColor C = Base;
					if (Owner == 0)
					{
						C = (bLeft || bTop) ? Grid : Sea;
					}
					else if ((bLeft && West != Owner) || (bRight && East != Owner) || (bTop && North != Owner) || (bBottom && South != Owner))
					{
						C = Dark; // border between territories
					}
					else if (bUncertain && ((Dx + Dy) % 4 == 0))
					{
						C = Dark; // hatched: uncertain border
					}
					if (bConflict && bEdge)
					{
						C = Conflict;
					}
					const bool bOuterHighlight = bHighlight && ((bLeft && West != HighlightPolity) || (bRight && East != HighlightPolity) || (bTop && North != HighlightPolity) || (bBottom && South != HighlightPolity));
					if (bOuterHighlight)
					{
						C = FColor(235, 190, 90);
					}
					if (bSelected && bEdge)
					{
						C = Selection;
					}
					C.A = 255;
					OutPixels[(Y0 + Dy) * OutWidth + Col * CellW + Dx] = C;
				}
			}
		}
	}
}
