#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodNetwork;
class FKodSettlementRegistry;

// Tags from kod_ffi.h (kod_network_*).
enum class EKodNetworkLayer : uint8 { Transport, Power, Water };
enum class EKodNetworkEdge : uint8 { Road, Rail, Canal, SeaLane, AirRoute, PowerLine, WaterMain };
enum class EKodNetworkNode : uint8 { Junction, Settlement, Port, Airport, PowerPlant, Waterworks };

struct FKodNetworkEdgeKind
{
	EKodNetworkEdge Kind = EKodNetworkEdge::Road;
	EKodNetworkLayer Layer = EKodNetworkLayer::Transport;
	bool bAvailable = false;
	int32 FromYear = 0;
	int64 UnitCost = 0;
};

struct FKodNetworkNodeKind
{
	EKodNetworkNode Kind = EKodNetworkNode::Junction;
	bool bAvailable = false;
	int32 FromYear = 0;
};

struct FKodNetworkNodeInfo
{
	uint32 Id = 0;
	EKodNetworkNode Kind = EKodNetworkNode::Junction;
	uint32 Polity = 0;
	uint32 Settlement = 0;
	FString Name;
	uint64 PowerSupply = 0;
	uint64 PowerDemand = 0;
	uint64 PowerServed = 0;
	uint64 WaterSupply = 0;
	uint64 WaterDemand = 0;
	uint64 WaterServed = 0;
};

struct FKodNetworkEdgeInfo
{
	uint32 Id = 0;
	EKodNetworkEdge Kind = EKodNetworkEdge::Road;
	EKodNetworkLayer Layer = EKodNetworkLayer::Transport;
	uint32 From = 0;
	uint32 To = 0;
	uint64 Capacity = 0;
	uint64 EffectiveCapacity = 0;
	uint16 Condition = 0;
	bool bOpen = true;
	bool bMaintained = true;
	int64 MaintenanceCost = 0;
	uint64 Flow = 0;
	uint16 Utilisation = 0; // Permille.
	bool bBottleneck = false;
};

struct FKodNetworkDemandInfo
{
	uint32 From = 0;
	uint32 To = 0;
	uint64 Amount = 0;
	uint64 Served = 0;
};

/** Read-only snapshot of the Rust network registry. */
struct FKodNetworkView
{
	FText Error;
	int32 Year = 0;
	int32 Month = 0;
	bool bSandbox = false;
	TArray<FKodNetworkEdgeKind> EdgeKinds;
	TArray<FKodNetworkNodeKind> NodeKinds;
	TArray<FKodNetworkNodeInfo> Nodes;
	TArray<FKodNetworkEdgeInfo> Edges;
	TArray<FKodNetworkDemandInfo> Demands;
	int64 Spending = 0;

	const FKodNetworkNodeInfo* FindNode(uint32 Id) const { return Nodes.FindByPredicate([Id](const FKodNetworkNodeInfo& N) { return N.Id == Id; }); }
	const FKodNetworkEdgeKind* FindEdgeKind(EKodNetworkEdge Kind) const { return EdgeKinds.FindByPredicate([Kind](const FKodNetworkEdgeKind& K) { return K.Kind == Kind; }); }
	const FKodNetworkNodeKind* FindNodeKind(EKodNetworkNode Kind) const { return NodeKinds.FindByPredicate([Kind](const FKodNetworkNodeKind& K) { return K.Kind == Kind; }); }
};

/** Owns the standalone Rust network registry (F-22) and forwards its commands. */
class KINGSOFDAWNSIMULATION_API FKodNetworkRegistry
{
public:
	FKodNetworkRegistry() = default;
	~FKodNetworkRegistry();
	FKodNetworkRegistry(const FKodNetworkRegistry&) = delete;
	FKodNetworkRegistry& operator=(const FKodNetworkRegistry&) = delete;

	bool Create(int32 Year, bool bSandbox = false);
	bool CreateFixture();
	FKodNetworkView View(uint32 Polity) const;
	TArray<uint32> Reachable(uint32 Node, EKodNetworkLayer Layer) const;

	bool AddNode(EKodNetworkNode Kind, uint32 Polity, uint32 Settlement, const FString& Name, uint32* OutId = nullptr);
	bool Build(EKodNetworkEdge Kind, uint32 From, uint32 To, uint64 Capacity, uint32* OutId = nullptr);
	bool Expand(uint32 Edge, uint64 Capacity);
	bool SetOpen(uint32 Edge, bool bOpen);
	bool SetMaintenance(uint32 Edge, bool bMaintained);
	bool SetDemand(uint32 From, uint32 To, uint64 Amount);
	bool SetUtility(uint32 Node, EKodNetworkLayer Layer, uint64 Supply, uint64 Demand);
	bool AdvanceMonth(const FKodNetworkView& OpenPeriod);
	/** Adds a settlement node for each settlement of `Polity` not yet in the network; returns how many. */
	int32 AdoptSettlements(uint32 Polity, const FKodSettlementRegistry& Settlements);

	static FText EdgeName(EKodNetworkEdge Kind);
	static FText NodeName(EKodNetworkNode Kind);
	static FText LayerName(EKodNetworkLayer Layer);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	// Code by reference: callers pass the out_code variable the FFI call in the
	// same argument list writes; it is read only after both arguments are
	// evaluated, whatever the evaluation order (#244).
	bool Finish(EKodStatus Status, const uint32& Code);
	KodNetwork* Handle = nullptr;
	FText Message;
	FChanged Changed;
};
