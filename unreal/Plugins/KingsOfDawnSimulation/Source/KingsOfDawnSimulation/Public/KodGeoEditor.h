// F-04 geography and province editor (#14): C++ adapter over kod_geo_* and the
// presentation state (selection, active unit). All rules live in the Rust core
// (crate kod-geography); this class only forwards commands and reads snapshots.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodGeo;

/** One administrative unit from the editor snapshot. */
struct KINGSOFDAWNSIMULATION_API FKodGeoUnit
{
	uint32 Id = 0;
	/** 1 province, 2 district, 3 municipality. */
	uint8 Level = 0;
	uint32 Parent = 0;
	FString Name;
	bool bLeaf = true;
	uint32 Cells = 0;
	uint64 Population = 0;
	uint64 Stocks = 0;
};

/** Editor tab of the side panel (mockup F-04). */
enum class EKodGeoTab : uint8
{
	Borders,
	Administration,
	Resources,
};

class KINGSOFDAWNSIMULATION_API FKodGeoEditor
{
public:
	FKodGeoEditor() = default;
	~FKodGeoEditor();
	FKodGeoEditor(const FKodGeoEditor&) = delete;
	FKodGeoEditor& operator=(const FKodGeoEditor&) = delete;

	/** Synthetic 8 x 4 seed world (tests). */
	bool CreateSeed(bool bSandbox);
	/** Grid from a land mask (row 0 north, non-zero = land); population starts at 0. */
	bool CreateFromLand(int32 Cols, int32 Rows, const TArray<uint8>& LandMask, bool bSandbox);
	bool IsValid() const { return Handle != nullptr; }
	/** Raw handle for read-only use by other domains (F-21 land from terrain). */
	KodGeo* GetHandle() const { return Handle; }

	int32 GetCols() const { return Cols; }
	int32 GetRows() const { return Rows; }
	bool IsSandbox() const { return bSandbox; }
	const TArray<uint32>& GetOwners() const { return Owners; }
	const TArray<uint8>& GetLand() const { return Land; }
	const TArray<FKodGeoUnit>& GetUnits() const { return Units; }
	const FKodGeoUnit* FindUnit(uint32 Id) const { return Units.FindByPredicate([Id](const FKodGeoUnit& U) { return U.Id == Id; }); }
	int32 GetUndoDepth() const { return UndoDepth; }
	int32 GetUnknownLandCells() const { return UnknownLandCells; }
	int32 GetErrors() const { return Errors; }
	/** Cells whose owner changed in the last applied command (delta query). */
	const TArray<uint32>& GetChangedCells() const { return Changed; }

	// Selection and active unit (presentation only).
	int32 CellAtUV(const FVector2D& UV) const;
	/** Adds or removes a land cell from the selection; false for sea or outside. */
	bool ToggleCell(int32 Cell);
	void ClearSelection();
	const TSet<uint32>& GetSelection() const { return Selection; }
	bool IsSelected(int32 Cell) const { return Selection.Contains(static_cast<uint32>(Cell)); }
	uint32 GetActiveUnit() const { return ActiveUnit; }
	void SetActiveUnit(uint32 Unit);
	EKodGeoTab GetTab() const { return Tab; }
	void SetTab(EKodGeoTab NewTab);
	/** Distinct current owners of the selection (0 = unknown status). */
	TArray<uint32> SelectionOwners() const;
	/** Area of the selection in km² (spherical cells, WGS84 mean radius). */
	double SelectionAreaKm2() const;
	/** Last command result for the status line; empty after success. */
	const FText& GetMessage() const { return Message; }

	// Commands (one atomic edit each); return true when applied.
	bool CreateUnit(uint8 Level, const FString& Name, uint32 Parent);
	bool RenameActive(const FString& Name);
	/** Assigns the selection to the active unit ("Änderung übernehmen"). */
	bool AssignSelection();
	/** Sets the selection to status unknown. */
	bool ClearSelectionOwner();
	/** Moves the selection out of the active unit into a new sibling. */
	bool SplitActive(const FString& Name);
	/** Merges the single unit owning the selection into the active unit. */
	bool MergeSelectionOwnerIntoActive();
	bool SetSelectionTerrain(uint8 Terrain);
	bool AddDepositToSelection(const FString& Kind, uint64 Amount);
	bool Undo();

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	void Refresh();
	TArray<uint32> SelectionArray() const;

	KodGeo* Handle = nullptr;
	int32 Cols = 0;
	int32 Rows = 0;
	bool bSandbox = false;
	TArray<uint8> Land;
	TArray<uint32> Owners;
	TArray<uint32> Changed;
	TArray<FKodGeoUnit> Units;
	int32 UndoDepth = 0;
	int32 UnknownLandCells = 0;
	int32 Errors = 0;
	TSet<uint32> Selection;
	uint32 ActiveUnit = 0;
	EKodGeoTab Tab = EKodGeoTab::Borders;
	FText Message;
	FOnChanged ChangedDelegate;
};
