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
	OnMapClicked = InArgs._OnMapClicked;
}

FVector2D SKodAtlasMap::Span(const FVector2D& Size, double InZoom)
{
	// The map fills the whole widget. At zoom 1 the world height fits; a wider
	// widget shows the full width instead (never more than the world).
	const double Aspect = Size.Y > 0.0 ? Size.X / Size.Y : 2.0;
	const double Fit = FMath::Max(1.0, Aspect / 2.0); // zoom at which the width fits
	const double Z = FMath::Max(InZoom, Fit);
	return FVector2D(Aspect / 2.0 / Z, 1.0 / Z);
}

void SKodAtlasMap::SetView(double InZoom, const FVector2D& InCenter)
{
	Zoom = InZoom;
	Center = InCenter;
	ClampView(LastSize);
}

void SKodAtlasMap::ClampView(const FVector2D& Size)
{
	Zoom = FMath::Clamp(Zoom, 1.0, 16.0);
	const FVector2D Half = Span(Size, Zoom) / 2.0;
	Center.X = FMath::Clamp(Center.X, Half.X, 1.0 - Half.X);
	Center.Y = FMath::Clamp(Center.Y, Half.Y, 1.0 - Half.Y);
}

FVector2D SKodAtlasMap::UvAtLocal(const FVector2D& Size, const FVector2D& Local, double InZoom, const FVector2D& InCenter)
{
	if (Local.X < 0.0 || Local.Y < 0.0 || Local.X >= Size.X || Local.Y >= Size.Y)
	{
		return FVector2D(-1.0, -1.0);
	}
	const FVector2D Rel(Local.X / Size.X - 0.5, Local.Y / Size.Y - 0.5);
	return InCenter + Rel * Span(Size, InZoom);
}

int32 SKodAtlasMap::CellAtLocal(const FVector2D& Size, const FVector2D& Local, int32 InCols, int32 InRows)
{
	const FVector2D UV = UvAtLocal(Size, Local, 1.0, FVector2D(0.5, 0.5));
	if (UV.X < 0.0 || UV.X >= 1.0 || UV.Y < 0.0 || UV.Y >= 1.0)
	{
		return INDEX_NONE;
	}
	const int32 Col = FMath::Clamp(FMath::FloorToInt32(UV.X * InCols), 0, InCols - 1);
	const int32 FromTop = FMath::Clamp(FMath::FloorToInt32(UV.Y * InRows), 0, InRows - 1);
	return (InRows - 1 - FromTop) * InCols + Col;
}

int32 SKodAtlasMap::OnPaint(const FPaintArgs&, const FGeometry& Geometry, const FSlateRect&, FSlateWindowElementList& Out, int32 LayerId, const FWidgetStyle&, bool) const
{
	const FVector2D Size = Geometry.GetLocalSize();
	if (Size != LastSize)
	{
		LastSize = Size;
		const_cast<SKodAtlasMap*>(this)->ClampView(Size);
	}
	FSlateDrawElement::MakeBox(Out, LayerId, Geometry.ToPaintGeometry(), KodStyle::White(), ESlateDrawEffect::None, FLinearColor(0.10f, 0.18f, 0.27f, 1.f));
	if (Brush)
	{
		ViewBrush = *Brush;
		const FVector2D Half = Span(Size, Zoom) / 2.0;
		ViewBrush.SetUVRegion(FBox2f(FVector2f(Center - Half), FVector2f(Center + Half)));
		FSlateDrawElement::MakeBox(Out, LayerId + 1, Geometry.ToPaintGeometry(), &ViewBrush, ESlateDrawEffect::None, FLinearColor::White);
	}
	return LayerId + 1;
}

FReply SKodAtlasMap::OnMouseButtonDown(const FGeometry& Geometry, const FPointerEvent& Event)
{
	if (Event.GetEffectingButton() != EKeys::LeftMouseButton && Event.GetEffectingButton() != EKeys::RightMouseButton)
	{
		return FReply::Unhandled();
	}
	bPressed = true;
	bDragged = false;
	PressLocal = Geometry.AbsoluteToLocal(Event.GetScreenSpacePosition());
	PressCenter = Center;
	return FReply::Handled().CaptureMouse(SharedThis(this));
}

FReply SKodAtlasMap::OnMouseMove(const FGeometry& Geometry, const FPointerEvent& Event)
{
	if (!bPressed)
	{
		return FReply::Unhandled();
	}
	const FVector2D Local = Geometry.AbsoluteToLocal(Event.GetScreenSpacePosition());
	const FVector2D Delta = Local - PressLocal;
	if (!bDragged && Delta.Size() < 4.0)
	{
		return FReply::Handled();
	}
	bDragged = true;
	const FVector2D Size = Geometry.GetLocalSize();
	Center = PressCenter - FVector2D(Delta.X / Size.X, Delta.Y / Size.Y) * Span(Size, Zoom);
	ClampView(Size);
	return FReply::Handled();
}

FReply SKodAtlasMap::OnMouseButtonUp(const FGeometry& Geometry, const FPointerEvent& Event)
{
	if (!bPressed)
	{
		return FReply::Unhandled();
	}
	bPressed = false;
	if (!bDragged && Event.GetEffectingButton() == EKeys::LeftMouseButton)
	{
		const FVector2D UV = UvAtLocal(Geometry.GetLocalSize(), Geometry.AbsoluteToLocal(Event.GetScreenSpacePosition()), Zoom, Center);
		if (UV.X >= 0.0)
		{
			OnMapClicked.ExecuteIfBound(UV);
		}
	}
	return FReply::Handled().ReleaseMouseCapture();
}

FReply SKodAtlasMap::OnMouseWheel(const FGeometry& Geometry, const FPointerEvent& Event)
{
	const FVector2D Local = Geometry.AbsoluteToLocal(Event.GetScreenSpacePosition());
	const FVector2D Before = UvAtLocal(Geometry.GetLocalSize(), Local, Zoom, Center);
	const FVector2D Size = Geometry.GetLocalSize();
	Zoom *= Event.GetWheelDelta() > 0.f ? 1.25 : 0.8;
	ClampView(Size);
	if (Before.X >= 0.0)
	{
		// Keep the point under the cursor in place.
		const FVector2D After = UvAtLocal(Size, Local, Zoom, Center);
		Center += Before - After;
		ClampView(Size);
	}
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
					.OnMapClicked_Lambda([WeakVM](FVector2D UV)
					{
						if (TSharedPtr<FKodAtlasViewModel> VM = WeakVM.Pin())
						{
							VM->SelectAtUV(UV);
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
	if (!VM.HasSelectedPoint())
	{
		return {LOCTEXT("NoSelection", "Ort auf der Karte anklicken (Mausrad: Zoom, Ziehen: verschieben)")};
	}
	const FVector2D LonLat = VM.GetSelectedLonLat();
	const FVector2D UV((LonLat.X + 180.0) / 360.0, (90.0 - LonLat.Y) / 180.0);
	const FKodAtlasPolity* Ruler = VM.FindPolity(VM.PolityAtUV(UV, false));
	const FKodAtlasPolity* Claim = VM.FindPolity(VM.PolityAtUV(UV, true));
	TArray<FText> Lines = {
		FText::FromString(FString::Printf(TEXT("%.1f° %s, %.1f° %s"), FMath::Abs(LonLat.Y), LonLat.Y >= 0 ? TEXT("N") : TEXT("S"), FMath::Abs(LonLat.X), LonLat.X >= 0 ? TEXT("O") : TEXT("W"))),
		Ruler ? FText::FromString(Ruler->Name) : (VM.IsLandAtUV(UV) ? LOCTEXT("NoRuler", "Land ohne Herrscher in den Daten") : LOCTEXT("Sea", "Meer")),
		Claim ? FText::Format(LOCTEXT("ClaimOf", "Anspruch: {0}"), FText::FromString(Claim->Name)) : LOCTEXT("NoClaim", "Kein Anspruch"),
	};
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
