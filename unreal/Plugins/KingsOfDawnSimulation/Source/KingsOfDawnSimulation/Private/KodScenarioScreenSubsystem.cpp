#include "KodScenarioScreenSubsystem.h"

#include "Engine/GameViewportClient.h"
#include "Engine/LocalPlayer.h"
#include "Framework/Application/SlateApplication.h"
#include "GameFramework/PlayerController.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodScenarioViewModel.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodMapTexture.h"
#include "SKodAtlasPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Layout/SBorder.h"
#include "KodStyle.h"
#include "KodScreenshot.h"
#include "KodAtlasViewSubsystem.h"
#include "Misc/CommandLine.h"
#include "Misc/FileHelper.h"
#include "Misc/Parse.h"
#include "Misc/Paths.h"
#include "TimerManager.h"
#include "UnrealClient.h"
#include "ImageUtils.h"
#include "Widgets/SWindow.h"
#include "Engine/World.h"
#include "SKodScenarioPanel.h"
#include "Widgets/Layout/SBox.h"

void UKodScenarioScreenSubsystem::PlayerControllerChanged(APlayerController* NewPlayerController)
{
	Super::PlayerControllerChanged(NewPlayerController);
	if (NewPlayerController == nullptr || Panel.IsValid() || FParse::Param(FCommandLine::Get(), TEXT("KodFfiSmoke")) || FParse::Param(FCommandLine::Get(), TEXT("KodAtlasSmoke")) || FParse::Param(FCommandLine::Get(), TEXT("KodAtlasView")) || FParse::Param(FCommandLine::Get(), TEXT("KodNoScenarioScreen")))
	{
		return;
	}
	Show(NewPlayerController);
}

void UKodScenarioScreenSubsystem::Show(APlayerController* PC)
{
	UGameViewportClient* Viewport = GetLocalPlayer() ? GetLocalPlayer()->ViewportClient : nullptr;
	if (Viewport == nullptr)
	{
		return;
	}
	// The host supplies the current calendar year; the simulation never reads the clock.
	const int32 CurrentYear = FDateTime::Now().GetYear();
	// #79: the selection offers the historical polities of the shipped atlas and
	// shows the world map of the chosen year next to the panel.
	FKodAtlas Atlas;
	if (Atlas.LoadFile(FKodAtlas::DefaultPath()) == EKodStatus::Ok)
	{
		MapViewModel = MakeShared<FKodAtlasViewModel>(CurrentYear);
		MapViewModel->Initialize(MoveTemp(Atlas), CurrentYear);
		ViewModel = MakeShared<FKodScenarioViewModel>(CurrentYear, MapViewModel->GetAtlas());
	}
	else
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas missing (%s): scenario selection falls back to test data"), *FKodAtlas::DefaultPath());
		MapViewModel.Reset();
		ViewModel = MakeShared<FKodScenarioViewModel>(CurrentYear);
	}
	TSharedRef<SKodScenarioPanel> PanelWidget = SNew(SKodScenarioPanel)
		.ViewModel(ViewModel)
		.OnStarted(FOnKodScenarioStarted::CreateUObject(this, &UKodScenarioScreenSubsystem::HandleStarted));
	TSharedRef<SHorizontalBox> Row = SNew(SHorizontalBox)
		+ SHorizontalBox::Slot().AutoWidth().Padding(FMargin(12.f, 12.f, 6.f, 12.f))[PanelWidget];
	if (MapViewModel.IsValid())
	{
		SyncMap();
		UpdateMapTexture();
		ScenarioChanged = ViewModel->OnChanged().AddUObject(this, &UKodScenarioScreenSubsystem::SyncMap);
		MapChanged = MapViewModel->OnChanged().AddUObject(this, &UKodScenarioScreenSubsystem::UpdateMapTexture);
		TWeakObjectPtr<UKodScenarioScreenSubsystem> WeakThis(this);
		Row->AddSlot().FillWidth(1.f).Padding(FMargin(6.f, 12.f, 12.f, 12.f))
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Brass).Padding(1.f)
			[
				SNew(SKodAtlasMap)
				.Brush(&MapBrush)
				.Cols(static_cast<int32>(FKodAtlasViewModel::Cols))
				.Rows(static_cast<int32>(FKodAtlasViewModel::Rows))
				.OnCellClicked_Lambda([WeakThis](int32 Cell)
				{
					if (WeakThis.IsValid())
					{
						WeakThis->SelectCell(Cell);
					}
				})
			]
		];
	}
	Panel = Row;
	Viewport->AddViewportWidgetContent(Panel.ToSharedRef(), 10);
	UE_LOG(LogKodSimulation, Display, TEXT("Scenario selection: dataset %s %s, %d polities in %s"),
		*ViewModel->GetView().DatasetId, *ViewModel->GetView().DatasetVersion, ViewModel->GetView().Polities.Num(), *ViewModel->GetView().YearLabel);

	Controller = PC;
	PC->SetShowMouseCursor(true);
	FInputModeUIOnly Mode;
	Mode.SetWidgetToFocus(PanelWidget);
	PC->SetInputMode(Mode);
	UE_LOG(LogKodSimulation, Log, TEXT("Scenario selection shown"));

	// Development aid for visual checks: -KodScenarioScreenshot=<path> captures the
	// viewport after the UI settled and quits.
	FString ShotPath;
	if (FParse::Value(FCommandLine::Get(), TEXT("KodScenarioScreenshot="), ShotPath) && PC->GetWorld())
	{
		FTimerHandle Shot, Quit;
		TWeakObjectPtr<UKodScenarioScreenSubsystem> WeakThis(this);
		PC->GetWorld()->GetTimerManager().SetTimer(Shot, [WeakThis, ShotPath]()
		{
			if (WeakThis.IsValid())
			{
				WeakThis->CaptureWindow(ShotPath);
			}
		}, 3.f, false);
		PC->GetWorld()->GetTimerManager().SetTimer(Quit, []() { FPlatformMisc::RequestExit(false); }, 6.f, false);
	}
}

void UKodScenarioScreenSubsystem::SyncMap()
{
	if (!MapViewModel.IsValid() || !ViewModel.IsValid())
	{
		return;
	}
	const FKodScenarioView& View = ViewModel->GetView();
	MapViewModel->SetYear(View.Year);
	MapViewModel->SetHighlightPolity(View.SelectedPolity ? FKodAtlasViewModel::AtlasPolityOf(View.SelectedPolity) : 0);
}

void UKodScenarioScreenSubsystem::UpdateMapTexture()
{
	if (MapViewModel.IsValid())
	{
		KodUpdateMapTexture(*MapViewModel, MapTexture, MapBrush);
	}
}

void UKodScenarioScreenSubsystem::SelectCell(int32 CellId)
{
	if (!MapViewModel.IsValid() || !ViewModel.IsValid() || !MapViewModel->GetCells().IsValidIndex(CellId))
	{
		return;
	}
	const uint32 Ruler = MapViewModel->GetCells()[CellId].DeFacto;
	for (const FKodPolityItem& P : ViewModel->GetView().Polities)
	{
		if (Ruler != 0 && FKodAtlasViewModel::AtlasPolityOf(P.Id) == Ruler)
		{
			ViewModel->SelectPolity(P.Id);
			return;
		}
	}
}

void UKodScenarioScreenSubsystem::Hide()
{
	if (Panel.IsValid() && GetLocalPlayer() && GetLocalPlayer()->ViewportClient)
	{
		GetLocalPlayer()->ViewportClient->RemoveViewportWidgetContent(Panel.ToSharedRef());
	}
	Panel.Reset();
	if (ViewModel.IsValid())
	{
		ViewModel->OnChanged().Remove(ScenarioChanged);
	}
	if (MapViewModel.IsValid())
	{
		MapViewModel->OnChanged().Remove(MapChanged);
	}
	if (APlayerController* PC = Controller.Get())
	{
		PC->SetInputMode(FInputModeGameAndUI());
	}
}

void UKodScenarioScreenSubsystem::HandleStarted()
{
	SaveSetup();
	UE_LOG(LogKodSimulation, Log, TEXT("Scenario confirmed: %s, polity %u, dataset %s %s"),
		*ViewModel->GetView().YearLabel, ViewModel->GetView().SelectedPolity, *ViewModel->GetView().DatasetId, *ViewModel->GetView().DatasetVersion);
	const int32 StartYear = ViewModel->GetView().Year;
	const uint32 StartPolity = FKodAtlasViewModel::AtlasPolityOf(ViewModel->GetView().SelectedPolity);
	APlayerController* PC = Controller.Get();
	Hide();
	// F-02: continue on the historical atlas map at the chosen start year.
	if (UKodAtlasViewSubsystem* Atlas = GetLocalPlayer() ? GetLocalPlayer()->GetSubsystem<UKodAtlasViewSubsystem>() : nullptr)
	{
		Atlas->Show(PC, StartYear, StartPolity);
	}
}

bool UKodScenarioScreenSubsystem::CaptureWindow(const FString& Path) const
{
	return KodCaptureWindow(GetLocalPlayer(), Path);
}

bool UKodScenarioScreenSubsystem::SaveSetup() const
{
	TArray<uint8> Bytes;
	if (!ViewModel.IsValid() || !ViewModel->Save(Bytes))
	{
		return false;
	}
	const FString Path = FPaths::Combine(FPaths::ProjectSavedDir(), TEXT("KodScenario.kodsave"));
	return FFileHelper::SaveArrayToFile(Bytes, *Path);
}

void UKodScenarioScreenSubsystem::Deinitialize()
{
	Hide();
	ViewModel.Reset();
	MapViewModel.Reset();
	MapTexture = nullptr;
	Super::Deinitialize();
}
