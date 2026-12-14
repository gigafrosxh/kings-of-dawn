#include "KodAtlasViewModel.h"

#include "KodAtlasColors.h"
#include "KodColorModes.h"

#include "Dom/JsonObject.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "KodConstitutionRegistry.h"
#include "KodAdministrationRegistry.h"
#include "KodLegislationRegistry.h"
#include "KodBudgetRegistry.h"
#include "KodGeoEditor.h"
#include "KodPolityRegistry.h"
#include "KodPopulationRegistry.h"
#include "KodMarketRegistry.h"
#include "KodSettlementRegistry.h"
#include "KodFirmRegistry.h"
#include "KodCurrencyRegistry.h"
#include "KodNetworkRegistry.h"
#include "KodDiplomacyRegistry.h"
#include "KodAiRegistry.h"
#include "KodGameRegistry.h"
#include "KodStatsRegistry.h"
#include "KodDynastyRegistry.h"
#include "KodElectionsRegistry.h"
#include "KodJusticeRegistry.h"
#include "KodCultureRegistry.h"
#include "KodWelfareRegistry.h"
#include "KodOpinionRegistry.h"
#include "KodEnvironmentRegistry.h"
#include "KodResearchRegistry.h"
#include "KodTreatyRegistry.h"
#include "KodUxRegistry.h"
#include "KodPersonRegistry.h"
#include "KodSymbolRegistry.h"
#include "kod_ffi.h"
#include "KingsOfDawnSimulationLog.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

namespace
{
	struct FClimateClass
	{
		const TCHAR* Code;
		const TCHAR* Name;
		FColor Color;
	};
	// legend.txt of Beck et al. (2023): ids 1..30 with the publication colours.
	const FClimateClass KoppenClasses[] = {
		{TEXT("Af"), TEXT("Tropisch, Regenwald"), FColor(0, 0, 255)},
		{TEXT("Am"), TEXT("Tropisch, Monsun"), FColor(0, 120, 255)},
		{TEXT("Aw"), TEXT("Tropisch, Savanne"), FColor(70, 170, 250)},
		{TEXT("BWh"), TEXT("Trocken, Wüste, heiß"), FColor(255, 0, 0)},
		{TEXT("BWk"), TEXT("Trocken, Wüste, kalt"), FColor(255, 150, 150)},
		{TEXT("BSh"), TEXT("Trocken, Steppe, heiß"), FColor(245, 165, 0)},
		{TEXT("BSk"), TEXT("Trocken, Steppe, kalt"), FColor(255, 220, 100)},
		{TEXT("Csa"), TEXT("Gemäßigt, trockener Sommer, heißer Sommer"), FColor(255, 255, 0)},
		{TEXT("Csb"), TEXT("Gemäßigt, trockener Sommer, warmer Sommer"), FColor(200, 200, 0)},
		{TEXT("Csc"), TEXT("Gemäßigt, trockener Sommer, kühler Sommer"), FColor(150, 150, 0)},
		{TEXT("Cwa"), TEXT("Gemäßigt, trockener Winter, heißer Sommer"), FColor(150, 255, 150)},
		{TEXT("Cwb"), TEXT("Gemäßigt, trockener Winter, warmer Sommer"), FColor(100, 200, 100)},
		{TEXT("Cwc"), TEXT("Gemäßigt, trockener Winter, kühler Sommer"), FColor(50, 150, 50)},
		{TEXT("Cfa"), TEXT("Gemäßigt, ohne Trockenzeit, heißer Sommer"), FColor(200, 255, 80)},
		{TEXT("Cfb"), TEXT("Gemäßigt, ohne Trockenzeit, warmer Sommer"), FColor(100, 255, 80)},
		{TEXT("Cfc"), TEXT("Gemäßigt, ohne Trockenzeit, kühler Sommer"), FColor(50, 200, 0)},
		{TEXT("Dsa"), TEXT("Kalt, trockener Sommer, heißer Sommer"), FColor(255, 0, 255)},
		{TEXT("Dsb"), TEXT("Kalt, trockener Sommer, warmer Sommer"), FColor(200, 0, 200)},
		{TEXT("Dsc"), TEXT("Kalt, trockener Sommer, kühler Sommer"), FColor(150, 50, 150)},
		{TEXT("Dsd"), TEXT("Kalt, trockener Sommer, sehr kalter Winter"), FColor(150, 100, 150)},
		{TEXT("Dwa"), TEXT("Kalt, trockener Winter, heißer Sommer"), FColor(170, 175, 255)},
		{TEXT("Dwb"), TEXT("Kalt, trockener Winter, warmer Sommer"), FColor(90, 120, 220)},
		{TEXT("Dwc"), TEXT("Kalt, trockener Winter, kühler Sommer"), FColor(75, 80, 180)},
		{TEXT("Dwd"), TEXT("Kalt, trockener Winter, sehr kalter Winter"), FColor(50, 0, 135)},
		{TEXT("Dfa"), TEXT("Kalt, ohne Trockenzeit, heißer Sommer"), FColor(0, 255, 255)},
		{TEXT("Dfb"), TEXT("Kalt, ohne Trockenzeit, warmer Sommer"), FColor(55, 200, 255)},
		{TEXT("Dfc"), TEXT("Kalt, ohne Trockenzeit, kühler Sommer"), FColor(0, 125, 125)},
		{TEXT("Dfd"), TEXT("Kalt, ohne Trockenzeit, sehr kalter Winter"), FColor(0, 70, 95)},
		{TEXT("ET"), TEXT("Polar, Tundra"), FColor(178, 178, 178)},
		{TEXT("EF"), TEXT("Polar, Eis"), FColor(102, 102, 102)},
	};
	constexpr int32 NumClimateClasses = UE_ARRAY_COUNT(KoppenClasses);

}

FKodAtlasViewModel::FKodAtlasViewModel(int32 CurrentYear)
	: Year(CurrentYear)
	, MaxYear(CurrentYear)
{
}

bool FKodAtlasViewModel::Initialize(FKodAtlas&& InAtlas, int32 InYear)
{
	Atlas = MoveTemp(InAtlas);
	Year = FMath::Clamp(InYear, MinYear, MaxYear);
	return Refresh();
}

bool FKodAtlasViewModel::SetYear(int32 NewYear)
{
	const int32 Clamped = FMath::Clamp(NewYear, MinYear, MaxYear);
	if (Clamped == Year && Cells.Num() > 0)
	{
		return true;
	}
	Year = Clamped;
	if (ConstitutionRegistry)
	{
		ConstitutionRegistry->SetYear(Year);
	}
	if (AdministrationRegistry)
	{
		AdministrationRegistry->SetYear(Year);
	}
	if (LegislationRegistry)
	{
		LegislationRegistry->SetYear(Year);
		SyncLaws();
	}
	if (BudgetRegistry)
	{
		BudgetRegistry->SetYear(Year);
	}
	return Refresh();
}

void FKodAtlasViewModel::SetLayer(EKodAtlasLayer NewLayer)
{
	if (Layer != NewLayer)
	{
		Layer = NewLayer;
		if (bHasSelectedPoint)
		{
			const FVector2D UV((SelectedLonLat.X + 180.0) / 360.0, (90.0 - SelectedLonLat.Y) / 180.0);
			SelectedPolity = PolityAtUV(UV, Layer == EKodAtlasLayer::DeJure);
		}
		else if (SelectedPolity != 0)
		{
			const FString ActiveLayer = Layer == EKodAtlasLayer::DeJure ? TEXT("de_jure") : TEXT("de_facto");
			if (!Polities.ContainsByPredicate([this, &ActiveLayer](const FKodAtlasPolity& P) { return P.Id == SelectedPolity && P.Layer == ActiveLayer; }))
			{
				SelectedPolity = 0;
			}
		}
		Changed.Broadcast();
	}
}

void FKodAtlasViewModel::SetMapMode(EKodAtlasMapMode NewMode)
{
	if (MapMode != NewMode)
	{
		if ((NewMode == EKodAtlasMapMode::Terrain && !HasTerrainRaster())
			|| (NewMode == EKodAtlasMapMode::Climate && !HasClimateRaster())
			|| (NewMode == EKodAtlasMapMode::Economy && !HasEconomyData())
			|| (NewMode == EKodAtlasMapMode::Culture && !HasLanguageData())
			|| (NewMode == EKodAtlasMapMode::Admin && !(GeoEditor && GeoEditor->IsValid()))
			|| (NewMode == EKodAtlasMapMode::States && !(GeoEditor && GeoEditor->IsValid() && PolityRegistry && PolityRegistry->IsValid())))
		{
			return;
		}
		MapMode = NewMode;
		Changed.Broadcast();
	}
}

bool FKodAtlasViewModel::SetTerrainRaster(const TArray<uint8>& Bytes, int32 Width, int32 Height)
{
	if (Width <= 0 || Height <= 0 || static_cast<int64>(Bytes.Num()) != static_cast<int64>(Width) * Height * 2)
	{
		return false;
	}
	TerrainWidth = Width;
	TerrainHeight = Height;
	TerrainHeights.SetNumUninitialized(Width * Height);
	for (int32 i = 0; i < TerrainHeights.Num(); ++i)
	{
		const uint16 Bits = static_cast<uint16>(Bytes[i * 2]) | (static_cast<uint16>(Bytes[i * 2 + 1]) << 8);
		const int32 SignedValue = Bits >= 0x8000 ? static_cast<int32>(Bits) - 0x10000 : static_cast<int32>(Bits);
		TerrainHeights[i] = static_cast<int16>(SignedValue);
	}
	AddRasterSources();
	Changed.Broadcast();
	return true;
}

bool FKodAtlasViewModel::SetClimateRaster(const TArray<uint8>& ClassIds, int32 Width, int32 Height)
{
	if (Width <= 0 || Height <= 0 || static_cast<int64>(ClassIds.Num()) != static_cast<int64>(Width) * Height
		|| ClassIds.ContainsByPredicate([](uint8 C) { return C > NumClimateClasses; }))
	{
		return false;
	}
	ClimateClasses = ClassIds;
	ClimateWidth = Width;
	ClimateHeight = Height;
	AddRasterSources();
	Changed.Broadcast();
	return true;
}

bool FKodAtlasViewModel::SetCountryLayer(const TArray<uint8>& Index, int32 Width, int32 Height, const FString& CountriesJson)
{
	TSharedPtr<FJsonObject> Root;
	const TArray<TSharedPtr<FJsonValue>>* Entries = nullptr;
	if (Width <= 0 || Height <= 0 || static_cast<int64>(Index.Num()) != static_cast<int64>(Width) * Height
		|| !FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(CountriesJson), Root) || !Root.IsValid()
		|| !Root->TryGetArrayField(TEXT("countries"), Entries))
	{
		return false;
	}
	TArray<FKodAtlasCountry> Parsed;
	for (int32 i = 0; i < Entries->Num(); ++i)
	{
		const TSharedPtr<FJsonObject> O = (*Entries)[i]->AsObject();
		if (!O.IsValid() || O->GetIntegerField(TEXT("index")) != i + 1)
		{
			return false; // indices must be 1..N in order, matching the raster
		}
		FKodAtlasCountry C;
		C.Code = O->GetStringField(TEXT("iso_a3"));
		C.Name = O->GetStringField(TEXT("name"));
		const TSharedPtr<FJsonObject>* Gdp = nullptr;
		if (O->TryGetObjectField(TEXT("gdppc"), Gdp))
		{
			for (const auto& Pair : (*Gdp)->Values)
			{
				double Value = 0.0;
				if (Pair.Value->TryGetNumber(Value) && Value > 0.0)
				{
					C.GdpPerCapita.Add(FCString::Atoi(*Pair.Key), Value);
				}
			}
		}
		const TSharedPtr<FJsonObject>* Languages = nullptr;
		if (O->TryGetObjectField(TEXT("languages"), Languages))
		{
			C.LanguageCount = (*Languages)->GetIntegerField(TEXT("total"));
			const TArray<TSharedPtr<FJsonValue>>* Families = nullptr;
			if ((*Languages)->TryGetArrayField(TEXT("families"), Families))
			{
				for (const TSharedPtr<FJsonValue>& F : *Families)
				{
					const TArray<TSharedPtr<FJsonValue>>& Pair = F->AsArray();
					if (Pair.Num() == 2)
					{
						C.LanguageFamilies.Emplace(Pair[0]->AsString(), static_cast<int32>(Pair[1]->AsNumber()));
					}
				}
			}
		}
		Parsed.Add(MoveTemp(C));
	}
	const int32 Count = Parsed.Num();
	if (Index.ContainsByPredicate([Count](uint8 I) { return I > Count; }))
	{
		return false;
	}
	Countries = MoveTemp(Parsed);
	CountryIndex = Index;
	CountryWidth = Width;
	CountryHeight = Height;
	FamilyRanks.Reset();
	const TArray<TPair<FString, int32>> Leading = GetLeadingFamilies(MAX_int32);
	for (int32 Rank = 0; Rank < Leading.Num(); ++Rank)
	{
		FamilyRanks.Add(Leading[Rank].Key, Rank);
	}
	AddRasterSources();
	Changed.Broadcast();
	return true;
}

bool FKodAtlasViewModel::HasEconomyData() const
{
	return HasCountryLayer() && Countries.ContainsByPredicate([](const FKodAtlasCountry& C) { return C.GdpPerCapita.Num() > 0; });
}

FKodAtlasViewModel::~FKodAtlasViewModel()
{
	if (TreatyRegistry)
	{
		TreatyRegistry->OnChanged().Remove(TreatyChangedHandle);
	}
	if (ResearchRegistry)
	{
		ResearchRegistry->OnChanged().Remove(ResearchChangedHandle);
	}
	if (EnvironmentRegistry)
	{
		EnvironmentRegistry->OnChanged().Remove(EnvironmentChangedHandle);
	}
	if (OpinionRegistry)
	{
		OpinionRegistry->OnChanged().Remove(OpinionChangedHandle);
	}
	if (WelfareRegistry)
	{
		WelfareRegistry->OnChanged().Remove(WelfareChangedHandle);
	}
	if (CultureRegistry)
	{
		CultureRegistry->OnChanged().Remove(CultureChangedHandle);
	}
	if (JusticeRegistry)
	{
		JusticeRegistry->OnChanged().Remove(JusticeChangedHandle);
	}
	if (ElectionsRegistry)
	{
		ElectionsRegistry->OnChanged().Remove(ElectionsChangedHandle);
	}
	if (DynastyRegistry)
	{
		DynastyRegistry->OnChanged().Remove(DynastyChangedHandle);
	}
	if (StatsRegistry)
	{
		StatsRegistry->OnChanged().Remove(StatsChangedHandle);
	}
	if (UxRegistry)
	{
		UxRegistry->OnChanged().Remove(UxChangedHandle);
	}
	if (GeoEditor)
	{
		GeoEditor->OnChanged().Remove(GeoChangedHandle);
	}
	if (PolityRegistry)
	{
		PolityRegistry->OnChanged().Remove(PolityChangedHandle);
	}
	if (SymbolRegistry)
	{
		SymbolRegistry->OnChanged().Remove(SymbolChangedHandle);
	}
	if (PersonRegistry)
	{
		PersonRegistry->OnChanged().Remove(PersonChangedHandle);
	}
	if (ConstitutionRegistry)
	{
		ConstitutionRegistry->OnChanged().Remove(ConstitutionChangedHandle);
	}
	if (AdministrationRegistry)
	{
		AdministrationRegistry->OnChanged().Remove(AdministrationChangedHandle);
	}
	if (LegislationRegistry)
	{
		LegislationRegistry->OnChanged().Remove(LegislationChangedHandle);
	}
	if (BudgetRegistry)
	{
		BudgetRegistry->OnChanged().Remove(BudgetChangedHandle);
	}
	if (PopulationRegistry)
	{
		PopulationRegistry->OnChanged().Remove(PopulationChangedHandle);
	}
	if (MarketRegistry)
	{
		MarketRegistry->OnChanged().Remove(MarketChangedHandle);
	}
	if (SettlementRegistry)
	{
		SettlementRegistry->OnChanged().Remove(SettlementChangedHandle);
	}
	if (FirmRegistry)
	{
		FirmRegistry->OnChanged().Remove(FirmChangedHandle);
	}
	if (CurrencyRegistry)
	{
		CurrencyRegistry->OnChanged().Remove(CurrencyChangedHandle);
	}
	if (NetworkRegistry)
	{
		NetworkRegistry->OnChanged().Remove(NetworkChangedHandle);
	}
	if (DiplomacyRegistry)
	{
		DiplomacyRegistry->OnChanged().Remove(DiplomacyChangedHandle);
	}
	if (AiRegistry)
	{
		AiRegistry->OnChanged().Remove(AiChangedHandle);
	}
	if (GameRegistry)
	{
		GameRegistry->OnChanged().Remove(GameChangedHandle);
	}
}

void FKodAtlasViewModel::SetMarketRegistry(TSharedPtr<FKodMarketRegistry> Registry)
{
	if (MarketRegistry)
	{
		MarketRegistry->OnChanged().Remove(MarketChangedHandle);
	}
	MarketRegistry = MoveTemp(Registry);
	if (MarketRegistry)
	{
		MarketChangedHandle = MarketRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

TArray<FKodMarketSeed> FKodAtlasViewModel::MarketSeeds(uint32 Polity) const
{
	TArray<FKodMarketSeed> Out;
	if (PopulationRegistry)
	{
		for (const FKodPopRegionInfo& R : PopulationRegistry->View(Polity).Regions)
		{
			Out.Add(FKodMarketSeed{R.Id, R.Name});
		}
	}
	if (Out.IsEmpty())
	{
		for (const FKodPopRegionSeed& S : PopulationSeeds(Polity))
		{
			Out.Add(FKodMarketSeed{S.Id, S.Name});
		}
	}
	return Out;
}

void FKodAtlasViewModel::SetPopulationRegistry(TSharedPtr<FKodPopulationRegistry> Registry)
{
	if (PopulationRegistry)
	{
		PopulationRegistry->OnChanged().Remove(PopulationChangedHandle);
	}
	PopulationRegistry = MoveTemp(Registry);
	if (PopulationRegistry)
	{
		PopulationChangedHandle = PopulationRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetSettlementRegistry(TSharedPtr<FKodSettlementRegistry> Registry)
{
	if (SettlementRegistry)
	{
		SettlementRegistry->OnChanged().Remove(SettlementChangedHandle);
	}
	SettlementRegistry = MoveTemp(Registry);
	if (SettlementRegistry)
	{
		SettlementChangedHandle = SettlementRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetFirmRegistry(TSharedPtr<FKodFirmRegistry> Registry)
{
	if (FirmRegistry)
	{
		FirmRegistry->OnChanged().Remove(FirmChangedHandle);
	}
	FirmRegistry = MoveTemp(Registry);
	if (FirmRegistry)
	{
		FirmChangedHandle = FirmRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetNetworkRegistry(TSharedPtr<FKodNetworkRegistry> Registry)
{
	if (NetworkRegistry)
	{
		NetworkRegistry->OnChanged().Remove(NetworkChangedHandle);
	}
	NetworkRegistry = MoveTemp(Registry);
	if (NetworkRegistry)
	{
		NetworkChangedHandle = NetworkRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetDiplomacyRegistry(TSharedPtr<FKodDiplomacyRegistry> Registry)
{
	if (DiplomacyRegistry)
	{
		DiplomacyRegistry->OnChanged().Remove(DiplomacyChangedHandle);
	}
	DiplomacyRegistry = MoveTemp(Registry);
	if (DiplomacyRegistry)
	{
		DiplomacyChangedHandle = DiplomacyRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetAiRegistry(TSharedPtr<FKodAiRegistry> Registry)
{
	if (AiRegistry)
	{
		AiRegistry->OnChanged().Remove(AiChangedHandle);
	}
	AiRegistry = MoveTemp(Registry);
	if (AiRegistry)
	{
		AiChangedHandle = AiRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetGameRegistry(TSharedPtr<FKodGameRegistry> Registry)
{
	if (GameRegistry)
	{
		GameRegistry->OnChanged().Remove(GameChangedHandle);
	}
	GameRegistry = MoveTemp(Registry);
	if (GameRegistry)
	{
		GameChangedHandle = GameRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetUxRegistry(TSharedPtr<FKodUxRegistry> Registry)
{
	if (UxRegistry)
	{
		UxRegistry->OnChanged().Remove(UxChangedHandle);
	}
	UxRegistry = MoveTemp(Registry);
	if (UxRegistry)
	{
		UxChangedHandle = UxRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetDynastyRegistry(TSharedPtr<FKodDynastyRegistry> Registry)
{
	if (DynastyRegistry)
	{
		DynastyRegistry->OnChanged().Remove(DynastyChangedHandle);
	}
	DynastyRegistry = MoveTemp(Registry);
	if (DynastyRegistry)
	{
		DynastyChangedHandle = DynastyRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncDynasty()
{
	FKodDynastyRegistry* Dynasty = DynastyRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Dynasty && Game && Game->IsValid())
	{
		Dynasty->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachDynasty(TSharedPtr<FKodDynastyRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetDynastyRegistry(Registry);
	// The game keeps the dynasties it saves alive (weak binding as for the statistics).
	Game->AddSaveModule({TEXT("dynasty"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncDynasty);
	return true;
}

void FKodAtlasViewModel::SetElectionsRegistry(TSharedPtr<FKodElectionsRegistry> Registry)
{
	if (ElectionsRegistry)
	{
		ElectionsRegistry->OnChanged().Remove(ElectionsChangedHandle);
	}
	ElectionsRegistry = MoveTemp(Registry);
	if (ElectionsRegistry)
	{
		ElectionsChangedHandle = ElectionsRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncElections()
{
	FKodElectionsRegistry* Elections = ElectionsRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Elections && Game && Game->IsValid())
	{
		Elections->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachElections(TSharedPtr<FKodElectionsRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetElectionsRegistry(Registry);
	Game->AddSaveModule({TEXT("elections"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncElections);
	return true;
}

void FKodAtlasViewModel::SetJusticeRegistry(TSharedPtr<FKodJusticeRegistry> Registry)
{
	if (JusticeRegistry)
	{
		JusticeRegistry->OnChanged().Remove(JusticeChangedHandle);
	}
	JusticeRegistry = MoveTemp(Registry);
	if (JusticeRegistry)
	{
		JusticeChangedHandle = JusticeRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncJustice()
{
	FKodJusticeRegistry* Justice = JusticeRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Justice && Game && Game->IsValid())
	{
		Justice->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachJustice(TSharedPtr<FKodJusticeRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetJusticeRegistry(Registry);
	Game->AddSaveModule({TEXT("justice"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncJustice);
	return true;
}

void FKodAtlasViewModel::SetCultureRegistry(TSharedPtr<FKodCultureRegistry> Registry)
{
	if (CultureRegistry)
	{
		CultureRegistry->OnChanged().Remove(CultureChangedHandle);
	}
	CultureRegistry = MoveTemp(Registry);
	if (CultureRegistry)
	{
		CultureChangedHandle = CultureRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncCulture()
{
	FKodCultureRegistry* Culture = CultureRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Culture && Game && Game->IsValid())
	{
		Culture->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachCulture(TSharedPtr<FKodCultureRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetCultureRegistry(Registry);
	Game->AddSaveModule({TEXT("culture"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncCulture);
	return true;
}

void FKodAtlasViewModel::SetWelfareRegistry(TSharedPtr<FKodWelfareRegistry> Registry)
{
	if (WelfareRegistry)
	{
		WelfareRegistry->OnChanged().Remove(WelfareChangedHandle);
	}
	WelfareRegistry = MoveTemp(Registry);
	if (WelfareRegistry)
	{
		WelfareChangedHandle = WelfareRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncWelfare()
{
	FKodWelfareRegistry* Welfare = WelfareRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Welfare && Game && Game->IsValid())
	{
		Welfare->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachWelfare(TSharedPtr<FKodWelfareRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetWelfareRegistry(Registry);
	Game->AddSaveModule({TEXT("welfare"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncWelfare);
	return true;
}

void FKodAtlasViewModel::SetOpinionRegistry(TSharedPtr<FKodOpinionRegistry> Registry)
{
	if (OpinionRegistry)
	{
		OpinionRegistry->OnChanged().Remove(OpinionChangedHandle);
	}
	OpinionRegistry = MoveTemp(Registry);
	if (OpinionRegistry)
	{
		OpinionChangedHandle = OpinionRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncOpinion()
{
	FKodOpinionRegistry* Opinion = OpinionRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Opinion && Game && Game->IsValid())
	{
		Opinion->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachOpinion(TSharedPtr<FKodOpinionRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetOpinionRegistry(Registry);
	Game->AddSaveModule({TEXT("opinion"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncOpinion);
	return true;
}

void FKodAtlasViewModel::SetEnvironmentRegistry(TSharedPtr<FKodEnvironmentRegistry> Registry)
{
	if (EnvironmentRegistry)
	{
		EnvironmentRegistry->OnChanged().Remove(EnvironmentChangedHandle);
	}
	EnvironmentRegistry = MoveTemp(Registry);
	if (EnvironmentRegistry)
	{
		EnvironmentChangedHandle = EnvironmentRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncEnvironment()
{
	FKodEnvironmentRegistry* Environment = EnvironmentRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Environment && Game && Game->IsValid())
	{
		Environment->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachEnvironment(TSharedPtr<FKodEnvironmentRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetEnvironmentRegistry(Registry);
	Game->AddSaveModule({TEXT("environment"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncEnvironment);
	return true;
}

void FKodAtlasViewModel::SetResearchRegistry(TSharedPtr<FKodResearchRegistry> Registry)
{
	if (ResearchRegistry)
	{
		ResearchRegistry->OnChanged().Remove(ResearchChangedHandle);
	}
	ResearchRegistry = MoveTemp(Registry);
	if (ResearchRegistry)
	{
		ResearchChangedHandle = ResearchRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncResearch()
{
	FKodResearchRegistry* Research = ResearchRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Research && Game && Game->IsValid())
	{
		Research->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachResearch(TSharedPtr<FKodResearchRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetResearchRegistry(Registry);
	Game->AddSaveModule({TEXT("research"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncResearch);
	return true;
}

void FKodAtlasViewModel::SetTreatyRegistry(TSharedPtr<FKodTreatyRegistry> Registry)
{
	if (TreatyRegistry)
	{
		TreatyRegistry->OnChanged().Remove(TreatyChangedHandle);
	}
	TreatyRegistry = MoveTemp(Registry);
	if (TreatyRegistry)
	{
		TreatyChangedHandle = TreatyRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncTreaty()
{
	FKodTreatyRegistry* Treaty = TreatyRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (Treaty && Game && Game->IsValid())
	{
		Treaty->SyncToYear(Game->View().Year);
	}
}

bool FKodAtlasViewModel::AttachTreaty(TSharedPtr<FKodTreatyRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create(Game->IsValid() ? Game->View().Year : 1936))
	{
		return false;
	}
	SetTreatyRegistry(Registry);
	Game->AddSaveModule({TEXT("treaty"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Reset(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SyncTreaty);
	return true;
}

void FKodAtlasViewModel::SetStatsRegistry(TSharedPtr<FKodStatsRegistry> Registry)
{
	if (StatsRegistry)
	{
		StatsRegistry->OnChanged().Remove(StatsChangedHandle);
	}
	StatsRegistry = MoveTemp(Registry);
	if (StatsRegistry)
	{
		StatsChangedHandle = StatsRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SampleStats()
{
	FKodStatsRegistry* Stats = StatsRegistry.Get();
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Stats || !Game || !Game->IsValid())
	{
		return;
	}
	const FKodGameView& V = Game->View();
	const FIntPoint Now(V.Year, V.Month);
	auto Before = [](const FIntPoint& A, const FIntPoint& B) { return A.X < B.X || (A.X == B.X && A.Y < B.Y); };
	TOptional<FIntPoint> Last = Stats->LastPeriod();
	if (Last.IsSet() && Before(Now, Last.GetValue()))
	{
		Stats->Clear();
		Last.Reset();
	}
	if (!Last.IsSet() || Before(Last.GetValue(), Now))
	{
		Stats->Sample(AiRegistry.Get(), PopulationRegistry.Get(), MarketRegistry.Get(), V.Year, V.Month);
	}
}

bool FKodAtlasViewModel::AttachStats(TSharedPtr<FKodStatsRegistry> Registry)
{
	FKodGameRegistry* Game = GameRegistry.Get();
	if (!Registry || !Game || !Registry->Create())
	{
		return false;
	}
	SetStatsRegistry(Registry);
	// The game keeps the statistics it saves alive; the view model is only
	// reached while it lives (weak binding).
	Game->AddSaveModule({TEXT("stats"), [Registry](TArray<uint8>& Out) { return Registry->SaveState(Out); },
		[Registry](const TArray<uint8>* Bytes) { return Registry->PrepareRestore(Bytes); }});
	Game->OnNewGame().AddLambda([Registry]() { Registry->Clear(); });
	Game->OnChanged().AddSP(this, &FKodAtlasViewModel::SampleStats);
	SampleStats();
	return true;
}

void FKodAtlasViewModel::SetCurrencyRegistry(TSharedPtr<FKodCurrencyRegistry> Registry)
{
	if (CurrencyRegistry)
	{
		CurrencyRegistry->OnChanged().Remove(CurrencyChangedHandle);
	}
	CurrencyRegistry = MoveTemp(Registry);
	if (CurrencyRegistry)
	{
		CurrencyChangedHandle = CurrencyRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

TArray<FKodSettlementSeed> FKodAtlasViewModel::SettlementSeeds(uint32 Polity) const
{
	TArray<FKodSettlementSeed> Out;
	// Only provinces the polity owns now (#171): a region registered earlier may have changed hands.
	const FKodPolityInfo* Info = PolityRegistry ? PolityRegistry->Find(Polity) : nullptr;
	const bool bTerritory = Info && !Info->Territory.IsEmpty();
	if (PopulationRegistry)
	{
		for (const FKodPopRegionInfo& R : PopulationRegistry->View(Polity).Regions)
		{
			if (!bTerritory || Info->Territory.Contains(R.Id))
			{
				Out.Add(FKodSettlementSeed{R.Id, R.Name, R.Population});
			}
		}
	}
	if (Out.IsEmpty())
	{
		for (const FKodPopRegionSeed& S : PopulationSeeds(Polity))
		{
			Out.Add(FKodSettlementSeed{S.Id, S.Name, S.Population});
		}
	}
	return Out;
}

TArray<FKodPopRegionSeed> FKodAtlasViewModel::PopulationSeeds(uint32 Polity) const
{
	TArray<FKodPopRegionSeed> Out;
	const FKodPolityInfo* Info = PolityRegistry ? PolityRegistry->Find(Polity) : nullptr;
	if (!Info)
	{
		return Out;
	}
	for (const uint32 Id : Info->Territory)
	{
		FKodPopRegionSeed S;
		S.Id = Id;
		const FKodGeoUnit* Unit = GeoEditor ? GeoEditor->FindUnit(Id) : nullptr;
		S.Name = Unit && !Unit->Name.IsEmpty() ? Unit->Name : FString::Printf(TEXT("Provinz %u"), Id);
		S.Population = Unit ? Unit->Population : 0;
		Out.Add(MoveTemp(S));
	}
	return Out;
}

void FKodAtlasViewModel::SetBudgetRegistry(TSharedPtr<FKodBudgetRegistry> Registry)
{
	if (BudgetRegistry)
	{
		BudgetRegistry->OnChanged().Remove(BudgetChangedHandle);
	}
	BudgetRegistry = MoveTemp(Registry);
	if (BudgetRegistry)
	{
		BudgetRegistry->SetYear(Year);
		BudgetChangedHandle = BudgetRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetLegislationRegistry(TSharedPtr<FKodLegislationRegistry> Registry)
{
	if (LegislationRegistry)
	{
		LegislationRegistry->OnChanged().Remove(LegislationChangedHandle);
	}
	LegislationRegistry = MoveTemp(Registry);
	if (LegislationRegistry)
	{
		LegislationRegistry->SetYear(Year);
		LegislationChangedHandle = LegislationRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SyncLaws()
{
	if (!LegislationRegistry || !AdministrationRegistry)
	{
		return;
	}
	TArray<uint32> InForce;
	for (const FKodLawInfo& L : LegislationRegistry->GetLaws())
	{
		if (L.bInForce && AdministrationRegistry->Find(L.Polity))
		{
			InForce.AddUnique(L.Polity);
		}
	}
	for (const uint32 P : InForce)
	{
		LegislationRegistry->SyncAdministration(*AdministrationRegistry, P);
	}
}

void FKodAtlasViewModel::SetAdministrationRegistry(TSharedPtr<FKodAdministrationRegistry> Registry)
{
	if (AdministrationRegistry)
	{
		AdministrationRegistry->OnChanged().Remove(AdministrationChangedHandle);
	}
	AdministrationRegistry = MoveTemp(Registry);
	if (AdministrationRegistry)
	{
		AdministrationRegistry->SetYear(Year);
		AdministrationChangedHandle = AdministrationRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetConstitutionRegistry(TSharedPtr<FKodConstitutionRegistry> Registry)
{
	if (ConstitutionRegistry)
	{
		ConstitutionRegistry->OnChanged().Remove(ConstitutionChangedHandle);
	}
	ConstitutionRegistry = MoveTemp(Registry);
	if (ConstitutionRegistry)
	{
		ConstitutionRegistry->SetYear(Year);
		ConstitutionChangedHandle = ConstitutionRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetPersonRegistry(TSharedPtr<FKodPersonRegistry> Registry)
{
	if (PersonRegistry)
	{
		PersonRegistry->OnChanged().Remove(PersonChangedHandle);
	}
	PersonRegistry = MoveTemp(Registry);
	if (PersonRegistry)
	{
		PersonChangedHandle = PersonRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetSymbolRegistry(TSharedPtr<FKodSymbolRegistry> Registry)
{
	if (SymbolRegistry)
	{
		SymbolRegistry->OnChanged().Remove(SymbolChangedHandle);
	}
	SymbolRegistry = MoveTemp(Registry);
	if (SymbolRegistry)
	{
		SymbolChangedHandle = SymbolRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	Changed.Broadcast();
}

void FKodAtlasViewModel::SetPolityRegistry(TSharedPtr<FKodPolityRegistry> Registry)
{
	if (PolityRegistry)
	{
		PolityRegistry->OnChanged().Remove(PolityChangedHandle);
	}
	PolityRegistry = MoveTemp(Registry);
	if (PolityRegistry)
	{
		PolityChangedHandle = PolityRegistry->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	else if (MapMode == EKodAtlasMapMode::States)
	{
		MapMode = EKodAtlasMapMode::Political;
	}
	Changed.Broadcast();
}

uint32 FKodAtlasViewModel::ProvinceOf(uint32 Unit) const
{
	for (int32 Depth = 0; GeoEditor && Depth < 4; ++Depth)
	{
		const FKodGeoUnit* U = GeoEditor->FindUnit(Unit);
		if (!U)
		{
			return 0;
		}
		if (U->Parent == 0)
		{
			return U->Id;
		}
		Unit = U->Parent;
	}
	return 0;
}

TArray<uint32> FKodAtlasViewModel::ProvinceIds() const
{
	TArray<uint32> Out;
	if (GeoEditor)
	{
		for (const FKodGeoUnit& U : GeoEditor->GetUnits())
		{
			if (U.Parent == 0)
			{
				Out.Add(U.Id);
			}
		}
	}
	return Out;
}

void FKodAtlasViewModel::SetGeoEditor(TSharedPtr<FKodGeoEditor> Editor)
{
	if (GeoEditor)
	{
		GeoEditor->OnChanged().Remove(GeoChangedHandle);
	}
	GeoEditor = MoveTemp(Editor);
	if (GeoEditor)
	{
		GeoChangedHandle = GeoEditor->OnChanged().AddLambda([this]() { Changed.Broadcast(); });
	}
	else if (MapMode == EKodAtlasMapMode::Admin)
	{
		MapMode = EKodAtlasMapMode::Political;
	}
	Changed.Broadcast();
}

FColor FKodAtlasViewModel::AdminUnitColor(uint32 Unit) const
{
	if (!GeoEditor)
	{
		return KodAtlasColors::NeutralLand;
	}
	// Province hue from its id, sub-units differ in brightness so borders stay readable.
	uint32 Province = Unit;
	int32 Depth = 0;
	while (const FKodGeoUnit* U = GeoEditor->FindUnit(Province))
	{
		if (U->Parent == 0 || ++Depth > 3)
		{
			break;
		}
		Province = U->Parent;
	}
	const uint8 Hue = static_cast<uint8>((Province * 47u + 11u) & 0xFF);
	const uint8 Val = static_cast<uint8>(Unit == Province ? 200 : 150 + (Unit * 37u) % 90);
	return FLinearColor::MakeFromHSV8(Hue, 120, Val).ToFColor(true);
}

bool FKodAtlasViewModel::HasLanguageData() const
{
	return HasCountryLayer() && Countries.ContainsByPredicate([](const FKodAtlasCountry& C) { return C.LanguageFamilies.Num() > 0; });
}

FColor FKodAtlasViewModel::FamilyColor(const FString& Family) const
{
	// Categorical palette (readable on the dark map) for the leading families.
	static const FColor Palette[] = {
		FColor(78, 161, 214), FColor(240, 135, 60), FColor(98, 190, 110), FColor(222, 88, 98), FColor(166, 120, 210), FColor(230, 200, 80),
		FColor(70, 200, 190), FColor(236, 140, 196), FColor(150, 110, 80), FColor(180, 210, 90), FColor(120, 140, 230), FColor(200, 170, 140)};
	if (const int32* Rank = FamilyRanks.Find(Family); Rank && *Rank < UE_ARRAY_COUNT(Palette))
	{
		return Palette[*Rank];
	}
	// Others: hue from a stable FNV-1a hash of the name, muted so the palette stands out.
	uint32 Hash = 2166136261u;
	for (const TCHAR Ch : Family)
	{
		Hash = (Hash ^ static_cast<uint32>(Ch)) * 16777619u;
	}
	const uint8 Hue = static_cast<uint8>(Hash & 0xFF);
	const uint8 Sat = static_cast<uint8>(60 + ((Hash >> 8) % 50));
	const uint8 Val = static_cast<uint8>(130 + ((Hash >> 16) % 50));
	return FLinearColor::MakeFromHSV8(Hue, Sat, Val).ToFColor(true);
}

TArray<TPair<FString, int32>> FKodAtlasViewModel::GetLeadingFamilies(int32 MaxCount) const
{
	TMap<FString, int32> Leads;
	for (const FKodAtlasCountry& C : Countries)
	{
		if (C.LanguageFamilies.Num() > 0)
		{
			Leads.FindOrAdd(C.LanguageFamilies[0].Key)++;
		}
	}
	TArray<TPair<FString, int32>> Sorted;
	for (const auto& Pair : Leads)
	{
		Sorted.Emplace(Pair.Key, Pair.Value);
	}
	Sorted.Sort([](const TPair<FString, int32>& A, const TPair<FString, int32>& B) { return A.Value != B.Value ? A.Value > B.Value : A.Key < B.Key; });
	if (Sorted.Num() > MaxCount)
	{
		Sorted.SetNum(MaxCount);
	}
	return Sorted;
}

int32 FKodAtlasViewModel::GetEconomyDataYear() const
{
	int32 Best = INDEX_NONE;
	for (const FKodAtlasCountry& C : Countries)
	{
		for (const auto& Pair : C.GdpPerCapita)
		{
			if (Pair.Key <= Year && (Best == INDEX_NONE || Pair.Key > Best))
			{
				Best = Pair.Key;
			}
		}
	}
	return Best;
}

bool FKodAtlasViewModel::GetCountryAtUV(const FVector2D& UV, int32& OutIndex) const
{
	if (!HasCountryLayer() || UV.X < 0.0 || UV.X >= 1.0 || UV.Y < 0.0 || UV.Y >= 1.0)
	{
		return false;
	}
	const int32 X = FMath::Clamp(FMath::FloorToInt32(UV.X * CountryWidth), 0, CountryWidth - 1);
	const int32 Y = FMath::Clamp(FMath::FloorToInt32(UV.Y * CountryHeight), 0, CountryHeight - 1);
	OutIndex = CountryIndex[Y * CountryWidth + X];
	return true;
}

int32 FKodAtlasViewModel::GdpClass(double Value)
{
	return Value < 1000.0 ? 0 : Value < 3000.0 ? 1 : Value < 10000.0 ? 2 : Value < 30000.0 ? 3 : 4;
}

FColor FKodAtlasViewModel::GdpClassColor(int32 Class)
{
	// Sequential, colour-blind-safe ramp (dark violet to yellow).
	static const FColor Ramp[] = {FColor(68, 1, 84), FColor(59, 82, 139), FColor(33, 145, 140), FColor(94, 201, 98), FColor(253, 231, 37)};
	return Ramp[FMath::Clamp(Class, 0, 4)];
}

void FKodAtlasViewModel::AddRasterSources()
{
	Sources.RemoveAll([](const FKodAtlasSource& Source) { return Source.Id == TEXT("J") || Source.Id == TEXT("K") || Source.Id == TEXT("M") || Source.Id == TEXT("N"); });
	if (HasTerrainRaster())
	{
		Sources.Add({TEXT("J"), TEXT("GEBCO"), TEXT("2026"),
			TEXT("GEBCO Bathymetric Compilation Group 2026. GEBCO_2026 Grid, 15 arc-second global terrain model. DOI: 10.5285/4f68d5c7-45eb-f999-e063-7086abc036fa.")});
	}
	if (HasClimateRaster())
	{
		Sources.Add({TEXT("K"), TEXT("Köppen-Geiger (Beck et al. 2023)"), TEXT("1991–2020"),
			TEXT("Beck, H. E. et al. (2023): High-resolution (1 km) Köppen-Geiger maps for 1901–2099 based on constrained CMIP6 projections. Scientific Data 10, 724, doi:10.1038/s41597-023-02549-6. Daten: doi:10.6084/m9.figshare.21789074.v2, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). Verwendet: 0,1°-Karte 1991–2020 (heutiges Klima, keine historische Rekonstruktion).")});
	}
	if (HasEconomyData())
	{
		Sources.Add({TEXT("M"), TEXT("Maddison Project Database"), TEXT("2023"),
			TEXT("Maddison Project Database, version 2023: Bolt, J. and van Zanden, J. L. (2024), Maddison style estimates of the evolution of the world economy: A new 2023 update, Journal of Economic Surveys, 1–41, doi:10.1111/joes.12618. Daten: doi:10.34894/INZBF2, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). Verwendet: BIP pro Kopf (2011er internationale Dollar) heutiger Staaten, Ländergrenzen von Natural Earth (Public Domain); keine historischen Grenzen.")});
	}
	if (HasLanguageData())
	{
		Sources.Add({TEXT("N"), TEXT("Glottolog"), TEXT("5.4"),
			TEXT("Hammarström, Harald & Forkel, Robert & Haspelmath, Martin & Bank, Sebastian. 2026. Glottolog 5.4. Leipzig: Max Planck Institute for Evolutionary Anthropology. doi:10.5281/zenodo.596479, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). Verwendet: Anzahl der Sprachen je Sprachfamilie und heutigem Staat (country_ids), keine Sprecherzahlen, keine historische Verbreitung.")});
	}
}

FColor FKodAtlasViewModel::TerrainColor(int16 Height)
{
	struct FStop { int32 Height; FColor Color; };
	static const FStop Stops[] = {
		{-11000, FColor(3, 8, 20)}, {-6000, FColor(6, 20, 42)}, {-2000, FColor(9, 43, 65)},
		{-200, FColor(24, 76, 91)}, {0, FColor(46, 105, 91)}, {250, FColor(77, 126, 82)},
		{900, FColor(126, 137, 91)}, {1800, FColor(157, 133, 111)},
		{3200, FColor(190, 178, 150)}, {5000, FColor(231, 226, 211)},
	};
	for (int32 i = 1; i < UE_ARRAY_COUNT(Stops); ++i)
	{
		if (Height <= Stops[i].Height)
		{
			const float Alpha = FMath::GetMappedRangeValueClamped(
				FVector2D(Stops[i - 1].Height, Stops[i].Height), FVector2D(0.f, 1.f), static_cast<float>(Height));
			const FColor A = Stops[i - 1].Color, B = Stops[i].Color;
			return FColor(
				static_cast<uint8>(FMath::Lerp(A.R, B.R, Alpha)),
				static_cast<uint8>(FMath::Lerp(A.G, B.G, Alpha)),
				static_cast<uint8>(FMath::Lerp(A.B, B.B, Alpha)), 255);
		}
	}
	return Stops[UE_ARRAY_COUNT(Stops) - 1].Color;
}

FString FKodAtlasViewModel::ClimateCode(int32 ClassId)
{
	return ClassId >= 1 && ClassId <= NumClimateClasses ? FString(KoppenClasses[ClassId - 1].Code) : FString();
}

FString FKodAtlasViewModel::ClimateName(int32 ClassId)
{
	return ClassId >= 1 && ClassId <= NumClimateClasses ? FString(KoppenClasses[ClassId - 1].Name) : FString();
}

FColor FKodAtlasViewModel::ClimateColor(int32 ClassId)
{
	return ClassId >= 1 && ClassId <= NumClimateClasses ? KoppenClasses[ClassId - 1].Color : KodAtlasColors::Sea;
}

bool FKodAtlasViewModel::GetClimateClassAtUV(const FVector2D& UV, int32& OutClass) const
{
	if (!HasClimateRaster() || UV.X < 0.0 || UV.X >= 1.0 || UV.Y < 0.0 || UV.Y >= 1.0)
	{
		return false;
	}
	const int32 X = FMath::Clamp(FMath::FloorToInt32(UV.X * ClimateWidth), 0, ClimateWidth - 1);
	const int32 Y = FMath::Clamp(FMath::FloorToInt32(UV.Y * ClimateHeight), 0, ClimateHeight - 1);
	OutClass = ClimateClasses[Y * ClimateWidth + X];
	return true;
}

void FKodAtlasViewModel::SetHighlightPolity(uint32 AtlasPolityId)
{
	if (HighlightPolity != AtlasPolityId)
	{
		HighlightPolity = AtlasPolityId;
		Changed.Broadcast();
	}
}

uint32 FKodAtlasViewModel::AtlasPolityOf(uint32 ScenarioPolityId)
{
	return ScenarioPolityId % KOD_SCENARIO_RUN_ID_STRIDE;
}

void FKodAtlasViewModel::SelectCell(int32 CellId)
{
	SelectedCell = CellId >= 0 && CellId < Cells.Num() ? CellId : INDEX_NONE;
	Changed.Broadcast();
}

const FKodAtlasPolity* FKodAtlasViewModel::FindPolity(uint32 Id) const
{
	return Id == 0 ? nullptr : Polities.FindByPredicate([Id](const FKodAtlasPolity& P) { return P.Id == Id; });
}

TArray<uint32> FKodAtlasViewModel::SearchPolities(const FString& Query, int32 MaxResults) const
{
	TArray<uint32> Results;
	const FString Needle = Query.TrimStartAndEnd();
	if (Needle.IsEmpty() || MaxResults <= 0 || MapMode != EKodAtlasMapMode::Political)
	{
		return Results;
	}

	const FString ActiveLayer = Layer == EKodAtlasLayer::DeJure ? TEXT("de_jure") : TEXT("de_facto");
	TArray<const FKodAtlasPolity*> Matches;
	for (const FKodAtlasPolity& Polity : Polities)
	{
		if (Polity.Layer == ActiveLayer && Polity.Name.Contains(Needle, ESearchCase::IgnoreCase))
		{
			Matches.Add(&Polity);
		}
	}
	Matches.Sort([&Needle](const FKodAtlasPolity& A, const FKodAtlasPolity& B)
	{
		auto Rank = [&Needle](const FString& Name)
		{
			if (Name.Equals(Needle, ESearchCase::IgnoreCase)) return 0;
			if (Name.StartsWith(Needle, ESearchCase::IgnoreCase)) return 1;
			return 2;
		};
		const int32 RankA = Rank(A.Name), RankB = Rank(B.Name);
		return RankA == RankB ? A.Name < B.Name : RankA < RankB;
	});
	for (int32 I = 0; I < FMath::Min(MaxResults, Matches.Num()); ++I)
	{
		Results.Add(Matches[I]->Id);
	}
	return Results;
}

bool FKodAtlasViewModel::SelectPolity(uint32 Id)
{
	const FString ActiveLayer = Layer == EKodAtlasLayer::DeJure ? TEXT("de_jure") : TEXT("de_facto");
	if (MapMode != EKodAtlasMapMode::Political || !Polities.ContainsByPredicate([Id, &ActiveLayer](const FKodAtlasPolity& P) { return P.Id == Id && P.Layer == ActiveLayer; }))
	{
		return false;
	}
	SelectedPolity = Id;
	SelectedCell = INDEX_NONE;
	bHasSelectedPoint = false;
	Changed.Broadcast();
	return true;
}

bool FKodAtlasViewModel::GetPolityBounds(uint32 Id, FVector2D& OutCenterUV, FVector2D& OutExtentUV) const
{
	const TArray<uint32>& Ids = Layer == EKodAtlasLayer::DeJure ? IdsDeJure : IdsDeFacto;
	if (MapMode != EKodAtlasMapMode::Political || Ids.Num() != static_cast<int32>(ImageWidth * ImageHeight) || Id == 0)
	{
		return false;
	}

	TArray<uint8> UsedColumns;
	UsedColumns.Init(static_cast<uint8>(0), static_cast<int32>(ImageWidth));
	int32 MinY = static_cast<int32>(ImageHeight), MaxY = -1;
	for (int32 I = 0; I < Ids.Num(); ++I)
	{
		if (Ids[I] == Id)
		{
			const int32 X = I % static_cast<int32>(ImageWidth);
			const int32 Y = I / static_cast<int32>(ImageWidth);
			UsedColumns[X] = 1;
			MinY = FMath::Min(MinY, Y);
			MaxY = FMath::Max(MaxY, Y);
		}
	}
	if (MaxY < MinY)
	{
		return false;
	}

	TArray<int32> Columns;
	for (int32 X = 0; X < UsedColumns.Num(); ++X)
	{
		if (UsedColumns[X]) Columns.Add(X);
	}
	int32 LargestGap = -1;
	int32 GapAfter = 0;
	for (int32 I = 0; I < Columns.Num(); ++I)
	{
		const int32 Next = I + 1 < Columns.Num() ? Columns[I + 1] : Columns[0] + static_cast<int32>(ImageWidth);
		const int32 Gap = Next - Columns[I];
		if (Gap > LargestGap)
		{
			LargestGap = Gap;
			GapAfter = I;
		}
	}
	const int32 Start = Columns[(GapAfter + 1) % Columns.Num()];
	const int32 WrappedSpan = static_cast<int32>(ImageWidth) - LargestGap + 1;
	const int32 CenterX = (Start + WrappedSpan / 2) % static_cast<int32>(ImageWidth);
	OutCenterUV = FVector2D((CenterX + 0.5) / ImageWidth, (MinY + MaxY + 1.0) / (2.0 * ImageHeight));
	OutExtentUV = FVector2D(static_cast<double>(WrappedSpan) / ImageWidth, static_cast<double>(MaxY - MinY + 1) / ImageHeight);
	return true;
}

TArray<int32> FKodAtlasViewModel::ReferenceYears() const
{
	TArray<int32> Years = {-99};
	for (int32 Century = 0; Century <= 20; ++Century)
	{
		Years.Add(1 + 100 * Century);
	}
	Years.Add(2024);
	Years.AddUnique(MaxYear);
	return Years;
}

FString FKodAtlasViewModel::YearLabel(int32 AstronomicalYear)
{
	return AstronomicalYear <= 0
		? FString::Printf(TEXT("%d v. Chr."), 1 - AstronomicalYear)
		: FString::Printf(TEXT("%d n. Chr."), AstronomicalYear);
}

FColor FKodAtlasViewModel::PolityColor(uint32 PolityId)
{
	// Golden-ratio hue steps keep neighbouring ids apart; muted like an old map.
	const uint32 Hash = PolityId * 2654435761u;
	const float Hue = static_cast<float>(Hash % 3600u) / 10.f;
	const float Sat = 0.38f + static_cast<float>((Hash >> 12) % 20u) / 100.f;
	const float Val = 0.52f + static_cast<float>((Hash >> 20) % 20u) / 100.f;
	return FLinearColor(Hue, Sat, Val).HSVToLinearRGB().ToFColor(true);
}

bool FKodAtlasViewModel::Refresh()
{
	if (!Atlas.IsValid())
	{
		return false;
	}
	if (Atlas.Raster(Year, Cols, Rows, Cells, YearInfo) != EKodStatus::Ok)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas raster failed for %d"), Year);
		return false;
	}
	FString Json;
	if (Atlas.YearJson(Year, Json) != EKodStatus::Ok)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas year JSON failed for %d"), Year);
		return false;
	}
	TSharedPtr<FJsonObject> Root;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
	{
		return false;
	}
	GapReason.Reset();
	Root->TryGetStringField(TEXT("gap"), GapReason);
	Polities.Reset();
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("polities")))
	{
		const TSharedPtr<FJsonObject>& O = V->AsObject();
		FKodAtlasPolity P;
		P.Id = static_cast<uint32>(O->GetIntegerField(TEXT("id")));
		P.Name = O->GetStringField(TEXT("name"));
		P.Layer = O->GetStringField(TEXT("layer"));
		P.Source = O->GetStringField(TEXT("source"));
		P.Record = O->GetStringField(TEXT("record"));
		P.License = O->GetStringField(TEXT("license"));
		Polities.Add(MoveTemp(P));
	}
	Sources.Reset();
	for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("sources")))
	{
		const TSharedPtr<FJsonObject>& O = V->AsObject();
		Sources.Add({O->GetStringField(TEXT("id")), O->GetStringField(TEXT("name")), O->GetStringField(TEXT("version")), O->GetStringField(TEXT("attribution"))});
	}
	AddRasterSources();
	if (!Cells.IsValidIndex(SelectedCell))
	{
		SelectedCell = INDEX_NONE;
	}
	if (Land.Num() == 0)
	{
		TArray<uint8> Mask;
		if (Atlas.RenderLand(ImageWidth, ImageHeight, Mask) == EKodStatus::Ok && Mask.Contains(1))
		{
			Land = MoveTemp(Mask);
		}
	}
	RenderIds();
	Changed.Broadcast();
	return true;
}

int32 FKodAtlasViewModel::PixelIndex(const FVector2D& UV) const
{
	if (UV.X < 0.0 || UV.X >= 1.0 || UV.Y < 0.0 || UV.Y >= 1.0)
	{
		return INDEX_NONE;
	}
	const int32 X = FMath::Clamp(FMath::FloorToInt32(UV.X * ImageWidth), 0, static_cast<int32>(ImageWidth) - 1);
	const int32 Y = FMath::Clamp(FMath::FloorToInt32(UV.Y * ImageHeight), 0, static_cast<int32>(ImageHeight) - 1);
	return Y * static_cast<int32>(ImageWidth) + X;
}

uint32 FKodAtlasViewModel::PolityAtUV(const FVector2D& UV, bool bDeJure) const
{
	const TArray<uint32>& Ids = bDeJure ? IdsDeJure : IdsDeFacto;
	const int32 I = PixelIndex(UV);
	return Ids.IsValidIndex(I) ? Ids[I] : 0;
}

bool FKodAtlasViewModel::IsLandAtUV(const FVector2D& UV) const
{
	const int32 I = PixelIndex(UV);
	return Land.Num() == 0 || (Land.IsValidIndex(I) && Land[I] != 0);
}

bool FKodAtlasViewModel::GetTerrainElevationAtUV(const FVector2D& UV, int32& OutMetres) const
{
	const int32 Pixel = PixelIndex(UV);
	if (Pixel == INDEX_NONE || !HasTerrainRaster())
	{
		return false;
	}
	const int32 SourceX = Pixel % static_cast<int32>(ImageWidth);
	const int32 SourceY = Pixel / static_cast<int32>(ImageWidth);
	const int32 X = FMath::Min(TerrainWidth - 1, SourceX * TerrainWidth / static_cast<int32>(ImageWidth));
	const int32 Y = FMath::Min(TerrainHeight - 1, SourceY * TerrainHeight / static_cast<int32>(ImageHeight));
	OutMetres = TerrainHeights[Y * TerrainWidth + X];
	return true;
}

uint32 FKodAtlasViewModel::SelectAtUV(const FVector2D& UV)
{
	if (PixelIndex(UV) == INDEX_NONE)
	{
		bHasSelectedPoint = false;
		SelectedPolity = 0;
		SelectedCell = INDEX_NONE;
		Changed.Broadcast();
		return 0;
	}
	SelectedLonLat = FVector2D(UV.X * 360.0 - 180.0, 90.0 - UV.Y * 180.0);
	bHasSelectedPoint = true;
	SelectedPolity = PolityAtUV(UV, Layer == EKodAtlasLayer::DeJure);
	const int32 Col = FMath::Clamp(FMath::FloorToInt32(UV.X * Cols), 0, static_cast<int32>(Cols) - 1);
	const int32 Row = FMath::Clamp(static_cast<int32>(Rows) - 1 - FMath::FloorToInt32(UV.Y * Rows), 0, static_cast<int32>(Rows) - 1);
	SelectedCell = Row * static_cast<int32>(Cols) + Col;
	Changed.Broadcast();
	return SelectedPolity;
}

bool FKodAtlasViewModel::RenderIds()
{
	const bool bOk = Atlas.Render(Year, false, ImageWidth, ImageHeight, IdsDeFacto) == EKodStatus::Ok
		&& Atlas.Render(Year, true, ImageWidth, ImageHeight, IdsDeJure) == EKodStatus::Ok;
	if (!bOk)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas render failed for %d"), Year);
	}
	if (bHasSelectedPoint)
	{
		const FVector2D UV((SelectedLonLat.X + 180.0) / 360.0, (90.0 - SelectedLonLat.Y) / 180.0);
		SelectedPolity = PolityAtUV(UV);
	}
	return bOk;
}

namespace
{
/** Political / land-and-sea colouring of an id image and land mask of the same
 *  size (full map or zoom LOD cut); null Ids = no polity fills, null Land = all land. */
void ColorizeMap(const uint32* Ids, const uint8* Land, int32 W, int32 H, uint32 HighlightPolity, uint32 SelectedPolity, TArray<FColor>& OutPixels)
{
	OutPixels.SetNumUninitialized(W * H);
	const bool bIds = Ids != nullptr;
	const bool bLand = Land != nullptr;
	using namespace KodAtlasColors;
	auto IsLand = [&](int32 I) { return !bLand || Land[I] != 0; };
	auto IdAt = [&](int32 I) { return bIds && IsLand(I) ? Ids[I] : 0u; };
	// Colour cache: a handful of hundred polities per year.
	TMap<uint32, FColor> Colors;
	uint32 LastId = 0;
	FColor LastColor;
	for (int32 Y = 0; Y < H; ++Y)
	{
		for (int32 X = 0; X < W; ++X)
		{
			const int32 I = Y * W + X;
			const int32 R = X + 1 < W ? I + 1 : I, L = X > 0 ? I - 1 : I, D = Y + 1 < H ? I + W : I, U = Y > 0 ? I - W : I;
			FColor C;
			if (!IsLand(I))
			{
				C = (IsLand(R) || IsLand(L) || IsLand(D) || IsLand(U)) ? CoastalWater : Sea;
			}
			else
			{
				const bool bCoast = !IsLand(R) || !IsLand(L) || !IsLand(D) || !IsLand(U);
				const uint32 Id = IdAt(I);
				if (Id == 0)
				{
					C = bCoast ? Coast : NeutralLand;
				}
				else
				{
					if (Id != LastId)
					{
						FColor* Cached = Colors.Find(Id);
						LastColor = Cached ? *Cached : Colors.Add(Id, FKodAtlasViewModel::PolityColor(Id));
						LastId = Id;
					}
					C = LastColor;
					const bool bEdge = IdAt(R) != Id || IdAt(L) != Id || IdAt(D) != Id || IdAt(U) != Id;
					const bool bMarked = Id == HighlightPolity || Id == SelectedPolity;
					if (bMarked)
					{
						C = FColor(FMath::Min(255, C.R + 60), FMath::Min(255, C.G + 55), FMath::Min(255, C.B + 30));
					}
					if (bEdge)
					{
						C = bMarked ? Selection : (bCoast ? Coast : PoliticalBorder);
					}
				}
			}
			C.A = 255;
			OutPixels[I] = C;
		}
	}
}
}

void FKodAtlasViewModel::RenderMap(TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const
{
	RenderMapRaw(OutPixels, OutWidth, OutHeight);
	// F-42: colour mode of the player (presentation only).
	KodColorModes::AdaptAll(OutPixels, KodColorModes::Current);
}

bool FKodAtlasViewModel::RenderDetail(const FKodAtlasWindow& Win, TArray<FColor>& OutPixels) const
{
	if (!RenderDetailRaw(Win, OutPixels))
	{
		return false;
	}
	KodColorModes::AdaptAll(OutPixels, KodColorModes::Current);
	return true;
}

void FKodAtlasViewModel::RenderMapRaw(TArray<FColor>& OutPixels, int32& OutWidth, int32& OutHeight) const
{
	OutWidth = static_cast<int32>(ImageWidth);
	OutHeight = static_cast<int32>(ImageHeight);
	const int32 W = OutWidth, H = OutHeight;
	OutPixels.SetNumUninitialized(W * H);
	if (MapMode == EKodAtlasMapMode::Climate && HasClimateRaster())
	{
		// Nearest class per pixel; sea next to land slightly lighter like the political map.
		using namespace KodAtlasColors;
		auto ClassAt = [&](int32 X, int32 Y)
		{
			const int32 CX = FMath::Min(ClimateWidth - 1, static_cast<int32>(static_cast<int64>(X) * ClimateWidth / W));
			const int32 CY = FMath::Min(ClimateHeight - 1, static_cast<int32>(static_cast<int64>(Y) * ClimateHeight / H));
			return ClimateClasses[CY * ClimateWidth + CX];
		};
		for (int32 Y = 0; Y < H; ++Y)
		{
			for (int32 X = 0; X < W; ++X)
			{
				const uint8 C = ClassAt(X, Y);
				FColor Out;
				if (C == 0)
				{
					const bool bNearLand = (X > 0 && ClassAt(X - 1, Y) != 0) || (X + 1 < W && ClassAt(X + 1, Y) != 0)
						|| (Y > 0 && ClassAt(X, Y - 1) != 0) || (Y + 1 < H && ClassAt(X, Y + 1) != 0);
					Out = bNearLand ? CoastalWater : Sea;
				}
				else
				{
					Out = ClimateColor(C);
				}
				Out.A = 255;
				OutPixels[Y * W + X] = Out;
			}
		}
		return;
	}
	if (MapMode == EKodAtlasMapMode::States && GeoEditor && GeoEditor->IsValid() && PolityRegistry)
	{
		// Polity colour per province; provinces without polity light, cells without province neutral.
		const int32 GC = GeoEditor->GetCols(), GR = GeoEditor->GetRows();
		const TArray<uint32>& Owners = GeoEditor->GetOwners();
		const TArray<uint8>& CellLand = GeoEditor->GetLand();
		TMap<uint32, uint32> PolityOfUnit;
		auto Polity = [&](int32 Cell) -> uint32
		{
			if (!Owners.IsValidIndex(Cell) || Owners[Cell] == 0) return 0;
			if (const uint32* Hit = PolityOfUnit.Find(Owners[Cell])) return *Hit;
			return PolityOfUnit.Add(Owners[Cell], PolityRegistry->OwnerOf(ProvinceOf(Owners[Cell])));
		};
		auto CellAt = [&](int32 X, int32 Y)
		{
			return FMath::Min(GR - 1, static_cast<int32>(static_cast<int64>(Y) * GR / H)) * GC
				+ FMath::Min(GC - 1, static_cast<int32>(static_cast<int64>(X) * GC / W));
		};
		for (int32 Y = 0; Y < H; ++Y)
		{
			for (int32 X = 0; X < W; ++X)
			{
				const int32 Cell = CellAt(X, Y);
				FColor Out = KodAtlasColors::Sea;
				if (CellLand.IsValidIndex(Cell) && CellLand[Cell] != 0)
				{
					const uint32 P = Polity(Cell);
					const FKodPolityInfo* Info = P ? PolityRegistry->Find(P) : nullptr;
					Out = Info ? KodAtlasColors::State(Info->Color)
						: (Owners[Cell] != 0 ? KodAtlasColors::ProvinceWithoutState : KodAtlasColors::NeutralLand);
					const int32 Right = X + 1 < W ? CellAt(X + 1, Y) : Cell, Down = Y + 1 < H ? CellAt(X, Y + 1) : Cell;
					if ((Right != Cell && Polity(Right) != P) || (Down != Cell && Polity(Down) != P))
					{
						Out = FColor(Out.R / 2, Out.G / 2, Out.B / 2);
					}
					else if (P != 0 && P == PolityRegistry->GetActive())
					{
						Out = FColor(FMath::Min(255, Out.R + 40), FMath::Min(255, Out.G + 40), FMath::Min(255, Out.B + 30));
					}
				}
				Out.A = 255;
				OutPixels[Y * W + X] = Out;
			}
		}
		return;
	}
	if (MapMode == EKodAtlasMapMode::Admin && GeoEditor && GeoEditor->IsValid())
	{
		// Editor cells: owner colour, darker unit borders, gold selection, neutral unknown land.
		const int32 GC = GeoEditor->GetCols(), GR = GeoEditor->GetRows();
		const TArray<uint32>& Owners = GeoEditor->GetOwners();
		const TArray<uint8>& CellLand = GeoEditor->GetLand();
		using namespace KodAtlasColors;
		TMap<uint32, FColor> UnitColors;
		auto CellAt = [&](int32 X, int32 Y)
		{
			return FMath::Min(GR - 1, static_cast<int32>(static_cast<int64>(Y) * GR / H)) * GC
				+ FMath::Min(GC - 1, static_cast<int32>(static_cast<int64>(X) * GC / W));
		};
		for (int32 Y = 0; Y < H; ++Y)
		{
			for (int32 X = 0; X < W; ++X)
			{
				const int32 Cell = CellAt(X, Y);
				FColor Out;
				if (!CellLand.IsValidIndex(Cell) || CellLand[Cell] == 0)
				{
					Out = Sea;
				}
				else
				{
					const uint32 Owner = Owners.IsValidIndex(Cell) ? Owners[Cell] : 0;
					Out = Owner == 0 ? NeutralLand : (UnitColors.Contains(Owner) ? UnitColors[Owner] : UnitColors.Add(Owner, AdminUnitColor(Owner)));
					const int32 Right = X + 1 < W ? CellAt(X + 1, Y) : Cell, Down = Y + 1 < H ? CellAt(X, Y + 1) : Cell;
					const bool bBorder = (Owners.IsValidIndex(Right) && Owners[Right] != Owner) || (Owners.IsValidIndex(Down) && Owners[Down] != Owner);
					if (GeoEditor->IsSelected(Cell))
					{
						Out = FColor((Out.R + Selection.R * 2) / 3, (Out.G + Selection.G * 2) / 3, (Out.B + Selection.B * 2) / 3);
					}
					if (bBorder)
					{
						Out = FColor(Out.R / 2, Out.G / 2, Out.B / 2);
					}
				}
				Out.A = 255;
				OutPixels[Y * W + X] = Out;
			}
		}
		return;
	}
	if ((MapMode == EKodAtlasMapMode::Economy && HasEconomyData()) || (MapMode == EKodAtlasMapMode::Culture && HasLanguageData()))
	{
		// Present-day countries coloured by the GDP class of the data year (economy) or by
		// the family with the most Glottolog languages (culture); land without a country or
		// a value stays neutral grey, sea as in the other modes.
		const int32 DataYear = GetEconomyDataYear();
		TArray<FColor> CountryColor;
		CountryColor.Init(KodAtlasColors::NoData, Countries.Num() + 1);
		for (int32 i = 0; i < Countries.Num(); ++i)
		{
			if (MapMode == EKodAtlasMapMode::Culture)
			{
				if (Countries[i].LanguageFamilies.Num() > 0)
				{
					CountryColor[i + 1] = FamilyColor(Countries[i].LanguageFamilies[0].Key);
				}
			}
			else if (const double* Value = Countries[i].GdpPerCapita.Find(DataYear))
			{
				CountryColor[i + 1] = GdpClassColor(GdpClass(*Value));
			}
		}
		const bool bLand = Land.Num() == W * H;
		auto IndexAt = [&](int32 X, int32 Y)
		{
			const int32 CX = FMath::Min(CountryWidth - 1, static_cast<int32>(static_cast<int64>(X) * CountryWidth / W));
			const int32 CY = FMath::Min(CountryHeight - 1, static_cast<int32>(static_cast<int64>(Y) * CountryHeight / H));
			return CountryIndex[CY * CountryWidth + CX];
		};
		auto IsLand = [&](int32 X, int32 Y) { return bLand ? Land[Y * W + X] != 0 : IndexAt(X, Y) != 0; };
		for (int32 Y = 0; Y < H; ++Y)
		{
			for (int32 X = 0; X < W; ++X)
			{
				FColor Out;
				const uint8 C = IndexAt(X, Y);
				if (C != 0)
				{
					Out = CountryColor[C];
					const bool bEdge = (X + 1 < W && IndexAt(X + 1, Y) != C) || (Y + 1 < H && IndexAt(X, Y + 1) != C);
					if (bEdge)
					{
						Out = FColor(Out.R * 3 / 5, Out.G * 3 / 5, Out.B * 3 / 5);
					}
				}
				else if (IsLand(X, Y))
				{
					Out = KodAtlasColors::NoData;
				}
				else
				{
					const bool bNearLand = (X > 0 && IsLand(X - 1, Y)) || (X + 1 < W && IsLand(X + 1, Y))
						|| (Y > 0 && IsLand(X, Y - 1)) || (Y + 1 < H && IsLand(X, Y + 1));
					Out = bNearLand ? KodAtlasColors::CoastalWater : KodAtlasColors::Sea;
				}
				Out.A = 255;
				OutPixels[Y * W + X] = Out;
			}
		}
		return;
	}
	if (MapMode == EKodAtlasMapMode::Terrain && HasTerrainRaster())
	{
		for (int32 Y = 0; Y < H; ++Y)
		{
			const int32 TY = FMath::Min(TerrainHeight - 1, Y * TerrainHeight / H);
			for (int32 X = 0; X < W; ++X)
			{
				const int32 TX = FMath::Min(TerrainWidth - 1, X * TerrainWidth / W);
				const int32 I = TY * TerrainWidth + TX;
				FColor C = TerrainColor(TerrainHeights[I]);
				const int32 West = TX > 0 ? I - 1 : I;
				const int32 East = TX + 1 < TerrainWidth ? I + 1 : I;
				const int32 North = TY > 0 ? I - TerrainWidth : I;
				const int32 South = TY + 1 < TerrainHeight ? I + TerrainWidth : I;
				const float Slope = static_cast<float>(TerrainHeights[West] - TerrainHeights[East]
					+ TerrainHeights[South] - TerrainHeights[North]);
				const float Shade = FMath::Clamp(0.9f + Slope * 0.00012f, 0.68f, 1.16f);
				C.R = static_cast<uint8>(FMath::Clamp(C.R * Shade, 0.f, 255.f));
				C.G = static_cast<uint8>(FMath::Clamp(C.G * Shade, 0.f, 255.f));
				C.B = static_cast<uint8>(FMath::Clamp(C.B * Shade, 0.f, 255.f));
				OutPixels[Y * W + X] = C;
			}
		}
		return;
	}
	const TArray<uint32>& Ids = Layer == EKodAtlasLayer::DeFacto ? IdsDeFacto : IdsDeJure;
	ColorizeMap(MapMode == EKodAtlasMapMode::Political && Ids.Num() == W * H ? Ids.GetData() : nullptr,
		Land.Num() == W * H ? Land.GetData() : nullptr, W, H, HighlightPolity, SelectedPolity, OutPixels);
}

FKodAtlasWindow FKodAtlasViewModel::DetailWindow(double MinU, double MinV, double SpanU, double SpanV, int32 PixelsX)
{
	FKodAtlasWindow Win;
	if (SpanU <= 0.0 || SpanV <= 0.0 || PixelsX <= 0)
	{
		return Win;
	}
	PixelsX = FMath::Min(PixelsX, static_cast<int32>(MaxDetailSide) - 2);
	// Virtual world width giving one image pixel per screen pixel, 2:1 like the map.
	const double Full = FMath::Clamp(PixelsX / SpanU, static_cast<double>(ImageWidth), static_cast<double>(MaxDetailFullWidth));
	Win.FullWidth = static_cast<uint32>(FMath::RoundToInt64(Full / 2.0)) * 2;
	Win.FullHeight = Win.FullWidth / 2;
	if (Win.FullWidth <= ImageWidth)
	{
		Win.Width = Win.Height = 0; // base image is already sharp enough
		return Win;
	}
	double U = FMath::Fmod(MinU, 1.0);
	if (U < 0.0) U += 1.0;
	const double V = FMath::Clamp(MinV, 0.0, 1.0);
	Win.X0 = FMath::Min<uint32>(Win.FullWidth - 1, static_cast<uint32>(FMath::FloorToInt64(U * Win.FullWidth)));
	Win.Y0 = FMath::Min<uint32>(Win.FullHeight - 1, static_cast<uint32>(FMath::FloorToInt64(V * Win.FullHeight)));
	Win.Width = FMath::Min(FMath::Min(Win.FullWidth, MaxDetailSide), static_cast<uint32>(FMath::CeilToInt64(SpanU * Win.FullWidth)) + 2);
	Win.Height = FMath::Min(FMath::Min(Win.FullHeight - Win.Y0, MaxDetailSide), static_cast<uint32>(FMath::CeilToInt64(FMath::Min(SpanV, 1.0) * Win.FullHeight)) + 2);
	return Win;
}

bool FKodAtlasViewModel::RenderDetailRaw(const FKodAtlasWindow& Win, TArray<FColor>& OutPixels) const
{
	if (!IsReady() || Win.Width == 0 || Win.Height == 0 || (MapMode == EKodAtlasMapMode::Terrain || MapMode == EKodAtlasMapMode::Climate
		|| MapMode == EKodAtlasMapMode::Economy || MapMode == EKodAtlasMapMode::Culture || MapMode == EKodAtlasMapMode::Admin || MapMode == EKodAtlasMapMode::States))
	{
		return false; // terrain, climate and country rasters have no finer source than the base image
	}
	TArray<uint32> Ids;
	TArray<uint8> LandCut;
	if (MapMode == EKodAtlasMapMode::Political
		&& Atlas.RenderWindow(Year, Layer == EKodAtlasLayer::DeJure, Win, Ids) != EKodStatus::Ok)
	{
		return false;
	}
	const bool bLand = HasLand() && Atlas.RenderLandWindow(Win, LandCut) == EKodStatus::Ok;
	const int32 W = static_cast<int32>(Win.Width), H = static_cast<int32>(Win.Height);
	ColorizeMap(Ids.Num() == W * H ? Ids.GetData() : nullptr, bLand ? LandCut.GetData() : nullptr, W, H,
		HighlightPolity, SelectedPolity, OutPixels);
	return true;
}
