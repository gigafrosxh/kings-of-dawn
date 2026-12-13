#include "KodEnvironmentRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodMarketRegistry.h"
#include "KodSimulationHandle.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodEnvironment"

namespace
{
	constexpr int32 KodEnvMaxSteps = 200;
	constexpr double KodEnvYearMin = -100000.0;
	constexpr double KodEnvYearMax = 100000.0;
	constexpr double KodEnvBig = 9.0e15;

	bool EnvReadBytes(TFunctionRef<KodStatus(uint8*, size_t, size_t*)> Call, TArray<uint8>& Bytes)
	{
		size_t Length = 0;
		if (Call(nullptr, 0, &Length) != KOD_STATUS_BUFFER_TOO_SMALL || Length == 0 || Length > static_cast<size_t>(MAX_int32))
		{
			return false;
		}
		Bytes.SetNumUninitialized(static_cast<int32>(Length));
		return Call(Bytes.GetData(), Length, &Length) == KOD_STATUS_OK;
	}

	FString EnvUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}

	bool EnvInt(const TSharedPtr<FJsonValue>& V, double Min, double Max, int64& Out)
	{
		double D = 0;
		if (!V.IsValid() || !V->TryGetNumber(D) || !FMath::IsFinite(D) || D < Min || D > Max || D != FMath::FloorToDouble(D))
		{
			return false;
		}
		Out = static_cast<int64>(D);
		return true;
	}

	template <typename T>
	bool EnvNum(const FJsonObject& O, const TCHAR* Key, double Min, double Max, T& Out)
	{
		int64 X = 0;
		if (!EnvInt(O.TryGetField(Key), Min, Max, X))
		{
			return false;
		}
		Out = static_cast<T>(X);
		return true;
	}

	/** A number or null (null leaves `bSet` false). */
	template <typename T>
	bool EnvOpt(const FJsonObject& O, const TCHAR* Key, double Min, double Max, bool& bSet, T& Out)
	{
		const TSharedPtr<FJsonValue> V = O.TryGetField(Key);
		if (!V.IsValid())
		{
			return false;
		}
		bSet = !V->IsNull();
		return !bSet || EnvNum(O, Key, Min, Max, Out);
	}

	bool EnvBool(const FJsonObject& O, const TCHAR* Key, bool& Out)
	{
		return O.TryGetBoolField(Key, Out);
	}

	bool EnvObjects(const FJsonObject& O, const TCHAR* Key, TFunctionRef<bool(const FJsonObject&)> Each)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!O.TryGetArrayField(Key, List))
		{
			return false;
		}
		for (const TSharedPtr<FJsonValue>& V : *List)
		{
			const TSharedPtr<FJsonObject>* Item = nullptr;
			if (!V.IsValid() || !V->TryGetObject(Item) || !Each(**Item))
			{
				return false;
			}
		}
		return true;
	}

	bool EnvParseRegion(const FJsonObject& C, FKodEnvRegion& X)
	{
		if (!EnvNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !C.TryGetStringField(TEXT("name"), X.Name) || !EnvNum(C, TEXT("climate"), 0, 4, X.Climate)
			|| !EnvNum(C, TEXT("area"), 0, KodEnvBig, X.Area) || !EnvNum(C, TEXT("cropland"), 0, KodEnvBig, X.Cropland)
			|| !EnvNum(C, TEXT("free"), 0, KodEnvBig, X.Free) || !EnvNum(C, TEXT("fertility"), 0, 1000, X.Fertility)
			|| !EnvNum(C, TEXT("moisture"), 0, 1000, X.Moisture) || !EnvNum(C, TEXT("water"), 0, KodEnvBig, X.Water)
			|| !EnvNum(C, TEXT("capacity"), 0, KodEnvBig, X.Capacity) || !EnvNum(C, TEXT("water_share"), 0, 1000, X.WaterShare)
			|| !EnvNum(C, TEXT("irrigation"), 0, 1000, X.Irrigation) || !EnvNum(C, TEXT("fertiliser"), 0, 1000, X.Fertiliser)
			|| !EnvBool(C, TEXT("rotation"), X.bRotation) || !EnvNum(C, TEXT("forest"), 0, KodEnvBig, X.Forest)
			|| !EnvNum(C, TEXT("unprotected"), 0, KodEnvBig, X.Unprotected) || !EnvNum(C, TEXT("logging"), 0, KodEnvBig, X.Logging)
			|| !EnvNum(C, TEXT("planting"), 0, KodEnvBig, X.Planting) || !EnvNum(C, TEXT("protected"), 0, 1000, X.Protected)
			|| !EnvBool(C, TEXT("filters"), X.bFilters) || !EnvNum(C, TEXT("air"), 0, 1000, X.Air)
			|| !EnvNum(C, TEXT("water_pollution"), 0, 1000, X.WaterPollution) || !EnvNum(C, TEXT("pending_loss"), 0, 1000, X.PendingLoss)
			|| !EnvNum(C, TEXT("harvest"), 0, KodEnvBig, X.Harvest) || !EnvNum(C, TEXT("potential"), 0, KodEnvBig, X.Potential)
			|| !EnvNum(C, TEXT("forecast"), 0, KodEnvBig, X.Forecast) || !EnvNum(C, TEXT("spread"), 0, 10000, X.Spread)
			|| !EnvNum(C, TEXT("drought_risk"), 0, 1000, X.DroughtRisk) || !EnvNum(C, TEXT("weather"), 0, 1000, X.Weather)
			|| !EnvNum(C, TEXT("emissions"), 0, KodEnvBig, X.Emissions))
		{
			return false;
		}
		return EnvObjects(C, TEXT("crops"), [&X](const FJsonObject& K)
			{
				FKodEnvCrop Crop;
				if (!EnvNum(K, TEXT("kind"), 0, 5, Crop.Kind) || !EnvNum(K, TEXT("area"), 0, KodEnvBig, Crop.Area) || !EnvNum(K, TEXT("harvest"), 0, KodEnvBig, Crop.Harvest))
				{
					return false;
				}
				X.Crops.Add(Crop);
				return true;
			})
			&& EnvObjects(C, TEXT("months"), [&X](const FJsonObject& M)
			{
				FKodEnvMonth Month;
				if (!EnvNum(M, TEXT("temperature"), -10000, 10000, Month.Temperature) || !EnvNum(M, TEXT("precipitation"), 0, 1.0e6, Month.Precipitation)
					|| !EnvNum(M, TEXT("moisture"), 0, 1000, Month.Moisture) || !EnvNum(M, TEXT("water"), 0, KodEnvBig, Month.Water)
					|| !EnvNum(M, TEXT("forecast"), 0, KodEnvBig, Month.Forecast))
				{
					return false;
				}
				X.Months.Add(Month);
				return true;
			});
	}

	bool EnvParse(const FString& Json, FKodEnvironmentView& Out)
	{
		TSharedPtr<FJsonObject> Root;
		if (!FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) || !Root.IsValid())
		{
			return false;
		}
		const FJsonObject& R = *Root;
		const TSharedPtr<FJsonObject>* Ind = nullptr;
		const TSharedPtr<FJsonObject>* Since = nullptr;
		const TSharedPtr<FJsonObject>* Supply = nullptr;
		if (!EnvNum(R, TEXT("year"), KodEnvYearMin, KodEnvYearMax, Out.Year) || !EnvNum(R, TEXT("mode"), 0, 1, Out.Mode)
			|| !EnvNum(R, TEXT("warming"), -10000, 10000, Out.Warming) || !EnvNum(R, TEXT("cumulative"), 0, KodEnvBig, Out.Cumulative)
			|| !EnvNum(R, TEXT("spread"), 0, 10000, Out.Spread) || !EnvNum(R, TEXT("meteorology_since"), KodEnvYearMin, KodEnvYearMax, Out.MeteorologySince)
			|| !EnvNum(R, TEXT("measured_since"), KodEnvYearMin, KodEnvYearMax, Out.MeasuredSince)
			|| !R.TryGetObjectField(TEXT("since"), Since) || !R.TryGetObjectField(TEXT("indicators"), Ind) || !R.TryGetObjectField(TEXT("supply"), Supply)
			|| !EnvNum(R, TEXT("errors"), 0, MAX_int32, Out.Errors))
		{
			return false;
		}
		const FJsonObject& S = **Since;
		const FJsonObject& I = **Ind;
		const FJsonObject& P = **Supply;
		if (!EnvNum(S, TEXT("fertiliser"), KodEnvYearMin, KodEnvYearMax, Out.FertiliserSince) || !EnvNum(S, TEXT("rotation"), KodEnvYearMin, KodEnvYearMax, Out.RotationSince)
			|| !EnvNum(S, TEXT("reservoir"), KodEnvYearMin, KodEnvYearMax, Out.ReservoirSince) || !EnvNum(S, TEXT("filters"), KodEnvYearMin, KodEnvYearMax, Out.FiltersSince)
			|| !EnvNum(I, TEXT("harvest"), 0, KodEnvBig, Out.Harvest) || !EnvNum(I, TEXT("forecast"), 0, KodEnvBig, Out.Forecast)
			|| !EnvNum(I, TEXT("forecast_low"), 0, KodEnvBig, Out.ForecastLow) || !EnvNum(I, TEXT("forecast_high"), 0, KodEnvBig, Out.ForecastHigh)
			|| !EnvNum(I, TEXT("moisture"), 0, 1000, Out.Moisture) || !EnvNum(I, TEXT("water"), 0, 1000, Out.WaterShare)
			|| !EnvNum(I, TEXT("drought_risk"), 0, 1000, Out.DroughtRisk) || !EnvNum(I, TEXT("emissions"), 0, KodEnvBig, Out.Emissions)
			|| !EnvNum(I, TEXT("air"), 0, 1000, Out.Air) || !EnvNum(I, TEXT("water_pollution"), 0, 1000, Out.WaterPollution)
			|| !EnvNum(I, TEXT("forest"), 0, KodEnvBig, Out.Forest) || !EnvNum(I, TEXT("forest_share"), 0, 1000, Out.ForestShare)
			|| !EnvNum(I, TEXT("protected"), 0, 1000, Out.Protected) || !EnvNum(I, TEXT("fertility"), 0, 1000, Out.Fertility)
			|| !EnvNum(I, TEXT("cropland"), 0, KodEnvBig, Out.Cropland) || !EnvNum(I, TEXT("deposits"), 0, MAX_int32, Out.ActiveDeposits)
			|| !EnvNum(I, TEXT("exhausted"), 0, MAX_int32, Out.ExhaustedDeposits)
			|| !EnvNum(P, TEXT("grain"), 0, KodEnvBig, Out.GrainSupply) || !EnvNum(P, TEXT("potatoes"), 0, KodEnvBig, Out.PotatoSupply))
		{
			return false;
		}
		return EnvObjects(R, TEXT("crop_kinds"), [&Out](const FJsonObject& C)
			{
				int32 Since = 0;
				if (!EnvNum(C, TEXT("since"), KodEnvYearMin, KodEnvYearMax, Since))
				{
					return false;
				}
				Out.CropSince.Add(Since);
				return true;
			})
			&& EnvObjects(R, TEXT("resource_kinds"), [&Out](const FJsonObject& C)
			{
				int32 Since = 0;
				if (!EnvNum(C, TEXT("since"), KodEnvYearMin, KodEnvYearMax, Since))
				{
					return false;
				}
				Out.ResourceSince.Add(Since);
				return true;
			})
			&& EnvObjects(R, TEXT("regions"), [&Out](const FJsonObject& C)
			{
				FKodEnvRegion X;
				if (!EnvParseRegion(C, X))
				{
					return false;
				}
				Out.Regions.Add(MoveTemp(X));
				return true;
			})
			&& EnvObjects(R, TEXT("deposits"), [&Out](const FJsonObject& C)
			{
				FKodEnvDeposit X;
				bool bLeft = false;
				if (!EnvNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !EnvNum(C, TEXT("region"), 1, MAX_uint32, X.Region) || !C.TryGetStringField(TEXT("name"), X.Name)
					|| !EnvNum(C, TEXT("kind"), 0, 4, X.Kind) || !EnvNum(C, TEXT("reserve"), 0, KodEnvBig, X.Reserve)
					|| !EnvNum(C, TEXT("initial"), 0, KodEnvBig, X.Initial) || !EnvNum(C, TEXT("extraction"), 0, KodEnvBig, X.Extraction)
					|| !EnvNum(C, TEXT("extracted"), 0, KodEnvBig, X.Extracted) || !EnvOpt(C, TEXT("years_left"), 0, KodEnvBig, bLeft, X.YearsLeft)
					|| !EnvOpt(C, TEXT("exhausted"), KodEnvYearMin, KodEnvYearMax, X.bExhausted, X.Exhausted))
				{
					return false;
				}
				if (!bLeft)
				{
					X.YearsLeft = -1;
				}
				Out.Deposits.Add(MoveTemp(X));
				return true;
			})
			&& EnvObjects(R, TEXT("disasters"), [&Out](const FJsonObject& C)
			{
				FKodEnvDisaster X;
				if (!EnvNum(C, TEXT("id"), 1, MAX_uint32, X.Id) || !EnvNum(C, TEXT("region"), 1, MAX_uint32, X.Region) || !EnvNum(C, TEXT("kind"), 0, 4, X.Kind)
					|| !EnvNum(C, TEXT("year"), KodEnvYearMin, KodEnvYearMax, X.Year) || !EnvNum(C, TEXT("loss"), 0, 1000, X.Loss) || !EnvBool(C, TEXT("manual"), X.bManual))
				{
					return false;
				}
				Out.Disasters.Add(X);
				return true;
			})
			&& EnvObjects(R, TEXT("history"), [&Out](const FJsonObject& C)
			{
				FKodEnvRecord X;
				if (!EnvNum(C, TEXT("year"), KodEnvYearMin, KodEnvYearMax, X.Year) || !EnvNum(C, TEXT("harvest"), 0, KodEnvBig, X.Harvest)
					|| !EnvNum(C, TEXT("potential"), 0, KodEnvBig, X.Potential) || !EnvNum(C, TEXT("weather"), 0, 1000, X.Weather)
					|| !EnvNum(C, TEXT("emissions"), 0, KodEnvBig, X.Emissions) || !EnvNum(C, TEXT("forest"), 0, KodEnvBig, X.Forest)
					|| !EnvNum(C, TEXT("water"), 0, 1000, X.Water) || !EnvNum(C, TEXT("fertility"), 0, 1000, X.Fertility)
					|| !EnvNum(C, TEXT("warming"), -10000, 10000, X.Warming) || !EnvNum(C, TEXT("disasters"), 0, MAX_int32, X.Disasters))
				{
					return false;
				}
				Out.History.Add(X);
				return true;
			})
			&& EnvObjects(R, TEXT("log"), [&Out](const FJsonObject& C)
			{
				int32 Year = 0;
				FString Text;
				if (!EnvNum(C, TEXT("year"), KodEnvYearMin, KodEnvYearMax, Year) || !C.TryGetStringField(TEXT("text"), Text))
				{
					return false;
				}
				Out.Log.Add(FString::Printf(TEXT("%d: %s"), Year, *Text));
				return true;
			});
	}

	FText EnvError(uint32 Code)
	{
		const FString Rust = FKodSimulationHandle::LastError();
		struct FMap { const TCHAR* Key; FText Text; };
		const FMap Known[] = {
			{TEXT("fertiliser not yet available"), LOCTEXT("EFertiliser", "Kunstdünger gibt es im Realismus erst ab 1913.")},
			{TEXT("crop rotation not yet available"), LOCTEXT("ERotation", "Geregelten Fruchtwechsel gibt es im Realismus erst ab 1730.")},
			{TEXT("emission filters not yet available"), LOCTEXT("EFilters", "Abgasfilter gibt es im Realismus erst ab 1960.")},
			{TEXT("reservoir not yet available"), LOCTEXT("EReservoir", "Talsperren gibt es im Realismus erst ab 1900.")},
			{TEXT("extraction not yet available"), LOCTEXT("EExtraction", "Dieser Rohstoff wird in dieser Epoche noch nicht gefördert.")},
			{TEXT("crop not yet available"), LOCTEXT("ECrop", "Diese Feldfrucht gibt es in dieser Epoche noch nicht.")},
			{TEXT("only in sandbox"), LOCTEXT("ESandbox", "Nur im Sandbox-Modus möglich.")},
			{TEXT("no free land"), LOCTEXT("ELand", "Dafür ist kein freies Land mehr da.")},
			{TEXT("unprotected forest"), LOCTEXT("EForest", "So viel ungeschützter Wald ist nicht mehr da. Schutzgebiete werden nie gerodet.")},
			{TEXT("deposit is exhausted"), LOCTEXT("EExhausted", "Die Lagerstätte ist erschöpft.")},
			{TEXT("unchanged"), LOCTEXT("EUnchanged", "Der Wert ist unverändert.")},
			{TEXT("name taken"), LOCTEXT("ETaken", "Der Name ist schon vergeben.")},
			{TEXT("text must"), LOCTEXT("EName", "Der Text muss 1 bis 120 Zeichen lang sein.")},
			{TEXT("too many"), LOCTEXT("ETooMany", "Die Höchstzahl ist erreicht.")},
		};
		for (const FMap& M : Known)
		{
			if (Rust.Contains(M.Key))
			{
				return M.Text;
			}
		}
		switch (Code)
		{
		case 2: return LOCTEXT("EUnknown", "Region oder Lagerstätte ist unbekannt.");
		case 3: return LOCTEXT("EInvalid", "Die Eingabe ist ungültig.");
		case 4: return LOCTEXT("EConflict", "Die Aktion widerspricht dem aktuellen Zustand.");
		default: return LOCTEXT("EFailed", "Die Umweltdaten konnten nicht aktualisiert werden.");
		}
	}

	const uint8* EnvBytes(const FTCHARToUTF8& Utf8)
	{
		return reinterpret_cast<const uint8*>(Utf8.Get());
	}

	uint16 EnvPermille(int32 Value)
	{
		return static_cast<uint16>(FMath::Clamp(Value, 0, 65535));
	}

	uint64 EnvAmount(int64 Value)
	{
		return static_cast<uint64>(FMath::Max<int64>(0, Value));
	}
}

FString FKodEnvironmentView::RegionName(uint32 Id) const
{
	const FKodEnvRegion* R = FindRegion(Id);
	return R ? R->Name : FString(TEXT("–"));
}

FKodEnvironmentRegistry::~FKodEnvironmentRegistry()
{
	if (Handle)
	{
		kod_environment_destroy(Handle);
	}
}

uint64 FKodEnvironmentRegistry::SeedOf(int32 Year)
{
	return static_cast<uint64>(static_cast<int64>(Year)) * 0x9E3779B97F4A7C15ull ^ 0x0E25ull;
}

bool FKodEnvironmentRegistry::Create(int32 Year)
{
	KodEnvironment* Fresh = nullptr;
	if (kod_environment_create_fixture(KOD_ABI_VERSION, Year, &Fresh) != KOD_STATUS_OK || !Fresh)
	{
		Message = EnvError(3);
		return false;
	}
	if (Handle)
	{
		kod_environment_destroy(Handle);
	}
	Handle = Fresh;
	bReseed = false;
	KnownYear = Year;
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

bool FKodEnvironmentRegistry::Finish(int32 Status, uint32 Code)
{
	if (Status != KOD_STATUS_OK || Code != 0)
	{
		Message = EnvError(Status != KOD_STATUS_OK ? 3 : Code);
		Changed.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Changed.Broadcast();
	return true;
}

FKodEnvironmentView FKodEnvironmentRegistry::View() const
{
	FKodEnvironmentView V;
	KodEnvironment* H = Handle;
	TArray<uint8> Bytes;
	if (!H || !EnvReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_environment_view_json(H, Buf, Cap, Len); }, Bytes))
	{
		V.Error = LOCTEXT("NoView", "Umwelt und Landwirtschaft sind nicht verfügbar.");
		return V;
	}
	if (!EnvParse(EnvUtf8(Bytes), V))
	{
		FKodEnvironmentView Broken;
		Broken.Error = LOCTEXT("BadView", "Die Umweltdaten sind unlesbar.");
		return Broken;
	}
	return V;
}

bool FKodEnvironmentRegistry::SetCrop(uint32 Region, uint8 Kind, int64 Area)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_crop(Handle, Region, Kind, EnvAmount(Area), &Code), Code);
}

bool FKodEnvironmentRegistry::SetIrrigation(uint32 Region, int32 Share)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_irrigation(Handle, Region, EnvPermille(Share), &Code), Code);
}

bool FKodEnvironmentRegistry::SetFertiliser(uint32 Region, int32 Level)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_fertiliser(Handle, Region, EnvPermille(Level), &Code), Code);
}

bool FKodEnvironmentRegistry::SetRotation(uint32 Region, bool bOn)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_rotation(Handle, Region, bOn ? 1 : 0, &Code), Code);
}

bool FKodEnvironmentRegistry::SetLogging(uint32 Region, int64 Hectares)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_logging(Handle, Region, EnvAmount(Hectares), &Code), Code);
}

bool FKodEnvironmentRegistry::SetPlanting(uint32 Region, int64 Hectares)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_planting(Handle, Region, EnvAmount(Hectares), &Code), Code);
}

bool FKodEnvironmentRegistry::SetProtected(uint32 Region, int32 Share)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_protected(Handle, Region, EnvPermille(Share), &Code), Code);
}

bool FKodEnvironmentRegistry::SetFilters(uint32 Region, bool bOn)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_filters(Handle, Region, bOn ? 1 : 0, &Code), Code);
}

bool FKodEnvironmentRegistry::BuildReservoir(uint32 Region, int64 Capacity)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_build_reservoir(Handle, Region, EnvAmount(Capacity), &Code), Code);
}

bool FKodEnvironmentRegistry::SetExtraction(uint32 Deposit, int64 Extraction)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_extraction(Handle, Deposit, EnvAmount(Extraction), &Code), Code);
}

uint32 FKodEnvironmentRegistry::TriggerDisaster(uint32 Region, uint8 Kind, int32 Loss, const FString& Reason)
{
	if (!Handle)
	{
		return 0;
	}
	const FTCHARToUTF8 Utf8(*Reason);
	uint32 Code = 0, Id = 0;
	const KodStatus Status = kod_environment_trigger_disaster(Handle, Region, Kind, EnvPermille(Loss), EnvBytes(Utf8), static_cast<size_t>(Utf8.Length()), &Code, &Id);
	return Finish(Status, Code) ? Id : 0;
}

bool FKodEnvironmentRegistry::SetMode(uint8 Mode)
{
	uint32 Code = 0;
	return Handle && Finish(kod_environment_set_mode(Handle, Mode, &Code), Code);
}

bool FKodEnvironmentRegistry::AdvanceYear(uint64 Seed)
{
	uint32 Code = 0;
	const bool bOk = Handle && Finish(kod_environment_advance_year(Handle, Seed, &Code), Code);
	KnownYear.Reset();
	return bOk;
}

int64 FKodEnvironmentRegistry::MonthlySupply(uint8 Good) const
{
	uint64 Out = 0;
	return Handle && kod_environment_monthly_supply(Handle, Good, &Out) == KOD_STATUS_OK ? static_cast<int64>(Out) : 0;
}

int64 FKodEnvironmentRegistry::SupplyMarket(FKodMarketRegistry& Markets, uint32 Market) const
{
	const int64 GrainTons = MonthlySupply(EGood::Grain);
	const int64 PotatoTons = MonthlySupply(EGood::Potatoes);
	if (GrainTons <= 0 || !Markets.Supply(Market, MarketGrain, static_cast<uint64>(GrainTons), KodMkt::Production))
	{
		return 0;
	}
	if (PotatoTons > 0)
	{
		Markets.Supply(Market, MarketPotatoes, static_cast<uint64>(PotatoTons), KodMkt::Production);
	}
	return GrainTons;
}

bool FKodEnvironmentRegistry::SyncToYear(int32 Year)
{
	if (!Handle || bReseed)
	{
		return Create(Year);
	}
	const int32 Current = KnownYear.IsSet() ? KnownYear.GetValue() : View().Year;
	if (Year == Current)
	{
		return true;
	}
	if (Year < Current)
	{
		// An earlier year belongs to another game: start the example state again.
		return Create(Year);
	}
	uint32 Code = 0;
	KodStatus Status = KOD_STATUS_OK;
	if (Year - Current > KodEnvMaxSteps)
	{
		Status = kod_environment_sync_year(Handle, Year, &Code);
	}
	else
	{
		for (int32 Y = Current + 1; Y <= Year && Status == KOD_STATUS_OK && Code == 0; ++Y)
		{
			// Seed from the year: the same game year always brings the same weather.
			Status = kod_environment_advance_year(Handle, SeedOf(Y), &Code);
		}
	}
	const bool bOk = Finish(Status, Code);
	if (bOk)
	{
		KnownYear = Year;
	}
	else
	{
		KnownYear.Reset();
	}
	return bOk;
}

bool FKodEnvironmentRegistry::SaveState(TArray<uint8>& Out) const
{
	KodEnvironment* H = Handle;
	return H && EnvReadBytes([H](uint8* Buf, size_t Cap, size_t* Len) { return kod_environment_save(H, Buf, Cap, Len); }, Out);
}

TFunction<void()> FKodEnvironmentRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	if (!Bytes)
	{
		// Saves from before F-25 carry no environment: the example starts in the loaded year.
		return [this]()
		{
			bReseed = true;
			Message = FText::GetEmpty();
			Changed.Broadcast();
		};
	}
	KodEnvironment* Loaded = nullptr;
	if (kod_environment_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded) != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: environment rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	const TSharedRef<KodEnvironment*> Hold = MakeShareable(new KodEnvironment*(Loaded), [](KodEnvironment** P) { if (*P) { kod_environment_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_environment_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		bReseed = false;
		KnownYear.Reset();
		Message = FText::GetEmpty();
		Changed.Broadcast();
	};
}

FText FKodEnvironmentRegistry::ClimateName(uint8 Climate)
{
	switch (Climate)
	{
	case Oceanic: return LOCTEXT("COceanic", "Seeklima");
	case Continental: return LOCTEXT("CContinental", "Kontinentalklima");
	case Mediterranean: return LOCTEXT("CMediterranean", "Mittelmeerklima");
	case Alpine: return LOCTEXT("CAlpine", "Gebirgsklima");
	case Arid: return LOCTEXT("CArid", "Trockenklima");
	default: return LOCTEXT("CUnknown", "Klima");
	}
}

FText FKodEnvironmentRegistry::CropName(uint8 Kind)
{
	switch (Kind)
	{
	case Wheat: return LOCTEXT("KWheat", "Weizen");
	case Rye: return LOCTEXT("KRye", "Roggen");
	case Barley: return LOCTEXT("KBarley", "Gerste");
	case Potato: return LOCTEXT("KPotato", "Kartoffeln");
	case Maize: return LOCTEXT("KMaize", "Mais");
	case SugarBeet: return LOCTEXT("KSugarBeet", "Zuckerrüben");
	default: return LOCTEXT("KUnknown", "Feldfrucht");
	}
}

FText FKodEnvironmentRegistry::ResourceName(uint8 Kind)
{
	switch (Kind)
	{
	case Coal: return LOCTEXT("RCoal", "Kohle");
	case IronOre: return LOCTEXT("RIron", "Eisenerz");
	case Copper: return LOCTEXT("RCopper", "Kupfer");
	case Oil: return LOCTEXT("ROil", "Erdöl");
	case Gas: return LOCTEXT("RGas", "Erdgas");
	default: return LOCTEXT("RUnknown", "Rohstoff");
	}
}

FText FKodEnvironmentRegistry::DisasterName(uint8 Kind)
{
	switch (Kind)
	{
	case Drought: return LOCTEXT("DDrought", "Dürre");
	case Flood: return LOCTEXT("DFlood", "Hochwasser");
	case Storm: return LOCTEXT("DStorm", "Sturm");
	case Wildfire: return LOCTEXT("DFire", "Waldbrand");
	case Pest: return LOCTEXT("DPest", "Schädlinge");
	default: return LOCTEXT("DUnknown", "Katastrophe");
	}
}

FText FKodEnvironmentRegistry::RiskName(int32 Risk)
{
	if (Risk < 150)
	{
		return LOCTEXT("RiskLow", "Niedrig");
	}
	return Risk < 350 ? LOCTEXT("RiskMid", "Mittel") : LOCTEXT("RiskHigh", "Hoch");
}

#undef LOCTEXT_NAMESPACE
