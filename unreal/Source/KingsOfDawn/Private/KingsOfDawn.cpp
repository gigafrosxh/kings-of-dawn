#include "KingsOfDawn.h"

#include "Internationalization/Internationalization.h"
#include "Misc/App.h"
#include "Misc/ConfigCacheIni.h"
#include "Engine/Engine.h"
#include "Engine/GameViewportClient.h"

void FKingsOfDawnModule::StartupModule()
{
	// UE's game localization init validates the locale against game translations.
	// Reapply the configured formatting locale for our German source texts.
	FString Locale;
	if (FApp::IsGame() && GConfig->GetString(TEXT("Internationalization"), TEXT("Locale"), Locale, GGameIni))
	{
		FInternationalization::Get().SetCurrentLocale(Locale);
	}

	// #158: The game shows only Slate on the empty Entry map; the 3D scene renderer has nothing
	// to draw but its update tasks crashed sporadically (FSceneCulling, FSceneExtensionsUpdaters).
	if (FApp::IsGame())
	{
		ViewportCreatedHandle = UGameViewportClient::OnViewportCreated().AddLambda([]()
		{
			if (GEngine && GEngine->GameViewport)
			{
				GEngine->GameViewport->bDisableWorldRendering = true;
			}
		});
	}
}

void FKingsOfDawnModule::ShutdownModule()
{
	if (ViewportCreatedHandle.IsValid())
	{
		UGameViewportClient::OnViewportCreated().Remove(ViewportCreatedHandle);
	}
}

IMPLEMENT_PRIMARY_GAME_MODULE(FKingsOfDawnModule, KingsOfDawn, "KingsOfDawn");
