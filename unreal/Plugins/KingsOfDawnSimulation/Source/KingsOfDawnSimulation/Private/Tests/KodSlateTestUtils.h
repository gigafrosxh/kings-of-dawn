#pragma once

#include "Layout/Children.h"
#include "Widgets/Text/STextBlock.h"

namespace KodSlateTest
{
	inline TSharedPtr<SWidget> FindWidget(const TSharedRef<SWidget>& Root, TFunctionRef<bool(const TSharedRef<SWidget>&)> Matches)
	{
		if (Matches(Root))
		{
			return Root;
		}
		FChildren* Children = Root->GetChildren();
		for (int32 Index = 0; Index < Children->Num(); ++Index)
		{
			if (TSharedPtr<SWidget> Found = FindWidget(Children->GetChildAt(Index), Matches))
			{
				return Found;
			}
		}
		return nullptr;
	}

	inline bool HasText(const TSharedRef<SWidget>& Root, const FString& Text)
	{
		return FindWidget(Root, [&Text](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString() == Text;
		}).IsValid();
	}
}
