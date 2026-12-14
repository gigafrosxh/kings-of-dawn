// F-42 (#52): settings panel (mockup f42), command centre, notification
// centre, tutorial hint and keyboard shortcuts of the atlas panel. State
// and validation live in kod-ux (FKodUxRegistry); this file only presents.
#include "SKodAtlasPanel.h"

#include "Framework/Application/SlateApplication.h"
#include "KodAtlasColors.h"
#include "KodAtlasViewModel.h"
#include "KodColorModes.h"
#include "KodGameRegistry.h"
#include "KodStyle.h"
#include "KodUxRegistry.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableTextBox.h"
#include "Widgets/Input/SSlider.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	TSharedRef<STextBlock> KodUxNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	FText KodUxResolutionText(int32 W, int32 H)
	{
		return FText::Format(LOCTEXT("UxResolution", "{0} × {1}"), FText::AsNumber(W, &FNumberFormattingOptions::DefaultNoGrouping()),
			FText::AsNumber(H, &FNumberFormattingOptions::DefaultNoGrouping()));
	}

	FText KodUxPercent(int32 Value)
	{
		return FText::Format(LOCTEXT("UxPercent", "{0} %"), FText::AsNumber(Value));
	}

	/** Sample state colours of the colour mode preview (muted, like the map). */
	const uint32 KodUxSampleColors[] = {0xB0483C, 0x5E9A4A, 0x4A6FA8, 0xC8A040, 0x8A5AA0, 0x40A0A0};
}

FVector2D SKodAtlasPanel::GetClockBarSize() const
{
	return ClockBar.IsValid() ? ClockBar->GetDesiredSize() : FVector2D::ZeroVector;
}

void SKodAtlasPanel::CloseAllPanels()
{
	bGamePanel = bAiPanel = bDiplomacy = bNetwork = bCurrency = bFirm = bSettlement = bMarket = false;
	bPersonEditor = bConstitution = bAdministration = bLegislation = bBudget = bPopulation = false;
	bSettings = bNotes = bSearch = bStats = bDynasty = bElections = bJustice = bCulture = bWelfare = bOpinion = bEnvironment = bResearch = bTreaty = false;
	CaptureAction = 255;
}

void SKodAtlasPanel::SetSettingsOpen(bool bOpen)
{
	FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr;
	CloseAllPanels();
	bSettings = bOpen && Ux && Ux->IsValid();
	SettingsNote = FText::GetEmpty();
	if (bSettings)
	{
		SettingsDraft = Ux->View().Prefs;
		Ux->Reached(FKodUxRegistry::StepSettings);
	}
	Rebuild();
}

void SKodAtlasPanel::SetSettingsTab(uint8 Tab)
{
	SettingsTab = FMath::Min<uint8>(Tab, 3);
	CaptureAction = 255;
	Rebuild();
}

void SKodAtlasPanel::SetNotesOpen(bool bOpen)
{
	FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr;
	CloseAllPanels();
	bNotes = bOpen && Ux && Ux->IsValid();
	Rebuild();
}

void SKodAtlasPanel::SetSearchOpen(bool bOpen)
{
	FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr;
	CloseAllPanels();
	bSearch = bOpen && Ux && Ux->IsValid();
	CommandQuery.Reset();
	if (bSearch)
	{
		Ux->Reached(FKodUxRegistry::StepSearch);
	}
	Rebuild();
	if (bSearch && SearchBox.IsValid() && FSlateApplication::IsInitialized())
	{
		FSlateApplication::Get().SetKeyboardFocus(SearchBox, EFocusCause::SetDirectly);
	}
}

void SKodAtlasPanel::SetSearchText(const FString& Text)
{
	CommandQuery = Text.TrimStartAndEnd();
	FillSearchResults();
}

void SKodAtlasPanel::CaptureShortcut(uint8 Action)
{
	CaptureAction = Action < FKodUxRegistry::NumActions ? Action : 255;
	SettingsNote = CaptureAction != 255
		? FText::Format(LOCTEXT("UxCapture", "Neue Taste für „{0}“ drücken (Esc bricht ab) …"), FKodUxRegistry::ActionName(Action))
		: FText::GetEmpty();
	Rebuild();
	if (FSlateApplication::IsInitialized())
	{
		FSlateApplication::Get().SetKeyboardFocus(SharedThis(this), EFocusCause::SetDirectly);
	}
}

void SKodAtlasPanel::RunAction(uint8 Action)
{
	FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr;
	FKodGameRegistry* Game = ViewModel.IsValid() ? ViewModel->GetGameRegistry() : nullptr;
	const bool bGame = Game && Game->IsValid();
	switch (Action)
	{
	case FKodUxRegistry::TogglePause:
	case FKodUxRegistry::SpeedUp:
	case FKodUxRegistry::SpeedDown:
		if (bGame)
		{
			const FKodGameView& V = Game->View();
			if (Action == FKodUxRegistry::TogglePause)
			{
				Game->SetPaused(!V.bPaused);
			}
			else
			{
				Game->SetSpeed(static_cast<uint8>(FMath::Clamp<int32>(V.Speed + (Action == FKodUxRegistry::SpeedUp ? 1 : -1), 1, 5)));
			}
			if (Ux)
			{
				Ux->Reached(FKodUxRegistry::StepTime);
			}
		}
		break;
	case FKodUxRegistry::Search: SetSearchOpen(!bSearch); return;
	case FKodUxRegistry::Settings: SetSettingsOpen(!bSettings); return;
	case FKodUxRegistry::GameControl: SetGameOpen(!bGamePanel); return;
	case FKodUxRegistry::QuickSave:
		if (bGame)
		{
			// One quick save file: the same name and kind reuse it (#379).
			const bool bSaved = Game->Save(LOCTEXT("UxQuickSaveName", "Schnellspeicherung").ToString(), 0);
			if (Ux)
			{
				if (bSaved)
				{
					Ux->Reached(FKodUxRegistry::StepSave);
				}
				// A failed save reaches the notifications through the game message.
				if (bSaved)
				{
					const FKodGameView& V = Game->View();
					Ux->Notify(0, LOCTEXT("UxQuickSaved", "Schnellspeicherung angelegt."), FKodUxRegistry::EncodeDate(V.Year, V.Month, V.Day));
				}
			}
		}
		break;
	case FKodUxRegistry::Close:
		CloseAllPanels();
		break;
	default:
		return;
	}
	Rebuild();
}

TArray<FText> SKodAtlasPanel::GetSettingsTexts() const
{
	TArray<FText> Out;
	const FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr;
	if (!Ux || !Ux->IsValid())
	{
		return Out;
	}
	const FKodUxPrefs& P = Ux->View().Prefs;
	Out.Add(FKodUxRegistry::LocaleName(P.Locale));
	Out.Add(KodUxResolutionText(P.Width, P.Height));
	Out.Add(KodUxPercent(P.UiScale));
	Out.Add(FKodUxRegistry::ColorModeName(P.ColorMode));
	Out.Add(P.bTutorial ? LOCTEXT("UxTutorialOn", "Aktiv") : LOCTEXT("UxTutorialOff", "Aus"));
	return Out;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildTutorialHint()
{
	FKodUxRegistry* Ux = ViewModel->GetUxRegistry();
	const FKodUxView& V = Ux->View();
	const uint8 Step = static_cast<uint8>(V.Step);
	const TSharedRef<SUniformGridPanel> Buttons = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Buttons->AddSlot(0, 0)[MakeButton(LOCTEXT("UxStepDone", "Erledigt"), [Ux, Step]() { Ux->CompleteStep(Step); })];
	Buttons->AddSlot(1, 0)[MakeButton(LOCTEXT("UxStepSkip", "Tutorial überspringen"), [Ux]() { Ux->SkipTutorial(); })];
	return SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::BrassDim).Padding(1.f)
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Section).Padding(FMargin(8.f, 6.f))
		[
			SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight()
			[
				SNew(STextBlock).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Brass)
				.Text(FText::Format(LOCTEXT("UxStepTitle", "Tutorial {0}/{1} · {2}"), FText::AsNumber(V.StepsDone + 1), FText::AsNumber(V.Steps),
					FKodUxRegistry::StepName(Step)))
			]
			+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 3.f)[KodUxNote(FKodUxRegistry::StepHint(Step))]
			+ SVerticalBox::Slot().AutoHeight()[Buttons]
		]
	];
}

TSharedRef<SWidget> SKodAtlasPanel::BuildSettingsPanel()
{
	FKodUxRegistry* Ux = ViewModel->GetUxRegistry();
	const FKodUxView& V = Ux->View();
	FKodUxPrefs& D = SettingsDraft;
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("UxTitle", "Einstellungen")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetSettingsOpen(false); })]
		]
	];

	// Tabs (mockup: Anzeige, Bedienung, Audio).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("UxTabDisplay", "Anzeige"), LOCTEXT("UxTabControls", "Bedienung"), LOCTEXT("UxTabAudio", "Audio")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetSettingsTab(Index); }, SettingsTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	// One choice row: label, then a button per option.
	auto Choice = [this](const FText& Label, int32 Count, TFunction<FText(int32)> Name, TFunction<bool(int32)> IsOn, TFunction<void(int32)> Set)
	{
		const TSharedRef<SUniformGridPanel> Grid = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		for (int32 I = 0; I < Count; ++I)
		{
			Grid->AddSlot(I, 0)[MakeButton(Name(I), [this, Set, I]() { Set(I); Rebuild(); }, IsOn(I))];
		}
		return SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight().Padding(2.f, 4.f, 2.f, 1.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
			+ SVerticalBox::Slot().AutoHeight()[Grid];
	};
	// One slider row (mockup: Sprache, Auflösung, UI-Skalierung): label, slider, value.
	auto Slider = [](const FText& Label, float Min, float Max, float Step, TFunction<float()> Get, TFunction<void(float)> Set, TFunction<FText()> Value)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(0.34f).VAlign(VAlign_Center).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
			+ SHorizontalBox::Slot().FillWidth(0.40f).VAlign(VAlign_Center).Padding(4.f, 3.f)
			[
				SNew(SSlider).MinValue(Min).MaxValue(Max).StepSize(Step).MouseUsesStep(true)
				.Value_Lambda([Get]() { return Get(); })
				.OnValueChanged_Lambda([Set](float X) { Set(X); })
			]
			+ SHorizontalBox::Slot().FillWidth(0.26f).VAlign(VAlign_Center).HAlign(HAlign_Right).Padding(2.f, 3.f)
			[SNew(STextBlock).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text).Text_Lambda([Value]() { return Value(); })];
	};
	const TArray<FIntPoint>& Resolutions = FKodUxRegistry::Resolutions();
	auto ResolutionIndex = [&Resolutions](const FKodUxPrefs& P)
	{
		const int32 Found = Resolutions.IndexOfByKey(FIntPoint(P.Width, P.Height));
		return Found == INDEX_NONE ? 2 : Found;
	};

	const TSharedRef<SVerticalBox> Params = SNew(SVerticalBox);
	if (SettingsTab == 0)
	{
		Params->AddSlot().AutoHeight()[Slider(LOCTEXT("UxLanguage", "Sprache"), 0.f, 1.f, 1.f,
			[this]() { return static_cast<float>(SettingsDraft.Locale); },
			[this](float X) { SettingsDraft.Locale = static_cast<uint8>(FMath::RoundToInt(X)); },
			[this]() { return FKodUxRegistry::LocaleName(SettingsDraft.Locale); })];
		Params->AddSlot().AutoHeight()[Slider(LOCTEXT("UxResolutionLabel", "Auflösung"), 0.f, Resolutions.Num() - 1.f, 1.f,
			[this, ResolutionIndex]() { return static_cast<float>(ResolutionIndex(SettingsDraft)); },
			[this, &Resolutions](float X)
			{
				const FIntPoint R = Resolutions[FMath::Clamp(FMath::RoundToInt(X), 0, Resolutions.Num() - 1)];
				SettingsDraft.Width = R.X;
				SettingsDraft.Height = R.Y;
			},
			[this]() { return KodUxResolutionText(SettingsDraft.Width, SettingsDraft.Height); })];
		Params->AddSlot().AutoHeight()[Slider(LOCTEXT("UxScale", "UI-Skalierung"), 75.f, 150.f, 5.f,
			[this]() { return static_cast<float>(SettingsDraft.UiScale); },
			[this](float X) { SettingsDraft.UiScale = FMath::Clamp(FMath::RoundToInt(X / 5.f) * 5, 75, 150); },
			[this]() { return KodUxPercent(SettingsDraft.UiScale); })];
		Params->AddSlot().AutoHeight()[Choice(LOCTEXT("UxDensity", "Informationsdichte"), 3,
			[](int32 I) { return FKodUxRegistry::DensityName(static_cast<uint8>(I)); },
			[&D](int32 I) { return D.Density == I; }, [this](int32 I) { SettingsDraft.Density = static_cast<uint8>(I); })];
		Params->AddSlot().AutoHeight()[Choice(LOCTEXT("UxDetail", "Kartendetail"), 3,
			[](int32 I) { return FKodUxRegistry::DetailName(static_cast<uint8>(I)); },
			[&D](int32 I) { return D.MapDetail == I; }, [this](int32 I) { SettingsDraft.MapDetail = static_cast<uint8>(I); })];
		const TArray<int32>& Caps = FKodUxRegistry::FrameCaps();
		Params->AddSlot().AutoHeight()[Choice(LOCTEXT("UxFps", "Bildrate"), Caps.Num(),
			[&Caps](int32 I) { return FKodUxRegistry::FrameCapText(Caps[I]); },
			[&D, &Caps](int32 I) { return D.FrameCap == Caps[I]; }, [this, &Caps](int32 I) { SettingsDraft.FrameCap = Caps[I]; })];
		// Preview: number format of the chosen language.
		Params->AddSlot().AutoHeight().Padding(2.f, 6.f, 2.f, 0.f)
		[
			SNew(STextBlock).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)
			.Text_Lambda([this]()
			{
				return FText::Format(LOCTEXT("UxNumberPreview", "Vorschau Zahlen: {0} · {1}"),
					FKodUxRegistry::FormatNumber(1234567.89, SettingsDraft.Locale, 2), FKodUxRegistry::FormatNumber(0.5, SettingsDraft.Locale, 1));
			})
		];
	}
	else if (SettingsTab == 1)
	{
		// Shortcuts: each action with its key and "Ändern"; the next key press is bound.
		for (const FKodUxShortcut& S : V.Shortcuts)
		{
			const uint8 Action = S.Action;
			const bool bCapturing = CaptureAction == Action;
			Params->AddSlot().AutoHeight()
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(0.5f).VAlign(VAlign_Center).Padding(2.f, 2.f)
				[SNew(STextBlock).Text(FKodUxRegistry::ActionName(Action)).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
				+ SHorizontalBox::Slot().FillWidth(0.3f).VAlign(VAlign_Center).Padding(2.f, 2.f)
				[SNew(STextBlock).Text(bCapturing ? LOCTEXT("UxPressKey", "Taste …") : FKodUxRegistry::ChordText(S.Key, S.Mods))
					.Font(KodStyle::Font(10, true)).ColorAndOpacity(bCapturing ? KodStyle::Brass : KodStyle::Text)]
				+ SHorizontalBox::Slot().FillWidth(0.2f).Padding(2.f, 1.f)
				[MakeButton(LOCTEXT("UxRebind", "Ändern"), [this, Action, bCapturing]() { CaptureShortcut(bCapturing ? 255 : Action); }, bCapturing)]
			];
		}
		Params->AddSlot().AutoHeight().Padding(0.f, 3.f)
		[MakeButton(LOCTEXT("UxDefaultKeys", "Standardtasten"), [this, Ux]() { Ux->ResetShortcuts(); SettingsNote = Ux->GetMessage(); CaptureAction = 255; })];
		Params->AddSlot().AutoHeight()[Choice(LOCTEXT("UxTooltips", "Tooltips"), 2,
			[](int32 I) { return I == 1 ? LOCTEXT("UxOn", "An") : LOCTEXT("UxOff", "Aus"); },
			[&D](int32 I) { return D.bTooltips == (I == 1); }, [this](int32 I) { SettingsDraft.bTooltips = I == 1; })];
		Params->AddSlot().AutoHeight()[Choice(LOCTEXT("UxTutorial", "Tutorial"), 2,
			[](int32 I) { return I == 1 ? LOCTEXT("UxTutorialActive", "Aktiv") : LOCTEXT("UxTutorialHidden", "Aus"); },
			[&D](int32 I) { return D.bTutorial == (I == 1); }, [this](int32 I) { SettingsDraft.bTutorial = I == 1; })];
		const TSharedRef<SUniformGridPanel> TutorialButtons = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		TutorialButtons->AddSlot(0, 0)[MakeButton(LOCTEXT("UxRestartTutorial", "Tutorial neu starten"), [this, Ux]()
		{
			Ux->RestartTutorial();
			SettingsDraft.bTutorial = true;
		})];
		TutorialButtons->AddSlot(1, 0)[MakeButton(LOCTEXT("UxSkipTutorial", "Tutorial beenden"), [this, Ux]()
		{
			Ux->SkipTutorial();
			SettingsDraft.bTutorial = false;
		}, false, V.Step >= 0 || V.Prefs.bTutorial)];
		Params->AddSlot().AutoHeight().Padding(0.f, 3.f)[TutorialButtons];
		// Warnings: notification categories.
		Params->AddSlot().AutoHeight().Padding(2.f, 4.f, 2.f, 1.f)
		[SNew(STextBlock).Text(LOCTEXT("UxWarnings", "Warnungen und Meldungen")).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)];
		const TSharedRef<SUniformGridPanel> Cats = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		for (uint8 C = 0; C < 4; ++C)
		{
			const bool bOn = (D.NotifyMask & (1 << C)) != 0;
			Cats->AddSlot(C, 0)[MakeButton(FKodUxRegistry::CategoryName(C), [this, C]()
			{
				SettingsDraft.NotifyMask ^= static_cast<uint8>(1 << C);
				Rebuild();
			}, bOn)];
		}
		Params->AddSlot().AutoHeight()[Cats];
	}
	else if (SettingsTab == 2)
	{
		const FText Channels[] = {LOCTEXT("UxMaster", "Gesamt"), LOCTEXT("UxMusic", "Musik"), LOCTEXT("UxEffects", "Effekte")};
		for (int32 C = 0; C < 3; ++C)
		{
			Params->AddSlot().AutoHeight()[Slider(Channels[C], 0.f, 100.f, 5.f,
				[this, C]() { return static_cast<float>(SettingsDraft.Volume[C]); },
				[this, C](float X) { SettingsDraft.Volume[C] = static_cast<uint8>(FMath::Clamp(FMath::RoundToInt(X), 0, 100)); },
				[this, C]() { return KodUxPercent(SettingsDraft.Volume[C]); })];
		}
		Params->AddSlot().AutoHeight().Padding(2.f, 4.f)
		[KodUxNote(LOCTEXT("UxAudioNote", "Die Gesamtlautstärke gilt sofort; Musik und Effekte werden gespeichert, das Spiel hat bisher nur Hymnen als eigene Audiodateien."))];
	}
	else
	{
		// Accessibility: colour mode with a preview of sample state colours, scale, density, tooltips.
		Params->AddSlot().AutoHeight().Padding(2.f, 2.f)
		[SNew(STextBlock).Text(LOCTEXT("UxColorMode", "Farbmodus")).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)];
		for (uint8 M = 0; M < 5; ++M)
		{
			Params->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[MakeButton(FKodUxRegistry::ColorModeName(M), [this, M]() { SettingsDraft.ColorMode = M; Rebuild(); }, D.ColorMode == M)];
		}
		const TSharedRef<SHorizontalBox> Swatches = SNew(SHorizontalBox);
		for (const uint32 Rgb : KodUxSampleColors)
		{
			const FColor C = KodColorModes::Adapt(KodAtlasColors::State(Rgb), D.ColorMode);
			Swatches->AddSlot().FillWidth(1.f).Padding(1.f)
			[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(FLinearColor::FromSRGBColor(C))[SNew(SBox).HeightOverride(16.f)]];
		}
		Params->AddSlot().AutoHeight().Padding(2.f, 4.f)[Swatches];
		Params->AddSlot().AutoHeight()[Slider(LOCTEXT("UxScaleA11y", "UI-Skalierung"), 75.f, 150.f, 5.f,
			[this]() { return static_cast<float>(SettingsDraft.UiScale); },
			[this](float X) { SettingsDraft.UiScale = FMath::Clamp(FMath::RoundToInt(X / 5.f) * 5, 75, 150); },
			[this]() { return KodUxPercent(SettingsDraft.UiScale); })];
		Params->AddSlot().AutoHeight().Padding(2.f, 4.f)
		[KodUxNote(LOCTEXT("UxA11yNote", "Der Farbmodus gilt für Karte und Legende. Alle Fenster sind mit der Tastatur erreichbar: Befehlszentrale, Einstellungen und Spielsteuerung haben eigene Tasten."))];
	}
	Box->AddSlot().AutoHeight()[Section(SettingsTab == 3 ? LOCTEXT("UxA11y", "Barrierefreiheit") : LOCTEXT("UxParams", "Parameter / Vorschau"), Params)];

	// Details (mockup: Sprache, Auflösung, UI-Skalierung, Farbmodus, Tutorial) – the applied values.
	const TArray<FText> Texts = GetSettingsTexts();
	const FText Labels[] = {LOCTEXT("UxDLanguage", "Sprache"), LOCTEXT("UxDResolution", "Auflösung"), LOCTEXT("UxDScale", "UI-Skalierung"),
		LOCTEXT("UxDColor", "Farbmodus"), LOCTEXT("UxDTutorial", "Tutorial")};
	const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
	for (int32 Index = 0; Index < Texts.Num() && Index < 5; ++Index)
	{
		Details->AddSlot().AutoHeight()[Row(Labels[Index], Texts[Index])];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("UxDetails", "Details"), Details)];

	// Actions (mockup: Grafik, Tastatur, Audio, Barrierefreiheit).
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText ActionLabels[] = {LOCTEXT("UxGraphics", "Grafik"), LOCTEXT("UxKeyboard", "Tastatur"), LOCTEXT("UxAudio", "Audio"),
		LOCTEXT("UxAccessibility", "Barrierefreiheit")};
	for (uint8 Index = 0; Index < 4; ++Index)
	{
		Actions->AddSlot(Index % 2, Index / 2)[MakeButton(ActionLabels[Index], [this, Index]() { SetSettingsTab(Index); }, SettingsTab == Index)];
	}
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("UxActions", "Aktionen"), Actions)];

	const FText Message = !SettingsNote.IsEmpty() ? SettingsNote : Ux->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodUxNote(Message, SettingsNote.IsEmpty() && Ux->IsMessageError())];
	}
	const TSharedRef<SUniformGridPanel> Apply = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Apply->AddSlot(0, 0)[MakeButton(LOCTEXT("UxApply", "Einstellungen übernehmen"), [this, Ux]()
	{
		if (Ux->Apply(SettingsDraft))
		{
			Ux->ApplyToApp(true);
			SettingsNote = LOCTEXT("UxApplied", "Einstellungen übernommen und gespeichert.");
		}
		else
		{
			SettingsNote = Ux->GetMessage();
		}
		Rebuild();
	}, false, true)];
	Apply->AddSlot(1, 0)[MakeButton(LOCTEXT("UxDiscard", "Verwerfen"), [this, Ux]()
	{
		SettingsDraft = Ux->View().Prefs;
		SettingsNote = FText::GetEmpty();
		Rebuild();
	}, false, SettingsDraft != V.Prefs)];
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)[Apply];
	return Box;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildNotesPanel()
{
	FKodUxRegistry* Ux = ViewModel->GetUxRegistry();
	const FKodUxView& V = Ux->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("UxNotesTitle", "Meldungen")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetNotesOpen(false); })]
		]
	];
	const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
	if (V.Notifications.IsEmpty())
	{
		List->AddSlot().AutoHeight().Padding(2.f, 4.f)[KodUxNote(LOCTEXT("UxNoNotes", "Keine Meldungen."))];
	}
	// Newest first.
	for (int32 I = V.Notifications.Num() - 1; I >= 0; --I)
	{
		const FKodUxNotification& N = V.Notifications[I];
		const uint32 Id = N.Id;
		List->AddSlot().AutoHeight().Padding(0.f, 2.f)
		[
			SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(N.bRead ? KodStyle::Section : KodStyle::Header).Padding(FMargin(6.f, 4.f))
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)
				[
					SNew(SVerticalBox)
					+ SVerticalBox::Slot().AutoHeight()
					[
						SNew(STextBlock).Font(KodStyle::Font(9, true)).ColorAndOpacity(N.bRead ? KodStyle::TextDim : KodStyle::Brass)
						.Text(FText::Format(LOCTEXT("UxNoteHead", "{0} · {1}"), FKodUxRegistry::CategoryName(N.Category), FKodUxRegistry::DateText(N.Date)))
					]
					+ SVerticalBox::Slot().AutoHeight()
					[SNew(STextBlock).Text(FText::FromString(N.Text)).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Text).AutoWrapText(true).WrapTextAt(250.f)]
				]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f, 0.f, 0.f)
				[MakeButton(LOCTEXT("UxNoteRead", "Gelesen"), [Ux, Id]() { Ux->MarkRead(Id); }, false, !N.bRead)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)
				[MakeCloseButton([Ux, Id]() { Ux->Dismiss(Id); })]
			]
		];
	}
	Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("UxNotesUnread", "Ungelesen: {0}"), FText::AsNumber(V.Unread)), List)];
	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("UxAllRead", "Alle gelesen"), [Ux]() { Ux->MarkRead(0); }, false, V.Unread > 0)];
	Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("UxClearNotes", "Alle löschen"), [Ux]() { Ux->Dismiss(0); }, false, !V.Notifications.IsEmpty())];
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Actions];
	Box->AddSlot().AutoHeight().Padding(4.f, 2.f)[KodUxNote(LOCTEXT("UxNotesNote", "Welche Bereiche Meldungen erzeugen, legst du unter Einstellungen → Bedienung fest."))];
	return Box;
}

TArray<SKodAtlasPanel::FKodCommand> SKodAtlasPanel::SearchCommands() const
{
	TArray<FKodCommand> All;
	FKodUxRegistry* Ux = ViewModel.IsValid() ? ViewModel->GetUxRegistry() : nullptr;
	if (!Ux)
	{
		return All;
	}
	SKodAtlasPanel* Self = const_cast<SKodAtlasPanel*>(this);
	auto Key = [Ux](uint8 Action)
	{
		for (const FKodUxShortcut& S : Ux->View().Shortcuts)
		{
			if (S.Action == Action)
			{
				return FKodUxRegistry::ChordText(S.Key, S.Mods);
			}
		}
		return FText::GetEmpty();
	};
	auto Act = [Self](uint8 Action) { return [Self, Action]() { Self->bSearch = false; Self->RunAction(Action); }; };
	All.Add({LOCTEXT("UxCmdSettings", "Einstellungen"), Key(FKodUxRegistry::Settings), [Self]() { Self->SetSettingsOpen(true); }});
	All.Add({LOCTEXT("UxCmdNotes", "Meldungen"), FText::GetEmpty(), [Self]() { Self->SetNotesOpen(true); }});
	All.Add({LOCTEXT("UxCmdStats", "Statistiken"), FText::GetEmpty(), [Self]() { Self->SetStatsOpen(true); }});
	if (ViewModel->GetDynastyRegistry())
	{
		All.Add({LOCTEXT("UxCmdDynasty", "Dynastien"), FText::GetEmpty(), [Self]() { Self->SetDynastyOpen(true); }});
	}
	if (ViewModel->GetElectionsRegistry())
	{
		All.Add({LOCTEXT("UxCmdElections", "Parteien & Wahlen"), FText::GetEmpty(), [Self]() { Self->SetElectionsOpen(true); }});
	}
	if (ViewModel->GetJusticeRegistry())
	{
		All.Add({LOCTEXT("UxCmdJustice", "Justiz & Sicherheit"), FText::GetEmpty(), [Self]() { Self->SetJusticeOpen(true); }});
	}
	if (ViewModel->GetCultureRegistry())
	{
		All.Add({LOCTEXT("UxCmdCulture", "Kultur & Religion"), FText::GetEmpty(), [Self]() { Self->SetCultureOpen(true); }});
	}
	if (ViewModel->GetWelfareRegistry())
	{
		All.Add({LOCTEXT("UxCmdWelfare", "Sozialstaat"), FText::GetEmpty(), [Self]() { Self->SetWelfareOpen(true); }});
	}
	if (ViewModel->GetOpinionRegistry())
	{
		All.Add({LOCTEXT("UxCmdOpinion", "Öffentliche Meinung"), FText::GetEmpty(), [Self]() { Self->SetOpinionOpen(true); }});
	}
	if (ViewModel->GetEnvironmentRegistry())
	{
		All.Add({LOCTEXT("UxCmdEnvironment", "Umwelt & Landwirtschaft"), FText::GetEmpty(), [Self]() { Self->SetEnvironmentOpen(true); }});
	}
	if (ViewModel->GetResearchRegistry())
	{
		All.Add({LOCTEXT("UxCmdResearch", "Forschung"), FText::GetEmpty(), [Self]() { Self->SetResearchOpen(true); }});
	}
	if (ViewModel->GetTreatyRegistry())
	{
		All.Add({LOCTEXT("UxCmdTreaty", "Verträge & Bündnisse"), FText::GetEmpty(), [Self]() { Self->SetTreatyOpen(true); }});
	}
	if (ViewModel->GetGameRegistry() && ViewModel->GetGameRegistry()->IsValid())
	{
		All.Add({LOCTEXT("UxCmdGame", "Spielsteuerung"), Key(FKodUxRegistry::GameControl), [Self]() { Self->SetGameOpen(true); }});
		All.Add({LOCTEXT("UxCmdPause", "Pause / Weiter"), Key(FKodUxRegistry::TogglePause), Act(FKodUxRegistry::TogglePause)});
		All.Add({LOCTEXT("UxCmdFaster", "Schneller"), Key(FKodUxRegistry::SpeedUp), Act(FKodUxRegistry::SpeedUp)});
		All.Add({LOCTEXT("UxCmdSlower", "Langsamer"), Key(FKodUxRegistry::SpeedDown), Act(FKodUxRegistry::SpeedDown)});
		All.Add({LOCTEXT("UxCmdQuickSave", "Schnellspeichern"), Key(FKodUxRegistry::QuickSave), Act(FKodUxRegistry::QuickSave)});
		All.Add({LOCTEXT("UxCmdSaves", "Spielstände"), FText::GetEmpty(), [Self]() { Self->SetGameOpen(true); Self->SetGameTab(2); }});
	}
	All.Add({LOCTEXT("UxCmdTutorial", "Tutorial neu starten"), FText::GetEmpty(), [Self, Ux]() { Self->CloseAllPanels(); Ux->RestartTutorial(); Self->Rebuild(); }});
	const TWeakPtr<FKodAtlasViewModel> Weak = ViewModel;
	auto Mode = [Self, Weak](EKodAtlasMapMode M)
	{
		return [Self, Weak, M]()
		{
			Self->CloseAllPanels();
			if (const TSharedPtr<FKodAtlasViewModel> P = Weak.Pin())
			{
				P->SetMapMode(M);
			}
			Self->Rebuild();
		};
	};
	All.Add({LOCTEXT("UxCmdPolitical", "Karte: Politisch"), FText::GetEmpty(), Mode(EKodAtlasMapMode::Political)});
	All.Add({LOCTEXT("UxCmdLandSea", "Karte: Land & Meer"), FText::GetEmpty(), Mode(EKodAtlasMapMode::LandAndSea)});
	if (ViewModel->HasTerrainRaster())
	{
		All.Add({LOCTEXT("UxCmdTerrain", "Karte: Gelände"), FText::GetEmpty(), Mode(EKodAtlasMapMode::Terrain)});
	}
	if (ViewModel->HasClimateRaster())
	{
		All.Add({LOCTEXT("UxCmdClimate", "Karte: Klima"), FText::GetEmpty(), Mode(EKodAtlasMapMode::Climate)});
	}
	if (ViewModel->HasEconomyData())
	{
		All.Add({LOCTEXT("UxCmdEconomy", "Karte: Wirtschaft"), FText::GetEmpty(), Mode(EKodAtlasMapMode::Economy)});
	}
	if (ViewModel->HasLanguageData())
	{
		All.Add({LOCTEXT("UxCmdCulture", "Karte: Sprachen"), FText::GetEmpty(), Mode(EKodAtlasMapMode::Culture)});
	}
	if (CommandQuery.IsEmpty())
	{
		return All;
	}
	TArray<FKodCommand> Found;
	for (FKodCommand& C : All)
	{
		if (C.Label.ToString().Contains(CommandQuery, ESearchCase::IgnoreCase))
		{
			Found.Add(MoveTemp(C));
		}
	}
	// States of the shown year (selected on the map).
	for (const FKodAtlasPolity& P : ViewModel->GetPolities())
	{
		if (Found.Num() >= 20)
		{
			break;
		}
		if (P.Name.Contains(CommandQuery, ESearchCase::IgnoreCase))
		{
			const uint32 Id = P.Id;
			Found.Add({FText::Format(LOCTEXT("UxCmdState", "Staat: {0}"), FText::FromString(P.Name)), FText::GetEmpty(), [Self, Weak, Ux, Id]()
			{
				Self->CloseAllPanels();
				if (const TSharedPtr<FKodAtlasViewModel> M = Weak.Pin())
				{
					M->SelectPolity(Id);
				}
				Ux->Reached(FKodUxRegistry::StepState);
				Self->Rebuild();
			}});
		}
	}
	return Found;
}

TArray<FText> SKodAtlasPanel::GetSearchResults() const
{
	TArray<FText> Out;
	for (const FKodCommand& C : SearchCommands())
	{
		Out.Add(C.Label);
	}
	return Out;
}

bool SKodAtlasPanel::RunSearchResult(int32 Index)
{
	TArray<FKodCommand> Commands = SearchCommands();
	if (!Commands.IsValidIndex(Index))
	{
		return false;
	}
	const TFunction<void()> Run = Commands[Index].Run;
	Run();
	return true;
}

void SKodAtlasPanel::FillSearchResults()
{
	if (!SearchResultsBox.IsValid())
	{
		return;
	}
	SearchResultsBox->ClearChildren();
	const TArray<FKodCommand> Commands = SearchCommands();
	if (Commands.IsEmpty())
	{
		SearchResultsBox->AddSlot().AutoHeight().Padding(2.f, 4.f)[KodUxNote(LOCTEXT("UxNoResults", "Nichts gefunden."))];
	}
	for (int32 I = 0; I < Commands.Num(); ++I)
	{
		const FKodCommand& C = Commands[I];
		SearchResultsBox->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(C.Label, [this, I]() { RunSearchResult(I); }, I == 0 && !CommandQuery.IsEmpty())]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 2.f, 0.f)
			[SNew(STextBlock).Text(C.Hint).Font(KodStyle::Font(9)).ColorAndOpacity(KodStyle::TextDim)]
		];
	}
}

TSharedRef<SWidget> SKodAtlasPanel::BuildSearchPanel()
{
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("UxSearchTitle", "Befehlszentrale")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetSearchOpen(false); })]
		]
	];
	Box->AddSlot().AutoHeight().Padding(2.f, 6.f)
	[
		SAssignNew(SearchBox, SEditableTextBox)
		.HintText(LOCTEXT("UxSearchHint", "Fenster, Befehl oder Staat suchen … (Enter führt den ersten Treffer aus)"))
		.Text(FText::FromString(CommandQuery))
		.IsCaretMovedWhenGainFocus(true)
		.OnTextChanged_Lambda([this](const FText& Text) { SetSearchText(Text.ToString()); })
		.OnTextCommitted_Lambda([this](const FText& Text, ETextCommit::Type Type)
		{
			if (Type == ETextCommit::OnEnter)
			{
				CommandQuery = Text.ToString().TrimStartAndEnd();
				RunSearchResult(0);
			}
		})
	];
	SAssignNew(SearchResultsBox, SVerticalBox);
	FillSearchResults();
	Box->AddSlot().AutoHeight()[Section(LOCTEXT("UxResults", "Treffer"), SearchResultsBox.ToSharedRef())];
	return Box;
}

#undef LOCTEXT_NAMESPACE
