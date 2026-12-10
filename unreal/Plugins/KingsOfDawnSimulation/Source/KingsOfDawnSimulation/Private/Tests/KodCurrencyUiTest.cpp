#include "KodAtlas.h"
#include "KodAtlasViewModel.h"
#include "KodCurrencyRegistry.h"
#include "KodGeoEditor.h"
#include "KodMarketRegistry.h"
#include "KodPolityRegistry.h"
#include "Misc/AutomationTest.h"
#include "SKodAtlasPanel.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "KodSlateTestUtils.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableTextBox.h"

namespace
{
	TSharedPtr<SButton> KodCurrencyButton(const TSharedRef<SWidget>& Root, const FString& Label)
	{
		return StaticCastSharedPtr<SButton>(KodSlateTest::FindWidget(Root, [&Label](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SButton") && KodSlateTest::HasText(Widget, Label);
		}));
	}

	TSharedPtr<SEditableTextBox> KodCurrencyInput(const TSharedRef<SWidget>& Root, int32 Index = 0)
	{
		return StaticCastSharedPtr<SEditableTextBox>(KodSlateTest::FindWidget(Root, [&Index](const TSharedRef<SWidget>& Widget)
		{
			return Widget->GetType() == TEXT("SEditableTextBox") && Index-- == 0;
		}));
	}
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FKodCurrencyUiTest, "KingsOfDawn.Currency.EditorUi",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FKodCurrencyUiTest::RunTest(const FString& Parameters)
{
	const auto Geo = MakeShared<FKodGeoEditor>();
	const auto Polities = MakeShared<FKodPolityRegistry>();
	const auto Currencies = MakeShared<FKodCurrencyRegistry>();
	if (!TestTrue(TEXT("registries"), Geo->CreateSeed(false) && Polities->Create() && Currencies->Create(1936))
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
	VM->SetCurrencyRegistry(Currencies);
	VM->SetMapMode(EKodAtlasMapMode::States);
	const TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(VM);

	auto Click = [this, &Panel](const TCHAR* Label)
	{
		const TSharedPtr<SButton> Button = KodCurrencyButton(Panel, Label);
		if (!TestTrue(FString::Printf(TEXT("enabled button %s"), Label), Button.IsValid() && Button->IsEnabled()))
		{
			return false;
		}
		Button->SimulateClick();
		return true;
	};
	auto Enter = [this, &Panel](const TCHAR* Value, int32 Index = 0)
	{
		const TSharedPtr<SEditableTextBox> Input = KodCurrencyInput(Panel, Index);
		if (!TestTrue(TEXT("editable field"), Input.IsValid()))
		{
			return false;
		}
		Input->SetText(FText::FromString(Value));
		return true;
	};
	auto Has = [&Panel](const TCHAR* Label) { return KodSlateTest::HasText(Panel, Label); };

	Polities->SetTab(EKodPolityTab::Overview);
	if (!Click(TEXT("Währung")))
	{
		return false;
	}
	TestTrue(TEXT("panel open from state actions"), Panel->IsCurrencyOpen());
	TestTrue(TEXT("empty state"), Has(TEXT("Keine eigene Währung")));
	if (!Enter(TEXT("IK")) || !Enter(TEXT("Eisenkrone"), 1) || !Click(TEXT("Währung erstellen")))
	{
		return false;
	}
	TestTrue(TEXT("invalid currency code localized"), Has(TEXT("Der Währungscode muss aus drei Buchstaben von A bis Z bestehen.")));
	if (!Enter(TEXT("IKR")) || !Enter(TEXT("Eisenkrone"), 1) || !Click(TEXT("Währung erstellen")))
	{
		return false;
	}
	TestEqual(TEXT("currency adopted"), Currencies->View(State).Code, FString(TEXT("IKR")));
	TestTrue(TEXT("bank panel title"), Has(TEXT("Währung & Zentralbank")));
	TestTrue(TEXT("code displayed"), Has(TEXT("IKR")));
	TestTrue(TEXT("initial quote"), Has(TEXT("1,00 Referenzeinheiten")));
	TestTrue(TEXT("money supply"), Has(TEXT("0,00 IKR")));
	TestTrue(TEXT("no reserves"), Has(TEXT("Keine Reserven")));
	TestTrue(TEXT("no payments yet"), Has(TEXT("Noch kein Monat abgerechnet.")));
	const TSharedPtr<SButton> LockedQuote = KodCurrencyButton(Panel, TEXT("Kurs setzen"));
	TestTrue(TEXT("realism quote button disabled"), LockedQuote.IsValid() && !LockedQuote->IsEnabled());
	TestTrue(TEXT("realism reason"), Has(TEXT("Im Realismus berechnet die Simulation den Kurs.")));
	TestFalse(TEXT("Rust rejects manual quote in realism"), Currencies->SetQuote(TEXT("IKR"), TEXT("1.24")));
	Panel->SetCurrencyOpen(true);
	TestFalse(TEXT("Rust provides a rejection message"), Currencies->GetMessage().IsEmpty());
	TestTrue(TEXT("Rust rejection shown"), KodSlateTest::HasText(Panel, Currencies->GetMessage().ToString()));

	if (!Click(TEXT("Leitzins ändern")) || !Enter(TEXT("2,75")) || !Click(TEXT("Leitzins übernehmen")))
	{
		return false;
	}
	TestEqual(TEXT("policy rate persisted"), Currencies->View(State).PolicyRateBp, static_cast<uint16>(275));
	TestTrue(TEXT("German rate"), Has(TEXT("2,75 %")));
	if (!Click(TEXT("Regime wählen")))
	{
		return false;
	}
	TestTrue(TEXT("1936 gold standard offered"), KodCurrencyButton(Panel, TEXT("Goldstandard")).IsValid());
	TestFalse(TEXT("1936 peg excluded"), KodCurrencyButton(Panel, TEXT("Fester Kurs")).IsValid());
	if (!Click(TEXT("Metallgeld")))
	{
		return false;
	}
	TestFalse(TEXT("realism metal parity cannot be edited"), KodCurrencyInput(Panel).IsValid());
	if (!Click(TEXT("Mit Silber übernehmen")))
	{
		return false;
	}
	const FKodCurrencyView Metal = Currencies->View(State);
	TestTrue(TEXT("silver regime and derived parity without reserves"), Metal.Policy.Regime == EKodCurrencyRegime::Metal
		&& Metal.Policy.Metal == EKodCurrencyReserve::Silver && Metal.Policy.Value == 1
		&& Metal.Reserves.IsEmpty() && Metal.Quote == 1.0);
	if (!Click(TEXT("Goldstandard")))
	{
		return false;
	}
	TestFalse(TEXT("realism gold parity cannot be edited"), KodCurrencyInput(Panel).IsValid());
	if (!Click(TEXT("Regime übernehmen")))
	{
		return false;
	}
	const FKodCurrencyView Gold = Currencies->View(State);
	TestTrue(TEXT("gold standard and derived parity without reserves"), Gold.Policy.Regime == EKodCurrencyRegime::GoldStandard
		&& Gold.Policy.Value == 1 && Gold.Reserves.IsEmpty() && Gold.Quote == 1.0);
	TestTrue(TEXT("derived parity displayed"), Has(TEXT("Währungseinheiten je Reserveeinheit")));
	if (!Click(TEXT("Reserven")) || !Enter(TEXT("1.25,50")) || !Click(TEXT("Gold setzen")))
	{
		return false;
	}
	TestTrue(TEXT("malformed grouping leaves reserves unchanged"), Currencies->View(State).Reserves.IsEmpty());
	if (!Enter(TEXT("1.250,50")) || !Click(TEXT("Gold setzen")))
	{
		return false;
	}
	const FKodCurrencyView Funded = Currencies->View(State);
	TestTrue(TEXT("German grouped reserve stored exactly"), Funded.Reserves.Num() == 1 && Funded.Reserves[0].Amount == 125050);
	TestTrue(TEXT("German reserve amount"), Has(TEXT("1.250,50 Referenzeinheiten")));
	if (!Click(TEXT("Monat abrechnen")))
	{
		return false;
	}
	const FKodCurrencyView Closed = Currencies->View(State);
	TestEqual(TEXT("open month"), Closed.Month, 2);
	TestTrue(TEXT("balanced January payments"), Closed.Payments.IsSet() && Closed.Payments->Month == 1 && Closed.Payments->Total == 0);
	TestTrue(TEXT("payments section"), Has(TEXT("Zahlungsbilanz")));
	TestTrue(TEXT("payments data"), Has(TEXT("Handelsbilanz")) && Has(TEXT("Reserveänderung")));
	TestTrue(TEXT("barter available in realism snapshot"), Closed.bBarterAvailable);
	if (!Click(TEXT("Zur Tauschwirtschaft wechseln")))
	{
		return false;
	}
	TestEqual(TEXT("currency retained before confirmation"), Currencies->View(State).Code, FString(TEXT("IKR")));
	if (!Click(TEXT("Tauschwirtschaft übernehmen")))
	{
		return false;
	}
	const FKodCurrencyView Barter = Currencies->View(State);
	TestTrue(TEXT("barter recorded for polity"), Barter.Error.IsEmpty() && Barter.bHasPolity && Barter.Code.IsEmpty());
	TestTrue(TEXT("barter start panel displayed"), Has(TEXT("Dieser Staat nutzt Tauschwirtschaft.")));
	TestTrue(TEXT("previous payments displayed in barter"), Has(TEXT("Zahlungsbilanz"))
		&& Has(TEXT("Handelsbilanz")) && Has(TEXT("Reserveänderung")));
	if (!Click(TEXT("Monat abrechnen")))
	{
		return false;
	}
	const FKodCurrencyView BarterClosed = Currencies->View(State);
	TestEqual(TEXT("month advanced in barter"), BarterClosed.Month, 3);
	TestTrue(TEXT("barter remains active after closing month"), BarterClosed.Error.IsEmpty()
		&& BarterClosed.bHasPolity && BarterClosed.Code.IsEmpty());
	TestTrue(TEXT("barter has no new payments"), !BarterClosed.Payments.IsSet()
		&& Has(TEXT("Keine Zahlungsbilanz vorhanden.")) && !Has(TEXT("Handelsbilanz")));
	if (!Click(TEXT("IKR übernehmen")))
	{
		return false;
	}
	const FKodCurrencyView Readopted = Currencies->View(State);
	TestEqual(TEXT("previous currency readopted"), Readopted.Code, FString(TEXT("IKR")));
	TestTrue(TEXT("previous bank and reserves retained"), Readopted.Policy.Regime == EKodCurrencyRegime::GoldStandard
		&& Readopted.Reserves.Num() == 1 && Readopted.Reserves[0].Amount == 125050);
	TestFalse(TEXT("readoption action hidden after success"), KodCurrencyButton(Panel, TEXT("IKR übernehmen")).IsValid());

	const auto Sandbox = MakeShared<FKodCurrencyRegistry>();
	const auto Markets = MakeShared<FKodMarketRegistry>();
	if (!TestTrue(TEXT("registered commodity"), Markets->Create()
		&& Markets->AddCommodity(42, TEXT("Salz"), 0, TEXT("t"), 25, 1)))
	{
		return false;
	}
	VM->SetMarketRegistry(Markets);
	if (!TestTrue(TEXT("sandbox"), Sandbox->Create(1500, true)
		&& Sandbox->CreateCurrency(State, TEXT("IKR"), TEXT("Eisenkrone"))
		&& Sandbox->CreateCurrency(State + 1, TEXT("SLR"), TEXT("Silberlorbeer"))
		&& Sandbox->SetReserve(TEXT("IKR"), EKodCurrencyReserve::ForeignExchange, TEXT("SLR"), 100)))
	{
		return false;
	}
	VM->SetCurrencyRegistry(Sandbox);
	Panel->SetCurrencyOpen(true);
	if (!Click(TEXT("Kurs setzen")) || !Enter(TEXT("1,24")) || !Click(TEXT("Kurs übernehmen")))
	{
		return false;
	}
	TestTrue(TEXT("sandbox quote persisted"), FMath::IsNearlyEqual(Sandbox->View(State).Quote, 1.24));
	TestTrue(TEXT("German quote"), Has(TEXT("1,24 Referenzeinheiten")));
	auto CheckSandboxQuoteLocked = [this, &Panel, &Has](const TCHAR* Regime)
	{
		const TSharedPtr<SButton> Button = KodCurrencyButton(Panel, TEXT("Kurs setzen"));
		TestTrue(FString::Printf(TEXT("sandbox quote disabled for %s"), Regime), Button.IsValid() && !Button->IsEnabled());
		TestTrue(TEXT("sandbox parity reason"), Has(TEXT("Das Währungsregime legt den Kurs über seine Parität fest.")));
	};
	if (!Click(TEXT("Regime wählen")) || !Click(TEXT("Metallgeld")) || !Enter(TEXT("2")) || !Click(TEXT("Mit Gold übernehmen")))
	{
		return false;
	}
	TestEqual(TEXT("sandbox manual parity applied"), Sandbox->View(State).Policy.Value, 2u);
	CheckSandboxQuoteLocked(TEXT("Metallgeld"));
	if (!Click(TEXT("Goldstandard")) || !Click(TEXT("Regime übernehmen")))
	{
		return false;
	}
	CheckSandboxQuoteLocked(TEXT("Goldstandard"));
	if (!Click(TEXT("Fester Kurs")) || !Enter(TEXT("SLR")) || !Click(TEXT("Regime übernehmen")))
	{
		return false;
	}
	CheckSandboxQuoteLocked(TEXT("Fester Kurs"));
	if (!Click(TEXT("Warengeld")) || !Enter(TEXT("42")) || !Click(TEXT("Regime übernehmen")))
	{
		return false;
	}
	const FKodCurrencyPolicy Commodity = Sandbox->View(State).Policy;
	TestTrue(TEXT("registered commodity accepted"), Commodity.Regime == EKodCurrencyRegime::Commodity && Commodity.Value == 42);
	if (!Enter(TEXT("43")) || !Click(TEXT("Regime übernehmen")))
	{
		return false;
	}
	TestTrue(TEXT("unknown commodity rejected in German"),
		Has(TEXT("Diese Warennummer steht nicht im Warenkatalog. Öffne bei Bedarf zuerst die Märkte.")));
	const FKodCurrencyPolicy AfterRejection = Sandbox->View(State).Policy;
	TestTrue(TEXT("registered commodity retained"), AfterRejection.Regime == EKodCurrencyRegime::Commodity && AfterRejection.Value == 42);
	Panel->SetCurrencyOpen(false);
	TestFalse(TEXT("panel closed"), Panel->IsCurrencyOpen());
	return true;
}

#endif
