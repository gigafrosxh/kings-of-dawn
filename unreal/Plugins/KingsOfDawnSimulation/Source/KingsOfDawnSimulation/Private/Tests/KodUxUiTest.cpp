#include "Engine/Engine.h"
#include "Framework/Application/SlateApplication.h"
#include "HAL/FileManager.h"
#include "Internationalization/Culture.h"
#include "Internationalization/Internationalization.h"
#include "KodAiRegistry.h"
#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodColorModes.h"
#include "KodGameRegistry.h"
#include "KodStyle.h"
#include "KodUxRegistry.h"
#include "Misc/App.h"
#include "Misc/AutomationTest.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableText.h"
#include "Widgets/Layout/SScrollBox.h"
#include "Widgets/SWindow.h"
#include "Widgets/Text/STextBlock.h"

namespace
{
	TSharedPtr<SButton> KodUxButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}

	bool KodUxHasPart(const TSharedRef<SWidget>& Root, const FString& Part)
	{
		return KodSlateTest::FindWidget(Root, [&Part](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("STextBlock") && StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString().Contains(Part);
		}).IsValid();
	}

	FKeyEvent KodUxKey(const FKey& Key, bool bCtrl = false)
	{
		return FKeyEvent(Key, FModifierKeysState(false, false, bCtrl, false, false, false, false, false, false), static_cast<uint32>(0), false, 0u, 0u);
	}

	/** Restores what ApplyToApp changes in the editor process. */
	struct FKodUxAppGuard
	{
		FString Culture = FInternationalization::Get().GetCurrentCulture()->GetName();
		float Scale = FSlateApplication::IsInitialized() ? FSlateApplication::Get().GetApplicationScale() : 1.f;
		bool bTooltips = FSlateApplication::IsInitialized() ? FSlateApplication::Get().GetAllowTooltips() : true;
		float MaxFps = GEngine ? GEngine->GetMaxFPS() : 0.f;
		float Volume = FApp::GetVolumeMultiplier();
		~FKodUxAppGuard()
		{
			FInternationalization::Get().SetCurrentCulture(Culture);
			if (FSlateApplication::IsInitialized())
			{
				FSlateApplication::Get().SetApplicationScale(Scale);
				FSlateApplication::Get().SetAllowTooltips(bTooltips);
			}
			if (GEngine)
			{
				GEngine->SetMaxFPS(MaxFps);
			}
			FApp::SetVolumeMultiplier(Volume);
			KodColorModes::Current = 0;
			KodColorModes::MapDetail = 1;
		}
	};

	/** World, game, view model and UX state on a scratch settings file; the panel on top. */
	struct FKodUxFixture
	{
		TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		TSharedPtr<FKodGameRegistry> Game;
		TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
		TSharedPtr<FKodUxRegistry> Ux;
		TSharedPtr<SKodAtlasPanel> Panel;
		FString Dir = FPaths::ProjectSavedDir() / TEXT("KodUxUiTest");

		bool Init()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
			if (!Ai->Create(6, 1936, true))
			{
				return false;
			}
			Game = MakeShared<FKodGameRegistry>(Ai);
			Game->SetSaveDirectory(Dir / TEXT("saves"));
			FKodAtlas Atlas;
			Atlas.LoadFile(FKodAtlas::DefaultPath());
			VM->Initialize(MoveTemp(Atlas), 1936);
			VM->SetAiRegistry(Ai);
			VM->SetGameRegistry(Game);
			Ux = MakeShared<FKodUxRegistry>(Dir / TEXT("settings.kodux"));
			if (!Ux->Create())
			{
				return false;
			}
			VM->SetUxRegistry(Ux);
			Panel = SNew(SKodAtlasPanel).ViewModel(VM);
			return true;
		}

		~FKodUxFixture()
		{
			IFileManager::Get().DeleteDirectory(*Dir, false, true);
		}

		TSharedRef<SWidget> Root() const { return Panel.ToSharedRef(); }
	};
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodUxSettingsTest, "KingsOfDawn.Ux.Settings",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodUxSettingsTest::RunTest(const FString& Parameters)
{
	const FKodUxAppGuard Guard;
	FKodUxFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	auto Click = [this, &F](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodUxButton(F.Root(), Label);
		if (!TestTrue(FString::Printf(TEXT("enabled button %s"), Label), Button.IsValid() && Button->IsEnabled()))
		{
			return false;
		}
		Button->SimulateClick();
		return true;
	};
	auto Has = [&F](const TCHAR* Label) { return KodSlateTest::HasText(F.Root(), Label); };
	auto Text = [&F](int32 Index)
	{
		const TArray<FText> Texts = F.Panel->GetSettingsTexts();
		return Texts.IsValidIndex(Index) ? Texts[Index].ToString() : FString();
	};

	// The top bar opens the settings (mockup f42).
	if (!Click(TEXT("Einstellungen")))
	{
		return false;
	}
	TestTrue(TEXT("panel open"), F.Panel->IsSettingsOpen());
	TestTrue(TEXT("mockup tabs"), Has(TEXT("Anzeige")) && Has(TEXT("Bedienung")) && Has(TEXT("Audio")));
	TestTrue(TEXT("mockup sections"), Has(TEXT("Parameter / Vorschau")) && Has(TEXT("Details")) && Has(TEXT("Aktionen")));
	TestTrue(TEXT("mockup sliders"), Has(TEXT("Sprache")) && Has(TEXT("Auflösung")) && Has(TEXT("UI-Skalierung")));
	TestTrue(TEXT("mockup actions"), Has(TEXT("Grafik")) && Has(TEXT("Tastatur")) && Has(TEXT("Barrierefreiheit")));
	TestTrue(TEXT("apply button"), Has(TEXT("Einstellungen übernehmen")));
	if (!TestEqual(TEXT("detail rows"), F.Panel->GetSettingsTexts().Num(), 5))
	{
		return false;
	}
	TestEqual(TEXT("language"), Text(0), FString(TEXT("Deutsch")));
	TestEqual(TEXT("resolution"), Text(1), FString(TEXT("1920 × 1080")));
	TestEqual(TEXT("scale"), Text(2), FString(TEXT("100 %")));
	TestEqual(TEXT("colour mode"), Text(3), FString(TEXT("Standard")));
	TestEqual(TEXT("tutorial"), Text(4), FString(TEXT("Aktiv")));
	TestTrue(TEXT("number preview German"), KodUxHasPart(F.Root(), TEXT("1.234.567,89")));

	// Draft: English, 2560 × 1440, 125 %, comfortable, deuteranopia; nothing applies before the button.
	FKodUxPrefs& Draft = F.Panel->GetSettingsDraft();
	Draft.Locale = 1;
	Draft.Width = 2560;
	Draft.Height = 1440;
	Draft.UiScale = 125;
	if (!Click(TEXT("Großzügig")) || !Click(TEXT("Barrierefreiheit")))
	{
		return false;
	}
	TestEqual(TEXT("accessibility tab"), F.Panel->GetSettingsTab(), static_cast<uint8>(3));
	if (!Click(TEXT("Deuteranopie (Grün)")))
	{
		return false;
	}
	TestEqual(TEXT("still applied German"), Text(0), FString(TEXT("Deutsch")));
	TestEqual(TEXT("map colours unchanged before apply"), KodColorModes::Current, static_cast<uint8>(0));
	if (!Click(TEXT("Einstellungen übernehmen")))
	{
		return false;
	}
	TestEqual(TEXT("English"), Text(0), FString(TEXT("English")));
	TestEqual(TEXT("2560 × 1440"), Text(1), FString(TEXT("2560 × 1440")));
	TestEqual(TEXT("125 %"), Text(2), FString(TEXT("125 %")));
	TestEqual(TEXT("deuteranopia"), Text(3), FString(TEXT("Deuteranopie (Grün)")));
	TestTrue(TEXT("applied note"), Has(TEXT("Einstellungen übernommen und gespeichert.")));
	// Applied to the presentation: number format, scale × density, colour mode.
	TestEqual(TEXT("culture"), FInternationalization::Get().GetCurrentCulture()->GetName(), FString(TEXT("en")));
	TestEqual(TEXT("English numbers"), FText::AsNumber(1234567).ToString(), FString(TEXT("1,234,567")));
	if (FSlateApplication::IsInitialized())
	{
		TestTrue(TEXT("scale 125 % comfortable"), FMath::IsNearlyEqual(FSlateApplication::Get().GetApplicationScale(), 1.375f, 0.001f));
	}
	TestEqual(TEXT("map colour mode"), KodColorModes::Current, static_cast<uint8>(2));
	TestEqual(TEXT("German format independent of culture"), FKodUxRegistry::FormatNumber(1234567.89, 0, 2).ToString(), FString(TEXT("1.234.567,89")));
	TestEqual(TEXT("English format"), FKodUxRegistry::FormatNumber(1234567.89, 1, 2).ToString(), FString(TEXT("1,234,567.89")));

	// A rejected value changes nothing (validated as a whole in Rust).
	F.Panel->GetSettingsDraft().UiScale = 160;
	if (!Click(TEXT("Einstellungen übernehmen")))
	{
		return false;
	}
	TestTrue(TEXT("scale rejected"), KodUxHasPart(F.Root(), TEXT("75 % und 150 %")));
	TestEqual(TEXT("scale kept"), Text(2), FString(TEXT("125 %")));
	if (!Click(TEXT("Verwerfen")))
	{
		return false;
	}
	TestEqual(TEXT("draft reset"), F.Panel->GetSettingsDraft().UiScale, 125);

	// Persistent: a second registry reads the same file.
	const FString File = F.Ux->GetFile();
	TestTrue(TEXT("settings file"), IFileManager::Get().FileExists(*File));
	{
		FKodUxRegistry Again(File);
		if (TestTrue(TEXT("reload"), Again.Create()))
		{
			TestTrue(TEXT("same preferences"), Again.View().Prefs == F.Ux->View().Prefs);
			TestEqual(TEXT("reloaded scale"), Again.View().Prefs.UiScale, 125);
			TestEqual(TEXT("reloaded colour"), Again.View().Prefs.ColorMode, static_cast<uint8>(2));
		}
	}
	// A damaged file never blocks the start: defaults and a note.
	{
		TArray<uint8> Bytes;
		FFileHelper::LoadFileToArray(Bytes, *File);
		Bytes[Bytes.Num() / 2] ^= 0xFF;
		const FString Broken = F.Dir / TEXT("broken.kodux");
		FFileHelper::SaveArrayToFile(Bytes, *Broken);
		FKodUxRegistry Damaged(Broken);
		TestTrue(TEXT("damaged file starts"), Damaged.Create());
		TestTrue(TEXT("defaults"), Damaged.View().Prefs == FKodUxPrefs());
		TestTrue(TEXT("damaged note"), Damaged.GetMessage().ToString().Contains(TEXT("beschädigt")));
	}

	// Escape closes the panel (default shortcut).
	F.Panel->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::Escape));
	TestFalse(TEXT("closed with Escape"), F.Panel->IsSettingsOpen());
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodUxShortcutsTest, "KingsOfDawn.Ux.Shortcuts",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodUxShortcutsTest::RunTest(const FString& Parameters)
{
	const FKodUxAppGuard Guard;
	FKodUxFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	const TSharedRef<SKodAtlasPanel> P = F.Panel.ToSharedRef();
	// Space pauses and resumes, + and - change the speed.
	TestTrue(TEXT("paused at start"), F.Game->View().bPaused);
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::SpaceBar));
	TestFalse(TEXT("running after Space"), F.Game->View().bPaused);
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::Add));
	TestEqual(TEXT("faster"), F.Game->View().Speed, static_cast<uint8>(2));
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::Subtract));
	TestEqual(TEXT("slower"), F.Game->View().Speed, static_cast<uint8>(1));
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::SpaceBar));
	TestTrue(TEXT("paused again"), F.Game->View().bPaused);
	// Ctrl+F opens the command centre, F10 the settings, F9 the game control, Escape closes.
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::F, true));
	TestTrue(TEXT("command centre"), P->IsSearchOpen());
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::F10));
	TestTrue(TEXT("settings"), P->IsSettingsOpen() && !P->IsSearchOpen());
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::F9));
	TestTrue(TEXT("game control"), P->IsGameOpen() && !P->IsSettingsOpen());
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::Escape));
	TestFalse(TEXT("all closed"), P->IsGameOpen() || P->IsSettingsOpen() || P->IsSearchOpen());

	// #384: shortcuts are handled before the focused child, so a focused button never takes Space.
	TestTrue(TEXT("Space handled in preview"), P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::SpaceBar)).IsEventHandled());
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::SpaceBar));
	TestTrue(TEXT("paused once more"), F.Game->View().bPaused);
	TestFalse(TEXT("unbound key passes on"), P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::Q)).IsEventHandled());
	// #385: text inputs keep their keys.
	P->SetSearchOpen(true);
	const TSharedPtr<SWidget> TextInput = KodSlateTest::FindWidget(P, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SEditableText"); });
	TestTrue(TEXT("search field is a text input"), TextInput.IsValid() && SKodAtlasPanel::IsTextInput(TextInput));
	TestFalse(TEXT("a button is not"), SKodAtlasPanel::IsTextInput(KodUxButton(P, TEXT("Einstellungen"))));
	TestFalse(TEXT("nothing focused is not"), SKodAtlasPanel::IsTextInput(nullptr));
	// #389: Esc the search field leaves unhandled bubbles to OnKeyDown and closes the command centre.
	TestTrue(TEXT("Esc bubbling from the field"), P->OnKeyDown(FGeometry(), KodUxKey(EKeys::Escape)).IsEventHandled());
	TestFalse(TEXT("command centre closed"), P->IsSearchOpen());
	TestFalse(TEXT("other keys do not bubble into actions"), P->OnKeyDown(FGeometry(), KodUxKey(EKeys::SpaceBar)).IsEventHandled());

	// Rebinding in the settings: quick save to Ctrl+S; a used key is refused.
	P->SetSettingsOpen(true);
	P->SetSettingsTab(1);
	TestTrue(TEXT("shortcut list"), KodSlateTest::HasText(P, TEXT("Schnellspeichern")) && KodSlateTest::HasText(P, TEXT("F5")));
	P->CaptureShortcut(FKodUxRegistry::QuickSave);
	TestTrue(TEXT("capture note"), KodUxHasPart(P, TEXT("Neue Taste für „Schnellspeichern“")));
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::S, true));
	TestEqual(TEXT("Ctrl+S bound"), F.Ux->ActionFor(TEXT("S"), 1), static_cast<int32>(FKodUxRegistry::QuickSave));
	TestEqual(TEXT("F5 free"), F.Ux->ActionFor(TEXT("F5"), 0), -1);
	TestTrue(TEXT("shown as Strg+S"), KodSlateTest::HasText(P, TEXT("Strg+S")));
	P->CaptureShortcut(FKodUxRegistry::Settings);
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::SpaceBar));
	TestTrue(TEXT("conflict refused"), KodUxHasPart(P, TEXT("schon einer anderen Aktion")));
	TestEqual(TEXT("Space still pauses"), F.Ux->ActionFor(TEXT("SpaceBar"), 0), static_cast<int32>(FKodUxRegistry::TogglePause));
	P->CaptureShortcut(FKodUxRegistry::Settings);
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::Escape));
	TestEqual(TEXT("Escape cancels capture"), P->GetCaptureAction(), static_cast<uint8>(255));
	TestTrue(TEXT("panel stays"), P->IsSettingsOpen());

	// Quick save with the new key: one save file, a notification.
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::S, true));
	TestEqual(TEXT("one save"), F.Game->ListSaves().Num(), 1);
	P->OnPreviewKeyDown(FGeometry(), KodUxKey(EKeys::S, true));
	TestEqual(TEXT("quick save reuses its file"), F.Game->ListSaves().Num(), 1);
	TestEqual(TEXT("notifications"), F.Ux->View().Notifications.Num(), 2);

	// Default keys come back.
	const TSharedPtr<SButton> Reset = KodUxButton(P, TEXT("Standardtasten"));
	if (TestTrue(TEXT("reset button"), Reset.IsValid()))
	{
		Reset->SimulateClick();
	}
	TestEqual(TEXT("F5 again"), F.Ux->ActionFor(TEXT("F5"), 0), static_cast<int32>(FKodUxRegistry::QuickSave));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodUxGuidanceTest, "KingsOfDawn.Ux.SearchTutorialNotifications",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodUxGuidanceTest::RunTest(const FString& Parameters)
{
	const FKodUxAppGuard Guard;
	FKodUxFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	const TSharedRef<SKodAtlasPanel> P = F.Panel.ToSharedRef();
	auto Click = [this, &P](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodUxButton(P, Label);
		if (!TestTrue(FString::Printf(TEXT("enabled button %s"), Label), Button.IsValid() && Button->IsEnabled()))
		{
			return false;
		}
		Button->SimulateClick();
		return true;
	};

	// Tutorial: hint above the panel, steps in order, some reached by doing them.
	TestTrue(TEXT("first step"), KodSlateTest::HasText(P, TEXT("Tutorial 1/6 · Karte")));
	if (!Click(TEXT("Erledigt")))
	{
		return false;
	}
	TestTrue(TEXT("second step"), KodSlateTest::HasText(P, TEXT("Tutorial 2/6 · Zeit")));
	P->RunAction(FKodUxRegistry::TogglePause);
	TestEqual(TEXT("time step reached by pausing"), F.Ux->View().Step, static_cast<int32>(FKodUxRegistry::StepState));

	// Command centre: windows, commands and states by name.
	if (!Click(TEXT("Suche")))
	{
		return false;
	}
	TestTrue(TEXT("search open"), P->IsSearchOpen());
	TestTrue(TEXT("all commands without a query"), P->GetSearchResults().Num() >= 8);
	P->SetSearchText(TEXT("einst"));
	const TArray<FText> Found = P->GetSearchResults();
	TestTrue(TEXT("settings found"), Found.Num() >= 1 && Found[0].ToString() == TEXT("Einstellungen"));
	TestTrue(TEXT("result buttons"), KodUxButton(P, TEXT("Einstellungen")).IsValid());
	const TArray<FKodAtlasPolity>& Polities = F.VM->GetPolities();
	if (TestTrue(TEXT("states in 1936"), Polities.Num() > 0))
	{
		P->SetSearchText(Polities[0].Name);
		const FString Expected = FString::Printf(TEXT("Staat: %s"), *Polities[0].Name);
		TestTrue(TEXT("state found"), P->GetSearchResults().ContainsByPredicate([&Expected](const FText& T) { return T.ToString() == Expected; }));
	}
	P->SetSearchText(TEXT("gibt es nicht xyz"));
	TestEqual(TEXT("nothing found"), P->GetSearchResults().Num(), 0);
	TestTrue(TEXT("nothing note"), KodSlateTest::HasText(P, TEXT("Nichts gefunden.")));
	P->SetSearchText(TEXT("Spielstände"));
	TestTrue(TEXT("run first result"), P->RunSearchResult(0));
	TestTrue(TEXT("saves opened"), P->IsGameOpen() && !P->IsSearchOpen());

	// Notifications: unread count in the top bar, read, dismiss, category switch.
	TestTrue(TEXT("notify"), F.Ux->Notify(1, FText::FromString(TEXT("Handelsangebot von Wien")), FKodUxRegistry::EncodeDate(1936, 1, 1)));
	TestTrue(TEXT("unread in top bar"), KodSlateTest::HasText(P, TEXT("Meldungen (1)")));
	if (!Click(TEXT("Meldungen (1)")))
	{
		return false;
	}
	TestTrue(TEXT("notes open"), P->IsNotesOpen());
	TestTrue(TEXT("text"), KodSlateTest::HasText(P, TEXT("Handelsangebot von Wien")));
	TestTrue(TEXT("head"), KodSlateTest::HasText(P, TEXT("Diplomatie · 1. Januar 1936")));
	if (!Click(TEXT("Gelesen")))
	{
		return false;
	}
	TestEqual(TEXT("read"), F.Ux->View().Unread, 0);
	if (!Click(TEXT("Alle löschen")))
	{
		return false;
	}
	TestTrue(TEXT("empty"), KodSlateTest::HasText(P, TEXT("Keine Meldungen.")));
	FKodUxPrefs Prefs = F.Ux->View().Prefs;
	Prefs.NotifyMask &= ~2;
	TestTrue(TEXT("diplomacy off"), F.Ux->Apply(Prefs));
	F.Ux->Notify(1, FText::FromString(TEXT("Noch ein Angebot")), 0);
	TestEqual(TEXT("suppressed"), F.Ux->View().Notifications.Num(), 0);
	F.Ux->Notify(3, FText::FromString(TEXT("Werk fertig")), 0);
	TestEqual(TEXT("construction kept"), F.Ux->View().Notifications.Num(), 1);
	TestEqual(TEXT("BC date"), FKodUxRegistry::DateText(FKodUxRegistry::EncodeDate(-49, 12, 31)).ToString(),
		FKodGameRegistry::DateText(31, 12, true, 50).ToString());

	// Skipping hides the hint for good; restarting brings it back.
	P->SetNotesOpen(false);
	if (!Click(TEXT("Tutorial überspringen")))
	{
		return false;
	}
	TestFalse(TEXT("hint gone"), KodUxHasPart(P, TEXT("Tutorial 3/6")));
	TestFalse(TEXT("tutorial off"), F.Ux->View().Prefs.bTutorial);
	TestTrue(TEXT("restart"), F.Ux->RestartTutorial());
	TestTrue(TEXT("hint back"), KodSlateTest::HasText(P, TEXT("Tutorial 1/6 · Karte")));
	// #387: "Tutorial: Aktiv" in the settings restarts a finished tutorial.
	TestTrue(TEXT("skip again"), F.Ux->SkipTutorial());
	FKodUxPrefs On = F.Ux->View().Prefs;
	On.bTutorial = true;
	TestTrue(TEXT("apply tutorial on"), F.Ux->Apply(On));
	TestEqual(TEXT("restarted at the first step"), F.Ux->View().Step, 0);
	TestTrue(TEXT("hint after apply"), KodSlateTest::HasText(P, TEXT("Tutorial 1/6 · Karte")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodUxAccessibilityTest, "KingsOfDawn.Ux.Accessibility",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodUxAccessibilityTest::RunTest(const FString& Parameters)
{
	const FKodUxAppGuard Guard;
	// Contrast (WCAG AA 4.5:1) of every text colour on every panel background.
	const FLinearColor Texts[] = {KodStyle::Text, KodStyle::TextDim, KodStyle::Brass, KodStyle::Warning};
	const FLinearColor Backs[] = {KodStyle::Panel, KodStyle::Section, KodStyle::Header, KodStyle::Button};
	for (const FLinearColor& T : Texts)
	{
		for (const FLinearColor& B : Backs)
		{
			TestTrue(FString::Printf(TEXT("contrast %s on %s: %.1f"), *T.ToString(), *B.ToString(), KodColorModes::Contrast(T, B)),
				KodColorModes::Contrast(T, B) >= 4.5f);
		}
	}

	// Colour modes: pairs of colours a dichromat confuses (seen far closer than they are)
	// are told apart after adaptation, as seen by that viewer.
	auto Seen = [](FColor C, uint8 Mode) { return KodColorModes::Simulate(FVector3f(C.R / 255.f, C.G / 255.f, C.B / 255.f), Mode); };
	auto Rgb = [](FColor C) { return FVector3f(C.R / 255.f, C.G / 255.f, C.B / 255.f); };
	for (uint8 Mode = 1; Mode <= 3; ++Mode)
	{
		FRandomStream Random(1);
		int32 Pairs = 0, Better = 0;
		float Before = 0.f, After = 0.f;
		for (int32 I = 0; I < 4000; ++I)
		{
			auto Pick = [&Random]() { return FColor(Random.RandRange(38, 217), Random.RandRange(38, 217), Random.RandRange(38, 217)); };
			const FColor A = Pick(), B = Pick();
			const float D0 = FVector3f::Distance(Seen(A, Mode), Seen(B, Mode));
			if (D0 >= 0.5f * FVector3f::Distance(Rgb(A), Rgb(B)))
			{
				continue;
			}
			const float D1 = FVector3f::Distance(Seen(KodColorModes::Adapt(A, Mode), Mode), Seen(KodColorModes::Adapt(B, Mode), Mode));
			++Pairs;
			Better += D1 > D0 ? 1 : 0;
			Before += D0;
			After += D1;
		}
		TestTrue(FString::Printf(TEXT("mode %d: confusable pairs found (%d)"), Mode, Pairs), Pairs >= 50);
		TestTrue(FString::Printf(TEXT("mode %d: %d of %d pairs separated better"), Mode, Better, Pairs), Better >= Pairs * 9 / 10);
		TestTrue(FString::Printf(TEXT("mode %d: separation x%.2f"), Mode, Pairs ? After / Before : 0.f), After >= 2.f * Before);
	}
	// The muted red and green of the map stay apart for a deuteranope.
	const FColor Red(176, 72, 60), Green(94, 154, 74);
	TestTrue(TEXT("red and green apart"), FVector3f::Distance(Seen(KodColorModes::Adapt(Red, 2), 2), Seen(KodColorModes::Adapt(Green, 2), 2))
		> 2.f * FVector3f::Distance(Seen(Red, 2), Seen(Green, 2)));
	const FColor Grey(120, 120, 120);
	TestTrue(TEXT("high contrast darkens dark"), KodColorModes::Adapt(Grey, 4).R < Grey.R);
	TestEqual(TEXT("standard unchanged"), KodColorModes::Adapt(Red, 0), Red);
	TestEqual(TEXT("alpha kept"), KodColorModes::Adapt(FColor(10, 20, 30, 77), 1).A, static_cast<uint8>(77));

	// The map texture follows the colour mode.
	FKodUxFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()))
	{
		return false;
	}
	TArray<FColor> Plain, Adapted;
	int32 W = 0, H = 0;
	F.VM->RenderMap(Plain, W, H);
	KodColorModes::Current = 2;
	F.VM->RenderMap(Adapted, W, H);
	KodColorModes::Current = 0;
	TestTrue(TEXT("map recoloured"), Plain.Num() == Adapted.Num() && Plain != Adapted);

	// 1080p and 1440p: at the largest scale the whole panel fits the window width and the
	// settings fit the side panel (no clipped columns).
	const TSharedRef<SKodAtlasPanel> P = F.Panel.ToSharedRef();
	for (uint8 Tab = 0; Tab < 4; ++Tab)
	{
		P->SetSettingsOpen(true);
		P->SetSettingsTab(Tab);
		P->SlatePrepass(1.f);
		const TSharedPtr<SWidget> Scroll = KodSlateTest::FindWidget(P, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SScrollBox"); });
		if (TestTrue(TEXT("side panel"), Scroll.IsValid()))
		{
			TestTrue(FString::Printf(TEXT("tab %d fits the side panel (%.0f)"), Tab, Scroll->GetDesiredSize().X), Scroll->GetDesiredSize().X <= 431.f);
		}
		// Side panel 430 + margins 18 + frame 2 + padding 20; top bar inset 10 on each side.
		const float Width = 470.f + 20.f + static_cast<float>(P->GetClockBarSize().X);
		TestTrue(FString::Printf(TEXT("tab %d: side panel and top bar side by side at 1080p, 150 %% (%.0f)"), Tab, Width * 1.5f), Width * 1.5f <= 1920.f);
		TestTrue(FString::Printf(TEXT("tab %d: 1440p at 150 %%"), Tab), Width * 1.5f <= 2560.f);
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodUxSearchFocusTest, "KingsOfDawn.Ux.SearchFocus",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodUxSearchFocusTest::RunTest(const FString& Parameters)
{
	const FKodUxAppGuard Guard;
	FKodUxFixture F;
	if (!TestTrue(TEXT("fixture"), F.Init()) || !FSlateApplication::IsInitialized())
	{
		return false;
	}
	const TSharedRef<SKodAtlasPanel> P = F.Panel.ToSharedRef();
	// The hidden test window has no native window for the macOS text input system, which logs that.
	AddExpectedError(TEXT("a context failed when its window couldn't be found"), EAutomationExpectedErrorFlags::Contains, 0);
	const TSharedRef<SWindow> Window = SNew(SWindow).ClientSize(FVector2D(1600.f, 900.f))[P];
	FSlateApplication::Get().AddWindow(Window, false);
	auto Field = [&P]()
	{
		return KodSlateTest::FindWidget(P, [](const TSharedRef<SWidget>& Widget) { return Widget->GetType() == TEXT("SEditableText"); });
	};
	P->SetSearchOpen(true);
	const TSharedPtr<SWidget> Before = Field();
	if (!Before.IsValid() || !Before->HasKeyboardFocus())
	{
		AddInfo(TEXT("No keyboard focus in this test environment; #386 is checked in the game only."));
	}
	else
	{
		P->SetSearchText(TEXT("Kar"));
		// #386: a rebuild of the panel (here: a new notification) keeps typing in the field.
		F.Ux->Notify(0, FText::FromString(TEXT("Monatswechsel")), 0);
		const TSharedPtr<SWidget> After = Field();
		TestTrue(TEXT("field rebuilt"), After.IsValid() && After != Before);
		TestTrue(TEXT("focus kept"), After.IsValid() && After->HasKeyboardFocus());
		TestTrue(TEXT("text kept"), KodSlateTest::FindWidget(P, [](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SEditableText") && StaticCastSharedRef<SEditableText>(Widget)->GetText().ToString() == TEXT("Kar");
		}).IsValid());
	}
	FSlateApplication::Get().RequestDestroyWindow(Window);
	return true;
}

#endif
