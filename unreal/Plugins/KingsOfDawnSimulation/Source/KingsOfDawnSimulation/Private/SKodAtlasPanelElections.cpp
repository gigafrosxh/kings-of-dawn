// F-11 (#21): parties and elections panel of the atlas (mockup f11):
// parliament (seat distribution, details, government, coalition building),
// parties (ideology, programme, campaign) and polls, plus the electoral law
// ("Wahl konfigurieren"). Every rule lives in kod-elections
// (FKodElectionsRegistry); this file only presents and forwards.
#include "SKodAtlasPanel.h"

#include "KodAtlasViewModel.h"
#include "KodElectionsRegistry.h"
#include "KodStyle.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SUniformGridPanel.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Text/STextBlock.h"

#define LOCTEXT_NAMESPACE "KodAtlas"

namespace
{
	/** Seat dots per row and the most dots drawn (larger parliaments: one dot per several seats). */
	constexpr int32 KodElDotsPerRow = 20;
	constexpr int32 KodElMaxDots = 400;

	/** Label and value; the value wraps at a fixed width so the panel never grows past the side panel. */
	TSharedRef<SWidget> KodElRow(const FText& Label, const FText& Value, bool bWarn = false, float WrapAt = 220.f)
	{
		return SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Top).Padding(2.f, 3.f)
			[SNew(STextBlock).Text(Label).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).WrapTextAt(150.f)]
			+ SHorizontalBox::Slot().FillWidth(1.f).HAlign(HAlign_Right).Padding(8.f, 3.f, 2.f, 3.f)
			[SNew(STextBlock).Text(Value).Font(KodStyle::Font(10, true)).ColorAndOpacity(bWarn ? KodStyle::Warning : KodStyle::Text)
				.WrapTextAt(WrapAt).Justification(ETextJustify::Right)];
	}

	TSharedRef<STextBlock> KodElNote(const FText& Text, bool bWarning = false)
	{
		return SNew(STextBlock).Text(Text).Font(KodStyle::Font(10))
			.ColorAndOpacity(bWarning ? KodStyle::Warning : KodStyle::TextDim).AutoWrapText(true).WrapTextAt(390.f);
	}

	FText KodElYear(int32 Year)
	{
		return FText::AsNumber(Year, &FNumberFormattingOptions::DefaultNoGrouping());
	}

	FText KodElPercent(int64 Part, int64 Whole)
	{
		FNumberFormattingOptions O;
		O.SetMinimumFractionalDigits(1).SetMaximumFractionalDigits(1);
		return FText::Format(LOCTEXT("ElPct", "{0} %"), FText::AsNumber(Whole > 0 ? static_cast<double>(Part) * 100.0 / static_cast<double>(Whole) : 0.0, &O));
	}

	int32 KodElPartyIndex(const FKodElectionsView& V, uint32 Party)
	{
		return V.Parties.IndexOfByPredicate([Party](const FKodElectionParty& P) { return P.Id == Party; });
	}

	TSharedRef<SWidget> KodElSwatch(const FLinearColor& Color, float Size = 10.f)
	{
		return SNew(SBox).WidthOverride(Size).HeightOverride(Size)
			[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(Color)];
	}

	/** Seats of a draft coalition in the last election. */
	int32 KodElDraftSeats(const FKodElectionsView& V, const TArray<uint32>& Draft)
	{
		int32 Seats = 0;
		for (uint32 P : Draft)
		{
			Seats += V.bHasLast ? V.Last.SeatsOf(P) : 0;
		}
		return Seats;
	}
}

void SKodAtlasPanel::SetElectionsOpen(bool bOpen)
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	CloseAllPanels();
	bElections = bOpen && El && El->IsValid();
	ElectionsNote = FText::GetEmpty();
	CoalitionDraft.Reset();
	Rebuild();
}

void SKodAtlasPanel::SetElectionsTab(uint8 Tab)
{
	ElectionsTab = FMath::Min<uint8>(Tab, 2);
	if (ElectionsTab == 2 && ElectionsPoll.Num() == 0)
	{
		RunElectionsPoll();
		return;
	}
	Rebuild();
}

uint32 SKodAtlasPanel::GetElectionsParty() const
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	if (!El)
	{
		return 0;
	}
	const FKodElectionsView V = El->View();
	if (V.FindParty(ElectionsParty))
	{
		return ElectionsParty;
	}
	const FKodElectionParty* Best = nullptr;
	for (const FKodElectionParty& P : V.Parties)
	{
		if (!Best || P.Seats > Best->Seats)
		{
			Best = &P;
		}
	}
	return Best ? Best->Id : 0;
}

void SKodAtlasPanel::SelectElectionsParty(uint32 Party)
{
	ElectionsParty = Party;
	ElectionsNote = FText::GetEmpty();
	Rebuild();
}

uint32 SKodAtlasPanel::FoundElectionsParty()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const FKodElectionsView V = El ? El->View() : FKodElectionsView();
	const FKodElectionParty* Base = V.FindParty(GetElectionsParty());
	const uint32 Ideology = Base ? Base->Ideology : (V.Ideologies.Num() > 0 ? V.Ideologies[0].Id : 0);
	const FKodIdeology* I = V.FindIdeology(Ideology);
	if (!El || !I)
	{
		ElectionsNote = LOCTEXT("ElNoIdeology", "Keine Ideologie, auf der eine Partei gründen könnte.");
		Rebuild();
		return 0;
	}
	// A free name: "Neue <Ideologie>-Partei", numbered if taken.
	FString Name = FString::Printf(TEXT("Neue Partei (%s)"), *I->Name);
	for (int32 N = 2; V.Parties.ContainsByPredicate([&Name](const FKodElectionParty& P) { return P.Name == Name; }); ++N)
	{
		Name = FString::Printf(TEXT("Neue Partei (%s) %d"), *I->Name, N);
	}
	const uint32 Id = El->FoundParty(Name, Ideology);
	if (Id != 0)
	{
		ElectionsParty = Id;
		ElectionsTab = 1;
	}
	ElectionsNote = Id != 0 ? FText::Format(LOCTEXT("ElFounded", "{0} gegründet; sie tritt bei der nächsten Wahl an."), FText::FromString(Name)) : El->GetMessage();
	Rebuild();
	return Id;
}

bool SKodAtlasPanel::ShiftElectionsProgram(int32 Axis, int32 Delta)
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const FKodElectionsView V = El ? El->View() : FKodElectionsView();
	const FKodElectionParty* P = V.FindParty(GetElectionsParty());
	if (!El || !P || Axis < 0 || Axis >= FKodElectionsRegistry::Axes || P->Program.Num() != FKodElectionsRegistry::Axes)
	{
		return false;
	}
	TArray<int32> Program = P->Program;
	Program[Axis] = FMath::Clamp(Program[Axis] + Delta, -100, 100);
	const bool bOk = El->SetProgram(P->Id, Program);
	ElectionsNote = bOk ? FText::Format(LOCTEXT("ElProgramSet", "Programm von {0}: {1} jetzt {2}."), FText::FromString(P->Name),
		FKodElectionsRegistry::AxisName(Axis), FText::AsNumber(Program[Axis])) : El->GetMessage();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepElectionsCampaign()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const FKodElectionsView V = El ? El->View() : FKodElectionsView();
	const FKodElectionParty* P = V.FindParty(GetElectionsParty());
	if (!El || !P)
	{
		return false;
	}
	const uint8 Next = P->Campaign >= 100 ? 0 : static_cast<uint8>(FMath::Min(100, (P->Campaign / 25 + 1) * 25));
	const bool bOk = El->Campaign(P->Id, Next);
	ElectionsNote = bOk ? FText::Format(LOCTEXT("ElCampaignSet", "Kampagne von {0}: {1} % bis zur nächsten Wahl."), FText::FromString(P->Name), FText::AsNumber(Next))
		: El->GetMessage();
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::CallElection()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	if (!El)
	{
		return false;
	}
	const bool bOk = El->Hold();
	const FKodElectionsView V = El->View();
	CoalitionDraft.Reset();
	ElectionsPoll.Reset();
	ElectionsNote = bOk ? FText::Format(LOCTEXT("ElHeld", "Wahl {0} abgehalten: Wahlbeteiligung {1}. Die Regierung muss neu gebildet werden."),
		KodElYear(V.Year), KodElPercent(V.Last.Votes, V.Last.Eligible)) : El->GetMessage();
	ElectionsTab = 0;
	Rebuild();
	return bOk;
}

void SKodAtlasPanel::ToggleCoalitionPartner(uint32 Party)
{
	if (CoalitionDraft.Contains(Party))
	{
		CoalitionDraft.Remove(Party);
	}
	else
	{
		CoalitionDraft.Add(Party);
	}
	ElectionsNote = FText::GetEmpty();
	Rebuild();
}

bool SKodAtlasPanel::FormCoalition()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	if (!El || CoalitionDraft.Num() == 0)
	{
		ElectionsNote = LOCTEXT("ElNoDraft", "Zuerst Parteien für die Koalition wählen; die erste führt.");
		Rebuild();
		return false;
	}
	const bool bFormed = El->ProposeCoalition(CoalitionDraft);
	const FKodElectionsView V = El->View();
	ElectionsNote = bFormed ? LOCTEXT("ElFormed", "Alle Partner stimmen zu: die Koalition regiert.")
		: !El->GetMessage().IsEmpty() ? El->GetMessage() : LOCTEXT("ElRefused", "Nicht alle Partner stimmen zu – keine Koalition.");
	if (bFormed)
	{
		CoalitionDraft.Reset();
	}
	Rebuild();
	return bFormed;
}

bool SKodAtlasPanel::DissolveElectionsCoalition()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const bool bOk = El && El->DissolveCoalition();
	ElectionsNote = bOk ? LOCTEXT("ElDissolved", "Die Regierung ist aufgelöst.") : El ? El->GetMessage() : FText::GetEmpty();
	Rebuild();
	return bOk;
}

void SKodAtlasPanel::RunElectionsPoll()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	ElectionsPoll.Reset();
	if (El)
	{
		++ElectionsPollSeed;
		const FKodElectionsView V = El->View();
		for (const FKodPartyCount& C : El->Poll(static_cast<uint64>(V.Year) * 1000003ull + ElectionsPollSeed))
		{
			ElectionsPoll.Add(TPair<uint32, int32>(C.Party, static_cast<int32>(C.Count)));
		}
	}
	ElectionsTab = 2;
	Rebuild();
}

void SKodAtlasPanel::SetElectionsConfig(bool bOpen)
{
	bElectionsConfig = bOpen;
	Rebuild();
}

namespace
{
	bool KodElLaw(FKodElectionsRegistry* El, FText& Note, TFunctionRef<void(FKodElectoralLaw&)> Change)
	{
		if (!El)
		{
			return false;
		}
		FKodElectoralLaw L = El->View().Law;
		Change(L);
		const bool bOk = El->SetLaw(L);
		Note = bOk ? FText::Format(LOCTEXT("ElLawSet", "Wahlgesetz: {0}, Sperrklausel {1} %, {2}."), FKodElectionsRegistry::SystemName(L.System),
			FText::AsNumber(L.Threshold), FKodElectionsRegistry::SuffrageText(L)) : El->GetMessage();
		return bOk;
	}
}

bool SKodAtlasPanel::CycleElectionsSystem()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const bool bOk = KodElLaw(El, ElectionsNote, [](FKodElectoralLaw& L)
	{
		L.System = static_cast<uint8>((L.System + 1) % FKodElectionsRegistry::SystemCount);
		// Plurality has no threshold; proportional systems start with none.
		L.Threshold = 0;
	});
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepElectionsThreshold(int32 Delta)
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const bool bOk = KodElLaw(El, ElectionsNote, [Delta](FKodElectoralLaw& L) { L.Threshold = static_cast<uint8>(FMath::Clamp(L.Threshold + Delta, 0, 255)); });
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::CycleElectionsMinAge()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const bool bOk = KodElLaw(El, ElectionsNote, [](FKodElectoralLaw& L)
	{
		L.MinAge = L.MinAge == 18 ? 21 : L.MinAge == 21 ? 25 : L.MinAge == 25 ? 30 : 18;
	});
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ToggleElectionsWomen()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const bool bOk = KodElLaw(El, ElectionsNote, [](FKodElectoralLaw& L) { L.bWomen = !L.bWomen; });
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::ToggleElectionsCensus()
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const bool bOk = KodElLaw(El, ElectionsNote, [](FKodElectoralLaw& L) { L.bCensus = !L.bCensus; });
	Rebuild();
	return bOk;
}

bool SKodAtlasPanel::StepElectionsTerm(int32 Delta)
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	if (!El)
	{
		return false;
	}
	const int32 Term = El->View().Term + Delta;
	const bool bOk = El->SetTerm(static_cast<uint8>(FMath::Clamp(Term, 0, 255)));
	ElectionsNote = bOk ? FText::Format(LOCTEXT("ElTermSet", "Wahlperiode: {0} Jahre (ab der nächsten Wahl)."), FText::AsNumber(Term)) : El->GetMessage();
	Rebuild();
	return bOk;
}

TArray<FText> SKodAtlasPanel::GetElectionsDetails() const
{
	FKodElectionsRegistry* El = ViewModel.IsValid() ? ViewModel->GetElectionsRegistry() : nullptr;
	const FKodElectionsView V = El ? El->View() : FKodElectionsView();
	const FText Date = V.ElectionDate <= V.Year ? LOCTEXT("ElDue", "fällig") : KodElYear(V.ElectionDate);
	return {
		V.bHasLast ? FText::Format(LOCTEXT("ElSeatsVal", "{0} (gewählt {1})"), FText::AsNumber(V.Last.TotalSeats), KodElYear(V.Last.Year)) : FText::AsNumber(V.Seats),
		V.bHasLast ? FText::AsNumber(V.Last.Majority) : LOCTEXT("ElNone", "–"),
		Date,
		V.bHasLast ? KodElPercent(V.LegitimacyPermille(), 1000) : LOCTEXT("ElNone", "–"),
		FText::Format(LOCTEXT("ElLawVal", "{0}; {1}"), FKodElectionsRegistry::SystemName(V.Law.System), FKodElectionsRegistry::SuffrageText(V.Law)),
	};
}

TSharedRef<SWidget> SKodAtlasPanel::BuildElectionsPanel()
{
	FKodElectionsRegistry* El = ViewModel->GetElectionsRegistry();
	const FKodElectionsView V = El->View();
	const TSharedRef<SVerticalBox> Box = SNew(SVerticalBox);
	Box->AddSlot().AutoHeight()
	[
		SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Header).Padding(FMargin(10.f, 4.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
			[SNew(STextBlock).Text(LOCTEXT("ElTitle", "Parteien & Wahlen")).Font(KodStyle::Font(13, true)).ColorAndOpacity(KodStyle::Brass)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeCloseButton([this]() { SetElectionsOpen(false); })]
		]
	];
	// Tabs (mockup: Parlament, Parteien, Umfragen).
	const TSharedRef<SUniformGridPanel> Tabs = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
	const FText TabLabels[] = {LOCTEXT("ElTabParliament", "Parlament"), LOCTEXT("ElTabParties", "Parteien"), LOCTEXT("ElTabPolls", "Umfragen")};
	for (uint8 Index = 0; Index < 3; ++Index)
	{
		Tabs->AddSlot(Index, 0)[MakeButton(TabLabels[Index], [this, Index]() { SetElectionsTab(Index); }, ElectionsTab == Index)];
	}
	Box->AddSlot().AutoHeight().Padding(0.f, 4.f)[Tabs];

	if (!V.Error.IsEmpty() || V.Parties.Num() == 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 6.f)[KodElNote(!V.Error.IsEmpty() ? V.Error
			: LOCTEXT("ElEmpty", "Noch keine Partei. Gründe eine Partei, um Wahlen abzuhalten."), !V.Error.IsEmpty())];
		return Box;
	}
	const uint32 SelectedId = GetElectionsParty();
	const FKodElectionParty* Sel = V.FindParty(SelectedId);
	auto Color = [&V](uint32 Party) { return FKodElectionsRegistry::PartyColor(KodElPartyIndex(V, Party)); };

	if (ElectionsTab == 0)
	{
		// Seat distribution: one dot per seat, parties ordered from planned to free economy.
		const TSharedRef<SVerticalBox> Seats = SNew(SVerticalBox);
		if (!V.bHasLast)
		{
			Seats->AddSlot().AutoHeight().Padding(2.f)[KodElNote(LOCTEXT("ElNoParliament", "Noch kein Parlament gewählt – „Wahl ansetzen“."))];
		}
		else
		{
			TArray<FKodPartyCount> Order = V.Last.Seats;
			Order.Sort([&V](const FKodPartyCount& A, const FKodPartyCount& B)
			{
				const FKodElectionParty* PA = V.FindParty(A.Party);
				const FKodElectionParty* PB = V.FindParty(B.Party);
				const int32 EA = PA && PA->Program.Num() > 0 ? PA->Program[0] : 0;
				const int32 EB = PB && PB->Program.Num() > 0 ? PB->Program[0] : 0;
				return EA < EB || (EA == EB && A.Party < B.Party);
			});
			const int32 PerDot = FMath::Max(1, FMath::DivideAndRoundUp(V.Last.TotalSeats, KodElMaxDots));
			const TSharedRef<SUniformGridPanel> Dots = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			int32 Dot = 0;
			for (const FKodPartyCount& C : Order)
			{
				for (int32 S = 0; S < FMath::DivideAndRoundUp(static_cast<int32>(C.Count), PerDot); ++S, ++Dot)
				{
					Dots->AddSlot(Dot % KodElDotsPerRow, Dot / KodElDotsPerRow)[KodElSwatch(Color(C.Party))];
				}
			}
			for (int32 Vacant = 0; Vacant < (V.Last.TotalSeats - V.Last.Filled) / PerDot; ++Vacant, ++Dot)
			{
				Dots->AddSlot(Dot % KodElDotsPerRow, Dot / KodElDotsPerRow)[KodElSwatch(KodStyle::BrassDim)];
			}
			Seats->AddSlot().AutoHeight().HAlign(HAlign_Center).Padding(2.f, 4.f)
			[
				SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(KodStyle::Panel).Padding(6.f)[Dots]
			];
			if (PerDot > 1)
			{
				Seats->AddSlot().AutoHeight().Padding(2.f)[KodElNote(FText::Format(LOCTEXT("ElPerDot", "Ein Punkt = {0} Sitze."), FText::AsNumber(PerDot)))];
			}
			// Legend: colour, party, seats, vote share.
			for (const FKodPartyCount& C : Order)
			{
				const bool bGov = V.Coalition.Contains(C.Party);
				Seats->AddSlot().AutoHeight().Padding(2.f, 1.f)
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 6.f, 0.f)[KodElSwatch(Color(C.Party))]
					+ SHorizontalBox::Slot().FillWidth(1.f)
					[MakeButton(FText::Format(LOCTEXT("ElLegend", "{0}{1}"), V.PartyName(C.Party), bGov ? LOCTEXT("ElGovMark", " · Regierung") : FText::GetEmpty()),
						[this, P = C.Party]() { SelectElectionsParty(P); }, C.Party == SelectedId)]
					+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
					[SNew(STextBlock).Text(FText::Format(LOCTEXT("ElLegendVal", "{0} Sitze · {1}"), FText::AsNumber(C.Count),
						KodElPercent(V.FindParty(C.Party) ? V.FindParty(C.Party)->Votes : 0, V.Last.Votes))).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Text)]
				];
			}
		}
		Box->AddSlot().AutoHeight()[Section(V.bHasLast ? FText::Format(LOCTEXT("ElSeatsTitle", "Sitzverteilung · {0}"), KodElYear(V.Last.Year))
			: LOCTEXT("ElSeatsTitleNone", "Sitzverteilung"), Seats)];

		// Details (mockup: Sitze, Mehrheit, Wahltermin, Legitimität, Wahlrecht).
		const TArray<FText> D = GetElectionsDetails();
		const FText DetailLabels[] = {LOCTEXT("ElDSeats", "Sitze"), LOCTEXT("ElDMajority", "Mehrheit"), LOCTEXT("ElDDate", "Wahltermin"),
			LOCTEXT("ElDLegitimacy", "Legitimität"), LOCTEXT("ElDLaw", "Wahlrecht")};
		const TSharedRef<SVerticalBox> Details = SNew(SVerticalBox);
		for (int32 I = 0; I < D.Num() && I < 5; ++I)
		{
			Details->AddSlot().AutoHeight()[KodElRow(DetailLabels[I], D[I], I == 2 && V.ElectionDate <= V.Year)];
		}
		if (V.bHasLast)
		{
			Details->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElDTurnout", "Wahlbeteiligung"), FText::Format(LOCTEXT("ElTurnoutVal", "{0} von {1} Wahlberechtigten"),
				KodElPercent(V.Last.Votes, V.Last.Eligible), FText::AsNumber(V.Last.Eligible)))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElDetails", "Details"), Details)];

		// Government and opposition.
		const TSharedRef<SVerticalBox> Gov = SNew(SVerticalBox);
		if (V.bHasCoalition)
		{
			FString Names;
			for (uint32 P : V.Coalition)
			{
				Names += (Names.IsEmpty() ? TEXT("") : TEXT(", ")) + V.PartyName(P).ToString();
			}
			Gov->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElGov", "Regierung"), FText::FromString(Names))];
			Gov->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElGovSeats", "Sitze der Regierung"), FText::Format(LOCTEXT("ElGovSeatsVal", "{0} (Mehrheit {1})"),
				FText::AsNumber(V.CoalitionSeats), FText::AsNumber(V.Last.Majority)))];
		}
		else
		{
			Gov->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElGov", "Regierung"), LOCTEXT("ElNoGov", "keine – Koalition bilden"), true)];
		}
		FString Opp;
		for (uint32 P : V.Opposition)
		{
			Opp += (Opp.IsEmpty() ? TEXT("") : TEXT(", ")) + V.PartyName(P).ToString();
		}
		Gov->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElOpposition", "Opposition"), Opp.IsEmpty() ? LOCTEXT("ElNone", "–") : FText::FromString(Opp))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElGovernment", "Regierung und Opposition"), Gov)];

		// Coalition building: choose partners (first leads), then ask them.
		if (V.bHasLast)
		{
			const TSharedRef<SVerticalBox> Coal = SNew(SVerticalBox);
			const TSharedRef<SUniformGridPanel> Pick = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			int32 N = 0;
			for (const FKodPartyCount& C : V.Last.Seats)
			{
				const int32 Pos = CoalitionDraft.IndexOfByKey(C.Party);
				const FText Label = Pos == INDEX_NONE ? V.PartyName(C.Party)
					: FText::Format(LOCTEXT("ElPickPos", "{0}. {1}"), FText::AsNumber(Pos + 1), V.PartyName(C.Party));
				Pick->AddSlot(N % 2, N / 2)[MakeButton(Label, [this, P = C.Party]() { ToggleCoalitionPartner(P); }, Pos != INDEX_NONE)];
				++N;
			}
			Coal->AddSlot().AutoHeight()[Pick];
			const int32 DraftSeats = KodElDraftSeats(V, CoalitionDraft);
			Coal->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElDraftSeats", "Sitze der Auswahl"), FText::Format(LOCTEXT("ElDraftSeatsVal", "{0} von {1} nötig"),
				FText::AsNumber(DraftSeats), FText::AsNumber(V.Last.Majority)), CoalitionDraft.Num() > 0 && DraftSeats < V.Last.Majority)];
			if (V.bHasProposal)
			{
				for (const FKodCoalitionAnswer& A : V.Answers)
				{
					Coal->AddSlot().AutoHeight()[KodElRow(V.PartyName(A.Party), FKodElectionsRegistry::ReasonName(A.Reason), !A.bAccept)];
				}
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElCoalition", "Koalition bilden"), Coal)];
		}

		// Actions (mockup: Partei gründen, Wahl ansetzen, Koalition).
		const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
		Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("ElFound", "Partei gründen"), [this]() { FoundElectionsParty(); }, false, true,
			LOCTEXT("ElFoundTip", "Neue Partei mit der Ideologie der gewählten Partei; sie tritt bei der nächsten Wahl an"))];
		Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("ElCall", "Wahl ansetzen"), [this]() { CallElection(); }, false, true,
			LOCTEXT("ElCallTip", "Neuwahl jetzt nach dem geltenden Wahlrecht; die Regierung endet"))];
		Actions->AddSlot(0, 1)[MakeButton(LOCTEXT("ElCoalitionBtn", "Koalition"), [this]() { FormCoalition(); }, false, CoalitionDraft.Num() > 0,
			LOCTEXT("ElCoalitionTip", "Fragt die gewählten Parteien; nur wenn alle zustimmen, regiert die Koalition"))];
		Actions->AddSlot(1, 1)[MakeButton(LOCTEXT("ElDissolve", "Regierung auflösen"), [this]() { DissolveElectionsCoalition(); }, false, V.bHasCoalition)];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElActions", "Aktionen"), Actions)];
	}
	else if (ElectionsTab == 1)
	{
		const TSharedRef<SVerticalBox> List = SNew(SVerticalBox);
		for (const FKodElectionParty& P : V.Parties)
		{
			List->AddSlot().AutoHeight().Padding(0.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 6.f, 0.f)[KodElSwatch(Color(P.Id))]
				+ SHorizontalBox::Slot().FillWidth(1.f)[MakeButton(FText::FromString(P.Name), [this, Id = P.Id]() { SelectElectionsParty(Id); }, P.Id == SelectedId)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(6.f, 0.f)
				[SNew(STextBlock).Text(FText::Format(LOCTEXT("ElPartySeats", "{0} Sitze"), FText::AsNumber(P.Seats))).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim)]
			];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElParties", "Parteien"), List)];
		if (Sel)
		{
			const FKodIdeology* I = V.FindIdeology(Sel->Ideology);
			const TSharedRef<SVerticalBox> Info = SNew(SVerticalBox);
			Info->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElIdeology", "Ideologie"), I ? FText::FromString(I->Name) : LOCTEXT("ElNone", "–"))];
			Info->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElFoundedRow", "Gegründet"), KodElYear(Sel->Founded))];
			Info->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElVotes", "Stimmen (letzte Wahl)"), V.bHasLast
				? FText::Format(LOCTEXT("ElVotesVal", "{0} ({1})"), FText::AsNumber(Sel->Votes), KodElPercent(Sel->Votes, V.Last.Votes)) : LOCTEXT("ElNone", "–"))];
			Info->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElCampaign", "Kampagne"), FText::Format(LOCTEXT("ElCampaignVal", "{0} %"), FText::AsNumber(Sel->Campaign)))];
			Box->AddSlot().AutoHeight()[Section(FText::FromString(Sel->Name), Info)];

			// Programme (Wahlprogramm): each axis within ±40 of the ideology.
			const TSharedRef<SVerticalBox> Prog = SNew(SVerticalBox);
			for (int32 A = 0; A < FKodElectionsRegistry::Axes && A < Sel->Program.Num(); ++A)
			{
				const int32 Base = I && I->Profile.IsValidIndex(A) ? I->Profile[A] : 0;
				Prog->AddSlot().AutoHeight().Padding(0.f, 1.f)
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().FillWidth(1.f).VAlign(VAlign_Center)
					[SNew(STextBlock).Text(FKodElectionsRegistry::AxisName(A)).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::TextDim).AutoWrapText(true).WrapTextAt(210.f)]
					+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("ElMinus", "−10"), [this, A]() { ShiftElectionsProgram(A, -10); }, false,
						Sel->Program[A] - 10 >= FMath::Max(-100, Base - FKodElectionsRegistry::ProgramSpread))]
					+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
					[SNew(SBox).WidthOverride(40.f).HAlign(HAlign_Center)[SNew(STextBlock).Text(FText::AsNumber(Sel->Program[A])).Font(KodStyle::Font(11, true)).ColorAndOpacity(KodStyle::Text)]]
					+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("ElPlus", "+10"), [this, A]() { ShiftElectionsProgram(A, 10); }, false,
						Sel->Program[A] + 10 <= FMath::Min(100, Base + FKodElectionsRegistry::ProgramSpread))]
				];
			}
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElProgram", "Wahlprogramm"), Prog)];
			const TSharedRef<SUniformGridPanel> Actions = SNew(SUniformGridPanel).SlotPadding(FMargin(2.f));
			Actions->AddSlot(0, 0)[MakeButton(LOCTEXT("ElCampaignBtn", "Kampagne"), [this]() { StepElectionsCampaign(); }, Sel->Campaign > 0, true,
				LOCTEXT("ElCampaignTip", "Kampagnenstärke 0–100 % in Schritten von 25; wirkt bis zur nächsten Wahl"))];
			Actions->AddSlot(1, 0)[MakeButton(LOCTEXT("ElFound", "Partei gründen"), [this]() { FoundElectionsParty(); })];
			Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElActions", "Aktionen"), Actions)];
		}
	}
	else
	{
		// Poll: vote shares now (with sampling swing); projection: seats now without swing.
		const TSharedRef<SVerticalBox> Poll = SNew(SVerticalBox);
		int32 MaxShare = 1;
		for (const TPair<uint32, int32>& S : ElectionsPoll)
		{
			MaxShare = FMath::Max(MaxShare, S.Value);
		}
		for (const TPair<uint32, int32>& S : ElectionsPoll)
		{
			Poll->AddSlot().AutoHeight().Padding(2.f, 1.f)
			[
				SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(150.f)[SNew(STextBlock).Text(V.PartyName(S.Key)).Font(KodStyle::Font(10)).ColorAndOpacity(KodStyle::Text)]]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
				[SNew(SBox).WidthOverride(170.f).HAlign(HAlign_Left)[SNew(SBox).WidthOverride(FMath::Max(2.f, 120.f * S.Value / MaxShare)).HeightOverride(10.f)
					[SNew(SBorder).BorderImage(KodStyle::White()).BorderBackgroundColor(Color(S.Key))]]]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f)
				[SNew(SBox).WidthOverride(50.f).HAlign(HAlign_Right)[SNew(STextBlock).Text(KodElPercent(S.Value, 1000)).Font(KodStyle::Font(10, true)).ColorAndOpacity(KodStyle::Text)]]
			];
		}
		if (ElectionsPoll.Num() == 0)
		{
			Poll->AddSlot().AutoHeight().Padding(2.f)[KodElNote(LOCTEXT("ElNoPoll", "Keine Umfrage – niemand ist wahlberechtigt oder es gibt keine Partei."), true)];
		}
		Poll->AddSlot().AutoHeight().Padding(2.f)[KodElNote(LOCTEXT("ElPollNote", "Stichprobe mit Schwankung von bis zu ±5 % je Wählergruppe; ändert nichts."))];
		Box->AddSlot().AutoHeight()[Section(FText::Format(LOCTEXT("ElPollTitle", "Umfrage · {0}"), KodElYear(V.Year)), Poll)];

		const TSharedRef<SVerticalBox> Proj = SNew(SVerticalBox);
		for (const FKodPartyCount& C : V.Projection)
		{
			Proj->AddSlot().AutoHeight()[KodElRow(V.PartyName(C.Party), FText::Format(LOCTEXT("ElProjVal", "{0} Sitze"), FText::AsNumber(C.Count)))];
		}
		Proj->AddSlot().AutoHeight().Padding(2.f)[KodElNote(FText::Format(LOCTEXT("ElProjNote", "Bei einer Wahl heute nach {0}."), FKodElectionsRegistry::SystemName(V.Law.System)))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElProjection", "Sitzprojektion"), Proj)];

		const TSharedRef<SVerticalBox> Districts = SNew(SVerticalBox);
		for (const FKodElectionDistrict& D : V.Districts)
		{
			Districts->AddSlot().AutoHeight()[KodElRow(FText::FromString(D.Name), FText::Format(LOCTEXT("ElDistrictVal", "{0} Sitze · {1} von {2} wahlberechtigt"),
				FText::AsNumber(D.Seats), FText::AsNumber(D.Eligible), FText::AsNumber(D.Adults)))];
		}
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElDistricts", "Wahlkreise"), Districts)];
		Box->AddSlot().AutoHeight().Padding(0.f, 2.f)[MakeButton(LOCTEXT("ElPollBtn", "Neue Umfrage"), [this]() { RunElectionsPoll(); })];
	}

	// Electoral law ("Wahl konfigurieren").
	if (bElectionsConfig)
	{
		const bool bPr = V.Law.System != FKodElectionsRegistry::Plurality;
		auto LawRow = [](const FText& Label, const FText& Value, TSharedRef<SWidget> Controls)
		{
			return SNew(SHorizontalBox)
				+ SHorizontalBox::Slot().FillWidth(1.f)[KodElRow(Label, Value, false, 120.f)]
				+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(4.f, 0.f)[Controls];
		};
		const TSharedRef<SVerticalBox> Law = SNew(SVerticalBox);
		Law->AddSlot().AutoHeight()[LawRow(LOCTEXT("ElLSystem", "Verfahren"), FKodElectionsRegistry::SystemName(V.Law.System),
			MakeButton(LOCTEXT("ElLChange", "Wechseln"), [this]() { CycleElectionsSystem(); }))];
		Law->AddSlot().AutoHeight()[LawRow(LOCTEXT("ElLThreshold", "Sperrklausel"), bPr ? FText::Format(LOCTEXT("ElLThresholdVal", "{0} %"), FText::AsNumber(V.Law.Threshold))
			: LOCTEXT("ElLNoThreshold", "keine (Mehrheitswahl)"),
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("ElLMinus", "−1"), [this]() { StepElectionsThreshold(-1); }, false, bPr && V.Law.Threshold > 0)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("ElLPlus", "+1"), [this]() { StepElectionsThreshold(1); }, false, bPr && V.Law.Threshold < 20)])];
		Law->AddSlot().AutoHeight()[LawRow(LOCTEXT("ElLAge", "Wahlalter"), FText::Format(LOCTEXT("ElLAgeVal", "ab {0}"), FText::AsNumber(V.Law.MinAge)),
			MakeButton(LOCTEXT("ElLChange", "Wechseln"), [this]() { CycleElectionsMinAge(); }))];
		Law->AddSlot().AutoHeight()[LawRow(LOCTEXT("ElLWomen", "Frauenwahlrecht"), V.Law.bWomen ? LOCTEXT("ElYes", "ja") : LOCTEXT("ElNo", "nein"),
			MakeButton(LOCTEXT("ElLToggle", "Umschalten"), [this]() { ToggleElectionsWomen(); }))];
		Law->AddSlot().AutoHeight()[LawRow(LOCTEXT("ElLCensus", "Zensus (nur Besitzende)"), V.Law.bCensus ? LOCTEXT("ElYes", "ja") : LOCTEXT("ElNo", "nein"),
			MakeButton(LOCTEXT("ElLToggle", "Umschalten"), [this]() { ToggleElectionsCensus(); }))];
		Law->AddSlot().AutoHeight()[LawRow(LOCTEXT("ElLTerm", "Wahlperiode"), FText::Format(LOCTEXT("ElLTermVal", "{0} Jahre"), FText::AsNumber(V.Term)),
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("ElLMinus", "−1"), [this]() { StepElectionsTerm(-1); }, false, V.Term > 1)]
			+ SHorizontalBox::Slot().AutoWidth()[MakeButton(LOCTEXT("ElLPlus", "+1"), [this]() { StepElectionsTerm(1); }, false, V.Term < 10)])];
		Law->AddSlot().AutoHeight()[KodElRow(LOCTEXT("ElLEligible", "Wahlberechtigt"), FText::Format(LOCTEXT("ElLEligibleVal", "{0} von {1} Erwachsenen"),
			FText::AsNumber(V.Eligible), FText::AsNumber(V.Adults)))];
		Law->AddSlot().AutoHeight().Padding(2.f)[KodElNote(V.Mode == 0
			? LOCTEXT("ElLRealism", "Realismus: D'Hondt ab 1878, Sainte-Laguë ab 1910, Frauenwahlrecht ab 1893. Das Gesetz gilt ab der nächsten Wahl.")
			: LOCTEXT("ElLSandbox", "Sandbox: alle Verfahren erlaubt. Das Gesetz gilt ab der nächsten Wahl."))];
		Box->AddSlot().AutoHeight()[Section(LOCTEXT("ElLaw", "Wahlgesetz"), Law)];
	}

	const FText Message = !ElectionsNote.IsEmpty() ? ElectionsNote : El->GetMessage();
	if (!Message.IsEmpty())
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodElNote(Message)];
	}
	if (V.Errors > 0)
	{
		Box->AddSlot().AutoHeight().Padding(4.f, 3.f)[KodElNote(LOCTEXT("ElInconsistent", "Die Wahldaten sind widersprüchlich."), true)];
	}
	// Footer (mockup: Wahl konfigurieren).
	Box->AddSlot().AutoHeight().Padding(0.f, 6.f, 0.f, 2.f)
	[MakeButton(LOCTEXT("ElConfigure", "Wahl konfigurieren"), [this]() { SetElectionsConfig(!bElectionsConfig); }, bElectionsConfig, true,
		LOCTEXT("ElConfigureTip", "Verfahren, Sperrklausel, Wahlalter, Frauenwahlrecht, Zensus und Wahlperiode"))];
	return Box;
}

#undef LOCTEXT_NAMESPACE
