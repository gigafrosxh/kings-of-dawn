#include "KodScreenshot.h"

#include "Engine/GameViewportClient.h"
#include "Engine/LocalPlayer.h"
#include "Framework/Application/SlateApplication.h"
#include "ImageUtils.h"
#include "KingsOfDawnSimulationLog.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Widgets/SWindow.h"

bool KodCaptureWindow(const ULocalPlayer* Player, const FString& Path)
{
	// Slate capture of the whole game window (viewport + UI); works in editor -game
	// and packaged builds alike (#63), unlike FScreenshotRequest.
	UGameViewportClient* Viewport = Player ? Player->ViewportClient : nullptr;
	const TSharedPtr<SWindow> Window = Viewport ? Viewport->GetWindow() : nullptr;
	TArray<FColor> Pixels;
	FIntVector Size;
	if (!Window.IsValid() || !FSlateApplication::Get().TakeScreenshot(Window.ToSharedRef(), Pixels, Size) || Pixels.Num() == 0)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Screenshot failed: no window capture"));
		return false;
	}
	for (FColor& Pixel : Pixels)
	{
		Pixel.A = 255;
	}
	const FImageView Image(Pixels.GetData(), Size.X, Size.Y);
	TArray64<uint8> Png;
	if (!FImageUtils::CompressImage(Png, TEXT("png"), Image))
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Screenshot failed: PNG encoding"));
		return false;
	}
	// Packaged macOS builds run in the App Sandbox and may not write outside their
	// container; fall back to the game's screenshot directory and log the real path.
	FString Target = FPaths::IsRelative(Path) ? FPaths::Combine(FPaths::ScreenShotDir(), Path) : Path;
	bool bSaved = FFileHelper::SaveArrayToFile(Png, *Target);
	if (!bSaved)
	{
		Target = FPaths::Combine(FPaths::ScreenShotDir(), FPaths::GetCleanFilename(Path));
		bSaved = FFileHelper::SaveArrayToFile(Png, *Target);
	}
	Target = FPaths::ConvertRelativePathToFull(Target);
	UE_LOG(LogKodSimulation, Display, TEXT("Screenshot %s: %s (%dx%d)"), bSaved ? TEXT("written") : TEXT("FAILED"), *Target, Size.X, Size.Y);
	return bSaved;
}

