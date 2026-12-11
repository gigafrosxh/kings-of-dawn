#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodDiplomacyRegistry.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableTextBox.h"

namespace
{
	TSharedPtr<SButton> KodDiplomacyButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}

	TSharedPtr<SEditableTextBox> KodDiplomacyInput(const TSharedRef<SWidget>& Root)
	{
		return StaticCastSharedPtr<SEditableTextBox>(KodSlateTest::FindWidget(Root, [](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SEditableTextBox");
		}));
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodDiplomacyUiTest, "KingsOfDawn.Diplomacy.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodDiplomacyUiTest::RunTest(const FString& Parameters)
{
	const auto Geo = MakeShared<FKodGeoEditor>();
	const auto Polities = MakeShared<FKodPolityRegistry>();
	const auto Diplomacy = MakeShared<FKodDiplomacyRegistry>();
	if (!TestTrue(TEXT("registries"), Geo->CreateSeed(false) && Polities->Create() && Diplomacy->Create(1936))
		|| !TestTrue(TEXT("neighbour"), Polities->Found(TEXT("Nachbarstaat"), 1, 0x2E6BC8, {}))
		|| !TestTrue(TEXT("polity"), Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {})))
	{
		return false;
	}
	const uint32 Me = Polities->GetActive();
	const FKodPolityInfo* NeighbourInfo = Polities->GetPolities().FindByPredicate([Me](const FKodPolityInfo& P) { return P.Id != Me; });
	if (!TestNotNull(TEXT("neighbour id"), NeighbourInfo))
	{
		return false;
	}
	const uint32 Neighbour = NeighbourInfo->Id;
	const auto VM = MakeShared<FKodAtlasViewModel>(2026);
	FKodAtlas Atlas;
	Atlas.LoadFile(FKodAtlas::DefaultPath());
	VM->Initialize(MoveTemp(Atlas), 1936);
	VM->SetGeoEditor(Geo);
	VM->SetPolityRegistry(Polities);
	VM->SetDiplomacyRegistry(Diplomacy);
	VM->SetMapMode(EKodAtlasMapMode::States);
	const TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);

	auto Click = [this, &Panel](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodDiplomacyButton(Panel, Label);
		if (!TestTrue(FString::Printf(TEXT("enabled button %s"), Label), Button.IsValid() && Button->IsEnabled()))
		{
			return false;
		}
		Button->SimulateClick();
		return true;
	};
	auto Has = [&Panel](const TCHAR* Label) { return KodSlateTest::HasText(Panel, Label); };

	Polities->SetTab(EKodPolityTab::Overview);
	if (!Click(TEXT("Diplomatie")))
	{
		return false;
	}
	TestTrue(TEXT("panel open from state actions"), Panel->IsDiplomacyOpen());
	TestTrue(TEXT("mockup tabs"), Has(TEXT("Beziehungen")) && Has(TEXT("Verhandlungen")) && Has(TEXT("Botschaften")));
	TestTrue(TEXT("partner picker"), Has(TEXT("Partner: Nachbarstaat")));
	TestTrue(TEXT("mockup quick actions"), Has(TEXT("Gespräch")) && Has(TEXT("Handel")) && Has(TEXT("Botschaft")) && Has(TEXT("Abkommen")));
	TArray<FText> Texts = Panel->GetDiplomacyTexts();
	if (!TestEqual(TEXT("detail rows"), Texts.Num(), 6))
	{
		return false;
	}
	TestEqual(TEXT("partner"), Texts[0].ToString(), FString(TEXT("Nachbarstaat")));
	TestEqual(TEXT("no relations"), Texts[1].ToString(), FString(TEXT("0 · Keine Beziehungen")));
	TestEqual(TEXT("no recognition"), Texts[2].ToString(), FString(TEXT("Nein / Nein")));
	TestEqual(TEXT("embargo"), Texts[3].ToString(), FString(TEXT("Embargo")));
	TestEqual(TEXT("trust"), Texts[4].ToString(), FString(TEXT("50 %")));
	TestEqual(TEXT("treaty block"), Texts[5].ToString(), FString(TEXT("Keine Beziehungen")));

	// "Gespräch" prepares relations and mutual recognition; sending binds nobody.
	if (!Click(TEXT("Gespräch")) || !Click(TEXT("Angebot senden")))
	{
		return false;
	}
	TestTrue(TEXT("negotiations tab"), Has(TEXT("Neues Angebot")));
	TestTrue(TEXT("proposal listed"), Has(TEXT("Angebot 1 · von uns · Januar 1936")) || Has(TEXT("Angebot 1 · von uns")));
	TestTrue(TEXT("terms listed"), Has(TEXT("Diplomatische Beziehungen aufnehmen")));
	TestTrue(TEXT("non-binding note"), Has(TEXT("Ein Angebot bindet niemanden, bis der Partner es annimmt. Die Annahme setzt alle Bedingungen gemeinsam um oder keine.")));
	FKodDiplomacyView View = Diplomacy->View(Me);
	const FKodDiplomacyPartner* Pair = View.FindPartner(Neighbour);
	if (!TestNotNull(TEXT("partner record"), Pair) || !TestEqual(TEXT("one proposal"), View.Proposals.Num(), 1))
	{
		return false;
	}
	TestFalse(TEXT("offer is not binding"), Pair->bRelations || Pair->bRecognizes || Pair->bRecognizedBy);
	TestTrue(TEXT("own offer can be withdrawn, not accepted"), KodDiplomacyButton(Panel, TEXT("Zurückziehen")).IsValid() && !KodDiplomacyButton(Panel, TEXT("Annehmen")).IsValid());
	const uint32 Offer = View.Proposals[0].Id;

	// #260: an offer that only asks the neighbour is shown as a demand.
	FKodDiplomacyTerm Waiver;
	Waiver.Kind = EKodTermKind::Recognize;
	Waiver.Side = EKodTermSide::Addressee;
	uint32 Demand = 0;
	TestTrue(TEXT("demand sent"), Diplomacy->Propose(Me, Neighbour, {Waiver}, 0, &Demand));
	TestTrue(TEXT("demand marked"), Diplomacy->View(Me).FindProposal(Demand) && Diplomacy->View(Me).FindProposal(Demand)->bDemand);
	TestTrue(TEXT("demand label"), Has(TEXT("Forderung 2 · von uns · Januar 1936")));
	TestTrue(TEXT("demand withdrawn"), Diplomacy->Withdraw(Me, Demand));

	// The proposer cannot accept its own offer through the registry either.
	TestFalse(TEXT("proposer cannot accept"), Diplomacy->Respond(Me, Offer, true));
	TestEqual(TEXT("authorization message"), Diplomacy->GetMessage().ToString(), FString(TEXT("Dazu ist dieser Staat nicht berechtigt.")));

	// The neighbour answers with a counter-offer that adds a trade agreement; the treaty needs mutual recognition, which the counter includes.
	FKodDiplomacyTerm Relations, WeRecognize, TheyRecognize, Trade;
	Relations.Kind = EKodTermKind::Relations;
	WeRecognize.Kind = EKodTermKind::Recognize;
	WeRecognize.Side = EKodTermSide::Proposer;
	TheyRecognize.Kind = EKodTermKind::Recognize;
	TheyRecognize.Side = EKodTermSide::Addressee;
	Trade.Kind = EKodTermKind::Trade;
	uint32 Counter = 0;
	if (!TestTrue(TEXT("counter-offer"), Diplomacy->Propose(Neighbour, Me, {Relations, WeRecognize, TheyRecognize, Trade}, Offer, &Counter)))
	{
		return false;
	}
	TestTrue(TEXT("original countered"), Has(TEXT("Gegenangebot erhalten")));
	TestTrue(TEXT("counter shown"), Offer == 1 && Has(TEXT("Gegenangebot zu Angebot 1")));
	if (!Click(TEXT("Annehmen")))
	{
		return false;
	}
	Panel->SetDiplomacyTab(0);
	Texts = Panel->GetDiplomacyTexts();
	TestEqual(TEXT("cordial after acceptance"), Texts[1].ToString(), FString(TEXT("+25 · Freundlich")));
	TestEqual(TEXT("mutual recognition"), Texts[2].ToString(), FString(TEXT("Ja / Ja")));
	TestEqual(TEXT("trade interest"), Texts[3].ToString(), FString(TEXT("Hoch")));
	TestEqual(TEXT("trust"), Texts[4].ToString(), FString(TEXT("55 %")));
	TestEqual(TEXT("treaties possible"), Texts[5].ToString(), FString(TEXT("Möglich")));
	// The factor is grouped by the active culture (1,300 / 1.300 / 1 300).
	TestTrue(TEXT("trade factor shown"), KodSlateTest::FindWidget(Panel, [](const TSharedRef<SWidget>& Widget)
	{
		if (Widget->GetType() != TEXT("STextBlock"))
		{
			return false;
		}
		const FString Text = StaticCastSharedRef<STextBlock>(Widget)->GetText().ToString();
		return Text.StartsWith(TEXT("Hoch · Faktor 1")) && Text.EndsWith(TEXT("300 ‰"));
	}).IsValid());

	// A border dispute raised by the neighbour turns into a crisis and ends the trade agreement.
	TestTrue(TEXT("dispute 1"), Diplomacy->RaiseDispute(Neighbour, Me, 7));
	TestTrue(TEXT("dispute 2"), Diplomacy->RaiseDispute(Neighbour, Me, 8));
	// #284: a second claim on the same region names the claim, not an agreement.
	TestFalse(TEXT("duplicate claim rejected"), Diplomacy->RaiseDispute(Neighbour, Me, 8));
	TestEqual(TEXT("duplicate claim text"), Diplomacy->GetMessage().ToString(), FString(TEXT("Für diese Region ist bereits ein Gebietsanspruch erhoben.")));
	Texts = Panel->GetDiplomacyTexts();
	TestTrue(TEXT("crisis status"), Texts[1].ToString().EndsWith(TEXT("Krise")));
	TestEqual(TEXT("crisis blocks treaties"), Texts[5].ToString(), FString(TEXT("Diplomatische Krise")));
	TestFalse(TEXT("trade agreement ended"), Diplomacy->View(Me).FindPartner(Neighbour)->bTradeAgreement);
	TestTrue(TEXT("claims shown"), Has(TEXT("7, 8")));

	// #266: a waiver in the draft disappears once its claim is settled elsewhere.
	Panel->SetDiplomacyTab(1);
	if (!Click(TEXT("Partner verzichtet auf Region 7")) || !Click(TEXT("Partner verzichtet auf Region 8")))
	{
		return false;
	}
	FKodDiplomacyTerm Settle;
	Settle.Kind = EKodTermKind::DropClaim;
	Settle.Side = EKodTermSide::Proposer;
	Settle.Region = 7;
	uint32 Settlement = 0;
	TestTrue(TEXT("neighbour offers to drop claim 7"), Diplomacy->Propose(Neighbour, Me, {Settle}, 0, &Settlement));
	TestTrue(TEXT("settlement accepted"), Diplomacy->Respond(Me, Settlement, true));
	TestFalse(TEXT("settled waiver gone"), KodDiplomacyButton(Panel, TEXT("Partner verzichtet auf Region 7")).IsValid());
	if (!Click(TEXT("Angebot senden")))
	{
		return false;
	}
	const FKodDiplomacyProposal Sent = Diplomacy->View(Me).Proposals.Last();
	TestTrue(TEXT("only the open waiver is sent"), Sent.Terms.Num() == 1 && Sent.Terms[0].Kind == EKodTermKind::DropClaim
		&& Sent.Terms[0].Side == EKodTermSide::Addressee && Sent.Terms[0].Region == 8);
	TestTrue(TEXT("waiver withdrawn"), Diplomacy->Withdraw(Me, Sent.Id));

	// #287: more than eight terms cannot be sent; the panel says so.
	TArray<FKodDiplomacyTerm> Extra;
	for (uint32 Region = 20; Region < 28; ++Region)
	{
		TestTrue(TEXT("extra claim"), Diplomacy->RaiseDispute(Neighbour, Me, Region));
		FKodDiplomacyTerm Drop;
		Drop.Kind = EKodTermKind::DropClaim;
		Drop.Side = EKodTermSide::Proposer;
		Drop.Region = Region;
		Extra.Add(Drop);
	}
	Panel->SetDiplomacyTab(1);
	for (const uint32 Region : {8u, 20u, 21u, 22u, 23u, 24u, 25u, 26u, 27u})
	{
		Click(*FString::Printf(TEXT("Partner verzichtet auf Region %u"), Region));
	}
	const TSharedPtr<SButton> TooMany = KodDiplomacyButton(Panel, TEXT("Angebot senden"));
	TestTrue(TEXT("nine terms cannot be sent"), TooMany.IsValid() && !TooMany->IsEnabled());
	TestTrue(TEXT("term limit shown"), Has(TEXT("Ein Angebot hat höchstens 8 Bedingungen (gewählt: 9).")));
	Click(TEXT("Partner verzichtet auf Region 27"));
	const TSharedPtr<SButton> Eight = KodDiplomacyButton(Panel, TEXT("Angebot senden"));
	TestTrue(TEXT("eight terms can be sent"), Eight.IsValid() && Eight->IsEnabled());
	uint32 Cleanup = 0;
	TestTrue(TEXT("neighbour drops the extra claims"), Diplomacy->Propose(Neighbour, Me, Extra, 0, &Cleanup) && Diplomacy->Respond(Me, Cleanup, true));
	Panel->SetDiplomacyTab(0);

	// Embassies: accreditation via the quick action, then open with an envoy.
	if (!Click(TEXT("Botschaft")))
	{
		return false;
	}
	TestTrue(TEXT("embassy terms preset"), Has(TEXT("Unsere Botschaft dort")));
	if (!Click(TEXT("Angebot senden")))
	{
		return false;
	}
	View = Diplomacy->View(Me);
	const uint32 Accreditation = View.Proposals.Last().Id;
	TestTrue(TEXT("neighbour accepts accreditation"), Diplomacy->Respond(Neighbour, Accreditation, true));
	Panel->SetDiplomacyTab(2);
	TestTrue(TEXT("embassy tab"), Has(TEXT("Bei diesem Staat")) && Has(TEXT("Bei uns")));
	const TSharedPtr<SEditableTextBox> Envoy = KodDiplomacyInput(Panel);
	if (!TestTrue(TEXT("envoy field"), Envoy.IsValid()))
	{
		return false;
	}
	Envoy->SetText(FText::FromString(TEXT("x")));
	if (!Click(TEXT("Botschaft eröffnen")))
	{
		return false;
	}
	TestTrue(TEXT("envoy validation"), Has(TEXT("Eine nichtnegative ganze Zahl als Gesandten eingeben.")));
	KodDiplomacyInput(Panel)->SetText(FText::FromString(TEXT("42")));
	if (!Click(TEXT("Botschaft eröffnen")))
	{
		return false;
	}
	TestTrue(TEXT("embassy open"), Diplomacy->View(Me).FindPartner(Neighbour)->EmbassyOut.bOpen);
	TestTrue(TEXT("envoy shown"), Has(TEXT("Seit Januar 1936 · Gesandter 42")) || Has(TEXT("Gesandter 42")));
	TestTrue(TEXT("close button"), KodDiplomacyButton(Panel, TEXT("Botschaft schließen")).IsValid());

	// #273: region IDs above the int32 range are shown unsigned.
	TestTrue(TEXT("large region claim"), Diplomacy->RaiseDispute(Neighbour, Me, 2147483648u));
	Panel->SetDiplomacyTab(0);
	TestTrue(TEXT("large region shown unsigned"), Has(TEXT("8, 2147483648")));

	// #271: the draft belongs to the active polity; switching it starts a fresh draft.
	if (!Click(TEXT("Handel")))
	{
		return false;
	}
	const TSharedPtr<SButton> SendBefore = KodDiplomacyButton(Panel, TEXT("Angebot senden"));
	TestTrue(TEXT("trade draft sendable"), SendBefore.IsValid() && SendBefore->IsEnabled());
	Polities->SetActive(Neighbour);
	Panel->SetDiplomacyTab(1);
	const TSharedPtr<SButton> SendAfter = KodDiplomacyButton(Panel, TEXT("Angebot senden"));
	TestTrue(TEXT("draft cleared for other polity"), SendAfter.IsValid() && !SendAfter->IsEnabled());
	Polities->SetActive(Me);

	// #275: "Abkommen" prepares a sendable treaty draft with the trade agreement.
	Panel->SetDiplomacyTab(0);
	if (!Click(TEXT("Abkommen")))
	{
		return false;
	}
	const TSharedPtr<SButton> SendTreaty = KodDiplomacyButton(Panel, TEXT("Angebot senden"));
	TestTrue(TEXT("treaty draft sendable"), SendTreaty.IsValid() && SendTreaty->IsEnabled());
	Panel->SetDiplomacyTab(0);

	// #274: the embassy term names the accreditation.
	FKodDiplomacyTerm Accredit;
	Accredit.Kind = EKodTermKind::Embassy;
	Accredit.Side = EKodTermSide::Proposer;
	TestEqual(TEXT("accreditation text"), FKodDiplomacyRegistry::TermText(Accredit, 1, 2).ToString(), FString(TEXT("Staat 2 akkreditiert eine Botschaft von Staat 1")));

	// Realism before 1500: no permanent embassies; the panel says when they come.
	const auto Early = MakeShared<FKodDiplomacyRegistry>();
	TestTrue(TEXT("early registry"), Early->Create(1450));
	VM->SetDiplomacyRegistry(Early);
	Panel->SetDiplomacyTab(2);
	TestTrue(TEXT("epoch note"), Has(TEXT("Ständige Botschaften: verfügbar ab 1500")));
	// #280: the quick action cannot draft accreditations before the epoch either.
	Panel->SetDiplomacyTab(0);
	const TSharedPtr<SButton> EarlyEmbassy = KodDiplomacyButton(Panel, TEXT("Botschaft"));
	TestTrue(TEXT("embassy quick action locked before 1500"), EarlyEmbassy.IsValid() && !EarlyEmbassy->IsEnabled());
	TestTrue(TEXT("trade quick action still available"), Click(TEXT("Handel")));

	Panel->SetDiplomacyOpen(false);
	TestFalse(TEXT("panel closed"), Panel->IsDiplomacyOpen());
	return true;
}

#endif
