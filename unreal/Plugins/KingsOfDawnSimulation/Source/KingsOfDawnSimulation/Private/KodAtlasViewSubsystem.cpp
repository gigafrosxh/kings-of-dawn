#include "KodAtlasViewSubsystem.h"

#include "Engine/GameViewportClient.h"
#include "Engine/LocalPlayer.h"
#include "Engine/Texture2D.h"
#include "Engine/World.h"
#include "GameFramework/PlayerController.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodMapTexture.h"
#include "KodScreenshot.h"
#include "Misc/CommandLine.h"
#include "Misc/FileHelper.h"
#include "Misc/Parse.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"
#include "TimerManager.h"

void UKodAtlasViewSubsystem::PlayerControllerChanged(APlayerController* NewPlayerController)
{
	Super::PlayerControllerChanged(NewPlayerController);
	if (NewPlayerController && !Screen.IsValid() && FParse::Param(FCommandLine::Get(), TEXT("KodAtlasView")))
	{
		int32 Year = 476;
		FParse::Value(FCommandLine::Get(), TEXT("KodAtlasYear="), Year);
		Show(NewPlayerController, Year);
	}
}

bool UKodAtlasViewSubsystem::Show(APlayerController* PC, int32 Year, uint32 HighlightPolity)
{
	UGameViewportClient* Viewport = GetLocalPlayer() ? GetLocalPlayer()->ViewportClient : nullptr;
	if (Viewport == nullptr || PC == nullptr)
	{
		return false;
	}
	FKodAtlas Atlas;
	if (Atlas.LoadFile(FKodAtlas::DefaultPath()) != EKodStatus::Ok)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas view: atlas could not be loaded from %s"), *FKodAtlas::DefaultPath());
		return false;
	}
	// The host supplies the current calendar year; the simulation never reads the clock.
	ViewModel = MakeShared<FKodAtlasViewModel>(FDateTime::Now().GetYear());
	if (!ViewModel->Initialize(MoveTemp(Atlas), Year))
	{
		return false;
	}
	TArray<uint8> TerrainBytes;
	const FString TerrainPath = FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Atlas"), TEXT("gebco_2026_terrain_4096x2048_i16le.raw"));
	if (FFileHelper::LoadFileToArray(TerrainBytes, *TerrainPath))
	{
		if (!ViewModel->SetTerrainRaster(TerrainBytes, 4096, 2048))
		{
			UE_LOG(LogKodSimulation, Error, TEXT("Atlas view: invalid GEBCO terrain raster at %s"), *TerrainPath);
		}
	}
	else
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Atlas view: GEBCO terrain raster missing at %s"), *TerrainPath);
	}
	ViewModel->SetHighlightPolity(HighlightPolity);
	UpdateTexture();
	ChangedHandle = ViewModel->OnChanged().AddUObject(this, &UKodAtlasViewSubsystem::UpdateTexture);

	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(ViewModel).MapBrush(&MapBrush);
	// Packaged-game checks: -KodAtlasMode=terrain (GEBCO raster staged and loaded).
	FString MapModeArg;
	if (FParse::Value(FCommandLine::Get(), TEXT("KodAtlasMode="), MapModeArg) && MapModeArg.Equals(TEXT("terrain"), ESearchCase::IgnoreCase))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::Terrain);
	}
	// Packaged-game checks of zoom LOD: -KodAtlasZoom=8 -KodAtlasLon=12.5 -KodAtlasLat=41.9
	double StartZoom = 1.0, Lon = 0.0, Lat = 0.0;
	if (FParse::Value(FCommandLine::Get(), TEXT("KodAtlasZoom="), StartZoom))
	{
		FParse::Value(FCommandLine::Get(), TEXT("KodAtlasLon="), Lon);
		FParse::Value(FCommandLine::Get(), TEXT("KodAtlasLat="), Lat);
		Panel->SetMapView(StartZoom, FVector2D((Lon + 180.0) / 360.0, (90.0 - Lat) / 180.0));
	}
	Screen = Panel;
	Viewport->AddViewportWidgetContent(Screen.ToSharedRef(), 5);
	PC->SetShowMouseCursor(true);
	FInputModeUIOnly Mode;
	Mode.SetWidgetToFocus(Panel);
	PC->SetInputMode(Mode);
	UE_LOG(LogKodSimulation, Display, TEXT("Atlas view shown: %s, %u polities, %u owned cells, %u overlaps"),
		*FKodAtlasViewModel::YearLabel(ViewModel->GetYear()), ViewModel->GetYearInfo().Polities, ViewModel->GetYearInfo().OwnedCells, ViewModel->GetYearInfo().ConflictCells);

	FString ShotPath;
	if (FParse::Value(FCommandLine::Get(), TEXT("KodAtlasScreenshot="), ShotPath) && PC->GetWorld())
	{
		FTimerHandle Shot, Quit;
		TWeakObjectPtr<UKodAtlasViewSubsystem> WeakThis(this);
		PC->GetWorld()->GetTimerManager().SetTimer(Shot, [WeakThis, ShotPath]()
		{
			if (WeakThis.IsValid())
			{
				KodCaptureWindow(WeakThis->GetLocalPlayer(), ShotPath);
			}
		}, 3.f, false);
		PC->GetWorld()->GetTimerManager().SetTimer(Quit, []() { FPlatformMisc::RequestExit(false); }, 6.f, false);
	}
	return true;
}

void UKodAtlasViewSubsystem::UpdateTexture()
{
	if (ViewModel.IsValid())
	{
		KodUpdateMapTexture(*ViewModel, MapTexture, MapBrush);
	}
}

void UKodAtlasViewSubsystem::Hide()
{
	if (Screen.IsValid() && GetLocalPlayer() && GetLocalPlayer()->ViewportClient)
	{
		GetLocalPlayer()->ViewportClient->RemoveViewportWidgetContent(Screen.ToSharedRef());
	}
	Screen.Reset();
	if (ViewModel.IsValid())
	{
		ViewModel->OnChanged().Remove(ChangedHandle);
	}
}

void UKodAtlasViewSubsystem::Deinitialize()
{
	Hide();
	ViewModel.Reset();
	MapTexture = nullptr;
	Super::Deinitialize();
}
