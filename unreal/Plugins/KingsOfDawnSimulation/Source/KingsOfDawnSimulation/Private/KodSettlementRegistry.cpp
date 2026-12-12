#include "KodSettlementRegistry.h"
#include "KodGeoEditor.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodBudgetRegistry.h"
#include "KodMarketRegistry.h"
#include "KodPopulationRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodSettlement"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus SetStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FSetUtf8
	{
		explicit FSetUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 SetInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull = 0)
	{
		double V = 0.0;
		return O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}

	FString SetStr(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		FString S;
		O->TryGetStringField(Field, S);
		return S;
	}

	bool SetPeriod(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int32& Year, int32& Month)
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

	FString SetJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call)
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

	TArray<TPair<uint32, uint64>> SetGoodsList(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		TArray<TPair<uint32, uint64>> Out;
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (O->TryGetArrayField(Field, List))
		{
			for (const TSharedPtr<FJsonValue>& V : *List)
			{
				const TSharedPtr<FJsonObject> G = V->AsObject();
				Out.Emplace(static_cast<uint32>(SetInt(G, TEXT("commodity"))), static_cast<uint64>(SetInt(G, TEXT("units"))));
			}
		}
		return Out;
	}

	constexpr uint16 SetBit(uint8 Terrain) { return static_cast<uint16>(1u << Terrain); }
	/** Every buildable terrain. */
	constexpr uint16 SetAllLand = (1u << 7) - 1;

	/**
	 * Game catalogue (game values in KDS and goods of the market catalogue:
	 * 2 Stahl, 5 Holz; not historical figures). The first year is a game rule.
	 */
	struct FSetCatalogue
	{
		uint32 Id;
		const TCHAR* Name;
		uint8 Category;
		int64 Cost;
		uint64 Wood;
		uint64 Steel;
		int32 Months;
		uint64 LandHa;
		uint64 Capacity;
		uint16 Terrains;
		int32 FromYear;
	};
	constexpr uint16 SetDry = SetAllLand & ~SetBit(KodSet::Marsh);
	constexpr uint16 SetFlat = SetBit(KodSet::Plains) | SetBit(KodSet::Hills) | SetBit(KodSet::Coast) | SetBit(KodSet::Desert);
	const FSetCatalogue SetCatalogue[] = {
		{1, TEXT("Wohnhaus"), KodSet::Housing, 2000, 200, 0, 6, 2, 500, SetDry, -5000},
		{2, TEXT("Fabrik"), KodSet::Industry, 12000, 100, 100, 12, 10, 400, SetFlat, 1760},
		{3, TEXT("Schule"), KodSet::School, 3000, 150, 0, 6, 1, 300, SetDry, -500},
		{4, TEXT("Krankenhaus"), KodSet::Hospital, 8000, 200, 20, 12, 2, 100, SetFlat, 1750},
		{5, TEXT("Werkstätten"), KodSet::Industry, 3000, 300, 0, 6, 3, 150, SetDry, -5000},
		{6, TEXT("Verwaltungsgebäude"), KodSet::Administration, 4000, 150, 0, 8, 1, 200, SetFlat, -3000},
		{7, TEXT("Marktplatz"), KodSet::Market, 1500, 0, 0, 3, 2, 10000, SetFlat, -5000},
		{8, TEXT("Monument"), KodSet::Monument, 20000, 500, 0, 24, 4, 100, SetDry, -3000},
	};
	constexpr uint32 SetWood = 5;
	constexpr uint32 SetSteel = 2;
}

FKodSettlementRegistry::~FKodSettlementRegistry()
{
	if (Handle)
	{
		kod_settlement_destroy(Handle);
	}
}

bool FKodSettlementRegistry::Create()
{
	if (Handle || kod_settlement_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_settlement_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	return true;
}

void FKodSettlementRegistry::SetTab(EKodSettlementTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodSettlementRegistry::SetSettlement(uint32 Settlement)
{
	SelectedSettlement = Settlement;
	ChangedDelegate.Broadcast();
}

void FKodSettlementRegistry::SetBuilding(uint32 Building)
{
	SelectedBuilding = Building;
	ChangedDelegate.Broadcast();
}

FKodSettlementView FKodSettlementRegistry::View(uint32 Polity, uint32 Settlement) const
{
	FKodSettlementView Out;
	if (!Handle)
	{
		return Out;
	}
	const uint32 Wanted = Settlement ? Settlement : SelectedSettlement;
	const FString Json = SetJson([&](uint8* Buf, size_t Cap, size_t* Len) { return kod_settlement_view_json(Handle, Polity, Wanted, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return Out;
	}
	Out.bValid = true;
	SetPeriod(Root, TEXT("period"), Out.Year, Out.Month);
	Out.bSandbox = SetInt(Root, TEXT("mode")) == 1;
	const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
	if (Root->TryGetArrayField(TEXT("types"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodBuildingTypeInfo T;
			T.Id = static_cast<uint32>(SetInt(O, TEXT("id")));
			T.Name = SetStr(O, TEXT("name"));
			T.Category = static_cast<uint8>(SetInt(O, TEXT("category")));
			T.Cost = SetInt(O, TEXT("cost"));
			T.Inputs = SetGoodsList(O, TEXT("inputs"));
			T.Months = static_cast<int32>(SetInt(O, TEXT("months")));
			T.LandHa = static_cast<uint64>(SetInt(O, TEXT("land_ha")));
			T.Capacity = static_cast<uint64>(SetInt(O, TEXT("capacity")));
			T.Terrains = static_cast<uint16>(SetInt(O, TEXT("terrains")));
			T.FromYear = static_cast<int32>(SetInt(O, TEXT("from_year")));
			Out.Types.Add(MoveTemp(T));
		}
	}
	const TSharedPtr<FJsonObject>* Account = nullptr;
	if (Root->TryGetObjectField(TEXT("account"), Account))
	{
		Out.Funds = SetInt(*Account, TEXT("funds"));
		Out.Goods = SetGoodsList(*Account, TEXT("goods"));
	}
	if (Root->TryGetArrayField(TEXT("settlements"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodSettlementSummary S;
			S.Id = static_cast<uint32>(SetInt(O, TEXT("id")));
			S.Name = SetStr(O, TEXT("name"));
			S.Region = static_cast<uint32>(SetInt(O, TEXT("region")));
			S.Kind = static_cast<uint8>(SetInt(O, TEXT("kind")));
			S.Population = static_cast<uint64>(SetInt(O, TEXT("population")));
			S.Housing = static_cast<uint64>(SetInt(O, TEXT("housing")));
			S.Homeless = static_cast<uint64>(SetInt(O, TEXT("homeless")));
			S.Queue = static_cast<int32>(SetInt(O, TEXT("queue")));
			Out.Settlements.Add(MoveTemp(S));
		}
	}
	const TSharedPtr<FJsonObject>* Sel = nullptr;
	if (Root->TryGetObjectField(TEXT("selected"), Sel))
	{
		const TSharedPtr<FJsonObject>& O = *Sel;
		FKodSettlementDetail& D = Out.Selected;
		D.bValid = true;
		D.Id = static_cast<uint32>(SetInt(O, TEXT("id")));
		D.Name = SetStr(O, TEXT("name"));
		D.Region = static_cast<uint32>(SetInt(O, TEXT("region")));
		D.Kind = static_cast<uint8>(SetInt(O, TEXT("kind")));
		D.Slots = static_cast<int32>(SetInt(O, TEXT("slots")));
		D.Population = static_cast<uint64>(SetInt(O, TEXT("population")));
		const TSharedPtr<FJsonObject>* Housing = nullptr;
		if (O->TryGetObjectField(TEXT("housing"), Housing))
		{
			D.HousingCapacity = static_cast<uint64>(SetInt(*Housing, TEXT("capacity")));
			D.Housed = static_cast<uint64>(SetInt(*Housing, TEXT("housed")));
			D.Homeless = static_cast<uint64>(SetInt(*Housing, TEXT("homeless")));
			D.Vacant = static_cast<uint64>(SetInt(*Housing, TEXT("vacant")));
		}
		const TArray<TSharedPtr<FJsonValue>>* Arr = nullptr;
		if (O->TryGetArrayField(TEXT("capacity"), Arr))
		{
			for (int32 i = 0; i < Arr->Num() && i < KodSet::Categories; ++i)
			{
				D.Capacity[i] = static_cast<uint64>((*Arr)[i]->AsNumber());
			}
		}
		if (O->TryGetArrayField(TEXT("buildings"), Arr))
		{
			for (const TSharedPtr<FJsonValue>& V : *Arr)
			{
				const TSharedPtr<FJsonObject> B = V->AsObject();
				D.Buildings.Add(FKodBuildingCount{static_cast<uint32>(SetInt(B, TEXT("type"))), static_cast<uint8>(SetInt(B, TEXT("terrain"))), static_cast<int32>(SetInt(B, TEXT("count")))});
			}
		}
		if (O->TryGetArrayField(TEXT("land"), Arr))
		{
			for (const TSharedPtr<FJsonValue>& V : *Arr)
			{
				const TSharedPtr<FJsonObject> L = V->AsObject();
				D.Land.Add(FKodLandInfo{static_cast<uint8>(SetInt(L, TEXT("terrain"))), static_cast<uint64>(SetInt(L, TEXT("total_ha"))),
					static_cast<uint64>(SetInt(L, TEXT("used_ha"))), static_cast<uint64>(SetInt(L, TEXT("free_ha")))});
			}
		}
		if (O->TryGetArrayField(TEXT("queue"), Arr))
		{
			for (const TSharedPtr<FJsonValue>& V : *Arr)
			{
				const TSharedPtr<FJsonObject> Q = V->AsObject();
				FKodConstructionInfo C;
				C.Order = static_cast<uint32>(SetInt(Q, TEXT("order")));
				C.Type = static_cast<uint32>(SetInt(Q, TEXT("type")));
				C.Terrain = static_cast<uint8>(SetInt(Q, TEXT("terrain")));
				C.Months = static_cast<int32>(SetInt(Q, TEXT("months")));
				C.MonthsLeft = static_cast<int32>(SetInt(Q, TEXT("months_left")));
				C.Paid = SetInt(Q, TEXT("paid"));
				Q->TryGetBoolField(TEXT("active"), C.bActive);
				D.Queue.Add(MoveTemp(C));
			}
		}
		if (O->TryGetArrayField(TEXT("palette"), Arr))
		{
			for (const TSharedPtr<FJsonValue>& V : *Arr)
			{
				const TSharedPtr<FJsonObject> P = V->AsObject();
				D.Palette.Add(FKodPaletteInfo{static_cast<uint32>(SetInt(P, TEXT("type"))), static_cast<uint8>(SetInt(P, TEXT("availability"))),
					static_cast<int32>(SetInt(P, TEXT("terrain"), -1))});
			}
		}
	}
	if (Root->TryGetArrayField(TEXT("movements"), List))
	{
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodSettlementMove M;
			SetPeriod(O, TEXT("period"), M.Year, M.Month);
			M.From = static_cast<uint32>(SetInt(O, TEXT("from")));
			M.To = static_cast<uint32>(SetInt(O, TEXT("to")));
			M.People = static_cast<uint64>(SetInt(O, TEXT("people")));
			Out.Movements.Add(M);
		}
	}
	Out.Errors = static_cast<int32>(SetInt(Root, TEXT("errors")));
	return Out;
}

bool FKodSettlementRegistry::Finish(EKodStatus Status, const uint32& Code)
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

bool FKodSettlementRegistry::SetStart(int32 Year, int32 Month)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_set_start(Handle, Year, static_cast<uint8>(FMath::Clamp(Month, 0, 255)), &Code)), Code);
}

bool FKodSettlementRegistry::AddBuildingType(const FKodBuildingTypeInfo& T)
{
	const FSetUtf8 N(T.Name);
	TArray<uint32> Commodities;
	TArray<uint64> Units;
	for (const TPair<uint32, uint64>& I : T.Inputs)
	{
		Commodities.Add(I.Key);
		Units.Add(I.Value);
	}
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_add_building_type(Handle, T.Id, N.Ptr(), N.Len(), T.Category, T.Cost, Commodities.GetData(), Units.GetData(),
		static_cast<size_t>(Commodities.Num()), static_cast<uint16>(FMath::Clamp(T.Months, 0, 65535)), T.LandHa, T.Capacity, T.Terrains, T.FromYear, &Code)), Code);
}

bool FKodSettlementRegistry::Found(uint32 Id, const FString& Name, uint32 Polity, uint32 Region, uint64 Population, const TArray<TPair<uint8, uint64>>& Land)
{
	const FSetUtf8 N(Name);
	TArray<uint8> Terrains;
	TArray<uint64> Hectares;
	for (const TPair<uint8, uint64>& L : Land)
	{
		Terrains.Add(L.Key);
		Hectares.Add(L.Value);
	}
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_found(Handle, Id, N.Ptr(), N.Len(), Polity, Region, Population, Terrains.GetData(), Hectares.GetData(),
		static_cast<size_t>(Terrains.Num()), &Code)), Code);
}

bool FKodSettlementRegistry::FoundInUnit(uint32 Id, const FString& Name, uint32 Polity, uint32 Unit, uint64 Population, const FKodGeoEditor* Geo)
{
	const FSetUtf8 N(Name);
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_found_in_unit(Handle, Geo ? Geo->GetHandle() : nullptr, Unit, Id, N.Ptr(), N.Len(), Polity, Population, &Code)), Code);
}

bool FKodSettlementRegistry::AddLand(uint32 Settlement, uint8 Terrain, uint64 Hectares)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_add_land(Handle, Settlement, Terrain, Hectares, &Code)), Code);
}

bool FKodSettlementRegistry::SetPopulation(uint32 Settlement, uint64 Population)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_set_population(Handle, Settlement, Population, &Code)), Code);
}

bool FKodSettlementRegistry::SetFunds(uint32 Polity, int64 Funds)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_set_funds(Handle, Polity, Funds, &Code)), Code);
}

bool FKodSettlementRegistry::SetGoods(uint32 Polity, uint32 Commodity, uint64 Units)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_set_goods(Handle, Polity, Commodity, Units, &Code)), Code);
}

bool FKodSettlementRegistry::Build(uint32 Settlement, uint32 Building, uint8 Terrain)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_build(Handle, Settlement, Building, Terrain, &Code)), Code);
}

bool FKodSettlementRegistry::BuildOnPalette(uint32 Polity, uint32 Settlement, uint32 Building)
{
	const FKodSettlementView V = View(Polity, Settlement);
	const FKodPaletteInfo* P = V.Selected.FindPalette(Building);
	if (!P || P->Availability != KodSet::Available || P->Terrain < 0)
	{
		Message = FText::Format(LOCTEXT("NotAvailable", "Nicht baubar: {0}"), AvailabilityText(P ? P->Availability : 1));
		ChangedDelegate.Broadcast();
		return false;
	}
	return Build(V.Selected.Id, Building, static_cast<uint8>(P->Terrain));
}

bool FKodSettlementRegistry::Transfer(uint32 Settlement, uint32 Polity)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_transfer(Handle, Settlement, Polity, &Code)), Code);
}

bool FKodSettlementRegistry::Cancel(uint32 Order)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_cancel(Handle, Order, &Code)), Code);
}

bool FKodSettlementRegistry::Prioritise(uint32 Order)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_prioritise(Handle, Order, &Code)), Code);
}

bool FKodSettlementRegistry::Demolish(uint32 Settlement, uint32 Building, uint8 Terrain)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_demolish(Handle, Settlement, Building, Terrain, &Code)), Code);
}

bool FKodSettlementRegistry::AdvanceMonth()
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_advance_month(Handle, &Code)), Code);
}

bool FKodSettlementRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FSetUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), &Code)), Code);
}

int32 FKodSettlementRegistry::SyncPopulation(uint32 Polity, const FKodPopulationRegistry& Population)
{
	uint32 Code = 0, Count = 0;
	Finish(SetStatus(kod_settlement_sync_population(Handle, Population.GetHandle(), Polity, &Code, &Count)), Code);
	return static_cast<int32>(Count);
}

bool FKodSettlementRegistry::SyncBudget(uint32 Polity, const FKodBudgetRegistry& Budget)
{
	const FSetUtf8 Currency(Budget.CurrencyOf(Polity));
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_sync_budget(Handle, Budget.GetHandle(), Polity, Currency.Ptr(), Currency.Len(), &Code)), Code);
}

bool FKodSettlementRegistry::SyncMarket(uint32 Polity, const FKodMarketRegistry& Markets)
{
	uint32 Code = 0;
	return Finish(SetStatus(kod_settlement_sync_market(Handle, Markets.GetHandle(), Polity, &Code)), Code);
}

int32 FKodSettlementRegistry::FoundSettlements(uint32 Polity, const TArray<FKodSettlementSeed>& Seeds, int32 Year, const FKodGeoEditor* Geo)
{
	if (!Handle || Seeds.IsEmpty())
	{
		return 0;
	}
	if (View(Polity).Types.IsEmpty())
	{
		// Only an empty registry takes a start; afterwards the core rejects it and the period stays.
		uint32 Code = 0;
		kod_settlement_set_start(Handle, Year, 1, &Code);
		for (const FSetCatalogue& C : SetCatalogue)
		{
			FKodBuildingTypeInfo T;
			T.Id = C.Id;
			T.Name = C.Name;
			T.Category = C.Category;
			T.Cost = C.Cost;
			if (C.Wood)
			{
				T.Inputs.Emplace(SetWood, C.Wood);
			}
			if (C.Steel)
			{
				T.Inputs.Emplace(SetSteel, C.Steel);
			}
			T.Months = C.Months;
			T.LandHa = C.LandHa;
			T.Capacity = C.Capacity;
			T.Terrains = C.Terrains;
			T.FromYear = C.FromYear;
			AddBuildingType(T);
		}
	}
	int32 Added = 0;
	FText LastError;
	for (const FKodSettlementSeed& S : Seeds)
	{
		// A settlement of another polity in this unit changes hands (#171).
		if (Transfer(S.Id, Polity) || FoundInUnit(S.Id, S.Name, Polity, S.Id, S.Population, Geo))
		{
			++Added;
		}
		else
		{
			LastError = Message;
		}
	}
	Message = LastError;
	ChangedDelegate.Broadcast();
	return Added;
}

FText FKodSettlementRegistry::CategoryName(uint8 Category)
{
	switch (Category)
	{
	case KodSet::Housing: return LOCTEXT("CHousing", "Wohnraum");
	case KodSet::Industry: return LOCTEXT("CIndustry", "Industrie");
	case KodSet::Administration: return LOCTEXT("CAdmin", "Verwaltung");
	case KodSet::School: return LOCTEXT("CSchool", "Schule");
	case KodSet::Hospital: return LOCTEXT("CHospital", "Krankenhaus");
	case KodSet::Market: return LOCTEXT("CMarket", "Markt");
	default: return LOCTEXT("CMonument", "Monument");
	}
}

FText FKodSettlementRegistry::TerrainName(uint8 Terrain)
{
	switch (Terrain)
	{
	case KodSet::Plains: return LOCTEXT("TPlains", "Ebene");
	case KodSet::Hills: return LOCTEXT("THills", "Hügel");
	case KodSet::Mountains: return LOCTEXT("TMountains", "Gebirge");
	case KodSet::Forest: return LOCTEXT("TForest", "Wald");
	case KodSet::Desert: return LOCTEXT("TDesert", "Wüste");
	case KodSet::Marsh: return LOCTEXT("TMarsh", "Sumpf");
	case KodSet::Coast: return LOCTEXT("TCoast", "Küste");
	case KodSet::Ocean: return LOCTEXT("TOcean", "Meer");
	default: return LOCTEXT("TIce", "Eis");
	}
}

FText FKodSettlementRegistry::KindName(uint8 Kind)
{
	switch (Kind)
	{
	case 0: return LOCTEXT("KVillage", "Dorf");
	case 1: return LOCTEXT("KTown", "Stadt");
	default: return LOCTEXT("KCity", "Großstadt");
	}
}

FText FKodSettlementRegistry::AvailabilityText(uint8 Availability)
{
	switch (Availability)
	{
	case 0: return LOCTEXT("AAvailable", "baubar");
	case 1: return LOCTEXT("ATerrain", "kein geeignetes Terrain");
	case 2: return LOCTEXT("AEpoch", "noch nicht erfunden");
	case 3: return LOCTEXT("ALand", "keine freie Fläche");
	case 4: return LOCTEXT("AFunds", "zu wenig Geld");
	case 6: return LOCTEXT("AQueue", "Bauwarteschlange voll");
	default: return LOCTEXT("AGoods", "zu wenig Baustoffe");
	}
}

FText FKodSettlementRegistry::MonthsText(int32 Months)
{
	return Months == 1 ? LOCTEXT("OneMonth", "1 Monat") : FText::Format(LOCTEXT("Months", "{0} Monate"), FText::AsNumber(Months));
}

FText FKodSettlementRegistry::MonthsDativeText(int32 Months)
{
	return Months == 1 ? LOCTEXT("OneMonthDative", "1 Monat") : FText::Format(LOCTEXT("MonthsDative", "{0} Monaten"), FText::AsNumber(Months));
}

FText FKodSettlementRegistry::MoneyText(int64 Amount)
{
	return FText::Format(LOCTEXT("Money", "{0} KDS"), FText::AsNumber(Amount));
}

FText FKodSettlementRegistry::CapacityText(uint8 Category, uint64 Capacity)
{
	const FText N = FText::AsNumber(Capacity);
	switch (Category)
	{
	case KodSet::Housing: return FText::Format(LOCTEXT("CapHousing", "{0} Einwohner"), N);
	case KodSet::Industry: return FText::Format(LOCTEXT("CapJobs", "{0} Arbeitsplätze"), N);
	case KodSet::Administration: return FText::Format(LOCTEXT("CapOfficials", "{0} Beamte"), N);
	case KodSet::School: return FText::Format(LOCTEXT("CapPupils", "{0} Schüler"), N);
	case KodSet::Hospital: return FText::Format(LOCTEXT("CapBeds", "{0} Betten"), N);
	case KodSet::Market: return FText::Format(LOCTEXT("CapTrade", "{0} Einheiten Handel / Monat"), N);
	default: return FText::Format(LOCTEXT("CapPrestige", "{0} Ansehen"), N);
	}
}

bool FKodSettlementRegistry::SaveState(TArray<uint8>& Out) const
{
	size_t Len = 0;
	if (!Handle || kod_settlement_save(Handle, nullptr, 0, &Len) != KOD_STATUS_BUFFER_TOO_SMALL)
	{
		return false;
	}
	Out.SetNumUninitialized(static_cast<int32>(Len));
	return kod_settlement_save(Handle, Out.GetData(), Len, &Len) == KOD_STATUS_OK && Len == static_cast<size_t>(Out.Num());
}

TFunction<void()> FKodSettlementRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	KodSettlement* Loaded = nullptr;
	const KodStatus Status = Bytes
		? kod_settlement_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded)
		: kod_settlement_create(KOD_ABI_VERSION, &Loaded);
	if (Status != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: settlement state rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	// The new handle is released if the load is abandoned before the step runs.
	const TSharedRef<KodSettlement*> Hold = MakeShareable(new KodSettlement*(Loaded), [](KodSettlement** P) { if (*P) { kod_settlement_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_settlement_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		SelectedSettlement = 0;
		SelectedBuilding = 0;
		Message = FText::GetEmpty();
		ChangedDelegate.Broadcast();
	};
}

#undef LOCTEXT_NAMESPACE
