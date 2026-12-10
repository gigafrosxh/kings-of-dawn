#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodDiplomacy;

// Tags and keys from kod_ffi.h (kod_diplomacy_*).
enum class EKodDiplomaticStatus : uint8 { NoRelations, Hostile, Crisis, Tense, Neutral, Cordial, Friendly };
enum class EKodTradeInterest : uint8 { None, Low, Medium, High };
enum class EKodTreatyBlock : uint8 { None, NoRelations, NotRecognized, Crisis, Hostile };
enum class EKodProposalStatus : uint8 { Open, Accepted, Rejected, Withdrawn, Countered, Expired };
enum class EKodTermKind : uint8 { Recognize, Relations, Embassy, Trade, DropClaim };
enum class EKodTermSide : uint8 { Proposer, Addressee };

struct FKodDiplomacyTerm
{
	EKodTermKind Kind = EKodTermKind::Relations;
	EKodTermSide Side = EKodTermSide::Proposer;
	uint32 Region = 0;
};

struct FKodEmbassyInfo
{
	bool bOpen = false;
	uint32 Envoy = 0;
	int32 SinceYear = 0;
	int32 SinceMonth = 0;
};

struct FKodClaimInfo
{
	TArray<uint32> Regions;
	uint8 Tension = 0;
};

/** One partner of the viewing polity. "Out" is viewer → partner, "In" partner → viewer. */
struct FKodDiplomacyPartner
{
	uint32 Partner = 0;
	int32 Opinion = 0;
	uint8 Trust = 0;
	bool bRelations = false;
	bool bTradeAgreement = false;
	EKodDiplomaticStatus Status = EKodDiplomaticStatus::NoRelations;
	uint32 TradeFactor = 0; // Permille.
	EKodTradeInterest TradeInterest = EKodTradeInterest::None;
	EKodTreatyBlock TreatyBlock = EKodTreatyBlock::None;
	bool bRecognizes = false;
	bool bRecognizedBy = false;
	bool bAccreditedOut = false;
	bool bAccreditedIn = false;
	uint8 Tension = 0;
	FKodEmbassyInfo EmbassyOut;
	FKodEmbassyInfo EmbassyIn;
	FKodClaimInfo ClaimOut;
	FKodClaimInfo ClaimIn;
};

struct FKodDiplomacyProposal
{
	uint32 Id = 0;
	uint32 From = 0;
	uint32 To = 0;
	uint32 Negotiation = 0;
	uint32 Counters = 0;
	int32 CreatedYear = 0;
	int32 CreatedMonth = 0;
	EKodProposalStatus Status = EKodProposalStatus::Open;
	/** Only the addressee gives something (#260). */
	bool bDemand = false;
	TArray<FKodDiplomacyTerm> Terms;
};

/** Read-only snapshot of the Rust diplomacy registry for one polity. */
struct FKodDiplomacyView
{
	FText Error;
	int32 Year = 0;
	int32 Month = 0;
	bool bSandbox = false;
	bool bEmbassiesAvailable = false;
	int32 EmbassyYear = 0;
	uint32 Polity = 0;
	TArray<FKodDiplomacyPartner> Partners;
	TArray<FKodDiplomacyProposal> Proposals;

	const FKodDiplomacyPartner* FindPartner(uint32 Id) const { return Partners.FindByPredicate([Id](const FKodDiplomacyPartner& P) { return P.Partner == Id; }); }
	const FKodDiplomacyProposal* FindProposal(uint32 Id) const { return Proposals.FindByPredicate([Id](const FKodDiplomacyProposal& P) { return P.Id == Id; }); }
};

/** Owns the standalone Rust diplomacy registry (F-27) and forwards its commands. */
class KINGSOFDAWNSIMULATION_API FKodDiplomacyRegistry
{
public:
	FKodDiplomacyRegistry() = default;
	~FKodDiplomacyRegistry();
	FKodDiplomacyRegistry(const FKodDiplomacyRegistry&) = delete;
	FKodDiplomacyRegistry& operator=(const FKodDiplomacyRegistry&) = delete;

	bool Create(int32 Year, bool bSandbox = false);
	bool CreateFixture();
	FKodDiplomacyView View(uint32 Polity) const;

	bool SetRecognition(uint32 By, uint32 Target, bool bRecognized);
	bool SeverRelations(uint32 By, uint32 Partner);
	bool OpenEmbassy(uint32 By, uint32 Host, uint32 Envoy);
	bool CloseEmbassy(uint32 By, uint32 Sender, uint32 Host);
	bool RaiseDispute(uint32 By, uint32 Against, uint32 Region);
	/** Submits a proposal; `Counters` = 0 for a first offer. Binds nobody until accepted. */
	bool Propose(uint32 By, uint32 To, const TArray<FKodDiplomacyTerm>& Terms, uint32 Counters = 0, uint32* OutId = nullptr);
	bool Respond(uint32 By, uint32 Proposal, bool bAccept);
	bool Withdraw(uint32 By, uint32 Proposal);
	bool AdvanceMonth(const FKodDiplomacyView& OpenPeriod);

	static FText StatusName(EKodDiplomaticStatus Status);
	static FText InterestName(EKodTradeInterest Interest);
	static FText BlockName(EKodTreatyBlock Block);
	static FText ProposalStatusName(EKodProposalStatus Status);
	/** Term text from the viewpoint of the proposal (e.g. "Anerkennung durch 2"). */
	static FText TermText(const FKodDiplomacyTerm& Term, uint32 From, uint32 To);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	// Code by reference: read only after the FFI call in the same argument
	// list wrote it (see FKodNetworkRegistry, #244).
	bool Finish(EKodStatus Status, const uint32& Code);
	KodDiplomacy* Handle = nullptr;
	FText Message;
	FChanged Changed;
};
