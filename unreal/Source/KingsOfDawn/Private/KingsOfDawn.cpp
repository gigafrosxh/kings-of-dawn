#include "KingsOfDawn.h"

#include "Internationalization/Internationalization.h"
#include "Misc/App.h"
#include "Misc/ConfigCacheIni.h"

void FKingsOfDawnModule::StartupModule()
{
	// UE's game localization init validates the locale against game translations.
	// Reapply the configured formatting locale for our German source texts.
	FString Locale;
	if (FApp::IsGame() && GConfig->GetString(TEXT("Internationalization"), TEXT("Locale"), Locale, GGameIni))
	{
		FInternationalization::Get().SetCurrentLocale(Locale);
	}
}

void FKingsOfDawnModule::ShutdownModule()
{
}

IMPLEMENT_PRIMARY_GAME_MODULE(FKingsOfDawnModule, KingsOfDawn, "KingsOfDawn");
