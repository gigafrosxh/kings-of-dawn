#include "KodAtlasViewSubsystem.h"

#include "Engine/GameViewportClient.h"
#include "Engine/LocalPlayer.h"
#include "Engine/Texture2D.h"
#include "Engine/World.h"
#include "GameFramework/PlayerController.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodScreenshot.h"
#include "Misc/CommandLine.h"
#include "Misc/Parse.h"
#include "SKodAtlasPanel.h"
#include "TimerManager.h"

namespace
{
	/** Pixels per cell horizontally (cells are 2:1 in an equirectangular map). */
	constexpr int32 PixelsPerCell = 12;
}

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

bool UKodAtlasViewSubsystem::Show(APlayerController* PC, int32 Year)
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
	UpdateTexture();
	ChangedHandle = ViewModel->OnChanged().AddUObject(this, &UKodAtlasViewSubsystem::UpdateTexture);

	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(ViewModel).MapBrush(&MapBrush);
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
	if (!ViewModel.IsValid())
	{
		return;
	}
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	ViewModel->RenderPixels(PixelsPerCell, Pixels, W, H);
	if (!MapTexture || MapTexture->GetSizeX() != W || MapTexture->GetSizeY() != H)
	{
		MapTexture = UTexture2D::CreateTransient(W, H, PF_B8G8R8A8, TEXT("KodAtlasMap"));
		MapTexture->Filter = TF_Nearest;
		MapTexture->SRGB = true;
		MapTexture->NeverStream = true;
		MapBrush.SetResourceObject(MapTexture);
		MapBrush.ImageSize = FVector2D(W, H);
		MapBrush.DrawAs = ESlateBrushDrawType::Image;
	}
	FTexture2DMipMap& Mip = MapTexture->GetPlatformData()->Mips[0];
	void* Data = Mip.BulkData.Lock(LOCK_READ_WRITE);
	FMemory::Memcpy(Data, Pixels.GetData(), Pixels.Num() * sizeof(FColor));
	Mip.BulkData.Unlock();
	MapTexture->UpdateResource();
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
