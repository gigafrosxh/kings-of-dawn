// Shows the F-01 scenario selection when a local player gets a controller.
#pragma once

#include "CoreMinimal.h"
#include "Styling/SlateBrush.h"
#include "Subsystems/LocalPlayerSubsystem.h"
#include "KodScenarioScreenSubsystem.generated.h"

class FKodAtlasViewModel;
class FKodScenarioViewModel;
class SWidget;
class UTexture2D;

UCLASS()
class KINGSOFDAWNSIMULATION_API UKodScenarioScreenSubsystem : public ULocalPlayerSubsystem
{
	GENERATED_BODY()

public:
	virtual void PlayerControllerChanged(APlayerController* NewPlayerController) override;
	virtual void Deinitialize() override;

	/** Saves the confirmed (or current) setup to `Saved/KodScenario.kodsave`. */
	bool SaveSetup() const;

	/** Writes a PNG of the game window including UI (development/test aid). */
	bool CaptureWindow(const FString& Path) const;

	TSharedPtr<FKodScenarioViewModel> GetViewModel() const { return ViewModel; }
	TSharedPtr<FKodAtlasViewModel> GetMapViewModel() const { return MapViewModel; }

	/** Map click: selects the scenario polity that rules the point at world UV in the chosen year (#79, #86). */
	void SelectAtUV(const FVector2D& UV);

private:
	void Show(APlayerController* PC);
	void Hide();
	void HandleStarted();
	void SyncMap();
	void UpdateMapTexture();

	TSharedPtr<FKodScenarioViewModel> ViewModel;
	TSharedPtr<FKodAtlasViewModel> MapViewModel;
	FSlateBrush MapBrush;
	UPROPERTY() TObjectPtr<UTexture2D> MapTexture;
	FDelegateHandle ScenarioChanged;
	FDelegateHandle MapChanged;
	TSharedPtr<SWidget> Panel;
	TWeakObjectPtr<APlayerController> Controller;
};
