#include "KodAtlasStartupChecks.h"
#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "KodSlateTestUtils.h"
#include "KodSymbolRegistry.h"
#include "Misc/AutomationTest.h"
#include "Framework/Application/SlateApplication.h"
#include "Misc/App.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodSymbolStartupCheckTest, "KingsOfDawn.Atlas.StartupCheck.Symbols",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodSymbolStartupCheckTest::RunTest(const FString& Parameters)
{
	const TSharedRef<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	const TSharedRef<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	const TSharedRef<FKodSymbolRegistry> Symbols = MakeShared<FKodSymbolRegistry>();
	FKodAtlas Atlas;
	if (!TestEqual(TEXT("load shipped atlas"), Atlas.LoadFile(FKodAtlas::DefaultPath()), EKodStatus::Ok)
		|| !TestTrue(TEXT("create registries"), Geo->CreateSeed(false) && Polities->Create() && Symbols->Create())
		|| !TestTrue(TEXT("seed symbol check"), KodAtlasStartupChecks::SeedSymbols(*Polities, *Symbols)))
	{
		return false;
	}
	const uint32 State = Polities->GetActive();
	TestTrue(TEXT("identity tab selected"), Polities->GetTab() == EKodPolityTab::Identity);
	TestFalse(TEXT("seeded flag renders"), Symbols->Render(State, 0, 60, 40).IsEmpty());
	TestFalse(TEXT("seeded coat of arms renders"), Symbols->Render(State, 1, 50, 60).IsEmpty());

	const TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	TestTrue(TEXT("atlas init"), VM->Initialize(MoveTemp(Atlas), 476));
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetSymbolRegistry(Symbols);
	VM->SetMapMode(EKodAtlasMapMode::States);
	const TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	TestTrue(TEXT("identity tab content visible"), KodSlateTest::HasText(Panel, TEXT("Identität speichern")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodSymbolUiTest, "KingsOfDawn.Symbol.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

/** F-06 UI smoke test: flag and arms for a polity, preview = stored render, revision drives views, export sanitised. */
bool FKodSymbolUiTest::RunTest(const FString& Parameters)
{
	TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
	TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
	TSharedPtr<FKodSymbolRegistry> Symbols = MakeShared<FKodSymbolRegistry>();
	if (!TestTrue(TEXT("create"), Geo->CreateSeed(false) && Polities->Create() && Symbols->Create()))
	{
		return false;
	}
	Polities->Found(TEXT("Rotweißland"), 1, 0xC8102E, {});
	const uint32 Owner = Polities->GetActive();

	const FString Flag = TEXT("aspect 3 2\nstripes h #c8102e,#ffffff,#c8102e\n");
	FString Error;
	const TArray<uint8> Draft = FKodSymbolRegistry::RenderText(Flag, 60, 40, Error);
	TestTrue(TEXT("draft renders"), Error.IsEmpty() && Draft.Num() == 60 * 40 * 4);
	TestEqual(TEXT("no revision yet"), Symbols->GetRevision(Owner), 0u);
	TestTrue(TEXT("apply flag"), Symbols->SetText(Owner, 0, Flag));
	TestEqual(TEXT("revision"), Symbols->GetRevision(Owner), 1u);
	TestTrue(TEXT("stored = draft preview"), Symbols->Render(Owner, 0, 60, 40) == Draft);
	TestEqual(TEXT("stored text"), Symbols->GetText(Owner, 0), Flag);
	TestFalse(TEXT("arms need a shield"), Symbols->SetText(Owner, 1, TEXT("aspect 5 6\nfield #ffffff\n")));
	TestFalse(TEXT("message"), Symbols->GetMessage().IsEmpty());
	TestTrue(TEXT("arms"), Symbols->SetText(Owner, 1, TEXT("aspect 5 6\nshield swiss\nfield #c8102e\ncross #ffffff 200 500\n")));
	FKodSymbolRegistry::RenderText(TEXT("field red"), 4, 4, Error);
	TestFalse(TEXT("invalid draft reports error"), Error.IsEmpty());

	// Export, then import (with an injected script) as the arms of a second owner.
	const FString Svg = Symbols->ExportSvg(Owner, 0);
	TestTrue(TEXT("svg"), Svg.StartsWith(TEXT("<svg")));
	const FString Evil = Svg.Replace(TEXT("<g>"), TEXT("<g><script>alert(1)</script>"));
	TestTrue(TEXT("import"), Symbols->ImportSvg(Owner + 100, 1, Evil, TEXT("own-work"), TEXT("Test"), TEXT("eigene Arbeit")));
	TestFalse(TEXT("script removed"), Symbols->ExportSvg(Owner + 100, 1).Contains(TEXT("script")));
	TestFalse(TEXT("NC licence rejected"), Symbols->ImportSvg(Owner + 200, 0, Svg, TEXT("CC-BY-NC-4.0"), TEXT("X"), TEXT("Y")));
	TestTrue(TEXT("anthem"), Symbols->SetAnthem(Owner, TEXT("Morgenrot"), TEXT("hymne.ogg"), TEXT("own-work"), TEXT("Test")));

	// States mode with the symbol section; flag thumbnail follows the revision.
	TSharedRef<FKodAtlasViewModel> VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetSymbolRegistry(Symbols);
	VM->SetMapMode(EKodAtlasMapMode::States);
	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);
	const FString KeyBefore = Panel->FlagThumbKey(Owner);
	TestFalse(TEXT("flag thumbnail key"), KeyBefore.IsEmpty());
	Symbols->SetText(Owner, 0, TEXT("aspect 3 2\nfield #002395\n"));
	TestEqual(TEXT("revision after change"), Symbols->GetRevision(Owner), 4u);
	TestNotEqual(TEXT("new identity -> new thumbnail in all views"), Panel->FlagThumbKey(Owner), KeyBefore);
	// Brush creation needs a rendering Slate renderer; the -nullrhi automation run has none.
	if (FApp::CanEverRender() && FSlateApplication::IsInitialized() && FSlateApplication::Get().GetRenderer())
	{
		TestNotNull(TEXT("thumbnail brush"), Panel->FlagThumb(Owner));
	}
	return true;
}

#endif
