#include "KodGeoEditor.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodGeoEditor"

namespace
{
	EKodStatus GeoStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	/** Two-call read of a kod_geo_* byte query. */
	template <typename Fn>
	bool ReadBytes(KodGeo* Handle, Fn Query, TArray<uint8>& Out)
	{
		size_t Len = 0;
		const KodStatus First = Query(Handle, nullptr, 0, &Len);
		Out.SetNumUninitialized(static_cast<int32>(Len));
		if (Len == 0)
		{
			return First == KOD_STATUS_OK;
		}
		return First == KOD_STATUS_BUFFER_TOO_SMALL && Query(Handle, Out.GetData(), Len, &Len) == KOD_STATUS_OK;
	}

	TArray<uint32> ToU32(const TArray<uint8>& Bytes)
	{
		TArray<uint32> Out;
		Out.SetNumUninitialized(Bytes.Num() / 4);
		FMemory::Memcpy(Out.GetData(), Bytes.GetData(), Out.Num() * 4); // little-endian on all targets
		return Out;
	}
}

FKodGeoEditor::~FKodGeoEditor()
{
	if (Handle)
	{
		kod_geo_destroy(Handle);
	}
}

bool FKodGeoEditor::CreateSeed(bool bInSandbox)
{
	if (Handle || kod_geo_create_seed(KOD_ABI_VERSION, bInSandbox ? 1 : 0, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_geo_create_seed failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Cols = 8;
	Rows = 4;
	bSandbox = bInSandbox;
	Refresh();
	return true;
}

bool FKodGeoEditor::CreateFromLand(int32 InCols, int32 InRows, const TArray<uint8>& LandMask, bool bInSandbox)
{
	if (Handle || InCols <= 0 || InRows <= 0 || LandMask.Num() != InCols * InRows
		|| kod_geo_create(KOD_ABI_VERSION, InCols, InRows, LandMask.GetData(), bInSandbox ? 1 : 0, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_geo_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Cols = InCols;
	Rows = InRows;
	bSandbox = bInSandbox;
	Refresh();
	return true;
}

void FKodGeoEditor::Refresh()
{
	TArray<uint8> Bytes;
	ReadBytes(Handle, kod_geo_land, Land);
	if (ReadBytes(Handle, kod_geo_owners, Bytes))
	{
		Owners = ToU32(Bytes);
	}
	if (ReadBytes(Handle, kod_geo_changed_cells, Bytes))
	{
		Changed = ToU32(Bytes);
	}
	Units.Reset();
	if (ReadBytes(Handle, kod_geo_view_json, Bytes))
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		const FString Json(Conv.Length(), Conv.Get());
		TSharedPtr<FJsonObject> Root;
		if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid())
		{
			UndoDepth = Root->GetIntegerField(TEXT("undo_depth"));
			UnknownLandCells = Root->GetIntegerField(TEXT("unknown_land_cells"));
			Errors = Root->GetIntegerField(TEXT("errors"));
			for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("units")))
			{
				const TSharedPtr<FJsonObject> O = V->AsObject();
				FKodGeoUnit U;
				U.Id = static_cast<uint32>(O->GetIntegerField(TEXT("id")));
				U.Level = static_cast<uint8>(O->GetIntegerField(TEXT("level")));
				U.Parent = static_cast<uint32>(O->GetIntegerField(TEXT("parent")));
				U.Name = O->GetStringField(TEXT("name"));
				U.bLeaf = O->GetBoolField(TEXT("leaf"));
				U.Cells = static_cast<uint32>(O->GetIntegerField(TEXT("cells")));
				U.Population = static_cast<uint64>(O->GetNumberField(TEXT("population")));
				U.Stocks = static_cast<uint64>(O->GetNumberField(TEXT("stocks")));
				Units.Add(MoveTemp(U));
			}
		}
	}
	if (ActiveUnit != 0 && !FindUnit(ActiveUnit))
	{
		ActiveUnit = 0;
	}
	ChangedDelegate.Broadcast();
}

bool FKodGeoEditor::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = FText::Format(LOCTEXT("Rejected", "Abgelehnt: {0}"), FText::FromString(FKodSimulationHandle::LastError()));
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Refresh();
	return true;
}

int32 FKodGeoEditor::CellAtUV(const FVector2D& UV) const
{
	if (!IsValid() || UV.X < 0.0 || UV.X >= 1.0 || UV.Y < 0.0 || UV.Y >= 1.0)
	{
		return INDEX_NONE;
	}
	return FMath::Min(Rows - 1, FMath::FloorToInt32(UV.Y * Rows)) * Cols + FMath::Min(Cols - 1, FMath::FloorToInt32(UV.X * Cols));
}

bool FKodGeoEditor::ToggleCell(int32 Cell)
{
	if (!Land.IsValidIndex(Cell) || Land[Cell] == 0)
	{
		return false;
	}
	if (Selection.Remove(static_cast<uint32>(Cell)) == 0)
	{
		Selection.Add(static_cast<uint32>(Cell));
	}
	ChangedDelegate.Broadcast();
	return true;
}

void FKodGeoEditor::ClearSelection()
{
	Selection.Reset();
	ChangedDelegate.Broadcast();
}

void FKodGeoEditor::SetActiveUnit(uint32 Unit)
{
	ActiveUnit = FindUnit(Unit) ? Unit : 0;
	ChangedDelegate.Broadcast();
}

void FKodGeoEditor::SetTab(EKodGeoTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

TArray<uint32> FKodGeoEditor::SelectionArray() const
{
	TArray<uint32> Cells = Selection.Array();
	Cells.Sort();
	return Cells;
}

TArray<uint32> FKodGeoEditor::SelectionOwners() const
{
	TSet<uint32> Set;
	for (const uint32 Cell : Selection)
	{
		Set.Add(Owners.IsValidIndex(Cell) ? Owners[Cell] : 0);
	}
	TArray<uint32> Out = Set.Array();
	Out.Sort();
	return Out;
}

double FKodGeoEditor::SelectionAreaKm2() const
{
	// Cell between latitudes a and b on a sphere: R² · Δλ · (sin a − sin b).
	constexpr double R = 6371.0088;
	const double DLon = 2.0 * UE_DOUBLE_PI / Cols;
	double Area = 0.0;
	for (const uint32 Cell : Selection)
	{
		const int32 Row = static_cast<int32>(Cell) / Cols;
		const double North = UE_DOUBLE_PI / 2.0 - UE_DOUBLE_PI * Row / Rows;
		const double South = North - UE_DOUBLE_PI / Rows;
		Area += R * R * DLon * (FMath::Sin(North) - FMath::Sin(South));
	}
	return Area;
}

bool FKodGeoEditor::CreateUnit(uint8 Level, const FString& Name, uint32 Parent)
{
	uint32 Code = 0, Unit = 0;
	const FTCHARToUTF8 N(*Name);
	const EKodStatus S = GeoStatus(kod_geo_create_unit(Handle, Level, reinterpret_cast<const uint8*>(N.Get()), N.Length(), Parent, &Code, &Unit));
	const bool bOk = Finish(S, Code);
	if (bOk)
	{
		SetActiveUnit(Unit);
	}
	return bOk;
}

bool FKodGeoEditor::RenameActive(const FString& Name)
{
	uint32 Code = 0;
	const FTCHARToUTF8 N(*Name);
	return Finish(GeoStatus(kod_geo_rename_unit(Handle, ActiveUnit, reinterpret_cast<const uint8*>(N.Get()), N.Length(), &Code)), Code);
}

bool FKodGeoEditor::AssignSelection()
{
	if (ActiveUnit == 0)
	{
		Message = LOCTEXT("NoActive", "Zuerst eine Einheit wählen.");
		ChangedDelegate.Broadcast();
		return false;
	}
	const TArray<uint32> Cells = SelectionArray();
	uint32 Code = 0;
	const bool bOk = Finish(GeoStatus(kod_geo_assign_cells(Handle, ActiveUnit, Cells.GetData(), Cells.Num(), &Code)), Code);
	if (bOk)
	{
		ClearSelection();
	}
	return bOk;
}

bool FKodGeoEditor::ClearSelectionOwner()
{
	const TArray<uint32> Cells = SelectionArray();
	uint32 Code = 0;
	const bool bOk = Finish(GeoStatus(kod_geo_assign_cells(Handle, 0, Cells.GetData(), Cells.Num(), &Code)), Code);
	if (bOk)
	{
		ClearSelection();
	}
	return bOk;
}

bool FKodGeoEditor::SplitActive(const FString& Name)
{
	const TArray<uint32> Cells = SelectionArray();
	uint32 Code = 0, Unit = 0;
	const FTCHARToUTF8 N(*Name);
	const bool bOk = Finish(GeoStatus(kod_geo_split_unit(Handle, ActiveUnit, Cells.GetData(), Cells.Num(),
		reinterpret_cast<const uint8*>(N.Get()), N.Length(), &Code, &Unit)), Code);
	if (bOk)
	{
		ClearSelection();
		SetActiveUnit(Unit);
	}
	return bOk;
}

bool FKodGeoEditor::MergeSelectionOwnerIntoActive()
{
	const TArray<uint32> Owner = SelectionOwners();
	if (Owner.Num() != 1 || Owner[0] == 0)
	{
		Message = LOCTEXT("MergeNeedsOne", "Auswahl muss genau einer anderen Einheit gehören.");
		ChangedDelegate.Broadcast();
		return false;
	}
	uint32 Code = 0;
	const bool bOk = Finish(GeoStatus(kod_geo_merge_units(Handle, Owner[0], ActiveUnit, &Code)), Code);
	if (bOk)
	{
		ClearSelection();
	}
	return bOk;
}

bool FKodGeoEditor::SetSelectionTerrain(uint8 Terrain)
{
	const TArray<uint32> Cells = SelectionArray();
	uint32 Code = 0;
	return Finish(GeoStatus(kod_geo_set_terrain(Handle, Cells.GetData(), Cells.Num(), Terrain, &Code)), Code);
}

bool FKodGeoEditor::AddDepositToSelection(const FString& Kind, uint64 Amount)
{
	const TArray<uint32> Cells = SelectionArray();
	if (Cells.Num() != 1)
	{
		Message = LOCTEXT("DepositOneCell", "Für ein Vorkommen genau eine Zelle wählen.");
		ChangedDelegate.Broadcast();
		return false;
	}
	uint32 Code = 0;
	const FTCHARToUTF8 K(*Kind);
	return Finish(GeoStatus(kod_geo_add_deposit(Handle, Cells[0], reinterpret_cast<const uint8*>(K.Get()), K.Length(), Amount, &Code)), Code);
}

bool FKodGeoEditor::Undo()
{
	uint32 Code = 0;
	return Finish(GeoStatus(kod_geo_undo(Handle, &Code)), Code);
}

#undef LOCTEXT_NAMESPACE
