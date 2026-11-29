// F-02 historical atlas screen (#12): political map plus "Historischer Atlas" panel.
#pragma once

#include "CoreMinimal.h"
#include "Widgets/SCompoundWidget.h"
#include "Widgets/SLeafWidget.h"

class FKodAtlasViewModel;
class SVerticalBox;
struct FSlateBrush;

DECLARE_DELEGATE_OneParam(FOnKodAtlasCellClicked, int32 /*CellId*/);

/** Draws the map texture with a 2:1 aspect and reports the clicked cell. */
class KINGSOFDAWNSIMULATION_API SKodAtlasMap : public SLeafWidget
{
public:
	SLATE_BEGIN_ARGS(SKodAtlasMap) {}
		SLATE_ARGUMENT(const FSlateBrush*, Brush)
		SLATE_ARGUMENT(int32, Cols)
		SLATE_ARGUMENT(int32, Rows)
		SLATE_EVENT(FOnKodAtlasCellClicked, OnCellClicked)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs);
	virtual int32 OnPaint(const FPaintArgs& Args, const FGeometry& Geometry, const FSlateRect& Culling, FSlateWindowElementList& Out, int32 LayerId, const FWidgetStyle& Style, bool bParentEnabled) const override;
	virtual FVector2D ComputeDesiredSize(float) const override { return FVector2D(800.0, 400.0); }
	virtual FReply OnMouseButtonDown(const FGeometry& Geometry, const FPointerEvent& Event) override;

	/** Cell under a local position (row 0 = south), INDEX_NONE outside the map. */
	static int32 CellAtLocal(const FVector2D& LocalSize, const FVector2D& Local, int32 Cols, int32 Rows);

private:
	static FSlateRect MapRect(const FVector2D& LocalSize);
	const FSlateBrush* Brush = nullptr;
	int32 Cols = 100;
	int32 Rows = 100;
	FOnKodAtlasCellClicked OnCellClicked;
};

class KINGSOFDAWNSIMULATION_API SKodAtlasPanel : public SCompoundWidget
{
public:
	SLATE_BEGIN_ARGS(SKodAtlasPanel) {}
		SLATE_ARGUMENT(TSharedPtr<FKodAtlasViewModel>, ViewModel)
		SLATE_ARGUMENT(const FSlateBrush*, MapBrush)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs);
	virtual ~SKodAtlasPanel() override;
	virtual bool SupportsKeyboardFocus() const override { return true; }
	virtual FReply OnKeyDown(const FGeometry& Geometry, const FKeyEvent& Event) override;

	/** Visible detail lines, for tests: Referenzjahr, Datensatz, Ebene, Abdeckung, Staaten. */
	TArray<FText> GetDetailTexts() const;
	/** Visible selection lines, for tests. */
	TArray<FText> GetSelectionTexts() const;

private:
	void Rebuild();
	TSharedRef<SWidget> MakeButton(const FText& Label, TFunction<void()> OnClick, bool bActive = false) const;
	TSharedRef<SWidget> Section(const FText& Title, const TSharedRef<SWidget>& Body) const;
	TSharedRef<SWidget> Row(const FText& Label, const FText& Value, bool bWarn = false) const;

	TSharedPtr<FKodAtlasViewModel> ViewModel;
	const FSlateBrush* MapBrush = nullptr;
	TSharedPtr<SVerticalBox> Side;
	TSharedPtr<class STextBlock> StatusLine;
	FDelegateHandle ChangedHandle;
};
