#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodNetworkRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableTextBox.h"

namespace
{
	TSharedPtr<SButton> KodNetworkButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}

	TSharedPtr<SEditableTextBox> KodNetworkInput(const TSharedRef<SWidget>& Root, int32 Index)
	{
		return StaticCastSharedPtr<SEditableTextBox>(KodSlateTest::FindWidget(Root, [&Index](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SEditableTextBox") && Index-- == 0;
		}));
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodNetworkUiTest, "KingsOfDawn.Network.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodNetworkUiTest::RunTest(const FString& Parameters)
{
	const auto Geo = MakeShared<FKodGeoEditor>();
	const auto Polities = MakeShared<FKodPolityRegistry>();
	const auto Networks = MakeShared<FKodNetworkRegistry>();
	if (!TestTrue(TEXT("registries"), Geo->CreateSeed(false) && Polities->Create() && Networks->Create(1936))
		|| !TestTrue(TEXT("polity"), Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {})))
	{
		return false;
	}
	const uint32 State = Polities->GetActive();
	const auto VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetNetworkRegistry(Networks);
	VM->SetMapMode(EKodAtlasMapMode::States);
	const TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);

	auto Click = [this, &Panel](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodNetworkButton(Panel, Label);
		if (!TestTrue(FString::Printf(TEXT("enabled button %s"), Label), Button.IsValid() && Button->IsEnabled()))
		{
			return false;
		}
		Button->SimulateClick();
		return true;
	};
	// Field 0 is the capacity, field 1 the name of a new node.
	auto Enter = [this, &Panel](const TCHAR* Value, int32 Index)
	{
		const TSharedPtr<SEditableTextBox> Input = KodNetworkInput(Panel, Index);
		if (!TestTrue(TEXT("editable field"), Input.IsValid()))
		{
			return false;
		}
		Input->SetText(FText::FromString(Value));
		return true;
	};
	auto Has = [&Panel](const TCHAR* Label) { return KodSlateTest::HasText(Panel, Label); };

	Polities->SetTab(EKodPolityTab::Overview);
	if (!Click(TEXT("Infrastruktur")))
	{
		return false;
	}
	TestTrue(TEXT("panel open from state actions"), Panel->IsNetworkOpen());
	TestTrue(TEXT("mockup tabs"), Has(TEXT("Verkehr")) && Has(TEXT("Energie")) && Has(TEXT("Versorgung")));
	TestTrue(TEXT("empty state"), Has(TEXT("Dieser Staat hat noch keine Netzknoten. Übernimm seine Siedlungen oder lege einen Knoten an.")));
	TestTrue(TEXT("no connections"), Has(TEXT("Keine Verbindungen in diesem Netz.")));

	// Rust rejects an empty node name; the panel shows the German reason.
	if (!Enter(TEXT(""), 1) || !Click(TEXT("Knoten anlegen")))
	{
		return false;
	}
	TestTrue(TEXT("rejection localized"), Has(TEXT("Der Name darf nicht leer und höchstens 120 Zeichen lang sein.")));
	if (!Enter(TEXT("Nordkreuz"), 1) || !Click(TEXT("Knoten anlegen")) || !Enter(TEXT("Südkreuz"), 1) || !Click(TEXT("Knoten anlegen")))
	{
		return false;
	}
	FKodNetworkView View = Networks->View(State);
	if (!TestEqual(TEXT("two nodes"), View.Nodes.Num(), 2))
	{
		return false;
	}

	// Invalid capacity is caught in the panel; a valid one builds a road.
	if (!Enter(TEXT("abc"), 0) || !Click(TEXT("Netz ausbauen")))
	{
		return false;
	}
	TestTrue(TEXT("capacity validation"), Has(TEXT("Eine positive ganze Zahl als Kapazität eingeben.")));
	if (!Enter(TEXT("100"), 0) || !Click(TEXT("Netz ausbauen")))
	{
		return false;
	}
	View = Networks->View(State);
	if (!TestEqual(TEXT("one edge"), View.Edges.Num(), 1))
	{
		return false;
	}
	TestTrue(TEXT("road with capacity 100"), View.Edges[0].Kind == EKodNetworkEdge::Road && View.Edges[0].Capacity == 100);
	TestTrue(TEXT("build cost charged"), View.Spending > 0);

	// Demand above capacity: flow is capped and the road becomes the bottleneck.
	if (!Enter(TEXT("150"), 0) || !Click(TEXT("Transportbedarf festlegen")))
	{
		return false;
	}
	View = Networks->View(State);
	TestTrue(TEXT("flow does not exceed capacity"), View.Edges[0].Flow == 100 && View.Demands.Num() == 1 && View.Demands[0].Served == 100);
	TestTrue(TEXT("bottleneck flagged"), View.Edges[0].bBottleneck);
	const TArray<FText> Texts = Panel->GetNetworkTexts();
	TestTrue(TEXT("bottleneck shown"), Texts.Num() == 5 && Texts[2].ToString() == TEXT("Südkreuz–Nordkreuz"));

	// Interruption changes reachability.
	const uint32 From = View.Edges[0].From, To = View.Edges[0].To;
	TestTrue(TEXT("reachable while open"), Networks->Reachable(From, EKodNetworkLayer::Transport).Contains(To));
	if (!Click(TEXT("Sperren")))
	{
		return false;
	}
	TestTrue(TEXT("closed state shown with its values"), Has(TEXT("0 / 0 · Zustand 100 % · gesperrt")));
	TestFalse(TEXT("unreachable while closed"), Networks->Reachable(From, EKodNetworkLayer::Transport).Contains(To));
	if (!Click(TEXT("Freigeben")))
	{
		return false;
	}
	TestTrue(TEXT("reachable again"), Networks->Reachable(From, EKodNetworkLayer::Transport).Contains(To));

	// Month end charges maintenance and advances the period.
	const int64 Before = Networks->View(State).Spending;
	if (!Click(TEXT("Monat abschließen")))
	{
		return false;
	}
	View = Networks->View(State);
	TestTrue(TEXT("February and maintenance charged"), View.Month == 2 && View.Spending > Before);

	// Cross-border road: maintenance shows only for the start node's state (#243).
	uint32 Foreign = 0, Border = 0;
	if (!TestTrue(TEXT("second state"), Polities->Found(TEXT("Zweiter Prüfstaat"), 1, 0x126633, {}))
		|| !TestTrue(TEXT("foreign node"), Networks->AddNode(EKodNetworkNode::Junction, Polities->GetActive(), 0, TEXT("Grenzort"), &Foreign))
		|| !TestTrue(TEXT("cross-border road"), Networks->Build(EKodNetworkEdge::Road, From, Foreign, 100, &Border)))
	{
		return false;
	}
	const TArray<FText> PartnerTexts = Panel->GetNetworkTexts();
	TestTrue(TEXT("no maintenance shown for the target state"), PartnerTexts.Num() == 5 && PartnerTexts[3].ToString() == TEXT("0"));
	Polities->SetActive(State);
	const TArray<FText> OwnTexts = Panel->GetNetworkTexts();
	int64 OwnMaintenance = 0;
	for (const FKodNetworkEdgeInfo& E : Networks->View(State).Edges)
	{
		OwnMaintenance += E.bMaintained ? E.MaintenanceCost : 0;
	}
	TestTrue(TEXT("start state shows both roads"), OwnMaintenance > 0 && OwnTexts.Num() == 5
		&& OwnTexts[3].ToString() == FText::AsNumber(OwnMaintenance).ToString());

	// Technology: a registry in 1850 offers no power lines or plants.
	const auto Early = MakeShared<FKodNetworkRegistry>();
	if (!TestTrue(TEXT("early registry"), Early->Create(1850)))
	{
		return false;
	}
	VM->SetNetworkRegistry(Early);
	Panel->SetNetworkOpen(true);
	if (!Click(TEXT("Energie")))
	{
		return false;
	}
	const TSharedPtr<SButton> PowerLine = KodNetworkButton(Panel, TEXT("Stromleitung"));
	TestTrue(TEXT("power line disabled in 1850"), PowerLine.IsValid() && !PowerLine->IsEnabled());
	TestTrue(TEXT("availability from Rust"), Has(TEXT("Stromleitung: verfügbar ab 1882")) && Has(TEXT("Kraftwerk: verfügbar ab 1882")));
	TestFalse(TEXT("Rust rejects a plant in 1850"), Early->AddNode(EKodNetworkNode::PowerPlant, State, 0, TEXT("Kraftwerk")));

	// -KodNetworkSandbox registry: all kinds in 1850 (#255); names up to 120 characters (#254).
	const auto Sandbox = MakeShared<FKodNetworkRegistry>();
	uint32 Plant = 0, Town = 0;
	TestTrue(TEXT("sandbox power line in 1850 with a 120-character node name"), Sandbox->Create(1850, true)
		&& Sandbox->AddNode(EKodNetworkNode::PowerPlant, State, 0, TEXT("Kraftwerk"), &Plant)
		&& Sandbox->AddNode(EKodNetworkNode::Junction, State, 0, FString::ChrN(120, TEXT('N')), &Town)
		&& Sandbox->Build(EKodNetworkEdge::PowerLine, Plant, Town, 100));
	TestFalse(TEXT("121-character node name rejected"), Sandbox->AddNode(EKodNetworkNode::Junction, State, 0, FString::ChrN(121, TEXT('N'))));

	Panel->SetNetworkOpen(false);
	TestFalse(TEXT("panel closed"), Panel->IsNetworkOpen());
	return true;
}

#endif
