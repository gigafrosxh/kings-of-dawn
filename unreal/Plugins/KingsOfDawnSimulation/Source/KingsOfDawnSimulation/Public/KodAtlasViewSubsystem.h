// Shows the F-02 historical atlas map (#12) for a local player.
#pragma once

#include "CoreMinimal.h"
#include "Styling/SlateBrush.h"
#include "Subsystems/LocalPlayerSubsystem.h"
#include "KodAtlasViewSubsystem.generated.h"

class FKodAtlasViewModel;
class SWidget;
class UTexture2D;

UCLASS()
class KINGSOFDAWNSIMULATION_API UKodAtlasViewSubsystem : public ULocalPlayerSubsystem
{
	GENERATED_BODY()

public:
	/** `-KodAtlasView [-KodAtlasYear=<astronomical>] [-KodAtlasScreenshot=<file>]` opens the map directly. */
	virtual void PlayerControllerChanged(APlayerController* NewPlayerController) override;
	virtual void Deinitialize() override;

	/** Loads the shipped atlas (Content/Atlas) and shows the map at `Year`,
	 *  highlighting `HighlightPolity` (atlas polity id, 0 = none). */
	bool Show(APlayerController* PC, int32 Year, uint32 HighlightPolity = 0);
	void Hide();

	TSharedPtr<FKodAtlasViewModel> GetViewModel() const { return ViewModel; }

private:
	void UpdateTexture();

	TSharedPtr<FKodAtlasViewModel> ViewModel;
	TSharedPtr<SWidget> Screen;
	FSlateBrush MapBrush;
	UPROPERTY() TObjectPtr<UTexture2D> MapTexture;
	FDelegateHandle ChangedHandle;
};
