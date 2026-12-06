#include "KodMarketRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodPopulationRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodMarket"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus MktStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FMktUtf8
	{
		explicit FMktUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 MktInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull = 0)
	{
		double V = 0.0;
		return O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}

	FString MktStr(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		FString S;
		O->TryGetStringField(Field, S);
		return S;
	}

	bool MktPeriod(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int32& Year, int32& Month)
	{
		const TArray<TSharedPtr<FJsonValue>>* A = nullptr;
		if (!O->TryGetArrayField(Field, A) || A->Num() != 2)
		{
			return false;
		}
		Year = static_cast<int32>((*A)[0]->AsNumber());
		Month = static_cast<int32>((*A)[1]->AsNumber());
		return true;
	}

	FString MktJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call)
	{
		size_t Len = 0;
		TArray<uint8> Bytes;
		if (Call(nullptr, 0, &Len) == KOD_STATUS_BUFFER_TOO_SMALL)
		{
			Bytes.SetNumUninitialized(static_cast<int32>(Len));
			Call(Bytes.GetData(), Len, &Len);
		}
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	/** Game catalogue (game values in KDS, not historical prices). Basket weight = need per 1 000 inhabitants and month. */
	struct FMktCatalogue
	{
		uint32 Id;
		const TCHAR* Name;
		uint8 Category;
		const TCHAR* Unit;
		int64 Price;
		uint64 Weight;
	};
	const FMktCatalogue MktCatalogue[] = {
		{1, TEXT("Getreide"), KodMkt::Food, TEXT("t"), 48, 12},
		{2, TEXT("Stahl"), KodMkt::Intermediate, TEXT("t"), 216, 0},
		{3, TEXT("Kohle"), KodMkt::Raw, TEXT("t"), 32, 10},
		{4, TEXT("Textilien"), KodMkt::Goods, TEXT("Ballen"), 120, 2},
		{5, TEXT("Holz"), KodMkt::Raw, TEXT("fm"), 20, 5},
		{6, TEXT("Kartoffeln"), KodMkt::Food, TEXT("t"), 20, 8},
	};
	/** First year with money markets in realism mode (mirrors the core's game rule). */
	constexpr int32 MktMoneyFromYear = -650;
}

FKodMarketRegistry::~FKodMarketRegistry()
{
	if (Handle)
	{
		kod_market_destroy(Handle);
	}
}

bool FKodMarketRegistry::Create()
{
	if (Handle || kod_market_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_market_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	return true;
}

void FKodMarketRegistry::SetTab(EKodMarketTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodMarketRegistry::SetMarket(uint32 Market)
{
	SelectedMarket = Market;
	ChangedDelegate.Broadcast();
}

void FKodMarketRegistry::SetCommodity(uint32 Commodity)
{
	SelectedCommodity = Commodity;
	ChangedDelegate.Broadcast();
}

FKodMarketView FKodMarketRegistry::View(uint32 Polity, uint32 Market) const
{
	FKodMarketView Out;
	if (!Handle)
	{
		return Out;
	}
	const FString Json = MktJson([&](uint8* Buf, size_t Cap, size_t* Len) { return kod_market_view_json(Handle, Polity, Market, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return Out;
	}
	Out.bValid = true;
	MktPeriod(Root, TEXT("period"), Out.Year, Out.Month);
	MktPeriod(Root, TEXT("last_period"), Out.LastYear, Out.LastMonth);
	Out.bSandbox = MktInt(Root, TEXT("mode")) == 1;
	Out.Numeraire = static_cast<uint32>(MktInt(Root, TEXT("numeraire")));
	Out.Market = static_cast<uint32>(MktInt(Root, TEXT("market")));
	const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
	if (Root->TryGetArrayField(TEXT("commodities"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodCommodityInfo C;
			C.Id = static_cast<uint32>(MktInt(O, TEXT("id")));
			C.Name = MktStr(O, TEXT("name"));
			C.Category = static_cast<uint8>(MktInt(O, TEXT("category")));
			C.Unit = MktStr(O, TEXT("unit"));
			C.BasePrice = MktInt(O, TEXT("base_price"));
			C.BasketWeight = static_cast<uint64>(MktInt(O, TEXT("basket_weight")));
			C.Substitute = static_cast<uint32>(MktInt(O, TEXT("substitute")));
			C.SubstitutionBp = static_cast<int32>(MktInt(O, TEXT("substitution_bp")));
			Out.Commodities.Add(MoveTemp(C));
		}
	}
	if (Root->TryGetArrayField(TEXT("markets"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodMarketInfo M;
			M.Id = static_cast<uint32>(MktInt(O, TEXT("id")));
			M.Name = MktStr(O, TEXT("name"));
			O->TryGetBoolField(TEXT("money"), M.bMoney);
			const TArray<TSharedPtr<FJsonValue>>* Access = nullptr;
			if (O->TryGetArrayField(TEXT("access"), Access))
			{
				for (const TSharedPtr<FJsonValue>& A : *Access)
				{
					M.Access.Add(static_cast<uint32>(A->AsNumber()));
				}
			}
			M.Index = MktInt(O, TEXT("index"), KodMkt::IndexBase);
			M.InflationBp = MktInt(O, TEXT("inflation_bp"));
			Out.Markets.Add(MoveTemp(M));
		}
	}
	if (Root->TryGetArrayField(TEXT("summary"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodCommoditySituation S;
			S.Commodity = static_cast<uint32>(MktInt(O, TEXT("commodity")));
			S.Stock = static_cast<uint64>(MktInt(O, TEXT("stock")));
			S.Price = MktInt(O, TEXT("price"));
			S.PreviousPrice = MktInt(O, TEXT("previous_price"));
			S.Supply = static_cast<uint64>(MktInt(O, TEXT("supply")));
			S.Demand = static_cast<uint64>(MktInt(O, TEXT("demand")));
			const TSharedPtr<FJsonObject>* Last = nullptr;
			if (O->TryGetObjectField(TEXT("last"), Last))
			{
				FKodStockBalance& B = S.Last;
				B.Opening = static_cast<uint64>(MktInt(*Last, TEXT("opening")));
				B.Seeded = static_cast<uint64>(MktInt(*Last, TEXT("seeded")));
				B.Produced = static_cast<uint64>(MktInt(*Last, TEXT("produced")));
				B.Imported = static_cast<uint64>(MktInt(*Last, TEXT("imported")));
				B.ShippedIn = static_cast<uint64>(MktInt(*Last, TEXT("shipped_in")));
				B.ShippedOut = static_cast<uint64>(MktInt(*Last, TEXT("shipped_out")));
				B.Demanded = static_cast<uint64>(MktInt(*Last, TEXT("demanded")));
				B.Substituted = MktInt(*Last, TEXT("substituted"));
				const TArray<TSharedPtr<FJsonValue>>* Consumed = nullptr;
				if ((*Last)->TryGetArrayField(TEXT("consumed"), Consumed))
				{
					for (int32 i = 0; i < KodMkt::Consumers && i < Consumed->Num(); ++i)
					{
						B.Consumed[i] = static_cast<uint64>((*Consumed)[i]->AsNumber());
					}
				}
				B.ConsumedTotal = static_cast<uint64>(MktInt(*Last, TEXT("consumed_total")));
				B.Unmet = static_cast<uint64>(MktInt(*Last, TEXT("unmet")));
				B.Closing = MktInt(*Last, TEXT("closing"), -1);
			}
			Out.Summary.Add(MoveTemp(S));
		}
	}
	Out.Index = MktInt(Root, TEXT("index"), KodMkt::IndexBase);
	Out.InflationBp = MktInt(Root, TEXT("inflation_bp"));
	if (Root->TryGetArrayField(TEXT("history"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodIndexPoint P;
			MktPeriod(O, TEXT("period"), P.Year, P.Month);
			P.Index = MktInt(O, TEXT("index"), KodMkt::IndexBase);
			Out.History.Add(P);
		}
	}
	Out.Errors = static_cast<int32>(MktInt(Root, TEXT("errors")));
	return Out;
}

bool FKodMarketRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		const FText Why = FText::FromString(FKodSimulationHandle::LastError());
		Message = Code == 1 ? FText::Format(LOCTEXT("Unauthorized", "Nicht erlaubt: {0}"), Why)
			: Code == 4 ? FText::Format(LOCTEXT("Conflict", "Konflikt: {0}"), Why)
			: FText::Format(LOCTEXT("Rejected", "Abgelehnt: {0}"), Why);
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	ChangedDelegate.Broadcast();
	return true;
}

bool FKodMarketRegistry::SetStart(int32 Year, int32 Month)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_set_start(Handle, Year, static_cast<uint8>(FMath::Clamp(Month, 0, 255)), &Code)), Code);
}

bool FKodMarketRegistry::AddCommodity(uint32 Id, const FString& Name, uint8 Category, const FString& Unit, int64 BasePrice, uint64 BasketWeight)
{
	const FMktUtf8 N(Name), U(Unit);
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_add_commodity(Handle, Id, N.Ptr(), N.Len(), Category, U.Ptr(), U.Len(), BasePrice, BasketWeight, &Code)), Code);
}

bool FKodMarketRegistry::SetSubstitute(uint32 Commodity, uint32 Substitute, int32 ShareBp)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_set_substitute(Handle, Commodity, Substitute, static_cast<uint16>(FMath::Clamp(ShareBp, 0, 65535)), &Code)), Code);
}

bool FKodMarketRegistry::AddMarket(uint32 Id, const FString& Name, uint32 Polity, bool bMoney)
{
	const FMktUtf8 N(Name);
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_add_market(Handle, Id, N.Ptr(), N.Len(), Polity, bMoney, &Code)), Code);
}

bool FKodMarketRegistry::SetAccess(uint32 A, uint32 B, bool bOpen)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_set_access(Handle, A, B, bOpen, &Code)), Code);
}

bool FKodMarketRegistry::SetMoney(uint32 Market, bool bMoney)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_set_money(Handle, Market, bMoney, &Code)), Code);
}

bool FKodMarketRegistry::Seed(uint32 Market, uint32 Commodity, uint64 Amount)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_seed(Handle, Market, Commodity, Amount, &Code)), Code);
}

bool FKodMarketRegistry::Supply(uint32 Market, uint32 Commodity, uint64 Amount, uint8 Source)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_supply(Handle, Market, Commodity, Amount, Source, &Code)), Code);
}

bool FKodMarketRegistry::Demand(uint32 Market, uint32 Commodity, uint64 Amount, uint8 Consumer)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_demand(Handle, Market, Commodity, Amount, Consumer, &Code)), Code);
}

bool FKodMarketRegistry::Ship(uint32 From, uint32 To, uint32 Commodity, uint64 Amount)
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_ship(Handle, From, To, Commodity, Amount, &Code)), Code);
}

bool FKodMarketRegistry::ClearPeriod()
{
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_clear_period(Handle, &Code)), Code);
}

bool FKodMarketRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FMktUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(MktStatus(kod_market_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), &Code)), Code);
}

int32 FKodMarketRegistry::SyncPopulation(uint32 Polity, const FKodPopulationRegistry& Population)
{
	uint32 Code = 0, Orders = 0;
	Finish(MktStatus(kod_market_sync_population(Handle, Population.GetHandle(), Polity, &Code, &Orders)), Code);
	return static_cast<int32>(Orders);
}

int32 FKodMarketRegistry::OpenMarkets(uint32 Polity, const TArray<FKodMarketSeed>& Seeds, int32 Year)
{
	if (!Handle || Seeds.IsEmpty())
	{
		return 0;
	}
	const FKodMarketView Before = View(Polity);
	if (Before.Commodities.IsEmpty())
	{
		// Only an empty registry takes a start; afterwards the core rejects it and the period stays.
		uint32 Code = 0;
		kod_market_set_start(Handle, Year, 1, &Code);
		for (const FMktCatalogue& C : MktCatalogue)
		{
			AddCommodity(C.Id, C.Name, C.Category, C.Unit, C.Price, C.Weight);
		}
		SetSubstitute(1, 6, 5000);
	}
	const bool bMoney = View(Polity).Year >= MktMoneyFromYear || View(Polity).bSandbox;
	int32 Added = 0;
	uint32 Previous = 0;
	FText LastError;
	for (const FKodMarketSeed& S : Seeds)
	{
		if (!AddMarket(S.Id, S.Name, Polity, bMoney))
		{
			LastError = Message;
			continue;
		}
		++Added;
		if (Previous)
		{
			SetAccess(Previous, S.Id, true);
		}
		Previous = S.Id;
	}
	Message = LastError;
	ChangedDelegate.Broadcast();
	return Added;
}

FText FKodMarketRegistry::CategoryName(uint8 Category)
{
	switch (Category)
	{
	case KodMkt::Raw: return LOCTEXT("CRaw", "Rohstoff");
	case KodMkt::Food: return LOCTEXT("CFood", "Lebensmittel");
	case KodMkt::Intermediate: return LOCTEXT("CInter", "Zwischenprodukt");
	default: return LOCTEXT("CGoods", "Gut");
	}
}

FText FKodMarketRegistry::ConsumerName(uint8 Consumer)
{
	switch (Consumer)
	{
	case KodMkt::Households: return LOCTEXT("KHouse", "Haushalte");
	case KodMkt::Industry: return LOCTEXT("KIndustry", "Industrie");
	case KodMkt::State: return LOCTEXT("KState", "Staat");
	default: return LOCTEXT("KExport", "Export");
	}
}

FText FKodMarketRegistry::PriceText(int64 Price, const FString& Unit, bool bMoney, int64 NumerairePrice, const FString& Numeraire)
{
	if (!bMoney && NumerairePrice > 0)
	{
		FNumberFormattingOptions O;
		O.SetMaximumFractionalDigits(2);
		O.SetMinimumFractionalDigits(0);
		return FText::Format(LOCTEXT("Barter", "{0} {1} / {2}"), FText::AsNumber(static_cast<double>(Price) / NumerairePrice, &O), FText::FromString(Numeraire), FText::FromString(Unit));
	}
	return FText::Format(LOCTEXT("Price", "{0} KDS / {1}"), FText::AsNumber(Price), FText::FromString(Unit));
}

FText FKodMarketRegistry::UnitsText(uint64 Units, const FString& Unit)
{
	return FText::Format(LOCTEXT("Units", "{0} {1}"), FText::AsNumber(Units), FText::FromString(Unit));
}

FText FKodMarketRegistry::IndexText(int64 Index)
{
	FNumberFormattingOptions O;
	O.SetMaximumFractionalDigits(1);
	O.SetMinimumFractionalDigits(1);
	return FText::AsNumber(Index / 100.0, &O);
}

FText FKodMarketRegistry::ChangeText(int64 Bp)
{
	FNumberFormattingOptions O;
	O.SetMaximumFractionalDigits(1);
	O.SetMinimumFractionalDigits(1);
	return FText::Format(LOCTEXT("Change", "{0}{1} %"), FText::FromString(Bp > 0 ? TEXT("+") : TEXT("")), FText::AsNumber(Bp / 100.0, &O));
}

FText FKodMarketRegistry::PeriodText(int32 Year, int32 Month)
{
	static const TCHAR* Months[] = {TEXT("Januar"), TEXT("Februar"), TEXT("März"), TEXT("April"), TEXT("Mai"), TEXT("Juni"),
		TEXT("Juli"), TEXT("August"), TEXT("September"), TEXT("Oktober"), TEXT("November"), TEXT("Dezember")};
	// Astronomical year: 0 = 1 v. Chr.; year 0 is never shown (#181).
	const TCHAR* Name = Months[FMath::Clamp(Month, 1, 12) - 1];
	return FText::FromString(Year > 0 ? FString::Printf(TEXT("%s %d"), Name, Year) : FString::Printf(TEXT("%s %d v. Chr."), Name, 1 - Year));
}

#undef LOCTEXT_NAMESPACE
