// Shared look of the Kings of Dawn Slate panels ("modernes HOI4": dark steel, brass).
#pragma once

#include "CoreMinimal.h"
#include "Styling/CoreStyle.h"

namespace KodStyle
{
	// "Modernes HOI4": dark steel panels, warm brass/gold accents.
	inline const FLinearColor Panel(0.012f, 0.016f, 0.018f, 0.96f);
	inline const FLinearColor Section(0.035f, 0.042f, 0.046f, 1.f);
	inline const FLinearColor Header(0.06f, 0.07f, 0.075f, 1.f);
	inline const FLinearColor Button(0.045f, 0.052f, 0.058f, 1.f);
	// F-42: brightened from (0.58, 0.40, 0.16) so brass titles reach 4.5:1 on the header colour.
	inline const FLinearColor Brass(0.66f, 0.47f, 0.19f, 1.f);
	inline const FLinearColor BrassDim(0.30f, 0.21f, 0.09f, 1.f);
	inline const FLinearColor Text(0.86f, 0.80f, 0.66f, 1.f);
	inline const FLinearColor TextDim(0.55f, 0.53f, 0.48f, 1.f);
	inline const FLinearColor Warning(0.85f, 0.45f, 0.18f, 1.f);

	inline FSlateFontInfo Font(int32 Size, bool bBold = false)
	{
		return FCoreStyle::GetDefaultFontStyle(bBold ? "Bold" : "Regular", Size);
	}

	inline const FSlateBrush* White() { return FCoreStyle::Get().GetBrush("WhiteBrush"); }
}
