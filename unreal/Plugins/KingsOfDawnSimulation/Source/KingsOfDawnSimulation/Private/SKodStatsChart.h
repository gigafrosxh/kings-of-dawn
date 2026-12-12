#pragma once

// F-38 (#48): line chart of the statistics panel. One line per state; an
// unknown month leaves a gap (never drawn as 0). Pure presentation.

#include "CoreMinimal.h"
#include "Fonts/FontMeasure.h"
#include "Framework/Application/SlateApplication.h"
#include "KodStyle.h"
#include "Rendering/DrawElements.h"
#include "Widgets/SLeafWidget.h"

class SKodStatsChart : public SLeafWidget
{
public:
	struct FSeries
	{
		TArray<TOptional<double>> Values;
		FLinearColor Color;
	};

	SLATE_BEGIN_ARGS(SKodStatsChart) {}
		SLATE_ARGUMENT(TArray<FSeries>, Series)
		/** One label per value index (empty: no label). */
		SLATE_ARGUMENT(TArray<FText>, Labels)
		SLATE_ARGUMENT(FText, EmptyText)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs)
	{
		Series = InArgs._Series;
		Labels = InArgs._Labels;
		EmptyText = InArgs._EmptyText;
	}

	/** Known values over all lines (for tests). */
	int32 KnownPoints() const
	{
		int32 N = 0;
		for (const FSeries& S : Series)
		{
			for (const TOptional<double>& V : S.Values)
			{
				N += V.IsSet() ? 1 : 0;
			}
		}
		return N;
	}

	// Small wish width: the chart fills the side panel instead of widening it (#394).
	virtual FVector2D ComputeDesiredSize(float) const override { return FVector2D(300.f, 150.f); }

	virtual int32 OnPaint(const FPaintArgs& Args, const FGeometry& Geometry, const FSlateRect& Culling, FSlateWindowElementList& Out,
		int32 Layer, const FWidgetStyle& Style, bool bParentEnabled) const override
	{
		const FVector2D Size = Geometry.GetLocalSize();
		const float Bottom = 18.f;
		const FVector2D Plot(Size.X, FMath::Max(10.f, static_cast<float>(Size.Y) - Bottom));
		FSlateDrawElement::MakeBox(Out, Layer, Geometry.ToPaintGeometry(Plot, FSlateLayoutTransform()), KodStyle::White(),
			ESlateDrawEffect::None, FLinearColor(0.02f, 0.025f, 0.028f, 1.f));
		for (int32 I = 1; I < 4; ++I)
		{
			const float Y = Plot.Y * I / 4.f;
			FSlateDrawElement::MakeLines(Out, Layer + 1, Geometry.ToPaintGeometry(), {FVector2f(0.f, Y), FVector2f(Plot.X, Y)},
				ESlateDrawEffect::None, KodStyle::BrassDim * FLinearColor(1.f, 1.f, 1.f, 0.6f), true, 1.f);
		}
		double Min = TNumericLimits<double>::Max(), Max = TNumericLimits<double>::Lowest();
		int32 Count = 0;
		for (const FSeries& S : Series)
		{
			Count = FMath::Max(Count, S.Values.Num());
			for (const TOptional<double>& V : S.Values)
			{
				if (V.IsSet())
				{
					Min = FMath::Min(Min, V.GetValue());
					Max = FMath::Max(Max, V.GetValue());
				}
			}
		}
		const FSlateFontInfo Font = KodStyle::Font(9);
		if (Min > Max)
		{
			FSlateDrawElement::MakeText(Out, Layer + 2, Geometry.ToPaintGeometry(Plot, FSlateLayoutTransform(FVector2f(10.f, Plot.Y / 2.f - 8.f))),
				EmptyText, Font, ESlateDrawEffect::None, KodStyle::TextDim);
			return Layer + 2;
		}
		if (Max - Min < 1e-9)
		{
			Min -= 1.0;
			Max += 1.0;
		}
		const float Pad = 8.f;
		auto Point = [&](int32 Index, double V)
		{
			const float X = Count > 1 ? Pad + (Plot.X - 2.f * Pad) * Index / (Count - 1) : Plot.X / 2.f;
			const float Y = Pad + (Plot.Y - 2.f * Pad) * static_cast<float>(1.0 - (V - Min) / (Max - Min));
			return FVector2f(X, Y);
		};
		for (const FSeries& S : Series)
		{
			TArray<FVector2f> Run;
			auto Flush = [&]()
			{
				if (Run.Num() > 1)
				{
					FSlateDrawElement::MakeLines(Out, Layer + 2, Geometry.ToPaintGeometry(), Run, ESlateDrawEffect::None, S.Color, true, 2.f);
				}
				for (const FVector2f& P : Run)
				{
					FSlateDrawElement::MakeBox(Out, Layer + 3, Geometry.ToPaintGeometry(FVector2f(5.f, 5.f), FSlateLayoutTransform(P - FVector2f(2.5f, 2.5f))),
						KodStyle::White(), ESlateDrawEffect::None, S.Color);
				}
				Run.Reset();
			};
			for (int32 I = 0; I < S.Values.Num(); ++I)
			{
				if (S.Values[I].IsSet())
				{
					Run.Add(Point(I, S.Values[I].GetValue()));
				}
				else
				{
					Flush();
				}
			}
			Flush();
		}
		// Month labels under the plot, at most six.
		const int32 Step = FMath::Max(1, FMath::DivideAndRoundUp(Labels.Num(), 6));
		for (int32 I = 0; I < Labels.Num() && I < Count; I += Step)
		{
			const FVector2f P = Point(I, Min);
			FSlateDrawElement::MakeText(Out, Layer + 2, Geometry.ToPaintGeometry(FVector2f(60.f, Bottom), FSlateLayoutTransform(FVector2f(FMath::Max(0.f, P.X - 10.f), Plot.Y + 2.f))),
				Labels[I], Font, ESlateDrawEffect::None, KodStyle::TextDim);
		}
		return Layer + 3;
	}

private:
	TArray<FSeries> Series;
	TArray<FText> Labels;
	FText EmptyText;
};
