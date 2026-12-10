#include "KodFirmRegistry.h"
#include "KodBudgetRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodMarketRegistry.h"
#include "KodSettlementRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodFirm"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus FirmStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FFirmUtf8
	{
		explicit FFirmUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	int64 FirmInt(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int64 IfNull = 0)
	{
		double V = 0.0;
		return O.IsValid() && O->TryGetNumberField(Field, V) ? static_cast<int64>(V) : IfNull;
	}

	FString FirmStr(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		FString S;
		O->TryGetStringField(Field, S);
		return S;
	}

	void FirmPeriod(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, int32& Year, int32& Month)
	{
		const TArray<TSharedPtr<FJsonValue>>* A = nullptr;
		if (O->TryGetArrayField(Field, A) && A->Num() == 2)
		{
			Year = static_cast<int32>((*A)[0]->AsNumber());
			Month = static_cast<int32>((*A)[1]->AsNumber());
		}
	}

	FKodParty FirmParty(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		const TSharedPtr<FJsonObject>* P = nullptr;
		if (!O->TryGetObjectField(Field, P))
		{
			return {};
		}
		return FKodParty{static_cast<uint8>(FirmInt(*P, TEXT("kind"))), static_cast<uint32>(FirmInt(*P, TEXT("id")))};
	}

	FString FirmJson(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call)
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

	TArray<TPair<uint32, uint64>> FirmGoods(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		TArray<TPair<uint32, uint64>> Out;
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (O->TryGetArrayField(Field, List))
		{
			for (const TSharedPtr<FJsonValue>& V : *List)
			{
				const TSharedPtr<FJsonObject> G = V->AsObject();
				Out.Emplace(static_cast<uint32>(FirmInt(G, TEXT("commodity"))), static_cast<uint64>(FirmInt(G, TEXT("units"))));
			}
		}
		return Out;
	}

	template <typename F>
	void FirmEach(const TSharedPtr<FJsonObject>& O, const TCHAR* Field, F&& Body)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (O->TryGetArrayField(Field, List))
		{
			for (const TSharedPtr<FJsonValue>& V : *List)
			{
				const TSharedPtr<FJsonObject> X = V->AsObject();
				if (X.IsValid())
				{
					Body(X);
				}
			}
		}
	}

	/**
	 * Game recipes over the goods of the game's market catalogue (1 Getreide,
	 * 2 Stahl, 3 Kohle, 5 Holz): game values in KDS, not historical figures.
	 * The first year is a game rule.
	 */
	struct FFirmRecipe
	{
		uint32 Id;
		const TCHAR* Name;
		uint32 In1;
		uint64 In1Units;
		uint32 In2;
		uint64 In2Units;
		uint32 Out;
		uint64 OutUnits;
		uint64 Workers;
		uint64 BatchesPerMachine;
		int64 MachineCost;
		int32 FromYear;
	};
	const FFirmRecipe FirmRecipes[] = {
		{1, TEXT("Kohlezeche"), 0, 0, 0, 0, 3, 10, 50, 10, 2000, -3000},
		{2, TEXT("Sägewerk"), 0, 0, 0, 0, 5, 20, 20, 10, 500, -3000},
		{3, TEXT("Gutshof"), 0, 0, 0, 0, 1, 10, 30, 5, 300, -5000},
		{4, TEXT("Stahlwerk"), 3, 30, 5, 10, 2, 10, 40, 5, 5000, 1760},
	};
}

uint64 FKodFirmDetail::Workers() const
{
	uint64 N = 0;
	for (const FKodFacilityInfo& F : Facilities)
	{
		N += F.Workers;
	}
	return N;
}

int32 FKodFirmDetail::Utilisation() const
{
	uint64 Batches = 0, Capacity = 0;
	for (const FKodFacilityInfo& F : Facilities)
	{
		Batches += F.Batches;
		// #200: batches of the last month against that month's capacity.
		Capacity += F.MonthCapacity;
	}
	return Capacity == 0 ? 0 : static_cast<int32>(Batches * 100 / Capacity);
}

uint8 FKodFirmDetail::AvailabilityOf(uint32 Recipe) const
{
	const TPair<uint32, uint8>* P = Palette.FindByPredicate([Recipe](const TPair<uint32, uint8>& X) { return X.Key == Recipe; });
	return P ? P->Value : 3;
}

int64 FKodFirmView::PriceOf(uint32 Commodity) const
{
	const TPair<uint32, int64>* P = Prices.FindByPredicate([Commodity](const TPair<uint32, int64>& X) { return X.Key == Commodity; });
	return P ? P->Value : -1;
}

FKodFirmRegistry::~FKodFirmRegistry()
{
	if (Handle)
	{
		kod_firm_destroy(Handle);
	}
}

bool FKodFirmRegistry::Create()
{
	if (Handle || kod_firm_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_firm_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	return true;
}

void FKodFirmRegistry::SetTab(EKodFirmTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodFirmRegistry::SetFirm(uint32 Firm)
{
	SelectedFirm = Firm;
	ChangedDelegate.Broadcast();
}

void FKodFirmRegistry::SetRecipe(uint32 Recipe)
{
	SelectedRecipe = Recipe;
	ChangedDelegate.Broadcast();
}

FKodFirmView FKodFirmRegistry::View(uint32 Polity, uint32 Firm) const
{
	FKodFirmView Out;
	if (!Handle)
	{
		return Out;
	}
	const uint32 Wanted = Firm ? Firm : SelectedFirm;
	const FString Json = FirmJson([&](uint8* Buf, size_t Cap, size_t* Len) { return kod_firm_view_json(Handle, Polity, Wanted, Buf, Cap, Len); });
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return Out;
	}
	Out.bValid = true;
	FirmPeriod(Root, TEXT("period"), Out.Year, Out.Month);
	Out.bSandbox = FirmInt(Root, TEXT("mode")) == 1;
	FirmEach(Root, TEXT("recipes"), [&Out](const TSharedPtr<FJsonObject>& O)
	{
		FKodRecipeInfo R;
		R.Id = static_cast<uint32>(FirmInt(O, TEXT("id")));
		R.Name = FirmStr(O, TEXT("name"));
		R.Inputs = FirmGoods(O, TEXT("inputs"));
		R.Outputs = FirmGoods(O, TEXT("outputs"));
		R.Workers = static_cast<uint64>(FirmInt(O, TEXT("workers")));
		R.BatchesPerMachine = static_cast<uint64>(FirmInt(O, TEXT("batches_per_machine")));
		R.MachineCost = FirmInt(O, TEXT("machine_cost"));
		R.FromYear = static_cast<int32>(FirmInt(O, TEXT("from_year")));
		Out.Recipes.Add(MoveTemp(R));
	});
	FirmEach(Root, TEXT("prices"), [&Out](const TSharedPtr<FJsonObject>& O)
	{
		Out.Prices.Emplace(static_cast<uint32>(FirmInt(O, TEXT("commodity"))), FirmInt(O, TEXT("price")));
	});
	FirmEach(Root, TEXT("sites"), [&Out](const TSharedPtr<FJsonObject>& O)
	{
		Out.Sites.Add(FKodSiteInfo{static_cast<uint32>(FirmInt(O, TEXT("settlement"))), static_cast<uint64>(FirmInt(O, TEXT("labour"))),
			static_cast<uint64>(FirmInt(O, TEXT("jobs"))), static_cast<uint64>(FirmInt(O, TEXT("workforce")))});
	});
	FirmEach(Root, TEXT("firms"), [&Out](const TSharedPtr<FJsonObject>& O)
	{
		FKodFirmSummary S;
		S.Id = static_cast<uint32>(FirmInt(O, TEXT("id")));
		S.Name = FirmStr(O, TEXT("name"));
		S.Kind = static_cast<uint8>(FirmInt(O, TEXT("kind")));
		S.Status = static_cast<uint8>(FirmInt(O, TEXT("status")));
		S.Cash = FirmInt(O, TEXT("cash"));
		S.Equity = FirmInt(O, TEXT("equity"));
		S.Profit = FirmInt(O, TEXT("profit"));
		S.Facilities = static_cast<int32>(FirmInt(O, TEXT("facilities")));
		Out.Firms.Add(MoveTemp(S));
	});
	const TSharedPtr<FJsonObject>* Sel = nullptr;
	if (Root->TryGetObjectField(TEXT("selected"), Sel))
	{
		const TSharedPtr<FJsonObject>& O = *Sel;
		FKodFirmDetail& D = Out.Selected;
		D.bValid = true;
		D.Id = static_cast<uint32>(FirmInt(O, TEXT("id")));
		D.Name = FirmStr(O, TEXT("name"));
		D.Kind = static_cast<uint8>(FirmInt(O, TEXT("kind")));
		D.Status = static_cast<uint8>(FirmInt(O, TEXT("status")));
		D.Wage = FirmInt(O, TEXT("wage"));
		D.Stock = FirmGoods(O, TEXT("stock"));
		FirmEach(O, TEXT("owners"), [&D](const TSharedPtr<FJsonObject>& X)
		{
			D.Owners.Add(FKodFirmOwner{FirmParty(X, TEXT("party")), static_cast<int32>(FirmInt(X, TEXT("share_bp")))});
		});
		FirmEach(O, TEXT("facilities"), [&D](const TSharedPtr<FJsonObject>& X)
		{
			FKodFacilityInfo F;
			F.Id = static_cast<uint32>(FirmInt(X, TEXT("id")));
			F.Settlement = static_cast<uint32>(FirmInt(X, TEXT("settlement")));
			F.Recipe = static_cast<uint32>(FirmInt(X, TEXT("recipe")));
			F.Machines = static_cast<uint32>(FirmInt(X, TEXT("machines")));
			F.Capacity = static_cast<uint64>(FirmInt(X, TEXT("capacity")));
			F.Jobs = static_cast<uint64>(FirmInt(X, TEXT("jobs")));
			F.Hired = static_cast<uint64>(FirmInt(X, TEXT("hired")));
			F.Workers = static_cast<uint64>(FirmInt(X, TEXT("workers")));
			F.Batches = static_cast<uint64>(FirmInt(X, TEXT("batches")));
			F.MonthCapacity = static_cast<uint64>(FirmInt(X, TEXT("month_capacity")));
			F.Limit = static_cast<int32>(FirmInt(X, TEXT("limit"), -1));
			D.Facilities.Add(F);
		});
		FirmEach(O, TEXT("loans"), [&D](const TSharedPtr<FJsonObject>& X)
		{
			D.Loans.Add(FKodFirmLoan{static_cast<uint32>(FirmInt(X, TEXT("id"))), FirmParty(X, TEXT("creditor")), FirmInt(X, TEXT("principal")),
				static_cast<int32>(FirmInt(X, TEXT("rate_bp"))), FirmInt(X, TEXT("interest"))});
		});
		const TSharedPtr<FJsonObject>* B = nullptr;
		if (O->TryGetObjectField(TEXT("balance"), B))
		{
			D.Cash = FirmInt(*B, TEXT("cash"));
			D.Inventory = FirmInt(*B, TEXT("inventory"));
			D.MachineValue = FirmInt(*B, TEXT("machines"));
			D.Assets = FirmInt(*B, TEXT("assets"));
			D.Debt = FirmInt(*B, TEXT("debt"));
			D.Equity = FirmInt(*B, TEXT("equity"));
		}
		const TSharedPtr<FJsonObject>* S = nullptr;
		if (O->TryGetObjectField(TEXT("statement"), S))
		{
			D.Revenue = FirmInt(*S, TEXT("revenue"));
			D.InputCost = FirmInt(*S, TEXT("inputs"));
			D.Wages = FirmInt(*S, TEXT("wages"));
			D.Interest = FirmInt(*S, TEXT("interest"));
			D.Profit = FirmInt(*S, TEXT("profit"));
		}
		FirmEach(O, TEXT("palette"), [&D](const TSharedPtr<FJsonObject>& X)
		{
			D.Palette.Emplace(static_cast<uint32>(FirmInt(X, TEXT("recipe"))), static_cast<uint8>(FirmInt(X, TEXT("availability"))));
		});
		FirmEach(O, TEXT("ownership"), [&D](const TSharedPtr<FJsonObject>& X)
		{
			FKodOwnershipChange C;
			FirmPeriod(X, TEXT("period"), C.Year, C.Month);
			C.From = FirmParty(X, TEXT("from"));
			C.To = FirmParty(X, TEXT("to"));
			C.ShareBp = static_cast<int32>(FirmInt(X, TEXT("share_bp")));
			C.Price = FirmInt(X, TEXT("price"));
			D.Ownership.Add(C);
		});
		FirmEach(O, TEXT("bookings"), [&D](const TSharedPtr<FJsonObject>& X)
		{
			FKodFirmBooking K;
			FirmPeriod(X, TEXT("period"), K.Year, K.Month);
			K.Kind = static_cast<uint8>(FirmInt(X, TEXT("kind")));
			K.Party = FirmParty(X, TEXT("party"));
			K.Commodity = static_cast<uint32>(FirmInt(X, TEXT("commodity")));
			K.Units = static_cast<uint64>(FirmInt(X, TEXT("units")));
			K.Amount = FirmInt(X, TEXT("amount"));
			D.Bookings.Add(K);
		});
	}
	Out.Errors = static_cast<int32>(FirmInt(Root, TEXT("errors")));
	return Out;
}

bool FKodFirmRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		const FString Reason = FKodSimulationHandle::LastError();
		FText Why = FText::FromString(Reason);
		if (Reason == TEXT("conflict: settlement belongs to another polity"))
		{
			Why = LOCTEXT("ForeignSettlement", "Die Siedlung gehört zu einem anderen Staat.");
		}
		else if (Reason == TEXT("conflict: settlement no longer exists"))
		{
			Why = LOCTEXT("MissingSettlement", "Diese Siedlung existiert nicht mehr.");
		}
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

bool FKodFirmRegistry::SetStart(int32 Year, int32 Month)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_set_start(Handle, Year, static_cast<uint8>(FMath::Clamp(Month, 0, 255)), &Code)), Code);
}

bool FKodFirmRegistry::AddRecipe(const FKodRecipeInfo& R)
{
	const FFirmUtf8 N(R.Name);
	TArray<uint32> InC, OutC;
	TArray<uint64> InU, OutU;
	for (const TPair<uint32, uint64>& G : R.Inputs)
	{
		InC.Add(G.Key);
		InU.Add(G.Value);
	}
	for (const TPair<uint32, uint64>& G : R.Outputs)
	{
		OutC.Add(G.Key);
		OutU.Add(G.Value);
	}
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_add_recipe(Handle, R.Id, N.Ptr(), N.Len(), InC.GetData(), InU.GetData(), static_cast<size_t>(InC.Num()), OutC.GetData(),
		OutU.GetData(), static_cast<size_t>(OutC.Num()), R.Workers, R.BatchesPerMachine, R.MachineCost, R.FromYear, &Code)), Code);
}

bool FKodFirmRegistry::Found(uint32 Id, const FString& Name, uint32 Polity, const TArray<TPair<FKodParty, int64>>& Owners, int64 Wage)
{
	const FFirmUtf8 N(Name);
	TArray<uint8> Kinds;
	TArray<uint32> Ids;
	TArray<int64> Capitals;
	for (const TPair<FKodParty, int64>& O : Owners)
	{
		Kinds.Add(O.Key.Kind);
		Ids.Add(O.Key.Id);
		Capitals.Add(O.Value);
	}
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_found(Handle, Id, N.Ptr(), N.Len(), Polity, Kinds.GetData(), Ids.GetData(), Capitals.GetData(), static_cast<size_t>(Kinds.Num()), Wage, &Code)), Code);
}

bool FKodFirmRegistry::SetSite(uint32 Settlement, uint64 Labour, uint64 Jobs)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_set_site(Handle, Settlement, Labour, Jobs, &Code)), Code);
}

bool FKodFirmRegistry::SetPrice(uint32 Polity, uint32 Commodity, int64 Price)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_set_price(Handle, Polity, Commodity, Price, &Code)), Code);
}

uint32 FKodFirmRegistry::BuildFacility(uint32 Firm, uint32 Settlement, uint32 Recipe, uint32 Machines)
{
	uint32 Code = 0, Id = 0;
	return Finish(FirmStatus(kod_firm_build_facility(Handle, Firm, Settlement, Recipe, Machines, &Code, &Id)), Code) ? Id : 0;
}

bool FKodFirmRegistry::Invest(uint32 Facility, uint32 Machines)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_invest(Handle, Facility, Machines, &Code)), Code);
}

bool FKodFirmRegistry::CloseFacility(uint32 Facility)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_close_facility(Handle, Facility, &Code)), Code);
}

bool FKodFirmRegistry::Hire(uint32 Facility, uint64 Workers)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_hire(Handle, Facility, Workers, &Code)), Code);
}

bool FKodFirmRegistry::SetWage(uint32 Firm, int64 Wage)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_set_wage(Handle, Firm, Wage, &Code)), Code);
}

bool FKodFirmRegistry::Borrow(uint32 Firm, const FKodParty& Creditor, int64 Amount, int32 RateBp)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_borrow(Handle, Firm, Creditor.Kind, Creditor.Id, Amount, static_cast<uint16>(FMath::Clamp(RateBp, 0, 65535)), &Code)), Code);
}

bool FKodFirmRegistry::Repay(uint32 Loan, int64 Amount)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_repay(Handle, Loan, Amount, &Code)), Code);
}

bool FKodFirmRegistry::TransferShares(uint32 Firm, const FKodParty& From, const FKodParty& To, int32 ShareBp, int64 Price)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_transfer_shares(Handle, Firm, From.Kind, From.Id, To.Kind, To.Id, static_cast<uint16>(FMath::Clamp(ShareBp, 0, 65535)), Price, &Code)), Code);
}

bool FKodFirmRegistry::Privatise(uint32 Firm, const FKodParty& Buyer, int64 Price)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_privatise(Handle, Firm, Buyer.Kind, Buyer.Id, Price, &Code)), Code);
}

bool FKodFirmRegistry::Nationalise(uint32 Firm, uint32 Polity, int64 Price)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_nationalise(Handle, Firm, Polity, Price, &Code)), Code);
}

bool FKodFirmRegistry::Liquidate(uint32 Firm)
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_liquidate(Handle, Firm, &Code)), Code);
}

bool FKodFirmRegistry::AdvanceMonth()
{
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_advance_month(Handle, &Code)), Code);
}

bool FKodFirmRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FFirmUtf8 Why(Reason);
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), &Code)), Code);
}

int32 FKodFirmRegistry::SyncSettlements(uint32 Polity, const FKodSettlementRegistry& Settlements)
{
	uint32 Code = 0, Count = 0;
	Finish(FirmStatus(kod_firm_sync_settlement(Handle, Settlements.GetHandle(), Polity, &Code, &Count)), Code);
	return static_cast<int32>(Count);
}

bool FKodFirmRegistry::SyncMarket(uint32 Polity, const FKodMarketRegistry& Markets)
{
	PricedPolities.Add(Polity);
	uint32 Code = 0;
	return Finish(FirmStatus(kod_firm_sync_market(Handle, Markets.GetHandle(), Polity, &Code)), Code);
}

void FKodFirmRegistry::EnsureRecipes(int32 Year, uint32 Polity)
{
	if (!Handle)
	{
		return;
	}
	const FKodFirmView Current = View(Polity);
	// Catalogue prices once per polity: a later F-16 sync may remove them on purpose.
	if (!PricedPolities.Contains(Polity) && Current.Prices.IsEmpty())
	{
		PricedPolities.Add(Polity);
		// Prices of the game's market catalogue until F-16 is synchronised (game values).
		SetPrice(Polity, 1, 48);
		SetPrice(Polity, 2, 216);
		SetPrice(Polity, 3, 32);
		SetPrice(Polity, 5, 20);
	}
	if (!Current.Recipes.IsEmpty())
	{
		return;
	}
	// Only an empty registry takes a start; afterwards the core rejects it and the period stays.
	uint32 Code = 0;
	kod_firm_set_start(Handle, Year, 1, &Code);
	for (const FFirmRecipe& C : FirmRecipes)
	{
		FKodRecipeInfo R;
		R.Id = C.Id;
		R.Name = C.Name;
		if (C.In1)
		{
			R.Inputs.Emplace(C.In1, C.In1Units);
		}
		if (C.In2)
		{
			R.Inputs.Emplace(C.In2, C.In2Units);
		}
		R.Outputs.Emplace(C.Out, C.OutUnits);
		R.Workers = C.Workers;
		R.BatchesPerMachine = C.BatchesPerMachine;
		R.MachineCost = C.MachineCost;
		R.FromYear = C.FromYear;
		AddRecipe(R);
	}
}

uint32 FKodFirmRegistry::FoundFirm(const FString& Name, uint32 Polity, const TArray<TPair<FKodParty, int64>>& Owners, int64 Wage, int32 Year)
{
	if (!Handle)
	{
		return 0;
	}
	EnsureRecipes(Year, Polity);
	// Ids are global; firms of other polities are not in the view, so a used id is skipped.
	for (int32 Try = 0; Try < 1024; ++Try)
	{
		const uint32 Id = NextFirmId++;
		uint32 Code = 0;
		const FFirmUtf8 N(Name);
		TArray<uint8> Kinds;
		TArray<uint32> Ids;
		TArray<int64> Capitals;
		for (const TPair<FKodParty, int64>& O : Owners)
		{
			Kinds.Add(O.Key.Kind);
			Ids.Add(O.Key.Id);
			Capitals.Add(O.Value);
		}
		const KodStatus Status = kod_firm_found(Handle, Id, N.Ptr(), N.Len(), Polity, Kinds.GetData(), Ids.GetData(), Capitals.GetData(), static_cast<size_t>(Kinds.Num()), Wage, &Code);
		const bool bUsedId = Status == KOD_STATUS_OK && Code == 3 && FKodSimulationHandle::LastError().Contains(TEXT("firm id"));
		if (!bUsedId)
		{
			return Finish(FirmStatus(Status), Code) ? Id : 0;
		}
	}
	return 0;
}

void FKodFirmRegistry::SetPlace(uint32 Settlement)
{
	SelectedPlace = Settlement;
	ChangedDelegate.Broadcast();
}

namespace
{
	/** Highest journal id of the treasury (0 without entries). */
	uint32 KodLastEntry(const FKodBudgetRegistry& Budget, uint32 Polity)
	{
		uint32 Best = 0;
		for (const FKodEntryInfo& E : Budget.View(Polity).Journal)
		{
			Best = FMath::Max(Best, E.Id);
		}
		return Best;
	}

	/** The spending entry with the memo booked after `After` (the payment just made), 0 if none. */
	uint32 KodPaymentAfter(const FKodBudgetRegistry& Budget, uint32 Polity, uint32 After, const FString& Memo)
	{
		for (const FKodEntryInfo& E : Budget.View(Polity).Journal)
		{
			if (E.Id > After && E.Source == TEXT("spending") && E.Memo == Memo && !E.bReversed)
			{
				return E.Id;
			}
		}
		return 0;
	}

	/** Reason for reversing `Memo` within the budget's 120-byte limit (#196). */
	FString KodRefundReason(FString Memo)
	{
		constexpr int32 MaxBytes = 120;
		const FString Suffix = TEXT(" storniert");
		while (!Memo.IsEmpty() && FTCHARToUTF8(*(Memo + Suffix)).Length() > MaxBytes)
		{
			Memo.LeftChopInline(1, EAllowShrinking::No);
			// Never leave half of a UTF-16 surrogate pair.
			if (!Memo.IsEmpty() && StringConv::IsHighSurrogate(static_cast<uint32>(Memo[Memo.Len() - 1])))
			{
				Memo.LeftChopInline(1, EAllowShrinking::No);
			}
			Memo.TrimEndInline();
		}
		return Memo + Suffix;
	}
}

bool FKodFirmRegistry::RefundPayment(FKodBudgetRegistry& Budget, uint32 Polity, uint32 After, const FString& Memo, FText Why)
{
	const uint32 Entry = KodPaymentAfter(Budget, Polity, After, Memo);
	const bool bRefunded = Entry && Budget.Reverse(Entry, KodRefundReason(Memo));
	Message = bRefunded ? Why : FText::Format(LOCTEXT("RefundFailed", "{0} – Zahlung nicht storniert: {1}"), Why, Budget.GetMessage());
	ChangedDelegate.Broadcast();
	return bRefunded;
}

uint32 FKodFirmRegistry::FoundStateFirm(const FString& Name, uint32 Polity, int64 Capital, int64 Wage, int32 Year, FKodBudgetRegistry& Budget)
{
	if (!Handle)
	{
		return 0;
	}
	const FString Memo = FString::Printf(TEXT("Gründungskapital %s"), *Name);
	const uint32 Before = KodLastEntry(Budget, Polity);
	if (!Budget.Spend(Polity, KodSpend::Other, Capital, Memo))
	{
		Message = FText::Format(LOCTEXT("FoundUnpaid", "Gründung nicht bezahlt: {0}"), Budget.GetMessage());
		ChangedDelegate.Broadcast();
		return 0;
	}
	const uint32 Id = FoundFirm(Name, Polity, {{FKodParty{KodFirmTag::Polity, Polity}, Capital}}, Wage, Year);
	if (!Id)
	{
		RefundPayment(Budget, Polity, Before, Memo, Message);
	}
	return Id;
}

bool FKodFirmRegistry::NationaliseFunded(uint32 Firm, uint32 Polity, int64 Price, FKodBudgetRegistry& Budget)
{
	if (!Handle)
	{
		return false;
	}
	const FString Memo = FString::Printf(TEXT("Verstaatlichung Unternehmen %u"), Firm);
	const uint32 Before = KodLastEntry(Budget, Polity);
	if (Price > 0 && !Budget.Spend(Polity, KodSpend::Other, Price, Memo))
	{
		Message = FText::Format(LOCTEXT("NatUnpaid", "Entschädigung nicht bezahlt: {0}"), Budget.GetMessage());
		ChangedDelegate.Broadcast();
		return false;
	}
	if (Nationalise(Firm, Polity, Price))
	{
		return true;
	}
	if (Price > 0)
	{
		RefundPayment(Budget, Polity, Before, Memo, Message);
	}
	return false;
}

FText FKodFirmRegistry::KindName(uint8 Kind)
{
	switch (Kind)
	{
	case KodFirmTag::State: return LOCTEXT("KState", "Staatlich");
	case KodFirmTag::Private: return LOCTEXT("KPrivate", "Privat");
	case KodFirmTag::Cooperative: return LOCTEXT("KCoop", "Genossenschaft");
	default: return LOCTEXT("KMixed", "Gemischt");
	}
}

FText FKodFirmRegistry::LimitText(int32 Limit, const FKodRecipeInfo* Recipe)
{
	switch (Limit)
	{
	case 0: return LOCTEXT("LCapacity", "begrenzt durch Maschinen");
	case 1: return LOCTEXT("LLabour", "begrenzt durch Arbeitskräfte");
	case 2: return LOCTEXT("LInputs", "begrenzt durch Vorprodukte");
	case 3: return LOCTEXT("LFunds", "begrenzt durch Kasse");
	case 4:
		return Recipe
			? FText::Format(LOCTEXT("LEpochYear", "Rezept erst ab {0} verfügbar (Realismus)"),
				FText::AsNumber(Recipe->FromYear, &FNumberFormattingOptions::DefaultNoGrouping()))
			: LOCTEXT("LEpoch", "Rezept in dieser Epoche nicht verfügbar (Realismus)");
	default: return LOCTEXT("LNone", "noch nicht produziert");
	}
}

FText FKodFirmRegistry::AvailabilityText(uint8 Availability)
{
	switch (Availability)
	{
	case 0: return LOCTEXT("AAvailable", "baubar");
	case 1: return LOCTEXT("AEpoch", "noch nicht erfunden");
	case 2: return LOCTEXT("AFunds", "zu wenig Kapital");
	default: return LOCTEXT("AInsolvent", "Unternehmen insolvent");
	}
}

FText FKodFirmRegistry::BookingName(uint8 Kind)
{
	switch (Kind)
	{
	case 0: return LOCTEXT("BCapital", "Einlage");
	case 1: return LOCTEXT("BPurchase", "Einkauf");
	case 2: return LOCTEXT("BSale", "Verkauf");
	case 3: return LOCTEXT("BWages", "Löhne");
	case 4: return LOCTEXT("BInterest", "Zinsen");
	case 5: return LOCTEXT("BLoan", "Kredit");
	case 6: return LOCTEXT("BRepayment", "Tilgung");
	case 7: return LOCTEXT("BInvestment", "Investition");
	case 8: return LOCTEXT("BLiquidation", "Verwertung");
	case 9: return LOCTEXT("BSettlement", "Insolvenzquote");
	case 10: return LOCTEXT("BWriteOff", "Abschreibung");
	default: return LOCTEXT("BPayout", "Ausschüttung");
	}
}

FText FKodFirmRegistry::PartyText(const FKodParty& Party)
{
	switch (Party.Kind)
	{
	case KodFirmTag::Polity: return FText::Format(LOCTEXT("PPolity", "Staat {0}"), FText::AsNumber(Party.Id));
	case KodFirmTag::Person: return FText::Format(LOCTEXT("PPerson", "Person {0}"), FText::AsNumber(Party.Id));
	case KodFirmTag::Workers: return LOCTEXT("PWorkers", "Belegschaft");
	case KodFirmTag::Market: return LOCTEXT("PMarket", "Markt");
	default: return FText::Format(LOCTEXT("PBank", "Bank {0}"), FText::AsNumber(Party.Id));
	}
}

FText FKodFirmRegistry::CommodityName(uint32 Commodity)
{
	switch (Commodity)
	{
	case 1: return LOCTEXT("GGrain", "Getreide");
	case 2: return LOCTEXT("GSteel", "Stahl");
	case 3: return LOCTEXT("GCoal", "Kohle");
	case 4: return LOCTEXT("GTextiles", "Textilien");
	case 5: return LOCTEXT("GWood", "Holz");
	case 6: return LOCTEXT("GPotatoes", "Kartoffeln");
	default: return FText::Format(LOCTEXT("GOther", "Ware {0}"), FText::AsNumber(Commodity));
	}
}

FText FKodFirmRegistry::GoodsText(const TArray<TPair<uint32, uint64>>& Goods)
{
	if (Goods.IsEmpty())
	{
		return FText::FromString(TEXT("–"));
	}
	FString Out;
	for (const TPair<uint32, uint64>& G : Goods)
	{
		Out += FString::Printf(TEXT("%s%s %s"), Out.IsEmpty() ? TEXT("") : TEXT(" + "), *FText::AsNumber(G.Value).ToString(), *CommodityName(G.Key).ToString());
	}
	return FText::FromString(Out);
}

FText FKodFirmRegistry::MoneyText(int64 Amount)
{
	return FText::Format(LOCTEXT("Money", "{0} KDS"), FText::AsNumber(Amount));
}

FText FKodFirmRegistry::ShareText(int32 ShareBp)
{
	FNumberFormattingOptions O;
	O.SetMinimumFractionalDigits(0);
	O.SetMaximumFractionalDigits(2);
	return FText::Format(LOCTEXT("Share", "{0} %"), FText::AsNumber(static_cast<double>(ShareBp) / 100.0, &O));
}

#undef LOCTEXT_NAMESPACE
