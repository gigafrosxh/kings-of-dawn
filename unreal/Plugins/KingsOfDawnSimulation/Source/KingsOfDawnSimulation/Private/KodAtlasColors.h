#pragma once

#include "Math/Color.h"

// These sRGB colours are used by both the atlas texture and the Slate legend.
namespace KodAtlasColors
{
	inline const FColor Sea(26, 46, 68);
	inline const FColor CoastalWater(34, 60, 84);
	inline const FColor Coast(58, 50, 38);
	inline const FColor NeutralLand(168, 158, 128);
	inline const FColor PoliticalBorder(51, 48, 43);
	inline const FColor Selection(235, 190, 90);
	inline const FColor NoData(120, 120, 120);
	inline const FColor ProvinceWithoutState(205, 198, 176);

	inline FColor State(uint32 RGB)
	{
		return FColor((RGB >> 16) & 0xFF, (RGB >> 8) & 0xFF, RGB & 0xFF);
	}
}
