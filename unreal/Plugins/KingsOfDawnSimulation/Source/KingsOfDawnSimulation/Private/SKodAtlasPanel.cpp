#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodStyle.h"
#include "Rendering/DrawElements.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SScrollBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/SOverlay.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

// ---------------------------------------------------------------- map

void SKodAtlasMap::Construct(const FArguments& InArgs)
{
	Brush = InArgs._Brush;
	Cols = InArgs._Cols;
	Rows = InArgs._Rows;
	OnCellClicked = InArgs._OnCellClicked;
}

FSlateRect SKodAtlasMap::MapRect(const FVector2D& Size)
{
	// Equirectangular world: width = 2 * height, centred.
	const double W = FMath::Min(Size.X, Size.Y * 2.0);
	const double H = W / 2.0;
	const double X = (Size.X - W) / 2.0;
	const double Y = (Size.Y - H) / 2.0;
	return FSlateRect(X, Y, X + W, Y + H);
}

int32 SKodAtlasMap::CellAtLocal(const FVector2D& Size, const FVector2D& Local, int32 InCols, int32 InRows)
{
	const FSlateRect R = MapRect(Size);
	if (Local.X < R.Left || Local.X >= R.Right || Local.Y < R.Top || Local.Y >= R.Bottom)
	{
		return INDEX_NONE;
	}
	const int32 Col = FMath::Clamp(FMath::FloorToInt32((Local.X - R.Left) / R.GetSize().X * InCols), 0, InCols - 1);
	const int32 FromTop = FMath::Clamp(FMath::FloorToInt32((Local.Y - R.Top) / R.GetSize().Y * InRows), 0, InRows - 1);
	return (InRows - 1 - FromTop) * InCols + Col;
}

int32 SKodAtlasMap::OnPaint(const FPaintArgs&, const FGeometry& Geometry, const FSlateRect&, FSlateWindowElementList& Out, int32 LayerId, const FWidgetStyle&, bool) const
{
	const FSlateRect R = MapRect(Geometry.GetLocalSize());
	FSlateDrawElement::MakeBox(Out, LayerId, Geometry.ToPaintGeometry(), KodStyle::White(), ESlateDrawEffect::None, FLinearColor(0.004f, 0.006f, 0.008f, 1.f));
	if (Brush)
	{
		FSlateDrawElement::MakeBox(Out, LayerId + 1,
			Geometry.ToPaintGeometry(R.GetSize(), FSlateLayoutTransform(R.GetTopLeft())),
			Brush, ESlateDrawEffect::None, FLinearColor::White);
	}
	return LayerId + 1;
}

FReply SKodAtlasMap::OnMouseButtonDown(const FGeometry& Geometry, const FPointerEvent& Event)
{
	if (Event.GetEffectingButton() != EKeys::LeftMouseButton)
	{
		return FReply::Unhandled();
	}
	const int32 Cell = CellAtLocal(Geometry.GetLocalSize(), Geometry.AbsoluteToLocal(Event.GetScreenSpacePosition()), Cols, Rows);
	OnCellClicked.ExecuteIfBound(Cell);
	return FReply::Handled();
}

// ---------------------------------------------------------------- panel

void SKodAtlasPanel::Construct(const FArguments& InArgs)
{
	ViewModel = InArgs._ViewModel;
	MapBrush = InArgs._MapBrush;
	TWeakPtr<FKodAtlasViewModel> WeakVM = ViewModel;
	ChildSlot
	[
		SNew(SHorizontalBox)
		+ SHorizontalBox::Slot().AutoWidth().Padding(12.f, 12.f, 6.f, 12.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Brass).Padding(1.f)
			[
				SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Panel).Padding(10.f)
				[
					SNew(SBox).WidthOverride(430.f)
					[
						SNew(SScrollBox) + SScrollBox::Slot()[SAssignNew(Side, SVerticalBox)]
					]
				]
			]
		]
		+ SHorizontalBox::Slot().FillWidth(1.f).Padding(6.f, 12.f, 12.f, 12.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Brass).Padding(1.f)
			[
				SNew(SOverlay)
				+ SOverlay::Slot()
				[
					SNew(SKodAtlasMap)
					.Brush(MapBrush)
					.Cols(static_cast<int32>(FKodAtlasViewModel::Cols))
					.Rows(static_cast<int32>(FKodAtlasViewModel::Rows))
					.OnCellClicked_Lambda([WeakVM](int32 Cell)
					{
						if (TSharedPtr<FKodAtlasViewModel> VM = WeakVM.Pin())
						{
							VM->SelectCell(Cell);
						}
					})
				]
				+ SOverlay::Slot().HAlign(HAlign_Left).VAlign(VAlign_Bottom).Padding(14.f, 8.f)
				[
					SAssignNew(StatusLine, STextBlock).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)
				]
			]
		]
	];
	ChangedHandle = ViewModel->OnChanged().AddSP(this, &SKodAtlasPanel::Rebuild);
	Rebuild();
}

SKodAtlasPanel::~SKodAtlasPanel()
{
	if (ViewModel.IsValid())
	{
		ViewModel->OnChanged().Remove(ChangedHandle);
	}
}

FReply SKodAtlasPanel::OnKeyDown(const FGeometry& Geometry, const FKeyEvent& Event)
{
	const int32 Step = Event.IsShiftDown() ? 100 : (Event.IsControlDown() ? 10 : 1);
	if (Event.GetKey() == EKeys::Left)
	{
		ViewModel->StepYear(-Step);
		return FReply::Handled();
	}
	if (Event.GetKey() == EKeys::Right)
	{
		ViewModel->StepYear(Step);
		return FReply::Handled();
	}
	return SCompoundWidget::OnKeyDown(Geometry, Event);
}

TSharedRef<SWidget> SKodAtlasPanel::MakeButton(const FText& Label, TFunction<void()> OnClick, bool bActive) const
{
	return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(bActive ? KodStyle::Brass : KodStyle::BrassDim).Padding(1.f)
	[
		SNew(SButton)
		.ButtonColorAndOpacity(bActive ? KodStyle::Header : KodStyle::Button)
		.HAlign(HAlign_Center).VAlign(VAlign_Center)
		.ContentPadding(FMargin(3.f, 5.f))
		.OnClicked_Lambda([OnClick]() { OnClick(); return FReply::Handled(); })
		[
			SNew(STextBlock).Text(Label).Font(KodStyle::Font(9, true)).ColorAndOpacity(bActive ? KodStyle::Brass : KodStyle::Text)
		]
	];
}

TSharedRef<SWidget> SKodAtlasPanel::Section(const FText& Title, const TSharedRef<SWidget>& Body) const
{
	return SNew(SVerticalBox)
		+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 6.f))
			[
				SNew(STextBlock).Text(Title).Font(KodStyle::Font(12, true)).ColorAndOpacity(KodStyle::Brass)
			]
		]
		+ SVerticalBox::Slot().AutoHeight()
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(8.f)[Body]
		];
}

TSharedRef<SWidget> SKodAtlasPanel::Row(const FText& Label, const FText& Value, bool bWarn) const
{
	return SNew(SHorizontalBox)
		+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 3.f)
		[
			SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)
		]
		+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
		[
			SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
			.AutoWrapText(true).Justification(ETextJustify::Right)
		];
}

TArray<FText> SKodAtlasPanel::GetDetailTexts() const
{
	const FKodAtlasViewModel& VM = *ViewModel;
	const FKodAtlasYear& Y = VM.GetYearInfo();
	FText Coverage;
	switch (Y.Coverage)
	{
	case EKodAtlasCoverage::Covered: Coverage = LOCTEXT("Covered", "Abgedeckt"); break;
	case EKodAtlasCoverage::Gap: Coverage = FText::Format(LOCTEXT("Gap", "Datenlücke: {0}"), FText::FromString(VM.GetGapReason())); break;
	default: Coverage = LOCTEXT("Undeclared", "Keine Daten"); break;
	}
	const FKodAtlasSource* Src = VM.GetSources().Num() ? &VM.GetSources()[0] : nullptr;
	return {
		FText::FromString(FKodAtlasViewModel::YearLabel(VM.GetYear())),
		Src ? FText::FromString(FString::Printf(TEXT("%s %s"), *Src->Name, *Src->Version)) : LOCTEXT("NoSource", "–"),
		VM.GetLayer() == EKodAtlasLayer::DeFacto ? LOCTEXT("DeFacto", "Herrschaft (de facto)") : LOCTEXT("DeJure", "Anspruch (de jure)"),
		Coverage,
		FText::Format(LOCTEXT("Counts", "{0} Staaten · {1} Zellen · {2} Überlappungen"), Y.Polities, Y.OwnedCells, Y.ConflictCells),
	};
}

TArray<FText> SKodAtlasPanel::GetSelectionTexts() const
{
	const FKodAtlasViewModel& VM = *ViewModel;
	const int32 Id = VM.GetSelectedCell();
	if (Id == INDEX_NONE)
	{
		return {LOCTEXT("NoSelection", "Zelle auf der Karte anklicken")};
	}
	const FKodAtlasCell& Cell = VM.GetCells()[Id];
	const FKodAtlasPolity* Ruler = VM.FindPolity(Cell.DeFacto);
	const FKodAtlasPolity* Claim = VM.FindPolity(Cell.DeJure);
	TArray<FText> Lines = {
		FText::Format(LOCTEXT("Cell", "Zelle {0}"), FText::AsNumber(Id, &FNumberFormattingOptions::DefaultNoGrouping())),
		Ruler ? FText::FromString(Ruler->Name) : LOCTEXT("NoRuler", "Kein Herrscher in den Daten"),
		Claim ? FText::FromString(Claim->Name) : LOCTEXT("NoClaim", "Kein Anspruch"),
		(Cell.Flags & 1) ? LOCTEXT("Uncertain", "Grenze unsicher") : LOCTEXT("Certain", "Grenze laut Quelle"),
	};
	if (Cell.Flags & 4)
	{
		Lines.Add(LOCTEXT("Conflict", "Überlappung mehrerer Herrscher (gemeldet)"));
	}
	if (Ruler)
	{
		Lines.Add(FText::FromString(FString::Printf(TEXT("Quelle %s · %s · %s"), *Ruler->Source, *Ruler->Record, *Ruler->License)));
	}
	return Lines;
}

void SKodAtlasPanel::Rebuild()
{
	if (!Side.IsValid() || !ViewModel.IsValid())
	{
		return;
	}
	FKodAtlasViewModel& VM = *ViewModel;
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto Step = [Weak](int32 Delta) { return [Weak, Delta]() { if (auto P = Weak.Pin()) P->StepYear(Delta); }; };
	Side->ClearChildren();

	Side->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 6.f)
	[
		SNew(STextBlock).Text(LOCTEXT("Title", "Historischer Atlas")).Font(KodStyle::Font(16, true)).ColorAndOpacity(KodStyle::Brass)
	];

	// Zeitstand: year with steps and the 24 reference years of the acceptance.
	TSharedRef<SUniformGridPanel> Steps = SNew(SUniformGridPanel).SlotPadding(2.f);
	const int32 Deltas[] = {-100, -10, -1, 1, 10, 100};
	for (int32 i = 0; i < 6; ++i)
	{
		Steps->AddSlot(i, 0)[MakeButton(FText::FromString(FString::Printf(TEXT("%+d"), Deltas[i])), Step(Deltas[i]))];
	}
	TSharedRef<SUniformGridPanel> Refs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const TArray<int32> Years = VM.ReferenceYears();
	for (int32 i = 0; i < Years.Num(); ++i)
	{
		const int32 Y = Years[i];
		const FString Short = Y <= 0 ? FString::Printf(TEXT("%d v."), 1 - Y) : FString::FromInt(Y);
		Refs->AddSlot(i % 6, i / 6)[MakeButton(FText::FromString(Short), [Weak, Y]() { if (auto P = Weak.Pin()) P->SetYear(Y); }, Y == VM.GetYear())];
	}
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Time", "Zeitstand"),
		SNew(SVerticalBox)
		+ SVerticalBox::Slot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 2.f, 0.f, 6.f)
		[
			SNew(STextBlock).Text(FText::FromString(FKodAtlasViewModel::YearLabel(VM.GetYear()))).Font(KodStyle::Font(18, true)).ColorAndOpacity(KodStyle::Brass)
		]
		+ SVerticalBox::Slot().AutoHeight()[Steps]
		+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 6.f, 0.f, 0.f)[Refs])];

	// Ebene.
	TSharedRef<SUniformGridPanel> Layers = SNew(SUniformGridPanel).SlotPadding(2.f);
	Layers->AddSlot(0, 0)[MakeButton(LOCTEXT("LayerDeFacto", "Herrschaft"), [Weak]() { if (auto P = Weak.Pin()) P->SetLayer(EKodAtlasLayer::DeFacto); }, VM.GetLayer() == EKodAtlasLayer::DeFacto)];
	Layers->AddSlot(1, 0)[MakeButton(LOCTEXT("LayerDeJure", "Anspruch"), [Weak]() { if (auto P = Weak.Pin()) P->SetLayer(EKodAtlasLayer::DeJure); }, VM.GetLayer() == EKodAtlasLayer::DeJure)];
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Layer", "Ebene"), Layers)];

	// Details.
	const TArray<FText> D = GetDetailTexts();
	const bool bWarn = VM.GetYearInfo().Coverage != EKodAtlasCoverage::Covered;
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Details", "Details"),
		SNew(SVerticalBox)
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("RefYear", "Referenzjahr"), D[0])]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Dataset", "Datensatz"), D[1])]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Borders", "Grenzen"), D[2])]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Coverage", "Abdeckung"), D[3], bWarn)]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Content", "Inhalt"), D[4])])];

	// Auswahl.
	TSharedRef<SVerticalBox> Sel = SNew(SVerticalBox);
	for (const FText& Line : GetSelectionTexts())
	{
		Sel->AddSlot().AutoHeight().Padding(2.f, 2.f)[SNew(STextBlock).Text(Line).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Text).AutoWrapText(true)];
	}
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Selection", "Auswahl"), Sel)];

	// Quellen (credits, ADR-0004 attribution duty).
	TSharedRef<SVerticalBox> Credits = SNew(SVerticalBox);
	for (const FKodAtlasSource& S : VM.GetSources())
	{
		Credits->AddSlot().AutoHeight().Padding(2.f, 2.f)[SNew(STextBlock).Text(FText::FromString(FString::Printf(TEXT("%s %s"), *S.Name, *S.Version))).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text).AutoWrapText(true)];
		Credits->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 4.f)[SNew(STextBlock).Text(FText::FromString(S.Attribution)).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Sources", "Quellen"), Credits)];

	if (StatusLine.IsValid())
	{
		StatusLine->SetText(FText::Format(LOCTEXT("Status", "POLITISCHE KARTE · {0} · {1} · {2}"),
			VM.GetLayer() == EKodAtlasLayer::DeFacto ? LOCTEXT("SDeFacto", "HERRSCHAFT") : LOCTEXT("SDeJure", "ANSPRUCH"),
			FText::FromString(FKodAtlasViewModel::YearLabel(VM.GetYear())), D[1]));
	}
}

#undef LOCTEXT_NAMESPACE
