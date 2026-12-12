#include "KodStatsRegistry.h"

#include "Dom/JsonObject.h"
#include "HAL/FileManager.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAiRegistry.h"
#include "KodBudgetRegistry.h"
#include "KodMarketRegistry.h"
#include "KodPopulationRegistry.h"
#include "KodSimulationHandle.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodStats"

namespace
{
	bool StatsReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString StatsUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool StatsNumber(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
	{
		double D = 0;
		if (!V.IsValid() || !V->TryGetNumber(D) || !FMath::IsFinite(D) || D < Min || D > Max || D != FMath::FloorToDouble(D))
		{
			return false;
		}
		Out = static_cast<int64>(D);
		return true;
	}

	bool StatsIds(const FJsonObject& Root, const TCHAR* Key, TArray<uint32>& Out)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!Root.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			int64 Id = 0;
			if (!StatsNumber(V, 1, MAX_uint32, Id))
			{
				return false;
			}
			Out.Add(static_cast<uint32>(Id));
		}
		return true;
	}

	/** Large values travel as JSON numbers (doubles): exact up to 2^53, far above any game amount. */
	bool StatsParse(const FString& Json, FKodStatsView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root)
		{
			return false;
		}
		const TArray<TSharedPtr<FJsonValue>>* Periods = nullptr;
		const TArray<TSharedPtr<FJsonValue>>* Metrics = nullptr;
		if (!Root->TryGetArrayField(TEXT("periods"), Periods) || !Root->TryGetArrayField(TEXT("metrics"), Metrics)
			|| !StatsIds(*Root, TEXT("polities"), Out.Polities) || !StatsIds(*Root, TEXT("compare"), Out.Compare))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *Periods)
		{
			const TArray<TSharedPtr<FJsonValue>>* Pair = nullptr;
			int64 Y = 0, M = 0;
			if (!V.IsValid() || !V->TryGetArray(Pair) || Pair->Num() != 2 || !StatsNumber((*Pair)[0], -100000, 100000, Y) || !StatsNumber((*Pair)[1], 1, 12, M))
			{
				return false;
			}
			Out.Periods.Add(FIntPoint(static_cast<int32>(Y), static_cast<int32>(M)));
		}
		for (const TSharedPtr<FJsonValue>& V : *Metrics)
		{
			const TSharedPtr<FJsonObject>* O = nullptr;
			const TArray<TSharedPtr<FJsonValue>>* Values = nullptr;
			FKodStatsMetric M;
			int64 Metric = 0, Dashboard = 0, Unit = 0, Source = 0;
			if (!V.IsValid() || !V->TryGetObject(O) || !StatsNumber((*O)->TryGetField(TEXT("metric")), 0, 255, Metric)
				|| !StatsNumber((*O)->TryGetField(TEXT("dashboard")), 0, 7, Dashboard) || !StatsNumber((*O)->TryGetField(TEXT("unit")), 0, 5, Unit)
				|| !StatsNumber((*O)->TryGetField(TEXT("source")), 0, 4, Source) || !(*O)->TryGetBoolField(TEXT("monetary"), M.bMonetary)
				|| !(*O)->TryGetArrayField(TEXT("values"), Values) || Values->Num() != Out.Periods.Num() || Metric != Out.Metrics.Num())
			{
				return false;
			}
			M.Metric = static_cast<uint8>(Metric);
			M.Dashboard = static_cast<uint8>(Dashboard);
			M.Unit = static_cast<uint8>(Unit);
			M.Source = static_cast<uint8>(Source);
			for (const TSharedPtr<FJsonValue>& X : *Values)
			{
				int64 Value = 0;
				if (X.IsValid() && X->IsNull())
				{
					M.Values.Add(TOptional<int64>());
				}
				else if (StatsNumber(X, -9.0e15, 9.0e15, Value))
				{
					M.Values.Add(Value);
				}
				else
				{
					return false;
				}
			}
			Out.Metrics.Add(MoveTemp(M));
		}
		return Out.Metrics.Num() == FKodStatsRegistry::MetricCount;
	}

	FText StatsError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		if (Rust.Contains(TEXT("too many comparison")))
		{
			return LOCTEXT("TooMany", "Höchstens 5 Vergleichsstaaten.");
		}
		if (Rust.Contains(TEXT("already sampled")))
		{
			return LOCTEXT("Sampled", "Dieser Monat ist schon erfasst.");
		}
		switch (Code)
		{
		case 2: return LOCTEXT("Unknown", "Dieser Staat hat noch keine Statistik.");
		case 3: return LOCTEXT("Invalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("Conflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("Failed", "Die Statistik konnte nicht aktualisiert werden.");
		}
	}
}

TOptional<int64> FKodStatsView::Latest(uint8 Metric) const
{
	const FKodStatsMetric* M = Find(Metric);
	return M && M->Values.Num() > 0 ? M->Values.Last() : TOptional<int64>();
}

FKodStatsRegistry::~FKodStatsRegistry()
{
	if (Handle)
	{
		kod_stats_destroy(Handle);
	}
}

bool FKodStatsRegistry::Create()
{
	if (Handle)
	{
		return true;
	}
	return kod_stats_create(KOD_ABI_VERSION, &Handle) == KOD_STATUS_OK && Handle;
}

bool FKodStatsRegistry::Finish(int32 Status, const uint32& Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = StatsError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodStatsRegistry::Sample(FKodAiRegistry* World, FKodPopulationRegistry* People, FKodMarketRegistry* Markets, int32 Year, int32 Month)
{
	if (!Handle || Month < 1 || Month > 12)
	{
		return false;
	}
	uint32 Code = 0;
	const KodStatus Status = kod_stats_sample(Handle, World ? World->GetHandle() : nullptr, People ? People->GetHandle() : nullptr,
		Markets ? Markets->GetHandle() : nullptr, Year, static_cast<uint8>(Month), &Code);
	return Finish(Status, Code);
}

TOptional<FIntPoint> FKodStatsRegistry::LastPeriod() const
{
	const FKodStatsView V = View(0, Nominal);
	return V.Periods.Num() > 0 ? V.Periods.Last() : TOptional<FIntPoint>();
}

bool FKodStatsRegistry::SetComparison(const TArray<uint32>& Polities)
{
	uint32 Code = 0;
	const KodStatus Status = Handle ? kod_stats_set_comparison(Handle, Polities.GetData(), static_cast<size_t>(Polities.Num()), &Code) : KOD_STATUS_NULL_POINTER;
	return Finish(Status, Code);
}

bool FKodStatsRegistry::Clear()
{
	const uint32 Code = 0;
	return Finish(Handle ? kod_stats_clear(Handle) : KOD_STATUS_NULL_POINTER, Code);
}

FKodStatsView FKodStatsRegistry::View(uint32 Polity, uint8 ViewTag) const
{
	FKodStatsView Out;
	TArray<uint8> Bytes;
	KodStats* H = Handle;
	if (!H || !StatsReadBytes([H, Polity, ViewTag](uint8* Buf, size_t Cap, size_t* Len) { return kod_stats_view_json(H, Polity, ViewTag, Buf, Cap, Len); }, Bytes)
		|| !StatsParse(StatsUtf8(Bytes), Out))
	{
		Out = FKodStatsView();
		Out.Error = LOCTEXT("InvalidView", "Die Statistik konnte nicht gelesen werden.");
	}
	Out.Polity = Polity;
	Out.View = ViewTag;
	return Out;
}

TArray<TPair<uint32, TOptional<int64>>> FKodStatsRegistry::Ranking(uint8 Metric, uint8 ViewTag, FIntPoint Period) const
{
	TArray<TPair<uint32, TOptional<int64>>> Out;
	TArray<uint8> Bytes;
	KodStats* H = Handle;
	if (!H || Period.Y < 1 || Period.Y > 12
		|| !StatsReadBytes([H, Metric, ViewTag, Period](uint8* Buf, size_t Cap, size_t* Len) { return kod_stats_ranking_json(H, Metric, ViewTag, Period.X, static_cast<uint8>(Period.Y), Buf, Cap, Len); }, Bytes))
	{
		return Out;
	}
	TArray<TSharedPtr<FJsonValue>> List;
	if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(StatsUtf8(Bytes)), List))
	{
		return Out;
	}
	for (const TSharedPtr<FJsonValue>& V : List)
	{
		const TSharedPtr<FJsonObject>* O = nullptr;
		int64 Id = 0, Value = 0;
		if (!V.IsValid() || !V->TryGetObject(O) || !StatsNumber((*O)->TryGetField(TEXT("polity")), 1, MAX_uint32, Id))
		{
			return {};
		}
		const TSharedPtr<FJsonValue> X = (*O)->TryGetField(TEXT("value"));
		Out.Add(TPair<uint32, TOptional<int64>>(static_cast<uint32>(Id),
			X.IsValid() && !X->IsNull() && StatsNumber(X, -9.0e15, 9.0e15, Value) ? TOptional<int64>(Value) : TOptional<int64>()));
	}
	return Out;
}

FString FKodStatsRegistry::ExportCsv(const TArray<uint32>& Polities, const TArray<uint8>& Metrics, uint8 ViewTag, FIntPoint From, FIntPoint To) const
{
	TArray<uint8> Bytes;
	KodStats* H = Handle;
	if (!H || From.Y < 1 || From.Y > 12 || To.Y < 1 || To.Y > 12
		|| !StatsReadBytes([&](uint8* Buf, size_t Cap, size_t* Len)
			{
				return kod_stats_export_csv(H, Polities.GetData(), static_cast<size_t>(Polities.Num()), Metrics.GetData(), static_cast<size_t>(Metrics.Num()),
					ViewTag, From.X, static_cast<uint8>(From.Y), To.X, static_cast<uint8>(To.Y), Buf, Cap, Len);
			}, Bytes))
	{
		return FString();
	}
	return StatsUtf8(Bytes);
}

FString FKodStatsRegistry::WriteCsv(const FString& Csv, const FString& Name) const
{
	if (Csv.IsEmpty())
	{
		return FString();
	}
	const FString Dir = FPaths::ProjectSavedDir() / TEXT("KingsOfDawn") / TEXT("Exports");
	IFileManager::Get().MakeDirectory(*Dir, true);
	const FString Path = FPaths::ConvertRelativePathToFull(Dir / (Name + TEXT(".csv")));
	return FFileHelper::SaveStringToFile(Csv, *Path, FFileHelper::EEncodingOptions::ForceUTF8WithoutBOM) ? Path : FString();
}

bool FKodStatsRegistry::SaveState(TArray<uint8>& Out) const
{
	KodStats* H = Handle;
	return H && StatsReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_stats_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodStatsRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	KodStats* Loaded = nullptr;
	const KodStatus Status = Bytes
		? kod_stats_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded)
		: kod_stats_create(KOD_ABI_VERSION, &Loaded);
	if (Status != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: statistics rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	// The new handle is released if the load is abandoned before the step runs.
	const TSharedRef<KodStats*> Hold = MakeShareable(new KodStats*(Loaded), [](KodStats** P) { if (*P) { kod_stats_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_stats_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodStatsRegistry::MetricName(uint8 Metric)
{
	switch (Metric)
	{
	case Population: return LOCTEXT("MPop", "Bevölkerung");
	case Urban: return LOCTEXT("MUrban", "Stadtbevölkerung");
	case LabourForce: return LOCTEXT("MLabour", "Erwerbspersonen");
	case Gdp: return LOCTEXT("MGdp", "BIP");
	case GdpGrowth: return LOCTEXT("MGrowth", "Wachstum");
	case ProductionValue: return LOCTEXT("MProd", "Marktproduktion");
	case Revenue: return LOCTEXT("MRev", "Steuereinnahmen");
	case Spending: return LOCTEXT("MSpend", "Staatsausgaben");
	case Balance: return LOCTEXT("MBal", "Haushaltssaldo");
	case Debt: return LOCTEXT("MDebt", "Staatsschulden");
	case DebtRatio: return LOCTEXT("MDebtRatio", "Schuldenquote");
	case TradePartners: return LOCTEXT("MPartners", "Handelspartner");
	case Exports: return LOCTEXT("MExp", "Exporte");
	case Imports: return LOCTEXT("MImp", "Importe");
	case PriceIndex: return LOCTEXT("MIndex", "Preisindex");
	case Inflation: return LOCTEXT("MInfl", "Inflation");
	case HealthSpending: return LOCTEXT("MHealth", "Gesundheitsausgaben");
	case DeathRate: return LOCTEXT("MDeath", "Sterberate");
	case BirthRate: return LOCTEXT("MBirth", "Geburtenrate");
	case EducationSpending: return LOCTEXT("MEdu", "Bildungsausgaben");
	case Schooled: return LOCTEXT("MSchool", "Mit Schulbildung");
	case MilitarySpending: return LOCTEXT("MMil", "Militärausgaben");
	case MilitaryShare: return LOCTEXT("MMilShare", "Militärquote");
	case Emissions: return LOCTEXT("MEmis", "Umweltbelastung");
	default: return FText::GetEmpty();
	}
}

FText FKodStatsRegistry::DashboardName(uint8 Dashboard)
{
	switch (Dashboard)
	{
	case DPopulation: return LOCTEXT("DPop", "Bevölkerung");
	case DProduction: return LOCTEXT("DProd", "Produktion");
	case DBudget: return LOCTEXT("DBudget", "Haushalt");
	case DTrade: return LOCTEXT("DTrade", "Handel");
	case DHealth: return LOCTEXT("DHealth", "Gesundheit");
	case DEducation: return LOCTEXT("DEdu", "Bildung");
	case DMilitary: return LOCTEXT("DMil", "Militär");
	case DEnvironment: return LOCTEXT("DEnv", "Umwelt");
	default: return FText::GetEmpty();
	}
}

FText FKodStatsRegistry::SourceName(uint8 Source)
{
	switch (Source)
	{
	case 0: return LOCTEXT("SWorld", "Spielwelt");
	case 1: return LOCTEXT("SPop", "Bevölkerung");
	case 2: return LOCTEXT("SMarket", "Märkte");
	case 3: return LOCTEXT("SDerived", "berechnet");
	default: return LOCTEXT("SNone", "noch keine Datenquelle");
	}
}

FText FKodStatsRegistry::ViewName(uint8 ViewTag)
{
	switch (ViewTag)
	{
	case Real: return LOCTEXT("VReal", "real");
	case PerCapita: return LOCTEXT("VPc", "pro Kopf");
	case RealPerCapita: return LOCTEXT("VRealPc", "real pro Kopf");
	default: return LOCTEXT("VNominal", "nominal");
	}
}

FText FKodStatsRegistry::PolityName(uint32 Polity)
{
	return FText::Format(LOCTEXT("Polity", "Staat {0}"), FText::AsNumber(Polity));
}

uint8 FKodStatsRegistry::DashboardOf(uint8 Metric)
{
	static const uint8 Table[MetricCount] = {
		DPopulation, DPopulation, DPopulation, DProduction, DProduction, DProduction, DBudget, DBudget, DBudget, DBudget, DBudget,
		DTrade, DTrade, DTrade, DTrade, DTrade, DHealth, DHealth, DHealth, DEducation, DEducation, DMilitary, DMilitary, DEnvironment};
	return Metric < MetricCount ? Table[Metric] : DEnvironment;
}

bool FKodStatsRegistry::IsMonetary(uint8 Metric)
{
	switch (Metric)
	{
	case Gdp: case ProductionValue: case Revenue: case Spending: case Balance: case Debt: case Exports: case Imports:
	case HealthSpending: case EducationSpending: case MilitarySpending:
		return true;
	default:
		return false;
	}
}

TArray<uint8> FKodStatsRegistry::MetricsOf(uint8 Dashboard)
{
	TArray<uint8> Out;
	for (uint8 M = 0; M < MetricCount; ++M)
	{
		if (DashboardOf(M) == Dashboard)
		{
			Out.Add(M);
		}
	}
	return Out;
}

FText FKodStatsRegistry::ValueText(uint8 Metric, const TOptional<int64>& Value, uint8 ViewTag)
{
	if (!Value.IsSet())
	{
		return LOCTEXT("Unknown", "unbekannt");
	}
	const int64 V = Value.GetValue();
	FNumberFormattingOptions One;
	One.SetMinimumFractionalDigits(1).SetMaximumFractionalDigits(1);
	switch (Metric)
	{
	case Population: case LabourForce:
		return V >= 1000000 ? FText::Format(LOCTEXT("Mio", "{0} Mio."), FText::AsNumber(V / 1.0e6, &One)) : FText::AsNumber(V);
	case Urban: case GdpGrowth: case DebtRatio: case Inflation: case Schooled: case MilitaryShare:
		return FText::Format(LOCTEXT("Pct", "{0} %"), FText::AsNumber(V / 100.0, &One));
	case DeathRate: case BirthRate:
		return FText::Format(LOCTEXT("PerMille", "{0} ‰"), FText::AsNumber(V));
	case PriceIndex:
		return FText::AsNumber(V / 100.0, &One);
	case TradePartners: case Emissions:
		return FText::AsNumber(V);
	default:
		break;
	}
	// Money: per-capita values stay in whole units.
	if (ViewTag == PerCapita || ViewTag == RealPerCapita)
	{
		return FText::Format(LOCTEXT("PcMoney", "{0} Taler"), FText::AsNumber(V));
	}
	return FKodBudgetRegistry::MoneyText(V, TEXT("Taler"));
}

#undef LOCTEXT_NAMESPACE
