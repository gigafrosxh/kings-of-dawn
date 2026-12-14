// F-28 (#38): treaty panel of the atlas (mockup f28): tabs Verträge, Bündnisse
// and Organisationen, "Übersicht / Auswahl", details (Vertrag, Parteien,
// Laufzeit, clauses, Status), actions "Klausel hinzufügen", "Partei einladen",
// "Austritt" and "Vertrag vorschlagen"; drafts edit title, term and clauses,
// proposals are ratified or refused. Every rule lives in kod-treaty
// (FKodTreatyRegistry); this file only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodStyle.h"
#include "KodTreatyRegistry.h"
#include "Widgets/Input/SEditableTextBox.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	/** Ended treaties shown in the overview. */
	constexpr int32 KodTrEndedShown = 4;
	/** Breaches shown. */
	constexpr int32 KodTrBreachesShown = 5;

	TSharedRef<STextBlock> KodTrNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodTrRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(160.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	/** "1936" or "1200 v. Chr.". */
	FText KodTrYear(int32 Year)
	{
		const FText Number = FText::AsNumber(FMath::Abs(Year), &FNumberFormattingOptions::DefaultNoGrouping());
		return Year < 0 ? FText::Format(LOCTEXT("TrBc", "{0} v. Chr."), Number) : Number;
	}

	/** Thousands as "1,2 Mio." or "800 Tsd."; nothing as "0". */
	FText KodTrMoney(int64 Thousand)
	{
		if (Thousand == 0)
		{
			return FText::AsNumber(0);
		}
		if (Thousand >= 1000)
		{
			FNumberFormattingOptions O;
			O.MinimumFractionalDigits = 1;
			O.MaximumFractionalDigits = 1;
			return FText::Format(LOCTEXT("TrMio", "{0} Mio."), FText::AsNumber(static_cast<double>(Thousand) / 1000.0, &O));
		}
		return FText::Format(LOCTEXT("TrTsd", "{0} Tsd."), FText::AsNumber(Thousand));
	}

	FText KodTrYears(int32 Years)
	{
		return Years == 0 ? LOCTEXT("TrIndefinite", "unbefristet")
			: FText::Format(LOCTEXT("TrYears", "{0} {0}|plural(one=Jahr,other=Jahre)"), FText::AsNumber(Years));
	}

	/** "Meinung +45 · Vertrauen 60 %". */
	FText KodTrRelation(const FKodTrParty& P)
	{
		FNumberFormattingOptions Signed;
		Signed.AlwaysSign = true;
		return FText::Format(LOCTEXT("TrRelation", "Meinung {0} · Vertrauen {1} %"), FText::AsNumber(P.Opinion, &Signed), FText::AsNumber(P.Trust));
	}

	bool KodTrOpen(const FKodTrTreaty& T)
	{
		return T.Status == FKodTreatyRegistry::Draft || T.Status == FKodTreatyRegistry::Ratifying || T.Status == FKodTreatyRegistry::InForce;
	}

	/** The own country still has to answer. */
	bool KodTrAwaiting(const FKodTreatyView& V, const FKodTrTreaty& T)
	{
		return T.Status == FKodTreatyRegistry::Ratifying && T.Open.Contains(V.Own);
	}
}

void SKodAtlasPanel::SetTreatyOpen(bool bOpen)
{
	FKodTreatyRegistry* Tr = ViewModel.IsValid() ? ViewModel->GetTreatyRegistry() : nullptr;
	CloseAllPanels();
	bTreaty = bOpen && Tr && Tr->IsValid();
	TreatyPicker = 0;
	TreatyNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetTreatyTab(uint8 Tab)
{
	TreatyTab = FMath::Min<uint8>(Tab, 2);
	TreatyPicker = 0;
	TreatyNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetTreatySelected() const
{
	FKodTreatyRegistry* Tr = ViewModel.IsValid() ? ViewModel->GetTreatyRegistry() : nullptr;
	if (!Tr)
	{
		return 0;
	}
	const FKodTreatyView V = Tr->View();
	const FKodTrTreaty* Sel = V.FindTreaty(TreatySelected);
	if (Sel && Sel->Includes(V.Own))
	{
		return TreatySelected;
	}
	for (const uint8 Status : {FKodTreatyRegistry::Ratifying, FKodTreatyRegistry::Draft, FKodTreatyRegistry::InForce})
	{
		for (const FKodTrTreaty& T : V.Treaties)
		{
			if (T.Status == Status && T.Organization == 0 && T.Includes(V.Own) && (Status != FKodTreatyRegistry::Ratifying || KodTrAwaiting(V, T)))
			{
				return T.Id;
			}
		}
	}
	return 0;
}

void SKodAtlasPanel::SelectTreaty(uint32 Treaty)
{
	TreatySelected = Treaty;
	TreatyPicker = 0;
	TreatyNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetTreatyAlliance() const
{
	FKodTreatyRegistry* Tr = ViewModel.IsValid() ? ViewModel->GetTreatyRegistry() : nullptr;
	if (!Tr)
	{
		return 0;
	}
	const FKodTreatyView V = Tr->View();
	if (V.FindAlliance(TreatyAllianceSelected))
	{
		return TreatyAllianceSelected;
	}
	for (const FKodTrAlliance& A : V.AllianceList)
	{
		if (!A.bEnded)
		{
			return A.Id;
		}
	}
	return V.AllianceList.Num() > 0 ? V.AllianceList[0].Id : 0;
}

void SKodAtlasPanel::SelectTreatyAlliance(uint32 Alliance)
{
	TreatyAllianceSelected = Alliance;
	TreatyNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::GetTreatyOrganization() const
{
	FKodTreatyRegistry* Tr = ViewModel.IsValid() ? ViewModel->GetTreatyRegistry() : nullptr;
	if (!Tr)
	{
		return 0;
	}
	const FKodTreatyView V = Tr->View();
	if (V.FindOrganization(TreatyOrganizationSelected))
	{
		return TreatyOrganizationSelected;
	}
	return V.Organizations.Num() > 0 ? V.Organizations[0].Id : 0;
}

void SKodAtlasPanel::SelectTreatyOrganization(uint32 Organization)
{
	TreatyOrganizationSelected = Organization;
	TreatyNote = FText::GetEmpty();
	Rebuild();
}

void SKodAtlasPanel::SetTreatyPicker(uint8 Picker)
{
	TreatyPicker = TreatyPicker == Picker ? 0 : FMath::Min<uint8>(Picker, 2);
	TreatyNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::NewTreatyDraft(uint8 Kind)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return 0;
	}
	const FKodTreatyView V = Tr->View();
	// The partner the own country likes most.
	const FKodTrParty* Best = nullptr;
	for (const FKodTrParty& P : V.Parties)
	{
		if (!P.bOwn && (!Best || P.Opinion + P.Trust > Best->Opinion + Best->Trust))
		{
			Best = &P;
		}
	}
	if (!Best)
	{
		TreatyNote = LOCTEXT("TrNoPartner", "Es gibt keinen Staat, mit dem sich ein Vertrag schließen ließe.");
		Rebuild();
		return 0;
	}
	const FText Title = Kind == FKodTreatyRegistry::Alliance
		? FText::Format(LOCTEXT("TrNewAlliance", "Bündnis mit {0}"), FText::FromString(Best->Name))
		: FText::Format(LOCTEXT("TrNewTitle", "Vertrag mit {0}"), FText::FromString(Best->Name));
	const uint32 Id = Tr->DraftTreaty(Title.ToString(), {V.Own, Best->Id}, 5);
	if (Id != 0 && Kind < FKodTreatyRegistry::KindCount)
	{
		Tr->AddClause(Id, Kind, FKodTreatyRegistry::DefaultValue(Kind), 0);
	}
	if (Id != 0)
	{
		TreatySelected = Id;
		TreatyTab = 0;
		TreatyNote = FText::Format(LOCTEXT("TrDrafted", "Entwurf „{0}“ angelegt."), Title);
	}
	else
	{
		TreatyNote = FText::GetEmpty();
	}
	TreatyPicker = 0;
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::AddTreatyClause(uint8 Kind)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const bool bOk = Tr && Tr->AddClause(GetTreatySelected(), Kind, FKodTreatyRegistry::DefaultValue(Kind), 0);
	TreatyNote = bOk ? FText::Format(LOCTEXT("TrClauseAdded", "Klausel „{0}“ hinzugefügt."), FKodTreatyRegistry::KindName(Kind)) : FText::GetEmpty();
	if (bOk)
	{
		TreatyPicker = 0;
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepTreatyClause(int32 Index, int32 Sign)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const FKodTreatyView V = Tr->View();
	const FKodTrTreaty* T = V.FindTreaty(GetTreatySelected());
	if (!T || !T->Clauses.IsValidIndex(Index))
	{
		return false;
	}
	const FKodTrClause& C = T->Clauses[Index];
	int64 Value = C.Value;
	switch (C.Kind)
	{
	case FKodTreatyRegistry::Trade: Value += Sign; break;
	case FKodTreatyRegistry::MembershipFee: Value += Sign * 100; break;
	case FKodTreatyRegistry::Rights: Value = (Value + FKodTreatyRegistry::RightCount + Sign) % FKodTreatyRegistry::RightCount; break;
	default: break;
	}
	const bool bOk = Tr->SetClause(T->Id, Index, Value, C.Years);
	TreatyNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepTreatyClauseYears(int32 Index, int32 Sign)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const FKodTreatyView V = Tr->View();
	const FKodTrTreaty* T = V.FindTreaty(GetTreatySelected());
	if (!T || !T->Clauses.IsValidIndex(Index))
	{
		return false;
	}
	const FKodTrClause& C = T->Clauses[Index];
	const bool bOk = Tr->SetClause(T->Id, Index, C.Value, FMath::Max(0, C.Years + Sign));
	TreatyNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RemoveTreatyClause(int32 Index)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const bool bOk = Tr && Tr->RemoveClause(GetTreatySelected(), Index);
	TreatyNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::InviteTreatyParty(uint32 Party)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const bool bOk = Tr && Tr->Invite(GetTreatySelected(), Party);
	TreatyNote = bOk ? FText::Format(LOCTEXT("TrInvited", "{0} eingeladen."), FText::FromString(Tr->View().PartyName(Party))) : FText::GetEmpty();
	if (bOk)
	{
		TreatyPicker = 0;
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepTreatyTerm(int32 Sign)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const FKodTreatyView V = Tr->View();
	const FKodTrTreaty* T = V.FindTreaty(GetTreatySelected());
	const bool bOk = T && Tr->SetTerm(T->Id, FMath::Clamp(T->Years + Sign, 0, 99));
	TreatyNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::SetTreatyTitle(const FString& Title)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const bool bOk = Tr && Tr->SetTitle(GetTreatySelected(), Title.TrimStartAndEnd());
	TreatyNote = FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ProposeTreaty()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const uint32 Id = GetTreatySelected();
	const bool bOk = Tr->Propose(Id);
	if (bOk)
	{
		const FKodTreatyView V = Tr->View();
		const FKodTrTreaty* T = V.FindTreaty(Id);
		TreatyNote = !T ? FText::GetEmpty()
			: T->Status == FKodTreatyRegistry::Rejected ? FText::Format(LOCTEXT("TrRejected", "„{0}“ wurde abgelehnt."), FText::FromString(T->Title))
			: FText::Format(LOCTEXT("TrProposed", "„{0}“ vorgeschlagen. Er gilt erst, wenn alle Parteien ratifiziert haben."), FText::FromString(T->Title));
	}
	else
	{
		TreatyNote = FText::GetEmpty();
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::RatifyTreaty(bool bApprove)
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const uint32 Id = GetTreatySelected();
	const bool bOk = Tr->Ratify(Id, bApprove);
	if (bOk)
	{
		const FKodTreatyView V = Tr->View();
		const FKodTrTreaty* T = V.FindTreaty(Id);
		TreatyNote = !T ? FText::GetEmpty()
			: T->Status == FKodTreatyRegistry::InForce ? FText::Format(LOCTEXT("TrInForceNote", "„{0}“ ist in Kraft."), FText::FromString(T->Title))
			: T->Status == FKodTreatyRegistry::Rejected ? FText::Format(LOCTEXT("TrRefusedNote", "„{0}“ abgelehnt."), FText::FromString(T->Title))
			: FText::Format(LOCTEXT("TrRatifiedNote", "Ratifiziert. Es fehlen noch {0}."), FText::AsNumber(T->Needed));
	}
	else
	{
		TreatyNote = FText::GetEmpty();
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::WithdrawTreaty()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const FKodTreatyView V = Tr->View();
	const FKodTrAlliance* A = TreatyTab == 1 ? V.FindAlliance(GetTreatyAlliance()) : nullptr;
	const uint32 Id = TreatyTab == 1 ? (A ? A->Treaty : 0) : GetTreatySelected();
	const bool bOk = Tr->Withdraw(Id);
	TreatyNote = bOk ? FText::Format(LOCTEXT("TrWithdrawn", "Gekündigt: „{0}“ endet für uns nach {1} {1}|plural(one=Jahr,other=Jahren) Frist."),
		FText::FromString(V.TreatyTitle(Id)), FText::AsNumber(V.NoticeYears)) : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::BreakTreaty()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const uint32 Id = GetTreatySelected();
	const bool bOk = Tr->Breach(Id, Tr->View().Own);
	if (bOk)
	{
		const FKodTreatyView V = Tr->View();
		const FKodTrTreaty* T = V.FindTreaty(Id);
		TreatyNote = T && T->Status == FKodTreatyRegistry::InForce
			? LOCTEXT("TrArbitrated", "Vertragsbruch vor dem Schiedsgericht: Wir zahlen Entschädigung, der Vertrag bleibt in Kraft.")
			: LOCTEXT("TrBrokenNote", "Vertragsbruch dokumentiert: Der Vertrag ist nichtig, die Partner vertrauen uns weniger.");
	}
	else
	{
		TreatyNote = FText::GetEmpty();
	}
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::DiscardTreaty()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const bool bOk = Tr && Tr->Discard(GetTreatySelected());
	TreatySelected = 0;
	TreatyNote = bOk ? LOCTEXT("TrDiscarded", "Entwurf verworfen.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ApplyTreatyMembership()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return false;
	}
	const uint32 Org = GetTreatyOrganization();
	const uint32 Id = Tr->ApplyMembership(Org);
	if (Id != 0)
	{
		const FKodTreatyView V = Tr->View();
		const FKodTrOrganization* O = V.FindOrganization(Org);
		const FKodTrTreaty* T = V.FindTreaty(Id);
		TreatyNote = O && O->HasMember(V.Own) ? FText::Format(LOCTEXT("TrJoined", "Aufgenommen in {0}."), FText::FromString(O->Name))
			: T && T->Status == FKodTreatyRegistry::Rejected ? LOCTEXT("TrApplyRejected", "Der Antrag fand keine Mehrheit.")
			: LOCTEXT("TrApplied", "Beitritt beantragt; die Mitglieder entscheiden.");
	}
	else
	{
		TreatyNote = FText::GetEmpty();
	}
	Rebuild();
	return Id != 0;
}

bool SKodAtlasPanel::LeaveTreatyOrganization()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const bool bOk = Tr && Tr->LeaveOrganization(GetTreatyOrganization());
	TreatyNote = bOk ? LOCTEXT("TrLeft", "Ausgetreten.") : FText::GetEmpty();
	Rebuild();
	return bOk;
}

uint32 SKodAtlasPanel::FoundTreatyOrganization()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	if (!Tr)
	{
		return 0;
	}
	const FKodTreatyView V = Tr->View();
	// "Bund 1", "Bund 2", ...: the first free name.
	FString Name;
	for (int32 N = 1; N < 100; ++N)
	{
		Name = FText::Format(LOCTEXT("TrOrgName", "Staatenbund {0}"), FText::AsNumber(N)).ToString();
		if (!V.Organizations.ContainsByPredicate([&Name](const FKodTrOrganization& O) { return O.Name == Name; }))
		{
			break;
		}
	}
	const uint32 Id = Tr->FoundOrganization(Name, FKodTreatyRegistry::General, 500, 666);
	if (Id != 0)
	{
		TreatyOrganizationSelected = Id;
		TreatyNote = FText::Format(LOCTEXT("TrOrgFounded", "{0} gegründet."), FText::FromString(Name));
	}
	else
	{
		TreatyNote = FText::GetEmpty();
	}
	Rebuild();
	return Id;
}

TArray<TPair<FText, FText>> SKodAtlasPanel::GetTreatyDetails() const
{
	TArray<TPair<FText, FText>> Rows;
	FKodTreatyRegistry* Tr = ViewModel.IsValid() ? ViewModel->GetTreatyRegistry() : nullptr;
	if (!Tr)
	{
		return Rows;
	}
	const FKodTreatyView V = Tr->View();
	const FKodTrTreaty* T = V.FindTreaty(GetTreatySelected());
	if (!T)
	{
		return Rows;
	}
	Rows.Add({LOCTEXT("TrDTreaty", "Vertrag"), FText::FromString(T->Title)});
	Rows.Add({LOCTEXT("TrDParties", "Parteien"), FText::FromString(V.PartyNames(T->Parties))});
	FText Term = KodTrYears(T->Years);
	if (T->bUntil)
	{
		Term = FText::Format(LOCTEXT("TrTermUntil", "{0} (bis {1})"), Term, KodTrYear(T->Until));
	}
	Rows.Add({LOCTEXT("TrDTerm", "Laufzeit"), Term});
	for (const FKodTrClause& C : T->Clauses)
	{
		FText Value = FKodTreatyRegistry::ClauseText(C);
		if (C.bEnded && T->Status == FKodTreatyRegistry::InForce)
		{
			Value = FText::Format(LOCTEXT("TrClauseEnded", "{0} · ausgelaufen"), Value);
		}
		else if (C.Years > 0)
		{
			Value = C.bEnds ? FText::Format(LOCTEXT("TrClauseUntil", "{0} · bis {1}"), Value, KodTrYear(C.Ends))
				: FText::Format(LOCTEXT("TrClauseYears", "{0} · {1}"), Value, KodTrYears(C.Years));
		}
		Rows.Add({FKodTreatyRegistry::KindName(C.Kind), Value});
	}
	FText Status = FKodTreatyRegistry::StatusName(T->Status);
	if (T->Status == FKodTreatyRegistry::Ratifying)
	{
		Status = KodTrAwaiting(V, *T) ? FText::Format(LOCTEXT("TrStatusAwait", "{0} · wartet auf uns"), Status)
			: FText::Format(LOCTEXT("TrStatusNeed", "{0} · noch {1} offen"), Status, FText::AsNumber(T->Needed));
	}
	else if (T->Status == FKodTreatyRegistry::InForce && T->bSince)
	{
		Status = FText::Format(LOCTEXT("TrStatusSince", "{0} seit {1}"), Status, KodTrYear(T->Since));
	}
	else if (T->bEnded && T->Status != FKodTreatyRegistry::Draft)
	{
		Status = FText::Format(LOCTEXT("TrStatusEnded", "{0} ({1})"), Status, KodTrYear(T->Ended));
	}
	Rows.Add({LOCTEXT("TrDStatus", "Status"), Status});
	return Rows;
}

TSharedRef<SWidget> SKodAtlasPanel::BuildTreatyPanel()
{
	FKodTreatyRegistry* Tr = ViewModel->GetTreatyRegistry();
	const FKodTreatyView V = Tr->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("TrTitle", "Verträge & Bündnisse")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetTreatyOpen(false); })]
		]
	];
	// Tabs (mockup: Verträge, Bündnisse, Organisationen).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("TrTabTreaties", "Verträge"), LOCTEXT("TrTabAlliances", "Bündnisse"), LOCTEXT("TrTabOrgs", "Organisationen")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetTreatyTab(Index); }, TreatyTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodTrNote(V.Error, true)];
		return Box;
	}

	// A row with a value and one button.
	auto ButtonRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, const FText& Button, TFunction<void()> OnClick, bool bEnabled = true, bool bWarn = false, const FText& Tip = FText::GetEmpty())
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodTrRow(Label, Value, bWarn, 150.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(Button, MoveTemp(OnClick), false, bEnabled, Tip)]
		];
	};
	// A row with a value and two step buttons (− / +).
	auto StepRow = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Value, TFunction<void()> Minus, TFunction<void()> Plus)
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodTrRow(Label, Value, false, 120.f)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("TrMinus", "−"), MoveTemp(Minus))]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(2.f, 0.f, 0.f, 0.f)[MakeButton(LOCTEXT("TrPlus", "+"), MoveTemp(Plus))]
		];
	};
	// A full-width selectable entry with a status on the right.
	auto Entry = [this](const TSharedRef<SVerticalBox>& Into, const FText& Label, const FText& Status, bool bSelected, bool bWarn, TFunction<void()> OnClick)
	{
		Into->AddSlot().AutoHeight().Padding(0.f, 1.f)
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[MakeButton(Label, MoveTemp(OnClick), bSelected)]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f, 2.f, 0.f)
			[SNew(SBox).WidthOverride(110.f)[SNew(STextBlock).Text(Status).Font(KodStyle::Font(10)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::TextDim).Justification(ETextJustify::Right)]]
		];
	};

	const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	int32 ActionCount = 0;
	auto Action = [this, &Actions, &ActionCount](const FText& Label, TFunction<void()> OnClick, bool bEnabled, const FText& Tip, bool bActive = false)
	{
		Actions->AddSlot(ActionCount % 2, ActionCount / 2)[MakeButton(Label, MoveTemp(OnClick), bActive, bEnabled, Tip)];
		++ActionCount;
	};
	TSharedPtr<SWidget> Bottom;

	if (TreatyTab == 0)
	{
		const uint32 Selected = GetTreatySelected();
		const FKodTrTreaty* T = V.FindTreaty(Selected);
		// Overview: open treaties of the own country, the newest ended ones below. Accession treaties
		// belong to the organizations tab and are not counted as treaties.
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		int32 Ended = 0;
		for (const FKodTrTreaty& X : V.Treaties)
		{
			if (X.Organization != 0 || !X.Includes(V.Own) || (!KodTrOpen(X) && Ended++ >= KodTrEndedShown))
			{
				continue;
			}
			const bool bAwait = KodTrAwaiting(V, X);
			Entry(List, FText::FromString(X.Title), bAwait ? LOCTEXT("TrAwaitShort", "Antwort fällig") : FKodTreatyRegistry::StatusName(X.Status),
				X.Id == Selected, bAwait || X.Status == FKodTreatyRegistry::Broken, [this, Id = X.Id]() { SelectTreaty(Id); });
		}
		if (List->NumSlots() == 0)
		{
			List->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoTreaty", "Noch kein Vertrag. Lege unter „Neuer Entwurf“ einen an."))];
		}
		List->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrPartners", "In Kraft / Partner"),
			FText::Format(LOCTEXT("TrPartnersValue", "{0} / {1}"), FText::AsNumber(V.InForce), FText::AsNumber(V.Partners)))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrOverview", "Übersicht / Auswahl"), List)];

		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (const TPair<FText, FText>& Row : GetTreatyDetails())
		{
			Details->AddSlot().AutoHeight()[KodTrRow(Row.Key, Row.Value)];
		}
		if (!T)
		{
			Details->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoSelection", "Kein Vertrag ausgewählt."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrDetails", "Details"), Details)];

		const bool bDraft = T && T->Status == FKodTreatyRegistry::Draft;
		const bool bInForce = T && T->Status == FKodTreatyRegistry::InForce;
		const bool bAwait = T && KodTrAwaiting(V, *T);
		const bool bLeaving = T && T->Leaving.ContainsByPredicate([&V](const TPair<uint32, int32>& L) { return L.Key == V.Own; });

		if (bDraft)
		{
			// Draft: title, term and clauses (mockup: Vertragstitel, Klauseln, Laufzeit).
			const TSharedRef<SVerticalBox> Edit = SNew(SVerticalBox);
			Edit->AddSlot().AutoHeight().Padding(2.f, 2.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 8.f, 0.f)
				[SNew(STextBlock).Text(LOCTEXT("TrTitleLabel", "Vertragstitel")).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
				+ SHorizontalBox::Slot().FillWidth(1.f)
				[
					SNew(SEditableTextBox).Text(FText::FromString(T->Title)).Font(KodStyle::Font(10))
					.OnTextCommitted_Lambda([this, Old = T->Title](const FText& Text, ETextCommit::Type Type)
					{
						if (Type != ETextCommit::OnCleared && Text.ToString() != Old)
						{
							SetTreatyTitle(Text.ToString());
						}
					})
				]
			];
			StepRow(Edit, LOCTEXT("TrTermLabel", "Laufzeit"), KodTrYears(T->Years), [this]() { StepTreatyTerm(-1); }, [this]() { StepTreatyTerm(1); });
			for (int32 Index = 0; Index < T->Clauses.Num(); ++Index)
			{
				const FKodTrClause& C = T->Clauses[Index];
				const bool bValue = C.Kind == FKodTreatyRegistry::Trade || C.Kind == FKodTreatyRegistry::MembershipFee || C.Kind == FKodTreatyRegistry::Rights;
				if (bValue)
				{
					StepRow(Edit, FKodTreatyRegistry::KindName(C.Kind), FKodTreatyRegistry::ClauseText(C),
						[this, Index]() { StepTreatyClause(Index, -1); }, [this, Index]() { StepTreatyClause(Index, 1); });
				}
				StepRow(Edit, bValue ? LOCTEXT("TrClauseTerm", "· Dauer") : FKodTreatyRegistry::KindName(C.Kind),
					C.Years > 0 ? KodTrYears(C.Years) : LOCTEXT("TrClauseWhole", "ganze Laufzeit"),
					[this, Index]() { StepTreatyClauseYears(Index, -1); }, [this, Index]() { StepTreatyClauseYears(Index, 1); });
				ButtonRow(Edit, FText::GetEmpty(), FText::GetEmpty(), LOCTEXT("TrRemove", "Entfernen"), [this, Index]() { RemoveTreatyClause(Index); });
			}
			if (T->Clauses.Num() == 0)
			{
				Edit->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoClause", "Noch keine Klausel. Ein Vertrag braucht mindestens eine."), true)];
			}
			// Expected answers.
			for (const FKodTrForecast& F : T->Forecast)
			{
				Edit->AddSlot().AutoHeight()[KodTrRow(FText::FromString(V.PartyName(F.Party)),
					F.bWilling ? LOCTEXT("TrWilling", "Zustimmung erwartet") : LOCTEXT("TrUnwilling", "Ablehnung erwartet"), !F.bWilling)];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrEdit", "Entwurf · Klauseln"), Edit)];

			if (TreatyPicker == 1)
			{
				const TSharedRef<SVerticalBox> Pick = SNew(SVerticalBox);
				for (const FKodTrKind& K : V.Kinds)
				{
					const bool bPresent = K.Kind != FKodTreatyRegistry::Rights && T->FindClause(K.Kind) != nullptr;
					const FText Value = !K.bAllowed ? FText::Format(LOCTEXT("TrKindSince", "erst ab {0}"), KodTrYear(K.Since))
						: bPresent ? LOCTEXT("TrKindPresent", "schon im Vertrag") : FText::GetEmpty();
					ButtonRow(Pick, FKodTreatyRegistry::KindName(K.Kind), Value, LOCTEXT("TrAdd", "Hinzufügen"),
						[this, Kind = K.Kind]() { AddTreatyClause(Kind); }, K.bAllowed && !bPresent, !K.bAllowed);
				}
				Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrPickClause", "Klausel hinzufügen"), Pick)];
			}
			else if (TreatyPicker == 2)
			{
				const TSharedRef<SVerticalBox> Pick = SNew(SVerticalBox);
				for (const FKodTrParty& P : V.Parties)
				{
					if (!T->Includes(P.Id))
					{
						ButtonRow(Pick, FText::FromString(P.Name), KodTrRelation(P), LOCTEXT("TrInvite", "Einladen"), [this, Id = P.Id]() { InviteTreatyParty(Id); },
							true, P.Opinion < 0);
					}
				}
				if (Pick->NumSlots() == 0)
				{
					Pick->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrAllInvited", "Alle Staaten sind schon Partei."))];
				}
				Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrPickParty", "Partei einladen"), Pick)];
			}
		}
		else if (T)
		{
			// Ratification and relations of the parties.
			const TSharedRef<SVerticalBox> Parties = SNew(SVerticalBox);
			for (const uint32 P : T->Parties)
			{
				const FKodTrAnswer* A = T->Ratifications.FindByPredicate([P](const FKodTrAnswer& X) { return X.Party == P; });
				FText Answer = !A ? LOCTEXT("TrOpenAnswer", "offen") : A->bApproved ? FText::Format(LOCTEXT("TrApprovedIn", "ratifiziert {0}"), KodTrYear(A->Year))
					: FText::Format(LOCTEXT("TrRefusedIn", "abgelehnt {0}"), KodTrYear(A->Year));
				const FKodTrParty* Party = V.FindParty(P);
				if (Party && !Party->bOwn)
				{
					Answer = FText::Format(LOCTEXT("TrAnswerRel", "{0} · {1}"), Answer, KodTrRelation(*Party));
				}
				const TPair<uint32, int32>* Leave = T->Leaving.FindByPredicate([P](const TPair<uint32, int32>& L) { return L.Key == P; });
				if (Leave)
				{
					Answer = FText::Format(LOCTEXT("TrLeavingIn", "{0} · tritt {1} aus"), Answer, KodTrYear(Leave->Value));
				}
				Parties->AddSlot().AutoHeight()[KodTrRow(FText::FromString(V.PartyName(P)), Answer, A && !A->bApproved, 240.f)];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrRatification", "Ratifikation und Beziehungen"), Parties)];
		}

		// Actions (mockup: Klausel hinzufügen, Partei einladen, Austritt).
		Action(LOCTEXT("TrAddClause", "Klausel hinzufügen"), [this]() { SetTreatyPicker(1); }, bDraft,
			bDraft ? FText::GetEmpty() : LOCTEXT("TrOnlyDraft", "Nur im Entwurf"), TreatyPicker == 1);
		Action(LOCTEXT("TrInviteParty", "Partei einladen"), [this]() { SetTreatyPicker(2); }, bDraft,
			bDraft ? FText::GetEmpty() : LOCTEXT("TrOnlyDraft2", "Nur im Entwurf"), TreatyPicker == 2);
		Action(LOCTEXT("TrWithdraw", "Austritt"), [this]() { WithdrawTreaty(); }, bInForce && !bLeaving && T->Organization == 0,
			FText::Format(LOCTEXT("TrWithdrawTip", "Kündigung mit {0} {0}|plural(one=Jahr,other=Jahren) Frist"), FText::AsNumber(V.NoticeYears)));
		Action(LOCTEXT("TrNewDraft", "Neuer Entwurf"), [this]() { NewTreatyDraft(FKodTreatyRegistry::KindCount); }, true, LOCTEXT("TrNewDraftTip", "Neuer Vertrag mit dem Staat, zu dem die Beziehung am besten ist"));
		if (bAwait)
		{
			Action(LOCTEXT("TrRefuse", "Ablehnen"), [this]() { RatifyTreaty(false); }, true, LOCTEXT("TrRefuseTip", "Der Vertrag tritt nicht in Kraft."));
		}
		if (bDraft)
		{
			Action(LOCTEXT("TrDiscard", "Entwurf verwerfen"), [this]() { DiscardTreaty(); }, true, FText::GetEmpty());
		}
		if (bInForce && T->Organization == 0)
		{
			const bool bArb = T->Clauses.ContainsByPredicate([](const FKodTrClause& C) { return C.Kind == FKodTreatyRegistry::Arbitration && C.bActive; });
			Action(LOCTEXT("TrBreak", "Vertrag brechen"), [this]() { BreakTreaty(); }, true,
				bArb ? LOCTEXT("TrBreakArbTip", "Ein Schiedsgericht spricht den Partnern Entschädigung zu.")
					: LOCTEXT("TrBreakTip", "Der Vertrag wird nichtig; Partner und andere Staaten vertrauen uns weniger."));
		}

		// Documented breaches.
		const TSharedRef<SVerticalBox> Breaches = SNew(SVerticalBox);
		for (int32 Index = V.BreachList.Num() - 1; Index >= 0 && Breaches->NumSlots() < KodTrBreachesShown; --Index)
		{
			const FKodTrBreach& B = V.BreachList[Index];
			const FText Label = FText::Format(LOCTEXT("TrBreachLabel", "{0}: {1}"), KodTrYear(B.Year), FText::FromString(V.PartyName(B.Party)));
			const FText Value = B.bArbitrated
				? FText::Format(LOCTEXT("TrBreachArb", "{0} · Schiedsspruch {1}"), FText::FromString(V.TreatyTitle(B.Treaty)), KodTrMoney(B.Compensation))
				: FText::Format(LOCTEXT("TrBreachVoid", "{0} · nichtig"), FText::FromString(V.TreatyTitle(B.Treaty)));
			Breaches->AddSlot().AutoHeight()[KodTrRow(Label, Value, !B.bArbitrated, 240.f)];
		}
		if (Breaches->NumSlots() == 0)
		{
			Breaches->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoBreach", "Kein Vertragsbruch."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrBreaches", "Vertragsbrüche"), Breaches)];

		// Bottom: "Vertrag vorschlagen" (mockup) or "Ratifizieren" for an offer.
		if (bAwait)
		{
			Bottom = MakeButton(LOCTEXT("TrRatify", "Ratifizieren"), [this]() { RatifyTreaty(true); }, false, true,
				LOCTEXT("TrRatifyTip", "Der Vertrag gilt, sobald alle nötigen Parteien ratifiziert haben."));
		}
		else
		{
			const bool bCan = bDraft && T->Clauses.Num() > 0;
			Bottom = MakeButton(LOCTEXT("TrPropose", "Vertrag vorschlagen"), [this]() { ProposeTreaty(); }, false, bCan,
				bCan ? LOCTEXT("TrProposeTip", "Die Partner antworten sofort; danach ratifiziert das eigene Land.")
					: LOCTEXT("TrProposeNo", "Nur ein Entwurf mit mindestens einer Klausel lässt sich vorschlagen."));
		}
	}
	else if (TreatyTab == 1)
	{
		const uint32 Selected = GetTreatyAlliance();
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodTrAlliance& A : V.AllianceList)
		{
			Entry(List, FText::FromString(A.Name), A.bEnded ? FText::Format(LOCTEXT("TrAllEnded", "beendet {0}"), KodTrYear(A.Ended)) : LOCTEXT("TrAllActive", "aktiv"),
				A.Id == Selected, false, [this, Id = A.Id]() { SelectTreatyAlliance(Id); });
		}
		if (V.AllianceList.Num() == 0)
		{
			List->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoAlliance", "Kein Bündnis. Ein Vertrag mit Bündnisklausel bildet eines."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrOverview2", "Übersicht / Auswahl"), List)];

		const FKodTrAlliance* A = V.FindAlliance(Selected);
		const FKodTrTreaty* T = A ? V.FindTreaty(A->Treaty) : nullptr;
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		if (A)
		{
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDAlliance", "Bündnis"), FText::FromString(A->Name))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDMembers", "Mitglieder"), FText::FromString(V.PartyNames(A->Members)))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDSince", "Seit"), KodTrYear(A->Since))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDBasis", "Vertrag"), FText::FromString(V.TreatyTitle(A->Treaty)))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDStatus2", "Status"), A->bEnded
				? FText::Format(LOCTEXT("TrAllEndedIn", "beendet {0}"), KodTrYear(A->Ended)) : LOCTEXT("TrAllActive2", "aktiv"), A->bEnded)];
			for (const uint32 M : A->Members)
			{
				const FKodTrParty* P = V.FindParty(M);
				if (P && !P->bOwn)
				{
					Details->AddSlot().AutoHeight()[KodTrRow(FText::FromString(P->Name), KodTrRelation(*P), P->Opinion < 0)];
				}
			}
		}
		else
		{
			Details->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoAllianceSel", "Kein Bündnis ausgewählt."))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrDetails2", "Details"), Details)];
		const bool bCanLeave = A && !A->bEnded && A->Members.Contains(V.Own) && T && T->Status == FKodTreatyRegistry::InForce
			&& !T->Leaving.ContainsByPredicate([&V](const TPair<uint32, int32>& L) { return L.Key == V.Own; });
		Action(LOCTEXT("TrWithdraw2", "Austritt"), [this]() { WithdrawTreaty(); }, bCanLeave,
			FText::Format(LOCTEXT("TrWithdrawTip2", "Kündigung mit {0} {0}|plural(one=Jahr,other=Jahren) Frist"), FText::AsNumber(V.NoticeYears)));
		Action(LOCTEXT("TrShowTreaty", "Vertrag zeigen"), [this, Id = A ? A->Treaty : 0]() { TreatySelected = Id; SetTreatyTab(0); }, A != nullptr, FText::GetEmpty());
		Bottom = MakeButton(LOCTEXT("TrNewAllianceButton", "Bündnis entwerfen"), [this]() { NewTreatyDraft(FKodTreatyRegistry::Alliance); }, false, true,
			LOCTEXT("TrNewAllianceTip", "Neuer Entwurf mit Bündnisklausel"));
	}
	else
	{
		const uint32 Selected = GetTreatyOrganization();
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodTrOrganization& O : V.Organizations)
		{
			Entry(List, FText::FromString(O.Name), O.HasMember(V.Own) ? LOCTEXT("TrMember", "Mitglied") : O.bPending ? LOCTEXT("TrPendingShort", "Antrag läuft") : LOCTEXT("TrNoMember", "kein Mitglied"),
				O.Id == Selected, false, [this, Id = O.Id]() { SelectTreatyOrganization(Id); });
		}
		if (V.Organizations.Num() == 0)
		{
			List->AddSlot().AutoHeight()[KodTrNote(V.bOrganizationsAllowed ? LOCTEXT("TrNoOrg", "Keine internationale Organisation.")
				: FText::Format(LOCTEXT("TrNoOrgEra", "Internationale Organisationen gibt es erst ab {0}."), KodTrYear(V.OrganizationSince)))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrOverview3", "Übersicht / Auswahl"), List)];

		const FKodTrOrganization* O = V.FindOrganization(Selected);
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		if (O)
		{
			TArray<uint32> Members;
			for (const FKodTrMember& M : O->Members)
			{
				Members.Add(M.Party);
			}
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDOrg", "Organisation"), FText::FromString(O->Name))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDPurpose", "Zweck"), FKodTreatyRegistry::PurposeName(O->Purpose))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDOrgMembers", "Mitglieder"), FText::FromString(V.PartyNames(Members)))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDFee", "Beitrag"), FText::Format(LOCTEXT("TrPerYear", "{0} / Jahr"), KodTrMoney(O->Fee)))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDAdmission", "Aufnahme"),
				FText::Format(LOCTEXT("TrAdmissionValue", "{0} von {1} Mitgliedern"), FText::AsNumber(O->Needed), FText::AsNumber(O->Members.Num())))];
			Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDFounded", "Gegründet"), KodTrYear(O->Founded))];
			const FKodTrMember* Own = O->Members.FindByPredicate([&V](const FKodTrMember& M) { return M.Party == V.Own; });
			if (Own)
			{
				Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDPaid", "Eigene Beiträge bisher"), KodTrMoney(Own->Paid))];
			}
		}
		else
		{
			Details->AddSlot().AutoHeight()[KodTrNote(LOCTEXT("TrNoOrgSel", "Keine Organisation ausgewählt."))];
		}
		Details->AddSlot().AutoHeight()[KodTrRow(LOCTEXT("TrDFees", "Beiträge aller Verträge"), FText::Format(LOCTEXT("TrPerYear2", "{0} / Jahr"), KodTrMoney(V.Fees)))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrDetails3", "Details"), Details)];

		// Applications of other states waiting for the own vote.
		const TSharedRef<SVerticalBox> Votes = SNew(SVerticalBox);
		for (const FKodTrTreaty& X : V.Treaties)
		{
			if (X.Organization != 0 && KodTrAwaiting(V, X) && X.Parties.Num() > 0 && X.Parties[0] != V.Own)
			{
				Votes->AddSlot().AutoHeight().Padding(0.f, 1.f)
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)[KodTrRow(FText::FromString(X.Title), FText::GetEmpty())]
					+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f)[MakeButton(LOCTEXT("TrYes", "Zustimmen"), [this, Id = X.Id]() { const uint32 Prev = TreatySelected; TreatySelected = Id; RatifyTreaty(true); TreatySelected = Prev; })]
					+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)[MakeButton(LOCTEXT("TrNo", "Ablehnen"), [this, Id = X.Id]() { const uint32 Prev = TreatySelected; TreatySelected = Id; RatifyTreaty(false); TreatySelected = Prev; })]
				];
			}
		}
		if (Votes->NumSlots() > 0)
		{
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrVotes", "Beitrittsanträge"), Votes)];
		}
		const bool bMember = O && O->HasMember(V.Own);
		Action(LOCTEXT("TrLeaveOrg", "Austritt"), [this]() { LeaveTreatyOrganization(); }, bMember, LOCTEXT("TrLeaveOrgTip", "Sofort; Beiträge entfallen."));
		Action(LOCTEXT("TrFoundOrg", "Organisation gründen"), [this]() { FoundTreatyOrganization(); }, V.bOrganizationsAllowed,
			V.bOrganizationsAllowed ? LOCTEXT("TrFoundOrgTip", "Staatenbund mit Zweidrittelmehrheit für die Aufnahme")
				: FText::Format(LOCTEXT("TrFoundOrgEra", "Erst ab {0}"), KodTrYear(V.OrganizationSince)));
		const bool bCanApply = O && !bMember && !O->bPending;
		Bottom = MakeButton(LOCTEXT("TrApply", "Beitritt beantragen"), [this]() { ApplyTreatyMembership(); }, false, bCanApply,
			!O ? FText::GetEmpty() : bMember ? LOCTEXT("TrApplyMember", "Schon Mitglied")
				: O->bPending ? LOCTEXT("TrApplyPending", "Der Antrag läuft schon")
				: FText::Format(LOCTEXT("TrApplyTip", "{0} von {1} Mitgliedern müssen zustimmen."), FText::AsNumber(O->Needed), FText::AsNumber(O->Members.Num())));
	}

	Box->AddSlot().AutoHeight()[Section(LOCTEXT("TrActions", "Aktionen"), Actions)];
	const FText Message = !TreatyNote.IsEmpty() ? TreatyNote : Tr->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodTrNote(Message, TreatyNote.IsEmpty())];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodTrNote(LOCTEXT("TrInconsistent", "Die Vertragsdaten sind widersprüchlich."), true)];
	}
	if (Bottom.IsValid())
	{
		Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)[Bottom.ToSharedRef()];
	}
	return Box;
}

#undef LOCTEXT_NAMESPACE
