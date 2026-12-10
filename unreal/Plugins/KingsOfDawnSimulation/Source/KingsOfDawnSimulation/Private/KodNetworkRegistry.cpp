#include "KodNetworkRegistry.h"

#include "Dom/JsonObject.h"
#include "KodSettlementRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodNetwork"

namespace
{
	const TCHAR* const EdgeKeys[] = {TEXT("road"), TEXT("rail"), TEXT("canal"), TEXT("sea_lane"), TEXT("air_route"), TEXT("power_line"), TEXT("water_main")};
	const TCHAR* const NodeKeys[] = {TEXT("junction"), TEXT("settlement"), TEXT("port"), TEXT("airport"), TEXT("power_plant"), TEXT("waterworks")};
	const TCHAR* const LayerKeys[] = {TEXT("transport"), TEXT("power"), TEXT("water")};

	template <typename T, int32 N>
	bool FromKey(const FString& Key, const TCHAR* const (&Keys)[N], T& Out)
	{
		for (int32 Index = 0; Index < N; ++Index)
		{
			if (Key == Keys[Index])
			{
				Out = static_cast<T>(Index);
				return true;
			}
		}
		return false;
	}

	/** German text for a rejected command (Rust message mapped, otherwise by code). */
	FText NetworkError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		if (Rust.Contains(TEXT("technology not yet available")))
		{
			return LOCTEXT("Technology", "Diese Technologie ist in der aktuellen Epoche noch nicht verfügbar.");
		}
		if (Rust.Contains(TEXT("endpoint kind")))
		{
			return LOCTEXT("Endpoint", "Seewege verbinden nur Häfen, Flugrouten nur Flughäfen.");
		}
		if (Rust.Contains(TEXT("cannot supply")))
		{
			return LOCTEXT("Supply", "Nur Kraftwerke liefern Strom und nur Wasserwerke Wasser.");
		}
		if (Rust.Contains(TEXT("two different nodes")))
		{
			return LOCTEXT("SameNode", "Start und Ziel müssen verschiedene Knoten sein.");
		}
		if (Rust.Contains(TEXT("capacity must be")))
		{
			return LOCTEXT("Capacity", "Die Kapazität muss größer als null sein.");
		}
		if (Rust.Contains(TEXT("exceeds maximum")))
		{
			return LOCTEXT("Maximum", "Der Wert überschreitet die zulässige Obergrenze.");
		}
		if (Rust.Contains(TEXT("open month")))
		{
			return LOCTEXT("Period", "Nur der aktuell offene Monat kann abgeschlossen werden.");
		}
		if (Rust.Contains(TEXT("name")))
		{
			return LOCTEXT("Name", "Der Name darf nicht leer und höchstens 120 Zeichen lang sein.");
		}
		switch (Code)
		{
		case 1: return LOCTEXT("Unauthorized", "Diese Aktion ist nicht erlaubt.");
		case 2: return LOCTEXT("Unknown", "Der Knoten oder die Verbindung wurde nicht gefunden.");
		case 3: return LOCTEXT("Invalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("Conflict", "Die Aktion widerspricht dem aktuellen Netzzustand.");
		default: return LOCTEXT("Failed", "Die Netzaktion ist fehlgeschlagen.");
		}
	}

	struct FNetworkUtf8
	{
		explicit FNetworkUtf8(const FString& Value) : Conversion(*Value) {}
		const uint8* Data() const { return reinterpret_cast<const uint8*>(Conversion.Get()); }
		size_t Num() const { return static_cast<size_t>(Conversion.Length()); }
		FTCHARToUTF8 Conversion;
	};

	bool ReadU64(const FJsonObject& Object, const TCHAR* Key, uint64& Out)
	{
		double Value = 0;
		if (!Object.TryGetNumberField(Key, Value) || !FMath::IsFinite(Value) || Value < 0 || Value >= 18446744073709551616.0)
		{
			return false;
		}
		Out = static_cast<uint64>(Value);
		return true;
	}

	bool ReadI64(const FJsonObject& Object, const TCHAR* Key, int64& Out)
	{
		double Value = 0;
		if (!Object.TryGetNumberField(Key, Value) || !FMath::IsFinite(Value)
			|| Value < static_cast<double>(MIN_int64) || Value >= static_cast<double>(MAX_int64))
		{
			return false;
		}
		Out = static_cast<int64>(Value);
		return true;
	}

	bool ReadU32(const FJsonObject& Object, const TCHAR* Key, uint32& Out)
	{
		uint64 Value = 0;
		if (!ReadU64(Object, Key, Value) || Value > MAX_uint32)
		{
			return false;
		}
		Out = static_cast<uint32>(Value);
		return true;
	}

	TArray<TSharedPtr<FJsonObject>> Objects(const FJsonObject& Root, const TCHAR* Key, bool& bOk)
	{
		TArray<TSharedPtr<FJsonObject>> Out;
		const TArray<TSharedPtr<FJsonValue>>* Values = nullptr;
		if (!Root.TryGetArrayField(Key, Values))
		{
			bOk = false;
			return Out;
		}
		for (const TSharedPtr<FJsonValue>& Value : *Values)
		{
			const TSharedPtr<FJsonObject> Object = Value.IsValid() ? Value->AsObject() : nullptr;
			if (!Object)
			{
				bOk = false;
				continue;
			}
			Out.Add(Object);
		}
		return Out;
	}

	bool ReadJson(KodNetwork* Handle, TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, FString& Out)
	{
		size_t Length = 0;
		if (!Handle || Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		TArray<uint8> Bytes;
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		if (Call(Bytes.GetData(), Length, &Length) != KOD_STATUS_OK)
		{
			return false;
		}
		const FUTF8ToTCHAR Converted(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), static_cast<int32>(Length));
		Out = FString(Converted.Length(), Converted.Get());
		return true;
	}
}

FKodNetworkRegistry::~FKodNetworkRegistry()
{
	kod_network_destroy(Handle);
}

bool FKodNetworkRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = NetworkError(Status != EKodStatus::Ok ? 3 : Code);
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodNetworkRegistry::Create(int32 Year, bool bSandbox)
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_network_create(KOD_ABI_VERSION, bSandbox ? 1 : 0, Year, 1, &Handle)), 0);
}

bool FKodNetworkRegistry::CreateFixture()
{
	return !Handle && Finish(static_cast<EKodStatus>(kod_network_create_fixture(KOD_ABI_VERSION, &Handle)), 0);
}

FKodNetworkView FKodNetworkRegistry::View(uint32 Polity) const
{
	FKodNetworkView Out;
	if (!Handle)
	{
		Out.Error = LOCTEXT("Unavailable", "Das Netzmodul ist nicht verfügbar.");
		return Out;
	}
	FString Json;
	TSharedPtr<FJsonObject> Root;
	const TArray<TSharedPtr<FJsonValue>>* Period = nullptr;
	if (!ReadJson(Handle, [this, Polity](uint8* Buf, size_t Cap, size_t* Len) { return kod_network_view_json(Handle, Polity, Buf, Cap, Len); }, Json)
		|| !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root
		|| !Root->TryGetArrayField(TEXT("period"), Period) || Period->Num() != 2)
	{
		Out.Error = LOCTEXT("InvalidView", "Die Netzansicht konnte nicht gelesen werden.");
		return Out;
	}
	Out.Year = static_cast<int32>((*Period)[0]->AsNumber());
	Out.Month = static_cast<int32>((*Period)[1]->AsNumber());
	FString Mode;
	Root->TryGetStringField(TEXT("mode"), Mode);
	Out.bSandbox = Mode == TEXT("sandbox");
	bool bOk = ReadI64(*Root, TEXT("spending"), Out.Spending);
	for (const TSharedPtr<FJsonObject>& Object : Objects(*Root, TEXT("edge_kinds"), bOk))
	{
		FKodNetworkEdgeKind Kind;
		int64 FromYear = 0;
		bOk &= FromKey(Object->GetStringField(TEXT("key")), EdgeKeys, Kind.Kind)
			&& FromKey(Object->GetStringField(TEXT("network")), LayerKeys, Kind.Layer)
			&& Object->TryGetBoolField(TEXT("available"), Kind.bAvailable)
			&& ReadI64(*Object, TEXT("from_year"), FromYear)
			&& ReadI64(*Object, TEXT("unit_cost"), Kind.UnitCost);
		Kind.FromYear = static_cast<int32>(FromYear);
		Out.EdgeKinds.Add(Kind);
	}
	for (const TSharedPtr<FJsonObject>& Object : Objects(*Root, TEXT("node_kinds"), bOk))
	{
		FKodNetworkNodeKind Kind;
		int64 FromYear = 0;
		bOk &= FromKey(Object->GetStringField(TEXT("key")), NodeKeys, Kind.Kind)
			&& Object->TryGetBoolField(TEXT("available"), Kind.bAvailable)
			&& ReadI64(*Object, TEXT("from_year"), FromYear);
		Kind.FromYear = static_cast<int32>(FromYear);
		Out.NodeKinds.Add(Kind);
	}
	for (const TSharedPtr<FJsonObject>& Object : Objects(*Root, TEXT("nodes"), bOk))
	{
		FKodNetworkNodeInfo Node;
		bOk &= ReadU32(*Object, TEXT("id"), Node.Id)
			&& FromKey(Object->GetStringField(TEXT("kind")), NodeKeys, Node.Kind)
			&& ReadU32(*Object, TEXT("polity"), Node.Polity)
			&& ReadU32(*Object, TEXT("settlement"), Node.Settlement)
			&& Object->TryGetStringField(TEXT("name"), Node.Name)
			&& ReadU64(*Object, TEXT("power_supply"), Node.PowerSupply)
			&& ReadU64(*Object, TEXT("power_demand"), Node.PowerDemand)
			&& ReadU64(*Object, TEXT("power_served"), Node.PowerServed)
			&& ReadU64(*Object, TEXT("water_supply"), Node.WaterSupply)
			&& ReadU64(*Object, TEXT("water_demand"), Node.WaterDemand)
			&& ReadU64(*Object, TEXT("water_served"), Node.WaterServed);
		Out.Nodes.Add(MoveTemp(Node));
	}
	for (const TSharedPtr<FJsonObject>& Object : Objects(*Root, TEXT("edges"), bOk))
	{
		FKodNetworkEdgeInfo Edge;
		uint64 Condition = 0, Utilisation = 0;
		bOk &= ReadU32(*Object, TEXT("id"), Edge.Id)
			&& FromKey(Object->GetStringField(TEXT("kind")), EdgeKeys, Edge.Kind)
			&& FromKey(Object->GetStringField(TEXT("network")), LayerKeys, Edge.Layer)
			&& ReadU32(*Object, TEXT("from"), Edge.From)
			&& ReadU32(*Object, TEXT("to"), Edge.To)
			&& ReadU64(*Object, TEXT("capacity"), Edge.Capacity)
			&& ReadU64(*Object, TEXT("effective_capacity"), Edge.EffectiveCapacity)
			&& ReadU64(*Object, TEXT("condition"), Condition)
			&& Object->TryGetBoolField(TEXT("open"), Edge.bOpen)
			&& Object->TryGetBoolField(TEXT("maintained"), Edge.bMaintained)
			&& ReadI64(*Object, TEXT("maintenance_cost"), Edge.MaintenanceCost)
			&& ReadU64(*Object, TEXT("flow"), Edge.Flow)
			&& ReadU64(*Object, TEXT("utilisation"), Utilisation)
			&& Object->TryGetBoolField(TEXT("bottleneck"), Edge.bBottleneck);
		Edge.Condition = static_cast<uint16>(FMath::Min<uint64>(Condition, 1000));
		Edge.Utilisation = static_cast<uint16>(FMath::Min<uint64>(Utilisation, 1000));
		Out.Edges.Add(Edge);
	}
	for (const TSharedPtr<FJsonObject>& Object : Objects(*Root, TEXT("demands"), bOk))
	{
		FKodNetworkDemandInfo Demand;
		bOk &= ReadU32(*Object, TEXT("from"), Demand.From) && ReadU32(*Object, TEXT("to"), Demand.To)
			&& ReadU64(*Object, TEXT("amount"), Demand.Amount) && ReadU64(*Object, TEXT("served"), Demand.Served);
		Out.Demands.Add(Demand);
	}
	if (!bOk)
	{
		Out = FKodNetworkView();
		Out.Error = LOCTEXT("IncompleteView", "Die Netzdaten sind unvollständig.");
	}
	return Out;
}

TArray<uint32> FKodNetworkRegistry::Reachable(uint32 Node, EKodNetworkLayer Layer) const
{
	TArray<uint32> Out;
	FString Json;
	TArray<TSharedPtr<FJsonValue>> Values;
	if (ReadJson(Handle, [this, Node, Layer](uint8* Buf, size_t Cap, size_t* Len) { return kod_network_reachable_json(Handle, Node, static_cast<uint8>(Layer), Buf, Cap, Len); }, Json)
		&& FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Values))
	{
		for (const TSharedPtr<FJsonValue>& Value : Values)
		{
			Out.Add(static_cast<uint32>(Value->AsNumber()));
		}
	}
	return Out;
}

bool FKodNetworkRegistry::AddNode(EKodNetworkNode Kind, uint32 Polity, uint32 Settlement, const FString& Name, uint32* OutId)
{
	const FNetworkUtf8 Label(Name);
	uint32 Id = 0, Result = 0;
	const bool bOk = Finish(static_cast<EKodStatus>(kod_network_add_node(Handle, static_cast<uint8>(Kind), Polity, Settlement, Label.Data(), Label.Num(), &Id, &Result)), Result);
	if (bOk && OutId)
	{
		*OutId = Id;
	}
	return bOk;
}

bool FKodNetworkRegistry::Build(EKodNetworkEdge Kind, uint32 From, uint32 To, uint64 Capacity, uint32* OutId)
{
	uint32 Id = 0, Result = 0;
	const bool bOk = Finish(static_cast<EKodStatus>(kod_network_build(Handle, static_cast<uint8>(Kind), From, To, Capacity, &Id, &Result)), Result);
	if (bOk && OutId)
	{
		*OutId = Id;
	}
	return bOk;
}

bool FKodNetworkRegistry::Expand(uint32 Edge, uint64 Capacity)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_network_expand(Handle, Edge, Capacity, &Result)), Result);
}

bool FKodNetworkRegistry::SetOpen(uint32 Edge, bool bOpen)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_network_set_open(Handle, Edge, bOpen ? 1 : 0, &Result)), Result);
}

bool FKodNetworkRegistry::SetMaintenance(uint32 Edge, bool bMaintained)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_network_set_maintenance(Handle, Edge, bMaintained ? 1 : 0, &Result)), Result);
}

bool FKodNetworkRegistry::SetDemand(uint32 From, uint32 To, uint64 Amount)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_network_set_demand(Handle, From, To, Amount, &Result)), Result);
}

bool FKodNetworkRegistry::SetUtility(uint32 Node, EKodNetworkLayer Layer, uint64 Supply, uint64 Demand)
{
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_network_set_utility(Handle, Node, static_cast<uint8>(Layer), Supply, Demand, &Result)), Result);
}

bool FKodNetworkRegistry::AdvanceMonth(const FKodNetworkView& OpenPeriod)
{
	if (OpenPeriod.Month < 1 || OpenPeriod.Month > 12)
	{
		Message = LOCTEXT("NoPeriod", "Kein offener Monat.");
		return false;
	}
	uint32 Result = 0;
	return Finish(static_cast<EKodStatus>(kod_network_advance_month(Handle, OpenPeriod.Year, static_cast<uint8>(OpenPeriod.Month), &Result)), Result);
}

int32 FKodNetworkRegistry::AdoptSettlements(uint32 Polity, const FKodSettlementRegistry& Settlements)
{
	const FKodNetworkView Current = View(Polity);
	if (!Current.Error.IsEmpty())
	{
		Message = Current.Error;
		return 0;
	}
	int32 Added = 0;
	for (const FKodSettlementSummary& Settlement : Settlements.View(Polity).Settlements)
	{
		const bool bKnown = Current.Nodes.ContainsByPredicate([&Settlement](const FKodNetworkNodeInfo& N) { return N.Settlement == Settlement.Id; });
		if (!bKnown && AddNode(EKodNetworkNode::Settlement, Polity, Settlement.Id, Settlement.Name))
		{
			++Added;
		}
	}
	return Added;
}

FText FKodNetworkRegistry::EdgeName(EKodNetworkEdge Kind)
{
	switch (Kind)
	{
	case EKodNetworkEdge::Road: return LOCTEXT("Road", "Straße");
	case EKodNetworkEdge::Rail: return LOCTEXT("Rail", "Schiene");
	case EKodNetworkEdge::Canal: return LOCTEXT("Canal", "Kanal");
	case EKodNetworkEdge::SeaLane: return LOCTEXT("SeaLane", "Seeweg");
	case EKodNetworkEdge::AirRoute: return LOCTEXT("AirRoute", "Flugroute");
	case EKodNetworkEdge::PowerLine: return LOCTEXT("PowerLine", "Stromleitung");
	default: return LOCTEXT("WaterMain", "Wasserleitung");
	}
}

FText FKodNetworkRegistry::NodeName(EKodNetworkNode Kind)
{
	switch (Kind)
	{
	case EKodNetworkNode::Junction: return LOCTEXT("Junction", "Knotenpunkt");
	case EKodNetworkNode::Settlement: return LOCTEXT("Settlement", "Siedlung");
	case EKodNetworkNode::Port: return LOCTEXT("Port", "Hafen");
	case EKodNetworkNode::Airport: return LOCTEXT("Airport", "Flughafen");
	case EKodNetworkNode::PowerPlant: return LOCTEXT("PowerPlant", "Kraftwerk");
	default: return LOCTEXT("Waterworks", "Wasserwerk");
	}
}

FText FKodNetworkRegistry::LayerName(EKodNetworkLayer Layer)
{
	switch (Layer)
	{
	case EKodNetworkLayer::Transport: return LOCTEXT("Transport", "Verkehrsnetz");
	case EKodNetworkLayer::Power: return LOCTEXT("Power", "Strom");
	default: return LOCTEXT("Water", "Wasser");
	}
}

#undef LOCTEXT_NAMESPACE
