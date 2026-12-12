// F-42 colour modes (#52): map and legend colours for colour vision deficiencies
// and high contrast. Presentation only; the simulation never sees colours.
#pragma once

#include "CoreMinimal.h"

namespace KodColorModes
{
	/** 0 standard, 1 protanopia, 2 deuteranopia, 3 tritanopia, 4 high contrast (kod-ux tags). */
	inline uint8 Current = 0;
	/** Map detail 0 low, 1 medium, 2 high (scales the detail texture). */
	inline uint8 MapDetail = 1;

	inline float DetailScale(uint8 Detail)
	{
		return Detail == 0 ? 0.5f : (Detail == 2 ? 1.5f : 1.f);
	}

	/** Colour as seen with the deficiency of `Mode` (1–3; others unchanged); LMS dichromat model (Fidaner et al.). */
	inline FVector3f Simulate(const FVector3f& C, uint8 Mode)
	{
		const float L = 17.8824f * C.X + 43.5161f * C.Y + 4.11935f * C.Z;
		const float M = 3.45565f * C.X + 27.1554f * C.Y + 3.86714f * C.Z;
		const float S = 0.0299566f * C.X + 0.184309f * C.Y + 1.46709f * C.Z;
		float L2 = L, M2 = M, S2 = S;
		switch (Mode)
		{
		case 1: L2 = 2.02344f * M - 2.52581f * S; break;
		case 2: M2 = 0.494207f * L + 1.24827f * S; break;
		case 3: S2 = -0.395913f * L + 0.801109f * M; break;
		default: return C;
		}
		return FVector3f(
			0.0809444479f * L2 - 0.130504409f * M2 + 0.116721066f * S2,
			-0.0102485335f * L2 + 0.0540193266f * M2 - 0.113614708f * S2,
			-0.000365296938f * L2 - 0.00412161469f * M2 + 0.693511405f * S2);
	}

	/**
	 * Colour adapted to `Mode`. For the deficiencies the opponent channel the
	 * viewer cannot see is folded into one they can: red–green differences
	 * (protanopia, deuteranopia) into blue, blue–yellow differences
	 * (tritanopia) into red–green. High contrast stretches every channel
	 * away from mid-grey.
	 */
	inline FColor Adapt(FColor In, uint8 Mode)
	{
		if (Mode == 0 || Mode > 4)
		{
			return In;
		}
		const float R = In.R / 255.f, G = In.G / 255.f, B = In.B / 255.f;
		FVector3f Out(R, G, B);
		if (Mode == 4)
		{
			Out = (Out - FVector3f(0.5f)) * 1.6f + FVector3f(0.5f);
		}
		else if (Mode == 3)
		{
			const float YellowBlue = (R + G) * 0.5f - B;
			Out = FVector3f(R + 0.6f * YellowBlue, G - 0.3f * YellowBlue, B);
		}
		else
		{
			Out.Z = B + 0.8f * (R - G);
		}
		auto Byte = [](float V) { return static_cast<uint8>(FMath::RoundToInt(FMath::Clamp(V, 0.f, 1.f) * 255.f)); };
		return FColor(Byte(Out.X), Byte(Out.Y), Byte(Out.Z), In.A);
	}

	inline void AdaptAll(TArray<FColor>& Pixels, uint8 Mode)
	{
		if (Mode == 0 || Mode > 4)
		{
			return;
		}
		for (FColor& P : Pixels)
		{
			P = Adapt(P, Mode);
		}
	}

	/** WCAG relative luminance of a linear colour. */
	inline float Luminance(const FLinearColor& C)
	{
		return 0.2126f * C.R + 0.7152f * C.G + 0.0722f * C.B;
	}

	/** WCAG contrast ratio of two linear colours (1–21). */
	inline float Contrast(const FLinearColor& A, const FLinearColor& B)
	{
		const float La = Luminance(A), Lb = Luminance(B);
		return (FMath::Max(La, Lb) + 0.05f) / (FMath::Min(La, Lb) + 0.05f);
	}
}
