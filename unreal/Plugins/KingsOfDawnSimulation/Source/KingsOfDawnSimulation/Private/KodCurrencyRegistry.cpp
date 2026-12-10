#include "KodCurrencyRegistry.h"

#include "Dom/JsonObject.h"
#include "KodMarketRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodCurrency"

namespace
{
	FText CurrencyError()
	{
		switch (kod_currency_last_error_reason())
		{
		case KOD_CURRENCY_ERROR_REASON_CURRENCY_CODE: return LOCTEXT("BadCode", "Der Währungscode muss aus drei Buchstaben von A bis Z bestehen.");
		case KOD_CURRENCY_ERROR_REASON_CURRENCY_DEFINITION: return LOCTEXT("BadDefinition", "Name, Stückelung oder Notenentwurf sind ungültig.");
		case KOD_CURRENCY_ERROR_REASON_CURRENCY_EXISTS: return LOCTEXT("CodeTaken", "Dieser Währungscode ist bereits vergeben.");
		case KOD_CURRENCY_ERROR_REASON_UNKNOWN_TARGET: return LOCTEXT("UnknownTarget", "Die angegebene Währung oder der Staat wurde nicht gefunden.");
		case KOD_CURRENCY_ERROR_REASON_POLICY_RATE: return LOCTEXT("BadPolicyRate", "Der Leitzins liegt außerhalb des zulässigen Bereichs.");
		case KOD_CURRENCY_ERROR_REASON_RATE: return LOCTEXT("BadRate", "Der eingegebene Kurs ist ungültig oder liegt außerhalb des zulässigen Bereichs.");
		case KOD_CURRENCY_ERROR_REASON_UNAUTHORIZED: return LOCTEXT("Unauthorized", "Diese Aktion ist im aktuellen Spielmodus gesperrt.");
		case KOD_CURRENCY_ERROR_REASON_REGIME_PARITY: return LOCTEXT("RegimeParity", "Das Währungsregime legt den Kurs über seine Parität fest.");
		case KOD_CURRENCY_ERROR_REASON_REGIME_UNAVAILABLE: return LOCTEXT("RegimeUnavailable", "Dieses Währungsregime ist in der aktuellen Epoche nicht verfügbar.");
		case KOD_CURRENCY_ERROR_REASON_METAL_PARITY: return LOCTEXT("BadMetalParity", "Das Reservemetall oder seine Parität ist ungültig.");
		case KOD_CURRENCY_ERROR_REASON_COMMODITY_ID: return LOCTEXT("BadCommodity", "Diese Warennummer steht nicht im Warenkatalog. Öffne bei Bedarf zuerst die Märkte.");
		case KOD_CURRENCY_ERROR_REASON_PEG_POLICY: return LOCTEXT("BadPeg", "Ankerwährung oder Ankerparität sind ungültig.");
		case KOD_CURRENCY_ERROR_REASON_PEG_RESERVES: return LOCTEXT("PegReserves", "Ein fester Kurs erfordert Devisenreserven in der Ankerwährung.");
		case KOD_CURRENCY_ERROR_REASON_RESERVE_AMOUNT: return LOCTEXT("BadReserveAmount", "Der Reservebetrag liegt außerhalb des zulässigen Bereichs.");
		case KOD_CURRENCY_ERROR_REASON_RESERVE_CURRENCY: return LOCTEXT("BadReserveCurrency", "Devisenreserven müssen in einer Fremdwährung geführt werden.");
		case KOD_CURRENCY_ERROR_REASON_OPEN_PERIOD: return LOCTEXT("WrongPeriod", "Nur die aktuell offene Periode kann abgerechnet werden.");
		case KOD_CURRENCY_ERROR_REASON_MONETARY_LIMIT: return LOCTEXT("MonetaryLimit", "Die Aktion überschreitet eine Geldmengengrenze.");
		case KOD_CURRENCY_ERROR_REASON_SHARED_CURRENCY: return LOCTEXT("SharedCurrency", "Diese Änderung erfordert eine Währungsreform oder eine Währungsunion.");
		case KOD_CURRENCY_ERROR_REASON_ACCOUNT_BALANCE: return LOCTEXT("AccountBalance", "Die Aktion würde einen Kontostand außerhalb des zulässigen Bereichs bringen.");
		case KOD_CURRENCY_ERROR_REASON_SUCCESSOR_IN_USE: return LOCTEXT("SuccessorInUse", "Die Nachfolgewährung wird bereits verwendet.");
		default:
			return LOCTEXT("Rejected", "Die Währungsaktion ist fehlgeschlagen.");
		}
	}

	FText CurrencyQuoteReason(const FString& Reason)
	{
		if (Reason == TEXT("realism"))
		{
			return LOCTEXT("QuoteRealism", "Im Realismus berechnet die Simulation den Kurs.");
		}
		if (Reason == TEXT("regime_parity"))
		{
			return LOCTEXT("QuoteParity", "Das Währungsregime legt den Kurs über seine Parität fest.");
		}
		return LOCTEXT("QuoteUnavailable", "Der Kurs kann derzeit nicht manuell gesetzt werden.");
	}

	struct FCurrencyUtf8
	{
		explicit FCurrencyUtf8(const FString& Value) : Conversion(*Value) {}
		const uint8* Data() const { return reinterpret_cast<const uint8*>(Conversion.Get()); }
		size_t Num() const { return static_cast<size_t>(Conversion.Length()); }
		FTCHARToUTF8 Conversion;
	};

	TSharedPtr<FJsonObject> CurrencyObject(const FJsonObject& Object, const TCHAR* Key)
	{
		const TSharedPtr<FJsonObject>* Value = nullptr;
		return Object.TryGetObjectField(Key, Value) && Value ? *Value : nullptr;
	}

	FString CurrencyString(const FJsonObject& Object, const TCHAR* Key)
	{
		FString Value;
		Object.TryGetStringField(Key, Value);
		return Value;
	}

	bool ReadCurrencyInteger(const FJsonObject& Object, const TCHAR* Key, int64& Output)
	{
		double Value = 0;
		if (!Object.TryGetNumberField(Key, Value) || !FMath::IsFinite(Value)
			|| Value < static_cast<double>(MIN_int64) || Value >= static_cast<double>(MAX_int64))
		{
			return false;
		}
		const int64 Integer = static_cast<int64>(Value);
		if (Value != static_cast<double>(Integer))
		{
			return false;
		}
		Output = Integer;
		return true;
	}

	int64 CurrencyInteger(const FJsonObject& Object, const TCHAR* Key)
	{
		int64 Value = 0;
		ReadCurrencyInteger(Object, Key, Value);
		return Value;
	}

	bool CurrencyPeriod(const FJsonObject& Object, int32& Year, int32& Month)
	{
		const TArray<TSharedPtr<FJsonValue>>* Period = nullptr;
		if (!Object.TryGetArrayField(TEXT("period"), Period) || Period->Num() != 2)
		{
			return false;
		}
		Year = static_cast<int32>((*Period)[0]->AsNumber());
		Month = static_cast<int32>((*Period)[1]->AsNumber());
		return Month >= 1 && Month <= 12;
	}

	EKodCurrencyReserve CurrencyAsset(const FJsonObject& Asset)
	{
		const FString Kind = CurrencyString(Asset, TEXT("kind"));
		if (Kind == TEXT("foreign_exchange"))
		{
			return EKodCurrencyReserve::ForeignExchange;
		}
		return Kind == TEXT("silver") ? EKodCurrencyReserve::Silver : EKodCurrencyReserve::Gold;
	}

	FKodCurrencyPolicy CurrencyPolicy(const FJsonObject& Object)
	{
		FKodCurrencyPolicy Out;
		const FString Kind = CurrencyString(Object, TEXT("kind"));
		const TCHAR* Kinds[] = {TEXT("metal"), TEXT("gold_standard"), TEXT("commodity"), TEXT("flexible"),
			TEXT("peg"), TEXT("union"), TEXT("barter")};
		for (uint8 Index = 0; Index < UE_ARRAY_COUNT(Kinds); ++Index)
		{
			if (Kind == Kinds[Index])
			{
				Out.Regime = static_cast<EKodCurrencyRegime>(Index);
				break;
			}
		}
		Out.Value = static_cast<uint32>(CurrencyInteger(Object,
			Out.Regime == EKodCurrencyRegime::Commodity ? TEXT("commodity") : TEXT("units_per_reserve")));
		if (const TSharedPtr<FJsonObject> Asset = CurrencyObject(Object, TEXT("asset")))
		{
			Out.Metal = CurrencyAsset(*Asset);
		}
		Out.Anchor = CurrencyString(Object, TEXT("anchor"));
		if (double Rate = 0; Object.TryGetNumberField(TEXT("anchor_per_unit"), Rate))
		{
			Out.AnchorRate = FString::Printf(TEXT("%.9f"), Rate);
		}
		return Out;
	}

	const FJsonObject* CurrencyFind(const FJsonObject& Root, const TCHAR* Array, const TCHAR* Key, const FString& Code)
	{
		const TArray<TSharedPtr<FJsonValue>>* Values = nullptr;
		if (Root.TryGetArrayField(Array, Values))
		{
			for (const TSharedPtr<FJsonValue>& Value : *Values)
			{
				const TSharedPtr<FJsonObject> Entry = Value->AsObject();
				if (Entry && CurrencyString(*Entry, Key) == Code)
				{
					return Entry.Get();
				}
			}
		}
		return nullptr;
	}
}

FKodCurrencyRegistry::~FKodCurrencyRegistry()
{
	kod_currency_destroy(Handle);
}

bool FKodCurrencyRegistry::Create(int32 Year, bool bSandbox)
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_currency_create(KOD_ABI_VERSION, bSandbox ? 1 : 0, Year, 1, &Handle)), 0);
}

FKodCurrencyView FKodCurrencyRegistry::View(uint32 Polity) const
{
	FKodCurrencyView Out;
	size_t Length = 0;
	if (!Handle)
	{
		Out.Error = LOCTEXT("Unavailable", "Das Währungsmodul ist nicht verfügbar.");
		return Out;
	}
	if (kod_currency_view_json(Handle, Polity, nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL)
	{
		Out.Error = CurrencyError();
		return Out;
	}
	if (Length == 0 || Length > static_cast<size_t>(MAX_int32))
	{
		Out.Error = LOCTEXT("InvalidViewLength", "Ungültige Größe der Währungsansicht.");
		return Out;
	}
	TArray<uint8> Bytes;
	Bytes.SetNumUninitialized(static_cast<int32>(Length));
	if (kod_currency_view_json(Handle, Polity, Bytes.GetData(), Length, &Length) != KOD_STATUS_OK)
	{
		Out.Error = CurrencyError();
		return Out;
	}
	const FUTF8ToTCHAR Converted(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), static_cast<int32>(Length));
	const FString Json(Converted.Length(), Converted.Get());
	TSharedPtr<FJsonObject> Root;
	const TArray<TSharedPtr<FJsonValue>>* Regimes = nullptr;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root
		|| !CurrencyPeriod(*Root, Out.Year, Out.Month)
		|| !Root->TryGetArrayField(TEXT("available_bank_regimes"), Regimes))
	{
		Out.Error = LOCTEXT("InvalidView", "Die Währungsansicht konnte nicht gelesen werden.");
		return Out;
	}
	for (const TSharedPtr<FJsonValue>& Regime : *Regimes)
	{
		const double Tag = Regime->AsNumber();
		if (Tag >= 0 && Tag <= static_cast<uint8>(EKodCurrencyRegime::Peg))
		{
			Out.AvailableRegimes.Add(static_cast<EKodCurrencyRegime>(Tag));
		}
	}
	Out.bSandbox = CurrencyInteger(*Root, TEXT("mode")) == 1;
	Root->TryGetBoolField(TEXT("barter_available"), Out.bBarterAvailable);
	if (const TSharedPtr<FJsonObject> Selected = CurrencyObject(*Root, TEXT("selected")))
	{
		Out.bHasPolity = true;
		Out.Code = CurrencyString(*Selected, TEXT("currency"));
		Out.Balance = CurrencyInteger(*Selected, TEXT("balance"));
	}
	if (const TSharedPtr<FJsonObject> Payments = CurrencyObject(*Root, TEXT("payments")))
	{
		FKodCurrencyPayments Row;
		Row.Currency = CurrencyString(*Payments, TEXT("currency"));
		if (!CurrencyPeriod(*Payments, Row.Year, Row.Month) || Row.Currency.IsEmpty()
			|| !ReadCurrencyInteger(*Payments, TEXT("trade_balance"), Row.Trade)
			|| !ReadCurrencyInteger(*Payments, TEXT("reported_capital"), Row.ReportedCapital)
			|| !ReadCurrencyInteger(*Payments, TEXT("settlement_capital"), Row.SettlementCapital)
			|| !ReadCurrencyInteger(*Payments, TEXT("capital_account"), Row.CapitalAccount)
			|| !ReadCurrencyInteger(*Payments, TEXT("reserve_change"), Row.ReserveChange)
			|| !ReadCurrencyInteger(*Payments, TEXT("total"), Row.Total))
		{
			Out.Error = LOCTEXT("InvalidPayments", "Die Zahlungsbilanz ist unvollständig.");
			return Out;
		}
		Out.Payments = MoveTemp(Row);
	}
	const TArray<TSharedPtr<FJsonValue>>* Currencies = nullptr;
	if (Root->TryGetArrayField(TEXT("currencies"), Currencies))
	{
		for (const TSharedPtr<FJsonValue>& Entry : *Currencies)
		{
			const TSharedPtr<FJsonObject> Definition = Entry->AsObject();
			if (!Definition)
			{
				continue;
			}
			const FString CurrencyCode = CurrencyString(*Definition, TEXT("code"));
			int64 Balance = 0;
			if (Polity != 0 && !CurrencyCode.IsEmpty() && ReadCurrencyInteger(*Definition, TEXT("balance"), Balance))
			{
				Out.Wallet.Emplace(CurrencyCode, Balance);
			}
			bool bAdoptable = false;
			if (Out.Code.IsEmpty() && Definition->TryGetBoolField(TEXT("adoptable"), bAdoptable) && bAdoptable)
			{
				Out.AdoptableCodes.Add(CurrencyCode);
			}
		}
	}
	if (Out.Code.IsEmpty())
	{
		return Out;
	}
	const FJsonObject* Definition = CurrencyFind(*Root, TEXT("currencies"), TEXT("code"), Out.Code);
	const FJsonObject* Bank = CurrencyFind(*Root, TEXT("banks"), TEXT("currency"), Out.Code);
	const TSharedPtr<FJsonObject> Regime = Bank ? CurrencyObject(*Bank, TEXT("regime")) : nullptr;
	const TSharedPtr<FJsonObject> Quote = Bank ? CurrencyObject(*Bank, TEXT("quote")) : nullptr;
	const TArray<TSharedPtr<FJsonValue>>* Reserves = nullptr;
	if (!Definition || !Bank || !Regime || !Quote
		|| !Bank->TryGetArrayField(TEXT("reserves"), Reserves)
		|| !Bank->TryGetBoolField(TEXT("can_set_quote"), Out.bCanSetQuote)
		|| !Bank->TryGetBoolField(TEXT("supply_adjustable"), Out.bSupplyAdjustable)
		|| !ReadCurrencyInteger(*Bank, TEXT("money_supply"), Out.MoneySupply)
		|| !ReadCurrencyInteger(*Bank, TEXT("circulation_inventory"), Out.CirculationInventory)
		|| !Quote->TryGetNumberField(TEXT("reference_per_unit"), Out.Quote))
	{
		Out.Error = LOCTEXT("InvalidBank", "Die Zentralbankdaten sind unvollständig.");
		return Out;
	}
	Out.Name = CurrencyString(*Definition, TEXT("name"));
	if (!Out.bCanSetQuote)
	{
		Out.SetQuoteReason = CurrencyQuoteReason(CurrencyString(*Bank, TEXT("set_quote_reason")));
	}
	Out.Policy = CurrencyPolicy(*Regime);
	Out.PolicyRateBp = static_cast<uint16>(CurrencyInteger(*Bank, TEXT("policy_rate_bp")));
	for (const TSharedPtr<FJsonValue>& Entry : *Reserves)
	{
		const TSharedPtr<FJsonObject> Reserve = Entry->AsObject();
		const TSharedPtr<FJsonObject> Asset = Reserve ? CurrencyObject(*Reserve, TEXT("asset")) : nullptr;
		if (Asset)
		{
			Out.Reserves.Add({CurrencyAsset(*Asset), CurrencyString(*Asset, TEXT("currency")),
				CurrencyInteger(*Reserve, TEXT("amount"))});
		}
	}
	return Out;
}

bool FKodCurrencyRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = CurrencyError();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodCurrencyRegistry::CreateCurrency(uint32 Polity, const FString& Code, const FString& Name)
{
	const FKodCurrencyView Current = View(Polity);
	Message = Current.Error;
	if (!Message.IsEmpty())
	{
		return false;
	}
	if (Polity == 0 || !Current.Code.IsEmpty())
	{
		Message = LOCTEXT("StartRequiresPolity", "Eine Startwährung braucht einen Staat ohne eigene Währung.");
		return false;
	}
	const FCurrencyUtf8 Id(Code), Label(Name);
	const KodCurrencyDenomination Coin{100, 0, nullptr, 0, nullptr, 0};
	const bool bFlexible = Current.AvailableRegimes.Contains(EKodCurrencyRegime::Flexible);
	const EKodCurrencyRegime Initial = bFlexible ? EKodCurrencyRegime::Flexible : EKodCurrencyRegime::Metal;
	uint32 Result = 0;
	// Define an unassigned currency, then adopt it for the checked polity on the
	// same game thread. No observers are notified between the two commands.
	const KodStatus Defined = kod_currency_define(Handle, Id.Data(), Id.Num(), Label.Data(), Label.Num(), &Coin, 1,
		static_cast<uint8>(Initial), 0, 0, nullptr, 0, nullptr, 0, &Result);
	if (Defined != KOD_STATUS_OK || Result != 0)
	{
		return Finish(static_cast<EKodStatus>(Defined), Result);
	}
	return AdoptCurrency(Polity, Code);
}

bool FKodCurrencyRegistry::AdoptCurrency(uint32 Polity, const FString& Code)
{
	const FCurrencyUtf8 Id(Code);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_adopt(Handle, Polity, Id.Data(), Id.Num(), &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::AdoptBarter(uint32 Polity)
{
	uint32 Result = 0;
	const KodStatus Status = kod_currency_adopt_barter(Handle, Polity, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::SetRegime(const FString& Code, const FKodCurrencyPolicy& Policy, const FKodMarketRegistry* Markets)
{
	if (Policy.Regime == EKodCurrencyRegime::Commodity)
	{
		const KodStatus Synced = kod_currency_sync_market(Handle, Markets ? Markets->GetHandle() : nullptr);
		if (Synced != KOD_STATUS_OK)
		{
			return Finish(static_cast<EKodStatus>(Synced), 0);
		}
	}
	const FCurrencyUtf8 Id(Code), Anchor(Policy.Anchor), Rate(Policy.AnchorRate);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_set_regime(Handle, Id.Data(), Id.Num(), static_cast<uint8>(Policy.Regime),
		Policy.Value, static_cast<uint8>(Policy.Metal), Anchor.Data(), Anchor.Num(), Rate.Data(), Rate.Num(), &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::SetPolicyRate(const FString& Code, uint16 RateBp)
{
	const FCurrencyUtf8 Id(Code);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_set_policy_rate(Handle, Id.Data(), Id.Num(), RateBp, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::SetReserve(const FString& Code, EKodCurrencyReserve Asset, const FString& AssetCurrency, int64 Amount)
{
	const FCurrencyUtf8 Id(Code), Foreign(AssetCurrency);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_set_reserve(Handle, Id.Data(), Id.Num(), static_cast<uint8>(Asset),
		Foreign.Data(), Foreign.Num(), Amount, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::IssueCurrency(const FString& Code, int64 Amount)
{
	const FCurrencyUtf8 Id(Code);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_adjust_supply(Handle, Id.Data(), Id.Num(), Amount, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::AllocateCurrency(uint32 Polity, int64 Amount)
{
	uint32 Result = 0;
	const KodStatus Status = kod_currency_allocate(Handle, Polity, Amount, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::SetQuote(const FString& Code, const FString& Rate)
{
	const FCurrencyUtf8 Id(Code), Quote(Rate);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_set_quote(Handle, Id.Data(), Id.Num(), Quote.Data(), Quote.Num(), &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::Exchange(uint32 Polity, const FString& From, const FString& To, int64 Amount)
{
	const FCurrencyUtf8 Source(From), Target(To);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_exchange(Handle, Polity, Source.Data(), Source.Num(),
		Target.Data(), Target.Num(), Amount, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::Reform(uint32 Polity, const FString& Successor, const FString& Rate)
{
	const FCurrencyUtf8 Target(Successor), Conversion(Rate);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_reform(Handle, Polity, Target.Data(), Target.Num(),
		Conversion.Data(), Conversion.Num(), &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::FormUnion(const FString& Code, const TArray<uint32>& Members)
{
	const FCurrencyUtf8 Id(Code);
	uint32 Result = 0;
	const KodStatus Status = kod_currency_form_union(Handle, Id.Data(), Id.Num(), Members.GetData(),
		static_cast<size_t>(Members.Num()), &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::AdvanceMonth(const FKodCurrencyView& OpenPeriod)
{
	uint32 Result = 0;
	const KodStatus Status = kod_currency_advance_month(Handle, OpenPeriod.Year, static_cast<uint8>(OpenPeriod.Month),
		nullptr, nullptr, nullptr, 0, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

bool FKodCurrencyRegistry::AdvanceMonth(const FKodCurrencyView& OpenPeriod, uint32 Polity, int64 Trade, int64 Capital)
{
	uint32 Result = 0;
	const KodStatus Status = kod_currency_advance_month(Handle, OpenPeriod.Year, static_cast<uint8>(OpenPeriod.Month),
		&Polity, &Trade, &Capital, 1, &Result);
	return Finish(static_cast<EKodStatus>(Status), Result);
}

#undef LOCTEXT_NAMESPACE
