#pragma once

#include "CoreMinimal.h"
#include "Misc/Optional.h"

struct KodStats;
class FKodAiRegistry;
class FKodMarketRegistry;
class FKodPopulationRegistry;

/** One metric of a state over all sampled months (F-38, #48). Unknown values are unset, never 0. */
struct KINGSOFDAWNSIMULATION_API FKodStatsMetric
{
	uint8 Metric = 0;
	uint8 Dashboard = 0;
	uint8 Unit = 0;
	/** 0 world, 1 population, 2 markets, 3 derived, 4 no domain yet. */
	uint8 Source = 0;
	bool bMonetary = false;
	TArray<TOptional<int64>> Values;
};

/** Statistics view of one state in one value view. */
struct KINGSOFDAWNSIMULATION_API FKodStatsView
{
	FText Error;
	/** Sampled months (X year, Y month), ascending. */
	TArray<FIntPoint> Periods;
	TArray<uint32> Polities;
	TArray<uint32> Compare;
	uint32 Polity = 0;
	uint8 View = 0;
	/** Indexed by metric tag. */
	TArray<FKodStatsMetric> Metrics;

	const FKodStatsMetric* Find(uint8 Metric) const { return Metrics.IsValidIndex(Metric) ? &Metrics[Metric] : nullptr; }
	/** Latest value of a metric (unset: unknown or no month sampled). */
	TOptional<int64> Latest(uint8 Metric) const;
};

/**
 * F-38 statistics (#48): samples the game world, the population and the
 * markets once per month in Rust and answers series, rankings and CSV
 * exports. Its state travels with the game save.
 */
class KINGSOFDAWNSIMULATION_API FKodStatsRegistry
{
public:
	/** Metric tags (stable, see kod-stats). */
	enum EMetric : uint8
	{
		Population = 0, Urban, LabourForce, Gdp, GdpGrowth, ProductionValue, Revenue, Spending, Balance, Debt, DebtRatio,
		TradePartners, Exports, Imports, PriceIndex, Inflation, HealthSpending, DeathRate, BirthRate, EducationSpending,
		Schooled, MilitarySpending, MilitaryShare, Emissions, MetricCount
	};
	enum EDashboard : uint8 { DPopulation = 0, DProduction, DBudget, DTrade, DHealth, DEducation, DMilitary, DEnvironment, DashboardCount };
	enum EUnit : uint8 { Persons = 0, Money, BasisPoints, PerMille, Count, Index };
	/** Value views. */
	enum EView : uint8 { Nominal = 0, Real = 1, PerCapita = 2, RealPerCapita = 3 };

	FKodStatsRegistry() = default;
	~FKodStatsRegistry();
	FKodStatsRegistry(const FKodStatsRegistry&) = delete;
	FKodStatsRegistry& operator=(const FKodStatsRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }

	/** Records a month from the given registries (each may be null). */
	bool Sample(FKodAiRegistry* World, FKodPopulationRegistry* People, FKodMarketRegistry* Markets, int32 Year, int32 Month);
	/** Last sampled month (unset: none). */
	TOptional<FIntPoint> LastPeriod() const;
	bool SetComparison(const TArray<uint32>& Polities);
	bool Clear();

	FKodStatsView View(uint32 Polity, uint8 ViewTag) const;
	/** Best first; unknown values last. */
	TArray<TPair<uint32, TOptional<int64>>> Ranking(uint8 Metric, uint8 ViewTag, FIntPoint Period) const;
	/** CSV (`period,polity,metric,view,value`; unknown = empty field). */
	FString ExportCsv(const TArray<uint32>& Polities, const TArray<uint8>& Metrics, uint8 ViewTag, FIntPoint From, FIntPoint To) const;
	/** Writes a CSV to `Saved/KingsOfDawn/Exports/<Name>.csv`; returns the path (empty on failure). */
	FString WriteCsv(const FString& Csv, const FString& Name) const;

	/** Game save module (#167). */
	bool SaveState(TArray<uint8>& Out) const;
	TFunction<void()> PrepareRestore(const TArray<uint8>* Bytes);

	static FText MetricName(uint8 Metric);
	static FText DashboardName(uint8 Dashboard);
	static FText SourceName(uint8 Source);
	static FText ViewName(uint8 ViewTag);
	static FText PolityName(uint32 Polity);
	/** Value in its unit ("5,4 Mrd. Taler", "2,7 %", "12,3 ‰", "unbekannt"). */
	static FText ValueText(uint8 Metric, const TOptional<int64>& Value, uint8 ViewTag = Nominal);
	/** Metric tags of a dashboard. */
	static TArray<uint8> MetricsOf(uint8 Dashboard);
	static uint8 DashboardOf(uint8 Metric);
	/** Whether real and per-capita views change a metric. */
	static bool IsMonetary(uint8 Metric);

	const FText& GetMessage() const { return Message; }
	DECLARE_MULTICAST_DELEGATE(FChanged);
	FChanged& OnChanged() { return Changed; }

private:
	bool Finish(int32 Status, const uint32& Code);
	KodStats* Handle = nullptr;
	FText Message;
	FChanged Changed;
};
