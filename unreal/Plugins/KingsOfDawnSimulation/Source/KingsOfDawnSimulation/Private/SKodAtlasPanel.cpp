#include "SKodAtlasPanel.h"

#include "KodAtlasColors.h"
#include "KodColorModes.h"
#include "KodAtlasViewModel.h"
#include "KodConstitutionRegistry.h"
#include "KodAdministrationRegistry.h"
#include "KodLegislationRegistry.h"
#include "KodBudgetRegistry.h"
#include "KodPopulationRegistry.h"
#include "KodMarketRegistry.h"
#include "KodSettlementRegistry.h"
#include "KodFirmRegistry.h"
#include "KodCurrencyRegistry.h"
#include "KodNetworkRegistry.h"
#include "KodDiplomacyRegistry.h"
#include "KodAiRegistry.h"
#include "KodGameRegistry.h"
#include "Internationalization/Internationalization.h"
#include "Widgets/Input/SSlider.h"
#include "KodGeoEditor.h"
#include "KodHistoricalPolityNames.h"
#include "KodPersonRegistry.h"
#include "KodPolityRegistry.h"
#include "KodSymbolRegistry.h"
#include "Brushes/SlateDynamicImageBrush.h"
#include "HAL/FileManager.h"
#include "Framework/Application/SlateApplication.h"
#include "Misc/App.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Widgets/Images/SImage.h"
#include "KodMapTexture.h"
#include "Engine/Texture2D.h"
#include "KodStyle.h"
#include "Rendering/DrawElements.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableTextBox.h"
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
	ViewModel = InArgs._ViewModel;
	OnMapClicked = InArgs._OnMapClicked;
	OnMapHovered = InArgs._OnMapHovered;
	SetClipping(EWidgetClipping::ClipToBounds);
}

void SKodAtlasMap::InvalidateDetail()
{
	bDetailValid = false;
	RequestDetail();
}

void SKodAtlasMap::RequestDetail()
{
	if (DetailTimer.IsValid() || !ViewModel.IsValid())
	{
		return;
	}
	// Re-render once the view rests briefly (wheel steps, drags).
	DetailTimer = RegisterActiveTimer(0.12f, FWidgetActiveTimerDelegate::CreateLambda([this](double, float)
	{
		DetailTimer.Reset();
		UpdateDetailNow();
		return EActiveTimerReturnType::Stop;
	}));
}

bool SKodAtlasMap::UpdateDetailNow()
{
	const TSharedPtr<FKodAtlasViewModel> VM = ViewModel.Pin();
	if (!VM.IsValid())
	{
		return false;
	}
	const FVector2D Extent = Span(LastSize, Zoom);
	const FKodAtlasWindow Win = FKodAtlasViewModel::DetailWindow(Center.X - Extent.X * 0.5, Center.Y - Extent.Y * 0.5,
		Extent.X, Extent.Y, FMath::CeilToInt32(LastSize.X * LastScale * KodColorModes::DetailScale(KodColorModes::MapDetail)));
	TArray<FColor> Pixels;
	if (Win.Width == 0 || !VM->RenderDetail(Win, Pixels))
	{
		bDetailValid = false;
		return false;
	}
	DetailTexture.Reset(KodUploadTexture(Pixels, static_cast<int32>(Win.Width), static_cast<int32>(Win.Height),
		DetailTexture.Get(), DetailBrush, TEXT("KodAtlasMapDetail")));
	DetailWin = Win;
	bDetailValid = true;
	return true;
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
	RequestDetail();
}

void SKodAtlasMap::ClampView(const FVector2D& Size)
{
	Zoom = FMath::Clamp(Zoom, 1.0, 16.0);
	const FVector2D Half = Span(Size, Zoom) * 0.5;
	Center.X = FMath::Fmod(Center.X, 1.0);
	if (Center.X < 0.0) Center.X += 1.0;
	const double HalfY = FMath::Min(Half.Y, 0.5);
	Center.Y = FMath::Clamp(Center.Y, HalfY, 1.0 - HalfY);
}

FVector2D SKodAtlasMap::UvAtLocal(const FVector2D& Size, const FVector2D& Local, double InZoom, const FVector2D& InCenter)
{
	if (Local.X < 0.0 || Local.Y < 0.0 || Local.X >= Size.X || Local.Y >= Size.Y)
	{
		return FVector2D(-1.0, -1.0);
	}
	const FVector2D Rel(Local.X / Size.X - 0.5, Local.Y / Size.Y - 0.5);
	FVector2D UV = InCenter + Rel * Span(Size, InZoom);
	UV.X = FMath::Fmod(UV.X, 1.0);
	if (UV.X < 0.0) UV.X += 1.0;
	return UV;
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
	LastScale = Geometry.Scale;
	if (Size != LastSize)
	{
		LastSize = Size;
		const_cast<SKodAtlasMap*>(this)->ClampView(Size);
		const_cast<SKodAtlasMap*>(this)->RequestDetail();
	}
	FSlateDrawElement::MakeBox(Out, LayerId, Geometry.ToPaintGeometry(), KodStyle::White(), ESlateDrawEffect::None, FLinearColor(0.10f, 0.18f, 0.27f, 1.f));
	if (Brush)
	{
		const FVector2D Extent = Span(Size, Zoom);
		const double MinX = Center.X - Extent.X * 0.5;
		const double MaxX = MinX + Extent.X;
		const float MinY = static_cast<float>(Center.Y - Extent.Y * 0.5);
		const float MaxY = static_cast<float>(Center.Y + Extent.Y * 0.5);
		auto DrawSegment = [&](float ScreenStart, float ScreenEnd, float UVStart, float UVEnd)
		{
			ViewBrush = *Brush;
			ViewBrush.SetUVRegion(FBox2f(FVector2f(UVStart, MinY), FVector2f(UVEnd, MaxY)));
			const FVector2D SegmentSize(Size.X * (ScreenEnd - ScreenStart), Size.Y);
			const FGeometry Segment = Geometry.MakeChild(SegmentSize, FSlateLayoutTransform(FVector2D(Size.X * ScreenStart, 0.0)));
			FSlateDrawElement::MakeBox(Out, LayerId + 1, Segment.ToPaintGeometry(), &ViewBrush, ESlateDrawEffect::None, FLinearColor::White);
		};
		if (MinX < 0.0)
		{
			const float Split = static_cast<float>(-MinX / Extent.X);
			DrawSegment(0.f, Split, static_cast<float>(1.0 + MinX), 1.f);
			DrawSegment(Split, 1.f, 0.f, static_cast<float>(MaxX));
		}
		else if (MaxX > 1.0)
		{
			const float Split = static_cast<float>((1.0 - MinX) / Extent.X);
			DrawSegment(0.f, Split, static_cast<float>(MinX), 1.f);
			DrawSegment(Split, 1.f, 0.f, static_cast<float>(MaxX - 1.0));
		}
		else
		{
			DrawSegment(0.f, 1.f, static_cast<float>(MinX), static_cast<float>(MaxX));
		}
		if (bDetailValid && DetailTexture.IsValid())
		{
			// Zoom LOD: sharper cut drawn at its own world position (stale cuts stay correct).
			const double FW = DetailWin.FullWidth, FH = DetailWin.FullHeight;
			const double U0 = DetailWin.X0 / FW, V0 = DetailWin.Y0 / FH;
			const FVector2D CutSize(DetailWin.Width / FW / Extent.X * Size.X, DetailWin.Height / FH / Extent.Y * Size.Y);
			const double Y = (V0 - MinY) / Extent.Y * Size.Y;
			for (const double Shift : {-1.0, 0.0, 1.0})
			{
				const double X = (U0 + Shift - MinX) / Extent.X * Size.X;
				if (X < Size.X && X + CutSize.X > 0.0)
				{
					const FGeometry Cut = Geometry.MakeChild(CutSize, FSlateLayoutTransform(FVector2D(X, Y)));
					FSlateDrawElement::MakeBox(Out, LayerId + 2, Cut.ToPaintGeometry(), &DetailBrush, ESlateDrawEffect::None, FLinearColor::White);
				}
			}
		}
	}
	return LayerId + 2;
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
		OnMapHovered.ExecuteIfBound(UvAtLocal(Geometry.GetLocalSize(), Geometry.AbsoluteToLocal(Event.GetScreenSpacePosition()), Zoom, Center));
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
	RequestDetail();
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
		double DeltaX = Before.X - After.X;
		if (DeltaX > 0.5) DeltaX -= 1.0;
		else if (DeltaX < -0.5) DeltaX += 1.0;
		Center.X += DeltaX;
		Center.Y += Before.Y - After.Y;
		ClampView(Size);
	}
	RequestDetail();
	return FReply::Handled();
}

void SKodAtlasMap::FocusRegion(const FVector2D& CenterUV, const FVector2D& ExtentUV)
{
	const double Aspect = LastSize.Y > 0.0 ? LastSize.X / LastSize.Y : 2.0;
	const double Margin = 1.35;
	const double ZoomX = Aspect / (2.0 * FMath::Max(ExtentUV.X * Margin, 1.0 / FKodAtlasViewModel::ImageWidth));
	const double ZoomY = 1.0 / FMath::Max(ExtentUV.Y * Margin, 1.0 / FKodAtlasViewModel::ImageHeight);
	SetView(FMath::Clamp(FMath::Min(ZoomX, ZoomY), 1.0, 16.0), CenterUV);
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
					SAssignNew(MapWidget, SKodAtlasMap)
					.Brush(MapBrush)
					.ViewModel(ViewModel)
					.OnMapClicked_Lambda([WeakVM](FVector2D UV)
					{
						if (TSharedPtr<FKodAtlasViewModel> VM = WeakVM.Pin())
						{
							if (VM->GetMapMode() == EKodAtlasMapMode::Admin && VM->GetGeoEditor())
							{
								VM->GetGeoEditor()->ToggleCell(VM->GetGeoEditor()->CellAtUV(UV));
							}
							else if (VM->GetMapMode() == EKodAtlasMapMode::States && VM->GetGeoEditor() && VM->GetPolityRegistry())
							{
								// Click selects the province under the cursor and its polity.
								FKodGeoEditor& Geo = *VM->GetGeoEditor();
								const int32 Cell = Geo.CellAtUV(UV);
								const uint32 Province = Geo.GetOwners().IsValidIndex(Cell) ? VM->ProvinceOf(Geo.GetOwners()[Cell]) : 0;
								Geo.SetActiveUnit(Province);
								if (const uint32 Owner = VM->GetPolityRegistry()->OwnerOf(Province))
								{
									VM->GetPolityRegistry()->SetActive(Owner);
								}
							}
							else
							{
								VM->SelectAtUV(UV);
							}
						}
					})
					.OnMapHovered_Lambda([WeakVM, this](FVector2D UV)
					{
						if (!HoverLine.IsValid()) return;
						if (UV.X < 0.0 || UV.Y < 0.0 || UV.Y >= 1.0)
						{
							HoverLine->SetText(FText::GetEmpty());
							return;
						}
						if (const TSharedPtr<FKodAtlasViewModel> VM = WeakVM.Pin())
						{
							if (VM->GetMapMode() == EKodAtlasMapMode::Terrain)
							{
								int32 Metres = 0;
								if (VM->GetTerrainElevationAtUV(UV, Metres))
								{
									HoverLine->SetText(FText::Format(LOCTEXT("MapHoverElevation", "Höhe {0} m · GEBCO"), FText::FromString(FString::Printf(TEXT("%+d"), Metres))));
								}
								else
								{
									HoverLine->SetText(LOCTEXT("MapHoverElevationMissing", "GEBCO-Höhenraster nicht verfügbar"));
								}
								return;
							}
							if (VM->GetMapMode() == EKodAtlasMapMode::Climate)
							{
								int32 Class = 0;
								if (VM->GetClimateClassAtUV(UV, Class) && Class > 0)
								{
									HoverLine->SetText(FText::Format(LOCTEXT("MapHoverClimate", "{0} · {1} · heutiges Klima 1991–2020"),
										FText::FromString(FKodAtlasViewModel::ClimateCode(Class)), FText::FromString(FKodAtlasViewModel::ClimateName(Class))));
								}
								else
								{
									HoverLine->SetText(LOCTEXT("MapHoverClimateSea", "Meer"));
								}
								return;
							}
							if (VM->GetMapMode() == EKodAtlasMapMode::States && VM->GetGeoEditor() && VM->GetPolityRegistry())
							{
								const FKodGeoEditor& Geo = *VM->GetGeoEditor();
								const int32 Cell = Geo.CellAtUV(UV);
								const FKodGeoUnit* Province = Geo.GetOwners().IsValidIndex(Cell) ? Geo.FindUnit(VM->ProvinceOf(Geo.GetOwners()[Cell])) : nullptr;
								const FKodPolityInfo* Polity = Province ? VM->GetPolityRegistry()->Find(VM->GetPolityRegistry()->OwnerOf(Province->Id)) : nullptr;
								HoverLine->SetText(!Geo.GetLand().IsValidIndex(Cell) || Geo.GetLand()[Cell] == 0 ? LOCTEXT("MapHoverStatesSea", "Meer")
									: FText::Format(LOCTEXT("MapHoverStates", "{0} · {1}"),
										Province ? FText::FromString(Province->Name) : LOCTEXT("MapHoverNoProvince", "keine Provinz"),
										Polity ? FText::FromString(Polity->Name) : LOCTEXT("MapHoverNoPolity", "kein Staat")));
								return;
							}
							if (VM->GetMapMode() == EKodAtlasMapMode::Admin && VM->GetGeoEditor())
							{
								const FKodGeoEditor& Geo = *VM->GetGeoEditor();
								const int32 Cell = Geo.CellAtUV(UV);
								if (!Geo.GetLand().IsValidIndex(Cell) || Geo.GetLand()[Cell] == 0)
								{
									HoverLine->SetText(LOCTEXT("MapHoverAdminSea", "Meer"));
									return;
								}
								const FKodGeoUnit* Owner = Geo.FindUnit(Geo.GetOwners()[Cell]);
								HoverLine->SetText(FText::Format(LOCTEXT("MapHoverAdmin", "Zelle {0} · {1}"), FText::AsNumber(Cell, &FNumberFormattingOptions::DefaultNoGrouping()),
									Owner ? FText::FromString(Owner->Name) : LOCTEXT("MapHoverAdminUnknown", "Status unbekannt")));
								return;
							}
							if (VM->GetMapMode() == EKodAtlasMapMode::Culture)
							{
								int32 Index = 0;
								const FKodAtlasCountry* Country = VM->GetCountryAtUV(UV, Index) ? VM->GetCountry(Index) : nullptr;
								if (!Country)
								{
									HoverLine->SetText(VM->IsLandAtUV(UV) ? LOCTEXT("MapHoverNoCountryLang", "Land ohne Staat in den Länderdaten") : LOCTEXT("MapHoverCultureSea", "Meer"));
									return;
								}
								if (Country->LanguageFamilies.Num() == 0)
								{
									HoverLine->SetText(FText::Format(LOCTEXT("MapHoverNoLanguages", "{0} · keine Glottolog-Sprachen zugeordnet"), FText::FromString(Country->Name)));
									return;
								}
								TArray<FString> Parts;
								for (const TPair<FString, int32>& F : Country->LanguageFamilies)
								{
									Parts.Add(FString::Printf(TEXT("%s %d"), *F.Key, F.Value));
								}
								HoverLine->SetText(FText::Format(LOCTEXT("MapHoverLanguages", "{0} · {1} Sprachen · {2} · Glottolog, heute"),
									FText::FromString(Country->Name), FText::AsNumber(Country->LanguageCount), FText::FromString(FString::Join(Parts, TEXT(", ")))));
								return;
							}
							if (VM->GetMapMode() == EKodAtlasMapMode::Economy)
							{
								int32 Index = 0;
								const FKodAtlasCountry* Country = VM->GetCountryAtUV(UV, Index) ? VM->GetCountry(Index) : nullptr;
								if (!Country)
								{
									HoverLine->SetText(VM->IsLandAtUV(UV) ? LOCTEXT("MapHoverNoCountry", "Land ohne Staat in den Länderdaten") : LOCTEXT("MapHoverEconomySea", "Meer"));
									return;
								}
								const int32 DataYear = VM->GetEconomyDataYear();
								const double* Value = Country->GdpPerCapita.Find(DataYear);
								HoverLine->SetText(Value
									? FText::Format(LOCTEXT("MapHoverGdp", "{0} · BIP pro Kopf {1} $ (2011) · {2} · heutige Grenzen"),
										FText::FromString(Country->Name), FText::AsNumber(FMath::RoundToInt(*Value)), FText::AsNumber(DataYear, &FNumberFormattingOptions::DefaultNoGrouping()))
									: FText::Format(LOCTEXT("MapHoverGdpMissing", "{0} · kein Maddison-Wert für {1}"),
										FText::FromString(Country->Name), FText::AsNumber(DataYear, &FNumberFormattingOptions::DefaultNoGrouping())));
								return;
							}
							if (VM->GetMapMode() == EKodAtlasMapMode::LandAndSea)
							{
								HoverLine->SetText(VM->IsLandAtUV(UV) ? LOCTEXT("MapHoverLandOnly", "Land · Natural Earth") : LOCTEXT("MapHoverSeaOnly", "Meer · Natural Earth"));
								return;
							}
							const uint32 Id = VM->PolityAtUV(UV, VM->GetLayer() == EKodAtlasLayer::DeJure);
							const FKodAtlasPolity* Polity = VM->FindPolity(Id);
							HoverLine->SetText(Polity ? FText::Format(LOCTEXT("MapHoverPolity", "{0} · {1}"), KodHistoricalPolityNames::DisplayName(Polity->Name), FText::FromString(Polity->Source))
								: (VM->IsLandAtUV(UV) ? LOCTEXT("MapHoverLand", "Land ohne Staat in den Daten") : LOCTEXT("MapHoverSea", "Meer")));
						}
					})
				]
				+ SOverlay::Slot().HAlign(HAlign_Left).VAlign(VAlign_Top).Padding(10.f)
				[
					SAssignNew(ClockBar, SBox)
				]
				+ SOverlay::Slot().HAlign(HAlign_Left).VAlign(VAlign_Bottom).Padding(14.f, 8.f)
				[
					SAssignNew(StatusLine, STextBlock).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)
				]
				+ SOverlay::Slot().HAlign(HAlign_Right).VAlign(VAlign_Top).Padding(10.f)
				[
					SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Panel).Padding(FMargin(8.f, 5.f))
					[
						SAssignNew(HoverLine, STextBlock).Text(LOCTEXT("MapHoverHint", "Über ein Gebiet fahren"))
						.Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)
					]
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

bool SKodAtlasPanel::IsTextInput(const TSharedPtr<SWidget>& Focused)
{
	return Focused.IsValid() && Focused->GetType().ToString().Contains(TEXT("EditableText"));
}

FReply SKodAtlasPanel::OnPreviewKeyDown(const FGeometry& Geometry, const FKeyEvent& Event)
{
	// Text fields keep their keys (Space, numpad, Ctrl+F) while they have the focus (#385).
	if (CaptureAction == 255 && FSlateApplication::IsInitialized() && IsTextInput(FSlateApplication::Get().GetKeyboardFocusedWidget()))
	{
		return FReply::Unhandled();
	}
	// F-42: rebinding takes the next key; otherwise the player's shortcuts come first.
	if (FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr)
	{
		if (CaptureAction != 255)
		{
			if (Event.GetKey().IsModifierKey())
			{
				return FReply::Handled();
			}
			const uint8 Action = CaptureAction;
			CaptureAction = 255;
			if (Event.GetKey() != EKeys::Escape)
			{
				SettingsNote = Ux->Bind(Action, Event.GetKey().GetFName().ToString(), FKodUxRegistry::ModsOf(Event))
					? FText::Format(LOCTEXT("UxBound", "{0}: {1}"), FKodUxRegistry::ActionName(Action),
						FKodUxRegistry::ChordText(Event.GetKey().GetFName().ToString(), FKodUxRegistry::ModsOf(Event)))
					: Ux->GetMessage();
			}
			Rebuild();
			return FReply::Handled();
		}
		const int32 Action = Ux->ActionFor(Event);
		if (Action >= 0)
		{
			RunAction(static_cast<uint8>(Action));
			return FReply::Handled();
		}
	}
	return SCompoundWidget::OnPreviewKeyDown(Geometry, Event);
}

FReply SKodAtlasPanel::OnKeyDown(const FGeometry& Geometry, const FKeyEvent& Event)
{
	// #389: a key a text field leaves unhandled bubbles here; "close" still works while typing.
	if (FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr)
	{
		if (Ux->ActionFor(Event) == FKodUxRegistry::Close)
		{
			RunAction(FKodUxRegistry::Close);
			return FReply::Handled();
		}
	}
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

TSharedRef<SWidget> SKodAtlasPanel::MakeButton(const FText& Label, TFunction<void()> OnClick, bool bActive, bool bEnabled, const FText& Tip) const
{
	return SNew(SBorder).ToolTipText(Tip).BorderImage(KodStyle::White()).BorderBackgroundColor(bActive ? KodStyle::Brass : KodStyle::BrassDim).Padding(1.f)
	[
		SNew(SButton)
		.IsEnabled(bEnabled)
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

TSharedRef<SWidget> SKodAtlasPanel::Row(const FText& Label, const FText& Value, bool bWarn, bool bWrapLabel) const
{
	const TSharedRef<STextBlock> LabelText = SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)
		.AutoWrapText(bWrapLabel);
	const TSharedRef<SHorizontalBox> Box = SNew(SHorizontalBox);
	if (bWrapLabel)
	{
		Box->AddSlot().FillWidth(1.f).Padding(2.f, 3.f)[LabelText];
	}
	else
	{
		Box->AddSlot().AutoWidth().Padding(2.f, 3.f)[LabelText];
	}
	Box->AddSlot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
	[
		SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
		.AutoWrapText(true).Justification(ETextJustify::Right)
	];
	return Box;
}

namespace
{
/** "BIP pro Kopf 1950" or, before the first published year, the reason there is no value. */
FText EconomyViewText(const FKodAtlasViewModel& VM)
{
	const int32 DataYear = VM.GetEconomyDataYear();
	return DataYear == INDEX_NONE
		? LOCTEXT("EconomyNoYear", "BIP pro Kopf: kein Wert bis zu diesem Jahr")
		: FText::Format(LOCTEXT("EconomyYear", "BIP pro Kopf {0}"), FText::AsNumber(DataYear, &FNumberFormattingOptions::DefaultNoGrouping()));
}
}

namespace
{
/** Countries with a value in the active country mode (economy: data year; culture: languages). */
int32 CountriesWithValue(const FKodAtlasViewModel& VM)
{
	const int32 DataYear = VM.GetEconomyDataYear();
	int32 Count = 0;
	for (int32 Index = 1; const FKodAtlasCountry* C = VM.GetCountry(Index); ++Index)
	{
		Count += VM.GetMapMode() == EKodAtlasMapMode::Culture ? (C->LanguageFamilies.Num() > 0) : C->GdpPerCapita.Contains(DataYear);
	}
	return Count;
}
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
	// The dataset row names the source of the active map mode (#94): GEBCO is source "J",
	// Köppen-Geiger "K"; the political modes use the atlas source.
	const TCHAR* ModeSourceId = VM.GetMapMode() == EKodAtlasMapMode::Terrain ? TEXT("J")
		: VM.GetMapMode() == EKodAtlasMapMode::Climate ? TEXT("K")
		: VM.GetMapMode() == EKodAtlasMapMode::Economy ? TEXT("M")
		: VM.GetMapMode() == EKodAtlasMapMode::Culture ? TEXT("N")
		: VM.GetMapMode() == EKodAtlasMapMode::Admin || VM.GetMapMode() == EKodAtlasMapMode::States ? TEXT("I") : nullptr;
	const FKodAtlasSource* Src = ModeSourceId
		? VM.GetSources().FindByPredicate([ModeSourceId](const FKodAtlasSource& S) { return S.Id == ModeSourceId; })
		: nullptr;
	if (!Src && VM.GetSources().Num())
	{
		Src = &VM.GetSources()[0];
	}
	return {
		FText::FromString(FKodAtlasViewModel::YearLabel(VM.GetYear())),
		Src ? FText::FromString(FString::Printf(TEXT("%s %s"), *Src->Name, *Src->Version)) : LOCTEXT("NoSource", "–"),
		VM.GetMapMode() == EKodAtlasMapMode::Terrain ? LOCTEXT("TerrainMode", "Gelände (GEBCO)")
			: VM.GetMapMode() == EKodAtlasMapMode::Climate ? LOCTEXT("ClimateMode", "Klima heute (1991–2020)")
			: VM.GetMapMode() == EKodAtlasMapMode::Economy ? EconomyViewText(VM)
			: VM.GetMapMode() == EKodAtlasMapMode::Culture ? LOCTEXT("CultureMode", "Sprachfamilien heute (Glottolog)")
			: VM.GetMapMode() == EKodAtlasMapMode::Admin ? LOCTEXT("AdminMode", "Provinzeditor (Verwaltungsgrenzen)")
			: VM.GetMapMode() == EKodAtlasMapMode::States ? LOCTEXT("StatesMode", "Staaten (Spielstand)")
			: (VM.GetMapMode() == EKodAtlasMapMode::LandAndSea ? LOCTEXT("LandSeaMode", "Land und Meer")
				: (VM.GetLayer() == EKodAtlasLayer::DeFacto ? LOCTEXT("DeFacto", "Herrschaft (de facto)") : LOCTEXT("DeJure", "Anspruch (de jure)"))),
		Coverage,
		VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetPolityRegistry()
			? FText::Format(LOCTEXT("StateCounts", "{0} Staaten im Spielstand"), FText::AsNumber(VM.GetPolityRegistry()->GetPolities().FilterByPredicate([](const FKodPolityInfo& P) { return P.Status != 2; }).Num()))
		: VM.GetMapMode() == EKodAtlasMapMode::Admin && VM.GetGeoEditor()
			? FText::Format(LOCTEXT("UnitCounts", "{0} Verwaltungseinheiten"), FText::AsNumber(VM.GetGeoEditor()->GetUnits().Num()))
		: VM.GetMapMode() == EKodAtlasMapMode::Terrain
			? LOCTEXT("TerrainContents", "Geländehöhen und Meerestiefen")
		: VM.GetMapMode() == EKodAtlasMapMode::Climate
			? LOCTEXT("ClimateContents", "Köppen-Geiger-Klimaklassen")
		: VM.GetMapMode() == EKodAtlasMapMode::Economy || VM.GetMapMode() == EKodAtlasMapMode::Culture
			? FText::Format(LOCTEXT("CountryCounts", "{0} heutige Staaten mit Wert"), CountriesWithValue(VM))
			: FText::Format(LOCTEXT("Counts", "{0} Staaten · {1} Zellen · {2} Überlappungen"), Y.Polities, Y.OwnedCells, Y.ConflictCells),
	};
}

TArray<FText> SKodAtlasPanel::GetSelectionTexts() const
{
	const FKodAtlasViewModel& VM = *ViewModel;
	if (!VM.HasSelectedPoint())
	{
		if (const FKodAtlasPolity* Selected = VM.FindPolity(VM.GetSelectedPolity()))
		{
			return {
				FText::Format(LOCTEXT("SelectedPolity", "Ausgewählt: {0}"), FText::FromString(Selected->Name)),
				FText::FromString(FString::Printf(TEXT("Quelle %s · %s · %s"), *Selected->Source, *Selected->Record, *Selected->License)),
			};
		}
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

void SKodAtlasPanel::SetMapView(double InZoom, const FVector2D& CenterUV)
{
	if (MapWidget.IsValid())
	{
		MapWidget->SetView(InZoom, CenterUV);
	}
}

void SKodAtlasPanel::Rebuild()
{
	if (MapWidget.IsValid())
	{
		MapWidget->InvalidateDetail();
	}
	if (!Side.IsValid() || !ViewModel.IsValid())
	{
		return;
	}
	FKodAtlasViewModel& VM = *ViewModel;
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto Step = [Weak](int32 Delta) { return [Weak, Delta]() { if (auto P = Weak.Pin()) P->StepYear(Delta); }; };
	Side->ClearChildren();
	if (ClockBar.IsValid())
	{
		ClockBar->SetContent(BuildClockBar());
	}

	// F-42: tutorial hint above every panel; command centre, notifications and settings replace the side panel.
	if (FKodUxRegistry* Ux = VM.GetUxRegistry())
	{
		if (Ux->IsValid() && Ux->View().Prefs.bTutorial && Ux->View().Step >= 0)
		{
			Side->AddSlot().AutoHeight()[BuildTutorialHint()];
		}
		if (bSearch)
		{
			// #386: a rebuild (month change, new notification) keeps the focus in the search field.
			const bool bTyping = SearchBox.IsValid() && (SearchBox->HasKeyboardFocus() || SearchBox->HasFocusedDescendants());
			Side->AddSlot().AutoHeight()[BuildSearchPanel()];
			if (bTyping && FSlateApplication::IsInitialized())
			{
				FSlateApplication::Get().SetKeyboardFocus(SearchBox, EFocusCause::SetDirectly);
			}
			return;
		}
		if (bNotes)
		{
			Side->AddSlot().AutoHeight()[BuildNotesPanel()];
			return;
		}
		if (bSettings)
		{
			Side->AddSlot().AutoHeight()[BuildSettingsPanel()];
			return;
		}
	}
	// F-38: the statistics panel replaces the side panel (mockup f38).
	if (bStats && VM.GetStatsRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildStatsPanel()];
		return;
	}

	// F-09: the dynasties panel replaces the side panel (mockup f09).
	if (bDynasty && VM.GetDynastyRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildDynastyPanel()];
		return;
	}

	// F-11: the parties and elections panel replaces the side panel (mockup f11).
	if (bElections && VM.GetElectionsRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildElectionsPanel()];
		return;
	}

	// F-28: the treaty panel replaces the side panel (mockup f28).
	if (bTreaty && VM.GetTreatyRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildTreatyPanel()];
		return;
	}

	// F-26: the research panel replaces the side panel (mockup f26).
	if (bResearch && VM.GetResearchRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildResearchPanel()];
		return;
	}

	// F-25: the environment panel replaces the side panel (mockup f25).
	if (bEnvironment && VM.GetEnvironmentRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildEnvironmentPanel()];
		return;
	}

	// F-24: the public opinion panel replaces the side panel (mockup f24).
	if (bOpinion && VM.GetOpinionRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildOpinionPanel()];
		return;
	}

	// F-23: the welfare state panel replaces the side panel (mockup f23).
	if (bWelfare && VM.GetWelfareRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildWelfarePanel()];
		return;
	}

	// F-20: the culture and religion panel replaces the side panel (mockup f20).
	if (bCulture && VM.GetCultureRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildCulturePanel()];
		return;
	}

	// F-13: the justice and security panel replaces the side panel (mockup f13).
	if (bJustice && VM.GetJusticeRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildJusticePanel()];
		return;
	}

	// F-39: the game control panel likewise replaces the side panel (mockup F-39), in every map mode.
	if (bGamePanel && VM.GetGameRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildGamePanel()];
		return;
	}

	// F-08: the character editor takes the whole side panel (mockup F-08), closed with X.
	if (bPersonEditor && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetPersonRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildPersonPanel()];
		return;
	}
	// F-21: the city building panel likewise replaces the side panel (mockup F-21).
	if (bSettlement && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetSettlementRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildSettlementPanel()];
		return;
	}
	if (bCurrency && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetCurrencyRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildCurrencyPanel()];
		return;
	}
	// F-22: the network panel likewise replaces the side panel (mockup F-22).
	if (bNetwork && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetNetworkRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildNetworkPanel()];
		return;
	}
	// F-27: the diplomacy panel likewise replaces the side panel (mockup F-27).
	if (bDiplomacy && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetDiplomacyRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildDiplomacyPanel()];
		return;
	}
	// F-35: the autonomous states panel likewise replaces the side panel (mockup F-35).
	if (bAiPanel && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetAiRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildAiPanel()];
		return;
	}
	// F-17: the firms panel likewise replaces the side panel (mockup F-17).
	if (bFirm && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetFirmRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildFirmPanel()];
		return;
	}
	// F-16: the market panel likewise replaces the side panel (mockup F-16).
	if (bMarket && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetMarketRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildMarketPanel()];
		return;
	}
	// F-19: the population panel likewise replaces the side panel (mockup F-19).
	if (bPopulation && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetPopulationRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildPopulationPanel()];
		return;
	}
	// F-15: the budget panel likewise replaces the side panel (mockup F-15).
	if (bBudget && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetBudgetRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildBudgetPanel()];
		return;
	}
	// F-10: the legislation panel likewise replaces the side panel (mockup F-10).
	if (bLegislation && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetLegislationRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildLegislationPanel()];
		return;
	}
	// F-12: the ministries panel likewise replaces the side panel (mockup F-12).
	if (bAdministration && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetAdministrationRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildAdministrationPanel()];
		return;
	}
	// F-07: the constitution panel likewise replaces the side panel (mockup F-07).
	if (bConstitution && VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetConstitutionRegistry() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildConstitutionPanel()];
		return;
	}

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

	// Search indexes only polities with actual atlas geometry in the selected year/layer.
	const TWeakPtr<SKodAtlasMap> WeakMap = MapWidget;
	TSharedRef<SVerticalBox> Search = SNew(SVerticalBox);
	Search->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)
	[
		SNew(SEditableTextBox)
		.HintText(LOCTEXT("SearchHint", "Staat im gewählten Jahr suchen …"))
		.Text_Lambda([this]() { return FText::FromString(SearchQuery); })
		.OnTextCommitted_Lambda([this](const FText& Text, ETextCommit::Type)
		{
			SearchQuery = Text.ToString().TrimStartAndEnd();
			Rebuild();
		})
	];
	if (!SearchQuery.IsEmpty())
	{
		const TArray<uint32> Matches = VM.SearchPolities(SearchQuery);
		if (Matches.IsEmpty())
		{
			const FText EmptyMessage = VM.GetMapMode() == EKodAtlasMapMode::Political
				? LOCTEXT("NoSearchResults", "Kein passender Staat in diesem Jahr und Kartenmodus.")
				: LOCTEXT("SearchPoliticalOnly", "Staatssuche ist im politischen Kartenmodus verfügbar.");
			Search->AddSlot().AutoHeight().Padding(2.f, 4.f)
			[
				SNew(STextBlock).Text(EmptyMessage)
				.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)
			];
		}
		for (uint32 Id : Matches)
		{
			const FKodAtlasPolity* Polity = VM.FindPolity(Id);
			if (!Polity) continue;
			const FString Name = Polity->Name;
			Search->AddSlot().AutoHeight().Padding(1.f, 1.f)
			[
				MakeButton(FText::FromString(Name), [Weak, WeakMap, Id]()
				{
					if (const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin())
					{
						FVector2D Center, Extent;
						if (P->SelectPolity(Id) && P->GetPolityBounds(Id, Center, Extent))
						{
							if (const TSharedPtr<SKodAtlasMap> Map = WeakMap.Pin()) Map->FocusRegion(Center, Extent);
						}
					}
				})
			];
		}
	}
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Search", "Staat suchen"), Search)];
	TSharedRef<SUniformGridPanel> Modes = SNew(SUniformGridPanel).SlotPadding(2.f);
	Modes->AddSlot(0, 0)[MakeButton(LOCTEXT("ModePolitical", "Politisch"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::Political); }, VM.GetMapMode() == EKodAtlasMapMode::Political)];
	Modes->AddSlot(1, 0)[MakeButton(LOCTEXT("ModeLandSea", "Land & Meer"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::LandAndSea); }, VM.GetMapMode() == EKodAtlasMapMode::LandAndSea)];
	if (VM.HasTerrainRaster())
	{
		Modes->AddSlot(2, 0)[MakeButton(LOCTEXT("ModeTerrain", "Gelände"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::Terrain); }, VM.GetMapMode() == EKodAtlasMapMode::Terrain)];
	}
	if (VM.HasClimateRaster())
	{
		Modes->AddSlot(0, 1)[MakeButton(LOCTEXT("ModeClimate", "Klima"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::Climate); }, VM.GetMapMode() == EKodAtlasMapMode::Climate)];
	}
	if (VM.HasEconomyData())
	{
		Modes->AddSlot(1, 1)[MakeButton(LOCTEXT("ModeEconomy", "Wirtschaft"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::Economy); }, VM.GetMapMode() == EKodAtlasMapMode::Economy)];
	}
	if (VM.HasLanguageData())
	{
		Modes->AddSlot(2, 1)[MakeButton(LOCTEXT("ModeCulture", "Sprachen"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::Culture); }, VM.GetMapMode() == EKodAtlasMapMode::Culture)];
	}
	if (VM.GetGeoEditor() && VM.GetGeoEditor()->IsValid())
	{
		Modes->AddSlot(0, 2)[MakeButton(LOCTEXT("ModeAdmin", "Provinzeditor"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::Admin); }, VM.GetMapMode() == EKodAtlasMapMode::Admin)];
	}
	if (VM.GetGeoEditor() && VM.GetPolityRegistry() && VM.GetPolityRegistry()->IsValid())
	{
		Modes->AddSlot(1, 2)[MakeButton(LOCTEXT("ModeStates", "Staaten"), [Weak]() { if (auto P = Weak.Pin()) P->SetMapMode(EKodAtlasMapMode::States); }, VM.GetMapMode() == EKodAtlasMapMode::States)];
	}
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("MapMode", "Kartenmodus"), Modes)];
	if (VM.GetMapMode() == EKodAtlasMapMode::Admin && VM.GetGeoEditor())
	{
		Side->AddSlot().AutoHeight()[BuildGeoEditor()];
	}
	if (VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetGeoEditor() && VM.GetPolityRegistry())
	{
		Side->AddSlot().AutoHeight()[BuildPolityPanel()];
		if (VM.GetSymbolRegistry() && VM.GetPolityRegistry()->Find(VM.GetPolityRegistry()->GetActive()))
		{
			Side->AddSlot().AutoHeight()[BuildSymbolPanel()];
		}
	}

	// Ebene.
	TSharedRef<SUniformGridPanel> Layers = SNew(SUniformGridPanel).SlotPadding(2.f);
	Layers->AddSlot(0, 0)[MakeButton(LOCTEXT("LayerDeFacto", "Herrschaft"), [Weak]() { if (auto P = Weak.Pin()) P->SetLayer(EKodAtlasLayer::DeFacto); }, VM.GetLayer() == EKodAtlasLayer::DeFacto)];
	Layers->AddSlot(1, 0)[MakeButton(LOCTEXT("LayerDeJure", "Anspruch"), [Weak]() { if (auto P = Weak.Pin()) P->SetLayer(EKodAtlasLayer::DeJure); }, VM.GetLayer() == EKodAtlasLayer::DeJure)];
	if (VM.GetMapMode() == EKodAtlasMapMode::Political)
	{
		Side->AddSlot().AutoHeight()[Section(LOCTEXT("Layer", "Ebene"), Layers)];
	}

	// Details.
	const TArray<FText> D = GetDetailTexts();
	const bool bWarn = VM.GetYearInfo().Coverage != EKodAtlasCoverage::Covered;
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Details", "Details"),
		SNew(SVerticalBox)
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("RefYear", "Referenzjahr"), D[0])]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Dataset", "Datensatz"), D[1])]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("View", "Ansicht"), D[2])]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Coverage", "Abdeckung"), D[3], bWarn)]
		+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("Content", "Inhalt"), D[4])])];

	// The legend follows the active map mode and its displayed values.
	auto LegendRow = [](const FText& Label, FColor Color)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 3.f)
			[
				SNew(SBox).WidthOverride(18.f).HeightOverride(10.f)
				[
					SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(FSlateColor(FLinearColor::FromSRGBColor(KodColorModes::Adapt(Color, KodColorModes::Current)))).Padding(0.f)
				]
			]
			+ SHorizontalBox::Slot().FillWidth(1.f).Padding(5.f, 2.f)
			[
				SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::Text)
			];
	};
	using namespace KodAtlasColors;
	const EKodAtlasMapMode Mode = VM.GetMapMode();
	TSharedRef<SVerticalBox> Legend = SNew(SVerticalBox);
	if (Mode != EKodAtlasMapMode::Terrain)
	{
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("LegendOpenSea", "Meer"), Sea)];
		if (Mode != EKodAtlasMapMode::States && Mode != EKodAtlasMapMode::Admin)
		{
			Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("LegendCoastalWater", "Küstengewässer"), CoastalWater)];
		}
	}
	if (Mode == EKodAtlasMapMode::Political || Mode == EKodAtlasMapMode::LandAndSea)
	{
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("LegendLandCoast", "Küstenlinie"), Coast)];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("LegendNeutral", "Land ohne erfassten Staat"), NeutralLand)];
	}
	if (Mode == EKodAtlasMapMode::Political)
	{
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("LegendBorder", "Staatsgrenze"), PoliticalBorder)];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("LegendSelected", "Auswahl / Hervorhebung"), Selection)];
	}
	else if (Mode == EKodAtlasMapMode::LandAndSea)
	{
		Legend->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("NoElevationData", "Keine Geländehöhen in dieser Version."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	else if (Mode == EKodAtlasMapMode::Climate)
	{
		// Main Köppen groups with a representative class colour; hover names the exact class.
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("ClimateA", "A · tropisch"), FKodAtlasViewModel::ClimateColor(3))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("ClimateB", "B · trocken"), FKodAtlasViewModel::ClimateColor(4))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("ClimateC", "C · gemäßigt"), FKodAtlasViewModel::ClimateColor(15))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("ClimateD", "D · kalt"), FKodAtlasViewModel::ClimateColor(26))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("ClimateE", "E · polar"), FKodAtlasViewModel::ClimateColor(29))];
		Legend->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("ClimateNote", "Heutiges Klima (1991–2020), keine historische Rekonstruktion. Hover zeigt die Köppen-Geiger-Klasse."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	else if (Mode == EKodAtlasMapMode::Economy)
	{
		const FText Labels[] = {LOCTEXT("Gdp0", "unter 1.000 $"), LOCTEXT("Gdp1", "1.000 bis 3.000 $"), LOCTEXT("Gdp2", "3.000 bis 10.000 $"),
			LOCTEXT("Gdp3", "10.000 bis 30.000 $"), LOCTEXT("Gdp4", "ab 30.000 $")};
		for (int32 Class = 0; Class < 5; ++Class)
		{
			Legend->AddSlot().AutoHeight()[LegendRow(Labels[Class], FKodAtlasViewModel::GdpClassColor(Class))];
		}
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("GdpNoData", "kein Wert für dieses Jahr"), NoData)];
		Legend->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("EconomyNote", "BIP pro Kopf in internationalen Dollar von 2011 (Maddison Project Database 2023). Heutige Staatsgrenzen, keine historischen Staaten. Gezeigt wird das letzte veröffentlichte Jahr bis zum gewählten Jahr."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	else if (Mode == EKodAtlasMapMode::States && VM.GetPolityRegistry())
	{
		for (const FKodPolityInfo& P : VM.GetPolityRegistry()->GetPolities())
		{
			if (P.Status == 2) continue;
			Legend->AddSlot().AutoHeight()[LegendRow(FText::Format(LOCTEXT("StateLegend", "{0} ({1})"), FText::FromString(P.Name), FKodPolityRegistry::StatusName(P.Status)),
				KodAtlasColors::State(P.Color))];
		}
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("StateNoPolity", "Provinz ohne Staat"), ProvinceWithoutState)];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("StateNoProvince", "Land ohne Provinz"), NeutralLand)];
		Legend->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("StatesNote", "Staaten des Spielstands auf den Provinzen des Provinzeditors. Klick wählt Provinz und Staat. Besitz und Anerkennung sind getrennt."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	else if (Mode == EKodAtlasMapMode::Admin)
	{
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("AdminUnknown", "Landzelle, Status unbekannt"), NeutralLand)];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("AdminSelectedTint", "Farbton der Auswahl"), Selection)];
		Legend->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("AdminNote", "Farbton je Provinz, Helligkeit je Bezirk/Gemeinde, dunkle Linie = Einheitsgrenze. Klick wählt Zellen (1° × 1°). Bevölkerung und Bestände sind noch 0: keine Datenquelle."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	else if (Mode == EKodAtlasMapMode::Culture)
	{
		for (const TPair<FString, int32>& F : VM.GetLeadingFamilies())
		{
			Legend->AddSlot().AutoHeight()[LegendRow(FText::Format(LOCTEXT("FamilyLeadCount", "{0} ({1} {1}|plural(one=Staat,other=Staaten))"), FText::FromString(F.Key), FText::AsNumber(F.Value)),
				VM.FamilyColor(F.Key))];
		}
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("FamilyNoData", "keine Sprachen zugeordnet"), NoData)];
		Legend->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("CultureNote", "Farbe = Sprachfamilie mit den meisten Sprachen im heutigen Staat laut Glottolog. Gezählt werden Sprachen, nicht Sprecher; keine historische Verbreitung. Dunklere Linien markieren Staatsgrenzen. Hover nennt die drei größten Familien."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	else
	{
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("TerrainDeep", "Tiefsee (< −2.000 m)"), FKodAtlasViewModel::TerrainColor(-2000))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("TerrainCoast", "Küste / Tiefland (−200 bis 250 m)"), FKodAtlasViewModel::TerrainColor(0))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("TerrainHighland", "Hochland (900 bis 1.800 m)"), FKodAtlasViewModel::TerrainColor(1800))];
		Legend->AddSlot().AutoHeight()[LegendRow(LOCTEXT("TerrainMountains", "Gebirge (> 3.200 m)"), FKodAtlasViewModel::TerrainColor(5000))];
	}
	Side->AddSlot().AutoHeight()[Section(LOCTEXT("Legend", "Legende"), Legend)];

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
		const FText Year = FText::FromString(FKodAtlasViewModel::YearLabel(VM.GetYear()));
		if (VM.GetMapMode() == EKodAtlasMapMode::LandAndSea)
		{
			const FKodAtlasSource* PhysicalSource = VM.GetSources().FindByPredicate([](const FKodAtlasSource& Source) { return Source.Id == TEXT("I"); });
			const FText Source = PhysicalSource ? FText::FromString(FString::Printf(TEXT("%s %s"), *PhysicalSource->Name, *PhysicalSource->Version)) : LOCTEXT("PhysicalSourceUnknown", "Küstenbasis");
			StatusLine->SetText(FText::Format(LOCTEXT("StatusLandSea", "LAND & MEER · {0} · {1}"), Year, Source));
		}
		else if (VM.GetMapMode() == EKodAtlasMapMode::Terrain)
		{
			const FKodAtlasSource* TerrainSource = VM.GetSources().FindByPredicate([](const FKodAtlasSource& Source) { return Source.Id == TEXT("J"); });
			const FText Source = TerrainSource ? FText::FromString(FString::Printf(TEXT("%s %s"), *TerrainSource->Name, *TerrainSource->Version)) : LOCTEXT("TerrainSourceUnknown", "Höhenmodell");
			StatusLine->SetText(FText::Format(LOCTEXT("StatusTerrain", "GELÄNDE · {0}"), Source));
		}
		else if (VM.GetMapMode() == EKodAtlasMapMode::Climate)
		{
			StatusLine->SetText(LOCTEXT("StatusClimate", "KLIMA HEUTE (1991–2020) · Köppen-Geiger, Beck et al. 2023 · CC BY 4.0"));
		}
		else if (VM.GetMapMode() == EKodAtlasMapMode::Economy)
		{
			StatusLine->SetText(FText::Format(LOCTEXT("StatusEconomy", "WIRTSCHAFT · {0} · heutige Staaten · Maddison Project Database 2023 · CC BY 4.0"), EconomyViewText(VM)));
		}
		else if (VM.GetMapMode() == EKodAtlasMapMode::States && VM.GetPolityRegistry())
		{
			const TArray<FKodPolityInfo>& All = VM.GetPolityRegistry()->GetPolities();
			const int32 Active = All.FilterByPredicate([](const FKodPolityInfo& P) { return P.Status != 2; }).Num();
			StatusLine->SetText(FText::Format(LOCTEXT("StatusStates", "STAATEN · {0} {0}|plural(one=aktiver Staat,other=aktive Staaten) · {1} {1}|plural(one=Provinz,other=Provinzen)"),
				Active, VM.ProvinceIds().Num()));
		}
		else if (VM.GetMapMode() == EKodAtlasMapMode::Admin && VM.GetGeoEditor())
		{
			const FKodGeoEditor& Geo = *VM.GetGeoEditor();
			StatusLine->SetText(FText::Format(LOCTEXT("StatusAdmin", "PROVINZEDITOR · {0} Einheiten · {1} Landzellen ohne Zuordnung · {2}"),
				FText::AsNumber(Geo.GetUnits().Num()), FText::AsNumber(Geo.GetUnknownLandCells()),
				Geo.IsSandbox() ? LOCTEXT("StatusSandbox", "Sandbox") : LOCTEXT("StatusRealism", "Realismus")));
		}
		else if (VM.GetMapMode() == EKodAtlasMapMode::Culture)
		{
			StatusLine->SetText(LOCTEXT("StatusCulture", "SPRACHFAMILIEN HEUTE · nach Anzahl der Sprachen je Staat · Glottolog 5.4 · CC BY 4.0"));
		}
		else
		{
			const FText Layer = VM.GetLayer() == EKodAtlasLayer::DeFacto ? LOCTEXT("SDeFacto", "HERRSCHAFT") : LOCTEXT("SDeJure", "ANSPRUCH");
			StatusLine->SetText(FText::Format(LOCTEXT("StatusPolitical", "POLITISCHE KARTE · {0} · {1} · {2}"), Layer, Year, D[1]));
		}
	}
}

TSharedRef<SWidget> SKodAtlasPanel::BuildGeoEditor() const
{
	FKodGeoEditor& Geo = *ViewModel->GetGeoEditor();
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	// Commands go through the weak view model so a destroyed editor is never touched.
	auto Do = [Weak](TFunction<void(FKodGeoEditor&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) { if (FKodGeoEditor* G = P->GetGeoEditor()) Body(*G); } };
	};
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	const FString Name = GeoName;
	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);

	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	Tabs->AddSlot(0, 0)[MakeButton(LOCTEXT("GeoTabBorders", "Grenzen"), Do([](FKodGeoEditor& G) { G.SetTab(EKodGeoTab::Borders); }), Geo.GetTab() == EKodGeoTab::Borders)];
	Tabs->AddSlot(1, 0)[MakeButton(LOCTEXT("GeoTabAdmin", "Verwaltung"), Do([](FKodGeoEditor& G) { G.SetTab(EKodGeoTab::Administration); }), Geo.GetTab() == EKodGeoTab::Administration)];
	Tabs->AddSlot(2, 0)[MakeButton(LOCTEXT("GeoTabResources", "Ressourcen"), Do([](FKodGeoEditor& G) { G.SetTab(EKodGeoTab::Resources); }), Geo.GetTab() == EKodGeoTab::Resources)];
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)[Tabs];

	// Details (mockup F-04): unit, selected cells, owner, area, edit mode.
	const FKodGeoUnit* Active = Geo.FindUnit(Geo.GetActiveUnit());
	TArray<FString> OwnerNames;
	for (const uint32 Owner : Geo.SelectionOwners())
	{
		const FKodGeoUnit* U = Geo.FindUnit(Owner);
		OwnerNames.Add(U ? U->Name : LOCTEXT("GeoOwnerUnknown", "unbekannt").ToString());
	}
	const TCHAR* LevelNames[] = {TEXT(""), TEXT("Provinz"), TEXT("Bezirk"), TEXT("Gemeinde")};
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("GeoActive", "Einheit"), Active
		? FText::FromString(FString::Printf(TEXT("%s (%s)"), *Active->Name, LevelNames[FMath::Clamp<int32>(Active->Level, 0, 3)])) : LOCTEXT("GeoNoActive", "keine gewählt"))];
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("GeoCells", "Zellen"), FText::Format(LOCTEXT("GeoCellsValue", "{0} ausgewählt"), FText::AsNumber(Geo.GetSelection().Num())))];
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("GeoOwner", "Eigentümer"), OwnerNames.IsEmpty() ? LOCTEXT("GeoOwnerNone", "–") : FText::FromString(FString::Join(OwnerNames, TEXT(", "))))];
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("GeoArea", "Fläche"), FText::Format(LOCTEXT("GeoAreaValue", "{0} km²"), FText::AsNumber(FMath::RoundToInt64(Geo.SelectionAreaKm2()))))];
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("GeoMode", "Bearbeitungsmodus"), Geo.IsSandbox() ? LOCTEXT("GeoSandbox", "Sandbox") : LOCTEXT("GeoRealism", "Realismus"))];
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("GeoUnknown", "Ohne Zuordnung"), FText::Format(LOCTEXT("GeoUnknownValue", "{0} Landzellen"), FText::AsNumber(Geo.GetUnknownLandCells())), Geo.GetErrors() > 0)];

	// Name input shared by create, rename, split and deposit kind.
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 4.f)
	[
		SNew(SEditableTextBox)
		.HintText(LOCTEXT("GeoNameHint", "Name (neue Einheit, Teilen, Umbenennen, Vorkommen) …"))
		.Text(FText::FromString(Name))
		.OnTextChanged_Lambda([Self](const FText& Text) { Self->GeoName = Text.ToString(); })
	];

	TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
	switch (Geo.GetTab())
	{
	case EKodGeoTab::Borders:
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("GeoDraw", "Zeichnen"), Do([](FKodGeoEditor& G) { G.AssignSelection(); }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("GeoSplit", "Teilen"), Do([Self](FKodGeoEditor& G) { G.SplitActive(Self->GeoName.TrimStartAndEnd()); }))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("GeoMerge", "Vereinen"), Do([](FKodGeoEditor& G) { G.MergeSelectionOwnerIntoActive(); }))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("GeoUndo", "Rückgängig"), Do([](FKodGeoEditor& G) { G.Undo(); }))];
		Actions->AddSlot(0, 2)[MakeButton(LOCTEXT("GeoClearOwner", "Zuordnung entfernen"), Do([](FKodGeoEditor& G) { G.ClearSelectionOwner(); }))];
		Actions->AddSlot(1, 2)[MakeButton(LOCTEXT("GeoClearSel", "Auswahl leeren"), Do([](FKodGeoEditor& G) { G.ClearSelection(); }))];
		break;
	case EKodGeoTab::Administration:
	{
		const uint32 ActiveId = Geo.GetActiveUnit();
		const uint8 ActiveLevel = Active ? Active->Level : 0;
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("GeoNewProvince", "Neue Provinz"), Do([Self](FKodGeoEditor& G) { G.CreateUnit(1, Self->GeoName.TrimStartAndEnd(), 0); }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("GeoNewChild", "Neue Untereinheit"), Do([Self, ActiveId, ActiveLevel](FKodGeoEditor& G) { G.CreateUnit(ActiveLevel + 1, Self->GeoName.TrimStartAndEnd(), ActiveId); }))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("GeoRename", "Umbenennen"), Do([Self](FKodGeoEditor& G) { G.RenameActive(Self->GeoName.TrimStartAndEnd()); }))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("GeoUndo2", "Rückgängig"), Do([](FKodGeoEditor& G) { G.Undo(); }))];
		break;
	}
	case EKodGeoTab::Resources:
		if (Geo.IsSandbox())
		{
			const FText Terrains[] = {LOCTEXT("TPlains", "Ebene"), LOCTEXT("THills", "Hügel"), LOCTEXT("TMountains", "Gebirge"), LOCTEXT("TForest", "Wald"),
				LOCTEXT("TDesert", "Wüste"), LOCTEXT("TWetland", "Sumpf"), LOCTEXT("TTundra", "Tundra")};
			for (uint8 T = 1; T <= 7; ++T)
			{
				Actions->AddSlot((T - 1) % 3, (T - 1) / 3)[MakeButton(Terrains[T - 1], Do([T](FKodGeoEditor& G) { G.SetSelectionTerrain(T); }))];
			}
			Actions->AddSlot(1, 2)[MakeButton(LOCTEXT("GeoDeposit", "Vorkommen +100"), Do([Self](FKodGeoEditor& G) { G.AddDepositToSelection(Self->GeoName.TrimStartAndEnd(), 100); }))];
			Actions->AddSlot(2, 2)[MakeButton(LOCTEXT("GeoUndo3", "Rückgängig"), Do([](FKodGeoEditor& G) { G.Undo(); }))];
		}
		else
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
				.Text(LOCTEXT("GeoSandboxOnly", "Gelände und Ressourcen sind nur im Sandbox-Modus bearbeitbar."))
				.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
		}
		break;
	}
	Box->AddSlot().AutoHeight()[Actions];
	if (Geo.GetTab() == EKodGeoTab::Borders)
	{
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 0.f)
		[
			MakeButton(LOCTEXT("GeoApply", "Änderung übernehmen"), Do([](FKodGeoEditor& G) { G.AssignSelection(); }), true)
		];
	}
	if (!Geo.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[SNew(STextBlock).Text(Geo.GetMessage()).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::Warning).AutoWrapText(true)];
	}

	// Units (click = make active); indentation by level.
	TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
	TFunction<void(uint32, int32)> AddUnits;
	AddUnits = [&](uint32 Parent, int32 Depth)
	{
		for (const FKodGeoUnit& U : Geo.GetUnits())
		{
			if (U.Parent != Parent) continue;
			const uint32 Id = U.Id;
			List->AddSlot().AutoHeight().Padding(8.f * Depth, 1.f, 0.f, 1.f)
			[
				MakeButton(FText::Format(LOCTEXT("GeoUnitRow", "{0} · {1} Zellen · {2} Einw."), FText::FromString(U.Name), FText::AsNumber(U.Cells), FText::AsNumber(U.Population)),
					Do([Id](FKodGeoEditor& G) { G.SetActiveUnit(Id); }), Id == Geo.GetActiveUnit())
			];
			AddUnits(Id, Depth + 1);
		}
	};
	AddUnits(0, 0);
	if (Geo.GetUnits().IsEmpty())
	{
		List->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("GeoNoUnits", "Noch keine Einheiten. Unter „Verwaltung“ eine Provinz anlegen, dann Zellen auf der Karte wählen und „Änderung übernehmen“."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 0.f)[List];
	return Section(LOCTEXT("GeoEditor", "Provinzeditor"), Box);
}

TSharedRef<SWidget> SKodAtlasPanel::BuildPolityPanel() const
{
	FKodAtlasViewModel& VM = *ViewModel;
	FKodPolityRegistry& Reg = *VM.GetPolityRegistry();
	const FKodGeoEditor& Geo = *VM.GetGeoEditor();
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	// Commands register all F-04 provinces first (idempotent) so new provinces are valid territory.
	auto Do = [Weak](TFunction<void(FKodAtlasViewModel&, FKodPolityRegistry&, uint32)> Body)
	{
		return [Weak, Body]()
		{
			if (auto P = Weak.Pin())
			{
				if (FKodPolityRegistry* R = P->GetPolityRegistry())
				{
					R->RegisterTerritories(P->ProvinceIds());
					const uint32 Province = P->GetGeoEditor() ? P->ProvinceOf(P->GetGeoEditor()->GetActiveUnit()) : 0;
					Body(*P, *R, Province);
				}
			}
		};
	};
	const FKodPolityInfo* Active = Reg.Find(Reg.GetActive());
	const uint32 Province = VM.ProvinceOf(Geo.GetActiveUnit());
	const FKodGeoUnit* ProvinceUnit = Geo.FindUnit(Province);
	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);

	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	Tabs->AddSlot(0, 0)[MakeButton(LOCTEXT("PTabOverview", "Übersicht"), [Weak]() { if (auto P = Weak.Pin()) P->GetPolityRegistry()->SetTab(EKodPolityTab::Overview); }, Reg.GetTab() == EKodPolityTab::Overview)];
	Tabs->AddSlot(1, 0)[MakeButton(LOCTEXT("PTabIdentity", "Identität"), [Weak]() { if (auto P = Weak.Pin()) P->GetPolityRegistry()->SetTab(EKodPolityTab::Identity); }, Reg.GetTab() == EKodPolityTab::Identity)];
	Tabs->AddSlot(2, 0)[MakeButton(LOCTEXT("PTabTerritory", "Territorium"), [Weak]() { if (auto P = Weak.Pin()) P->GetPolityRegistry()->SetTab(EKodPolityTab::Territory); }, Reg.GetTab() == EKodPolityTab::Territory)];
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)[Tabs];

	// Details (mockup F-05): Staatsname, Staatsform, Hauptstadt, Amtssprache, Status.
	auto ProvinceName = [&Geo](uint32 Id) { const FKodGeoUnit* U = Geo.FindUnit(Id); return U ? FText::FromString(U->Name) : LOCTEXT("PNone", "–"); };
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("PName", "Staatsname"), Active ? FText::FromString(Active->Name) : LOCTEXT("PNoActive", "kein Staat gewählt"))];
	if (Active)
	{
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PForm", "Staatsform"), FKodPolityRegistry::FormName(Active->Form))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PCapital", "Hauptstadt"), ProvinceName(Active->Capital))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PLanguage", "Amtssprache"), Active->Languages.IsEmpty() ? LOCTEXT("PNoLang", "–") : FText::FromString(FString::Join(Active->Languages, TEXT(", "))))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PStatus", "Status"), FKodPolityRegistry::StatusName(Active->Status), Active->Status != 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PTerritory", "Provinzen"), FText::AsNumber(Active->Territory.Num()))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PFinance", "Vermögen / Schulden"), FText::Format(LOCTEXT("PFinanceValue", "{0} / {1}"), FText::AsNumber(Active->Assets), FText::AsNumber(Active->Debts)))];
	}
	Box->AddSlot().AutoHeight()[Row(LOCTEXT("PProvince", "Gewählte Provinz"), ProvinceUnit
		? FText::Format(LOCTEXT("PProvinceValue", "{0} ({1})"), FText::FromString(ProvinceUnit->Name),
			Reg.OwnerOf(Province) ? FText::FromString(Reg.Find(Reg.OwnerOf(Province))->Name) : LOCTEXT("PProvinceFree", "frei"))
		: LOCTEXT("PProvinceNone", "Provinz auf der Karte anklicken"))];

	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[
		SNew(SEditableTextBox).HintText(LOCTEXT("PNameHint", "Staatsname …")).Text(FText::FromString(PolityName))
		.OnTextChanged_Lambda([Self](const FText& T) { Self->PolityName = T.ToString(); })
	];
	TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
	const uint8 Form = Active ? Active->Form : 1;
	const uint32 Color = Active ? Active->Color : 0x3366AA;
	const uint8 Citizenship = Active ? Active->Citizenship : 2;
	switch (Reg.GetTab())
	{
	case EKodPolityTab::Overview:
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("PRename", "Staat umbenennen"), Do([Self](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.RenameActive(Self->PolityName.TrimStartAndEnd()); }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("PManage", "Gebiet verwalten"), [Weak]() { if (auto P = Weak.Pin()) P->GetPolityRegistry()->SetTab(EKodPolityTab::Territory); })];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("PFound", "Staat gründen"), Do([Self](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32 Prov)
		{
			// Founding on the selected free province; without a province the state is founded in exile.
			const uint32 Hue = (static_cast<uint32>(R.GetPolities().Num()) * 67u + 20u) & 0xFF;
			const FColor C = FLinearColor::MakeFromHSV8(static_cast<uint8>(Hue), 150, 200).ToFColor(true);
			R.Found(Self->PolityName.TrimStartAndEnd(), 1, (C.R << 16) | (C.G << 8) | C.B, Prov ? TArray<uint32>{Prov} : TArray<uint32>{});
		}))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("PDissolve", "Staat auflösen"), Do([](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.DissolveActive(); }))];
		if (VM.GetPersonRegistry() && Active)
		{
			Actions->AddSlot(0, 2)[MakeButton(LOCTEXT("POpenPersons", "Charaktereditor"), [Self]() { Self->SetPersonEditorOpen(true); })];
		}
		if (VM.GetConstitutionRegistry() && Active)
		{
			Actions->AddSlot(1, 2)[MakeButton(LOCTEXT("POpenConstitution", "Verfassung"), [Self]() { Self->SetConstitutionOpen(true); })];
		}
		if (VM.GetAdministrationRegistry() && Active)
		{
			Actions->AddSlot(0, 3)[MakeButton(LOCTEXT("POpenAdministration", "Ministerien"), [Self]() { Self->SetAdministrationOpen(true); })];
		}
		if (VM.GetLegislationRegistry() && Active)
		{
			Actions->AddSlot(1, 3)[MakeButton(LOCTEXT("POpenLegislation", "Gesetzgebung"), [Self]() { Self->SetLegislationOpen(true); })];
		}
		if (VM.GetBudgetRegistry() && Active)
		{
			Actions->AddSlot(0, 4)[MakeButton(LOCTEXT("POpenBudget", "Staatshaushalt"), [Self]() { Self->SetBudgetOpen(true); })];
		}
		if (VM.GetPopulationRegistry() && Active)
		{
			Actions->AddSlot(1, 4)[MakeButton(LOCTEXT("POpenPopulation", "Bevölkerung"), [Self]() { Self->SetPopulationOpen(true); })];
		}
		if (VM.GetMarketRegistry() && Active)
		{
			Actions->AddSlot(0, 5)[MakeButton(LOCTEXT("POpenMarket", "Waren & Märkte"), [Self]() { Self->SetMarketOpen(true); })];
		}
		if (VM.GetSettlementRegistry() && Active)
		{
			Actions->AddSlot(1, 5)[MakeButton(LOCTEXT("POpenSettlement", "Städtebau"), [Self]() { Self->SetSettlementOpen(true); })];
		}
		if (VM.GetFirmRegistry() && Active)
		{
			Actions->AddSlot(0, 6)[MakeButton(LOCTEXT("POpenFirm", "Unternehmen"), [Self]() { Self->SetFirmOpen(true); })];
		}
		if (VM.GetCurrencyRegistry() && Active)
		{
			Actions->AddSlot(1, 6)[MakeButton(LOCTEXT("POpenCurrency", "Währung"), [Self]() { Self->SetCurrencyOpen(true); })];
		}
		if (VM.GetNetworkRegistry() && Active)
		{
			Actions->AddSlot(0, 7)[MakeButton(LOCTEXT("POpenNetwork", "Infrastruktur"), [Self]() { Self->SetNetworkOpen(true); })];
		}
		if (VM.GetDiplomacyRegistry() && Active)
		{
			Actions->AddSlot(1, 7)[MakeButton(LOCTEXT("POpenDiplomacy", "Diplomatie"), [Self]() { Self->SetDiplomacyOpen(true); })];
		}
		if (VM.GetAiRegistry())
		{
			Actions->AddSlot(0, 8)[MakeButton(LOCTEXT("POpenAi", "Autonome Staaten"), [Self]() { Self->SetAiOpen(true); })];
		}
		if (VM.GetDynastyRegistry())
		{
			Actions->AddSlot(1, 8)[MakeButton(LOCTEXT("POpenDynasty", "Dynastien"), [Self]() { Self->SetDynastyOpen(true); })];
		}
		if (VM.GetElectionsRegistry())
		{
			Actions->AddSlot(0, 9)[MakeButton(LOCTEXT("POpenElections", "Parteien & Wahlen"), [Self]() { Self->SetElectionsOpen(true); })];
		}
		if (VM.GetJusticeRegistry())
		{
			Actions->AddSlot(1, 9)[MakeButton(LOCTEXT("POpenJustice", "Justiz & Sicherheit"), [Self]() { Self->SetJusticeOpen(true); })];
		}
		if (VM.GetCultureRegistry())
		{
			Actions->AddSlot(0, 10)[MakeButton(LOCTEXT("POpenCulture", "Kultur & Religion"), [Self]() { Self->SetCultureOpen(true); })];
		}
		if (VM.GetWelfareRegistry())
		{
			Actions->AddSlot(1, 10)[MakeButton(LOCTEXT("POpenWelfare", "Sozialstaat"), [Self]() { Self->SetWelfareOpen(true); })];
		}
		if (VM.GetOpinionRegistry())
		{
			Actions->AddSlot(0, 11)[MakeButton(LOCTEXT("POpenOpinion", "Öffentliche Meinung"), [Self]() { Self->SetOpinionOpen(true); })];
		}
		if (VM.GetEnvironmentRegistry())
		{
			Actions->AddSlot(1, 11)[MakeButton(LOCTEXT("POpenEnvironment", "Umwelt & Landwirtschaft"), [Self]() { Self->SetEnvironmentOpen(true); })];
		}
		if (VM.GetResearchRegistry())
		{
			Actions->AddSlot(0, 12)[MakeButton(LOCTEXT("POpenResearch", "Forschung"), [Self]() { Self->SetResearchOpen(true); })];
		}
		if (VM.GetTreatyRegistry())
		{
			Actions->AddSlot(1, 12)[MakeButton(LOCTEXT("POpenTreaty", "Verträge & Bündnisse"), [Self]() { Self->SetTreatyOpen(true); })];
		}
		break;
	case EKodPolityTab::Identity:
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[
			SNew(SEditableTextBox).HintText(LOCTEXT("PLangHint", "Amtssprachen, durch Komma getrennt …")).Text(FText::FromString(PolityLanguages))
			.OnTextChanged_Lambda([Self](const FText& T) { Self->PolityLanguages = T.ToString(); })
		];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[
			SNew(SEditableTextBox).HintText(LOCTEXT("PAnthemHint", "Hymne …")).Text(FText::FromString(PolityAnthem))
			.OnTextChanged_Lambda([Self](const FText& T) { Self->PolityAnthem = T.ToString(); })
		];
		Actions->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("PFormNext", "Form: {0}"), FKodPolityRegistry::FormName(Form)),
			Do([Form, Color, Citizenship](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.SetFormColorCitizenship((Form + 1) % 6, Color, Citizenship); }))];
		Actions->AddSlot(1, 0)[MakeButton(FText::Format(LOCTEXT("PCitNext", "Bürgerrecht: {0}"), FKodPolityRegistry::CitizenshipName(Citizenship)),
			Do([Form, Color, Citizenship](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.SetFormColorCitizenship(Form, Color, (Citizenship + 1) % 3); }))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("PColorNext", "Farbe wechseln"),
			Do([Form, Color, Citizenship](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.SetFormColorCitizenship(Form, ((Color * 2654435761u) >> 8) & 0xFFFFFF, Citizenship); }))];
		break;
	case EKodPolityTab::Territory:
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("PTransfer", "Provinz übernehmen"), Do([](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32 Prov) { R.TransferToActive({Prov}); }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("PCapitalSet", "Als Hauptstadt"), Do([](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32 Prov) { R.SetCapital(Prov); }))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("PSecede", "Sezession"), Do([Self](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32 Prov) { R.Secede({Prov}, Self->PolityName.TrimStartAndEnd()); }))];
		break;
	}
	Box->AddSlot().AutoHeight()[Actions];
	if (Reg.GetTab() == EKodPolityTab::Identity)
	{
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 0.f)
		[
			MakeButton(LOCTEXT("PSaveIdentity", "Identität speichern"),
				Do([Self](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.SetIdentity(Self->PolityLanguages, Self->PolityAnthem); }), true)
		];
	}
	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[SNew(STextBlock).Text(Reg.GetMessage()).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::Warning).AutoWrapText(true)];
	}

	// Polity list: click = active; merge into the active polity and recognition per row.
	TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
	for (const FKodPolityInfo& P : Reg.GetPolities())
	{
		if (P.Status == 2) continue;
		const uint32 Id = P.Id;
		const bool bIsActive = Active && Active->Id == Id;
		TSharedRef<SHorizontalBox> RowBox = SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 3.f, 0.f)
			[
				SNew(SBox).WidthOverride(24.f).HeightOverride(16.f)[SNew(SImage).Image(FlagThumb(Id))]
			]
			+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(FText::Format(LOCTEXT("PRow", "{0} · {1} · {2} Prov."), FText::FromString(P.Name),
				FKodPolityRegistry::StatusName(P.Status), FText::AsNumber(P.Territory.Num())), [Weak, Id]() { if (auto V = Weak.Pin()) V->GetPolityRegistry()->SetActive(Id); }, bIsActive)];
		if (Active && !bIsActive)
		{
			const bool bRecognizes = Active->RecognizedBy.Contains(Id);
			RowBox->AddSlot().AutoWidth().Padding(2.f, 0.f)[MakeButton(LOCTEXT("PMerge", "Fusion"), Do([Id](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.MergeIntoActive(Id); }))];
			RowBox->AddSlot().AutoWidth()[MakeButton(bRecognizes ? LOCTEXT("PRecognized", "erkennt an") : LOCTEXT("PNotRecognized", "Anerkennung"),
				Do([Id, bRecognizes](FKodAtlasViewModel&, FKodPolityRegistry& R, uint32) { R.Recognize(Id, !bRecognizes); }), bRecognizes)];
		}
		List->AddSlot().AutoHeight().Padding(0.f, 1.f)[RowBox];
	}
	if (Reg.GetPolities().IsEmpty())
	{
		List->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("PNoPolities", "Noch keine Staaten. Im Provinzeditor Provinzen anlegen, hier eine Provinz anklicken, Namen eingeben und „Staat gründen“ (ohne Provinz: Exil)."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 0.f)[List];
	return Section(LOCTEXT("PSection", "Staat"), Box);
}

FString SKodAtlasPanel::FlagThumbKey(uint32 Owner) const
{
	FKodSymbolRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetSymbolRegistry() : nullptr;
	const uint32 Revision = Reg ? Reg->GetRevision(Owner) : 0;
	// Revision in the key: a new identity yields a new brush in every view (F-06 acceptance).
	return Revision == 0 ? FString() : FString::Printf(TEXT("KodFlag_%u_%u"), Owner, Revision);
}

const FSlateBrush* SKodAtlasPanel::FlagThumb(uint32 Owner) const
{
	const FString Key = FlagThumbKey(Owner);
	if (Key.IsEmpty())
	{
		return nullptr;
	}
	FKodSymbolRegistry* Reg = ViewModel->GetSymbolRegistry();
	if (const TSharedPtr<FSlateDynamicImageBrush>* Hit = SymbolBrushes.Find(Key))
	{
		return Hit->Get();
	}
	const TSharedPtr<FSlateDynamicImageBrush> Brush = FKodSymbolRegistry::MakeBrush(Reg->Render(Owner, 0, 48, 32), 48, 32, Key);
	SymbolBrushes.Add(Key, Brush);
	return Brush.Get();
}

namespace
{
	/** Layer keywords the "Ebenen" button cycles through (text form of kod_symbol). */
	const TCHAR* const NewLayers[] = {
		TEXT("stripes h #c8102e,#ffffff,#c8102e"), TEXT("stripes v #002395,#ffffff,#ed2939"), TEXT("cross #ffffff 160 360"),
		TEXT("saltire #ffffff 120"), TEXT("circle #bc002d 500 500 300"), TEXT("star #ffd700 500 500 250")};
	const TCHAR* const Palette[] = {TEXT("#c8102e"), TEXT("#ffffff"), TEXT("#002395"), TEXT("#ffd700"), TEXT("#007a3d"), TEXT("#000000"), TEXT("#6a0dad")};

	TArray<FString> Lines(const FString& Text)
	{
		TArray<FString> Out;
		Text.ParseIntoArrayLines(Out, true);
		return Out;
	}

	bool IsLayer(const FString& L)
	{
		return !L.StartsWith(TEXT("aspect")) && !L.StartsWith(TEXT("shield")) && !L.StartsWith(TEXT("license"));
	}

	/** Moves every colour of the last layer one step through the palette. */
	FString RecolorLast(const FString& Text)
	{
		TArray<FString> L = Lines(Text);
		for (int32 i = L.Num() - 1; i >= 0; --i)
		{
			if (!IsLayer(L[i])) continue;
			FString Out;
			int32 Pos = 0;
			while (Pos < L[i].Len())
			{
				if (L[i][Pos] == TEXT('#') && Pos + 7 <= L[i].Len())
				{
					const FString Color = L[i].Mid(Pos, 7).ToLower();
					int32 Index = 0;
					for (int32 k = 0; k < UE_ARRAY_COUNT(Palette); ++k) if (Color == Palette[k]) Index = k + 1;
					Out += Palette[Index % UE_ARRAY_COUNT(Palette)];
					Pos += 7;
				}
				else
				{
					Out.AppendChar(L[i][Pos++]);
				}
			}
			L[i] = Out;
			break;
		}
		return FString::Join(L, TEXT("\n")) + TEXT("\n");
	}

	FString Cycle(const FString& Text, const TCHAR* Key, const TArray<FString>& Values)
	{
		TArray<FString> L = Lines(Text);
		const int32 Found = L.IndexOfByPredicate([Key](const FString& S) { return S.StartsWith(Key); });
		const int32 Current = Found == INDEX_NONE ? -1 : Values.IndexOfByKey(L[Found].Mid(FCString::Strlen(Key)).TrimStartAndEnd());
		const FString Next = FString(Key) + Values[(Current + 1) % Values.Num()];
		if (Found == INDEX_NONE) L.Insert(Next, 0); else L[Found] = Next;
		return FString::Join(L, TEXT("\n")) + TEXT("\n");
	}
}

TSharedRef<SWidget> SKodAtlasPanel::BuildSymbolPanel() const
{
	FKodAtlasViewModel& VM = *ViewModel;
	FKodSymbolRegistry& Reg = *VM.GetSymbolRegistry();
	const FKodPolityInfo& Polity = *VM.GetPolityRegistry()->Find(VM.GetPolityRegistry()->GetActive());
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	const uint32 Owner = Polity.Id;
	if (Self->SymbolDraftOwner != Owner)
	{
		// Drafts start from the stored symbol or from the polity colour.
		Self->SymbolDraftOwner = Owner;
		Self->SymbolMessage.Reset();
		const FString Color = FString::Printf(TEXT("#%06x"), Polity.Color & 0xFFFFFF);
		for (uint8 Slot = 0; Slot < 2; ++Slot)
		{
			const FString Stored = Reg.GetText(Owner, Slot);
			Self->SymbolDraft[Slot] = !Stored.IsEmpty() ? Stored
				: Slot == 0 ? FString::Printf(TEXT("aspect 3 2\nfield %s\n"), *Color) : FString::Printf(TEXT("aspect 5 6\nshield heater\nfield %s\n"), *Color);
		}
	}
	auto DoRebuild = [Self]() { Self->Rebuild(); };
	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("STabFlag", "Flagge"), LOCTEXT("STabArms", "Wappen"), LOCTEXT("STabAnthem", "Hymne")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], [Self, T]() { Self->SymbolTab = T; Self->Rebuild(); }, SymbolTab == T)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)[Tabs];

	if (SymbolTab < 2)
	{
		const uint8 Slot = SymbolTab;
		const FString& Draft = SymbolDraft[Slot];
		const int32 W = Slot == 0 ? 240 : 200, H = Slot == 0 ? 160 : 240;
		FString Error;
		const TArray<uint8> Rgba = FKodSymbolRegistry::RenderText(Draft, W, H, Error);
		const FString Key = FString::Printf(TEXT("KodDraft_%u_%u_%08x"), Owner, Slot, GetTypeHash(Draft));
		if (!SymbolBrushes.Contains(Key))
		{
			SymbolBrushes.Add(Key, FKodSymbolRegistry::MakeBrush(Rgba, W, H, Key));
		}
		Box->AddSlot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 4.f)
		[
			SNew(SBox).WidthOverride(W).HeightOverride(H)[SNew(SImage).Image(SymbolBrushes[Key].Get())]
		];
		// Details: aspect and layers of the draft (Vorschau • Vektorfläche).
		int32 Layer = 0;
		for (const FString& L : Lines(Draft))
		{
			if (L.StartsWith(TEXT("aspect")))
			{
				Box->AddSlot().AutoHeight()[Row(LOCTEXT("SAspect", "Seitenverhältnis"), FText::FromString(L.Mid(7).Replace(TEXT(" "), TEXT(":"))))];
			}
			else if (L.StartsWith(TEXT("shield")))
			{
				Box->AddSlot().AutoHeight()[Row(LOCTEXT("SShield", "Schildform"), FText::FromString(L.Mid(7)))];
			}
			else if (IsLayer(L))
			{
				Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("SLayer", "Ebene {0}"), FText::AsNumber(++Layer)), FText::FromString(L))];
			}
		}
		if (!Error.IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock).Text(FText::FromString(Error)).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::Warning).AutoWrapText(true)];
		}
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("SLayers", "Ebenen"), [Self, Slot, DoRebuild]()
		{
			const int32 Count = Lines(Self->SymbolDraft[Slot]).FilterByPredicate(IsLayer).Num();
			Self->SymbolDraft[Slot] += FString(NewLayers[Count % UE_ARRAY_COUNT(NewLayers)]) + TEXT("\n");
			DoRebuild();
		})];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("SShapes", "Formen"), [Self, Slot, DoRebuild]()
		{
			Self->SymbolDraft[Slot] = Slot == 0
				? Cycle(Self->SymbolDraft[Slot], TEXT("aspect "), {TEXT("3 2"), TEXT("2 1"), TEXT("5 3"), TEXT("1 1"), TEXT("4 3")})
				: Cycle(Self->SymbolDraft[Slot], TEXT("shield "), {TEXT("heater"), TEXT("french"), TEXT("swiss"), TEXT("round"), TEXT("lozenge")});
			DoRebuild();
		})];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("SColors", "Farben"), [Self, Slot, DoRebuild]() { Self->SymbolDraft[Slot] = RecolorLast(Self->SymbolDraft[Slot]); DoRebuild(); })];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("SRemove", "Ebene entfernen"), [Self, Slot, DoRebuild]()
		{
			TArray<FString> L = Lines(Self->SymbolDraft[Slot]);
			if (L.FilterByPredicate(IsLayer).Num() > 1)
			{
				for (int32 i = L.Num() - 1; i >= 0; --i) if (IsLayer(L[i])) { L.RemoveAt(i); break; }
				Self->SymbolDraft[Slot] = FString::Join(L, TEXT("\n")) + TEXT("\n");
			}
			DoRebuild();
		})];
		Actions->AddSlot(0, 2)[MakeButton(LOCTEXT("SImport", "Import"), [Self, Weak, Owner, Slot]()
		{
			// Imports <Saved>/Symbols/import.svg; licence field: "licence|author|source".
			const FString Path = FPaths::Combine(FPaths::ProjectSavedDir(), TEXT("Symbols"), TEXT("import.svg"));
			FString Svg;
			TArray<FString> Lic;
			Self->SymbolLicense.ParseIntoArray(Lic, TEXT("|"), false);
			while (Lic.Num() < 3) Lic.Add(FString());
			if (!FFileHelper::LoadFileToString(Svg, *Path))
			{
				Self->SymbolMessage = FString::Printf(TEXT("Datei fehlt: %s"), *Path);
			}
			else if (auto P = Weak.Pin(); P && P->GetSymbolRegistry()->ImportSvg(Owner, Slot, Svg, Lic[0].TrimStartAndEnd(), Lic[1].TrimStartAndEnd(), Lic[2].TrimStartAndEnd()))
			{
				Self->SymbolDraft[Slot] = P->GetSymbolRegistry()->GetText(Owner, Slot);
				Self->SymbolMessage = TEXT("Importiert (unsichere SVG-Inhalte entfernt).");
			}
			Self->Rebuild();
		})];
		Actions->AddSlot(1, 2)[MakeButton(LOCTEXT("SExport", "SVG exportieren"), [Self, Weak, Owner, Slot]()
		{
			if (auto P = Weak.Pin())
			{
				const FString Svg = P->GetSymbolRegistry()->ExportSvg(Owner, Slot);
				const FString Path = FPaths::Combine(FPaths::ProjectSavedDir(), TEXT("Symbols"), FString::Printf(TEXT("%u-%s.svg"), Owner, Slot == 0 ? TEXT("flagge") : TEXT("wappen")));
				Self->SymbolMessage = Svg.IsEmpty() ? FString(TEXT("Erst anwenden, dann exportieren."))
					: FFileHelper::SaveStringToFile(Svg, *Path, FFileHelper::EEncodingOptions::ForceUTF8WithoutBOM) ? FString::Printf(TEXT("Gespeichert: %s"), *Path) : FString(TEXT("Speichern fehlgeschlagen."));
				Self->Rebuild();
			}
		})];
		Box->AddSlot().AutoHeight()[Actions];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 0.f)
		[
			SNew(SEditableTextBox).HintText(LOCTEXT("SLicenseHint", "Import-Lizenz: Lizenz|Urheber|Quelle (z. B. CC0-1.0|Name|URL)")).Text(FText::FromString(SymbolLicense))
			.OnTextChanged_Lambda([Self](const FText& T) { Self->SymbolLicense = T.ToString(); })
		];
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 0.f)
		[
			MakeButton(Slot == 0 ? LOCTEXT("SApplyFlag", "Flagge anwenden") : LOCTEXT("SApplyArms", "Wappen anwenden"), [Self, Weak, Owner, Slot]()
			{
				if (auto P = Weak.Pin())
				{
					Self->SymbolMessage = P->GetSymbolRegistry()->SetText(Owner, Slot, Self->SymbolDraft[Slot]) ? TEXT("Angewendet.") : P->GetSymbolRegistry()->GetMessage().ToString();
					Self->Rebuild();
				}
			}, true)
		];
	}
	else
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock)
			.Text(LOCTEXT("SAnthemNote", "Hymne als eigene Audiodatei (.ogg/.wav/.mp3/.flac) im Ordner Saved/Media; Name (Titel) und Hymne (Dateiname) oben im Staat-Bereich, Lizenz hier."))
			.Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
		[
			SNew(SEditableTextBox).HintText(LOCTEXT("SAnthemLicense", "Lizenz|Urheber (z. B. own-work|Name)")).Text(FText::FromString(SymbolLicense))
			.OnTextChanged_Lambda([Self](const FText& T) { Self->SymbolLicense = T.ToString(); })
		];
		Box->AddSlot().AutoHeight()
		[
			MakeButton(LOCTEXT("SApplyAnthem", "Hymne übernehmen"), [Self, Weak, Owner]()
			{
				TArray<FString> Lic;
				Self->SymbolLicense.ParseIntoArray(Lic, TEXT("|"), false);
				while (Lic.Num() < 2) Lic.Add(FString());
				if (auto P = Weak.Pin())
				{
					Self->SymbolMessage = P->GetSymbolRegistry()->SetAnthem(Owner, Self->PolityName.TrimStartAndEnd(), Self->PolityAnthem.TrimStartAndEnd(), Lic[0].TrimStartAndEnd(), Lic[1].TrimStartAndEnd())
						? TEXT("Hymne übernommen.") : P->GetSymbolRegistry()->GetMessage().ToString();
					Self->Rebuild();
				}
			}, true)
		];
	}
	if (!SymbolMessage.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[SNew(STextBlock).Text(FText::FromString(SymbolMessage)).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::Brass).AutoWrapText(true)];
	}
	return Section(LOCTEXT("SSection", "Nationale Symbole"), Box);
}

// ---------------------------------------------------------------- F-08 character editor

void SKodAtlasPanel::SetPersonEditorOpen(bool bOpen)
{
	bPersonEditor = bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	bMarket = bMarket && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	PersonMessage.Reset();
	Rebuild();
}

const FSlateBrush* SKodAtlasPanel::PortraitBrush(uint32 Seed) const
{
	const FString Key = FString::Printf(TEXT("KodPortrait_%u"), Seed);
	if (const TSharedPtr<FSlateDynamicImageBrush>* Hit = SymbolBrushes.Find(Key))
	{
		return Hit->Get();
	}
	// Brush creation needs a rendering Slate renderer; -nullrhi runs have none.
	if (!FApp::CanEverRender() || !FSlateApplication::IsInitialized() || !FSlateApplication::Get().GetRenderer())
	{
		return nullptr;
	}
	const TSharedPtr<FSlateDynamicImageBrush> Brush = FKodSymbolRegistry::MakeBrush(FKodPersonRegistry::RenderPortrait(Seed, 110, 140), 110, 140, Key);
	SymbolBrushes.Add(Key, Brush);
	return Brush.Get();
}

TArray<FText> SKodAtlasPanel::GetPersonTexts() const
{
	TArray<FText> Out;
	const FKodPersonRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetPersonRegistry() : nullptr;
	if (const FKodPersonInfo* P = Reg ? Reg->Find(Reg->GetActive()) : nullptr)
	{
		Out.Add(FText::FromString(P->Name));
		Out.Add(FText::AsNumber(P->Birth, &FNumberFormattingOptions::DefaultNoGrouping()));
		Out.Add(Reg->RoleOf(*P));
		Out.Add(FText::Format(LOCTEXT("PersonPercent", "{0} %"), FText::AsNumber(P->Loyalty)));
		Out.Add(FText::Format(LOCTEXT("PersonPercent", "{0} %"), FText::AsNumber(P->Charisma)));
	}
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildPersonPanel() const
{
	FKodAtlasViewModel& VM = *ViewModel;
	FKodPersonRegistry& Reg = *VM.GetPersonRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const int32 Year = VM.GetYear();
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	const FKodPersonInfo* Active = Reg.Find(Reg.GetActive());
	if (Active && Self->PersonDraftId != Active->Id)
	{
		Self->PersonDraftId = Active->Id;
		Self->PersonName = Active->Name;
		Self->PersonBirth = FString::FromInt(Active->Birth);
	}
	auto WithReg = [Weak](TFunction<void(FKodPersonRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodPersonRegistry* R = P->GetPersonRegistry()) Body(*R); };
	};
	auto NoGroup = [](int32 V) { return FText::AsNumber(V, &FNumberFormattingOptions::DefaultNoGrouping()); };
	auto Percent = [](uint8 V) { return FText::Format(LOCTEXT("PersonPercent", "{0} %"), FText::AsNumber(V)); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	// Title bar with close button.
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("CharEditor", "Charaktereditor")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetPersonEditorOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("CTabProfile", "Profil"), LOCTEXT("CTabOffices", "Ämter"), LOCTEXT("CTabSkills", "Fähigkeiten")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodPersonRegistry& R) { R.SetTab(static_cast<EKodPersonTab>(T)); }), Reg.GetTab() == static_cast<EKodPersonTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (Reg.GetTab() == EKodPersonTab::Profile)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("CProfile", "Person / Staatsprofil"))];
		if (Active)
		{
			Box->AddSlot().AutoHeight().Padding(0.f, 6.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth()
				[
					SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::BrassDim).Padding(2.f)
					[
						SNew(SBox).WidthOverride(110.f).HeightOverride(140.f)[SNew(SImage).Image(PortraitBrush(Active->Portrait))]
					]
				]
				+ SHorizontalBox::Slot().FillWidth(1.f).Padding(12.f, 6.f, 0.f, 0.f)
				[
					SNew(SVerticalBox)
					+ SVerticalBox::Slot().AutoHeight()[SNew(STextBlock).Text(FText::FromString(Active->Name)).Font(KodStyle::Font(16, true)).ColorAndOpacity(KodStyle::Brass).AutoWrapText(true)]
					+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 6.f)[SNew(STextBlock).Text(NoGroup(Active->Birth)).Font(KodStyle::Font(11)).ColorAndOpacity(KodStyle::Text)]
					+ SVerticalBox::Slot().AutoHeight()[SNew(STextBlock)
						.Text(FText::Format(LOCTEXT("CPolityYear", "{0} • {1}"), Polity ? FText::FromString(Polity->Name) : LOCTEXT("CNoPolity", "ohne Staat"), NoGroup(Year)))
						.Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
				]
			];
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("CDetails", "Details"))];
			const FText Source = Active->bHistorical
				? FText::Format(LOCTEXT("CHistorical", "historisch: {0}, {1}"), FText::FromString(Active->Source), FText::FromString(Active->Record))
				: LOCTEXT("CFictional", "fiktiv");
			Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
			[
				SNew(SVerticalBox)
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CName", "Name"), FText::FromString(Active->Name))]
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CBirth", "Geburtsjahr"), NoGroup(Active->Birth))]
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CRole", "Rolle"), Reg.RoleOf(*Active))]
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CLoyalty", "Loyalität"), Percent(Active->Loyalty))]
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CCharisma", "Charisma"), Percent(Active->Charisma))]
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CStatus", "Status"), Active->IsAlive() ? LOCTEXT("CAlive", "lebt")
					: FText::Format(LOCTEXT("CDead", "gestorben {0}"), NoGroup(Active->Death)), !Active->IsAlive())]
				+ SVerticalBox::Slot().AutoHeight()[Row(LOCTEXT("CSource", "Quellenstatus"), Source)]
			];
		}
		else
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[SNew(STextBlock).Text(LOCTEXT("CNoPerson", "Noch keine Person. „Person erstellen“ oder „Personen erzeugen“."))
				.Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 2.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(2.f).Padding(0.f, 0.f, 4.f, 0.f)
			[SNew(SEditableTextBox).HintText(LOCTEXT("CNameHint", "Name …")).Text(FText::FromString(PersonName))
				.OnTextChanged_Lambda([Self](const FText& T) { Self->PersonName = T.ToString(); })]
			+ SHorizontalBox::Slot().FillWidth(1.f)
			[SNew(SEditableTextBox).HintText(LOCTEXT("CBirthHint", "Geburtsjahr")).Text(FText::FromString(PersonBirth))
				.OnTextChanged_Lambda([Self](const FText& T) { Self->PersonBirth = T.ToString(); })]
		];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("CActions", "Aktionen"))];
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("CPortrait", "Porträt wählen"), WithReg([](FKodPersonRegistry& R)
		{
			if (const FKodPersonInfo* P = R.Find(R.GetActive()))
			{
				FKodPersonDraft D = FKodPersonDraft::From(*P);
				D.Portrait = P->Portrait * 1664525u + 1013904223u;
				R.Edit(P->Id, D);
			}
		}))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("CCreate", "Person erstellen"), WithReg([Self, PolityId, Year](FKodPersonRegistry& R)
		{
			FKodPersonDraft D;
			D.Name = Self->PersonName.TrimStartAndEnd();
			D.Birth = Self->PersonBirth.IsNumeric() ? FCString::Atoi(*Self->PersonBirth) : Year - 40;
			D.Origin = PolityId;
			D.Portrait = GetTypeHash(D.Name) ^ static_cast<uint32>(R.GetPersons().Num() * 2654435761u);
			D.Profession = 1;
			Self->PersonMessage = R.Add(D) ? TEXT("Person erstellt (fiktiv).") : FString();
			Self->Rebuild();
		}))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("CAssign", "Amt zuweisen"), WithReg([](FKodPersonRegistry& R) { R.SetTab(EKodPersonTab::Offices); }))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("CGenerate", "Personen erzeugen"), WithReg([PolityId, Year](FKodPersonRegistry& R)
		{
			R.Generate(static_cast<uint64>(R.GetPersons().Num()) * 7919u + PolityId, PolityId, Year, 5);
		}))];
		Actions->AddSlot(0, 2)[MakeButton(LOCTEXT("CDie", "Tod eintragen"), WithReg([Year](FKodPersonRegistry& R) { R.Die(R.GetActive(), Year); }))];
		Actions->AddSlot(1, 2)[MakeButton(LOCTEXT("CRemove", "Person entfernen"), WithReg([](FKodPersonRegistry& R) { R.Remove(R.GetActive()); }))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];

		// Persons of this polity (origin), newest last; click selects.
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodPersonInfo& P : Reg.GetPersons())
		{
			if (P.Origin != PolityId) continue;
			const uint32 Id = P.Id;
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)[MakeButton(
				FText::Format(LOCTEXT("CListEntry", "{0} · {1}{2}"), FText::FromString(P.Name), Reg.RoleOf(P), P.IsAlive() ? FText::GetEmpty() : LOCTEXT("CListDead", " †")),
				WithReg([Id](FKodPersonRegistry& R) { R.SetActive(Id); }), Active && Active->Id == Id)];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("CPersons", "Personen des Staats"))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[SNew(SBox).MaxDesiredHeight(160.f)[SNew(SScrollBox) + SScrollBox::Slot()[List]]];
	}
	else if (Reg.GetTab() == EKodPersonTab::Offices)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("COfficesOf", "Ämter des Staats"))];
		for (const FKodOfficeInfo& O : Reg.GetOffices())
		{
			if (O.Polity != PolityId) continue;
			TArray<FString> Names;
			for (const uint32 H : O.Holders)
			{
				if (const FKodPersonInfo* P = Reg.Find(H)) Names.Add(P->Name);
			}
			Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("COfficeLabel", "{0} ({1}/{2})"), FText::FromString(O.Title), FText::AsNumber(O.Holders.Num()), FText::AsNumber(O.Seats)),
				Names.IsEmpty() ? LOCTEXT("CVacant", "unbesetzt") : FText::FromString(FString::Join(Names, TEXT(", "))), Names.IsEmpty())];
		}
		const uint8 Kind = PersonOfficeKind;
		const uint32 Office = Reg.OfficeOf(PolityId, Kind);
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		Actions->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("CKind", "Amt: {0}"), FKodPersonRegistry::OfficeKindName(Kind)), [Self]()
		{
			Self->PersonOfficeKind = (Self->PersonOfficeKind + 1) % 7;
			Self->Rebuild();
		})];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("CCreateOffice", "Amt anlegen"), WithReg([PolityId, Kind](FKodPersonRegistry& R)
		{
			R.CreateOffice(PolityId, Kind, FKodPersonRegistry::OfficeKindName(Kind).ToString(), Kind == 0 ? 1 : 5);
		}))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("CAppoint", "Ernennen"), WithReg([Self, Office, Year](FKodPersonRegistry& R)
		{
			Self->PersonMessage = Office == 0 ? TEXT("Erst das Amt anlegen.") : R.Appoint(Office, R.GetActive(), Year) ? TEXT("Ernannt.") : FString();
			Self->Rebuild();
		}), true)];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("CDismiss", "Entlassen"), WithReg([Office, Year](FKodPersonRegistry& R) { R.Dismiss(Office, R.GetActive(), Year); }))];
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f)[Actions];
		Box->AddSlot().AutoHeight()[SubHeader(Active ? FText::Format(LOCTEXT("CCareerOf", "Laufbahn: {0}"), FText::FromString(Active->Name)) : LOCTEXT("CCareer", "Laufbahn"))];
		if (Active)
		{
			for (const FKodCareerInfo& C : Active->Career)
			{
				const FText Span = C.To == MIN_int32 ? FText::Format(LOCTEXT("CSince", "seit {0}"), NoGroup(C.From))
					: FText::Format(LOCTEXT("CFromTo", "{0}–{1}"), NoGroup(C.From), NoGroup(C.To));
				Box->AddSlot().AutoHeight()[Row(FText::FromString(C.Title), Span)];
			}
		}
	}
	else if (Active)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("CSkills", "Fähigkeiten"))];
		for (int32 i = 0; i < 5; ++i)
		{
			Box->AddSlot().AutoHeight()[Row(FKodPersonRegistry::SkillName(i), Percent(Active->Skills[i]))];
		}
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("CCharisma", "Charisma"), Percent(Active->Charisma))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("CLoyalty", "Loyalität"), Percent(Active->Loyalty))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("CEducation", "Bildung"), FKodPersonRegistry::EducationName(Active->Education))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("CProfession", "Beruf"), FKodPersonRegistry::ProfessionName(Active->Profession))];
		TArray<FString> Traits, Beliefs;
		for (const uint8 T : Active->Traits) Traits.Add(FKodPersonRegistry::TraitName(T).ToString());
		for (const uint8 B : Active->Beliefs) Beliefs.Add(FKodPersonRegistry::BeliefName(B).ToString());
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("CTraits", "Eigenschaften"), FText::FromString(Traits.IsEmpty() ? TEXT("–") : FString::Join(Traits, TEXT(", "))))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("CBeliefs", "Überzeugungen"), FText::FromString(Beliefs.IsEmpty() ? TEXT("–") : FString::Join(Beliefs, TEXT(", "))))];
		auto Change = [WithReg](TFunction<void(FKodPersonDraft&)> Mutate)
		{
			return WithReg([Mutate](FKodPersonRegistry& R)
			{
				if (const FKodPersonInfo* P = R.Find(R.GetActive()))
				{
					FKodPersonDraft D = FKodPersonDraft::From(*P);
					Mutate(D);
					R.Edit(P->Id, D);
				}
			});
		};
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("CCycleEducation", "Bildung"), Change([](FKodPersonDraft& D) { D.Education = (D.Education + 1) % 6; }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("CCycleProfession", "Beruf"), Change([](FKodPersonDraft& D) { D.Profession = (D.Profession + 1) % 10; }))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("CTrainAdmin", "Verwaltung +10"), Change([](FKodPersonDraft& D) { D.Skills[0] = static_cast<uint8>(FMath::Min(100, D.Skills[0] + 10)); }))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("CTrainCharisma", "Charisma +10"), Change([](FKodPersonDraft& D) { D.Charisma = static_cast<uint8>(FMath::Min(100, D.Charisma + 10)); }))];
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f)[Actions];
	}

	const FString Message = !Reg.GetMessage().IsEmpty() ? Reg.GetMessage().ToString() : PersonMessage;
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[SNew(STextBlock).Text(FText::FromString(Message)).Font(KodStyle::Font(9))
			.ColorAndOpacity(Reg.GetMessage().IsEmpty() ? KodStyle::Brass : KodStyle::Warning).AutoWrapText(true)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 10.f, 0.f, 0.f)
	[
		MakeButton(LOCTEXT("CSave", "Person speichern"), WithReg([Self](FKodPersonRegistry& R)
		{
			if (const FKodPersonInfo* P = R.Find(R.GetActive()))
			{
				FKodPersonDraft D = FKodPersonDraft::From(*P);
				D.Name = Self->PersonName.TrimStartAndEnd();
				if (Self->PersonBirth.IsNumeric()) D.Birth = FCString::Atoi(*Self->PersonBirth);
				Self->PersonMessage = R.Edit(P->Id, D) ? TEXT("Gespeichert.") : FString();
			Self->Rebuild();
			}
		}), true)
	];
	return Box;
}

// ---------------------------------------------------------------- shared close button (#119)

TSharedRef<SWidget> SKodAtlasPanel::MakeCloseButton(TFunction<void()> OnClick) const
{
	// No fixed width: the button style adds its own padding, and a 30 px box clipped the label (#119).
	return SNew(SBox).MinDesiredWidth(30.f).MinDesiredHeight(26.f)[MakeButton(FText::FromString(TEXT("X")), MoveTemp(OnClick))];
}

// ---------------------------------------------------------------- F-07 constitution panel

void SKodAtlasPanel::SetConstitutionOpen(bool bOpen)
{
	bConstitution = bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	bMarket = bMarket && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetConstitutionTexts() const
{
	TArray<FText> Out;
	const FKodConstitutionRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetConstitutionRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	const FKodConstitutionInfo* C = Reg && Polities ? Reg->Find(Polities->GetActive()) : nullptr;
	if (!C)
	{
		return Out;
	}
	using R = FKodConstitutionRegistry;
	const FKodConstOffice* Leg = C->Office(KodOrgan::Legislature);
	const FKodConstOffice* Gov = C->Office(KodOrgan::Government);
	const FKodConstOffice* Court = C->Office(KodOrgan::Court);
	const FKodConstOffice* Head = C->Office(KodOrgan::HeadOfState);
	Out.Add(FText::FromString(C->Name));
	Out.Add(Leg ? FText::Format(LOCTEXT("KLeg", "{0} · {1} · {2} Sitze"), FText::FromString(Leg->Title), R::LegislatureName(C->Legislature), FText::AsNumber(C->Seats))
		: LOCTEXT("KNoLeg", "keine"));
	Out.Add(Gov ? FText::Format(LOCTEXT("KGov", "{0} · {1}"), FText::FromString(Gov->Title), R::AppointmentName(Gov->Appointment))
		: (Head ? FText::FromString(Head->Title) : LOCTEXT("KNoGov", "–")));
	Out.Add(!Court ? LOCTEXT("KNoCourt", "keine") : C->bCourtIndependent ? LOCTEXT("KIndependent", "Eigenständig") : LOCTEXT("KDependent", "Weisungsgebunden"));
	Out.Add(Head ? R::TermText(Head->Term) : FText::GetEmpty());
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildConstitutionPanel() const
{
	using R = FKodConstitutionRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodConstitutionRegistry& Reg = *VM.GetConstitutionRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodConstitutionInfo* C = Reg.Find(PolityId);
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodConstitutionRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodConstitutionRegistry* X = P->GetConstitutionRegistry()) Body(*X); };
	};
	auto Redraw = [Self]() { Self->Rebuild(); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	// Votes of the inputs as the pending procedure needs them (-1 = not needed).
	auto Votes = [Self](const FKodProcedure& P, int32& Leg, int32& Ref)
	{
		Leg = (P.Kind == 1 || P.Kind == 3) ? FMath::Clamp(FCString::Atoi(*Self->ConstLegYes), 0, 100) : -1;
		Ref = (P.Kind == 2 || P.Kind == 3) ? FMath::Clamp(FCString::Atoi(*Self->ConstRefYes), 0, 100) : -1;
	};
	static const FKodProcedure Presets[] = {{0, 0, 0}, {1, 67, 0}, {1, 51, 0}, {2, 0, 51}, {3, 67, 51}};
	auto Draft = [Self]()
	{
		switch (Self->ConstDraftKind)
		{
		case 1: return FKodConstChange::Grant(Self->ConstOrgan, Self->ConstPower);
		case 2: return FKodConstChange::Revoke(Self->ConstOrgan, Self->ConstPower);
		case 3:
		{
			const FKodProcedure& P = Presets[Self->ConstProcedurePreset % UE_ARRAY_COUNT(Presets)];
			return FKodConstChange::Procedure(P.Kind, P.Legislature, P.Referendum);
		}
		case 5: return FKodConstChange::Adopt(Self->ConstTemplate);
		default: return FKodConstChange::AddArticle(Self->ConstTitle.TrimStartAndEnd(), Self->ConstText.TrimStartAndEnd());
		}
	};

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("KTitle", "Verfassung")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetConstitutionOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("KTabForm", "Staatsform"), LOCTEXT("KTabPowers", "Kompetenzen"), LOCTEXT("KTabArticles", "Artikel")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodConstitutionRegistry& X) { X.SetTab(static_cast<EKodConstitutionTab>(T)); }), Reg.GetTab() == static_cast<EKodConstitutionTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!C)
	{
		// Empty state: found a constitution from a template.
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KStructure", "Hierarchie / Struktur"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(Polity
			? FText::Format(LOCTEXT("KNone", "{0} hat noch keine Verfassung. Vorlage wählen und gründen."), FText::FromString(Polity->Name))
			: LOCTEXT("KNoPolity", "Zuerst einen Staat wählen."))];
		TSharedRef<SUniformGridPanel> Found = SNew(SUniformGridPanel).SlotPadding(2.f);
		Found->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("KTemplate", "Vorlage: {0}"), R::TemplateName(ConstTemplate)), [Self, Redraw]() { Self->ConstTemplate = (Self->ConstTemplate + 1) % 5; Redraw(); })];
		Found->AddSlot(1, 0)[MakeButton(LOCTEXT("KEstablish", "Verfassung gründen"), WithReg([Self, PolityId](FKodConstitutionRegistry& X) { X.Establish(PolityId, Self->ConstTemplate); }), true)];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Found];
	}
	else if (Reg.GetTab() == EKodConstitutionTab::Form)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KStructure2", "Hierarchie / Struktur"))];
		// Tree of the mockup: the form on top, three actions below.
		auto ToTab = [WithReg](EKodConstitutionTab T) { return WithReg([T](FKodConstitutionRegistry& X) { X.SetTab(T); }); };
		const FKodAmendmentInfo* Pending = C->FirstPending();
		const uint32 PendingId = Pending ? Pending->Id : 0;
		const FKodProcedure PendingProc = Pending ? Pending->Procedure : FKodProcedure();
		auto Referendum = WithReg([Votes, PendingId, PendingProc](FKodConstitutionRegistry& X)
		{
			int32 Leg = -1, Ref = -1;
			Votes(PendingProc, Leg, Ref);
			X.Decide(PendingId, Leg, Ref);
		});
		TSharedRef<SUniformGridPanel> Children = SNew(SUniformGridPanel).SlotPadding(FMargin(4.f, 0.f));
		Children->AddSlot(0, 0)[MakeButton(LOCTEXT("KAddArticle", "Artikel hinzufügen"), ToTab(EKodConstitutionTab::Articles))];
		Children->AddSlot(1, 0)[MakeButton(LOCTEXT("KPowers", "Kompetenzen"), ToTab(EKodConstitutionTab::Powers))];
		Children->AddSlot(2, 0)[MakeButton(LOCTEXT("KVote", "Volksabstimmung"), Referendum)];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(8.f)
			[
				SNew(SVerticalBox)
				+ SVerticalBox::Slot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 2.f, 0.f, 8.f)
				[
					SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Brass).Padding(1.f)
					[
						SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(24.f, 6.f))
						[SNew(STextBlock).Text(FText::FromString(C->Name)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Brass)]
					]
				]
				+ SVerticalBox::Slot().AutoHeight()[Children]
			]
		];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KDetails", "Details"))];
		const TArray<FText> Lines = GetConstitutionTexts();
		const FText Labels[] = {LOCTEXT("KForm", "Staatsform"), LOCTEXT("KLegislative", "Legislative"), LOCTEXT("KExecutive", "Exekutive"), LOCTEXT("KCourts", "Gerichte"), LOCTEXT("KTerm", "Amtszeit")};
		TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (int32 i = 0; i < Lines.Num() && i < 5; ++i)
		{
			Details->AddSlot().AutoHeight()[Row(Labels[i], Lines[i])];
		}
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("KProcedure", "Änderungsverfahren"), R::ProcedureText(C->Procedure))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("KEmergency", "Notstand"), C->bEmergencyActive
			? FText::Format(LOCTEXT("KEmergencyOn", "aktiv · Befugnisse bei {0}"), R::OrganName(C->EmergencyTo))
			: C->EmergencyMaxYears == 0 ? LOCTEXT("KEmergencyNone", "nicht vorgesehen")
			: FText::Format(LOCTEXT("KEmergencyMax", "höchstens {0} Jahr(e)"), FText::AsNumber(C->EmergencyMaxYears)), C->bEmergencyActive)];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Details];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KActions", "Aktionen"))];
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("KAddArticle2", "Artikel hinzufügen"), ToTab(EKodConstitutionTab::Articles))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("KPowers2", "Kompetenzen"), ToTab(EKodConstitutionTab::Powers))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("KVote2", "Volksabstimmung"), Referendum)];
		const uint8 Declarer = C->OrganWith(8);
		Actions->AddSlot(1, 1)[C->bEmergencyActive
			? MakeButton(LOCTEXT("KEndEmergency", "Notstand beenden"), WithReg([PolityId](FKodConstitutionRegistry& X) { X.EndEmergency(PolityId); }))
			: MakeButton(LOCTEXT("KDeclare", "Notstand ausrufen"), WithReg([PolityId, Declarer](FKodConstitutionRegistry& X) { X.DeclareEmergency(PolityId, Declarer == 255 ? 0 : Declarer, 1); }))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
	}
	else if (Reg.GetTab() == EKodConstitutionTab::Powers)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KPowersOf", "Kompetenzen der Organe"))];
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (uint8 H = 0; H < KodOrgan::Count; ++H)
		{
			const FKodConstOffice* O = C->Office(H);
			if (!O && H != KodOrgan::People) continue;
			TArray<FString> Names;
			for (const uint8 P : C->Powers[H]) Names.Add(R::PowerName(P).ToString());
			const FText Label = O ? FText::Format(LOCTEXT("KOrganTitle", "{0} ({1})"), R::OrganName(H), FText::FromString(O->Title)) : R::OrganName(H);
			List->AddSlot().AutoHeight()[Row(Label, Names.IsEmpty() ? LOCTEXT("KNoPowers", "keine") : FText::FromString(FString::Join(Names, TEXT(", "))))];
			if (O)
			{
				List->AddSlot().AutoHeight().Padding(10.f, 0.f, 0.f, 4.f)[Note(FText::Format(LOCTEXT("KOfficeRule", "{0} · {1}"), R::AppointmentName(O->Appointment), R::TermText(O->Term)))];
			}
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[List];
		// The active person of the character editor acts through their offices (F-08).
		if (const FKodPersonRegistry* Persons = VM.GetPersonRegistry())
		{
			if (const FKodPersonInfo* P = Persons->Find(Persons->GetActive()))
			{
				TArray<FString> Allowed;
				for (uint8 Pw = 0; Pw < KodPowerCount; ++Pw)
				{
					if (Reg.MayPerson(*Persons, P->Id, PolityId, 0, Pw) != 255) Allowed.Add(R::PowerName(Pw).ToString());
				}
				Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(FText::Format(LOCTEXT("KPersonMay", "{0} darf: {1}"), FText::FromString(P->Name),
					Allowed.IsEmpty() ? LOCTEXT("KPersonNothing", "nichts (kein Verfassungsamt)") : FText::FromString(FString::Join(Allowed, TEXT(", ")))))];
			}
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KDraftPowers", "Kompetenz ändern"))];
		TSharedRef<SUniformGridPanel> Edit = SNew(SUniformGridPanel).SlotPadding(2.f);
		Edit->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("KOrganCycle", "Organ: {0}"), R::OrganName(ConstOrgan)), [Self, Redraw]() { Self->ConstOrgan = (Self->ConstOrgan + 1) % KodOrgan::Count; Redraw(); })];
		Edit->AddSlot(1, 0)[MakeButton(FText::Format(LOCTEXT("KPowerCycle", "Befugnis: {0}"), R::PowerName(ConstPower)), [Self, Redraw]() { Self->ConstPower = (Self->ConstPower + 1) % KodPowerCount; Redraw(); })];
		Edit->AddSlot(0, 1)[MakeButton(LOCTEXT("KGrant", "Erteilen"), [Self, Redraw]() { Self->ConstDraftKind = 1; Redraw(); }, ConstDraftKind == 1)];
		Edit->AddSlot(1, 1)[MakeButton(LOCTEXT("KRevoke", "Entziehen"), [Self, Redraw]() { Self->ConstDraftKind = 2; Redraw(); }, ConstDraftKind == 2)];
		const FKodProcedure& Preset = Presets[ConstProcedurePreset % UE_ARRAY_COUNT(Presets)];
		Edit->AddSlot(0, 2)[MakeButton(FText::Format(LOCTEXT("KProcCycle", "Verfahren: {0}"), R::ProcedureText(Preset)), [Self, Redraw]()
		{
			Self->ConstProcedurePreset = (Self->ConstProcedurePreset + 1) % UE_ARRAY_COUNT(Presets);
			Self->ConstDraftKind = 3;
			Redraw();
		}, ConstDraftKind == 3)];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Edit];
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KArticles", "Verfassungsartikel"))];
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (int32 i = 0; i < C->Articles.Num(); ++i)
		{
			const FKodArticle& A = C->Articles[i];
			List->AddSlot().AutoHeight().Padding(2.f, 3.f)[SNew(STextBlock).Text(FText::Format(LOCTEXT("KArticleHead", "Art. {0} · {1}"), FText::AsNumber(i + 1), FText::FromString(A.Title)))
				.Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)];
			List->AddSlot().AutoHeight().Padding(10.f, 0.f, 2.f, 4.f)[Note(FText::FromString(A.Text))];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[SNew(SBox).MaxDesiredHeight(220.f)[SNew(SScrollBox) + SScrollBox::Slot()[List]]];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KNewArticle", "Neuer Artikel"))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 2.f)
		[SNew(SEditableTextBox).HintText(LOCTEXT("KTitleHint", "Titel …")).Text(FText::FromString(ConstTitle))
			.OnTextChanged_Lambda([Self](const FText& T) { Self->ConstTitle = T.ToString(); Self->ConstDraftKind = 0; })];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[SNew(SEditableTextBox).HintText(LOCTEXT("KTextHint", "Text …")).Text(FText::FromString(ConstText))
			.OnTextChanged_Lambda([Self](const FText& T) { Self->ConstText = T.ToString(); Self->ConstDraftKind = 0; })];
		TSharedRef<SUniformGridPanel> Edit = SNew(SUniformGridPanel).SlotPadding(2.f);
		Edit->AddSlot(0, 0)[MakeButton(LOCTEXT("KDraftArticle", "Artikel als Entwurf"), [Self, Redraw]() { Self->ConstDraftKind = 0; Redraw(); }, ConstDraftKind == 0)];
		Edit->AddSlot(1, 0)[MakeButton(FText::Format(LOCTEXT("KNewConst", "Neu: {0}"), R::TemplateName(ConstTemplate)), [Self, Redraw]()
		{
			Self->ConstTemplate = Self->ConstDraftKind == 5 ? (Self->ConstTemplate + 1) % 5 : Self->ConstTemplate;
			Self->ConstDraftKind = 5;
			Redraw();
		}, ConstDraftKind == 5)];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Edit];
	}

	if (C)
	{
		// Reform draft, votes and the amendments of this polity.
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("KReform", "Reform"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(FText::Format(LOCTEXT("KDraft", "Entwurf: {0} · Verfahren: {1}"), R::ChangeText(Draft()), R::ProcedureText(C->Procedure)))];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 6.f, 0.f)[Note(LOCTEXT("KLegYes", "Ja Legislative %"))]
			+ SHorizontalBox::Slot().FillWidth(1.f).Padding(0.f, 0.f, 6.f, 0.f)
			[SNew(SEditableTextBox).Text(FText::FromString(ConstLegYes)).OnTextChanged_Lambda([Self](const FText& T) { Self->ConstLegYes = T.ToString(); })]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 6.f, 0.f)[Note(LOCTEXT("KRefYes", "Ja Volk %"))]
			+ SHorizontalBox::Slot().FillWidth(1.f)
			[SNew(SEditableTextBox).Text(FText::FromString(ConstRefYes)).OnTextChanged_Lambda([Self](const FText& T) { Self->ConstRefYes = T.ToString(); })]
		];
		TSharedRef<SVerticalBox> Amend = SNew(SVerticalBox);
		for (int32 i = C->Amendments.Num() - 1, Shown = 0; i >= 0 && Shown < 4; --i, ++Shown)
		{
			const FKodAmendmentInfo& A = C->Amendments[i];
			const FText Status = A.Status == TEXT("adopted") ? LOCTEXT("KAdopted", "angenommen")
				: A.Status == TEXT("rejected") ? LOCTEXT("KRejected", "abgelehnt")
				: A.Status == TEXT("withdrawn") ? LOCTEXT("KWithdrawn", "zurückgezogen") : LOCTEXT("KPending", "offen");
			TSharedRef<SHorizontalBox> RowBox = SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
				[Note(FText::Format(LOCTEXT("KAmendRow", "Nr. {0} · {1} · {2} · {3}"), FText::AsNumber(A.Id), R::ChangeText(A.Change), R::OrganName(A.By), Status), false)];
			if (A.IsPending())
			{
				const uint32 Id = A.Id;
				const FKodProcedure Proc = A.Procedure;
				RowBox->AddSlot().AutoWidth().Padding(2.f, 0.f)[MakeButton(LOCTEXT("KDecide", "Abstimmen"), WithReg([Votes, Id, Proc](FKodConstitutionRegistry& X)
				{
					int32 Leg = -1, Ref = -1;
					Votes(Proc, Leg, Ref);
					X.Decide(Id, Leg, Ref);
				}))];
				RowBox->AddSlot().AutoWidth()[MakeButton(LOCTEXT("KWithdraw", "Zurückziehen"), WithReg([Id](FKodConstitutionRegistry& X) { X.Withdraw(Id); }))];
			}
			Amend->AddSlot().AutoHeight().Padding(0.f, 1.f)[RowBox];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Amend];

		// Rule mode and sandbox log (every override and mode change is logged in Rust).
		TSharedRef<SUniformGridPanel> Mode = SNew(SUniformGridPanel).SlotPadding(2.f);
		const bool bSandbox = Reg.IsSandbox();
		Mode->AddSlot(0, 0)[MakeButton(bSandbox ? LOCTEXT("KSandbox", "Modus: Sandbox") : LOCTEXT("KRealism", "Modus: Realismus"),
			WithReg([bSandbox](FKodConstitutionRegistry& X) { X.SetSandbox(!bSandbox, bSandbox ? TEXT("Zurück zum Realismus") : TEXT("Sandbox im Verfassungspanel")); }), bSandbox)];
		if (bSandbox)
		{
			Mode->AddSlot(1, 0)[MakeButton(LOCTEXT("KOverride", "Direkt ändern"), WithReg([Draft, PolityId](FKodConstitutionRegistry& X) { X.Override(PolityId, Draft(), TEXT("Sandbox-Override im Verfassungspanel")); }))];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Mode];
		if (!Reg.GetLog().IsEmpty())
		{
			const FKodConstLogEntry& L = Reg.GetLog().Last();
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("KLog", "Protokoll: {0} Einträge · zuletzt {1} {2}: {3}"),
				FText::AsNumber(Reg.GetLog().Num()), L.bOverride ? LOCTEXT("KLogOverride", "Override") : LOCTEXT("KLogMode", "Moduswechsel"),
				FText::AsNumber(L.Year, &FNumberFormattingOptions::DefaultNoGrouping()), FText::FromString(L.Reason)))];
		}
	}
	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
	}
	if (C)
	{
		const uint8 Initiator = C->OrganWith(9);
		Box->AddSlot().AutoHeight().Padding(0.f, 10.f, 0.f, 0.f)
		[
			MakeButton(LOCTEXT("KPropose", "Reform einbringen"), WithReg([Draft, PolityId, Initiator](FKodConstitutionRegistry& X)
			{
				X.Propose(PolityId, Initiator == 255 ? KodOrgan::Legislature : Initiator, Draft());
			}), true)
		];
	}
	return Box;
}

// ---------------------------------------------------------------- F-12 ministries panel

void SKodAtlasPanel::SetAdministrationOpen(bool bOpen)
{
	bAdministration = bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	bMarket = bMarket && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetAdministrationTexts() const
{
	TArray<FText> Out;
	const FKodAdministrationRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetAdministrationRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	const FKodServiceInfo* S = Reg && Polities ? Reg->Find(Polities->GetActive()) : nullptr;
	if (!S)
	{
		return Out;
	}
	auto Pct = [](uint8 V) { return FText::Format(LOCTEXT("APct", "{0} %"), FText::AsNumber(V)); };
	Out.Add(Pct(S->Capacity.Capacity));
	Out.Add(Pct(S->Capacity.Staffing));
	Out.Add(Pct(S->Capacity.Funding));
	Out.Add(Pct(S->Capacity.TaxEnforcement));
	Out.Add(FKodAdministrationRegistry::MoneyText(S->Capacity.Budget));
	Out.Add(FKodAdministrationRegistry::MoneyText(S->Treasury));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildAdministrationPanel() const
{
	using R = FKodAdministrationRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodAdministrationRegistry& Reg = *VM.GetAdministrationRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodServiceInfo* S = Reg.Find(PolityId);
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodAdministrationRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodAdministrationRegistry* X = P->GetAdministrationRegistry()) Body(*X); };
	};
	auto Redraw = [Self]() { Self->Rebuild(); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	auto Pct = [](int32 V) { return FText::Format(LOCTEXT("APct2", "{0} %"), FText::AsNumber(V)); };
	auto Num = [](int64 V) { return FText::AsNumber(V); };
	// Indicator bar of the mockup: label, filled share, percentage.
	auto Bar = [](const FText& Label, uint8 Value)
	{
		const float Fill = FMath::Clamp(Value / 100.f, 0.f, 1.f);
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 3.f, 6.f, 3.f)
			[SNew(SBox).WidthOverride(96.f)[SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)]]
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[
				SNew(SBox).HeightOverride(12.f)
				[
					SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Panel).Padding(1.f)
					[
						SNew(SHorizontalBox)
						+ SHorizontalBox::Slot().FillWidth(FMath::Max(Fill, 0.0001f))
						[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(FLinearColor(0.42f, 0.52f, 0.32f, 1.f))]
						+ SHorizontalBox::Slot().FillWidth(FMath::Max(1.f - Fill, 0.0001f))[SNullWidget::NullWidget]
					]
				]
			]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 3.f, 2.f, 3.f)
			[SNew(SBox).WidthOverride(36.f).HAlign(HAlign_Right)[SNew(STextBlock).Text(FText::Format(LOCTEXT("ABarPct", "{0} %"), FText::AsNumber(Value))).Font(KodStyle::Font(9, true)).ColorAndOpacity(KodStyle::Text)]];
	};

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("ATitle", "Ministerien")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetAdministrationOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("ATabAdmin", "Verwaltung"), LOCTEXT("ATabStaff", "Personal"), LOCTEXT("ATabBudget", "Budget")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodAdministrationRegistry& X) { X.SetTab(static_cast<EKodAdministrationTab>(T)); }), Reg.GetTab() == static_cast<EKodAdministrationTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!S)
	{
		// Empty state: establish the civil service. Revenue comes with F-15, so the treasury starts empty.
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("ANoService", "Verwaltung"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(Polity
			? FText::Format(LOCTEXT("ANone", "{0} hat noch keine Verwaltung. Die Staatskasse startet leer; Einnahmen kommen mit dem Staatshaushalt (F-15)."), FText::FromString(Polity->Name))
			: LOCTEXT("ANoPolity", "Zuerst einen Staat wählen."))];
		if (Polity)
		{
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
			[MakeButton(LOCTEXT("AEstablish", "Verwaltung einrichten"), WithReg([PolityId](FKodAdministrationRegistry& X) { X.Establish(PolityId, 0, 1000, 10, 0, 10); }), true)];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		return Box;
	}

	// Selected ministry and agency (defaults: first of each).
	const FKodMinistryInfo* Sel = S->Ministry(AdmMinistry);
	if (!Sel && S->Ministries.Num() > 0)
	{
		Sel = &S->Ministries[0];
	}
	const uint32 SelId = Sel ? Sel->Id : 0;
	const FKodAgencyInfo* Agency = Sel ? Sel->Agencies.FindByPredicate([this](const FKodAgencyInfo& A) { return A.Id == AdmAgency; }) : nullptr;
	if (!Agency && Sel && Sel->Agencies.Num() > 0)
	{
		Agency = &Sel->Agencies[0];
	}
	const FKodPersonRegistry* Persons = VM.GetPersonRegistry();
	auto MinisterName = [Persons](uint32 Id)
	{
		const FKodPersonInfo* P = Persons && Id ? Persons->Find(Id) : nullptr;
		return P ? FText::FromString(P->Name) : (Id ? FText::Format(LOCTEXT("APersonId", "Person {0}"), FText::AsNumber(Id)) : LOCTEXT("AVacant", "vakant"));
	};
	auto MinistryList = [&]()
	{
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodMinistryInfo& M : S->Ministries)
		{
			const uint32 Id = M.Id;
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("AMinRow", "{0} · {1} / {2} Personal"), FText::FromString(M.Name), Num(M.Staff), Num(M.StaffNeeded)),
				[Self, Redraw, Id]() { Self->AdmMinistry = Id; Self->AdmAgency = 0; Redraw(); }, Id == SelId)];
		}
		if (S->Ministries.Num() == 0)
		{
			List->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("ANoMinistries", "Noch keine Ministerien. Ressort wählen und gründen."))];
		}
		return List;
	};

	if (Reg.GetTab() == EKodAdministrationTab::Administration)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("AIndicators", "Indikatoren"))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(8.f)
			[
				SNew(SVerticalBox)
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("ABarCap", "I · Kapazität"), S->Capacity.Capacity)]
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("ABarStaff", "II · Personal"), S->Capacity.Staffing)]
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("ABarFunding", "III · Finanzierung"), S->Capacity.Funding)]
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("ABarTax", "IV · Steuern"), S->Capacity.TaxEnforcement)]
			]
		];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("ADetails", "Details"))];
		TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (const FKodMinistryInfo& M : S->Ministries)
		{
			Details->AddSlot().AutoHeight()[Row(FText::FromString(M.Name), FText::Format(LOCTEXT("AStaffVal", "{0} Personal"), Num(M.Staff)), M.Staffing < 100)];
		}
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("ACapacity", "Verwaltungskapazität"), Pct(S->Capacity.Capacity))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("ABudget", "Budget"), R::MoneyText(S->Capacity.Budget), S->Capacity.Budget > S->Treasury)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("ATreasury", "Staatskasse"), R::MoneyText(S->Treasury))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("ACorruption", "Korruptionsrisiko"), Pct(S->Capacity.CorruptionRisk), S->Capacity.CorruptionRisk >= 30)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AFederalism", "Föderalismus"), FText::Format(LOCTEXT("AFedVal", "{0} · Autonomie {1} %"), R::FederalismName(S->Federalism), FText::AsNumber(S->Autonomy)))];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Details];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("AActions", "Aktionen"))];
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		const uint8 Portfolio = AdmPortfolio % KodPortfolio::Count;
		Actions->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("APortfolio", "Ressort: {0}"), R::PortfolioName(Portfolio)), [Self, Redraw]() { Self->AdmPortfolio = (Self->AdmPortfolio + 1) % KodPortfolio::Count; Redraw(); })];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("AFound", "Ministerium gründen"), WithReg([Self, PolityId, Portfolio](FKodAdministrationRegistry& X)
		{
			uint32 Id = 0;
			if (X.FoundMinistry(PolityId, Portfolio, R::DefaultMinistryName(Portfolio), 1000, &Id))
			{
				Self->AdmMinistry = Id;
			}
		}))];
		const uint32 Active = Persons ? Persons->GetActive() : 0;
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("AAppoint", "Minister ernennen"), WithReg([Persons, SelId, Active](FKodAdministrationRegistry& X) { X.AppointMinister(Persons, SelId, Active); }))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("AEditBudget", "Budget ändern"), WithReg([](FKodAdministrationRegistry& X) { X.SetTab(EKodAdministrationTab::Budget); }))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
		if (Sel)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("AMinisterOf", "{0}: Minister {1} · Aktive Person: {2}"), FText::FromString(Sel->Name), MinisterName(Sel->Minister), MinisterName(Active)))];
		}
	}
	else if (Reg.GetTab() == EKodAdministrationTab::Staff)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("AMinistries", "Ministerien"))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[MinistryList()];
		if (Sel)
		{
			Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("AAgenciesOf", "Behörden · {0}"), FText::FromString(Sel->Name)))];
			TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
			for (const FKodAgencyInfo& A : Sel->Agencies)
			{
				const uint32 Id = A.Id;
				List->AddSlot().AutoHeight().Padding(0.f, 1.f)
				[MakeButton(FText::Format(LOCTEXT("AAgencyRow", "{0} ({1}) · {2} / {3}"), FText::FromString(A.Name), R::FunctionName(A.Function), Num(A.Staff), Num(A.StaffNeeded)),
					[Self, Redraw, Id]() { Self->AdmAgency = Id; Redraw(); }, Agency && Agency->Id == Id)];
			}
			Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[List];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("APerformance", "Leistung"), Pct(Sel->Performance), Sel->Performance < 50)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("AStaffing", "Personalquote"), Pct(Sel->Staffing), Sel->Staffing < 100)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("ARisk", "Korruptionsrisiko"), Pct(Sel->CorruptionRisk), Sel->CorruptionRisk >= 30)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("AMinister", "Minister"), MinisterName(Sel->Minister))];
			TSharedRef<SUniformGridPanel> Edit = SNew(SUniformGridPanel).SlotPadding(2.f);
			if (Agency)
			{
				const uint32 AgencyId = Agency->Id;
				const int64 Staff = Agency->Staff;
				const int64 Needed = Agency->StaffNeeded;
				auto SetStaff = [WithReg, AgencyId](int64 V) { return WithReg([AgencyId, V](FKodAdministrationRegistry& X) { X.SetStaff(AgencyId, static_cast<uint32>(FMath::Clamp<int64>(V, 0, 10000000))); }); };
				Edit->AddSlot(0, 0)[MakeButton(LOCTEXT("AHireLess", "−10 % Personal"), SetStaff(Staff - FMath::Max<int64>(1, Needed / 10)))];
				Edit->AddSlot(1, 0)[MakeButton(LOCTEXT("AHireMore", "+10 % Personal"), SetStaff(Staff + FMath::Max<int64>(1, Needed / 10)))];
				Edit->AddSlot(2, 0)[MakeButton(LOCTEXT("AHireFull", "Soll besetzen"), SetStaff(Needed))];
			}
			const uint8 Function = AdmFunction % KodFunctionCount;
			Edit->AddSlot(0, 1)[MakeButton(FText::Format(LOCTEXT("AFunction", "Aufgabe: {0}"), R::FunctionName(Function)), [Self, Redraw]() { Self->AdmFunction = (Self->AdmFunction + 1) % KodFunctionCount; Redraw(); })];
			Edit->AddSlot(1, 1)[MakeButton(LOCTEXT("AFoundAgency", "Behörde gründen"), WithReg([Self, SelId, Function](FKodAdministrationRegistry& X)
			{
				uint32 Id = 0;
				if (X.FoundAgency(SelId, R::FunctionName(Function).ToString(), Function, 500, &Id))
				{
					Self->AdmAgency = Id;
				}
			}))];
			if (Agency && Sel->Agencies.Num() > 1)
			{
				const uint32 AgencyId = Agency->Id;
				Edit->AddSlot(2, 1)[MakeButton(LOCTEXT("ACloseAgency", "Behörde schließen"), WithReg([AgencyId](FKodAdministrationRegistry& X) { X.CloseAgency(AgencyId); }))];
			}
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Edit];
		}
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("ATreasuryHead", "Staatskasse"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("ATreasury2", "Bestand"), R::MoneyText(S->Treasury))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("AOpening", "Eröffnung · Einlagen · Zahlungen"), FText::Format(LOCTEXT("AFlows", "{0} · {1} · {2}"), R::MoneyText(S->Opening), R::MoneyText(S->Deposits), R::MoneyText(S->Payments)))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("ASalary", "Gehalt je Stelle und Jahr"), Num(S->Salary))];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("ABudgets", "Budgets"))];
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodMinistryInfo& M : S->Ministries)
		{
			const uint32 Id = M.Id;
			const FText Paid = M.PaidYear == MIN_int32 ? LOCTEXT("ANotPaid", "noch nicht verbucht")
				: FText::Format(LOCTEXT("APaid", "gezahlt {0} ({1}) · Finanzierung {2} %"), R::MoneyText(M.Paid), FText::AsNumber(M.PaidYear, &FNumberFormattingOptions::DefaultNoGrouping()), FText::AsNumber(M.Funding));
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("ABudgetRow", "{0}: {1} · Kosten {2}"), FText::FromString(M.Name), R::MoneyText(M.Budget), R::MoneyText(M.Cost)),
				[Self, Redraw, Id]() { Self->AdmMinistry = Id; Redraw(); }, Id == SelId)];
			List->AddSlot().AutoHeight().Padding(10.f, 0.f, 0.f, 3.f)[Note(Paid, M.PaidYear != MIN_int32 && M.Funding < 100)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[List];
		if (Sel)
		{
			const uint32 Id = Sel->Id;
			const int64 Budget = Sel->Budget;
			const int64 Cost = Sel->Cost;
			auto Set = [WithReg, Id](int64 V) { return WithReg([Id, V](FKodAdministrationRegistry& X) { X.SetBudget(Id, FMath::Max<int64>(0, V)); }); };
			TSharedRef<SUniformGridPanel> Edit = SNew(SUniformGridPanel).SlotPadding(2.f);
			Edit->AddSlot(0, 0)[MakeButton(LOCTEXT("ABudgetLess", "−10 %"), Set(Budget - FMath::Max<int64>(1, Budget / 10)))];
			Edit->AddSlot(1, 0)[MakeButton(LOCTEXT("ABudgetMore", "+10 %"), Set(Budget + FMath::Max<int64>(1, Budget / 10)))];
			Edit->AddSlot(2, 0)[MakeButton(LOCTEXT("ABudgetCost", "= Personalkosten"), Set(Cost))];
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Edit];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("AJournal", "Buchungen"))];
		TSharedRef<SVerticalBox> Journal = SNew(SVerticalBox);
		const FText Kinds[] = {LOCTEXT("AKOpen", "Eröffnung"), LOCTEXT("AKDeposit", "Einlage"), LOCTEXT("AKPayment", "Zahlung"), LOCTEXT("AKAppropriation", "Zuweisung")};
		for (int32 i = S->Journal.Num() - 1, Shown = 0; i >= 0 && Shown < 5; --i, ++Shown)
		{
			const FKodBookingInfo& B = S->Journal[i];
			const FKodMinistryInfo* M = S->Ministry(B.Ministry);
			Journal->AddSlot().AutoHeight()[Note(FText::Format(LOCTEXT("ABooking", "{0} · {1} · {2} · {3}"), FText::AsNumber(B.Year, &FNumberFormattingOptions::DefaultNoGrouping()), Kinds[FMath::Min<int32>(B.Kind, 3)],
				M ? FText::FromString(M->Name) : LOCTEXT("AKTreasury", "Kasse"), R::MoneyText(B.Amount)))];
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Journal];
		TSharedRef<SUniformGridPanel> Mode = SNew(SUniformGridPanel).SlotPadding(2.f);
		const bool bSandbox = Reg.IsSandbox();
		Mode->AddSlot(0, 0)[MakeButton(bSandbox ? LOCTEXT("ASandbox", "Modus: Sandbox") : LOCTEXT("ARealism", "Modus: Realismus"),
			WithReg([bSandbox](FKodAdministrationRegistry& X) { X.SetSandbox(!bSandbox, bSandbox ? TEXT("Zurück zum Realismus") : TEXT("Sandbox im Ministerienpanel")); }), bSandbox)];
		if (bSandbox)
		{
			Mode->AddSlot(1, 0)[MakeButton(LOCTEXT("ADeposit", "Einlage +10 Mio."), WithReg([PolityId](FKodAdministrationRegistry& X) { X.Deposit(PolityId, 10000000, TEXT("Sandbox-Einlage im Ministerienpanel")); }))];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Mode];
		if (!Reg.GetLog().IsEmpty())
		{
			const FKodAdmLogEntry& L = Reg.GetLog().Last();
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("ALog", "Protokoll: {0} Einträge · zuletzt {1}: {2}"),
				FText::AsNumber(Reg.GetLog().Num()), FText::AsNumber(L.Year, &FNumberFormattingOptions::DefaultNoGrouping()), FText::FromString(L.Reason)))];
		}
	}

	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), !Reg.GetMessage().ToString().StartsWith(TEXT("Budget")))];
	}
	const int32 Year = Reg.GetYear();
	const bool bSettled = S->IsSettled(Year);
	Box->AddSlot().AutoHeight().Padding(0.f, 10.f, 0.f, 0.f)
	[
		MakeButton(bSettled ? FText::Format(LOCTEXT("ASettledYear", "Budget {0} verbucht"), FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping()))
			: FText::Format(LOCTEXT("ASettle", "Budget {0} bestätigen"), FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping())),
			WithReg([PolityId](FKodAdministrationRegistry& X) { X.Settle(PolityId); }), !bSettled)
	];
	return Box;
}

// ---------------------------------------------------------------- F-10 legislation panel

void SKodAtlasPanel::SetLegislationOpen(bool bOpen)
{
	bLegislation = bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	bMarket = bMarket && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	Rebuild();
}

uint32 SKodAtlasPanel::LegSelected() const
{
	const FKodLegislationRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetLegislationRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Reg || !Polities)
	{
		return 0;
	}
	const uint32 Polity = Polities->GetActive();
	const FKodLawInfo* L = Reg->Find(LegLaw);
	if (L && L->Polity == Polity)
	{
		return L->Id;
	}
	const FKodLawInfo* First = nullptr;
	for (const FKodLawInfo& X : Reg->GetLaws())
	{
		if (X.Polity != Polity)
		{
			continue;
		}
		if (X.IsDraft())
		{
			return X.Id;
		}
		First = First ? First : &X;
	}
	return First ? First->Id : 0;
}

void SKodAtlasPanel::LoadLaw(uint32 Law)
{
	LegLoaded = Law;
	const FKodLegislationRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetLegislationRegistry() : nullptr;
	const FKodLawInfo* L = Reg ? Reg->Find(Law) : nullptr;
	if (!L)
	{
		return;
	}
	for (uint8 P = 0; P < KodLawParam::Count; ++P)
	{
		const FKodLawClauseInfo* C = L->Clauses.FindByPredicate([P](const FKodLawClauseInfo& X) { return X.Parameter == P; });
		LegInclude[P] = C != nullptr;
		if (C)
		{
			LegValues[P] = C->Value;
		}
	}
	LegTitle = L->Title;
	// "YYYY-MM-DD" → offset from the panel year and month.
	TArray<FString> Parts;
	L->Effective.ParseIntoArray(Parts, TEXT("-"));
	if (Parts.Num() >= 2)
	{
		LegYearOffset = FMath::Clamp(FCString::Atoi(*Parts[0]) - Reg->GetYear(), 0, 10);
		LegMonth = FMath::Clamp(FCString::Atoi(*Parts[1]), 1, 12);
	}
}

TArray<FKodLawClauseInfo> SKodAtlasPanel::LegClauses() const
{
	// Default addressees per parameter: taxpayers, employers, children, young men.
	static const uint8 Addressees[KodLawParam::Count] = {5, 2, 3, 4};
	const FKodLegislationRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetLegislationRegistry() : nullptr;
	const FKodLawInfo* L = Reg ? Reg->Find(LegLoaded) : nullptr;
	TArray<FKodLawClauseInfo> Out;
	for (uint8 P = 0; P < KodLawParam::Count; ++P)
	{
		if (!LegInclude[P])
		{
			continue;
		}
		const FKodLawClauseInfo* Old = L ? L->Clauses.FindByPredicate([P](const FKodLawClauseInfo& X) { return X.Parameter == P; }) : nullptr;
		FKodLawClauseInfo C = Old ? *Old : FKodLawClauseInfo();
		C.Parameter = P;
		C.Value = LegValues[P];
		if (!Old)
		{
			C.Addressee = Addressees[P];
		}
		Out.Add(C);
	}
	return Out;
}

TArray<FText> SKodAtlasPanel::GetLegislationTexts() const
{
	TArray<FText> Out;
	const FKodLegislationRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetLegislationRegistry() : nullptr;
	if (!Reg || !LegSelected())
	{
		return Out;
	}
	for (uint8 P = 0; P < KodLawParam::Count; ++P)
	{
		Out.Add(FKodLegislationRegistry::ValueText(P, LegInclude[P] ? LegValues[P] : -1));
	}
	Out.Add(FKodLegislationRegistry::DateText(Reg->GetYear() + LegYearOffset, LegMonth, 1));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildLegislationPanel() const
{
	using R = FKodLegislationRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodLegislationRegistry& Reg = *VM.GetLegislationRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	const uint32 LawId = LegSelected();
	if (LawId != LegLoaded)
	{
		Self->LoadLaw(LawId);
	}
	const FKodLawInfo* Law = Reg.Find(LawId);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodLegislationRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodLegislationRegistry* X = P->GetLegislationRegistry()) Body(*X); };
	};
	auto Redraw = [Self]() { Self->Rebuild(); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	// Detail row whose value follows the draft inputs without a rebuild (sliders keep their drag).
	auto LiveRow = [](const FText& Label, TFunction<FText()> Value)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text_Lambda(MoveTemp(Value)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)];
	};
	auto Year = [](int32 Y) { return FText::AsNumber(Y, &FNumberFormattingOptions::DefaultNoGrouping()); };

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("LTitle", "Gesetzgebung")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetLegislationOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("LTabDrafts", "Entwürfe"), LOCTEXT("LTabActive", "Aktive Gesetze"), LOCTEXT("LTabConst", "Verfassung")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodLegislationRegistry& X) { X.SetTab(static_cast<EKodLegislationTab>(T)); }), Reg.GetTab() == static_cast<EKodLegislationTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!Polity)
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(LOCTEXT("LNoPolity", "Zuerst einen Staat wählen."))];
		return Box;
	}

	if (Reg.GetTab() == EKodLegislationTab::Drafts)
	{
		// Law list (drafts and laws before the vote) when there is more than one.
		TArray<const FKodLawInfo*> Open;
		for (const FKodLawInfo& L : Reg.GetLaws())
		{
			if (L.Polity == PolityId && (L.IsDraft() || L.IsIntroduced()))
			{
				Open.Add(&L);
			}
		}
		if (Open.Num() > 1 || (Law && !Law->IsDraft() && !Law->IsIntroduced()))
		{
			TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
			for (const FKodLawInfo* L : Open)
			{
				const uint32 Id = L->Id;
				List->AddSlot().AutoHeight().Padding(0.f, 1.f)
				[MakeButton(FText::Format(LOCTEXT("LDraftRow", "{0} · {1}"), FText::FromString(L->Title), R::StatusText(L->Status)),
					[Self, Redraw, Id]() { Self->LegLaw = Id; Self->bLegPreview = false; Redraw(); }, Id == LawId)];
			}
			Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)[List];
		}

		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("LParams", "Parameter / Vorschau"))];
		TSharedRef<SVerticalBox> Sliders = SNew(SVerticalBox);
		for (uint8 P = 0; P < KodLawParam::Count; ++P)
		{
			Sliders->AddSlot().AutoHeight().Padding(4.f, 4.f, 4.f, 0.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
				[SNew(STextBlock).Text(R::ParamName(P)).Font(KodStyle::Font(9)).ColorAndOpacity(LegInclude[P] ? KodStyle::TextDim : KodStyle::Warning)]
				+ SHorizontalBox::Slot().AutoWidth()
				[MakeButton(LegInclude[P] ? LOCTEXT("LRegulated", "geregelt") : LOCTEXT("LFree", "nicht geregelt"),
					[Self, Redraw, P]() { Self->LegInclude[P] = !Self->LegInclude[P]; Redraw(); }, LegInclude[P])]
			];
			Sliders->AddSlot().AutoHeight().Padding(4.f, 0.f, 4.f, 2.f)
			[
				SNew(SSlider).MinValue(0.f).MaxValue(static_cast<float>(R::ParamMax(P))).StepSize(1.f).MouseUsesStep(true)
				.IsEnabled(LegInclude[P])
				.Value(static_cast<float>(LegValues[P]))
				.OnValueChanged_Lambda([Self, P](float V) { Self->LegValues[P] = FMath::RoundToInt64(V); })
			];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f, 0.f, 4.f)[Sliders];

		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("LDetails", "Details"))];
		TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (uint8 P = 0; P < KodLawParam::Count; ++P)
		{
			Details->AddSlot().AutoHeight()[LiveRow(R::ParamName(P), [Self, P]() { return R::ValueText(P, Self->LegInclude[P] ? Self->LegValues[P] : -1); })];
		}
		const int32 EffYear = Reg.GetYear() + LegYearOffset;
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("LEffective", "Inkrafttreten"), R::DateText(EffYear, LegMonth, 1))];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Details];
		TSharedRef<SUniformGridPanel> Date = SNew(SUniformGridPanel).SlotPadding(2.f);
		Date->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("LMonth", "Gültig ab: Monat {0}"), FText::AsNumber(LegMonth)), [Self, Redraw]() { Self->LegMonth = Self->LegMonth % 12 + 1; Redraw(); })];
		Date->AddSlot(1, 0)[MakeButton(FText::Format(LOCTEXT("LYear", "Jahr {0}"), Year(EffYear)), [Self, Redraw]() { Self->LegYearOffset = (Self->LegYearOffset + 1) % 4; Redraw(); })];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Date];

		const bool bDraft = Law && Law->IsDraft();
		const bool bIntroduced = Law && Law->IsIntroduced();
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("LActions", "Aktionen"))];
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		// Saves the inputs into the selected draft or creates a new draft from them.
		auto Save = [Self, PolityId, LawId, bDraft](FKodLegislationRegistry& X)
		{
			const int32 Y = X.GetYear() + Self->LegYearOffset;
			if (bDraft)
			{
				return X.Edit(LawId, Self->LegTitle, Self->LegClauses(), TArray<uint32>(), Y, Self->LegMonth, 1);
			}
			uint32 Id = 0;
			const bool bOk = X.Draft(PolityId, Self->LegTitle, Self->LegClauses(), TArray<uint32>(), Y, Self->LegMonth, 1, &Id);
			if (bOk)
			{
				Self->LegLaw = Id;
				Self->LegLoaded = Id;
			}
			return bOk;
		};
		Actions->AddSlot(0, 0)[MakeButton(bDraft ? LOCTEXT("LEdit", "Entwurf bearbeiten") : LOCTEXT("LSaveNewDraft", "Eingaben als Entwurf speichern"), WithReg([Save](FKodLegislationRegistry& X) { Save(X); }))];
		// A draft is saved and introduced by the legislature before the vote.
		const FKodConstitutionRegistry* Con = VM.GetConstitutionRegistry();
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("LVote", "Abstimmung"), WithReg([Self, Save, Con, LawId, bDraft, bIntroduced](FKodLegislationRegistry& X)
		{
			if (bIntroduced || (bDraft && Save(X) && X.Introduce(Con, LawId, KodOrgan::Legislature)))
			{
				X.Vote(LawId, FCString::Atoi(*Self->LegYes), FCString::Atoi(*Self->LegNo), 0);
			}
		}), bIntroduced)];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("LCheck", "Wirkung prüfen"), WithReg([Self, Save, bDraft](FKodLegislationRegistry& X)
		{
			Self->bLegPreview = !bDraft || Save(X);
			Self->Rebuild();
		}), bLegPreview)];
		if (bDraft || !Law)
		{
			Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("LNewDraftDefaultTitle", "Entwurf mit Standardtitel anlegen"), WithReg([Self, PolityId](FKodLegislationRegistry& X)
			{
				uint32 Id = 0;
				if (X.Draft(PolityId, TEXT("Neues Gesetz"), Self->LegClauses(), TArray<uint32>(), X.GetYear() + Self->LegYearOffset, Self->LegMonth, 1, &Id))
				{
					Self->LegLaw = Id;
					Self->LegLoaded = Id;
				}
			}))];
		}
		else if (bIntroduced)
		{
			Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("LWithdraw", "Zurückziehen"), WithReg([LawId](FKodLegislationRegistry& X) { X.Withdraw(LawId); }))];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
		if (bDraft || bIntroduced)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 4.f, 0.f)[Note(LOCTEXT("LYes", "Ja"))]
				+ SHorizontalBox::Slot().FillWidth(1.f)[SNew(SEditableTextBox).Text(FText::FromString(LegYes)).OnTextChanged_Lambda([Self](const FText& T) { Self->LegYes = T.ToString(); })]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(8.f, 0.f, 4.f, 0.f)[Note(LOCTEXT("LNo", "Nein"))]
				+ SHorizontalBox::Slot().FillWidth(1.f)[SNew(SEditableTextBox).Text(FText::FromString(LegNo)).OnTextChanged_Lambda([Self](const FText& T) { Self->LegNo = T.ToString(); })]
			];
		}

		if (bLegPreview && Law)
		{
			// Folgenvorschau: the Rust core evaluates the law in an isolated snapshot at its effective date.
			const FKodLawPreview Pv = Reg.Preview(LawId, VM.GetAdministrationRegistry());
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("LPreview", "Folgenvorschau"))];
			if (!Pv.bValid)
			{
				Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("LNoPreview", "Keine Vorschau verfügbar."), true)];
			}
			else
			{
				if (Pv.bCivilService)
				{
					Box->AddSlot().AutoHeight()[Row(LOCTEXT("LSalary", "Beamtengehalt je Jahr"), FText::Format(LOCTEXT("LSalaryVal", "{0} → {1}"), FText::AsNumber(Pv.Salary), FText::AsNumber(Pv.SalaryAfter)), Pv.SalaryAfter > Pv.Salary)];
					Box->AddSlot().AutoHeight()[Row(LOCTEXT("LCost", "Personalkosten"), FText::Format(LOCTEXT("LCostVal", "{0} → {1}"),
						FKodAdministrationRegistry::MoneyText(Pv.CostNow), FKodAdministrationRegistry::MoneyText(Pv.CostAfter)), Pv.CostAfter > Pv.CostNow)];
					Box->AddSlot().AutoHeight()[Row(LOCTEXT("LTax", "Wirksame Steuer"), Pv.EffectiveTax < 0 ? FText::FromString(TEXT("–"))
						: FText::Format(LOCTEXT("LTaxVal", "{0} % (Durchsetzung {1} %)"), FText::AsNumber(Pv.EffectiveTax), FText::AsNumber(Pv.TaxEnforcement)))];
				}
				else
				{
					Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("LNoService", "Ohne Verwaltung (F-12) wirkt das Gesetz nur auf die Rechtslage."))];
				}
				for (uint8 P = 0; P < KodLawParam::Count; ++P)
				{
					Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("LAfter", "{0} danach"), R::ParamName(P)), R::ValueText(P, Pv.After.Get(P)))];
				}
				if (Pv.Conflicts.Num() > 0)
				{
					TArray<FString> Titles;
					for (const uint32 C : Pv.Conflicts)
					{
						const FKodLawInfo* Other = Reg.Find(C);
						Titles.Add(Other ? Other->Title : FString::Printf(TEXT("Gesetz %u"), C));
					}
					Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("LConflict", "Normenkonflikt mit: {0}. Aufhebung im Entwurf nötig."), FText::FromString(FString::Join(Titles, TEXT(", ")))), true)];
				}
			}
		}

		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		// Saves the inputs (a new draft when none is selected) and introduces the law by the legislature.
		Box->AddSlot().AutoHeight().Padding(0.f, 10.f, 0.f, 0.f)
		[
			MakeButton(LOCTEXT("LIntroduce", "Gesetz einbringen"), WithReg([Self, Save, Con, LawId, bDraft, bIntroduced](FKodLegislationRegistry& X)
			{
				if (!bIntroduced && Save(X))
				{
					X.Introduce(Con, bDraft ? LawId : Self->LegLaw, KodOrgan::Legislature);
				}
			}), bDraft)
		];
	}
	else if (Reg.GetTab() == EKodLegislationTab::Active)
	{
		const FKodPolicyInfo Now = Reg.Policy(PolityId);
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("LInForce", "Geltendes Recht · 1. Januar {0}"), Year(Reg.GetYear())))];
		for (uint8 P = 0; P < KodLawParam::Count; ++P)
		{
			Box->AddSlot().AutoHeight()[Row(R::ParamName(P), R::ValueText(P, Now.Get(P)))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("LLaws", "Gesetze"))];
		int32 Shown = 0;
		for (const FKodLawInfo& L : Reg.GetLaws())
		{
			if (L.Polity != PolityId || L.IsDraft() || L.IsIntroduced())
			{
				continue;
			}
			++Shown;
			const FText When = L.IsEnacted()
				? FText::Format(LOCTEXT("LWhen", "ab {0}{1}"), R::DateText(L.Effective), L.Until.IsEmpty() ? FText::GetEmpty() : FText::Format(LOCTEXT("LUntil", " bis {0}"), R::DateText(L.Until)))
				: FText::GetEmpty();
			Box->AddSlot().AutoHeight()[Row(FText::FromString(L.Title), FText::Format(LOCTEXT("LLawRow", "{0} {1}"), L.bInForce ? LOCTEXT("LActiveNow", "in Kraft") : R::StatusText(L.Status), When), !L.bInForce)];
			if (L.VoteYes >= 0)
			{
				Box->AddSlot().AutoHeight().Padding(10.f, 0.f, 0.f, 2.f)[Note(FText::Format(LOCTEXT("LVotes", "Abstimmung: {0} Ja · {1} Nein"), FText::AsNumber(L.VoteYes), FText::AsNumber(L.VoteNo)))];
			}
			if (L.IsEnacted() && Reg.IsSandbox())
			{
				const uint32 Id = L.Id;
				Box->AddSlot().AutoHeight().Padding(10.f, 0.f, 0.f, 2.f)[MakeButton(LOCTEXT("LOverride", "Aufheben (Sandbox)"), WithReg([Id](FKodLegislationRegistry& X) { X.Override(Id, TEXT("Aufhebung im Gesetzgebungspanel")); }))];
			}
		}
		if (Shown == 0)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("LNoLaws", "Noch keine beschlossenen Gesetze."))];
		}
		const bool bSandbox = Reg.IsSandbox();
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f)
		[MakeButton(bSandbox ? LOCTEXT("LSandbox", "Modus: Sandbox") : LOCTEXT("LRealism", "Modus: Realismus"),
			WithReg([bSandbox](FKodLegislationRegistry& X) { X.SetSandbox(!bSandbox, bSandbox ? TEXT("Zurück zum Realismus") : TEXT("Sandbox im Gesetzgebungspanel")); }), bSandbox)];
		if (Reg.GetLogCount() > 0)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("LLog", "Protokoll: {0} Einträge"), FText::AsNumber(Reg.GetLogCount())))];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
	}
	else
	{
		const FKodConstitutionRegistry* Con = VM.GetConstitutionRegistry();
		const FKodConstitutionInfo* C = Con ? Con->Find(PolityId) : nullptr;
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("LConstHead", "Verfassungsrahmen"))];
		if (!C)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("LNoConst", "Keine Verfassung: Gesetze werden ohne Zuständigkeitsprüfung eingebracht. Verfassung im Staatspanel gründen."))];
		}
		else
		{
			// Power tag 0 = Gesetzgebung (legislate).
			const uint8 Organ = C->OrganWith(0);
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("LForm", "Staatsform"), FText::FromString(C->Name))];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("LOrgan", "Gesetzgebung durch"), Organ == 255 ? LOCTEXT("LNobody", "kein Organ") : FKodConstitutionRegistry::OrganName(Organ), Organ == 255)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("LLegCan", "Legislative darf einbringen"), C->Has(KodOrgan::Legislature, 0) ? LOCTEXT("LYesC", "ja") : LOCTEXT("LNoC", "nein"), !C->Has(KodOrgan::Legislature, 0))];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("LSeats", "Sitze"), FText::AsNumber(C->Seats))];
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("LConstNote", "Die Verfassung (F-07) legt fest, wer Gesetze einbringen darf; Änderungen im Verfassungspanel."))];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f)[MakeButton(LOCTEXT("LOpenConst", "Verfassung öffnen"), [Self]() { Self->SetConstitutionOpen(true); })];
	}
	return Box;
}

// ---------------------------------------------------------------- F-15 budget panel

void SKodAtlasPanel::SetBudgetOpen(bool bOpen)
{
	bBudget = bOpen;
	bPopulation = bPopulation && !bOpen;
	bMarket = bMarket && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetBudgetTexts() const
{
	TArray<FText> Out;
	const FKodBudgetRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetBudgetRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Reg || !Polities)
	{
		return Out;
	}
	const FKodBudgetView V = Reg->View(Polities->GetActive());
	if (!V.bOpen)
	{
		return Out;
	}
	using R = FKodBudgetRegistry;
	Out.Add(R::MoneyText(V.Revenue, V.Currency));
	Out.Add(R::MoneyText(V.Spending + V.Interest, V.Currency));
	Out.Add(R::MoneyText(V.Balance, V.Currency, true));
	Out.Add(R::MoneyText(V.Debt + V.Arrears, V.Currency));
	Out.Add(R::MoneyText(V.DebtService, V.Currency));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildBudgetPanel() const
{
	using R = FKodBudgetRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodBudgetRegistry& Reg = *VM.GetBudgetRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodBudgetView V = Reg.View(PolityId);
	const int32 Year = Reg.GetYear();
	const FString Cur = V.Currency;
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	// Draft inputs follow the budget of the polity and year until the player edits them.
	const FString Key = FString::Printf(TEXT("%u:%d:%d:%lld"), PolityId, Year, V.bHasBudget ? 1 : 0, V.PlanTotal());
	if (BudLoaded != Key)
	{
		Self->BudLoaded = Key;
		for (int32 i = 0; i < KodSpend::Count; ++i)
		{
			Self->BudSpend[i] = V.PlanSpending[i];
		}
		Self->BudRevenue = V.bHasBudget ? V.PlanRevenue : V.Revenue;
		Self->BudBorrow = V.bHasBudget ? V.PlanBorrowing : 0;
	}
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodBudgetRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodBudgetRegistry* X = P->GetBudgetRegistry()) Body(*X); };
	};
	auto Redraw = [Self]() { Self->Rebuild(); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	auto Money = [Cur](int64 A, bool bSigned = false) { return R::MoneyText(A, Cur, bSigned); };
	auto YearText = [](int32 Y) { return FText::AsNumber(Y, &FNumberFormattingOptions::DefaultNoGrouping()); };
	// Balance bar of the mockup: roman numeral, filled share, green for income and red for outflow.
	auto Bar = [](const FText& Label, double Share, bool bGood)
	{
		const float Fill = FMath::Clamp(static_cast<float>(Share), 0.f, 1.f);
		const FLinearColor Color = bGood ? FLinearColor(0.42f, 0.52f, 0.32f, 1.f) : FLinearColor(0.62f, 0.30f, 0.26f, 1.f);
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 4.f, 8.f, 4.f)
			[SNew(SBox).WidthOverride(26.f)[SNew(STextBlock).Text(Label).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)]]
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[
				SNew(SBox).HeightOverride(12.f)
				[
					SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Panel).Padding(1.f)
					[
						SNew(SHorizontalBox)
						+ SHorizontalBox::Slot().FillWidth(FMath::Max(Fill, 0.0001f))[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(Color)]
						+ SHorizontalBox::Slot().FillWidth(FMath::Max(1.f - Fill, 0.0001f))[SNullWidget::NullWidget]
					]
				]
			];
	};

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("BTitle", "Staatshaushalt")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetBudgetOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("BTabOverview", "Übersicht"), LOCTEXT("BTabTaxes", "Steuern"), LOCTEXT("BTabDebt", "Schulden")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodBudgetRegistry& X) { X.SetTab(static_cast<EKodBudgetTab>(T)); }), Reg.GetTab() == static_cast<EKodBudgetTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!Polity || !V.bOpen)
	{
		// Empty state: a treasury in the default currency, starting without cash.
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BNoTreasury", "Staatskasse"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(Polity
			? FText::Format(LOCTEXT("BNone", "{0} hat noch keine Staatskasse. Sie startet leer; Geld kommt aus Steuern und Anleihen."), FText::FromString(Polity->Name))
			: LOCTEXT("BNoPolity", "Zuerst einen Staat wählen."))];
		if (Polity)
		{
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
			[MakeButton(FText::Format(LOCTEXT("BOpen", "Staatskasse eröffnen ({0})"), FText::FromString(Cur)), WithReg([PolityId](FKodBudgetRegistry& X) { X.OpenTreasury(PolityId, 0); }), true)];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		return Box;
	}

	if (Reg.GetTab() == EKodBudgetTab::Overview)
	{
		const int64 Outlays = V.Spending + V.Interest;
		const double Scale = static_cast<double>(FMath::Max<int64>(1, FMath::Max(FMath::Max(V.Revenue, Outlays), FMath::Max(V.Borrowed, V.DebtService))));
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("BBalanceHead", "Haushaltsbilanz {0} · {1}"), YearText(Year), FText::FromString(Cur)))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(8.f)
			[
				SNew(SVerticalBox)
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("BBar1", "I"), V.Revenue / Scale, true)]
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("BBar2", "II"), Outlays / Scale, false)]
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("BBar3", "III"), V.Borrowed / Scale, true)]
				+ SVerticalBox::Slot().AutoHeight()[Bar(LOCTEXT("BBar4", "IV"), V.DebtService / Scale, false)]
				+ SVerticalBox::Slot().AutoHeight().Padding(2.f, 4.f, 2.f, 0.f)
				[Note(LOCTEXT("BBarLegend", "I Einnahmen · II Ausgaben · III Neuverschuldung · IV Schuldendienst"))]
			]
		];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BDetails", "Details"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BRevenue", "Einnahmen"), Money(V.Revenue))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BSpending", "Ausgaben"), Money(Outlays))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BBalance", "Saldo"), Money(V.Balance, true), V.Balance < 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BDebt", "Staatsschuld"), Money(V.Debt + V.Arrears), V.Arrears > 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BService", "Schuldendienst"), Money(V.DebtService))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BCash", "Kasse"), Money(V.Cash))];
		if (V.Balance < 0)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("BDeficit", "Defizit finanziert durch Kasse und Anleihen ({0} aufgenommen){1}."), Money(V.Borrowed),
				V.Arrears > 0 ? FText::Format(LOCTEXT("BDeficitArrears", " sowie Rückstände {0}"), Money(V.Arrears)) : FText::GetEmpty()))];
		}
		if (V.bDefaulted)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("BDefaulted", "Zahlungsausfall: Rückstände bezahlen oder umschulden (Reiter Schulden)."), true)];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BActions", "Aktionen"))];
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("BActTaxes", "Steuern"), WithReg([](FKodBudgetRegistry& X) { X.SetTab(EKodBudgetTab::Taxes); }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("BActBonds", "Anleihen"), WithReg([](FKodBudgetRegistry& X) { X.SetTab(EKodBudgetTab::Debt); }))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("BActBudget", "Budget"), [Self, Redraw]() { Self->bBudEdit = !Self->bBudEdit; Redraw(); }, bBudEdit)];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("BActService", "Tilgung"), WithReg([PolityId](FKodBudgetRegistry& X) { X.ServiceDebt(PolityId); }))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];

		if (bBudEdit)
		{
			const FText State = !V.bHasBudget ? LOCTEXT("BNoBudget", "kein Budget") : V.bReleased ? LOCTEXT("BReleased", "beschlossen") : LOCTEXT("BDraft", "Entwurf");
			Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("BBudgetHead", "Budget {0} · {1}"), YearText(Year), State))];
			auto Step = [](int64 V) { return FMath::Max<int64>(1000000, V / 10); };
			auto EditRow = [&](const FText& Label, int64 Value, const FText& Extra, TFunction<void(int64)> Set)
			{
				Box->AddSlot().AutoHeight()
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().FillWidth(1.f)[Row(Label, Extra.IsEmpty() ? Money(Value) : FText::Format(LOCTEXT("BLineExtra", "{0} · {1}"), Money(Value), Extra))]
					+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(FText::FromString(TEXT("−")), [Set, Value, Step]() { Set(FMath::Max<int64>(0, Value - Step(Value))); })]
					+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(FText::FromString(TEXT("+")), [Set, Value, Step]() { Set(Value + Step(Value)); })]
				];
			};
			for (uint8 C = 0; C < KodSpend::Count; ++C)
			{
				const FText Extra = V.bReleased ? FText::Format(LOCTEXT("BAvail", "frei {0}"), Money(V.Available[C])) : FText::GetEmpty();
				EditRow(R::CategoryName(C), BudSpend[C], Extra, [Self, Redraw, C](int64 X) { Self->BudSpend[C] = X; Redraw(); });
			}
			EditRow(LOCTEXT("BPlanRevenue", "Geplante Einnahmen"), BudRevenue, FText::GetEmpty(), [Self, Redraw](int64 X) { Self->BudRevenue = X; Redraw(); });
			EditRow(LOCTEXT("BPlanBorrow", "Kreditrahmen"), BudBorrow, FText::GetEmpty(), [Self, Redraw](int64 X) { Self->BudBorrow = X; Redraw(); });
			int64 Total = 0;
			for (const int64 X : BudSpend)
			{
				Total += X;
			}
			const int64 Cover = V.Cash + BudRevenue + BudBorrow;
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("BCover", "Bedarf / Deckung"), FText::Format(LOCTEXT("BCoverVal", "{0} / {1}"), Money(Total + V.DebtService), Money(Cover)), Total + V.DebtService > Cover)];
			TSharedRef<SUniformGridPanel> Edit = SNew(SUniformGridPanel).SlotPadding(2.f);
			if (!V.bReleased)
			{
				Edit->AddSlot(0, 0)[MakeButton(LOCTEXT("BSave", "Entwurf speichern"), WithReg([Self, PolityId](FKodBudgetRegistry& X) { X.PlanBudget(PolityId, Self->BudSpend, Self->BudRevenue, Self->BudBorrow); }))];
			}
			else if (FKodAdministrationRegistry* Adm = VM.GetAdministrationRegistry())
			{
				const int64 Free = V.Available[KodSpend::Administration];
				Edit->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("BFund", "Verwaltung finanzieren ({0})"), Money(Free)),
					WithReg([PolityId, Adm, Free](FKodBudgetRegistry& X) { X.FundAdministration(PolityId, *Adm, Free); }), Free > 0)];
			}
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Edit];
		}
	}
	else if (Reg.GetTab() == EKodBudgetTab::Taxes)
	{
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("BTaxHead", "Steuern {0}"), YearText(Year)))];
		for (uint8 K = 0; K < KodTax::Count; ++K)
		{
			const int32 Rate = V.TaxRate[K];
			const int64 Base = V.Base[K];
			const FText RateLabel = V.Brackets[K] > 1 ? FText::Format(LOCTEXT("BProgressive", "progressiv bis {0}"), R::RateText(Rate)) : R::RateText(Rate);
			Box->AddSlot().AutoHeight()[Row(R::TaxName(K), FText::Format(LOCTEXT("BTaxRow", "{0} · Basis {1} · Ertrag {2}"), RateLabel,
				Base < 0 ? FText::FromString(TEXT("–")) : Money(Base), Money(V.RevenueByKind[K])))];
			TSharedRef<SUniformGridPanel> Edit = SNew(SUniformGridPanel).SlotPadding(2.f);
			const int32 Now = FMath::Max(Rate, 0);
			Edit->AddSlot(0, 0)[MakeButton(LOCTEXT("BRateDown", "−1 %"), WithReg([PolityId, K, Now](FKodBudgetRegistry& X) { X.SetTaxRate(PolityId, K, FMath::Max(0, Now - 100)); }))];
			Edit->AddSlot(1, 0)[MakeButton(LOCTEXT("BRateUp", "+1 %"), WithReg([PolityId, K, Now](FKodBudgetRegistry& X) { X.SetTaxRate(PolityId, K, FMath::Min(10000, Now + 100)); }))];
			const int64 B = FMath::Max<int64>(Base, 0);
			const int64 BStep = FMath::Max<int64>(10000000, B / 10);
			Edit->AddSlot(2, 0)[MakeButton(LOCTEXT("BBaseDown", "Basis −"), WithReg([PolityId, K, B, BStep](FKodBudgetRegistry& X) { X.SetTaxBase(PolityId, K, FMath::Max<int64>(0, B - BStep)); }))];
			Edit->AddSlot(3, 0)[MakeButton(LOCTEXT("BBaseUp", "Basis +"), WithReg([PolityId, K, B, BStep](FKodBudgetRegistry& X) { X.SetTaxBase(PolityId, K, B + BStep); }))];
			Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)[Edit];
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("BBaseNote", "Die Steuerbasis ist eine Eingabe, bis es ein Wirtschaftsmodell gibt. Eingezogen wird Satz × Basis × Steuerdurchsetzung der Verwaltung (F-12)."))];
		TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
		const FKodAdministrationRegistry* Adm = VM.GetAdministrationRegistry();
		Actions->AddSlot(0, 0)[MakeButton(V.bCollected ? FText::Format(LOCTEXT("BCollected", "Steuern {0} eingezogen"), YearText(Year)) : FText::Format(LOCTEXT("BCollect", "Steuern {0} einziehen"), YearText(Year)),
			WithReg([PolityId, Adm](FKodBudgetRegistry& X) { X.CollectTaxes(PolityId, Adm); }), !V.bCollected)];
		if (const FKodLegislationRegistry* Leg = VM.GetLegislationRegistry())
		{
			Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("BFromLaw", "Satz aus Gesetz (F-10)"), WithReg([PolityId, Leg](FKodBudgetRegistry& X) { X.SyncLegislation(PolityId, *Leg); }))];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BDebtHead", "Staatsschuld"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BBonds", "Anleihen"), Money(V.Debt))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BArrears", "Rückstände"), Money(V.Arrears), V.Arrears > 0)];
		Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("BServiceYear", "Schuldendienst {0}"), YearText(Year)), Money(V.DebtService))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("BCash2", "Kasse"), Money(V.Cash))];
		const FKodBondInfo* Sel = V.Bonds.FindByPredicate([this](const FKodBondInfo& B) { return B.Id == BudBond; });
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodBondInfo& B : V.Bonds)
		{
			const uint32 Id = B.Id;
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("BBondRow", "Anleihe {0} · {1} · {2} · bis {3} · {4}"), FText::AsNumber(Id), Money(B.Outstanding + B.Arrears), R::RateText(B.CouponBp),
				R::DateText(B.Maturity), R::StatusText(B.Status)), [Self, Redraw, Id]() { Self->BudBond = Id; Redraw(); }, Sel && Sel->Id == Id)];
		}
		if (V.Bonds.Num() == 0)
		{
			List->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("BNoBonds", "Noch keine Anleihen."))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BBondsHead", "Anleihen"))];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[List];
		if (Sel && Sel->IsOpen())
		{
			const uint32 Id = Sel->Id;
			const int64 Out = Sel->Outstanding;
			const int64 Arr = Sel->Arrears;
			const int64 Cash = V.Cash;
			TSharedRef<SUniformGridPanel> Bond = SNew(SUniformGridPanel).SlotPadding(2.f);
			if (Arr > 0)
			{
				Bond->AddSlot(0, 0)[MakeButton(LOCTEXT("BPayArrears", "Rückstände zahlen"), WithReg([Id, Arr, Cash](FKodBudgetRegistry& X) { X.Repay(Id, FMath::Min(Arr, Cash), true); }))];
			}
			else
			{
				Bond->AddSlot(0, 0)[MakeButton(LOCTEXT("BRepay", "Sondertilgung"), WithReg([Id, Out, Cash](FKodBudgetRegistry& X) { X.Repay(Id, FMath::Min(Out, Cash), false); }))];
			}
			Bond->AddSlot(1, 0)[MakeButton(LOCTEXT("BRestructure", "Umschulden (−20 %)"), WithReg([Self, Id](FKodBudgetRegistry& X)
			{
				uint32 New = 0;
				if (X.Restructure(Id, 300, 20, 2000, &New))
				{
					Self->BudBond = New;
				}
			}))];
			Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Bond];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BNewBond", "Anleihe ausgeben"))];
		TSharedRef<SUniformGridPanel> Terms = SNew(SUniformGridPanel).SlotPadding(2.f);
		Terms->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("BPrincipal", "Betrag {0}"), Money(BudPrincipal)), [Self, Redraw]() { Self->BudPrincipal = Self->BudPrincipal >= 500000000 ? 10000000 : Self->BudPrincipal * 2; Redraw(); })];
		Terms->AddSlot(1, 0)[MakeButton(FText::Format(LOCTEXT("BCoupon", "Kupon {0}"), R::RateText(BudCoupon)), [Self, Redraw]() { Self->BudCoupon = Self->BudCoupon >= 1000 ? 200 : Self->BudCoupon + 50; Redraw(); })];
		Terms->AddSlot(2, 0)[MakeButton(FText::Format(LOCTEXT("BYears", "{0} Jahre"), FText::AsNumber(BudYears)), [Self, Redraw]()
		{
			static const int32 Steps[] = {1, 5, 10, 20, 30};
			int32 i = 0;
			while (i < 5 && Steps[i] <= Self->BudYears) ++i;
			Self->BudYears = Steps[i % 5];
			Redraw();
		})];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Terms];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[MakeButton(LOCTEXT("BIssue", "Anleihe ausgeben"), WithReg([Self, PolityId](FKodBudgetRegistry& X)
		{
			uint32 Id = 0;
			if (X.IssueBond(PolityId, Self->BudPrincipal, Self->BudCoupon, Self->BudYears, &Id))
			{
				Self->BudBond = Id;
			}
		}))];
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("BIssueNote", "Neue Anleihen nur im Kreditrahmen des beschlossenen Budgets; Kupons jährlich, Tilgung bei Fälligkeit."))];
		if (V.Schedule.Num() > 0)
		{
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("BSchedule", "Schuldenplan"))];
			for (int32 i = 0; i < V.Schedule.Num() && i < 5; ++i)
			{
				const FKodPaymentInfo& P = V.Schedule[i];
				Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("BPayDate", "{0} · Anleihe {1}"), R::DateText(P.Date), FText::AsNumber(P.Bond)), Money(P.Interest + P.Principal))];
			}
		}
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("BJournal", "Journal ({0} Buchungen)"), FText::AsNumber(V.JournalCount)))];
		for (int32 i = V.Journal.Num() - 1, Shown = 0; i >= 0 && Shown < 6; --i, ++Shown)
		{
			const FKodEntryInfo& E = V.Journal[i];
			const FText Line = FText::Format(LOCTEXT("BEntry", "{0} · {1} · {2} · {3}{4}"), R::DateText(E.Date), R::SourceText(E.Source), Money(E.Amount), FText::FromString(E.Memo),
				E.bReversed ? LOCTEXT("BReversedMark", " (storniert)") : FText::GetEmpty());
			if (E.Source == TEXT("spending") && !E.bReversed)
			{
				const uint32 Id = E.Id;
				Box->AddSlot().AutoHeight()
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[Note(Line)]
					+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("BStorno", "Storno"), WithReg([Id](FKodBudgetRegistry& X) { X.Reverse(Id, TEXT("Storno im Haushaltspanel")); }))]
				];
			}
			else
			{
				Box->AddSlot().AutoHeight()[Note(Line)];
			}
		}
		const bool bSandbox = V.bSandbox;
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f)
		[MakeButton(bSandbox ? LOCTEXT("BSandboxMode", "Modus: Sandbox") : LOCTEXT("BRealismMode", "Modus: Realismus"),
			WithReg([bSandbox](FKodBudgetRegistry& X) { X.SetSandbox(!bSandbox, bSandbox ? TEXT("Zurück zum Realismus") : TEXT("Sandbox im Haushaltspanel")); }), bSandbox)];
	}

	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
	}
	// "Haushalt beschließen": saves the draft lines and releases the budget if it is financed.
	Box->AddSlot().AutoHeight().Padding(0.f, 10.f, 0.f, 0.f)
	[
		MakeButton(V.bReleased ? FText::Format(LOCTEXT("BDone", "Haushalt {0} beschlossen"), YearText(Year)) : FText::Format(LOCTEXT("BDecide", "Haushalt {0} beschließen"), YearText(Year)),
			WithReg([Self, PolityId](FKodBudgetRegistry& X)
			{
				if (X.PlanBudget(PolityId, Self->BudSpend, Self->BudRevenue, Self->BudBorrow))
				{
					X.ReleaseBudget(PolityId);
				}
			}), !V.bReleased)
	];
	return Box;
}

// ---------------------------------------------------------------- F-19 population panel

void SKodAtlasPanel::SetPopulationOpen(bool bOpen)
{
	bPopulation = bOpen;
	bMarket = bMarket && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetPopulationTexts() const
{
	TArray<FText> Out;
	const FKodPopulationRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetPopulationRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Reg || !Polities)
	{
		return Out;
	}
	const uint32 PolityId = Polities->GetActive();
	const FKodPopulationView All = Reg->View(PolityId);
	if (All.Regions.IsEmpty())
	{
		return Out;
	}
	const FKodPopulationView V = Reg->GetRegion() && All.FindRegion(Reg->GetRegion()) ? Reg->View(PolityId, Reg->GetRegion()) : All;
	using R = FKodPopulationRegistry;
	const bool bClosed = V.LastYear.End >= 0;
	const FText None = FText::FromString(TEXT("–"));
	Out.Add(R::PersonsText(static_cast<int64>(V.Population)));
	Out.Add(bClosed ? R::PerMilleText(V.LastYear.BirthRate) : None);
	Out.Add(bClosed ? R::PerMilleText(V.LastYear.DeathRate) : None);
	Out.Add(bClosed ? R::PersonsText(V.LastYear.NetMigration, true) : None);
	Out.Add(R::ShareText(V.UrbanBp));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildPopulationPanel() const
{
	using R = FKodPopulationRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodPopulationRegistry& Reg = *VM.GetPopulationRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodPopulationView All = Reg.View(PolityId);
	const uint32 RegionId = Reg.GetRegion() && All.FindRegion(Reg.GetRegion()) ? Reg.GetRegion() : 0;
	const FKodPopulationView V = RegionId ? Reg.View(PolityId, RegionId) : All;
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodPopulationRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodPopulationRegistry* X = P->GetPopulationRegistry()) Body(*X); };
	};
	auto Redraw = [Self]() { Self->Rebuild(); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	auto Persons = [](uint64 N) { return R::PersonsText(static_cast<int64>(N)); };
	auto YearText = [](int32 Y) { return FText::AsNumber(Y, &FNumberFormattingOptions::DefaultNoGrouping()); };
	auto RegionName = [&All](uint32 Id)
	{
		if (Id == KodPop::Abroad)
		{
			return LOCTEXT("PopAbroad", "Ausland");
		}
		const FKodPopRegionInfo* Info = All.FindRegion(Id);
		return Info ? FText::FromString(Info->Name) : FText::AsNumber(Id, &FNumberFormattingOptions::DefaultNoGrouping());
	};
	auto Share = [](uint64 Part, uint64 Whole) { return Whole ? static_cast<int32>(Part * 10000 / Whole) : 0; };

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("PopTitle", "Bevölkerung")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetPopulationOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("PopTabDemo", "Demografie"), LOCTEXT("PopTabMigration", "Migration"), LOCTEXT("PopTabJobs", "Berufe")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodPopulationRegistry& X) { X.SetTab(static_cast<EKodPopulationTab>(T)); }), Reg.GetTab() == static_cast<EKodPopulationTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!Polity || All.Regions.IsEmpty())
	{
		// Empty state: register the provinces of the polity with model cohorts (estimated).
		const TArray<FKodPopRegionSeed> Seeds = Polity ? VM.PopulationSeeds(PolityId) : TArray<FKodPopRegionSeed>();
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopNoData", "Keine Bevölkerungsdaten"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(!Polity ? LOCTEXT("PopNoPolity", "Zuerst einen Staat wählen.")
			: Seeds.IsEmpty() ? FText::Format(LOCTEXT("PopNoProvinces", "{0} hat keine Provinzen. Bevölkerung gibt es erst mit Staatsgebiet."), FText::FromString(Polity->Name))
			: FText::Format(LOCTEXT("PopRegister", "{0} hat {1} Provinzen. Erfassen übernimmt die Einwohner aus der Karte (F-04) und verteilt sie nach der Modellannahme auf Alter, Stadt/Land und Berufe. Alle Werte sind als geschätzt markiert."),
				FText::FromString(Polity->Name), FText::AsNumber(Seeds.Num())))];
		if (Polity && !Seeds.IsEmpty())
		{
			const int32 MapYear = VM.GetYear();
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
			[MakeButton(FText::Format(LOCTEXT("PopRegisterBtn", "Provinzen erfassen ({0})"), FText::AsNumber(Seeds.Num())),
				WithReg([PolityId, Seeds, MapYear](FKodPopulationRegistry& X) { X.RegisterFromMap(PolityId, Seeds, MapYear); }), true)];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		return Box;
	}

	// Scope: whole polity or one region; the region list switches it.
	Box->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 4.f)
	[Note(FText::Format(LOCTEXT("PopScope", "{0} · Stand {1}{2}"), RegionId ? RegionName(RegionId) : FText::FromString(Polity->Name), YearText(V.Year),
		V.bEstimated ? LOCTEXT("PopEstimated", " · geschätzt") : LOCTEXT("PopSurveyed", " · erhoben")))];
	if (bPopRegions)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopRegions", "Regionen"))];
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		List->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[MakeButton(FText::Format(LOCTEXT("PopWhole", "Ganzer Staat · {0}"), Persons(All.Population)), WithReg([](FKodPopulationRegistry& X) { X.SetRegion(0); }), RegionId == 0)];
		for (const FKodPopRegionInfo& Info : All.Regions)
		{
			const uint32 Id = Info.Id;
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("PopRegionRow", "{0} · {1} · {2} ‰ Geburten"), FText::FromString(Info.Name), Persons(Info.Population), FText::AsNumber(Info.BirthRate)),
				WithReg([Id](FKodPopulationRegistry& X) { X.SetRegion(Id); }), RegionId == Id)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[List];
	}

	const bool bClosed = V.LastYear.End >= 0;
	const FText None = FText::FromString(TEXT("–"));
	if (Reg.GetTab() == EKodPopulationTab::Demography)
	{
		// Age pyramid of the mockup: oldest band on top, men left (blue), women right (red).
		uint64 Max = 1;
		for (int32 i = 0; i < KodPop::AgeBands; ++i)
		{
			Max = FMath::Max(Max, FMath::Max(V.Males[i], V.Females[i]));
		}
		auto Half = [](float Fill, const FLinearColor& Color, bool bRight)
		{
			const float F = FMath::Clamp(Fill, 0.f, 1.f);
			TSharedRef<SHorizontalBox> H = SNew(SHorizontalBox);
			TSharedRef<SWidget> Bar = SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(Color);
			if (bRight)
			{
				H->AddSlot().FillWidth(FMath::Max(F, 0.0001f))[Bar];
				H->AddSlot().FillWidth(FMath::Max(1.f - F, 0.0001f))[SNullWidget::NullWidget];
			}
			else
			{
				H->AddSlot().FillWidth(FMath::Max(1.f - F, 0.0001f))[SNullWidget::NullWidget];
				H->AddSlot().FillWidth(FMath::Max(F, 0.0001f))[Bar];
			}
			return H;
		};
		TSharedRef<SVerticalBox> Pyramid = SNew(SVerticalBox);
		for (int32 i = KodPop::AgeBands - 1; i >= 0; --i)
		{
			Pyramid->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SBox).HeightOverride(14.f)
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().FillWidth(1.f)[Half(static_cast<float>(static_cast<double>(V.Males[i]) / Max), FLinearColor(0.45f, 0.56f, 0.64f, 1.f), false)]
					+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f)
					[SNew(SBox).WidthOverride(38.f).HAlign(HAlign_Center)[SNew(STextBlock).Text(R::AgeBandName(i)).Font(KodStyle::Font(8)).ColorAndOpacity(KodStyle::TextDim)]]
					+ SHorizontalBox::Slot().FillWidth(1.f)[Half(static_cast<float>(static_cast<double>(V.Females[i]) / Max), FLinearColor(0.72f, 0.48f, 0.47f, 1.f), true)]
				]
			];
		}
		uint64 Men = 0, Women = 0;
		for (int32 i = 0; i < KodPop::AgeBands; ++i)
		{
			Men += V.Males[i];
			Women += V.Females[i];
		}
		Pyramid->AddSlot().AutoHeight().Padding(2.f, 4.f, 2.f, 0.f)
		[Note(FText::Format(LOCTEXT("PopSexes", "Männer {0} · Frauen {1}"), Persons(Men), Persons(Women)))];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopAges", "Altersverteilung"))];
		Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
		[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(8.f)[Pyramid]];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopDetails", "Details"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopInhabitants", "Einwohner"), Persons(V.Population))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopBirthRate", "Geburtenrate"), bClosed ? R::PerMilleText(V.LastYear.BirthRate) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopDeathRate", "Sterberate"), bClosed ? R::PerMilleText(V.LastYear.DeathRate) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopNetMigration", "Nettozuwanderung"), bClosed ? R::PersonsText(V.LastYear.NetMigration, true) : None, bClosed && V.LastYear.NetMigration < 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopUrban", "Urbanisierung"), R::ShareText(V.UrbanBp))];
		if (!bClosed)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("PopNoYear", "Raten gelten für das abgeschlossene Vorjahr; noch kein Jahr abgeschlossen."))];
		}
	}
	else if (Reg.GetTab() == EKodPopulationTab::Migration)
	{
		const FKodDemographicFlow& F = V.LastYear;
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("PopFlowHead", "Wanderung {0}"), YearText(V.Year - 1)))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopInExt", "Zuwanderung aus dem Ausland"), bClosed ? Persons(F.InExternal) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopOutExt", "Abwanderung ins Ausland"), bClosed ? Persons(F.OutExternal) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopInInt", "Binnenzuzug"), bClosed ? Persons(F.InInternal) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopOutInt", "Binnenwegzug"), bClosed ? Persons(F.OutInternal) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopNet", "Nettozuwanderung"), bClosed ? R::PersonsText(F.NetMigration, true) : None, bClosed && F.NetMigration < 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopUrbanised", "In Städte gezogen"), bClosed ? Persons(F.Urbanised) : None)];
		if (!RegionId)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("PopNationalNote", "Für den ganzen Staat hebt sich die Binnenwanderung auf; Nettozuwanderung ist nur der Saldo mit dem Ausland."))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopRecent", "Letzte Wanderungen"))];
		TSharedRef<SVerticalBox> Recent = SNew(SVerticalBox);
		for (const FKodMigrationInfo& M : V.Migrations)
		{
			Recent->AddSlot().AutoHeight()[Note(FText::Format(LOCTEXT("PopMigRow", "{0} · {1} → {2} · {3}"), YearText(M.Year), RegionName(M.From), RegionName(M.To), Persons(M.Amount)))];
		}
		if (V.Migrations.IsEmpty())
		{
			Recent->AddSlot().AutoHeight()[Note(LOCTEXT("PopNoMig", "Noch keine Wanderungen."))];
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Recent];
		// Command: move people from the selected region to a target region or abroad, or let people immigrate.
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopMove", "Wanderung anordnen"))];
		if (!RegionId)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("PopPickRegion", "Unter Regionen eine Herkunftsregion wählen."))];
		}
		else
		{
			TArray<uint32> Targets;
			for (const FKodPopRegionInfo& Info : All.Regions)
			{
				if (Info.Id != RegionId)
				{
					Targets.Add(Info.Id);
				}
			}
			Targets.Add(KodPop::Abroad);
			const uint32 Target = Targets.Contains(PopTarget) ? PopTarget : Targets[0];
			const int32 Next = (Targets.IndexOfByKey(Target) + 1) % Targets.Num();
			const uint32 NextTarget = Targets[Next];
			const int64 Amount = PopAmount;
			auto Step = [](int64 X) { return FMath::Max<int64>(1000, X / 2); };
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopFrom", "Von"), RegionName(RegionId))];
			Box->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[Row(LOCTEXT("PopTo", "Nach"), RegionName(Target))]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(LOCTEXT("PopNextTarget", "Wechseln"), [Self, Redraw, NextTarget]() { Self->PopTarget = NextTarget; Redraw(); })]
			];
			Box->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[Row(LOCTEXT("PopAmount", "Personen"), Persons(static_cast<uint64>(Amount)))]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(FText::FromString(TEXT("−")), [Self, Redraw, Amount, Step]() { Self->PopAmount = FMath::Max<int64>(1000, Amount - Step(Amount)); Redraw(); })]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(FText::FromString(TEXT("+")), [Self, Redraw, Amount, Step]() { Self->PopAmount = Amount + Step(Amount); Redraw(); })]
			];
			TSharedRef<SUniformGridPanel> Move = SNew(SUniformGridPanel).SlotPadding(2.f);
			Move->AddSlot(0, 0)[MakeButton(LOCTEXT("PopDoMove", "Umsiedeln"), WithReg([RegionId, Target, Amount](FKodPopulationRegistry& X) { X.Migrate(RegionId, Target, static_cast<uint64>(Amount)); }), true)];
			Move->AddSlot(1, 0)[MakeButton(LOCTEXT("PopDoImmigrate", "Zuwanderung"), WithReg([RegionId, Amount](FKodPopulationRegistry& X) { X.Migrate(KodPop::Abroad, RegionId, static_cast<uint64>(Amount)); }))];
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Move];
		}
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopLabour", "Arbeitskräfte"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopLabourForce", "Erwerbspersonen"), FText::Format(LOCTEXT("PopShareOf", "{0} · {1}"), Persons(V.LabourForce), R::ShareText(Share(V.LabourForce, V.Population))))];
		const uint64 Unemployed = V.Occupations[4];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopUnemployment", "Arbeitslosenquote"), R::ShareText(Share(Unemployed, V.LabourForce)), V.LabourForce && Unemployed * 10 > V.LabourForce)];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopJobs", "Berufe"))];
		for (int32 O = 0; O < KodPop::Occupations; ++O)
		{
			Box->AddSlot().AutoHeight()[Row(R::OccupationName(O), FText::Format(LOCTEXT("PopShareOf2", "{0} · {1}"), Persons(V.Occupations[O]), R::ShareText(Share(V.Occupations[O], V.Population))))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopEducation", "Bildung"))];
		for (int32 E = 0; E < KodPop::Educations; ++E)
		{
			Box->AddSlot().AutoHeight()[Row(R::EducationName(E), FText::Format(LOCTEXT("PopShareOf3", "{0} · {1}"), Persons(V.Education[E]), R::ShareText(Share(V.Education[E], V.Population))))];
		}
		if (FKodBudgetRegistry* Bud = VM.GetBudgetRegistry())
		{
			const bool bTreasury = Bud->View(PolityId).bOpen;
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
			[MakeButton(FText::Format(LOCTEXT("PopTaxBase", "Einkommen {0} als Steuerbasis (F-15)"), YearText(V.Year)),
				WithReg([PolityId, Bud](FKodPopulationRegistry& X) { X.SyncBudget(PolityId, *Bud); }), bTreasury)];
			if (!bTreasury)
			{
				Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("PopNoTreasury", "Ohne Staatskasse (F-15) gibt es keine Steuerbasis."))];
			}
		}
	}

	Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopActions", "Aktionen"))];
	TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
	Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("PopActAges", "Alter"), WithReg([](FKodPopulationRegistry& X) { X.SetTab(EKodPopulationTab::Demography); }), Reg.GetTab() == EKodPopulationTab::Demography)];
	Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("PopActJobs", "Berufe"), WithReg([](FKodPopulationRegistry& X) { X.SetTab(EKodPopulationTab::Occupations); }), Reg.GetTab() == EKodPopulationTab::Occupations)];
	Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("PopActMigration", "Migration"), WithReg([](FKodPopulationRegistry& X) { X.SetTab(EKodPopulationTab::Migration); }), Reg.GetTab() == EKodPopulationTab::Migration)];
	Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("PopActRegions", "Regionen"), [Self, Redraw]() { Self->bPopRegions = !Self->bPopRegions; Redraw(); }, bPopRegions)];
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
	Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
	[MakeButton(FText::Format(LOCTEXT("PopAdvance", "Jahr {0} abschließen"), YearText(V.Year)), WithReg([](FKodPopulationRegistry& X) { X.AdvanceYear(); }))];
	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
	}

	if (bPopDetails)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("PopMore", "Bevölkerungsdetails"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopUrbanPersons", "Stadtbevölkerung"), Persons(V.Urban))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopHouseholds", "Haushalte"), Persons(V.Households))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopIncome", "Haushaltseinkommen / Jahr"), FKodBudgetRegistry::MoneyText(V.Income, FKodBudgetRegistry::DefaultCurrency))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopWealth", "Vermögen"), FKodBudgetRegistry::MoneyText(V.Wealth, FKodBudgetRegistry::DefaultCurrency))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopLiving", "Lebensstandard"), V.LivingStandard > 0
			? FText::Format(LOCTEXT("PopLivingVal", "{0} % des Existenzminimums"), FText::AsNumber(V.LivingStandard)) : None, V.LivingStandard > 0 && V.LivingStandard < 100)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopBirths", "Geburten / Sterbefälle Vorjahr"), bClosed
			? FText::Format(LOCTEXT("PopBD", "{0} / {1}"), Persons(V.LastYear.Births), Persons(V.LastYear.Deaths)) : None)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("PopProvenance", "Kennzeichen"), V.bEstimated ? LOCTEXT("PopMarkEst", "geschätzt") : LOCTEXT("PopMarkSur", "erhoben"))];
		for (const FString& Src : V.Sources)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("PopSource", "Quelle: {0}"), FText::FromString(Src)))];
		}
		if (V.Errors > 0)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("PopErrors", "{0} Invariantenfehler"), FText::AsNumber(V.Errors)), true)];
		}
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 8.f, 0.f, 0.f)
	[MakeButton(LOCTEXT("PopDetailsBtn", "Bevölkerungsdetails"), [Self, Redraw]() { Self->bPopDetails = !Self->bPopDetails; Redraw(); }, bPopDetails)];
	return Box;
}

// ---------------------------------------------------------------- F-16 market panel

void SKodAtlasPanel::SetMarketOpen(bool bOpen)
{
	bMarket = bOpen;
	bSettlement = bSettlement && !bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetMarketTexts() const
{
	TArray<FText> Out;
	const FKodMarketRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetMarketRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Reg || !Polities)
	{
		return Out;
	}
	const uint32 PolityId = Polities->GetActive();
	const FKodMarketView All = Reg->View(PolityId);
	if (All.Markets.IsEmpty())
	{
		return Out;
	}
	const uint32 MarketId = Reg->GetMarket() && All.FindMarket(Reg->GetMarket()) ? Reg->GetMarket() : 0;
	const FKodMarketView V = MarketId ? Reg->View(PolityId, MarketId) : All;
	using R = FKodMarketRegistry;
	for (int32 i = 0; i < 3 && i < V.Commodities.Num(); ++i)
	{
		const FKodCommodityInfo& C = V.Commodities[i];
		const FKodCommoditySituation* S = V.Situation(C.Id);
		Out.Add(R::PriceText(S ? S->Price : C.BasePrice, C.Unit));
	}
	const uint32 Sel = Reg->GetCommodity() && V.FindCommodity(Reg->GetCommodity()) ? Reg->GetCommodity() : (V.Commodities.IsEmpty() ? 0 : V.Commodities[0].Id);
	const FKodCommodityInfo* C = V.FindCommodity(Sel);
	const FKodCommoditySituation* S = V.Situation(Sel);
	const FString Unit = C ? C->Unit : FString();
	Out.Add(R::UnitsText(S ? S->Demand : 0, Unit));
	Out.Add(R::UnitsText(S ? S->Stock : 0, Unit));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildMarketPanel() const
{
	using R = FKodMarketRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodMarketRegistry& Reg = *VM.GetMarketRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodMarketView All = Reg.View(PolityId);
	const uint32 MarketId = Reg.GetMarket() && All.FindMarket(Reg.GetMarket()) ? Reg.GetMarket() : 0;
	const FKodMarketView V = MarketId ? Reg.View(PolityId, MarketId) : All;
	const uint32 Sel = Reg.GetCommodity() && V.FindCommodity(Reg.GetCommodity()) ? Reg.GetCommodity() : (V.Commodities.IsEmpty() ? 0 : V.Commodities[0].Id);
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodMarketRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodMarketRegistry* X = P->GetMarketRegistry()) Body(*X); };
	};
	auto Redraw = [Self]() { Self->Rebuild(); };
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	// Barter scope: prices relative to the numeraire commodity.
	const FKodMarketInfo* ScopeMarket = MarketId ? All.FindMarket(MarketId) : (All.Markets.IsEmpty() ? nullptr : &All.Markets[0]);
	const bool bMoney = !ScopeMarket || ScopeMarket->bMoney;
	const FKodCommodityInfo* Num = V.FindCommodity(V.Numeraire);
	const FKodCommoditySituation* NumS = V.Situation(V.Numeraire);
	const int64 NumPrice = NumS ? NumS->Price : (Num ? Num->BasePrice : 0);
	const FString NumName = Num ? Num->Name : FString();
	auto Price = [bMoney, NumPrice, NumName](int64 P, const FString& Unit) { return R::PriceText(P, Unit, bMoney, NumPrice, NumName); };
	auto MarketName = [&All](uint32 Id) { const FKodMarketInfo* M = All.FindMarket(Id); return M ? FText::FromString(M->Name) : FText::AsNumber(Id, &FNumberFormattingOptions::DefaultNoGrouping()); };

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("MktTitle", "Waren & Märkte")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetMarketOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("MktTabGoods", "Waren"), LOCTEXT("MktTabPrices", "Preise"), LOCTEXT("MktTabStocks", "Bestände")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodMarketRegistry& X) { X.SetTab(static_cast<EKodMarketTab>(T)); }), Reg.GetTab() == static_cast<EKodMarketTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!Polity || All.Markets.IsEmpty())
	{
		// Empty state: open markets on the population regions or provinces with the game's commodity catalogue.
		const TArray<FKodMarketSeed> Seeds = Polity ? VM.MarketSeeds(PolityId) : TArray<FKodMarketSeed>();
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktNone", "Keine Märkte"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(!Polity ? LOCTEXT("MktNoPolity", "Zuerst einen Staat wählen.")
			: Seeds.IsEmpty() ? FText::Format(LOCTEXT("MktNoRegions", "{0} hat keine Provinzen und keine Bevölkerungsregionen. Märkte gibt es erst mit Staatsgebiet."), FText::FromString(Polity->Name))
			: FText::Format(LOCTEXT("MktOpenNote", "Eröffnet {1} Regionalmärkte für {0}, verbunden zu einer Kette, mit dem Warenkatalog des Spiels (Spielpreise in KDS, keine historischen Preise). Lager starten leer; Angebot kommt aus Produktion und Import."),
				FText::FromString(Polity->Name), FText::AsNumber(Seeds.Num())))];
		if (Polity && !Seeds.IsEmpty())
		{
			const int32 MapYear = VM.GetYear();
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
			[MakeButton(FText::Format(LOCTEXT("MktOpen", "Märkte eröffnen ({0})"), FText::AsNumber(Seeds.Num())),
				WithReg([PolityId, Seeds, MapYear](FKodMarketRegistry& X) { X.OpenMarkets(PolityId, Seeds, MapYear); }), true)];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		return Box;
	}

	Box->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 4.f)
	[Note(FText::Format(LOCTEXT("MktScope", "{0} · {1} · {2}"), MarketId ? MarketName(MarketId) : FText::Format(LOCTEXT("MktAll", "Alle Märkte von {0}"), FText::FromString(Polity->Name)),
		R::PeriodText(V.Year, V.Month), bMoney ? LOCTEXT("MktMoney", "Geldwirtschaft") : FText::Format(LOCTEXT("MktBarter", "Tauschhandel (in {0})"), FText::FromString(NumName))))];

	const FKodCommodityInfo* SelC = V.FindCommodity(Sel);
	const FKodCommoditySituation* SelS = V.Situation(Sel);
	const FString SelUnit = SelC ? SelC->Unit : FString();
	if (Reg.GetTab() == EKodMarketTab::Goods)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktOverview", "Übersicht / Auswahl"))];
		TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodCommodityInfo& C : V.Commodities)
		{
			const uint32 Id = C.Id;
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("MktPick", "{0} · {1}  ›"), FText::FromString(C.Name), R::CategoryName(C.Category)), WithReg([Id](FKodMarketRegistry& X) { X.SetCommodity(Id); }), Id == Sel)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[List];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktDetails", "Details"))];
		for (int32 i = 0; i < 3 && i < V.Commodities.Num(); ++i)
		{
			const FKodCommodityInfo& C = V.Commodities[i];
			const FKodCommoditySituation* S = V.Situation(C.Id);
			Box->AddSlot().AutoHeight()[Row(FText::FromString(C.Name), Price(S ? S->Price : C.BasePrice, C.Unit))];
		}
		Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("MktCurrentDemand", "Nachfrage {0} (laufender Monat)"), SelC ? FText::FromString(SelC->Name) : FText::GetEmpty()), R::UnitsText(SelS ? SelS->Demand : 0, SelUnit))];
		Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("MktStock", "Lagerbestand {0}"), SelC ? FText::FromString(SelC->Name) : FText::GetEmpty()), R::UnitsText(SelS ? SelS->Stock : 0, SelUnit),
			SelS && SelS->Last.Unmet > 0)];
		if (SelS && SelS->Last.Unmet > 0)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("MktShortage", "Knappheit im Vormonat: {0} ungedeckt."), R::UnitsText(SelS->Last.Unmet, SelUnit)), true)];
		}
	}
	else if (Reg.GetTab() == EKodMarketTab::Prices)
	{
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("MktPriceHead", "Preise {0}"), R::PeriodText(V.Year, V.Month)))];
		for (const FKodCommodityInfo& C : V.Commodities)
		{
			const FKodCommoditySituation* S = V.Situation(C.Id);
			const int64 P = S ? S->Price : C.BasePrice;
			const int64 Prev = S && S->PreviousPrice > 0 ? S->PreviousPrice : P;
			const int64 Bp = Prev ? (P - Prev) * 10000 / Prev : 0;
			Box->AddSlot().AutoHeight()[Row(FText::FromString(C.Name), FText::Format(LOCTEXT("MktPriceRow", "{0} · {1} · Basis {2}"), Price(P, C.Unit), R::ChangeText(Bp), Price(C.BasePrice, C.Unit)), Bp > 500)];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktIndexHead", "Warenkorb"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktIndex", "Preisindex (Basis 100)"), R::IndexText(V.Index))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktInflation", "Inflation zum Vormonat"), R::ChangeText(V.InflationBp), V.InflationBp > 200)];
		FString Trend;
		for (const FKodIndexPoint& P : V.History)
		{
			Trend += FString::Printf(TEXT("%s%s"), Trend.IsEmpty() ? TEXT("") : TEXT(" · "), *R::IndexText(P.Index).ToString());
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(Trend.IsEmpty() ? LOCTEXT("MktNoHistory", "Noch kein Monat abgerechnet.") : FText::Format(LOCTEXT("MktTrend", "Verlauf: {0}"), FText::FromString(Trend)))];
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("MktPriceRule", "Preise folgen Angebot und Nachfrage gedämpft: höchstens ±10 % je Monat, zwischen einem Zehntel und dem Zehnfachen des Basispreises."))];
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktStocksHead", "Lager · Angebot · Nachfrage"))];
		for (const FKodCommodityInfo& C : V.Commodities)
		{
			const FKodCommoditySituation* S = V.Situation(C.Id);
			Box->AddSlot().AutoHeight()[Row(FText::FromString(C.Name), FText::Format(LOCTEXT("MktStockRow", "{0} · +{1} · −{2}"), R::UnitsText(S ? S->Stock : 0, C.Unit),
				FText::AsNumber(S ? S->Supply : 0), FText::AsNumber(S ? S->Demand : 0)))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("MktOrderHead", "Order {0}"), SelC ? FText::FromString(SelC->Name) : FText::GetEmpty()))];
		if (!MarketId)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(LOCTEXT("MktPickMarket", "Unter „Markt analysieren“ einen Regionalmarkt wählen."))];
		}
		else if (SelC)
		{
			const int64 Amount = MktAmount;
			auto Step = [](int64 X) { return FMath::Max<int64>(100, X / 2); };
			Box->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[Row(LOCTEXT("MktAmount", "Menge"), R::UnitsText(static_cast<uint64>(Amount), SelUnit))]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(FText::FromString(TEXT("−")), [Self, Redraw, Amount, Step]() { Self->MktAmount = FMath::Max<int64>(100, Amount - Step(Amount)); Redraw(); })]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(FText::FromString(TEXT("+")), [Self, Redraw, Amount, Step]() { Self->MktAmount = Amount + Step(Amount); Redraw(); })]
			];
			TSharedRef<SUniformGridPanel> Orders = SNew(SUniformGridPanel).SlotPadding(2.f);
			const uint64 U = static_cast<uint64>(Amount);
			Orders->AddSlot(0, 0)[MakeButton(LOCTEXT("MktProduce", "Produktion"), WithReg([MarketId, Sel, U](FKodMarketRegistry& X) { X.Supply(MarketId, Sel, U, KodMkt::Production); }))];
			Orders->AddSlot(1, 0)[MakeButton(LOCTEXT("MktImport", "Import"), WithReg([MarketId, Sel, U](FKodMarketRegistry& X) { X.Supply(MarketId, Sel, U, KodMkt::Import); }))];
			Orders->AddSlot(0, 1)[MakeButton(LOCTEXT("MktStateDemand", "Staatsbedarf"), WithReg([MarketId, Sel, U](FKodMarketRegistry& X) { X.Demand(MarketId, Sel, U, KodMkt::State); }))];
			Orders->AddSlot(1, 1)[MakeButton(LOCTEXT("MktExport", "Export"), WithReg([MarketId, Sel, U](FKodMarketRegistry& X) { X.Demand(MarketId, Sel, U, KodMkt::Export); }))];
			const FKodMarketInfo* Here = All.FindMarket(MarketId);
			if (Here && !Here->Access.IsEmpty())
			{
				const uint32 To = Here->Access[0];
				Orders->AddSlot(0, 2)[MakeButton(FText::Format(LOCTEXT("MktShip", "Versand nach {0}"), MarketName(To)), WithReg([MarketId, To, Sel, U](FKodMarketRegistry& X) { X.Ship(MarketId, To, Sel, U); }))];
			}
			if (FKodPopulationRegistry* Pop = VM.GetPopulationRegistry())
			{
				Orders->AddSlot(1, 2)[MakeButton(LOCTEXT("MktHouseholds", "Haushaltsbedarf (F-19)"), WithReg([PolityId, Pop](FKodMarketRegistry& X) { X.SyncPopulation(PolityId, *Pop); }))];
			}
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Orders];
		}
	}

	Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktActions", "Aktionen"))];
	TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
	for (int32 i = 0; i < V.Commodities.Num() && i < 6; ++i)
	{
		const uint32 Id = V.Commodities[i].Id;
		Actions->AddSlot(i % 2, i / 2)[MakeButton(FText::FromString(V.Commodities[i].Name), WithReg([Id](FKodMarketRegistry& X) { X.SetCommodity(Id); X.SetTab(EKodMarketTab::Goods); }), Id == Sel)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
	Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
	[MakeButton(FText::Format(LOCTEXT("MktClear", "{0} abrechnen"), R::PeriodText(V.Year, V.Month)), WithReg([](FKodMarketRegistry& X) { X.ClearPeriod(); }))];
	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
	}

	if (bMktAnalysis)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktAnalysis", "Marktanalyse"))];
		if (SelC && SelS)
		{
			const FKodStockBalance& B = SelS->Last;
			const bool bClosed = B.Closing >= 0;
			const FText None = FText::FromString(TEXT("–"));
			auto Units = [&SelUnit](uint64 N) { return R::UnitsText(N, SelUnit); };
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktCurrentSupplyDemand", "Angebot / Nachfrage (laufender Monat)"), FText::Format(LOCTEXT("MktSD", "{0} / {1}"), Units(SelS->Supply), Units(SelS->Demand)))];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktOpening", "Anfangsbestand Vormonat"), bClosed ? Units(B.Opening + B.Seeded) : None)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktProduced", "Produktion / Import"), bClosed ? FText::Format(LOCTEXT("MktPI", "{0} / {1}"), Units(B.Produced), Units(B.Imported)) : None)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktShipped", "Zulieferung / Versand"), bClosed ? FText::Format(LOCTEXT("MktIO", "{0} / {1}"), Units(B.ShippedIn), Units(B.ShippedOut)) : None)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktConsumed", "Verbrauch"), bClosed ? Units(B.ConsumedTotal) : None)];
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktUnmet", "Ungedeckt"), bClosed ? Units(B.Unmet) : None, B.Unmet > 0)];
			if (B.Substituted != 0)
			{
				Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktSubst", "Substitution"), FText::Format(LOCTEXT("MktSubstVal", "{0}{1}"), FText::FromString(B.Substituted > 0 ? TEXT("+") : TEXT("")), FText::AsNumber(B.Substituted)))];
			}
			Box->AddSlot().AutoHeight()[Row(LOCTEXT("MktClosing", "Schlussbestand"), bClosed ? Units(static_cast<uint64>(B.Closing)) : None)];
			for (uint8 K = 0; K < KodMkt::Consumers; ++K)
			{
				if (B.Consumed[K] > 0)
				{
					Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("MktByConsumer", "{0}: {1}"), R::ConsumerName(K), Units(B.Consumed[K])))];
				}
			}
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("MktRegional", "Regionale Märkte"))];
		TSharedRef<SVerticalBox> Markets = SNew(SVerticalBox);
		Markets->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[MakeButton(FText::Format(LOCTEXT("MktAllRow", "Alle Märkte · Index {0}"), R::IndexText(All.Index)), WithReg([](FKodMarketRegistry& X) { X.SetMarket(0); }), MarketId == 0)];
		for (const FKodMarketInfo& M : All.Markets)
		{
			const uint32 Id = M.Id;
			Markets->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("MktRow", "{0} · Index {1} · {2}{3}"), FText::FromString(M.Name), R::IndexText(M.Index), R::ChangeText(M.InflationBp),
				M.bMoney ? FText::GetEmpty() : LOCTEXT("MktRowBarter", " · Tausch")), WithReg([Id](FKodMarketRegistry& X) { X.SetMarket(Id); }), MarketId == Id)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Markets];
		if (V.Errors > 0)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("MktErrors", "{0} Invariantenfehler"), FText::AsNumber(V.Errors)), true)];
		}
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 8.f, 0.f, 0.f)
	[MakeButton(LOCTEXT("MktAnalyse", "Markt analysieren"), [Self, Redraw]() { Self->bMktAnalysis = !Self->bMktAnalysis; Redraw(); }, bMktAnalysis)];
	return Box;
}

// ---------------------------------------------------------------- F-21 city building panel

void SKodAtlasPanel::SetSettlementOpen(bool bOpen)
{
	bSettlement = bOpen;
	bFirm = bFirm && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	Rebuild();
}

namespace
{
	/** View of the polity with a valid selection (the panel's choice, else the first settlement). */
	FKodSettlementView KodSettlementPanelView(const FKodSettlementRegistry& Reg, uint32 Polity)
	{
		FKodSettlementView V = Reg.View(Polity);
		if (!V.Selected.bValid && !V.Settlements.IsEmpty())
		{
			V = Reg.View(Polity, V.Settlements[0].Id);
		}
		return V;
	}

	/** Building type picked for the next order (the panel's choice, else the first). */
	const FKodBuildingTypeInfo* KodSettlementPick(const FKodSettlementRegistry& Reg, const FKodSettlementView& V)
	{
		const FKodBuildingTypeInfo* T = Reg.GetBuilding() ? V.FindType(Reg.GetBuilding()) : nullptr;
		return T ? T : (V.Types.IsEmpty() ? nullptr : &V.Types[0]);
	}

	/**
	 * Months until a new order of `Months` is complete (#179): it waits for a
	 * build slot; active orders free theirs when done, queued orders take the
	 * next free slot in queue order (presentation estimate from the snapshot).
	 */
	int32 KodSettlementCompletion(const FKodSettlementDetail& D, int32 Months)
	{
		TArray<int32> Free;
		for (const FKodConstructionInfo& Q : D.Queue)
		{
			if (Q.bActive)
			{
				Free.Add(Q.MonthsLeft);
			}
		}
		while (Free.Num() < FMath::Max(D.Slots, 1))
		{
			Free.Add(0);
		}
		for (const FKodConstructionInfo& Q : D.Queue)
		{
			if (!Q.bActive)
			{
				Free.Sort();
				Free[0] += Q.MonthsLeft;
			}
		}
		Free.Sort();
		return Free[0] + Months;
	}

	FText KodHousingLoad(const FKodSettlementDetail& D)
	{
		if (D.HousingCapacity == 0)
		{
			return D.Population > 0 ? LOCTEXT("SetNoHousing", "kein Wohnraum") : FText::FromString(TEXT("–"));
		}
		FNumberFormattingOptions O;
		O.SetMaximumFractionalDigits(0);
		return FText::Format(LOCTEXT("SetLoad", "{0} %"), FText::AsNumber(static_cast<double>(D.Population) * 100.0 / static_cast<double>(D.HousingCapacity), &O));
	}

	FText KodBuildSlots(const FKodSettlementDetail& D)
	{
		int32 Active = 0;
		for (const FKodConstructionInfo& Q : D.Queue)
		{
			Active += Q.bActive ? 1 : 0;
		}
		return D.Slots == 1
			? FText::Format(LOCTEXT("SetSlotsOne", "{0} von 1 Bauplatz belegt"), FText::AsNumber(Active))
			: FText::Format(LOCTEXT("SetSlots", "{0} von {1} Bauplätzen belegt"), FText::AsNumber(Active), FText::AsNumber(D.Slots));
	}
}

TArray<FText> SKodAtlasPanel::GetSettlementTexts() const
{
	TArray<FText> Out;
	const FKodSettlementRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetSettlementRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Reg || !Polities)
	{
		return Out;
	}
	const FKodSettlementView V = KodSettlementPanelView(*Reg, Polities->GetActive());
	if (!V.Selected.bValid)
	{
		return Out;
	}
	const FKodSettlementDetail& D = V.Selected;
	const FKodBuildingTypeInfo* Pick = KodSettlementPick(*Reg, V);
	Out.Add(FText::FromString(D.Name));
	Out.Add(FText::AsNumber(D.Population));
	Out.Add(KodHousingLoad(D));
	Out.Add(KodBuildSlots(D));
	Out.Add(Pick ? FKodSettlementRegistry::MonthsText(Pick->Months) : FText::GetEmpty());
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildSettlementPanel() const
{
	using R = FKodSettlementRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodSettlementRegistry& Reg = *VM.GetSettlementRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodSettlementView V = KodSettlementPanelView(Reg, PolityId);
	const FKodSettlementDetail& D = V.Selected;
	const FKodBuildingTypeInfo* Pick = KodSettlementPick(Reg, V);
	const uint32 PickId = Pick ? Pick->Id : 0;
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodSettlementRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodSettlementRegistry* X = P->GetSettlementRegistry()) Body(*X); };
	};
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	auto TypeName = [&V](uint32 Id) { const FKodBuildingTypeInfo* T = V.FindType(Id); return T ? FText::FromString(T->Name) : FText::AsNumber(Id); };
	auto SettlementName = [&V](uint32 Id) { const FKodSettlementSummary* S = V.FindSettlement(Id); return S ? FText::FromString(S->Name) : FText::AsNumber(Id); };

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("SetTitle", "Städtebau")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetSettlementOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("SetTabCities", "Städte"), LOCTEXT("SetTabPalette", "Baupalette"), LOCTEXT("SetTabHousing", "Wohnraum")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodSettlementRegistry& X) { X.SetTab(static_cast<EKodSettlementTab>(T)); }), Reg.GetTab() == static_cast<EKodSettlementTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	if (!Polity || V.Settlements.IsEmpty() || !D.bValid)
	{
		// Empty state: found settlements on the population regions or provinces with the game's building catalogue.
		const TArray<FKodSettlementSeed> Seeds = Polity ? VM.SettlementSeeds(PolityId) : TArray<FKodSettlementSeed>();
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetNone", "Keine Siedlungen"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(!Polity ? LOCTEXT("SetNoPolity", "Zuerst einen Staat wählen.")
			: Seeds.IsEmpty() ? FText::Format(LOCTEXT("SetNoRegions", "{0} hat keine Provinzen und keine Bevölkerungsregionen. Siedlungen gibt es erst mit Staatsgebiet."), FText::FromString(Polity->Name))
			: FText::Format(LOCTEXT("SetFoundNote", "Gründet {1} {1}|plural(one=Siedlung,other=Siedlungen) für {0} mit dem Gebäudekatalog des Spiels (Spielwerte in KDS, keine historischen Angaben). Jede Siedlung erhält 500 ha Land nach dem Gelände ihrer Provinz; Meer und Eis sind nicht bebaubar. Ohne Kartendaten: 300 ha Ebene, 100 ha Hügel und 100 ha Wald. Siedlungen anderer Staaten in diesen Provinzen werden samt Land, Gebäuden und Aufträgen übernommen."),
				FText::FromString(Polity->Name), FText::AsNumber(Seeds.Num())))];
		if (Polity && !Seeds.IsEmpty())
		{
			const int32 MapYear = VM.GetYear();
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)
			[MakeButton(FText::Format(LOCTEXT("SetFound", "Siedlungen gründen ({0})"), FText::AsNumber(Seeds.Num())),
				WithReg([PolityId, Seeds, MapYear, Weak](FKodSettlementRegistry& X)
				{
					// Geo editor of the view model at click time (it may have been replaced).
					const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin();
					X.FoundSettlements(PolityId, Seeds, MapYear, P ? P->GetGeoEditor() : nullptr);
				}), true)];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		return Box;
	}

	const uint32 SettlementId = D.Id;
	Box->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 4.f)
	[Note(FText::Format(LOCTEXT("SetScope", "{0} · {1} · {2} · Baumittel {3}"), FText::FromString(D.Name), R::KindName(D.Kind),
		FKodMarketRegistry::PeriodText(V.Year, V.Month), R::MoneyText(V.Funds)))];

	if (Reg.GetTab() == EKodSettlementTab::Cities)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetOrders", "Auftragsübersicht"))];
		TSharedRef<SUniformGridPanel> Tiles = SNew(SUniformGridPanel).SlotPadding(2.f);
		for (int32 i = 0; i < V.Types.Num() && i < 3; ++i)
		{
			const uint32 Id = V.Types[i].Id;
			Tiles->AddSlot(i, 0)[MakeButton(FText::FromString(V.Types[i].Name), WithReg([Id](FKodSettlementRegistry& X) { X.SetBuilding(Id); }), Id == PickId)];
		}
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Tiles];
		if (Pick)
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)
			[Note(FText::Format(LOCTEXT("SetOrderLine", "Auftrag {0} · Kapazität {1} · Fertigstellung voraussichtlich in {2}"), R::MoneyText(Pick->Cost), R::CapacityText(Pick->Category, Pick->Capacity), R::MonthsDativeText(KodSettlementCompletion(D, Pick->Months))))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetDetails", "Details"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetCity", "Stadt"), FText::FromString(D.Name))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetPeople", "Einwohner"), FText::AsNumber(D.Population))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetHousingLoad", "Wohnraumauslastung"), KodHousingLoad(D), D.Homeless > 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetBuildCapacity", "Baukapazität"), KodBuildSlots(D))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetBuildTime", "Bauzeit"), Pick ? R::MonthsText(Pick->Months) : FText::GetEmpty())];
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("SetQueue", "Bauwarteschlange ({0})"), FText::AsNumber(D.Queue.Num())))];
		if (D.Queue.IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("SetQueueEmpty", "Keine Bauaufträge."))];
		}
		for (const FKodConstructionInfo& Q : D.Queue)
		{
			const uint32 Order = Q.Order;
			Box->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[Row(TypeName(Q.Type), FText::Format(LOCTEXT("SetQueueRow", "{0} von {1} · {2}"), FText::AsNumber(Q.Months - Q.MonthsLeft),
					R::MonthsDativeText(Q.Months), Q.bActive ? LOCTEXT("SetActive", "im Bau") : LOCTEXT("SetWaiting", "wartet")))]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(LOCTEXT("SetUp", "Vor"), WithReg([Order](FKodSettlementRegistry& X) { X.Prioritise(Order); }))]
				+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 1.f)[MakeButton(LOCTEXT("SetCancel", "Abbruch"), WithReg([Order](FKodSettlementRegistry& X) { X.Cancel(Order); }))]
			];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetCities", "Siedlungen"))];
		for (const FKodSettlementSummary& S : V.Settlements)
		{
			const uint32 Id = S.Id;
			Box->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("SetCityRow", "{0} · {1} · {2} Einwohner"), FText::FromString(S.Name), R::KindName(S.Kind), FText::AsNumber(S.Population)),
				WithReg([Id](FKodSettlementRegistry& X) { X.SetSettlement(Id); }), Id == SettlementId)];
		}
	}
	else if (Reg.GetTab() == EKodSettlementTab::Palette)
	{
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("SetPaletteHead", "Baupalette {0}"), FText::FromString(D.Name)))];
		for (const FKodBuildingTypeInfo& T : V.Types)
		{
			const FKodPaletteInfo* P = D.FindPalette(T.Id);
			const uint8 A = P ? P->Availability : 1;
			FString Goods;
			for (const TPair<uint32, uint64>& I : T.Inputs)
			{
				Goods += FString::Printf(TEXT(" + %s × %s"), *FText::AsNumber(I.Value).ToString(), *(I.Key == 2 ? FString(TEXT("Stahl")) : I.Key == 5 ? FString(TEXT("Holz")) : FString::Printf(TEXT("Ware %u"), I.Key)));
			}
			const uint32 Id = T.Id;
			Box->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("SetPaletteRow", "{0} · {1}{2} · {3} · {5} · {4}"), FText::FromString(T.Name), R::MoneyText(T.Cost), FText::FromString(Goods), R::MonthsText(T.Months), R::AvailabilityText(A), R::CapacityText(T.Category, T.Capacity)),
				WithReg([Id](FKodSettlementRegistry& X) { X.SetBuilding(Id); }), Id == PickId)];
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("SetPaletteRule", "Bauen zahlt Geld und Baustoffe sofort; die Kapazität entsteht erst mit der Fertigstellung. Kein Gebäude auf Meer, Eis oder ungeeignetem Terrain."))];
		if (V.Goods.Num() > 0)
		{
			FString Stock;
			for (const TPair<uint32, uint64>& G : V.Goods)
			{
				Stock += FString::Printf(TEXT("%s%s %s"), Stock.IsEmpty() ? TEXT("") : TEXT(" · "), *FText::AsNumber(G.Value).ToString(),
					G.Key == 2 ? TEXT("Stahl") : G.Key == 5 ? TEXT("Holz") : *FString::Printf(TEXT("Ware %u"), G.Key));
			}
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("SetStock", "Baustoffe: {0}"), FText::FromString(Stock)))];
		}
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("SetHousingHead", "Wohnraum {0}"), FText::FromString(D.Name)))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetCapacity", "Wohnplätze"), FText::AsNumber(D.HousingCapacity))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetHoused", "Mit Wohnung"), FText::AsNumber(D.Housed))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetHomeless", "Ohne Wohnung"), FText::AsNumber(D.Homeless), D.Homeless > 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("SetVacant", "Frei"), FText::AsNumber(D.Vacant))];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetCapacityHead", "Kapazitäten fertiger Gebäude"))];
		for (uint8 C = 0; C < KodSet::Categories; ++C)
		{
			if (D.Capacity[C] > 0)
			{
				Box->AddSlot().AutoHeight()[Row(R::CategoryName(C), R::CapacityText(C, D.Capacity[C]))];
			}
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetLandHead", "Landnutzung"))];
		for (const FKodLandInfo& L : D.Land)
		{
			Box->AddSlot().AutoHeight()[Row(R::TerrainName(L.Terrain), FText::Format(LOCTEXT("SetLandRow", "{0} von {1} ha belegt"), FText::AsNumber(L.UsedHa), FText::AsNumber(L.TotalHa)), L.FreeHa == 0)];
		}
		if (!V.Movements.IsEmpty())
		{
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetMovesHead", "Bevölkerungsbewegung"))];
			for (const FKodSettlementMove& M : V.Movements)
			{
				Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(M.People == 1 ? LOCTEXT("SetMoveRowOne", "{0}: {1} Person von {2} nach {3}") : LOCTEXT("SetMoveRow", "{0}: {1} Personen von {2} nach {3}"),
					FKodMarketRegistry::PeriodText(M.Year, M.Month), FText::AsNumber(M.People), SettlementName(M.From), SettlementName(M.To)))];
			}
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("SetMoveRule", "Aus jeder Siedlung ziehen monatlich 10 % der Menschen ohne Wohnung (abgerundet, mindestens eine Person) in Siedlungen desselben Staats mit freiem Wohnraum."))];
	}

	Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("SetActions", "Aktionen"))];
	TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(2.f);
	int32 Slot = 0;
	for (const FKodBuildingTypeInfo& T : V.Types)
	{
		if (Slot >= 6)
		{
			break;
		}
		const uint32 Id = T.Id;
		Actions->AddSlot(Slot % 2, Slot / 2)[MakeButton(FText::FromString(T.Name), WithReg([Id](FKodSettlementRegistry& X) { X.SetBuilding(Id); }), Id == PickId)];
		++Slot;
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
	TSharedRef<SUniformGridPanel> Links = SNew(SUniformGridPanel).SlotPadding(2.f);
	Links->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("SetMonth", "{0} abrechnen"), FKodMarketRegistry::PeriodText(V.Year, V.Month)), WithReg([](FKodSettlementRegistry& X) { X.AdvanceMonth(); }))];
	int32 Link = 1;
	if (FKodPopulationRegistry* Pop = VM.GetPopulationRegistry())
	{
		Links->AddSlot(Link % 2, Link / 2)[MakeButton(LOCTEXT("SetSyncPop", "Einwohner (F-19)"), WithReg([PolityId, Pop](FKodSettlementRegistry& X) { X.SyncPopulation(PolityId, *Pop); }))];
		++Link;
	}
	if (FKodBudgetRegistry* Budget = VM.GetBudgetRegistry())
	{
		Links->AddSlot(Link % 2, Link / 2)[MakeButton(LOCTEXT("SetSyncBudget", "Baumittel (F-15)"), WithReg([PolityId, Budget](FKodSettlementRegistry& X) { X.SyncBudget(PolityId, *Budget); }))];
		++Link;
	}
	if (FKodMarketRegistry* Markets = VM.GetMarketRegistry())
	{
		Links->AddSlot(Link % 2, Link / 2)[MakeButton(LOCTEXT("SetSyncMarket", "Baustoffe (F-16)"), WithReg([PolityId, Markets](FKodSettlementRegistry& X) { X.SyncMarket(PolityId, *Markets); }))];
		++Link;
	}
	// #177: sandbox lifts the epoch rule (realism mode is the default).
	const bool bSandbox = V.bSandbox;
	Links->AddSlot(Link % 2, Link / 2)[MakeButton(bSandbox ? LOCTEXT("SetRealism", "Realismus-Modus") : LOCTEXT("SetSandbox", "Sandkasten"),
		WithReg([bSandbox](FKodSettlementRegistry& X) { X.SetSandbox(!bSandbox, bSandbox ? TEXT("Realismus im Städtebau") : TEXT("Sandkasten im Städtebau")); }), bSandbox)];
	Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Links];
	// #171: provinces gained later (or still without settlement) get one; others' settlements change hands.
	TArray<FKodSettlementSeed> Missing = VM.SettlementSeeds(PolityId);
	Missing.RemoveAll([&V](const FKodSettlementSeed& S) { return V.FindSettlement(S.Id) != nullptr; });
	if (!Missing.IsEmpty())
	{
		const int32 MapYear = VM.GetYear();
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[MakeButton(FText::Format(LOCTEXT("SetFoundMore", "Siedlungen in neuen Provinzen ({0})"), FText::AsNumber(Missing.Num())),
			WithReg([PolityId, Missing, MapYear, Weak](FKodSettlementRegistry& X)
			{
				const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin();
				X.FoundSettlements(PolityId, Missing, MapYear, P ? P->GetGeoEditor() : nullptr);
			}))];
	}
	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("SetErrors", "{0} Invariantenfehler"), FText::AsNumber(V.Errors)), true)];
	}
	const FKodPaletteInfo* PickState = Pick ? D.FindPalette(PickId) : nullptr;
	const bool bCanBuild = PickState && PickState->Availability == KodSet::Available;
	Box->AddSlot().AutoHeight().Padding(0.f, 8.f, 0.f, 0.f)
	[MakeButton(Pick ? FText::Format(LOCTEXT("SetCommission", "Bau in Auftrag geben: {0}"), FText::FromString(Pick->Name)) : LOCTEXT("SetCommissionNone", "Bau in Auftrag geben"),
		WithReg([PolityId, SettlementId, PickId](FKodSettlementRegistry& X) { X.BuildOnPalette(PolityId, SettlementId, PickId); }), bCanBuild)];
	if (PickState && !bCanBuild)
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(FText::Format(LOCTEXT("SetWhyNot", "Nicht baubar: {0}"), R::AvailabilityText(PickState->Availability)), true)];
	}
	return Box;
}

// ---------------------------------------------------------------- F-17 firms panel

void SKodAtlasPanel::SetFirmOpen(bool bOpen)
{
	bFirm = bOpen;
	bCurrency = bCurrency && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	Rebuild();
}

namespace
{
	/** Game values of the panel's founding action (KDS, not historical figures). */
	constexpr int64 KodFirmCapital = 5000;
	constexpr int64 KodFirmWage = 3;

	FText KodFirmPartyText(const FKodParty& Party, const FKodPolityRegistry* Polities)
	{
		const FKodPolityInfo* P = Party.Kind == KodFirmTag::Polity && Polities ? Polities->Find(Party.Id) : nullptr;
		return P ? FText::Format(LOCTEXT("FirmPolityOwner", "Staat {0}"), FText::FromString(P->Name)) : FKodFirmRegistry::PartyText(Party);
	}

	/** Owners as "Staat Preußen 60 % · Belegschaft 40 %", polities by name. */
	FText KodFirmOwners(const FKodFirmDetail& D, const FKodPolityRegistry* Polities)
	{
		FString Out;
		for (const FKodFirmOwner& O : D.Owners)
		{
			const FText Who = KodFirmPartyText(O.Party, Polities);
			Out += FString::Printf(TEXT("%s%s %s"), Out.IsEmpty() ? TEXT("") : TEXT(" · "), *Who.ToString(), *FKodFirmRegistry::ShareText(O.ShareBp).ToString());
		}
		return Out.IsEmpty() ? FText::FromString(TEXT("–")) : FText::FromString(Out);
	}

	/** Basis points held by polities (what privatisation sells; nationalisation buys the rest). */
	int32 KodFirmStateShare(const FKodFirmDetail& D)
	{
		int32 Bp = 0;
		for (const FKodFirmOwner& O : D.Owners)
		{
			Bp += O.Party.Kind == KodFirmTag::Polity ? O.ShareBp : 0;
		}
		return Bp;
	}

	/** View of the polity with a valid selection (the panel's choice, else the first firm). */
	FKodFirmView KodFirmPanelView(const FKodFirmRegistry& Reg, uint32 Polity)
	{
		FKodFirmView V = Reg.View(Polity);
		if (!V.Selected.bValid && !V.Firms.IsEmpty())
		{
			V = Reg.View(Polity, V.Firms[0].Id);
		}
		return V;
	}

	/** Book value of a share of the equity (0 for negative equity). */
	int64 KodFirmBookValue(const FKodFirmDetail& D, int32 ShareBp)
	{
		return D.Equity <= 0 ? 0 : static_cast<int64>(static_cast<__int128>(D.Equity) * ShareBp / 10000);
	}

	FText KodFirmUtilisation(const FKodFirmDetail& D)
	{
		return FText::Format(LOCTEXT("FirmUtil", "{0} %"), FText::AsNumber(D.Utilisation()));
	}
}

TArray<FText> SKodAtlasPanel::GetFirmTexts() const
{
	TArray<FText> Out;
	const FKodFirmRegistry* Reg = ViewModel.IsValid() ? ViewModel->GetFirmRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Reg || !Polities)
	{
		return Out;
	}
	const FKodFirmView V = KodFirmPanelView(*Reg, Polities->GetActive());
	if (!V.Selected.bValid)
	{
		return Out;
	}
	const FKodFirmDetail& D = V.Selected;
	Out.Add(FText::FromString(D.Name));
	Out.Add(KodFirmOwners(D, Polities));
	Out.Add(FText::AsNumber(D.Workers()));
	Out.Add(KodFirmUtilisation(D));
	Out.Add(FKodFirmRegistry::MoneyText(D.Profit));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildFirmPanel() const
{
	using R = FKodFirmRegistry;
	FKodAtlasViewModel& VM = *ViewModel;
	FKodFirmRegistry& Reg = *VM.GetFirmRegistry();
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodFirmView V = KodFirmPanelView(Reg, PolityId);
	const FKodFirmDetail& D = V.Selected;
	const FKodSettlementRegistry* Places = VM.GetSettlementRegistry();
	const FKodSettlementView PlaceView = Places && Polity ? Places->View(PolityId) : FKodSettlementView();
	FKodBudgetRegistry* Budget = VM.GetBudgetRegistry();
	const int32 MapYear = VM.GetYear();
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithReg = [Weak](TFunction<void(FKodFirmRegistry&)> Body)
	{
		return [Weak, Body]() { if (auto P = Weak.Pin()) if (FKodFirmRegistry* X = P->GetFirmRegistry()) Body(*X); };
	};
	auto SubHeader = [](const FText& T)
	{
		return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 5.f))
			[SNew(STextBlock).Text(T).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)];
	};
	auto Note = [](const FText& T, bool bWarn = false)
	{
		return SNew(STextBlock).Text(T).Font(KodStyle::Font(9)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	auto RecipeName = [&V](uint32 Id) { const FKodRecipeInfo* X = V.FindRecipe(Id); return X ? FText::FromString(X->Name) : FText::AsNumber(Id); };
	auto PlaceName = [&PlaceView](uint32 Id) { const FKodSettlementSummary* S = PlaceView.FindSettlement(Id); return S ? FText::FromString(S->Name) : FText::AsNumber(Id); };

	// Sites of the polity's settlements (the view lists all sites).
	TArray<FKodSiteInfo> Sites;
	for (const FKodSiteInfo& S : V.Sites)
	{
		if (PlaceView.FindSettlement(S.Settlement))
		{
			Sites.Add(S);
		}
	}
	const FKodSiteInfo* Place = Sites.FindByPredicate([&Reg](const FKodSiteInfo& S) { return S.Settlement == Reg.GetPlace(); });
	Place = Place ? Place : (Sites.IsEmpty() ? nullptr : &Sites[0]);
	const uint32 PlaceId = Place ? Place->Settlement : 0;
	const FKodRecipeInfo* Recipe = Reg.GetRecipe() ? V.FindRecipe(Reg.GetRecipe()) : nullptr;
	Recipe = Recipe ? Recipe : (V.Recipes.IsEmpty() ? nullptr : &V.Recipes[0]);
	const uint32 RecipeId = Recipe ? Recipe->Id : 0;

	TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("FirmTitle", "Unternehmen")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([Self]() { Self->SetFirmOpen(false); })]
		]
	];
	TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(2.f);
	const FText TabNames[] = {LOCTEXT("FirmTabFirms", "Unternehmen"), LOCTEXT("FirmTabProduction", "Produktion"), LOCTEXT("FirmTabChains", "Lieferketten")};
	for (uint8 T = 0; T < 3; ++T)
	{
		Tabs->AddSlot(T, 0)[MakeButton(TabNames[T], WithReg([T](FKodFirmRegistry& X) { X.SetTab(static_cast<EKodFirmTab>(T)); }), Reg.GetTab() == static_cast<EKodFirmTab>(T))];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)[Tabs];

	// Founding a state firm: the treasury pays the capital (F-15).
	const bool bTreasury = Budget && Polity && Budget->View(PolityId).bOpen;
	const FString NewName = FString::Printf(TEXT("Staatsbetrieb %d"), V.Firms.Num() + 1);
	auto FoundAction = WithReg([PolityId, NewName, MapYear, Weak](FKodFirmRegistry& X)
	{
		const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin();
		if (FKodBudgetRegistry* B = P ? P->GetBudgetRegistry() : nullptr)
		{
			if (const uint32 Id = X.FoundStateFirm(NewName, PolityId, KodFirmCapital, KodFirmWage, MapYear, *B))
			{
				X.SetFirm(Id);
			}
		}
	});
	const FText FoundLabel = FText::Format(LOCTEXT("FirmFound", "Betrieb gründen ({0})"), R::MoneyText(KodFirmCapital));

	Box->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 4.f)
	[Note(FText::Format(LOCTEXT("FirmScope", "{0} · {1} · {2} {2}|plural(one=Unternehmen,other=Unternehmen) · {3} Marktpreise{4}"),
		Polity ? FText::FromString(Polity->Name) : FText::FromString(TEXT("–")), FKodMarketRegistry::PeriodText(V.Year, V.Month), FText::AsNumber(V.Firms.Num()),
		FText::AsNumber(V.Prices.Num()), V.bSandbox ? LOCTEXT("FirmSandboxTag", " · Sandkasten") : FText::GetEmpty()))];

	if (!Polity || V.Firms.IsEmpty() || !D.bValid)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmNone", "Keine Unternehmen"))];
		Box->AddSlot().AutoHeight().Padding(2.f, 6.f)[Note(!Polity ? LOCTEXT("FirmNoPolity", "Zuerst einen Staat wählen.")
			: !bTreasury ? FText::Format(LOCTEXT("FirmNoTreasury", "{0} hat keine offene Staatskasse. Ein Staatsbetrieb wird mit Gründungskapital aus der Staatskasse gegründet (Staatshaushalt, F-15)."), FText::FromString(Polity->Name))
			: FText::Format(LOCTEXT("FirmFoundNote", "Gründet einen Staatsbetrieb von {0} mit {1} Gründungskapital aus der Staatskasse (Haushaltslinie Sonstiges; Spielwerte in KDS). Produktionsanlagen baut er an Siedlungen mit Arbeitskräften und Industrie-Arbeitsplätzen (Städtebau, F-21)."),
				FText::FromString(Polity->Name), R::MoneyText(KodFirmCapital)))];
		if (bTreasury)
		{
			Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[MakeButton(FoundLabel, FoundAction, true)];
		}
		if (!Reg.GetMessage().IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
		}
		return Box;
	}

	const uint32 FirmId = D.Id;
	const int32 StateBp = KodFirmStateShare(D);
	const int64 Compensation = KodFirmBookValue(D, 10000 - StateBp);
	const uint32 FirstFacility = D.Facilities.IsEmpty() ? 0 : D.Facilities[0].Id;

	if (Reg.GetTab() == EKodFirmTab::Firms)
	{
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmChain", "Prozesskette"))];
		TSharedRef<SUniformGridPanel> Chain = SNew(SUniformGridPanel).SlotPadding(2.f);
		Chain->AddSlot(0, 0)[MakeButton(LOCTEXT("FirmChainFound", "Betrieb gründen"), FoundAction, false)];
		Chain->AddSlot(1, 0)[MakeButton(LOCTEXT("FirmChainExpand", "Erweitern"), WithReg([FirstFacility](FKodFirmRegistry& X) { X.Invest(FirstFacility, 1); }), false)];
		Chain->AddSlot(2, 0)[MakeButton(LOCTEXT("FirmChainNationalise", "Verstaatlichen"), WithReg([FirmId, PolityId, Compensation, Weak](FKodFirmRegistry& X)
		{
			const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin();
			if (FKodBudgetRegistry* B = P ? P->GetBudgetRegistry() : nullptr)
			{
				X.NationaliseFunded(FirmId, PolityId, Compensation, *B);
			}
		}), false)];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[Chain];
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)
		[Note(FText::Format(LOCTEXT("FirmChainNote", "Erweitern: +1 Maschine in {0}. Verstaatlichen: Entschädigung {1} zum Buchwert aus der Staatskasse."),
			FirstFacility ? RecipeName(D.Facilities[0].Recipe) : LOCTEXT("FirmNoFacility", "– (keine Anlage)"), R::MoneyText(Compensation)))];

		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmDetails", "Details"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmName", "Unternehmen"), FText::FromString(D.Name))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmKind", "Rechtsform"), R::KindName(D.Kind))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmOwners", "Eigentümer"), KodFirmOwners(D, &Polities))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmWorkers", "Beschäftigte"), FText::AsNumber(D.Workers()))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmCapacity", "Kapazitätsauslastung"), KodFirmUtilisation(D))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmProfit", "Gewinn"), R::MoneyText(D.Profit), D.Profit < 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmCash", "Kasse"), R::MoneyText(D.Cash))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmEquity", "Eigenkapital"), R::MoneyText(D.Equity), D.Equity < 0)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmDebt", "Schulden"), R::MoneyText(D.Debt))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmStatus", "Status"), D.Status == KodFirmTag::Insolvent ? LOCTEXT("FirmInsolvent", "insolvent") : LOCTEXT("FirmActive", "tätig"), D.Status == KodFirmTag::Insolvent)];

		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmList", "Unternehmen des Staats"))];
		for (const FKodFirmSummary& F : V.Firms)
		{
			const uint32 Id = F.Id;
			Box->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("FirmRow", "{0} · {1} · Gewinn {2}{3}"), FText::FromString(F.Name), R::KindName(F.Kind), R::MoneyText(F.Profit),
				F.Status == KodFirmTag::Insolvent ? LOCTEXT("FirmRowInsolvent", " · insolvent") : FText::GetEmpty()),
				WithReg([Id](FKodFirmRegistry& X) { X.SetFirm(Id); }), Id == FirmId)];
		}
		if (!D.Ownership.IsEmpty())
		{
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmOwnership", "Eigentümerwechsel"))];
			for (const FKodOwnershipChange& C : D.Ownership)
			{
				const FText Period = FKodMarketRegistry::PeriodText(C.Year, C.Month);
				const FText Share = R::ShareText(C.ShareBp);
				const FText Buyer = KodFirmPartyText(C.To, &Polities);
				const FText Price = R::MoneyText(C.Price);
				// The core records founding allocations with Market as the seller.
				if (C.From.Kind == KodFirmTag::Market)
				{
					const TSharedRef<STextBlock> Founding = Note(FText::Format(LOCTEXT("FirmOwnershipFounding", "Gründung: {0} an {1} für {2}"), Share, Buyer, Price));
					Founding->SetToolTipText(Period);
					Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Founding];
				}
				else
				{
					Box->AddSlot().AutoHeight().Padding(2.f, 1.f)
					[Note(FText::Format(LOCTEXT("FirmOwnershipRow", "{0}: {1} von {2} an {3} für {4}"), Period,
						Share, KodFirmPartyText(C.From, &Polities), Buyer, Price))];
				}
			}
		}
	}
	else if (Reg.GetTab() == EKodFirmTab::Production)
	{
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("FirmFacilities", "Anlagen ({0})"), FText::AsNumber(D.Facilities.Num())))];
		if (D.Facilities.IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("FirmNoFacilities", "Keine Anlagen. Rezept und Standort wählen, dann „Fabrik bauen“."))];
		}
		for (const FKodFacilityInfo& F : D.Facilities)
		{
			const uint32 Id = F.Id;
			const uint64 Fewer = F.Hired > 10 ? F.Hired - 10 : 0, More = FMath::Min(F.Hired + 10, F.Jobs);
			const FText Limit = R::LimitText(F.Limit, V.FindRecipe(F.Recipe));
			Box->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("FirmFacName", "{0} in {1}"), RecipeName(F.Recipe), PlaceName(F.Settlement)),
				FText::Format(LOCTEXT("FirmFacRow", "{0} {0}|plural(one=Maschine,other=Maschinen) · {1} von {2} Arbeitern (Stellen {6}) · {3} von {4} Chargen · {5}"),
					FText::AsNumber(F.Machines), FText::AsNumber(F.Workers), FText::AsNumber(F.Jobs), FText::AsNumber(F.Batches), FText::AsNumber(F.Capacity), Limit, FText::AsNumber(F.Hired)),
				F.Limit > 0)];
			Box->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SUniformGridPanel).SlotPadding(2.f)
				+ SUniformGridPanel::Slot(0, 0)[MakeButton(LOCTEXT("FirmInvest", "+1 Maschine"), WithReg([Id](FKodFirmRegistry& X) { X.Invest(Id, 1); }))]
				+ SUniformGridPanel::Slot(1, 0)[MakeButton(LOCTEXT("FirmFire", "-10 Arbeiter"), WithReg([Id, Fewer](FKodFirmRegistry& X) { X.Hire(Id, Fewer); }))]
				+ SUniformGridPanel::Slot(2, 0)[MakeButton(LOCTEXT("FirmHire", "+10 Arbeiter"), WithReg([Id, More](FKodFirmRegistry& X) { X.Hire(Id, More); }))]
				+ SUniformGridPanel::Slot(3, 0)[MakeButton(LOCTEXT("FirmClose", "Schließen"), WithReg([Id](FKodFirmRegistry& X) { X.CloseFacility(Id); }))]
			];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmRecipes", "Produktionsrezepte"))];
		for (const FKodRecipeInfo& X : V.Recipes)
		{
			const uint32 Id = X.Id;
			Box->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("FirmRecipeRow", "{0}: {1} ergibt {2} · {3} Stellen je Maschine · Maschine {4} · {5}"), FText::FromString(X.Name),
				R::GoodsText(X.Inputs), R::GoodsText(X.Outputs), FText::AsNumber(X.Workers * X.BatchesPerMachine), R::MoneyText(X.MachineCost), R::AvailabilityText(D.AvailabilityOf(Id))),
				WithReg([Id](FKodFirmRegistry& Y) { Y.SetRecipe(Id); }), Id == RecipeId)];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmSites", "Standorte"))];
		if (Sites.IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("FirmNoSites", "Keine Standorte. Siedlungen gründen (Städtebau) und „Orte (F-21)“ übernehmen."), true)];
		}
		for (const FKodSiteInfo& S : Sites)
		{
			const uint32 Id = S.Settlement;
			Box->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FText::Format(LOCTEXT("FirmSiteRow", "{0} · {1} Arbeitskräfte · {2} Industrieplätze · {3} einsetzbar"), PlaceName(Id), FText::AsNumber(S.Labour), FText::AsNumber(S.Jobs), FText::AsNumber(S.Workforce)),
				WithReg([Id](FKodFirmRegistry& X) { X.SetPlace(Id); }), Id == PlaceId)];
		}
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("FirmProductionRule", "Produktion ist durch Kapazität (Maschinen), Arbeit, Inputs und Geld begrenzt; der engste Faktor steht je Anlage."))];
	}
	else
	{
		Box->AddSlot().AutoHeight()[SubHeader(FText::Format(LOCTEXT("FirmChainsHead", "Lieferketten {0}"), FText::FromString(D.Name)))];
		TSet<uint32> Used;
		for (const FKodFacilityInfo& F : D.Facilities)
		{
			Used.Add(F.Recipe);
		}
		if (Used.IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("FirmNoChains", "Ohne Anlage keine Lieferkette."))];
		}
		for (const uint32 Id : Used)
		{
			if (const FKodRecipeInfo* X = V.FindRecipe(Id))
			{
				Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmInput", "Input"), FText::Format(LOCTEXT("FirmInputRow", "{0}: {1}"), FText::FromString(X->Name), R::GoodsText(X->Inputs)))];
				Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmOutput", "Output"), FText::Format(LOCTEXT("FirmOutputRow", "{0}: {1}"), FText::FromString(X->Name), R::GoodsText(X->Outputs)))];
			}
		}
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmStock", "Lager"), R::GoodsText(D.Stock))];
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmPrices", "Marktpreise"))];
		if (V.Prices.IsEmpty())
		{
			Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(LOCTEXT("FirmNoPrices", "Keine Marktpreise: Waren ohne Preis werden nicht verkauft."), true)];
		}
		for (const TPair<uint32, int64>& P : V.Prices)
		{
			Box->AddSlot().AutoHeight()[Row(R::CommodityName(P.Key), R::MoneyText(P.Value))];
		}
		Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmIncome", "Erfolgsrechnung letzter Monat"))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmRevenue", "Umsatz"), R::MoneyText(D.Revenue))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmInputCost", "Vorleistungen"), R::MoneyText(D.InputCost))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmWages", "Löhne"), R::MoneyText(D.Wages))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmInterest", "Zinsen"), R::MoneyText(D.Interest))];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("FirmProfit2", "Gewinn"), R::MoneyText(D.Profit), D.Profit < 0)];
		if (!D.Loans.IsEmpty())
		{
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmLoans", "Kredite"))];
			for (const FKodFirmLoan& L : D.Loans)
			{
				Box->AddSlot().AutoHeight()[Row(R::PartyText(L.Creditor), FText::Format(LOCTEXT("FirmLoanRow", "{0} zu {1} · Zinsen {2}"), R::MoneyText(L.Principal), R::ShareText(L.RateBp), R::MoneyText(L.Interest)))];
			}
		}
		if (!D.Bookings.IsEmpty())
		{
			Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmBookings", "Buchungen"))];
			for (const FKodFirmBooking& B : D.Bookings)
			{
				Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("FirmBookingRow", "{0}: {1} · {2} · {3}"), FKodMarketRegistry::PeriodText(B.Year, B.Month),
					R::BookingName(B.Kind), R::PartyText(B.Party), R::MoneyText(B.Amount)))];
			}
		}
	}

	Box->AddSlot().AutoHeight()[SubHeader(LOCTEXT("FirmActions", "Aktionen"))];
	TSharedRef<SUniformGridPanel> Links = SNew(SUniformGridPanel).SlotPadding(2.f);
	int32 Link = 0;
	auto AddLink = [&Links, &Link, this](const FText& Label, TFunction<void()> OnClick, bool bActive = false)
	{
		Links->AddSlot(Link % 2, Link / 2)[MakeButton(Label, MoveTemp(OnClick), bActive)];
		++Link;
	};
	AddLink(FText::Format(LOCTEXT("FirmMonth", "{0} abrechnen"), FKodMarketRegistry::PeriodText(V.Year, V.Month)), WithReg([](FKodFirmRegistry& X) { X.AdvanceMonth(); }));
	// Other registries are resolved at click time (the view model may have replaced them).
	if (VM.GetSettlementRegistry())
	{
		AddLink(LOCTEXT("FirmSyncPlaces", "Orte (F-21)"), WithReg([PolityId, Weak](FKodFirmRegistry& X)
		{
			const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin();
			if (const FKodSettlementRegistry* S = P ? P->GetSettlementRegistry() : nullptr)
			{
				X.SyncSettlements(PolityId, *S);
			}
		}));
	}
	if (VM.GetMarketRegistry())
	{
		AddLink(LOCTEXT("FirmSyncMarket", "Preise (F-16)"), WithReg([PolityId, Weak](FKodFirmRegistry& X)
		{
			const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin();
			if (const FKodMarketRegistry* M = P ? P->GetMarketRegistry() : nullptr)
			{
				X.SyncMarket(PolityId, *M);
			}
		}));
	}
	AddLink(LOCTEXT("FirmBorrow", "Kredit 1.000 KDS"), WithReg([FirmId](FKodFirmRegistry& X) { X.Borrow(FirmId, FKodParty{KodFirmTag::Bank, 1}, 1000, 500); }));
	if (!D.Loans.IsEmpty())
	{
		const uint32 Loan = D.Loans[0].Id;
		const int64 Amount = D.Loans[0].Principal;
		AddLink(LOCTEXT("FirmRepay", "Kredit tilgen"), WithReg([Loan, Amount](FKodFirmRegistry& X) { X.Repay(Loan, Amount); }));
	}
	AddLink(LOCTEXT("FirmLiquidate", "Liquidieren"), WithReg([FirmId](FKodFirmRegistry& X) { X.Liquidate(FirmId); }));
	const bool bSandbox = V.bSandbox;
	AddLink(bSandbox ? LOCTEXT("FirmRealism", "Realismus-Modus") : LOCTEXT("FirmSandbox", "Sandkasten"),
		WithReg([bSandbox](FKodFirmRegistry& X) { X.SetSandbox(!bSandbox, bSandbox ? TEXT("Realismus bei Unternehmen") : TEXT("Sandkasten bei Unternehmen")); }), bSandbox);
	if (bTreasury)
	{
		AddLink(FoundLabel, FoundAction);
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Links];
	if (StateBp > 0)
	{
		const int64 Price = KodFirmBookValue(D, StateBp);
		Box->AddSlot().AutoHeight().Padding(2.f, 0.f, 2.f, 4.f)
		[MakeButton(FText::Format(LOCTEXT("FirmPrivatiseTwoLines", "Privatisieren an Belegschaft\n({0})"), R::MoneyText(Price)),
			WithReg([FirmId, Price](FKodFirmRegistry& X) { X.Privatise(FirmId, FKodParty{KodFirmTag::Workers, 0}, Price); }))];
	}
	if (!Reg.GetMessage().IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 4.f)[Note(Reg.GetMessage(), true)];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 1.f)[Note(FText::Format(LOCTEXT("FirmErrors", "{0} Invariantenfehler"), FText::AsNumber(V.Errors)), true)];
	}
	const uint8 Availability = RecipeId ? D.AvailabilityOf(RecipeId) : 0;
	const bool bCanBuild = Recipe && PlaceId && Availability == KodFirmTag::Available;
	Box->AddSlot().AutoHeight().Padding(0.f, 8.f, 0.f, 0.f)
	[MakeButton(Recipe && PlaceId ? FText::Format(LOCTEXT("FirmBuild", "Fabrik bauen: {0} in {1} ({2})"), FText::FromString(Recipe->Name), PlaceName(PlaceId), R::MoneyText(Recipe->MachineCost))
			: LOCTEXT("FirmBuildNone", "Fabrik bauen"),
		WithReg([FirmId, PlaceId, RecipeId, bCanBuild](FKodFirmRegistry& X) { if (bCanBuild) X.BuildFacility(FirmId, PlaceId, RecipeId, 1); }), bCanBuild)];
	if (Recipe && !bCanBuild)
	{
		Box->AddSlot().AutoHeight().Padding(2.f, 2.f)[Note(!PlaceId ? LOCTEXT("FirmBuildNoPlace", "Nicht baubar: kein Standort") : FText::Format(LOCTEXT("FirmWhyNot", "Nicht baubar: {0}"), R::AvailabilityText(Availability)), true)];
	}
	return Box;
}

// ---------------------------------------------------------------- F-14 currency and central bank panel

void SKodAtlasPanel::SetCurrencyOpen(bool bOpen)
{
	bCurrency = bOpen;
	bNetwork = bNetwork && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bFirm = bFirm && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	CurrencyAction = ECurrencyAction::None;
	CurrencyRegime.Reset();
	CurrencyInputError = FText::GetEmpty();
	Rebuild();
}

namespace
{
	FText KodCurrencyRegimeText(EKodCurrencyRegime Regime)
	{
		switch (Regime)
		{
		case EKodCurrencyRegime::Metal: return LOCTEXT("CurrencyMetal", "Metallgeld");
		case EKodCurrencyRegime::GoldStandard: return LOCTEXT("CurrencyGoldStandard", "Goldstandard");
		case EKodCurrencyRegime::Commodity: return LOCTEXT("CurrencyCommodity", "Warengeld");
		case EKodCurrencyRegime::Flexible: return LOCTEXT("CurrencyFlexible", "Flexibler Kurs");
		case EKodCurrencyRegime::Peg: return LOCTEXT("CurrencyPeg", "Fester Kurs");
		case EKodCurrencyRegime::Union: return LOCTEXT("CurrencyUnion", "Währungsunion");
		case EKodCurrencyRegime::Barter: return LOCTEXT("CurrencyBarter", "Tauschwirtschaft");
		}
		return FText::GetEmpty();
	}

	FText KodCurrencyReserveText(EKodCurrencyReserve Asset, const FString& Code = FString())
	{
		switch (Asset)
		{
		case EKodCurrencyReserve::Gold: return LOCTEXT("CurrencyGold", "Gold");
		case EKodCurrencyReserve::Silver: return LOCTEXT("CurrencySilver", "Silber");
		case EKodCurrencyReserve::ForeignExchange:
			return FText::Format(LOCTEXT("CurrencyForeignExchange", "Devisen ({0})"), FText::FromString(Code));
		}
		return FText::GetEmpty();
	}

	FText KodCurrencyNumber(double Value, int32 MaxDecimals = 2)
	{
		FNumberFormattingOptions Format;
		Format.MinimumFractionalDigits = FMath::Min(2, MaxDecimals);
		Format.MaximumFractionalDigits = MaxDecimals;
		return FText::AsNumber(Value, &Format, FInternationalization::Get().GetCulture(TEXT("de-DE")));
	}

	FText KodCurrencyReference(double Value, int32 MaxDecimals = 2)
	{
		return FText::Format(LOCTEXT("CurrencyReferenceUnits", "{0} Referenzeinheiten"), KodCurrencyNumber(Value, MaxDecimals));
	}

	FString KodCurrencyCode(const TSharedRef<SEditableTextBox>& Input)
	{
		return Input->GetText().ToString().TrimStartAndEnd().ToUpper();
	}

	FString KodCurrencyDecimal(const TSharedRef<SEditableTextBox>& Input)
	{
		const FString Text = Input->GetText().ToString().TrimStartAndEnd();
		FString Whole;
		FString Fraction;
		const bool bComma = Text.Split(TEXT(","), &Whole, &Fraction);
		bool bHasDecimal = bComma;
		if (!bComma)
		{
			Whole = Text;
		}
		if (Whole.Contains(TEXT(".")))
		{
			// A valid German grouping takes precedence over a decimal dot.
			TArray<FString> Groups;
			Whole.ParseIntoArray(Groups, TEXT("."), false);
			bool bGrouped = Groups.Num() > 1 && !Groups[0].IsEmpty()
				&& Groups[0].Len() <= 3 && Groups[0][0] >= TEXT('1') && Groups[0][0] <= TEXT('9');
			for (int32 Index = 1; bGrouped && Index < Groups.Num(); ++Index)
			{
				bGrouped = Groups[Index].Len() == 3;
			}
			if (bGrouped)
			{
				Whole = FString::Join(Groups, TEXT(""));
			}
			else if (!bComma && Groups.Num() == 2)
			{
				Whole = Groups[0];
				Fraction = Groups[1];
				bHasDecimal = true;
			}
		}
		auto IsDigits = [](const FString& Value)
		{
			for (const TCHAR Character : Value)
			{
				if (Character < TEXT('0') || Character > TEXT('9'))
				{
					return false;
				}
			}
			return !Value.IsEmpty();
		};
		if (!IsDigits(Whole) || (bHasDecimal && !IsDigits(Fraction)))
		{
			return FString();
		}
		return bHasDecimal ? Whole + TEXT(".") + Fraction : Whole;
	}

	// Exact conversion from a decimal entry to an unsigned quantity at the
	// requested scale. The simulation enforces domain limits.
	bool KodCurrencyParseUnits(const FString& Text, int32 Scale, int64& Output)
	{
		int64 Value = 0;
		int32 Fraction = 0;
		bool bPoint = false;
		for (const TCHAR Character : Text)
		{
			if (Character == TEXT('.') && Scale > 0 && !bPoint)
			{
				bPoint = true;
				continue;
			}
			if (Character < TEXT('0') || Character > TEXT('9') || (bPoint && ++Fraction > Scale)
				|| Value > (MAX_int64 - (Character - TEXT('0'))) / 10)
			{
				return false;
			}
			Value = Value * 10 + (Character - TEXT('0'));
		}
		if (Text.IsEmpty() || (bPoint && Fraction == 0))
		{
			return false;
		}
		for (; Fraction < Scale; ++Fraction)
		{
			if (Value > MAX_int64 / 10)
			{
				return false;
			}
			Value *= 10;
		}
		Output = Value;
		return true;
	}
}

TSharedRef<SWidget> SKodAtlasPanel::BuildCurrencyPanel()
{
	FKodAtlasViewModel& VM = *ViewModel;
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodCurrencyView Data = VM.GetCurrencyRegistry()->View(PolityId);
	const FString Code = Data.Code;
	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithRegistry = [this, Weak](TFunction<void(FKodCurrencyRegistry&)> Command)
	{
		return [this, Weak, Command]()
		{
			CurrencyInputError = FText::GetEmpty();
			if (const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin())
			{
				if (FKodCurrencyRegistry* Registry = Model->GetCurrencyRegistry())
				{
					Command(*Registry);
				}
			}
		};
	};
	auto Note = [](const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};

	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("CurrencyTitle", "Währung & Zentralbank")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([this]() { SetCurrencyOpen(false); })]
		]
	];
	if (!Polity || !Data.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)
		[Note(Polity ? Data.Error : LOCTEXT("CurrencyNoPolity", "Zuerst einen Staat wählen."), Polity != nullptr)];
		return Box;
	}
	Box->AddSlot().AutoHeight().Padding(4.f)
	[Note(FText::Format(LOCTEXT("CurrencyScope", "{0} · {1} · {2}"), FText::FromString(Polity->Name),
		FKodMarketRegistry::PeriodText(Data.Year, Data.Month),
		Data.bSandbox ? LOCTEXT("CurrencySandbox", "Sandkasten") : LOCTEXT("CurrencyRealism", "Realismus")))];
	Box->AddSlot().AutoHeight().Padding(4.f, 1.f)
	[
		SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Warning).AutoWrapText(true)
		.Visibility_Lambda([this, Weak]()
		{
			const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
			const FKodCurrencyRegistry* Registry = Model ? Model->GetCurrencyRegistry() : nullptr;
			return !CurrencyInputError.IsEmpty() || (Registry && !Registry->GetMessage().IsEmpty())
				? EVisibility::Visible : EVisibility::Collapsed;
		})
		.Text_Lambda([this, Weak]()
		{
			const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
			const FKodCurrencyRegistry* Registry = Model ? Model->GetCurrencyRegistry() : nullptr;
			return CurrencyInputError.IsEmpty() && Registry ? Registry->GetMessage() : CurrencyInputError;
		})
	];

	auto AddPaymentsSection = [&]()
	{
		const TSharedRef<SVerticalBox> Payments = SNew(SVerticalBox);
		if (Data.Payments.IsSet())
		{
			const FKodCurrencyPayments& RowData = Data.Payments.GetValue();
			Payments->AddSlot().AutoHeight()[Note(FText::Format(LOCTEXT("CurrencyPaymentPeriod", "{0} · {1}"),
				FKodMarketRegistry::PeriodText(RowData.Year, RowData.Month), FText::FromString(RowData.Currency)))];
			Payments->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyTrade", "Handelsbilanz"), KodCurrencyReference(RowData.Trade / 100.0))];
			Payments->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyCapital", "Gemeldeter Kapitalfluss"), KodCurrencyReference(RowData.ReportedCapital / 100.0))];
			Payments->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyClearing", "Kapitalausgleich"), KodCurrencyReference(RowData.SettlementCapital / 100.0))];
			Payments->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyReserveChange", "Reserveänderung"), KodCurrencyReference(RowData.ReserveChange / 100.0))];
			Payments->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyPaymentTotal", "Saldo"), KodCurrencyReference(RowData.Total / 100.0), RowData.Total != 0)];
		}
		else
		{
			Payments->AddSlot().AutoHeight().Padding(2.f)[Note(Code.IsEmpty() ? LOCTEXT("CurrencyNoBarterPayments", "Keine Zahlungsbilanz vorhanden.")
				: LOCTEXT("CurrencyNoPayments", "Noch kein Monat abgerechnet."))];
		}
		Payments->AddSlot().AutoHeight().Padding(2.f, 5.f)
		[MakeButton(LOCTEXT("CurrencyCloseMonth", "Monat abrechnen"), WithRegistry([Data](FKodCurrencyRegistry& Registry)
		{
			Registry.AdvanceMonth(Data);
		}), true)];
		Payments->AddSlot().AutoHeight().Padding(2.f)
		[Note(LOCTEXT("CurrencyNoFlowFeed", "Atlas-Abrechnung ohne externe Handels- und Kapitalflüsse."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("CurrencyPayments", "Zahlungsbilanz"), Payments)];
	};

	if (!Data.Wallet.IsEmpty())
	{
		const TSharedRef<SVerticalBox> Wallet = SNew(SVerticalBox);
		for (const TPair<FString, int64>& Holding : Data.Wallet)
		{
			Wallet->AddSlot().AutoHeight()[Row(FText::FromString(Holding.Key),
				FText::Format(LOCTEXT("CurrencyWalletAmount", "{0} {1}"),
					KodCurrencyNumber(Holding.Value / 100.0), FText::FromString(Holding.Key)))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("CurrencyBalance", "Guthaben des Staats"), Wallet)];
	}

	const FText AdoptBarterLabel = LOCTEXT("CurrencyApplyBarter", "Tauschwirtschaft übernehmen");
	const auto AdoptBarter = WithRegistry([this, PolityId](FKodCurrencyRegistry& Registry)
	{
		CurrencyAction = ECurrencyAction::None;
		Registry.AdoptBarter(PolityId);
	});

	if (Code.IsEmpty())
	{
		const TSharedRef<SVerticalBox> Options = SNew(SVerticalBox);
		Options->AddSlot().AutoHeight().Padding(2.f)[Note(Data.bHasPolity
			? LOCTEXT("CurrencyBarterStart", "Dieser Staat nutzt Tauschwirtschaft.")
			: LOCTEXT("CurrencyNoStart", "Für diesen Staat ist noch keine Währung eingerichtet."))];
		if (!Data.bHasPolity && Data.bBarterAvailable)
		{
			Options->AddSlot().AutoHeight().Padding(2.f)[MakeButton(AdoptBarterLabel, AdoptBarter)];
		}
		for (const FString& AdoptableCode : Data.AdoptableCodes)
		{
			Options->AddSlot().AutoHeight().Padding(2.f)
			[MakeButton(FText::Format(LOCTEXT("CurrencyAdoptExisting", "{0} übernehmen"), FText::FromString(AdoptableCode)),
				WithRegistry([PolityId, AdoptableCode](FKodCurrencyRegistry& Registry)
				{
					Registry.AdoptCurrency(PolityId, AdoptableCode);
				}), true)];
		}
		const TSharedRef<SEditableTextBox> CodeInput = SNew(SEditableTextBox).HintText(LOCTEXT("CurrencyCodeHint", "Währungscode (z. B. IKR)"));
		const TSharedRef<SEditableTextBox> NameInput = SNew(SEditableTextBox).HintText(LOCTEXT("CurrencyNameHint", "Name der Währung"));
		Options->AddSlot().AutoHeight().Padding(2.f)[CodeInput];
		Options->AddSlot().AutoHeight().Padding(2.f)[NameInput];
		Options->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyCreate", "Währung erstellen"), WithRegistry([PolityId, CodeInput, NameInput](FKodCurrencyRegistry& Registry)
		{
			Registry.CreateCurrency(PolityId, KodCurrencyCode(CodeInput),
				NameInput->GetText().ToString().TrimStartAndEnd());
		}), true)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("CurrencyEmpty", "Keine eigene Währung"), Options)];
		if (Data.bHasPolity)
		{
			AddPaymentsSection();
		}
		return Box;
	}

	const FText RateLabel = LOCTEXT("CurrencyRate", "Leitzins");
	const FText ReservesLabel = LOCTEXT("CurrencyReserves", "Reserven");
	const FText Percent = FText::Format(LOCTEXT("CurrencyPercent", "{0} %"), KodCurrencyNumber(Data.PolicyRateBp / 100.0));
	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyCode", "Währungscode"), FText::FromString(Code))];
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyName", "Währung"), FText::FromString(Data.Name))];
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyQuote", "Kurs"), KodCurrencyReference(Data.Quote, 9))];
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencySupply", "Geldmenge"),
		FText::Format(LOCTEXT("CurrencyDomesticAmount", "{0} {1}"), KodCurrencyNumber(Data.MoneySupply / 100.0), FText::FromString(Code)))];
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyInventory", "Bestand zur Zuteilung"),
		FText::Format(LOCTEXT("CurrencyDomesticAmount", "{0} {1}"), KodCurrencyNumber(Data.CirculationInventory / 100.0), FText::FromString(Code)))];
	Details->AddSlot().AutoHeight()[Row(RateLabel, Percent)];
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("CurrencyRegime", "Regime"), KodCurrencyRegimeText(Data.Policy.Regime))];
	const FText ParityLabel = LOCTEXT("CurrencyParity", "Währungseinheiten je Reserveeinheit");
	if (Data.Policy.Regime == EKodCurrencyRegime::Metal || Data.Policy.Regime == EKodCurrencyRegime::GoldStandard)
	{
		Details->AddSlot().AutoHeight()[Row(ParityLabel, KodCurrencyNumber(Data.Policy.Value, 0))];
	}
	if (Data.Reserves.IsEmpty())
	{
		Details->AddSlot().AutoHeight()[Row(ReservesLabel, LOCTEXT("CurrencyNoReserves", "Keine Reserven"))];
	}
	for (const FKodCurrencyReserveInfo& Reserve : Data.Reserves)
	{
		Details->AddSlot().AutoHeight()[Row(KodCurrencyReserveText(Reserve.Asset, Reserve.Currency), KodCurrencyReference(Reserve.Amount / 100.0))];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CurrencyDetails", "Details"), Details)];

	const TSharedRef<SVerticalBox> Actions = SNew(SVerticalBox);
	auto ToggleAction = [this](ECurrencyAction Action)
	{
		return [this, Action]()
		{
			CurrencyAction = CurrencyAction == Action ? ECurrencyAction::None : Action;
			CurrencyRegime.Reset();
			CurrencyInputError = FText::GetEmpty();
			Rebuild();
		};
	};
	const bool bUnion = Data.Policy.Regime == EKodCurrencyRegime::Union;
	const TSharedRef<SWidget> QuoteButton = MakeButton(LOCTEXT("CurrencySetQuote", "Kurs setzen"),
		ToggleAction(ECurrencyAction::Quote), CurrencyAction == ECurrencyAction::Quote, Data.bCanSetQuote);
	if (!Data.bCanSetQuote)
	{
		QuoteButton->SetToolTipText(Data.SetQuoteReason);
	}
	Actions->AddSlot().AutoHeight()
	[
		SNew(SUniformGridPanel).SlotPadding(2.f)
		+ SUniformGridPanel::Slot(0, 0)
		[MakeButton(LOCTEXT("CurrencySetRate", "Leitzins ändern"), ToggleAction(ECurrencyAction::Rate), CurrencyAction == ECurrencyAction::Rate)]
		+ SUniformGridPanel::Slot(1, 0)
		[MakeButton(LOCTEXT("CurrencyChooseRegime", "Regime wählen"), ToggleAction(ECurrencyAction::Regime), CurrencyAction == ECurrencyAction::Regime, !bUnion)]
		+ SUniformGridPanel::Slot(0, 1)[QuoteButton]
		+ SUniformGridPanel::Slot(1, 1)
		[MakeButton(ReservesLabel, ToggleAction(ECurrencyAction::Reserves), CurrencyAction == ECurrencyAction::Reserves)]
		+ SUniformGridPanel::Slot(0, 2)
		[MakeButton(LOCTEXT("CurrencyExchange", "Umtausch"), ToggleAction(ECurrencyAction::Exchange), CurrencyAction == ECurrencyAction::Exchange)]
		+ SUniformGridPanel::Slot(1, 2)
		[MakeButton(LOCTEXT("CurrencyReform", "Währungsreform"), ToggleAction(ECurrencyAction::Reform), CurrencyAction == ECurrencyAction::Reform)]
		+ SUniformGridPanel::Slot(0, 3)
		[MakeButton(LOCTEXT("CurrencyUnion", "Währungsunion"), ToggleAction(ECurrencyAction::Union), CurrencyAction == ECurrencyAction::Union)]
		+ SUniformGridPanel::Slot(1, 3)
		[MakeButton(LOCTEXT("CurrencyFunding", "Emission & Zuteilung"), ToggleAction(ECurrencyAction::Funding), CurrencyAction == ECurrencyAction::Funding)]
	];
	if (!Data.bCanSetQuote)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)[Note(Data.SetQuoteReason)];
	}
	if (bUnion)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("CurrencyUnionLocked", "Ein Regimewechsel der gemeinsamen Währung erfordert eine Währungsreform."))];
	}
	if (Data.bBarterAvailable)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyChooseBarter", "Zur Tauschwirtschaft wechseln"),
			ToggleAction(ECurrencyAction::Barter), CurrencyAction == ECurrencyAction::Barter)];
	}

	auto AddInput = [&Actions, &Note](const FText& Label, const FString& Initial = FString())
	{
		const TSharedRef<SEditableTextBox> Input = SNew(SEditableTextBox).HintText(Label).Text(FText::FromString(Initial));
		Actions->AddSlot().AutoHeight().Padding(2.f)[Note(Label)];
		Actions->AddSlot().AutoHeight().Padding(2.f)[Input];
		return Input;
	};
	const FText DecimalError = LOCTEXT("CurrencyBadDecimal", "Eine nichtnegative Zahl mit bis zu zwei Nachkommastellen eingeben.");
	if (CurrencyAction == ECurrencyAction::Barter && Data.bBarterAvailable)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[Note(LOCTEXT("CurrencyBarterEffect", "Der Staat gibt seine Währungszuordnung auf."))];
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(AdoptBarterLabel, AdoptBarter, true)];
	}
	else if (CurrencyAction == ECurrencyAction::Funding)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("CurrencyFundingNote",
			"Eine Emission erhöht den Bestand der Zentralbank. Bei Metallbindung bestimmen die Reserven die Geldmenge. Eine Zuteilung überträgt Geld aus dem Bestand an den Staat."))];
		const auto Amount = AddInput(LOCTEXT("CurrencyFundingAmount", "Betrag in der eigenen Währung"));
		const FText AmountError = LOCTEXT("CurrencyPositiveAmount", "Eine positive Zahl mit bis zu zwei Nachkommastellen eingeben.");
		auto Submit = [&](bool bIssue)
		{
			return WithRegistry([this, PolityId, Code, Amount, AmountError, bIssue](FKodCurrencyRegistry& Registry)
			{
				int64 Hundredths = 0;
				if (!KodCurrencyParseUnits(KodCurrencyDecimal(Amount), 2, Hundredths) || Hundredths == 0)
				{
					CurrencyInputError = AmountError;
					return;
				}
				if (bIssue)
				{
					Registry.IssueCurrency(Code, Hundredths);
				}
				else
				{
					Registry.AllocateCurrency(PolityId, Hundredths);
				}
			});
		};
		const bool bCanIssue = Data.bSupplyAdjustable;
		const TSharedRef<SWidget> IssueButton = MakeButton(LOCTEXT("CurrencyIssue", "Geld emittieren"), Submit(true), false, bCanIssue);
		if (!bCanIssue)
		{
			IssueButton->SetToolTipText(LOCTEXT("CurrencyIssueMetalBacking", "Bei Metallbindung bestimmen die Reserven die Geldmenge."));
		}
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[
			SNew(SUniformGridPanel).SlotPadding(2.f)
			+ SUniformGridPanel::Slot(0, 0)[IssueButton]
			+ SUniformGridPanel::Slot(1, 0)
			[MakeButton(LOCTEXT("CurrencyAllocate", "Dem Staat zuteilen"), Submit(false), false, Data.CirculationInventory > 0)]
		];
	}
	else if (CurrencyAction == ECurrencyAction::Exchange)
	{
		const auto From = AddInput(LOCTEXT("CurrencyExchangeSource", "Code der Ausgangswährung"), Code);
		const auto To = AddInput(LOCTEXT("CurrencyExchangeTarget", "Code der Zielwährung"));
		const auto Amount = AddInput(LOCTEXT("CurrencyExchangeAmount", "Betrag in der Ausgangswährung"));
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyApplyExchange", "Betrag umtauschen"),
			WithRegistry([this, PolityId, From, To, Amount, DecimalError](FKodCurrencyRegistry& Registry)
			{
				int64 Hundredths = 0;
				if (!KodCurrencyParseUnits(KodCurrencyDecimal(Amount), 2, Hundredths))
				{
					CurrencyInputError = DecimalError;
					return;
				}
				Registry.Exchange(PolityId, KodCurrencyCode(From), KodCurrencyCode(To), Hundredths);
			}), true)];
	}
	else if (CurrencyAction == ECurrencyAction::Reform)
	{
		const auto Successor = AddInput(LOCTEXT("CurrencySuccessor", "Code der Nachfolgewährung"));
		const auto Rate = AddInput(LOCTEXT("CurrencyReformRate", "Neue Währungseinheiten je alter Einheit"), TEXT("1,00"));
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyApplyReform", "Währungsreform durchführen"),
			WithRegistry([PolityId, Successor, Rate](FKodCurrencyRegistry& Registry)
			{
				Registry.Reform(PolityId, KodCurrencyCode(Successor), KodCurrencyDecimal(Rate));
			}), true)];
	}
	else if (CurrencyAction == ECurrencyAction::Union)
	{
		const auto Common = AddInput(LOCTEXT("CurrencyUnionCode", "Code der gemeinsamen Währung"), Code);
		TArray<FString> States;
		for (const FKodPolityInfo& Member : Polities.GetPolities())
		{
			if (Member.Id != PolityId)
			{
				States.Add(FString::Printf(TEXT("%u · %s"), Member.Id, *Member.Name));
			}
		}
		const auto Members = AddInput(LOCTEXT("CurrencyUnionMembers", "Nummern weiterer Mitgliedstaaten (durch Leerzeichen getrennt)"));
		if (!States.IsEmpty())
		{
			Actions->AddSlot().AutoHeight().Padding(2.f)[Note(FText::FromString(FString::Join(States, TEXT("\n"))))];
		}
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyApplyUnion", "Währungsunion bilden oder erweitern"),
			WithRegistry([this, PolityId, Common, Members](FKodCurrencyRegistry& Registry)
			{
				TArray<FString> Entries;
				Members->GetText().ToString().ParseIntoArrayWS(Entries);
				TArray<uint32> Ids{PolityId};
				for (const FString& Entry : Entries)
				{
					int64 Id = 0;
					if (!KodCurrencyParseUnits(Entry, 0, Id) || Id == 0 || Id > MAX_uint32)
					{
						CurrencyInputError = LOCTEXT("CurrencyBadMember", "Gültige Staatsnummern durch Leerzeichen getrennt eingeben.");
						return;
					}
					Ids.AddUnique(static_cast<uint32>(Id));
				}
				Registry.FormUnion(KodCurrencyCode(Common), Ids);
			}), true)];
	}
	else if (CurrencyAction == ECurrencyAction::Rate)
	{
		const auto Input = AddInput(LOCTEXT("CurrencyRateInput", "Leitzins in Prozent"), FString::Printf(TEXT("%.2f"), Data.PolicyRateBp / 100.0).Replace(TEXT("."), TEXT(",")));
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyApplyRate", "Leitzins übernehmen"), WithRegistry([this, Code, Input, DecimalError](FKodCurrencyRegistry& Registry)
		{
			int64 BasisPoints = 0;
			if (!KodCurrencyParseUnits(KodCurrencyDecimal(Input), 2, BasisPoints) || BasisPoints > MAX_uint16)
			{
				CurrencyInputError = DecimalError;
				return;
			}
			Registry.SetPolicyRate(Code, static_cast<uint16>(BasisPoints));
		}), true)];
	}
	else if (CurrencyAction == ECurrencyAction::Quote && Data.bCanSetQuote)
	{
		const auto Input = AddInput(LOCTEXT("CurrencyQuoteInput", "Referenzeinheiten je Währungseinheit"), FString::Printf(TEXT("%.9f"), Data.Quote).Replace(TEXT("."), TEXT(",")));
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("CurrencyApplyQuote", "Kurs übernehmen"), WithRegistry([Code, Input](FKodCurrencyRegistry& Registry)
		{
			Registry.SetQuote(Code, KodCurrencyDecimal(Input));
		}), true)];
	}
	else if (CurrencyAction == ECurrencyAction::Regime && !bUnion)
	{
		const EKodCurrencyRegime Selected = CurrencyRegime.IsSet() ? CurrencyRegime.GetValue() : Data.Policy.Regime;
		const TSharedRef<SUniformGridPanel> Choices = SNew(SUniformGridPanel).SlotPadding(2.f);
		for (int32 Index = 0; Index < Data.AvailableRegimes.Num(); ++Index)
		{
			const EKodCurrencyRegime Choice = Data.AvailableRegimes[Index];
			Choices->AddSlot(Index % 2, Index / 2)[MakeButton(KodCurrencyRegimeText(Choice), [this, Choice]()
			{
				CurrencyRegime = Choice;
				CurrencyInputError = FText::GetEmpty();
				Rebuild();
			}, Selected == Choice)];
		}
		Actions->AddSlot().AutoHeight()[Choices];
		if (Data.AvailableRegimes.Contains(Selected))
		{
			const bool bMetal = Selected == EKodCurrencyRegime::Metal;
			const bool bBacked = bMetal || Selected == EKodCurrencyRegime::GoldStandard;
			const bool bCommodity = Selected == EKodCurrencyRegime::Commodity;
			const bool bPeg = Selected == EKodCurrencyRegime::Peg;
			const bool bCurrent = Selected == Data.Policy.Regime;
			TSharedPtr<SEditableTextBox> Value;
			TSharedPtr<SEditableTextBox> Anchor;
			TSharedPtr<SEditableTextBox> AnchorRate;
			if ((bBacked && Data.bSandbox) || bCommodity)
			{
				Value = AddInput(bBacked ? ParityLabel : LOCTEXT("CurrencyCommodityId", "Warennummer"),
					bCurrent ? LexToString(Data.Policy.Value) : TEXT("1"));
			}
			else if (bBacked)
			{
				Actions->AddSlot().AutoHeight().Padding(2.f)
				[Note(LOCTEXT("CurrencyDerivedMetalParity", "Die Simulation bestimmt die Metallparität beim Regimewechsel."))];
			}
			if (bPeg)
			{
				Actions->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("CurrencyPegNeedsReserves", "Ein fester Kurs erfordert Devisenreserven in der Ankerwährung."))];
				Anchor = AddInput(LOCTEXT("CurrencyAnchor", "Code der Ankerwährung"), Data.Policy.Anchor);
				if (Data.bSandbox)
				{
					AnchorRate = AddInput(LOCTEXT("CurrencyAnchorRate", "Ankerwährung je Währungseinheit"), Data.Policy.AnchorRate.Replace(TEXT("."), TEXT(",")));
				}
			}
			auto ApplyRegime = [this, Weak, WithRegistry, Code, Selected, Value, Anchor, AnchorRate](EKodCurrencyReserve Metal)
			{
				return WithRegistry([this, Weak, Code, Selected, Value, Anchor, AnchorRate, Metal](FKodCurrencyRegistry& Registry)
				{
					FKodCurrencyPolicy Policy;
					Policy.Regime = Selected;
					Policy.Metal = Metal;
					int64 Amount = 0;
					if (Value && (!KodCurrencyParseUnits(KodCurrencyDecimal(Value.ToSharedRef()), 0, Amount) || Amount > MAX_uint32))
					{
						CurrencyInputError = LOCTEXT("CurrencyBadInteger", "Eine ganze Zahl eingeben.");
						return;
					}
					Policy.Value = static_cast<uint32>(Amount);
					if (Anchor)
					{
						Policy.Anchor = Anchor->GetText().ToString().TrimStartAndEnd().ToUpper();
					}
					if (AnchorRate)
					{
						Policy.AnchorRate = KodCurrencyDecimal(AnchorRate.ToSharedRef());
					}
					const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
					Registry.SetRegime(Code, Policy, Model ? Model->GetMarketRegistry() : nullptr);
				});
			};
			if (bMetal)
			{
				Actions->AddSlot().AutoHeight().Padding(2.f)
				[
					SNew(SUniformGridPanel).SlotPadding(2.f)
					+ SUniformGridPanel::Slot(0, 0)
					[MakeButton(LOCTEXT("CurrencyUseGold", "Mit Gold übernehmen"), ApplyRegime(EKodCurrencyReserve::Gold), Data.Policy.Metal == EKodCurrencyReserve::Gold)]
					+ SUniformGridPanel::Slot(1, 0)
					[MakeButton(LOCTEXT("CurrencyUseSilver", "Mit Silber übernehmen"), ApplyRegime(EKodCurrencyReserve::Silver), Data.Policy.Metal == EKodCurrencyReserve::Silver)]
				];
			}
			else
			{
				Actions->AddSlot().AutoHeight().Padding(2.f)
				[MakeButton(LOCTEXT("CurrencyApplyRegime", "Regime übernehmen"), ApplyRegime(EKodCurrencyReserve::Gold), true)];
			}
		}
	}
	else if (CurrencyAction == ECurrencyAction::Reserves)
	{
		const auto Amount = AddInput(LOCTEXT("CurrencyReserveAmount", "Neuer Bestand in Referenzeinheiten"));
		const auto AssetCode = AddInput(LOCTEXT("CurrencyReserveCode", "Währungscode bei Devisen"));
		auto SetReserve = [this, WithRegistry, Code, Amount, AssetCode, DecimalError](EKodCurrencyReserve Asset)
		{
			return WithRegistry([this, Code, Amount, AssetCode, DecimalError, Asset](FKodCurrencyRegistry& Registry)
			{
				int64 Hundredths = 0;
				if (!KodCurrencyParseUnits(KodCurrencyDecimal(Amount), 2, Hundredths))
				{
					CurrencyInputError = DecimalError;
					return;
				}
				Registry.SetReserve(Code, Asset, Asset == EKodCurrencyReserve::ForeignExchange
					? AssetCode->GetText().ToString().TrimStartAndEnd().ToUpper() : FString(), Hundredths);
			});
		};
		Actions->AddSlot().AutoHeight()
		[
			SNew(SUniformGridPanel).SlotPadding(2.f)
			+ SUniformGridPanel::Slot(0, 0)[MakeButton(LOCTEXT("CurrencySetGold", "Gold setzen"), SetReserve(EKodCurrencyReserve::Gold))]
			+ SUniformGridPanel::Slot(1, 0)[MakeButton(LOCTEXT("CurrencySetSilver", "Silber setzen"), SetReserve(EKodCurrencyReserve::Silver))]
			+ SUniformGridPanel::Slot(0, 1)[MakeButton(LOCTEXT("CurrencySetFx", "Devisen setzen"), SetReserve(EKodCurrencyReserve::ForeignExchange))]
		];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("CurrencyActions", "Aktionen"), Actions)];

	AddPaymentsSection();
	return Box;
}

// ---------------------------------------------------------------- F-22 transport, energy and water panel

namespace
{
	struct FKodNetSummary
	{
		uint64 Capacity = 0;
		uint64 Flow = 0;
		uint64 Demand = 0;
		uint64 Served = 0;
		uint64 Supply = 0;
		int64 Maintenance = 0;
		bool bBottleneck = false;
		FText Bottleneck;
	};

	bool KodNetOwnNode(const FKodNetworkView& V, uint32 Node, uint32 Polity)
	{
		const FKodNetworkNodeInfo* Info = V.FindNode(Node);
		return Info && Info->Polity == Polity;
	}

	bool KodNetOwnEdge(const FKodNetworkView& V, const FKodNetworkEdgeInfo& E, uint32 Polity)
	{
		return KodNetOwnNode(V, E.From, Polity) || KodNetOwnNode(V, E.To, Polity);
	}

	FText KodNetNodeLabel(const FKodNetworkView& V, uint32 Node)
	{
		const FKodNetworkNodeInfo* Info = V.FindNode(Node);
		return Info ? FText::FromString(Info->Name) : LOCTEXT("NetNoNode", "–");
	}

	FText KodNetEdgeLabel(const FKodNetworkView& V, const FKodNetworkEdgeInfo& E)
	{
		return FText::Format(LOCTEXT("NetEdgeLabel", "{0}–{1}"), KodNetNodeLabel(V, E.From), KodNetNodeLabel(V, E.To));
	}

	FText KodNetPercent(uint64 Part, uint64 Whole)
	{
		return Whole == 0 ? LOCTEXT("NetNoValue", "–")
			: FText::Format(LOCTEXT("NetPercent", "{0} %"), FText::AsNumber(FMath::Min<uint64>(Part, Whole) * 100 / Whole));
	}

	FKodNetSummary KodNetSummary(const FKodNetworkView& V, uint32 Polity, EKodNetworkLayer Layer)
	{
		FKodNetSummary Out;
		Out.Bottleneck = LOCTEXT("NetNoBottleneck", "Keiner");
		for (const FKodNetworkEdgeInfo& E : V.Edges)
		{
			if (E.Layer != Layer || !KodNetOwnEdge(V, E, Polity))
			{
				continue;
			}
			Out.Capacity += E.EffectiveCapacity;
			Out.Flow += E.Flow;
			// The kernel charges maintenance to the polity of the start node (#243).
			Out.Maintenance += E.bMaintained && KodNetOwnNode(V, E.From, Polity) ? E.MaintenanceCost : 0;
			if (E.bBottleneck && !Out.bBottleneck)
			{
				Out.bBottleneck = true;
				Out.Bottleneck = KodNetEdgeLabel(V, E);
			}
		}
		if (Layer == EKodNetworkLayer::Transport)
		{
			for (const FKodNetworkDemandInfo& D : V.Demands)
			{
				if (KodNetOwnNode(V, D.From, Polity))
				{
					Out.Demand += D.Amount;
					Out.Served += D.Served;
				}
			}
			return Out;
		}
		const bool bPower = Layer == EKodNetworkLayer::Power;
		for (const FKodNetworkNodeInfo& N : V.Nodes)
		{
			if (N.Polity == Polity)
			{
				Out.Supply += bPower ? N.PowerSupply : N.WaterSupply;
				Out.Demand += bPower ? N.PowerDemand : N.WaterDemand;
				Out.Served += bPower ? N.PowerServed : N.WaterServed;
			}
		}
		return Out;
	}

	/** Positive whole number from a text field, or unset. */
	TOptional<uint64> KodNetAmount(const FString& Text)
	{
		const FString Trimmed = Text.TrimStartAndEnd();
		if (Trimmed.IsEmpty() || Trimmed.Len() > 13)
		{
			return {};
		}
		for (const TCHAR Char : Trimmed)
		{
			if (!FChar::IsDigit(Char))
			{
				return {};
			}
		}
		const uint64 Value = FCString::Strtoui64(*Trimmed, nullptr, 10);
		return Value > 0 ? TOptional<uint64>(Value) : TOptional<uint64>();
	}
}

void SKodAtlasPanel::SetNetworkOpen(bool bOpen)
{
	bNetwork = bOpen;
	bCurrency = bCurrency && !bOpen;
	bFirm = bFirm && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	NetInputError = FText::GetEmpty();
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetNetworkTexts() const
{
	TArray<FText> Out;
	const FKodNetworkRegistry* Registry = ViewModel.IsValid() ? ViewModel->GetNetworkRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Registry || !Polities)
	{
		return Out;
	}
	const uint32 Polity = Polities->GetActive();
	const FKodNetworkView V = Registry->View(Polity);
	if (!V.Error.IsEmpty())
	{
		return Out;
	}
	const EKodNetworkLayer Layer = static_cast<EKodNetworkLayer>(FMath::Min<uint8>(NetLayer, 2));
	const FKodNetSummary S = KodNetSummary(V, Polity, Layer);
	Out.Add(FText::AsNumber(S.Capacity));
	Out.Add(Layer == EKodNetworkLayer::Transport ? KodNetPercent(S.Flow, S.Capacity) : KodNetPercent(S.Served, S.Demand));
	Out.Add(S.Bottleneck);
	Out.Add(FText::AsNumber(S.Maintenance));
	Out.Add(FText::AsNumber(V.Spending));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildNetworkPanel()
{
	FKodAtlasViewModel& VM = *ViewModel;
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 PolityId = Polity ? Polity->Id : 0;
	const FKodNetworkView Data = VM.GetNetworkRegistry()->View(PolityId);
	NetLayer = FMath::Min<uint8>(NetLayer, 2);
	const EKodNetworkLayer Layer = static_cast<EKodNetworkLayer>(NetLayer);
	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithRegistry = [this, Weak](TFunction<void(FKodNetworkRegistry&)> Command)
	{
		return [this, Weak, Command]()
		{
			NetInputError = FText::GetEmpty();
			if (const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin())
			{
				if (FKodNetworkRegistry* Registry = Model->GetNetworkRegistry())
				{
					Command(*Registry);
				}
			}
		};
	};
	auto Note = [](const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};

	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("NetTitle", "Infrastruktur")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([this]() { SetNetworkOpen(false); })]
		]
	];
	if (!Polity || !Data.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)
		[Note(Polity ? Data.Error : LOCTEXT("NetNoPolity", "Zuerst einen Staat wählen."), Polity != nullptr)];
		return Box;
	}

	// Layer tabs (mockup: Verkehr, Energie, Versorgung).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("NetTabTransport", "Verkehr"), LOCTEXT("NetTabPower", "Energie"), LOCTEXT("NetTabWater", "Versorgung")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]()
		{
			NetLayer = Index;
			NetInputError = FText::GetEmpty();
			Rebuild();
		}, NetLayer == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];
	Box->AddSlot().AutoHeight().Padding(4.f, 2.f)
	[Note(FText::Format(LOCTEXT("NetScope", "{0} · {1} · {2}"), FText::FromString(Polity->Name),
		FKodMarketRegistry::PeriodText(Data.Year, Data.Month),
		Data.bSandbox ? LOCTEXT("NetSandbox", "Sandkasten") : LOCTEXT("NetRealism", "Realismus")))];
	Box->AddSlot().AutoHeight().Padding(4.f, 1.f)
	[
		SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Warning).AutoWrapText(true)
		.Text_Lambda([this, Weak]()
		{
			if (!NetInputError.IsEmpty())
			{
				return NetInputError;
			}
			const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
			const FKodNetworkRegistry* Registry = Model ? Model->GetNetworkRegistry() : nullptr;
			return Registry ? Registry->GetMessage() : FText::GetEmpty();
		})
		.Visibility_Lambda([this, Weak]()
		{
			const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
			const FKodNetworkRegistry* Registry = Model ? Model->GetNetworkRegistry() : nullptr;
			return NetInputError.IsEmpty() && (!Registry || Registry->GetMessage().IsEmpty()) ? EVisibility::Collapsed : EVisibility::Visible;
		})
	];

	TArray<const FKodNetworkNodeInfo*> Own;
	for (const FKodNetworkNodeInfo& Node : Data.Nodes)
	{
		if (Node.Polity == PolityId)
		{
			Own.Add(&Node);
		}
	}
	if (Own.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)
		[Note(LOCTEXT("NetEmpty", "Dieser Staat hat noch keine Netzknoten. Übernimm seine Siedlungen oder lege einen Knoten an."))];
		if (VM.GetSettlementRegistry())
		{
			Box->AddSlot().AutoHeight().Padding(2.f)
			[MakeButton(LOCTEXT("NetAdopt", "Siedlungen übernehmen"), WithRegistry([this, Weak, PolityId](FKodNetworkRegistry& Registry)
			{
				const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
				if (Model && Model->GetSettlementRegistry() && Registry.AdoptSettlements(PolityId, *Model->GetSettlementRegistry()) == 0
					&& Registry.GetMessage().IsEmpty())
				{
					NetInputError = LOCTEXT("NetNoSettlements", "Der Staat hat keine Siedlungen, die noch fehlen.");
				}
			}), true)];
		}
	}
	if (!Own.ContainsByPredicate([this](const FKodNetworkNodeInfo* N) { return N->Id == NetFrom; }))
	{
		NetFrom = Own.IsEmpty() ? 0 : Own[0]->Id;
	}
	if (NetTo == NetFrom || !Data.FindNode(NetTo))
	{
		const FKodNetworkNodeInfo* Next = Data.Nodes.FindByPredicate([this](const FKodNetworkNodeInfo& N) { return N.Id != NetFrom; });
		NetTo = Next ? Next->Id : 0;
	}

	// Details.
	const FKodNetSummary Sum = KodNetSummary(Data, PolityId, Layer);
	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	if (Layer == EKodNetworkLayer::Transport)
	{
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetTransportCap", "Transportkapazität"), FText::AsNumber(Sum.Capacity))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetTransportUse", "Auslastung"), KodNetPercent(Sum.Flow, Sum.Capacity))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetTransportServed", "Transportbedarf gedeckt"), KodNetPercent(Sum.Served, Sum.Demand), Sum.Served < Sum.Demand)];
	}
	else
	{
		const bool bPower = Layer == EKodNetworkLayer::Power;
		Details->AddSlot().AutoHeight()[Row(bPower ? LOCTEXT("NetPower", "Strom") : LOCTEXT("NetWater", "Wasser"),
			KodNetPercent(Sum.Served, Sum.Demand), Sum.Served < Sum.Demand)];
		Details->AddSlot().AutoHeight()[Row(bPower ? LOCTEXT("NetPowerSupply", "Erzeugung") : LOCTEXT("NetWaterSupply", "Förderung"), FText::AsNumber(Sum.Supply))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetLineCap", "Leitungskapazität"), FText::AsNumber(Sum.Capacity))];
	}
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetBottleneck", "Engpass"), Sum.Bottleneck, Sum.bBottleneck)];
	if (NetFrom != 0)
	{
		const int32 Reachable = VM.GetNetworkRegistry()->Reachable(NetFrom, Layer).Num();
		Details->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("NetReach", "Erreichbar ab {0}"), KodNetNodeLabel(Data, NetFrom)),
			FText::Format(LOCTEXT("NetReachValue", "{0} Knoten"), FText::AsNumber(FMath::Max(Reachable - 1, 0))))];
	}
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetMaintenance", "Wartung je Monat"), FText::AsNumber(Sum.Maintenance))];
	Details->AddSlot().AutoHeight()[Row(LOCTEXT("NetSpending", "Ausgaben gesamt"), FText::AsNumber(Data.Spending))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("NetDetails", "Details"), Details)];

	// Connections of this layer.
	const TSharedRef<SVerticalBox> Lines = SNew(SVerticalBox);
	for (const FKodNetworkEdgeInfo& Edge : Data.Edges)
	{
		if (Edge.Layer != Layer || !KodNetOwnEdge(Data, Edge, PolityId))
		{
			continue;
		}
		const uint32 Id = Edge.Id;
		const bool bOpen = Edge.bOpen, bMaintained = Edge.bMaintained;
		FText State = FText::Format(LOCTEXT("NetEdgeState", "{0} / {1} · Zustand {2} %"), FText::AsNumber(Edge.Flow),
			FText::AsNumber(Edge.EffectiveCapacity), FText::AsNumber(Edge.Condition / 10));
		if (!bOpen)
		{
			// Keep flow, effective capacity and condition visible (#248).
			State = FText::Format(LOCTEXT("NetEdgeClosed", "{0} · gesperrt"), State);
		}
		else if (Edge.bBottleneck)
		{
			State = FText::Format(LOCTEXT("NetEdgeBottleneck", "{0} · Engpass"), State);
		}
		Lines->AddSlot().AutoHeight()[Row(FText::Format(LOCTEXT("NetEdgeRow", "{0} {1}"), FKodNetworkRegistry::EdgeName(Edge.Kind), KodNetEdgeLabel(Data, Edge)),
			State, !bOpen || Edge.bBottleneck || !bMaintained, true)];
		const TSharedRef<SUniformGridPanel> Buttons = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Buttons->AddSlot(0, 0)[MakeButton(bOpen ? LOCTEXT("NetClose", "Sperren") : LOCTEXT("NetOpen", "Freigeben"),
			WithRegistry([Id, bOpen](FKodNetworkRegistry& R) { R.SetOpen(Id, !bOpen); }))];
		Buttons->AddSlot(1, 0)[MakeButton(bMaintained ? LOCTEXT("NetStopMaint", "Wartung aus") : LOCTEXT("NetStartMaint", "Wartung ein"),
			WithRegistry([Id, bMaintained](FKodNetworkRegistry& R) { R.SetMaintenance(Id, !bMaintained); }))];
		Buttons->AddSlot(2, 0)[MakeButton(LOCTEXT("NetExpand", "Ausbauen"), WithRegistry([this, Id](FKodNetworkRegistry& R)
		{
			const TOptional<uint64> Amount = KodNetAmount(NetCapacity);
			if (!Amount)
			{
				NetInputError = LOCTEXT("NetBadAmount", "Eine positive ganze Zahl als Kapazität eingeben.");
				return;
			}
			R.Expand(Id, *Amount);
		}))];
		Lines->AddSlot().AutoHeight().Padding(0.f, 0.f, 0.f, 4.f)[Buttons];
	}
	if (Lines->NumSlots() == 0)
	{
		Lines->AddSlot().AutoHeight()[Note(LOCTEXT("NetNoLines", "Keine Verbindungen in diesem Netz."))];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("NetLines", "Verbindungen"), Lines)];

	// Actions: build a connection of the selected kind between two nodes.
	const TSharedRef<SVerticalBox> Actions = SNew(SVerticalBox);
	TArray<const FKodNetworkEdgeKind*> Kinds;
	for (const FKodNetworkEdgeKind& Kind : Data.EdgeKinds)
	{
		if (Kind.Layer == Layer)
		{
			Kinds.Add(&Kind);
		}
	}
	if (!Kinds.ContainsByPredicate([this](const FKodNetworkEdgeKind* K) { return static_cast<uint8>(K->Kind) == NetEdgeKind; }) && !Kinds.IsEmpty())
	{
		const FKodNetworkEdgeKind* const* First = Kinds.FindByPredicate([](const FKodNetworkEdgeKind* K) { return K->bAvailable; });
		NetEdgeKind = static_cast<uint8>((First ? *First : Kinds[0])->Kind);
	}
	const TSharedRef<SUniformGridPanel> KindGrid = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	for (int32 Index = 0; Index < Kinds.Num(); ++Index)
	{
		const uint8 Tag = static_cast<uint8>(Kinds[Index]->Kind);
		KindGrid->AddSlot(Index % 2, Index / 2)[MakeButton(FKodNetworkRegistry::EdgeName(Kinds[Index]->Kind),
			[this, Tag]() { NetEdgeKind = Tag; NetInputError = FText::GetEmpty(); Rebuild(); },
			NetEdgeKind == Tag, Kinds[Index]->bAvailable)];
	}
	Actions->AddSlot().AutoHeight()[KindGrid];
	for (const FKodNetworkEdgeKind* Kind : Kinds)
	{
		if (!Kind->bAvailable)
		{
			Actions->AddSlot().AutoHeight().Padding(2.f)[Note(FText::Format(LOCTEXT("NetLocked", "{0}: verfügbar ab {1}"),
				FKodNetworkRegistry::EdgeName(Kind->Kind), FText::AsNumber(Kind->FromYear, &FNumberFormattingOptions::DefaultNoGrouping())), true)];
		}
	}
	const EKodNetworkEdge Selected = static_cast<EKodNetworkEdge>(NetEdgeKind);
	const FKodNetworkEdgeKind* SelectedKind = Data.FindEdgeKind(Selected);
	const int64 UnitCost = SelectedKind ? SelectedKind->UnitCost : 0;
	if (Selected == EKodNetworkEdge::SeaLane || Selected == EKodNetworkEdge::AirRoute)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)[Note(Selected == EKodNetworkEdge::SeaLane
			? LOCTEXT("NetSeaNote", "Seewege verbinden zwei Häfen.") : LOCTEXT("NetAirNote", "Flugrouten verbinden zwei Flughäfen."))];
	}

	// Endpoint pickers cycle through own nodes (from) and all nodes (to).
	auto Cycle = [this](uint32 Current, TArray<uint32> Ids, bool bFrom)
	{
		return [this, Current, Ids, bFrom]()
		{
			if (Ids.IsEmpty())
			{
				return;
			}
			const int32 At = Ids.IndexOfByKey(Current);
			(bFrom ? NetFrom : NetTo) = Ids[(At + 1) % Ids.Num()];
			NetInputError = FText::GetEmpty();
			Rebuild();
		};
	};
	TArray<uint32> OwnIds, AllIds;
	for (const FKodNetworkNodeInfo* Node : Own)
	{
		OwnIds.Add(Node->Id);
	}
	for (const FKodNetworkNodeInfo& Node : Data.Nodes)
	{
		if (Node.Id != NetFrom)
		{
			AllIds.Add(Node.Id);
		}
	}
	const TSharedRef<SUniformGridPanel> Ends = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Ends->AddSlot(0, 0)[MakeButton(FText::Format(LOCTEXT("NetFrom", "Von: {0}"), KodNetNodeLabel(Data, NetFrom)), Cycle(NetFrom, OwnIds, true), false, OwnIds.Num() > 1)];
	Ends->AddSlot(1, 0)[MakeButton(FText::Format(LOCTEXT("NetTo", "Nach: {0}"), KodNetNodeLabel(Data, NetTo)), Cycle(NetTo, AllIds, false), false, AllIds.Num() > 1)];
	Actions->AddSlot().AutoHeight().Padding(0.f, 4.f, 0.f, 0.f)[Ends];
	Actions->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("NetCapacity", "Kapazität (für Bau, Ausbau, Bedarf und Erzeugung)"))];
	Actions->AddSlot().AutoHeight().Padding(2.f)
	[
		SNew(SEditableTextBox).HintText(LOCTEXT("NetCapacityHint", "Kapazität …")).Text(FText::FromString(NetCapacity))
		.OnTextChanged_Lambda([this](const FText& T) { NetCapacity = T.ToString(); })
	];
	Actions->AddSlot().AutoHeight()
	[
		SNew(SHorizontalBox)
		+ SHorizontalBox::Slot().AutoWidth().Padding(2.f, 3.f)
		[SNew(STextBlock).Text(LOCTEXT("NetBuildCost", "Ausbaukosten")).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
		+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
		[
			SNew(STextBlock).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)
			.Text_Lambda([this, UnitCost]()
			{
				const TOptional<uint64> Amount = KodNetAmount(NetCapacity);
				return Amount ? FText::AsNumber(static_cast<int64>(*Amount) * UnitCost) : LOCTEXT("NetNoCost", "–");
			})
		]
	];
	const bool bCanBuild = SelectedKind && SelectedKind->bAvailable && NetFrom != 0 && NetTo != 0;
	const uint32 From = NetFrom, To = NetTo;
	Actions->AddSlot().AutoHeight().Padding(2.f, 6.f, 2.f, 2.f)
	[MakeButton(LOCTEXT("NetBuild", "Netz ausbauen"), WithRegistry([this, Selected, From, To](FKodNetworkRegistry& R)
	{
		const TOptional<uint64> Amount = KodNetAmount(NetCapacity);
		if (!Amount)
		{
			NetInputError = LOCTEXT("NetBadAmount", "Eine positive ganze Zahl als Kapazität eingeben.");
			return;
		}
		R.Build(Selected, From, To, *Amount);
	}), true, bCanBuild)];
	if (Layer == EKodNetworkLayer::Transport)
	{
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("NetDemand", "Transportbedarf festlegen"), WithRegistry([this, From, To](FKodNetworkRegistry& R)
		{
			const FString Text = NetCapacity.TrimStartAndEnd();
			const TOptional<uint64> Amount = Text == TEXT("0") ? TOptional<uint64>(0) : KodNetAmount(Text);
			if (!Amount)
			{
				NetInputError = LOCTEXT("NetBadDemand", "Eine nichtnegative ganze Zahl als Bedarf eingeben.");
				return;
			}
			R.SetDemand(From, To, *Amount);
		}), false, From != 0 && To != 0)];
	}
	else if (const FKodNetworkNodeInfo* Node = Data.FindNode(From))
	{
		// Plants and waterworks set their output; other nodes set their demand.
		const bool bPower = Layer == EKodNetworkLayer::Power;
		const bool bSupplier = Node->Kind == (bPower ? EKodNetworkNode::PowerPlant : EKodNetworkNode::Waterworks);
		const uint64 Supply = bPower ? Node->PowerSupply : Node->WaterSupply;
		const uint64 Demand = bPower ? Node->PowerDemand : Node->WaterDemand;
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(FText::Format(bSupplier ? LOCTEXT("NetSetSupply", "Erzeugung von {0} festlegen") : LOCTEXT("NetSetUse", "Bedarf von {0} festlegen"),
			FText::FromString(Node->Name)), WithRegistry([this, From, Layer, bSupplier, Supply, Demand](FKodNetworkRegistry& R)
		{
			const FString Text = NetCapacity.TrimStartAndEnd();
			const TOptional<uint64> Amount = Text == TEXT("0") ? TOptional<uint64>(0) : KodNetAmount(Text);
			if (!Amount)
			{
				NetInputError = LOCTEXT("NetBadDemand", "Eine nichtnegative ganze Zahl als Bedarf eingeben.");
				return;
			}
			R.SetUtility(From, Layer, bSupplier ? *Amount : Supply, bSupplier ? Demand : *Amount);
		}))];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("NetActions", "Aktionen"), Actions)];

	// New nodes: the kinds that belong to this layer.
	const TSharedRef<SVerticalBox> NodeBox = SNew(SVerticalBox);
	TArray<EKodNetworkNode> NodeKinds;
	if (Layer == EKodNetworkLayer::Transport)
	{
		NodeKinds = {EKodNetworkNode::Junction, EKodNetworkNode::Port, EKodNetworkNode::Airport};
	}
	else
	{
		NodeKinds = {Layer == EKodNetworkLayer::Power ? EKodNetworkNode::PowerPlant : EKodNetworkNode::Waterworks, EKodNetworkNode::Junction};
	}
	if (!NodeKinds.Contains(static_cast<EKodNetworkNode>(NetNodeKind)))
	{
		NetNodeKind = static_cast<uint8>(NodeKinds[0]);
	}
	const TSharedRef<SUniformGridPanel> NodeGrid = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	NodeBox->AddSlot().AutoHeight()[NodeGrid];
	for (int32 Index = 0; Index < NodeKinds.Num(); ++Index)
	{
		const EKodNetworkNode Kind = NodeKinds[Index];
		const FKodNetworkNodeKind* Info = Data.FindNodeKind(Kind);
		const bool bAvailable = Info && Info->bAvailable;
		NodeGrid->AddSlot(Index, 0)[MakeButton(FKodNetworkRegistry::NodeName(Kind),
			[this, Kind]() { NetNodeKind = static_cast<uint8>(Kind); NetInputError = FText::GetEmpty(); Rebuild(); },
			NetNodeKind == static_cast<uint8>(Kind), bAvailable)];
		if (!bAvailable && Info)
		{
			NodeBox->AddSlot().AutoHeight().Padding(2.f)[Note(FText::Format(LOCTEXT("NetNodeLocked", "{0}: verfügbar ab {1}"),
				FKodNetworkRegistry::NodeName(Kind), FText::AsNumber(Info->FromYear, &FNumberFormattingOptions::DefaultNoGrouping())), true)];
		}
	}
	NodeBox->AddSlot().AutoHeight().Padding(2.f)
	[
		SNew(SEditableTextBox).HintText(LOCTEXT("NetNameHint", "Name des Knotens …")).Text(FText::FromString(NetName))
		.OnTextChanged_Lambda([this](const FText& T) { NetName = T.ToString(); })
	];
	const EKodNetworkNode NewKind = static_cast<EKodNetworkNode>(NetNodeKind);
	NodeBox->AddSlot().AutoHeight().Padding(2.f)
	[MakeButton(LOCTEXT("NetAddNode", "Knoten anlegen"), WithRegistry([this, NewKind, PolityId](FKodNetworkRegistry& R)
	{
		uint32 Id = 0;
		if (R.AddNode(NewKind, PolityId, 0, NetName.TrimStartAndEnd(), &Id))
		{
			NetName.Reset();
			NetFrom = Id;
			Rebuild();
		}
	}))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("NetNodes", "Neuer Knoten"), NodeBox)];

	// Costs: maintenance is charged and conditions change at month end.
	const TSharedRef<SVerticalBox> Costs = SNew(SVerticalBox);
	Costs->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("NetMonthNote",
		"Zum Monatsende werden gewartete Verbindungen instand gesetzt und abgerechnet; ungewartete verfallen."))];
	Costs->AddSlot().AutoHeight().Padding(2.f)
	[MakeButton(LOCTEXT("NetCloseMonth", "Monat abschließen"), WithRegistry([Data](FKodNetworkRegistry& R) { R.AdvanceMonth(Data); }))];
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("NetCosts", "Kosten"), Costs)];
	return Box;
}

namespace
{
	FText KodDipName(const FKodPolityRegistry& Polities, uint32 Id)
	{
		const FKodPolityInfo* Info = Polities.Find(Id);
		return Info ? FText::FromString(Info->Name) : FText::Format(LOCTEXT("DipPolityId", "Staat {0}"), FText::AsNumber(Id));
	}

	FText KodDipOpinion(int32 Opinion)
	{
		return Opinion > 0 ? FText::Format(LOCTEXT("DipPlus", "+{0}"), FText::AsNumber(Opinion)) : FText::AsNumber(Opinion);
	}

	FText KodDipYesNo(bool bValue)
	{
		return bValue ? LOCTEXT("DipYes", "Ja") : LOCTEXT("DipNo", "Nein");
	}

	/** Partners to choose from: every other polity of the registry plus any with a diplomatic record, ascending. */
	TArray<uint32> KodDipCandidates(const FKodPolityRegistry& Polities, const FKodDiplomacyView& View, uint32 Self)
	{
		TArray<uint32> Out;
		for (const FKodPolityInfo& Info : Polities.GetPolities())
		{
			if (Info.Id != Self && Info.Id != 0)
			{
				Out.AddUnique(Info.Id);
			}
		}
		for (const FKodDiplomacyPartner& P : View.Partners)
		{
			Out.AddUnique(P.Partner);
		}
		Out.Sort();
		return Out;
	}

	TOptional<uint32> KodDipNumber(const FString& Text, bool bAllowZero)
	{
		const FString Trimmed = Text.TrimStartAndEnd();
		if (Trimmed.IsEmpty() || Trimmed.Len() > 10)
		{
			return {};
		}
		for (const TCHAR C : Trimmed)
		{
			if (!FChar::IsDigit(C))
			{
				return {};
			}
		}
		const uint64 Value = FCString::Strtoui64(*Trimmed, nullptr, 10);
		if (Value > MAX_uint32 || (!bAllowZero && Value == 0))
		{
			return {};
		}
		return static_cast<uint32>(Value);
	}
}

void SKodAtlasPanel::SetDiplomacyOpen(bool bOpen)
{
	bDiplomacy = bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bFirm = bFirm && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	DipInputError = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetDiplomacyTab(uint8 Tab, uint32 Partner)
{
	DipTab = FMath::Min<uint8>(Tab, 2);
	if (Partner != 0)
	{
		DipPartner = Partner;
	}
	DipInputError = FText::GetEmpty();
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetDiplomacyTexts() const
{
	TArray<FText> Out;
	const FKodDiplomacyRegistry* Registry = ViewModel.IsValid() ? ViewModel->GetDiplomacyRegistry() : nullptr;
	const FKodPolityRegistry* Polities = ViewModel.IsValid() ? ViewModel->GetPolityRegistry() : nullptr;
	if (!Registry || !Polities || DipPartner == 0)
	{
		return Out;
	}
	const FKodDiplomacyView V = Registry->View(Polities->GetActive());
	if (!V.Error.IsEmpty())
	{
		return Out;
	}
	const FKodDiplomacyPartner Empty;
	const FKodDiplomacyPartner* P = V.FindPartner(DipPartner);
	const FKodDiplomacyPartner& R = P ? *P : Empty;
	Out.Add(KodDipName(*Polities, DipPartner));
	Out.Add(FText::Format(LOCTEXT("DipRelationValue", "{0} · {1}"), KodDipOpinion(R.Opinion), FKodDiplomacyRegistry::StatusName(R.Status)));
	Out.Add(FText::Format(LOCTEXT("DipRecognitionValue", "{0} / {1}"), KodDipYesNo(R.bRecognizes), KodDipYesNo(R.bRecognizedBy)));
	Out.Add(FKodDiplomacyRegistry::InterestName(R.TradeInterest));
	Out.Add(FText::Format(LOCTEXT("DipTrustValue", "{0} %"), FText::AsNumber(P ? R.Trust : 50)));
	Out.Add(FKodDiplomacyRegistry::BlockName(P ? R.TreatyBlock : EKodTreatyBlock::NoRelations));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildDiplomacyPanel()
{
	FKodAtlasViewModel& VM = *ViewModel;
	const FKodPolityRegistry& Polities = *VM.GetPolityRegistry();
	const FKodPolityInfo* Polity = Polities.Find(Polities.GetActive());
	const uint32 Me = Polity ? Polity->Id : 0;
	const FKodDiplomacyView Data = VM.GetDiplomacyRegistry()->View(Me);
	DipTab = FMath::Min<uint8>(DipTab, 2);
	if (DipDraftOwner != Me)
	{
		DipDraftOwner = Me;
		DipDraft = 0;
		DipClaims.Reset();
		DipInputError = FText::GetEmpty();
	}
	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithRegistry = [this, Weak](TFunction<void(FKodDiplomacyRegistry&)> Command)
	{
		return [this, Weak, Command]()
		{
			DipInputError = FText::GetEmpty();
			if (const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin())
			{
				if (FKodDiplomacyRegistry* Registry = Model->GetDiplomacyRegistry())
				{
					Command(*Registry);
				}
			}
		};
	};
	auto Note = [](const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};

	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("DipTitle", "Diplomatie")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([this]() { SetDiplomacyOpen(false); })]
		]
	];
	if (!Polity || !Data.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)
		[Note(Polity ? Data.Error : LOCTEXT("DipNoPolity", "Zuerst einen Staat wählen."), Polity != nullptr)];
		return Box;
	}

	// Tabs (mockup: Beziehungen, Verhandlungen, Botschaften).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("DipTabRelations", "Beziehungen"), LOCTEXT("DipTabNegotiations", "Verhandlungen"), LOCTEXT("DipTabEmbassies", "Botschaften")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetDiplomacyTab(Index); }, DipTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];
	Box->AddSlot().AutoHeight().Padding(4.f, 2.f)
	[Note(FText::Format(LOCTEXT("DipScope", "{0} · {1} · {2}"), FText::FromString(Polity->Name),
		FKodMarketRegistry::PeriodText(Data.Year, Data.Month),
		Data.bSandbox ? LOCTEXT("DipSandbox", "Sandkasten") : LOCTEXT("DipRealism", "Realismus")))];
	Box->AddSlot().AutoHeight().Padding(4.f, 1.f)
	[
		SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Warning).AutoWrapText(true)
		.Text_Lambda([this, Weak]()
		{
			if (!DipInputError.IsEmpty())
			{
				return DipInputError;
			}
			const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
			const FKodDiplomacyRegistry* Registry = Model ? Model->GetDiplomacyRegistry() : nullptr;
			return Registry ? Registry->GetMessage() : FText::GetEmpty();
		})
		.Visibility_Lambda([this, Weak]()
		{
			const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
			const FKodDiplomacyRegistry* Registry = Model ? Model->GetDiplomacyRegistry() : nullptr;
			return DipInputError.IsEmpty() && (!Registry || Registry->GetMessage().IsEmpty()) ? EVisibility::Collapsed : EVisibility::Visible;
		})
	];

	// Partner picker cycles through the other polities.
	const TArray<uint32> Candidates = KodDipCandidates(Polities, Data, Me);
	if (Candidates.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[Note(LOCTEXT("DipNoPartners", "Es gibt keinen anderen Staat für diplomatische Beziehungen."))];
		return Box;
	}
	if (!Candidates.Contains(DipPartner))
	{
		DipPartner = Candidates[0];
		DipDraft = 0;
		DipClaims.Reset();
	}
	const uint32 Partner = DipPartner;
	Box->AddSlot().AutoHeight().Padding(2.f)
	[MakeButton(FText::Format(LOCTEXT("DipPartnerPick", "Partner: {0}"), KodDipName(Polities, Partner)), [this, Candidates, Partner]()
	{
		const int32 At = Candidates.IndexOfByKey(Partner);
		DipPartner = Candidates[(At + 1) % Candidates.Num()];
		DipDraft = 0;
		DipClaims.Reset();
		DipInputError = FText::GetEmpty();
		Rebuild();
	}, false, Candidates.Num() > 1)];
	const FKodDiplomacyPartner Empty;
	const FKodDiplomacyPartner* Found = Data.FindPartner(Partner);
	const FKodDiplomacyPartner& R = Found ? *Found : Empty;
	const EKodTreatyBlock Block = Found ? R.TreatyBlock : EKodTreatyBlock::NoRelations;
	const uint8 Trust = Found ? R.Trust : 50;

	if (DipTab == 0)
	{
		// Details (mockup: Partner, Beziehung, Anerkennung, Handelsinteresse, Vertrauen).
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipPartner", "Partner"), KodDipName(Polities, Partner))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipRelation", "Beziehung"),
			FText::Format(LOCTEXT("DipRelationValue", "{0} · {1}"), KodDipOpinion(R.Opinion), FKodDiplomacyRegistry::StatusName(R.Status)),
			R.Status == EKodDiplomaticStatus::Hostile || R.Status == EKodDiplomaticStatus::Crisis)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipRecognition", "Anerkennung (wir / Partner)"),
			FText::Format(LOCTEXT("DipRecognitionValue", "{0} / {1}"), KodDipYesNo(R.bRecognizes), KodDipYesNo(R.bRecognizedBy)), false, true)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipTrade", "Handelsinteresse"),
			FText::Format(LOCTEXT("DipTradeValue", "{0} · Faktor {1} ‰"), FKodDiplomacyRegistry::InterestName(R.TradeInterest), FText::AsNumber(R.TradeFactor)),
			R.TradeInterest == EKodTradeInterest::None)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipTrust", "Vertrauen"), FText::Format(LOCTEXT("DipTrustValue", "{0} %"), FText::AsNumber(Trust)))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipTreaties", "Verträge"), FKodDiplomacyRegistry::BlockName(Block), Block != EKodTreatyBlock::None)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipTradeAgreement", "Handelsabkommen"), KodDipYesNo(R.bTradeAgreement))];
		if (R.Tension > 0)
		{
			Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipTension", "Grenzspannung"), FText::AsNumber(R.Tension), R.Tension >= 50)];
		}
		auto Claims = [](const FKodClaimInfo& Claim)
		{
			TArray<FString> Parts;
			for (const uint32 Region : Claim.Regions)
			{
				Parts.Add(FString::Printf(TEXT("%u"), Region));
			}
			return FText::FromString(FString::Join(Parts, TEXT(", ")));
		};
		if (!R.ClaimOut.Regions.IsEmpty())
		{
			Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipClaimOut", "Unsere Ansprüche (Regionen)"), Claims(R.ClaimOut), false, true)];
		}
		if (!R.ClaimIn.Regions.IsEmpty())
		{
			Details->AddSlot().AutoHeight()[Row(LOCTEXT("DipClaimIn", "Ansprüche des Partners (Regionen)"), Claims(R.ClaimIn), true, true)];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipDetails", "Details"), Details)];

		// Quick actions (mockup: Gespräch, Handel, Botschaft, Abkommen) prepare a draft in the negotiations tab.
		const TSharedRef<SUniformGridPanel> Quick = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		auto Preset = [this](uint32 Bits) { return [this, Bits]() { DipDraft = Bits; DipClaims.Reset(); SetDiplomacyTab(1); }; };
		Quick->AddSlot(0, 0)[MakeButton(LOCTEXT("DipTalk", "Gespräch"), Preset((R.bRelations ? 0u : 1u) | (R.bRecognizes ? 0u : 2u) | (R.bRecognizedBy ? 0u : 4u)))];
		Quick->AddSlot(1, 0)[MakeButton(LOCTEXT("DipTradeBtn", "Handel"), Preset(32))];
		// Accreditations only once permanent embassies exist, as in the negotiations tab (#280).
		// Without relations the embassy draft also proposes them (#349).
		Quick->AddSlot(2, 0)[MakeButton(LOCTEXT("DipEmbassyBtn", "Botschaft"), Preset((R.bRelations ? 0u : 1u) | (R.bAccreditedOut ? 0u : 8u) | (R.bAccreditedIn ? 0u : 16u)), false, Data.bEmbassiesAvailable)];
		// "Abkommen": a full treaty draft, the missing preconditions plus the trade agreement (#275).
		Quick->AddSlot(3, 0)[MakeButton(LOCTEXT("DipTreatyBtn", "Abkommen"), Preset((R.bRelations ? 0u : 1u) | (R.bRecognizes ? 0u : 2u) | (R.bRecognizedBy ? 0u : 4u) | (R.bTradeAgreement ? 0u : 32u)))];
		const TSharedRef<SVerticalBox> Actions = SNew(SVerticalBox);
		Actions->AddSlot().AutoHeight()[Quick];
		const bool bRecognizes = R.bRecognizes;
		Actions->AddSlot().AutoHeight().Padding(2.f, 4.f, 2.f, 2.f)
		[MakeButton(bRecognizes ? LOCTEXT("DipUnrecognize", "Anerkennung entziehen") : LOCTEXT("DipRecognize", "Partner anerkennen"),
			WithRegistry([Me, Partner, bRecognizes](FKodDiplomacyRegistry& Reg) { Reg.SetRecognition(Me, Partner, !bRecognizes); }))];
		if (R.bRelations)
		{
			Actions->AddSlot().AutoHeight().Padding(2.f)
			[MakeButton(LOCTEXT("DipSever", "Beziehungen abbrechen"), WithRegistry([Me, Partner](FKodDiplomacyRegistry& Reg) { Reg.SeverRelations(Me, Partner); }))];
		}
		Actions->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("DipRegionNote", "Region (F-04-Kennung) für einen Grenzstreit"))];
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[
			SNew(SEditableTextBox).HintText(LOCTEXT("DipRegionHint", "Region …")).Text(FText::FromString(DipRegion))
			.OnTextChanged_Lambda([this](const FText& T) { DipRegion = T.ToString(); })
		];
		Actions->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("DipDispute", "Grenzstreit erheben"), WithRegistry([this, Me, Partner](FKodDiplomacyRegistry& Reg)
		{
			const TOptional<uint32> Region = KodDipNumber(DipRegion, false);
			if (!Region)
			{
				DipInputError = LOCTEXT("DipBadRegion", "Eine positive ganze Zahl als Region eingeben.");
				return;
			}
			// Only regions of the atlas can be contested (#343).
			const FKodGeoEditor* Geo = ViewModel.IsValid() ? ViewModel->GetGeoEditor() : nullptr;
			if (Geo && !Geo->FindUnit(*Region))
			{
				DipInputError = LOCTEXT("DipUnknownRegion", "Diese Region gibt es im Atlas nicht.");
				return;
			}
			Reg.RaiseDispute(Me, Partner, *Region);
		}))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipActions", "Aktionen"), Actions)];

		const TSharedRef<SVerticalBox> Month = SNew(SVerticalBox);
		Month->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("DipMonthNote",
			"Zum Monatsende nähert sich die Meinung dem Ausgleich, Grenzspannungen lassen nach, gegenseitige Botschaften stärken das Vertrauen und unbeantwortete Angebote verfallen nach sechs Monaten."))];
		Month->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("DipCloseMonth", "Monat abschließen"), WithRegistry([Data](FKodDiplomacyRegistry& Reg) { Reg.AdvanceMonth(Data); }))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipMonth", "Monatsende"), Month)];
		return Box;
	}

	if (DipTab == 1)
	{
		// Draft: toggles for each term; claim waivers for each contested region.
		const TSharedRef<SVerticalBox> Draft = SNew(SVerticalBox);
		struct FToggle { uint32 Bit; FText Label; bool bEnabled; };
		const FToggle Toggles[] = {
			{1, LOCTEXT("DipTermRelations", "Beziehungen aufnehmen"), !R.bRelations},
			{2, LOCTEXT("DipTermWeRecognize", "Wir erkennen an"), !R.bRecognizes},
			{4, LOCTEXT("DipTermTheyRecognize", "Partner erkennt uns an"), !R.bRecognizedBy},
			// Accreditations need relations, existing or in the same offer (#349).
			{8, LOCTEXT("DipTermOurEmbassy", "Unsere Botschaft dort"), Data.bEmbassiesAvailable && !R.bAccreditedOut && (R.bRelations || (DipDraft & 1) != 0)},
			{16, LOCTEXT("DipTermTheirEmbassy", "Seine Botschaft bei uns"), Data.bEmbassiesAvailable && !R.bAccreditedIn && (R.bRelations || (DipDraft & 1) != 0)},
			{32, LOCTEXT("DipTermTrade", "Handelsabkommen"), !R.bTradeAgreement},
		};
		// Drop terms fulfilled meanwhile (e.g. a recognition granted in the
		// relations tab), so the draft only sends what is still open (#344).
		for (const FToggle& Toggle : Toggles)
		{
			if (!Toggle.bEnabled)
			{
				DipDraft &= ~Toggle.Bit;
			}
		}
		const TSharedRef<SUniformGridPanel> Grid = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		for (int32 Index = 0; Index < static_cast<int32>(UE_ARRAY_COUNT(Toggles)); ++Index)
		{
			const uint32 Bit = Toggles[Index].Bit;
			Grid->AddSlot(Index % 2, Index / 2)[MakeButton(Toggles[Index].Label, [this, Bit]()
			{
				DipDraft ^= Bit;
				DipInputError = FText::GetEmpty();
				Rebuild();
			}, (DipDraft & Bit) != 0, Toggles[Index].bEnabled || (DipDraft & Bit) != 0)];
		}
		Draft->AddSlot().AutoHeight()[Grid];
		// Drop waivers of claims that no longer exist (settled meanwhile), so
		// the draft only sends what the toggles show (#266).
		for (auto It = DipClaims.CreateIterator(); It; ++It)
		{
			const FKodClaimInfo& Claim = (*It >> 32) != 0 ? R.ClaimIn : R.ClaimOut;
			if (!Claim.Regions.Contains(static_cast<uint32>(*It & MAX_uint32)))
			{
				It.RemoveCurrent();
			}
		}
		auto ClaimToggles = [&](const FKodClaimInfo& Claim, uint64 ClaimSide, const FText& Format)
		{
			for (const uint32 Region : Claim.Regions)
			{
				const uint64 Key = (ClaimSide << 32) | Region;
				Draft->AddSlot().AutoHeight().Padding(2.f)[MakeButton(FText::Format(Format, FText::FromString(FString::Printf(TEXT("%u"), Region))), [this, Key]()
				{
					if (DipClaims.Remove(Key) == 0)
					{
						DipClaims.Add(Key);
					}
					DipInputError = FText::GetEmpty();
					Rebuild();
				}, DipClaims.Contains(Key))];
			}
		};
		ClaimToggles(R.ClaimOut, 0, LOCTEXT("DipTermWeWaive", "Wir verzichten auf Region {0}"));
		ClaimToggles(R.ClaimIn, 1, LOCTEXT("DipTermTheyWaive", "Partner verzichtet auf Region {0}"));
		if (Block != EKodTreatyBlock::None && (DipDraft & 32) != 0)
		{
			Draft->AddSlot().AutoHeight().Padding(2.f)[Note(FText::Format(LOCTEXT("DipTreatyWarn",
				"Handelsabkommen sind ein Vertrag: derzeit gesperrt ({0}), außer das Angebot räumt das Hindernis aus."), FKodDiplomacyRegistry::BlockName(Block)), true)];
		}
		Draft->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("DipBindingNote",
			"Ein Angebot bindet niemanden, bis der Partner es annimmt. Die Annahme setzt alle Bedingungen gemeinsam um oder keine."))];
		Draft->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("DipDemandNote",
			"Verlangt ein Angebot nur etwas vom Partner, ist es eine Forderung."))];
		TArray<FKodDiplomacyTerm> Terms;
		struct FDraftTerm { uint32 Bit; EKodTermKind Kind; EKodTermSide Side; };
		const FDraftTerm Map[] = {
			{1, EKodTermKind::Relations, EKodTermSide::Proposer},
			{2, EKodTermKind::Recognize, EKodTermSide::Proposer},
			{4, EKodTermKind::Recognize, EKodTermSide::Addressee},
			{8, EKodTermKind::Embassy, EKodTermSide::Proposer},
			{16, EKodTermKind::Embassy, EKodTermSide::Addressee},
			{32, EKodTermKind::Trade, EKodTermSide::Proposer},
		};
		for (const FDraftTerm& Entry : Map)
		{
			if ((DipDraft & Entry.Bit) != 0)
			{
				FKodDiplomacyTerm Term;
				Term.Kind = Entry.Kind;
				Term.Side = Entry.Side;
				Terms.Add(Term);
			}
		}
		for (const uint64 Key : DipClaims)
		{
			FKodDiplomacyTerm Term;
			Term.Kind = EKodTermKind::DropClaim;
			Term.Side = (Key >> 32) != 0 ? EKodTermSide::Addressee : EKodTermSide::Proposer;
			Term.Region = static_cast<uint32>(Key & MAX_uint32);
			Terms.Add(Term);
		}
		// The core accepts 1 to 8 terms per offer (#287).
		const bool bSendable = !Terms.IsEmpty() && Terms.Num() <= 8;
		auto Send = [this, Me, Partner, Terms](uint32 Counters)
		{
			return [this, Me, Partner, Terms, Counters](FKodDiplomacyRegistry& Reg)
			{
				if (Terms.IsEmpty())
				{
					DipInputError = LOCTEXT("DipNoTerms", "Mindestens eine Bedingung wählen.");
					return;
				}
				if (Reg.Propose(Me, Partner, Terms, Counters))
				{
					DipDraft = 0;
					DipClaims.Reset();
					Rebuild();
				}
			};
		};
		if (Terms.Num() > 8)
		{
			Draft->AddSlot().AutoHeight().Padding(4.f, 2.f)
			[Note(FText::Format(LOCTEXT("DipTooManyTerms", "Ein Angebot hat höchstens 8 Bedingungen (gewählt: {0})."), FText::AsNumber(Terms.Num())), true)];
		}
		Draft->AddSlot().AutoHeight().Padding(2.f, 6.f, 2.f, 2.f)
		[MakeButton(LOCTEXT("DipSend", "Angebot senden"), WithRegistry(Send(0)), true, bSendable)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipDraft", "Neues Angebot"), Draft)];

		// Proposals with this partner, newest first.
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (int32 Index = Data.Proposals.Num() - 1; Index >= 0; --Index)
		{
			const FKodDiplomacyProposal& P = Data.Proposals[Index];
			if (P.From != Partner && P.To != Partner)
			{
				continue;
			}
			const bool bIncoming = P.To == Me;
			List->AddSlot().AutoHeight()[Row(FText::Format(P.bDemand ? LOCTEXT("DipDemandRow", "Forderung {0} · {1} · {2}") : LOCTEXT("DipProposalRow", "Angebot {0} · {1} · {2}"), FText::AsNumber(P.Id),
				bIncoming ? LOCTEXT("DipIncoming", "an uns") : LOCTEXT("DipOutgoing", "von uns"), FKodMarketRegistry::PeriodText(P.CreatedYear, P.CreatedMonth)),
				FKodDiplomacyRegistry::ProposalStatusName(P.Status), P.Status == EKodProposalStatus::Open && bIncoming, true)];
			for (const FKodDiplomacyTerm& Term : P.Terms)
			{
				List->AddSlot().AutoHeight().Padding(12.f, 0.f, 2.f, 0.f)[Note(FKodDiplomacyRegistry::TermText(Term, P.From, P.To))];
			}
			if (P.Counters != 0)
			{
				List->AddSlot().AutoHeight().Padding(12.f, 0.f, 2.f, 0.f)[Note(FText::Format(LOCTEXT("DipCounters", "Gegenangebot zu Angebot {0}"), FText::AsNumber(P.Counters)))];
			}
			if (P.Status != EKodProposalStatus::Open)
			{
				continue;
			}
			const uint32 Id = P.Id;
			const TSharedRef<SUniformGridPanel> Answer = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			if (bIncoming)
			{
				Answer->AddSlot(0, 0)[MakeButton(LOCTEXT("DipAccept", "Annehmen"), WithRegistry([Me, Id](FKodDiplomacyRegistry& Reg) { Reg.Respond(Me, Id, true); }), true)];
				Answer->AddSlot(1, 0)[MakeButton(LOCTEXT("DipReject", "Ablehnen"), WithRegistry([Me, Id](FKodDiplomacyRegistry& Reg) { Reg.Respond(Me, Id, false); }))];
				Answer->AddSlot(2, 0)[MakeButton(LOCTEXT("DipCounter", "Gegenangebot"), WithRegistry(Send(Id)), false, bSendable)];
			}
			else
			{
				Answer->AddSlot(0, 0)[MakeButton(LOCTEXT("DipWithdraw", "Zurückziehen"), WithRegistry([Me, Id](FKodDiplomacyRegistry& Reg) { Reg.Withdraw(Me, Id); }))];
			}
			List->AddSlot().AutoHeight().Padding(0.f, 2.f, 0.f, 6.f)[Answer];
		}
		if (List->NumSlots() == 0)
		{
			List->AddSlot().AutoHeight()[Note(LOCTEXT("DipNoProposals", "Noch keine Angebote mit diesem Staat."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipProposals", "Verhandlungen"), List)];
		return Box;
	}

	// Embassies: ours in the partner's capital and the partner's with us.
	const TSharedRef<SVerticalBox> Ours = SNew(SVerticalBox);
	if (!Data.bEmbassiesAvailable)
	{
		Ours->AddSlot().AutoHeight().Padding(2.f)[Note(FText::Format(LOCTEXT("DipEmbassyEpoch", "Ständige Botschaften: verfügbar ab {0}"),
			FText::AsNumber(Data.EmbassyYear, &FNumberFormattingOptions::DefaultNoGrouping())), true)];
	}
	auto EmbassyText = [](const FKodEmbassyInfo& E)
	{
		if (!E.bOpen)
		{
			return LOCTEXT("DipEmbassyNone", "Keine");
		}
		return E.Envoy != 0
			? FText::Format(LOCTEXT("DipEmbassyEnvoy", "Seit {0} · Gesandter {1}"), FKodMarketRegistry::PeriodText(E.SinceYear, E.SinceMonth), FText::AsNumber(E.Envoy))
			: FText::Format(LOCTEXT("DipEmbassyNoEnvoy", "Seit {0} · ohne Gesandten"), FKodMarketRegistry::PeriodText(E.SinceYear, E.SinceMonth));
	};
	Ours->AddSlot().AutoHeight()[Row(LOCTEXT("DipOurEmbassy", "Unsere Botschaft"), EmbassyText(R.EmbassyOut), false, true)];
	Ours->AddSlot().AutoHeight()[Row(LOCTEXT("DipAccreditedOut", "Akkreditiert"), KodDipYesNo(R.bAccreditedOut))];
	if (R.EmbassyOut.bOpen)
	{
		Ours->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("DipCloseOurs", "Botschaft schließen"), WithRegistry([Me, Partner](FKodDiplomacyRegistry& Reg) { Reg.CloseEmbassy(Me, Me, Partner); }))];
	}
	else
	{
		Ours->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("DipEnvoyNote", "Gesandter (F-08-Person, 0 = keiner)"))];
		Ours->AddSlot().AutoHeight().Padding(2.f)
		[
			SNew(SEditableTextBox).HintText(LOCTEXT("DipEnvoyHint", "Gesandter …")).Text(FText::FromString(DipEnvoy))
			.OnTextChanged_Lambda([this](const FText& T) { DipEnvoy = T.ToString(); })
		];
		const bool bCanOpen = Data.bEmbassiesAvailable && R.bRelations && R.bRecognizedBy && R.bAccreditedOut;
		if (!bCanOpen && Data.bEmbassiesAvailable)
		{
			Ours->AddSlot().AutoHeight().Padding(2.f)[Note(LOCTEXT("DipEmbassyNeeds",
				"Eine Botschaft braucht diplomatische Beziehungen, die Anerkennung durch den Gaststaat und eine vereinbarte Akkreditierung."), true)];
		}
		Ours->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("DipOpenOurs", "Botschaft eröffnen"), WithRegistry([this, Me, Partner](FKodDiplomacyRegistry& Reg)
		{
			const TOptional<uint32> Envoy = KodDipNumber(DipEnvoy, true);
			if (!Envoy)
			{
				DipInputError = LOCTEXT("DipBadEnvoy", "Eine nichtnegative ganze Zahl als Gesandten eingeben.");
				return;
			}
			Reg.OpenEmbassy(Me, Partner, *Envoy);
		}), true, bCanOpen)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipOurs", "Bei diesem Staat"), Ours)];
	const TSharedRef<SVerticalBox> Theirs = SNew(SVerticalBox);
	Theirs->AddSlot().AutoHeight()[Row(LOCTEXT("DipTheirEmbassy", "Seine Botschaft"), EmbassyText(R.EmbassyIn), false, true)];
	Theirs->AddSlot().AutoHeight()[Row(LOCTEXT("DipAccreditedIn", "Akkreditiert"), KodDipYesNo(R.bAccreditedIn))];
	if (R.EmbassyIn.bOpen)
	{
		Theirs->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("DipExpel", "Botschaft ausweisen"), WithRegistry([Me, Partner](FKodDiplomacyRegistry& Reg) { Reg.CloseEmbassy(Me, Partner, Me); }))];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("DipTheirs", "Bei uns"), Theirs)];
	return Box;
}

namespace
{
	/** Name of an AI state; the AI world has its own seeded test states, not atlas polities. */
	FText KodAiName(uint32 Id)
	{
		return FText::Format(LOCTEXT("AiStateName", "Staat {0}"), FText::AsNumber(Id));
	}

	/** Every term of an offer, as seen by its addressee (#370). */
	FText KodAiOfferTerms(const FKodAiOffer& O)
	{
		const FText From = KodAiName(O.From);
		TArray<FText> Parts;
		for (const FKodAiOfferTerm& T : O.Terms)
		{
			if (T.Term == TEXT("relations"))
			{
				Parts.Add(LOCTEXT("AiTermRelations", "Beziehungen"));
			}
			else if (T.Term == TEXT("trade"))
			{
				Parts.Add(LOCTEXT("AiTermTrade", "Handelsabkommen"));
			}
			else if (T.Term == TEXT("recognize"))
			{
				Parts.Add(T.bProposer ? FText::Format(LOCTEXT("AiTermRecognized", "{0} erkennt dich an"), From)
					: FText::Format(LOCTEXT("AiTermRecognize", "du erkennst {0} an"), From));
			}
			else if (T.Term == TEXT("embassy"))
			{
				Parts.Add(T.bProposer ? FText::Format(LOCTEXT("AiTermEmbassyIn", "Botschaft von {0} bei dir"), From)
					: FText::Format(LOCTEXT("AiTermEmbassyOut", "deine Botschaft bei {0}"), From));
			}
			else if (T.Term == TEXT("drop_claim"))
			{
				Parts.Add(T.bProposer ? FText::Format(LOCTEXT("AiTermTheyWaive", "{0} verzichtet auf den Anspruch auf Region {1}"), From, FText::AsNumber(T.Region))
					: FText::Format(LOCTEXT("AiTermYouWaive", "du verzichtest auf deinen Anspruch auf Region {0}"), FText::AsNumber(T.Region)));
			}
		}
		return FText::Join(FText::FromString(TEXT(", ")), Parts);
	}

	/** Money in millions with one decimal ("124,0 Mio. Taler"). */
	FText KodAiMoney(int64 Value)
	{
		FNumberFormattingOptions Options;
		Options.MinimumFractionalDigits = 1;
		Options.MaximumFractionalDigits = 1;
		return FText::Format(LOCTEXT("AiMoney", "{0} Mio. Taler"), FText::AsNumber(static_cast<double>(Value) / 1.0e6, &Options));
	}

	const TCHAR* const KodAiRoman[] = {TEXT("I"), TEXT("II"), TEXT("III"), TEXT("IV"), TEXT("V")};
}

void SKodAtlasPanel::SetGameOpen(bool bOpen)
{
	if (bOpen)
	{
		bSettings = bNotes = bSearch = bStats = bDynasty = bElections = bJustice = bCulture = bWelfare = bOpinion = bEnvironment = bResearch = bTreaty = false;
	}
	bGamePanel = bOpen;
	bAiPanel = bAiPanel && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bFirm = bFirm && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	GameNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetGameTab(uint8 Tab)
{
	GameTab = FMath::Min<uint8>(Tab, 2);
	GameNote = FText::GetEmpty();
	Rebuild();
}

namespace
{
	FText KodGameModeName(bool bSandbox)
	{
		return bSandbox ? LOCTEXT("GameSandbox", "Sandkasten") : LOCTEXT("GameRealism", "Realismus");
	}

	FText KodGameSpeedLine(uint8 Speed)
	{
		return FText::Format(LOCTEXT("GameSpeedLine", "{0} · {1} Tage/s"), FKodGameRegistry::SpeedText(Speed),
			FText::AsNumber(FKodGameRegistry::DaysPerSecond(Speed)));
	}
}

TArray<FText> SKodAtlasPanel::GetGameTexts() const
{
	TArray<FText> Out;
	const FKodGameRegistry* Game = ViewModel.IsValid() ? ViewModel->GetGameRegistry() : nullptr;
	if (!Game || !Game->IsValid())
	{
		return Out;
	}
	const FKodGameView& V = Game->View();
	Out.Add(KodGameModeName(V.bSandbox));
	Out.Add(FKodGameRegistry::DateText(V));
	Out.Add(KodGameSpeedLine(V.Speed));
	Out.Add(V.bPaused ? LOCTEXT("GamePausedYes", "Ja") : LOCTEXT("GamePausedNo", "Nein"));
	Out.Add(FKodGameRegistry::AutosaveName(V.Autosave));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildClockBar()
{
	FKodGameRegistry* Game = ViewModel.IsValid() ? ViewModel->GetGameRegistry() : nullptr;
	if (!Game || !Game->IsValid())
	{
		return SNullWidget::NullWidget;
	}
	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto With = [Weak](TFunction<void(FKodGameRegistry&)> Command)
	{
		return [Weak, Command]()
		{
			if (const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin())
			{
				if (FKodGameRegistry* Reg = Model->GetGameRegistry())
				{
					Command(*Reg);
				}
			}
		};
	};
	const FKodGameView& V = Game->View();
	const uint8 Next = V.Speed % 5 + 1;
	// F-42: tooltips name the shortcut; command centre, notifications and settings sit next to System.
	FKodUxRegistry* Ux = ViewModel->GetUxRegistry();
	auto UxTip = [Ux](uint8 Action)
	{
		if (Ux)
		{
			for (const FKodUxShortcut& S : Ux->View().Shortcuts)
			{
				if (S.Action == Action)
				{
					return FText::Format(LOCTEXT("UxTip", "{0} ({1})"), FKodUxRegistry::ActionName(Action), FKodUxRegistry::ChordText(S.Key, S.Mods));
				}
			}
		}
		return FText::GetEmpty();
	};
	auto ClockUxSlots = [this, Ux, &UxTip]()
	{
		const TSharedRef<SHorizontalBox> UxRow = SNew(SHorizontalBox);
		// F-38: statistics (mockup f38) next to search, notifications and settings.
		if (ViewModel.IsValid() && ViewModel->GetStatsRegistry())
		{
			UxRow->AddSlot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockStats", "Statistiken"), [this]() { SetStatsOpen(!bStats); }, bStats)];
		}
		if (Ux && Ux->IsValid())
		{
			UxRow->AddSlot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockSearch", "Suche"), [this]() { SetSearchOpen(!bSearch); }, bSearch, true,
				UxTip(FKodUxRegistry::Search))];
			const int32 Unread = Ux->View().Unread;
			UxRow->AddSlot().AutoWidth().Padding(2.f)[MakeButton(Unread > 0 ? FText::Format(LOCTEXT("ClockNotesN", "Meldungen ({0})"), FText::AsNumber(Unread))
				: LOCTEXT("ClockNotes", "Meldungen"), [this]() { SetNotesOpen(!bNotes); }, bNotes)];
			UxRow->AddSlot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockSettings", "Einstellungen"), [this]() { SetSettingsOpen(!bSettings); }, bSettings, true,
				UxTip(FKodUxRegistry::Settings))];
		}
		return MoveTemp(SHorizontalBox::Slot().AutoWidth()[UxRow]);
	};
	// Mockup top bar: date, pause, run, faster, speed; "System" opens the game panel.
	return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Panel).Padding(FMargin(8.f, 4.f))
	[
		SNew(SHorizontalBox)
		+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f, 10.f, 0.f)
		[
			SNew(SBox).MinDesiredWidth(170.f)
			[
				SNew(STextBlock).Font(KodStyle::Font(12, true)).ColorAndOpacity(KodStyle::Brass)
				.Text_Lambda([Weak]()
				{
					const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin();
					const FKodGameRegistry* Reg = Model ? Model->GetGameRegistry() : nullptr;
					return Reg ? FKodGameRegistry::DateText(Reg->View()) : FText::GetEmpty();
				})
			]
		]
		+ SHorizontalBox::Slot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockPause", "Pause"), With([](FKodGameRegistry& R) { R.SetPaused(true); }), V.bPaused)]
		+ SHorizontalBox::Slot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockRun", "Start"), With([](FKodGameRegistry& R) { R.SetPaused(false); }), !V.bPaused)]
		+ SHorizontalBox::Slot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockFaster", "»"), With([Next](FKodGameRegistry& R) { R.SetSpeed(Next); }))]
		+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
		[SNew(STextBlock).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Text).Text(FText::Format(LOCTEXT("ClockSpeed", "×{0}"), FText::AsNumber(V.Speed)))]
		+ SHorizontalBox::Slot().AutoWidth().Padding(2.f)[MakeButton(LOCTEXT("ClockSystem", "System"), [this]() { SetGameOpen(!bGamePanel); }, bGamePanel,
			true, UxTip(FKodUxRegistry::GameControl))]
		+ ClockUxSlots()
	];
}

TSharedRef<SWidget> SKodAtlasPanel::BuildGamePanel()
{
	FKodGameRegistry* Game = ViewModel->GetGameRegistry();
	auto Note = [](const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("GameTitle", "Spielsteuerung")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([this]() { SetGameOpen(false); })]
		]
	];
	if (!Game || !Game->IsValid())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)
		[Note(Game ? Game->View().Error : LOCTEXT("GameUnavailable", "Kein Spiel geladen."), true)];
		return Box;
	}
	const FKodGameView V = Game->View();

	// Tabs (mockup: Spielmodus, Zeit, Spielstände).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("GameTabMode", "Spielmodus"), LOCTEXT("GameTabTime", "Zeit"), LOCTEXT("GameTabSaves", "Spielstände")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetGameTab(Index); }, GameTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];
	const FText Message = !GameNote.IsEmpty() ? GameNote : Game->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 1.f)[Note(Message, GameNote.IsEmpty() && Game->IsMessageError())];
	}

	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto With = [this, Weak](TFunction<void(FKodGameRegistry&)> Command)
	{
		return [this, Weak, Command]()
		{
			GameNote = FText::GetEmpty();
			if (const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin())
			{
				if (FKodGameRegistry* Reg = Model->GetGameRegistry())
				{
					Command(*Reg);
				}
			}
			Rebuild();
		};
	};
	const FText Control = V.Player != 0 ? FText::Format(LOCTEXT("GamePlayerState", "Spieler · {0}"), KodAiName(V.Player))
		: LOCTEXT("GameObserver", "Beobachter");

	if (GameTab == 0)
	{
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("GameMode", "Modus"), KodGameModeName(V.bSandbox))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("GameComplexity", "Komplexität"), FKodGameRegistry::ComplexityName(V.Complexity))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("GameControl", "Steuerung"), Control)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("GameStart", "Datum"), FKodGameRegistry::DateText(V))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameRunning", "Laufendes Spiel"), Details)];
		Box->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(V.Player != 0 ? LOCTEXT("GameToObserver", "Beobachtermodus") : LOCTEXT("GameTakeState", "Staat 1 übernehmen"),
			With([Player = V.Player](FKodGameRegistry& R) { R.SetObserver(Player != 0 ? 0 : 1); }))];
		Box->AddSlot().AutoHeight().Padding(4.f, 2.f)
		[Note(V.bSandbox ? LOCTEXT("GameSandboxRules", "Sandkasten: Datumssprünge und Charakteränderungen erlaubt.")
			: LOCTEXT("GameRealismRules", "Realismus: Die Zeit läuft nur vorwärts, ohne Sprünge."))];

		// New game: mode, complexity, start year (astronomical; year 0 = 1 v. Chr.).
		const TSharedRef<SVerticalBox> Setup = SNew(SVerticalBox);
		const TSharedRef<SUniformGridPanel> Modes = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Modes->AddSlot(0, 0)[MakeButton(KodGameModeName(false), [this]() { bNewSandbox = false; Rebuild(); }, !bNewSandbox)];
		Modes->AddSlot(1, 0)[MakeButton(KodGameModeName(true), [this]() { bNewSandbox = true; Rebuild(); }, bNewSandbox)];
		Setup->AddSlot().AutoHeight()[Modes];
		const TSharedRef<SUniformGridPanel> Levels = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		const FText LevelLabels[] = {LOCTEXT("GameSimple", "Einfach"), LOCTEXT("GameStandard", "Standard"), LOCTEXT("GameFull", "Voll")};
		for (uint8 Index = 0; Index < 3; ++Index)
		{
			Levels->AddSlot(Index, 0)[MakeButton(LevelLabels[Index], [this, Index]() { NewComplexity = Index; Rebuild(); }, NewComplexity == Index)];
		}
		Setup->AddSlot().AutoHeight()[Levels];
		const bool bBc = NewYear <= 0;
		Setup->AddSlot().AutoHeight()[Row(LOCTEXT("GameNewStart", "Start"),
			FKodGameRegistry::DateText(1, 1, bBc, bBc ? 1 - NewYear : NewYear))];
		const TSharedRef<SUniformGridPanel> Years = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		const int32 Steps[] = {-100, -10, -1, 1, 10, 100};
		for (int32 Index = 0; Index < 6; ++Index)
		{
			const int32 Delta = Steps[Index];
			Years->AddSlot(Index, 0)[MakeButton(FText::FromString(FString::Printf(TEXT("%+d"), Delta)),
				[this, Delta]() { NewYear = FMath::Clamp(NewYear + Delta, -4999, 4999); Rebuild(); })];
		}
		Setup->AddSlot().AutoHeight()[Years];
		Setup->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(LOCTEXT("GameNew", "Neues Spiel starten"), With([this](FKodGameRegistry& R)
		{
			if (R.NewGame(bNewSandbox, NewComplexity, NewYear, 1, 1, true))
			{
				GameNote = LOCTEXT("GameStarted", "Neues Spiel gestartet (pausiert).");
			}
		}))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameNewTitle", "Neues Spiel"), Setup)];
	}
	else if (GameTab == 1)
	{
		// Time / selection (mockup: Pause, 1×–5×).
		const TSharedRef<SUniformGridPanel> Speeds = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Speeds->AddSlot(0, 0)[MakeButton(LOCTEXT("GamePause", "Pause"), With([Paused = V.bPaused](FKodGameRegistry& R) { R.SetPaused(!Paused); }), V.bPaused)];
		for (uint8 Speed = 1; Speed <= 5; ++Speed)
		{
			Speeds->AddSlot(Speed, 0)[MakeButton(FKodGameRegistry::SpeedText(Speed), With([Speed](FKodGameRegistry& R)
			{
				R.SetSpeed(Speed);
				R.SetPaused(false);
			}), !V.bPaused && V.Speed == Speed)];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameTime", "Zeit / Auswahl"), Speeds)];

		// Details (mockup: Modus, Datum, Geschwindigkeit, Pause, Autosave).
		const TArray<FText> Texts = GetGameTexts();
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		const FText Labels[] = {LOCTEXT("GameMode", "Modus"), LOCTEXT("GameDate", "Datum"), LOCTEXT("GameSpeed", "Geschwindigkeit"),
			LOCTEXT("GamePaused", "Pause"), LOCTEXT("GameAutosave", "Autosave")};
		for (int32 Index = 0; Index < Texts.Num() && Index < 5; ++Index)
		{
			Details->AddSlot().AutoHeight()[Row(Labels[Index], Texts[Index])];
		}
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("GameControl", "Steuerung"), Control)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameDetails", "Details"), Details)];

		// Actions: single steps, sandbox jumps, replay.
		const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("GameDay", "+1 Tag"), With([](FKodGameRegistry& R) { R.AdvanceDays(1); }))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("GameMonth", "+30 Tage"), With([](FKodGameRegistry& R) { R.AdvanceDays(30); }))];
		const int32 Era = V.bBc ? -V.EraYear : V.EraYear;
		auto Jump = [Era, Month = V.Month, Day = V.Day](int32 Years)
		{
			return [Era, Month, Day, Years](FKodGameRegistry& R)
			{
				// Era years skip zero: 1 v. Chr. + 1 = 1 n. Chr.
				int32 Target = Era + Years;
				if (Era < 0 && Target >= 0)
				{
					++Target;
				}
				R.JumpTo(Target < 0, FMath::Abs(Target), static_cast<uint8>(Month), static_cast<uint8>(FMath::Min(Day, 28)));
			};
		};
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("GameJump1", "Sprung +1 Jahr"), With(Jump(1)), false, V.bSandbox)];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("GameJump10", "Sprung +10 Jahre"), With(Jump(10)), false, V.bSandbox)];
		Actions->AddSlot(0, 2)[MakeButton(LOCTEXT("GameReplay", "Replay"), With([this, Months = V.Months](FKodGameRegistry& R)
		{
			bool bEqual = false;
			if (R.ReplayCheck(bEqual))
			{
				GameNote = bEqual ? FText::Format(LOCTEXT("GameReplayOk", "Replay identisch: {0} Monate erneut simuliert."), FText::AsNumber(Months))
					: LOCTEXT("GameReplayDiff", "Replay weicht ab.");
			}
		}))];
		Actions->AddSlot(1, 2)[MakeButton(LOCTEXT("GameSaveQuick", "Spiel speichern"), [this]() { SetGameTab(2); })];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameActions", "Aktionen"), Actions)];
		if (!V.bSandbox)
		{
			Box->AddSlot().AutoHeight().Padding(4.f, 2.f)[Note(LOCTEXT("GameJumpSandbox", "Datumssprünge gibt es nur im Sandkasten."))];
		}
	}
	else
	{
		// Saves: manual save, fork, autosave policy, list with load.
		const FString Name = Game->NextSaveName();
		const FString Current = V.SaveName;
		const TSharedRef<SUniformGridPanel> SaveActions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		SaveActions->AddSlot(0, 0)[MakeButton(LOCTEXT("GameSave", "Spiel speichern"), With([this, Name](FKodGameRegistry& R)
		{
			R.Save(Name, 0);
		}))];
		SaveActions->AddSlot(1, 0)[MakeButton(LOCTEXT("GameFork", "Abzweigung speichern"), With([Name, Current](FKodGameRegistry& R)
		{
			R.Save(Current.IsEmpty() ? Name : R.NextForkName(Current), 2);
		}), false, !Current.IsEmpty())];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameSaveTitle", "Speichern"), SaveActions)];
		Box->AddSlot().AutoHeight()[Row(LOCTEXT("GameCurrentSave", "Aktueller Spielstand"),
			Current.IsEmpty() ? LOCTEXT("GameUnsaved", "nicht gespeichert") : FText::FromString(Current))];
		const TSharedRef<SUniformGridPanel> Auto = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		for (uint8 Policy = 0; Policy < 3; ++Policy)
		{
			Auto->AddSlot(Policy, 0)[MakeButton(FKodGameRegistry::AutosaveName(Policy), With([Policy](FKodGameRegistry& R) { R.SetAutosave(Policy); }), V.Autosave == Policy)];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameAutosaveTitle", "Autosave (3 Plätze, rotierend)"), Auto)];

		const TArray<FKodSaveInfo> Saves = Game->ListSaves();
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		if (Saves.IsEmpty())
		{
			List->AddSlot().AutoHeight().Padding(4.f)[Note(LOCTEXT("GameNoSaves", "Noch keine Spielstände."))];
		}
		for (const FKodSaveInfo& S : Saves)
		{
			const FText Line = S.bBroken ? FText::Format(LOCTEXT("GameSaveBroken", "{0} · {1}"), FText::FromString(FPaths::GetCleanFilename(S.Path)), S.Error)
				: FText::Format(LOCTEXT("GameSaveLine", "{0} · {1} · {2} · {3}"), FText::FromString(S.Name), FKodGameRegistry::KindName(S.Kind),
					FKodGameRegistry::DateText(S.Day, S.Month, S.bBc, S.EraYear), KodGameModeName(S.bSandbox));
			const FString Path = S.Path;
			List->AddSlot().AutoHeight().Padding(2.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
				[SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(S.bBroken ? KodStyle::Warning : KodStyle::Text).AutoWrapText(true).Text(Line)]
				+ SHorizontalBox::Slot().AutoWidth()
				[MakeButton(LOCTEXT("GameLoad", "Laden"), With([Path](FKodGameRegistry& R) { R.Load(Path); }), false, !S.bBroken)]
			];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("GameSavesTitle", "Spielstände"), SNew(SBox).MaxDesiredHeight(360.f)[SNew(SScrollBox) + SScrollBox::Slot()[List]])];
	}
	return Box;
}

void SKodAtlasPanel::SetAiOpen(bool bOpen)
{
	bAiPanel = bOpen;
	bGamePanel = bGamePanel && !bOpen;
	bDiplomacy = bDiplomacy && !bOpen;
	bNetwork = bNetwork && !bOpen;
	bCurrency = bCurrency && !bOpen;
	bFirm = bFirm && !bOpen;
	bSettlement = bSettlement && !bOpen;
	bMarket = bMarket && !bOpen;
	bPersonEditor = bPersonEditor && !bOpen;
	bConstitution = bConstitution && !bOpen;
	bAdministration = bAdministration && !bOpen;
	bLegislation = bLegislation && !bOpen;
	bBudget = bBudget && !bOpen;
	bPopulation = bPopulation && !bOpen;
	AiNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetAiTab(uint8 Tab, uint32 Polity)
{
	AiTab = FMath::Min<uint8>(Tab, 2);
	if (Polity != 0)
	{
		AiPolity = Polity;
	}
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetAiTexts() const
{
	TArray<FText> Out;
	const FKodAiRegistry* Registry = ViewModel.IsValid() ? ViewModel->GetAiRegistry() : nullptr;
	if (!Registry || AiPolity == 0)
	{
		return Out;
	}
	const FKodAiView V = Registry->View(AiPolity);
	if (!V.Error.IsEmpty() || !V.bHasPolity)
	{
		return Out;
	}
	const FKodAiGoalInfo Top = V.TopGoal();
	Out.Add(KodAiName(AiPolity));
	Out.Add(FKodAiRegistry::GoalName(Top.Goal));
	Out.Add(FText::AsNumber(Top.Priority));
	Out.Add(KodAiMoney(V.bHasPlan ? V.PlanTotal : 0));
	Out.Add(!V.bAi ? LOCTEXT("AiPlayerDecides", "Spieler entscheidet")
		: V.NextMonth == 0 ? LOCTEXT("AiCalendarEnd", "Kalenderende")
		: FText::Format(LOCTEXT("AiNextValue", "1. {0}"), FKodAiRegistry::PeriodText(V.NextYear, V.NextMonth)));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildAiPanel()
{
	FKodAtlasViewModel& VM = *ViewModel;
	FKodAiRegistry* Registry = VM.GetAiRegistry();
	const FKodAiView World = Registry->View(0);
	AiTab = FMath::Min<uint8>(AiTab, 2);
	auto Note = [](const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true);
	};
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("AiTitle", "Autonome Staaten")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()
			[MakeCloseButton([this]() { SetAiOpen(false); })]
		]
	];
	if (!World.Error.IsEmpty() || World.Agents.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)
		[Note(World.Error.IsEmpty() ? LOCTEXT("AiNoStates", "Es gibt keine autonomen Staaten.") : World.Error, !World.Error.IsEmpty())];
		return Box;
	}
	if (!World.Agents.ContainsByPredicate([this](const FKodAiAgentInfo& A) { return A.Id == AiPolity; }))
	{
		AiPolity = World.Agents[0].Id;
		bAiOptions = false;
	}
	const FKodAiView V = Registry->View(AiPolity);
	if (!V.Error.IsEmpty() || !V.bHasPolity)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[Note(V.Error.IsEmpty() ? LOCTEXT("AiNoView", "Keine Daten zu diesem Staat.") : V.Error, true)];
		return Box;
	}

	// Tabs (mockup: KI-Ziele, Entscheidungen, Debug).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("AiTabGoals", "KI-Ziele"), LOCTEXT("AiTabDecisions", "Entscheidungen"), LOCTEXT("AiTabDebug", "Debug")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetAiTab(Index); }, AiTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];
	Box->AddSlot().AutoHeight().Padding(4.f, 2.f)
	[Note(FText::Format(LOCTEXT("AiScope", "{0} · {1} · {2} Staaten · {3}"),
		FKodAiRegistry::PeriodText(World.Year, World.Month), World.bSandbox ? LOCTEXT("AiSandbox", "Sandkasten") : LOCTEXT("AiRealism", "Realismus"),
		FText::AsNumber(World.Agents.Num()), V.bAi ? LOCTEXT("AiControlled", "KI-gesteuert") : LOCTEXT("AiPlayer", "Spieler-gesteuert")))];
	const FText Message = !AiNote.IsEmpty() ? AiNote : Registry->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 1.f)[Note(Message, AiNote.IsEmpty())];
	}

	// State picker cycles through the agents.
	TArray<uint32> Ids;
	for (const FKodAiAgentInfo& A : World.Agents)
	{
		Ids.Add(A.Id);
	}
	const uint32 Current = AiPolity;
	Box->AddSlot().AutoHeight().Padding(2.f)
	[MakeButton(FText::Format(LOCTEXT("AiPick", "Staat: {0}"), KodAiName(Current)), [this, Ids, Current]()
	{
		AiPolity = Ids[(Ids.IndexOfByKey(Current) + 1) % Ids.Num()];
		AiNote = FText::GetEmpty();
		Rebuild();
	}, false, Ids.Num() > 1)];

	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto WithRegistry = [this, Weak](TFunction<void(FKodAiRegistry&)> Command)
	{
		return [this, Weak, Command]()
		{
			AiNote = FText::GetEmpty();
			if (const TSharedPtr<FKodAtlasViewModel> Model = Weak.Pin())
			{
				if (FKodAiRegistry* Reg = Model->GetAiRegistry())
				{
					Command(*Reg);
				}
			}
			Rebuild();
		};
	};

	if (AiTab == 0)
	{
		// Indicators: one bar per goal priority (mockup I–IV).
		const TSharedRef<SVerticalBox> Bars = SNew(SVerticalBox);
		for (int32 Index = 0; Index < V.Goals.Num() && Index < 5; ++Index)
		{
			const FKodAiGoalInfo& G = V.Goals[Index];
			const float Fill = FMath::Clamp(G.Priority / 100.f, 0.f, 1.f);
			Bars->AddSlot().AutoHeight().Padding(2.f, 2.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(150.f)[SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)
					.Text(FText::Format(LOCTEXT("AiBarLabel", "{0} · {1}"), FText::FromString(KodAiRoman[Index]), FKodAiRegistry::GoalName(G.Goal)))]]
				+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
				[
					SNew(SBox).HeightOverride(10.f)
					[
						SNew(SHorizontalBox)
						+ SHorizontalBox::Slot().FillWidth(FMath::Max(Fill, 0.001f))
						[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(FLinearColor(0.45f, 0.58f, 0.32f))]
						+ SHorizontalBox::Slot().FillWidth(FMath::Max(1.f - Fill, 0.001f))
						[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header)]
					]
				]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)
				[SNew(SBox).WidthOverride(28.f)[SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Text).Text(FText::AsNumber(G.Priority))]]
			];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiIndicators", "Indikatoren"), Bars)];

		// Details (mockup: Staat, Ziel, Priorität, Budget, Nächste Entscheidung).
		const FKodAiGoalInfo Top = V.TopGoal();
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AiState", "Staat"), KodAiName(AiPolity))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AiGoal", "Ziel"), FKodAiRegistry::GoalName(Top.Goal))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AiPriority", "Priorität"), FText::AsNumber(Top.Priority), Top.Priority >= 80)];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AiBudget", "Budget"), KodAiMoney(V.bHasPlan ? V.PlanTotal : 0))];
		// A player-controlled state has no AI dates (#293).
		const FText PlayerDecides = LOCTEXT("AiPlayerDecides", "Spieler entscheidet");
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AiNext", "Nächste Entscheidung"),
			!V.bAi ? PlayerDecides
			: V.NextMonth == 0 ? LOCTEXT("AiCalendarEnd", "Kalenderende")
			: FText::Format(LOCTEXT("AiNextValue", "1. {0}"), FKodAiRegistry::PeriodText(V.NextYear, V.NextMonth)))];
		Details->AddSlot().AutoHeight()[Row(LOCTEXT("AiFiscal", "Nächster Haushalt"),
			!V.bAi ? PlayerDecides
			: !V.bFiscalAhead ? LOCTEXT("AiCalendarEnd", "Kalenderende")
			: FText::Format(LOCTEXT("AiFiscalValue", "1. Januar {0}"), FText::FromString(FString::FromInt(V.NextFiscalYear))))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiDetails", "Details"), Details)];

		// Actions (mockup: Ziele, Optionen, Begründung, Replay).
		const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("AiGoals", "Ziele"), [this]() { bAiOptions = false; SetAiTab(0); }, !bAiOptions)];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("AiOptions", "Optionen"), [this]() { bAiOptions = !bAiOptions; Rebuild(); }, bAiOptions)];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("AiReasons", "Begründung"), [this]() { bAiReasons = true; SetAiTab(1); })];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("AiReplay", "Replay"), WithRegistry([this, Months = World.Months](FKodAiRegistry& Reg)
		{
			bool bEqual = false;
			if (Reg.ReplayCheck(bEqual))
			{
				AiNote = bEqual
					? FText::Format(LOCTEXT("AiReplayOk", "Replay identisch: {0} Monate erneut simuliert, gleiche Entscheidungen."), FText::AsNumber(Months))
					: LOCTEXT("AiReplayDiff", "Replay weicht ab: die Entscheidungen sind nicht reproduzierbar.");
			}
		}))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiActions", "Aktionen"), Actions)];

		if (bAiOptions)
		{
			const TSharedRef<SVerticalBox> Options = SNew(SVerticalBox);
			const uint32 Polity = AiPolity;
			const bool bAi = V.bAi;
			Options->AddSlot().AutoHeight().Padding(2.f)
			[MakeButton(bAi ? LOCTEXT("AiToPlayer", "Steuerung übernehmen") : LOCTEXT("AiToAi", "Der KI übergeben"),
				WithRegistry([Polity, bAi](FKodAiRegistry& Reg) { Reg.SetControl(Polity, !bAi); }))];
			const uint8 Decisions = V.Decisions;
			const TSharedRef<SUniformGridPanel> Budget = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			Budget->AddSlot(0, 0)[MakeButton(LOCTEXT("AiLess", "Weniger Entscheidungen"),
				WithRegistry([Polity, Decisions](FKodAiRegistry& Reg) { Reg.SetDecisionBudget(Polity, Decisions - 1); }), false, World.bSandbox && Decisions > 1)];
			Budget->AddSlot(1, 0)[MakeButton(LOCTEXT("AiMore", "Mehr Entscheidungen"),
				WithRegistry([Polity, Decisions](FKodAiRegistry& Reg) { Reg.SetDecisionBudget(Polity, Decisions + 1); }), false, World.bSandbox && Decisions < 8)];
			Options->AddSlot().AutoHeight()[Row(LOCTEXT("AiDecisionBudget", "Entscheidungen je Zug"), FText::AsNumber(Decisions))];
			Options->AddSlot().AutoHeight()[Budget];
			if (!World.bSandbox)
			{
				Options->AddSlot().AutoHeight().Padding(4.f, 2.f)[Note(LOCTEXT("AiSandboxOnly", "Charakter und Entscheidungsbudget lassen sich nur im Sandkasten ändern."))];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiOptionsTitle", "Optionen"), Options)];
		}
	}
	else if (AiTab == 1)
	{
		// Decisions and reasons (simulation log of this state, newest first).
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		if (V.Log.IsEmpty())
		{
			List->AddSlot().AutoHeight().Padding(4.f)[Note(LOCTEXT("AiNoDecisions", "Noch keine Entscheidungen."))];
		}
		for (const FKodAiDecision& D : V.Log)
		{
			List->AddSlot().AutoHeight().Padding(4.f, 2.f, 4.f, 0.f)
			[SNew(STextBlock).Font(KodStyle::Font(10, true)).ColorAndOpacity(D.bExecuted ? KodStyle::Text : KodStyle::Warning).AutoWrapText(true)
				.Text(FKodAiRegistry::DecisionLine(D))];
			if (bAiReasons)
			{
				List->AddSlot().AutoHeight().Padding(12.f, 0.f, 4.f, 2.f)[Note(FKodAiRegistry::Reason(D))];
			}
		}
		Box->AddSlot().AutoHeight().Padding(2.f)
		[MakeButton(bAiReasons ? LOCTEXT("AiHideReasons", "Begründungen ausblenden") : LOCTEXT("AiShowReasons", "Begründungen zeigen"),
			[this]() { bAiReasons = !bAiReasons; Rebuild(); }, bAiReasons)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiLog", "Simulationsprotokoll"), SNew(SBox).MaxDesiredHeight(360.f)[SNew(SScrollBox) + SScrollBox::Slot()[List]])];

		// A player-controlled state answers its offers itself.
		if (!V.bAi)
		{
			const TSharedRef<SVerticalBox> Offers = SNew(SVerticalBox);
			const uint32 Polity = AiPolity;
			for (const FKodAiOffer& O : V.Offers)
			{
				if (O.To != Polity)
				{
					continue;
				}
				const uint32 Id = O.Id;
				Offers->AddSlot().AutoHeight().Padding(4.f, 2.f)
				[Note(FText::Format(LOCTEXT("AiOffer", "Angebot {0} von {1}: {2}"), FText::AsNumber(Id), KodAiName(O.From), KodAiOfferTerms(O)))];
				const TSharedRef<SUniformGridPanel> Answer = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
				Answer->AddSlot(0, 0)[MakeButton(LOCTEXT("AiAccept", "Annehmen"), WithRegistry([Polity, Id](FKodAiRegistry& Reg) { Reg.Respond(Polity, Id, true); }))];
				Answer->AddSlot(1, 0)[MakeButton(LOCTEXT("AiReject", "Ablehnen"), WithRegistry([Polity, Id](FKodAiRegistry& Reg) { Reg.Respond(Polity, Id, false); }))];
				Offers->AddSlot().AutoHeight()[Answer];
			}
			for (const FKodAiObservation& K : V.Knowledge)
			{
				const uint32 To = K.Polity;
				if (!K.bRelations)
				{
					Offers->AddSlot().AutoHeight().Padding(2.f)
					[MakeButton(FText::Format(LOCTEXT("AiOfferRelationsTo", "{0}: Beziehungen anbieten"), KodAiName(To)),
						WithRegistry([Polity, To](FKodAiRegistry& Reg) { Reg.Offer(Polity, To, false); }))];
				}
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiPlayerActions", "Eigene Aktionen"), Offers)];
		}
	}
	else
	{
		// Debug: character, knowledge and own books as the agent knows them.
		const TSharedRef<SVerticalBox> Agent = SNew(SVerticalBox);
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiTraits", "Sparsamkeit / Offenheit / Ehrgeiz"),
			FText::Format(LOCTEXT("AiTraitsValue", "{0} / {1} / {2}"), FText::AsNumber(V.Thrift), FText::AsNumber(V.Openness), FText::AsNumber(V.Ambition)), false, true)];
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiDecisionBudget", "Entscheidungen je Zug"), FText::AsNumber(V.Decisions))];
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiCash", "Kasse (bekannt)"), KodAiMoney(V.Cash), V.Cash <= 0)];
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiDebt", "Schulden"), KodAiMoney(V.Debt), V.Arrears > 0)];
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiOutput", "Wirtschaftsleistung"), KodAiMoney(V.Output))];
		FNumberFormattingOptions Pct;
		Pct.MinimumFractionalDigits = 1;
		Pct.MaximumFractionalDigits = 1;
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiGrowth", "Wachstum"), FText::Format(LOCTEXT("AiGrowthValue", "{0} %"), FText::AsNumber(V.GrowthBp / 100.0, &Pct)), V.GrowthBp < 0)];
		Agent->AddSlot().AutoHeight()[Row(LOCTEXT("AiRevenue", "Einnahmen / Ausgaben Vorjahr"),
			FText::Format(LOCTEXT("AiRevenueValue", "{0} / {1}"), KodAiMoney(V.Revenue), KodAiMoney(V.Spending)), false, true)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiAgent", "Agent"), Agent)];
		const TSharedRef<SVerticalBox> Known = SNew(SVerticalBox);
		for (const FKodAiObservation& K : V.Knowledge)
		{
			Known->AddSlot().AutoHeight()[Row(KodAiName(K.Polity),
				FText::Format(LOCTEXT("AiKnownValue", "{0} · {1} · {2} ‰{3}"),
					K.bRelations ? LOCTEXT("AiRel", "Beziehungen") : LOCTEXT("AiNoRel", "keine Beziehungen"),
					K.bRecognizedBy ? LOCTEXT("AiRecognized", "erkennt uns an") : LOCTEXT("AiNotRecognized", "erkennt uns nicht an"),
					FText::AsNumber(K.TradeFactor),
					K.bTradeAgreement ? LOCTEXT("AiTradeOn", " · Handelsabkommen") : FText::GetEmpty()), K.Tension >= 50, true)];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("AiKnowledge", "Wissen (nur Kontakte, keine fremden Bücher)"), Known)];
	}

	// Mockup: "Simulation prüfen" runs one year of autonomous decisions.
	Box->AddSlot().AutoHeight().Padding(2.f, 8.f, 2.f, 2.f)
	[MakeButton(LOCTEXT("AiRunYear", "Simulation prüfen"), WithRegistry([this](FKodAiRegistry& Reg)
	{
		if (Reg.AdvanceMonths(12))
		{
			AiNote = LOCTEXT("AiRanYear", "Zwölf Monate simuliert; die KI hat mit denselben Befehlen wie Spieler entschieden.");
		}
	}))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
