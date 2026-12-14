#include "KodAtlasViewSubsystem.h"

#include "Engine/GameViewportClient.h"
#include "Engine/LocalPlayer.h"
#include "Engine/Texture2D.h"
#include "Engine/World.h"
#include "GameFramework/PlayerController.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodAtlas.h"
#include "KodAtlasStartupChecks.h"
#include "KodAtlasViewModel.h"
#include "KodGeoEditor.h"
#include "KodConstitutionRegistry.h"
#include "KodAdministrationRegistry.h"
#include "KodLegislationRegistry.h"
#include "KodBudgetRegistry.h"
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
#include "HAL/FileManager.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "KodPersonRegistry.h"
#include "KodPolityRegistry.h"
#include "KodSymbolRegistry.h"
#include "KodMapTexture.h"
#include "KodScreenshot.h"
#include "Misc/CommandLine.h"
#include "Misc/FileHelper.h"
#include "Misc/Parse.h"
#include "Misc/Paths.h"
#include "Misc/OutputDeviceRedirector.h"
#include "SKodAtlasPanel.h"
#include "TimerManager.h"

#include <cstdlib>

namespace
{
	void FinishAtlasPackageCheck(uint8 ExitCode)
	{
		if (ExitCode != 0)
		{
			if (GLog)
			{
				GLog->Flush();
			}
			// UE 5.8 on macOS inherits the generic exit status implementation,
			// which discards the requested code.
			std::_Exit(ExitCode);
		}
		FPlatformMisc::RequestExit(false);
	}

	bool PackageStep(const TCHAR* Check, const FString& Step, bool bPassed, const FText& Error = FText::GetEmpty())
	{
		if (!bPassed)
		{
			UE_LOG(LogKodSimulation, Warning, TEXT("%s: %s failed%s%s"), Check, *Step,
				Error.IsEmpty() ? TEXT("") : TEXT(": "), *Error.ToString());
		}
		return bPassed;
	}

	class FAtlasPackageChecks
	{
	public:
		FAtlasPackageChecks()
		{
			const TCHAR* Names[] = {
				TEXT("KodSymbolCheck"), TEXT("KodPersonCheck"), TEXT("KodConstitutionCheck"),
				TEXT("KodAdministrationCheck"), TEXT("KodLegislationCheck"), TEXT("KodBudgetCheck"),
				TEXT("KodPopulationCheck"), TEXT("KodMarketCheck"), TEXT("KodSettlementCheck"),
				TEXT("KodFirmCheck"), TEXT("KodCurrencyCheck"), TEXT("KodNetworkCheck"),
				TEXT("KodDiplomacyCheck"), TEXT("KodAiCheck"), TEXT("KodGameCheck"), TEXT("KodDynastyCheck"), TEXT("KodElectionsCheck"), TEXT("KodJusticeCheck"), TEXT("KodCultureCheck"),
				TEXT("KodWelfareCheck"), TEXT("KodOpinionCheck"), TEXT("KodEnvironmentCheck"), TEXT("KodResearchCheck"), TEXT("KodTreatyCheck")
			};
			for (const TCHAR* Name : Names)
			{
				if (FParse::Param(FCommandLine::Get(), Name))
				{
					Results.Add(Name, false);
				}
			}
		}

		bool IsRequested(const TCHAR* Name) const { return Results.Contains(Name); }
		void Record(const TCHAR* Name, bool bPassed) { Results.FindChecked(Name) = bPassed; }

		uint8 ExitCode() const
		{
			uint8 Code = 0;
			for (const auto& Result : Results)
			{
				if (!Result.Value)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("%s: package check failed or could not run"), *Result.Key);
					Code = 1;
				}
			}
			return Code;
		}

	private:
		TMap<FString, bool> Results;
	};
}

bool KodAtlasStartupChecks::SeedSymbols(FKodPolityRegistry& Polities, FKodSymbolRegistry& Symbols)
{
	if (!Polities.Found(TEXT("Prüfstaat"), 1, 0xC8102E, {}))
	{
		return false;
	}
	const uint32 State = Polities.GetActive();
	const bool bFlag = Symbols.SetText(State, 0, TEXT("aspect 3 2\nstripes h #c8102e,#ffffff,#c8102e\nstar #ffd700 500 500 180\n"));
	const bool bArms = Symbols.SetText(State, 1, TEXT("aspect 5 6\nshield swiss\nfield #c8102e\ncross #ffffff 200 500\n"));
	Polities.SetTab(EKodPolityTab::Identity);
	return bFlag && bArms;
}

bool KodAtlasStartupChecks::SeedConstitution(FKodConstitutionRegistry& Constitutions, uint32 State)
{
	uint32 Amendment = 0;
	if (!Constitutions.Establish(State, 4)
		|| !Constitutions.Propose(State, KodOrgan::Legislature,
			FKodConstChange::AddArticle(TEXT("Neutralität"), TEXT("Der Staat tritt keinem militärischen Bündnis bei.")), &Amendment))
	{
		return false;
	}

	const FKodConstitutionInfo* Constitution = Constitutions.Find(State);
	const FKodAmendmentInfo* Proposal = Constitution ? Constitution->Amendments.FindByPredicate(
		[Amendment](const FKodAmendmentInfo& Info) { return Info.Id == Amendment; }) : nullptr;
	if (!Proposal)
	{
		return false;
	}
	const FKodProcedure& Procedure = Proposal->Procedure;
	const int32 Legislature = (Procedure.Kind == 1 || Procedure.Kind == 3) ? 72 : -1;
	const int32 Referendum = (Procedure.Kind == 2 || Procedure.Kind == 3) ? 58 : -1;
	return Constitutions.Decide(Amendment, Legislature, Referendum);
}

bool KodAtlasStartupChecks::SeedLegislation(FKodLegislationRegistry& Legislation, const FKodConstitutionRegistry* Constitution, uint32 State)
{
	const int32 Year = Legislation.GetYear();
	auto Clause = [](uint8 Parameter, int64 Value, uint8 Addressee, uint8 Enforcement)
	{
		FKodLawClauseInfo Info;
		Info.Parameter = Parameter;
		Info.Value = Value;
		Info.Addressee = Addressee;
		Info.Enforcement = Enforcement;
		return Info;
	};
	const TArray<FKodLawClauseInfo> Clauses = {
		Clause(KodLawParam::IncomeTax, 25, 5, 80),
		Clause(KodLawParam::MinimumWage, 8, 2, 60),
		Clause(KodLawParam::Schooling, 8, 3, 70),
		Clause(KodLawParam::Conscription, 6, 4, 90),
	};
	const FString Title = TEXT("Arbeits- und Steuergesetz");
	uint32 Law = 0;
	if (!Legislation.Draft(State, Title, Clauses, {}, Year, 7, 1, &Law))
	{
		if (!Legislation.SetSandbox(true, TEXT("Startprüfung -KodLegislationCheck: Klauseln vor ihrer Epoche"))
			|| !Legislation.Draft(State, Title, Clauses, {}, Year, 7, 1, &Law))
		{
			return false;
		}
	}

	if (!Legislation.Introduce(Constitution, Law, KodOrgan::Legislature)
		|| !Legislation.Vote(Law, 120, 80, 5))
	{
		return false;
	}

	return Legislation.Draft(State, TEXT("Schulgesetz-Novelle"), {Clause(KodLawParam::Schooling, 9, 3, 70)}, {Law}, Year + 1, 9, 1);
}

void UKodAtlasViewSubsystem::PlayerControllerChanged(APlayerController* NewPlayerController)
{
	Super::PlayerControllerChanged(NewPlayerController);
	if (NewPlayerController && !Screen.IsValid() && FParse::Param(FCommandLine::Get(), TEXT("KodAtlasView")))
	{
		int32 Year = 476;
		FParse::Value(FCommandLine::Get(), TEXT("KodAtlasYear="), Year);
		Show(NewPlayerController, Year);
	}
}

bool UKodAtlasViewSubsystem::Show(APlayerController* PC, int32 Year, uint32 HighlightPolity)
{
	FAtlasPackageChecks Checks;
	// These fixtures exercise modern portfolios and taxes in realism mode.
	if (Checks.IsRequested(TEXT("KodAdministrationCheck")) || Checks.IsRequested(TEXT("KodBudgetCheck")))
	{
		UE_LOG(LogKodSimulation, Display, TEXT("Atlas package checks: running the administration and budget fixtures in 1936 (requested year %d)"), Year);
		Year = 1936;
	}
	auto FinishChecks = [this, PC, &Checks]()
	{
		const uint8 ExitCode = Checks.ExitCode();
		FString ShotPath;
		if (PC && PC->GetWorld() && FParse::Value(FCommandLine::Get(), TEXT("KodAtlasScreenshot="), ShotPath))
		{
			FTimerHandle Shot;
			TWeakObjectPtr<UKodAtlasViewSubsystem> WeakThis(this);
			PC->GetWorld()->GetTimerManager().SetTimer(Shot, [WeakThis, ShotPath, ExitCode]()
			{
				const bool bSaved = WeakThis.IsValid() && KodCaptureWindow(WeakThis->GetLocalPlayer(), ShotPath);
				FinishAtlasPackageCheck(bSaved ? ExitCode : 1);
			}, 3.f, false);
		}
		else if (ExitCode != 0)
		{
			FinishAtlasPackageCheck(ExitCode);
		}
	};
	UGameViewportClient* Viewport = GetLocalPlayer() ? GetLocalPlayer()->ViewportClient : nullptr;
	if (Viewport == nullptr || PC == nullptr)
	{
		FinishChecks();
		return false;
	}
	FKodAtlas Atlas;
	if (Atlas.LoadFile(FKodAtlas::DefaultPath()) != EKodStatus::Ok)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("Atlas view: atlas could not be loaded from %s"), *FKodAtlas::DefaultPath());
		FinishChecks();
		return false;
	}
	// The host supplies the current calendar year; the simulation never reads the clock.
	ViewModel = MakeShared<FKodAtlasViewModel>(FDateTime::Now().GetYear());
	if (!ViewModel->Initialize(MoveTemp(Atlas), Year))
	{
		FinishChecks();
		return false;
	}
	TArray<uint8> TerrainBytes;
	const FString TerrainPath = FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Atlas"), TEXT("gebco_2026_terrain_4096x2048_i16le.raw"));
	if (FFileHelper::LoadFileToArray(TerrainBytes, *TerrainPath))
	{
		if (!ViewModel->SetTerrainRaster(TerrainBytes, 4096, 2048))
		{
			UE_LOG(LogKodSimulation, Error, TEXT("Atlas view: invalid GEBCO terrain raster at %s"), *TerrainPath);
		}
	}
	else
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Atlas view: GEBCO terrain raster missing at %s"), *TerrainPath);
	}
	TArray<uint8> ClimateBytes;
	const FString ClimatePath = FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Atlas"), TEXT("koppen_geiger_1991_2020_3600x1800_u8.raw"));
	if (FFileHelper::LoadFileToArray(ClimateBytes, *ClimatePath))
	{
		if (!ViewModel->SetClimateRaster(ClimateBytes, 3600, 1800))
		{
			UE_LOG(LogKodSimulation, Error, TEXT("Atlas view: invalid Köppen-Geiger climate raster at %s"), *ClimatePath);
		}
	}
	else
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Atlas view: Köppen-Geiger climate raster missing at %s"), *ClimatePath);
	}
	// Present-day country layer (Natural Earth Admin 0) with Maddison series; optional.
	TArray<uint8> CountryBytes;
	FString CountriesJson;
	const FString CountryDir = FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Atlas"));
	if (FFileHelper::LoadFileToArray(CountryBytes, *FPaths::Combine(CountryDir, TEXT("ne_admin0_3600x1800_u8.raw")))
		&& FFileHelper::LoadFileToString(CountriesJson, *FPaths::Combine(CountryDir, TEXT("countries.json"))))
	{
		if (!ViewModel->SetCountryLayer(CountryBytes, 3600, 1800, CountriesJson))
		{
			UE_LOG(LogKodSimulation, Error, TEXT("Atlas view: invalid country layer in %s"), *CountryDir);
		}
	}
	else
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Atlas view: country layer missing in %s"), *CountryDir);
	}
	// F-04 province editor on a 1° grid from the basemap land mask (-KodGeoSandbox: sandbox rights).
	bool bSymbolCheckReady = false;
	{
		constexpr int32 GeoCols = 360, GeoRows = 180;
		TArray<uint8> GeoLand;
		GeoLand.SetNumZeroed(GeoCols * GeoRows);
		for (int32 Row = 0; Row < GeoRows; ++Row)
		{
			for (int32 Col = 0; Col < GeoCols; ++Col)
			{
				GeoLand[Row * GeoCols + Col] = ViewModel->IsLandAtUV(FVector2D((Col + 0.5) / GeoCols, (Row + 0.5) / GeoRows)) ? 1 : 0;
			}
		}
		TSharedPtr<FKodGeoEditor> Geo = MakeShared<FKodGeoEditor>();
		if (Geo->CreateFromLand(GeoCols, GeoRows, GeoLand, FParse::Param(FCommandLine::Get(), TEXT("KodGeoSandbox"))))
		{
			ViewModel->SetGeoEditor(Geo);
			TSharedPtr<FKodPolityRegistry> Polities = MakeShared<FKodPolityRegistry>();
			if (Polities->Create())
			{
				ViewModel->SetPolityRegistry(Polities);
				TSharedPtr<FKodSymbolRegistry> Symbols = MakeShared<FKodSymbolRegistry>();
				if (Symbols->Create())
				{
					ViewModel->SetSymbolRegistry(Symbols);
					// Packaged-game check of F-05/F-06: -KodSymbolCheck founds an exile polity with
					// a sample flag and coat of arms (synthetic, own work) so screenshots show the editor.
					if (Checks.IsRequested(TEXT("KodSymbolCheck")))
					{
						bSymbolCheckReady = KodAtlasStartupChecks::SeedSymbols(*Polities, *Symbols);
						Checks.Record(TEXT("KodSymbolCheck"), bSymbolCheckReady);
					}
				}
				TSharedPtr<FKodPersonRegistry> Persons = MakeShared<FKodPersonRegistry>();
				if (Persons->Create())
				{
					ViewModel->SetPersonRegistry(Persons);
					// Packaged-game check of F-08: -KodPersonCheck founds an exile polity (if none) and
					// fills its offices with generated fictional persons, so screenshots show the editor.
					if (Checks.IsRequested(TEXT("KodPersonCheck")))
					{
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
						}
						const uint32 State = Polities->GetActive();
						const int32 CheckYear = ViewModel->GetYear();
						bPassed &= Persons->Generate(1936, State, CheckYear, 6);
						bPassed &= Persons->CreateOffice(State, 0, TEXT("Staatsoberhaupt"), 1);
						bPassed &= Persons->CreateOffice(State, 1, TEXT("Minister"), 5);
						const TArray<FKodPersonInfo> Generated = Persons->GetPersons();
						for (int32 i = 0; i < 3 && i < Generated.Num(); ++i)
						{
							bPassed &= Persons->Appoint(Persons->OfficeOf(State, i == 0 ? 0 : 1), Generated[i].Id, CheckYear);
						}
						bPassed &= Generated.Num() == 6;
						if (Generated.Num() > 0)
						{
							Persons->SetActive(Generated[0].Id);
						}
						Checks.Record(TEXT("KodPersonCheck"), bPassed);
					}
				}
				TSharedPtr<FKodConstitutionRegistry> Constitutions = MakeShared<FKodConstitutionRegistry>();
				if (Constitutions->Create())
				{
					ViewModel->SetConstitutionRegistry(Constitutions);
					// Packaged-game check of F-07: -KodConstitutionCheck founds an exile polity (if none),
					// gives it the federal template and adopts one article by its own procedure.
					if (Checks.IsRequested(TEXT("KodConstitutionCheck")))
					{
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
						}
						bPassed &= KodAtlasStartupChecks::SeedConstitution(*Constitutions, Polities->GetActive());
						Checks.Record(TEXT("KodConstitutionCheck"), bPassed);
					}
				}
				TSharedPtr<FKodAdministrationRegistry> Administration = MakeShared<FKodAdministrationRegistry>();
				if (Administration->Create())
				{
					ViewModel->SetAdministrationRegistry(Administration);
					// Packaged-game check of F-12: -KodAdministrationCheck founds an exile polity (if none),
					// establishes its civil service, staffs three ministries, appoints a minister and
					// books the budget of the year.
					if (Checks.IsRequested(TEXT("KodAdministrationCheck")))
					{
						constexpr const TCHAR* Check = TEXT("KodAdministrationCheck");
						auto Step = [Check](const FString& Name, const auto& Registry, bool bPassed)
						{
							return PackageStep(Check, Name, bPassed, Registry.GetMessage());
						};
						bool bPassed = Polities->Find(Polities->GetActive())
							|| Step(TEXT("Found polity"), *Polities, Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {}));
						const uint32 State = Polities->GetActive();
						constexpr int64 Salary = 2000;
						if (bPassed)
						{
							bPassed = Step(TEXT("Establish"), *Administration, Administration->Establish(State, 142000000, Salary, 10, 2, 40));
						}
						if (bPassed)
						{
							struct FSeed { uint8 Portfolio; uint32 Needed; uint32 Staff; };
							const FSeed Seeds[] = {{KodPortfolio::Interior, 20000, 18400}, {KodPortfolio::Finance, 4000, 3600}, {KodPortfolio::Education, 25000, 24100}};
							for (const FSeed& Seed : Seeds)
							{
								const FString Name = FKodAdministrationRegistry::DefaultMinistryName(Seed.Portfolio);
								uint32 Ministry = 0;
								const bool bFounded = Step(TEXT("FoundMinistry ") + Name, *Administration,
									Administration->FoundMinistry(State, Seed.Portfolio, Name, Seed.Needed, &Ministry));
								bPassed &= bFounded;
								if (!bFounded)
								{
									continue;
								}
								const FKodServiceInfo* Service = Administration->Find(State);
								const FKodMinistryInfo* M = Service ? Service->Ministry(Ministry) : nullptr;
								if (!PackageStep(Check, TEXT("Read ministry and central agency ") + Name, M && !M->Agencies.IsEmpty()))
								{
									bPassed = false;
									continue;
								}
								bPassed &= Step(TEXT("SetStaff ") + Name, *Administration, Administration->SetStaff(M->Agencies[0].Id, Seed.Staff));
								int64 Staff = Seed.Staff;
								if (Seed.Portfolio == KodPortfolio::Finance)
								{
									uint32 Tax = 0;
									const bool bAgency = Step(TEXT("FoundAgency Steuerverwaltung"), *Administration,
										Administration->FoundAgency(Ministry, TEXT("Steuerverwaltung"), 1, 6000, &Tax));
									bPassed &= bAgency;
									if (bAgency)
									{
										bPassed &= Step(TEXT("SetStaff Steuerverwaltung"), *Administration, Administration->SetStaff(Tax, 6000));
										Staff += 6000;
									}
								}
								bPassed &= Step(TEXT("SetBudget ") + Name, *Administration, Administration->SetBudget(Ministry, Staff * Salary));
							}
							const FKodServiceInfo* Service = Administration->Find(State);
							const FKodMinistryInfo* Finance = Service ? Service->ByPortfolio(KodPortfolio::Finance) : nullptr;
							if (PackageStep(Check, TEXT("Find finance ministry and person registry"), Finance && Persons->GetHandle()))
							{
								const auto Eligible = [State, Year](const FKodPersonInfo& P)
								{
									return P.Origin == State && P.Birth <= Year && (P.IsAlive() || Year < P.Death);
								};
								const FKodPersonInfo* Minister = Persons->GetPersons().FindByPredicate(Eligible);
								if (!Minister)
								{
									bPassed &= Step(TEXT("Generate minister"), *Persons, Persons->Generate(1936, State, Year, 1));
									Minister = Persons->GetPersons().FindByPredicate(Eligible);
								}
								bPassed &= PackageStep(Check, TEXT("Find minister"), Minister != nullptr);
								if (Minister)
								{
									bPassed &= Step(TEXT("AppointMinister"), *Administration, Administration->AppointMinister(Persons.Get(), Finance->Id, Minister->Id));
								}
							}
							else
							{
								bPassed = false;
							}
							bPassed &= Step(TEXT("Settle"), *Administration, Administration->Settle(State));
						}
						Checks.Record(Check, bPassed);
					}
				}
				else if (Checks.IsRequested(TEXT("KodAdministrationCheck")))
				{
					Checks.Record(TEXT("KodAdministrationCheck"), PackageStep(TEXT("KodAdministrationCheck"),
						TEXT("Create registry"), false, FText::FromString(FKodSimulationHandle::LastError())));
				}
				TSharedPtr<FKodLegislationRegistry> Legislation = MakeShared<FKodLegislationRegistry>();
				if (Legislation->Create())
				{
					ViewModel->SetLegislationRegistry(Legislation);
					// Packaged-game check of F-10: -KodLegislationCheck founds an exile polity (if none) with a
					// federal constitution and a civil service, seeds a law effective 1 July and a second draft.
					if (Checks.IsRequested(TEXT("KodLegislationCheck")))
					{
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
						}
						const uint32 State = Polities->GetActive();
						FKodConstitutionRegistry* Con = ViewModel->GetConstitutionRegistry();
						if (Con && !Con->Find(State))
						{
							bPassed &= Con->Establish(State, 4);
						}
						FKodAdministrationRegistry* Adm = ViewModel->GetAdministrationRegistry();
						const bool bNeedsAdministration = Adm && !Adm->Find(State);
						const bool bEstablished = bNeedsAdministration && Adm->Establish(State, 142000000, 1000, 10, 2, 40);
						bPassed &= !bNeedsAdministration || bEstablished;
						if (bEstablished)
						{
							uint32 Ministry = 0;
							const bool bFounded = Adm->FoundMinistry(State, KodPortfolio::Interior, FKodAdministrationRegistry::DefaultMinistryName(KodPortfolio::Interior), 20000, &Ministry);
							bPassed &= bFounded;
							if (bFounded)
							{
								bPassed &= Adm->SetStaff(Adm->Find(State)->Ministry(Ministry)->Agencies[0].Id, 18400);
								bPassed &= Adm->SetBudget(Ministry, 18400 * 1000);
							}
						}
						bPassed &= KodAtlasStartupChecks::SeedLegislation(*Legislation, Con, State);
						Checks.Record(TEXT("KodLegislationCheck"), bPassed);
					}
				}
				TSharedPtr<FKodBudgetRegistry> Budget = MakeShared<FKodBudgetRegistry>();
				if (Budget->Create())
				{
					ViewModel->SetBudgetRegistry(Budget);
					// Packaged-game check of F-15: -KodBudgetCheck founds an exile polity (if none), opens a
					// treasury with 140 Mio., sets progressive income tax and customs with their bases, releases
					// a financed budget, issues a ten-year bond, collects the taxes and spends the lines.
					if (Checks.IsRequested(TEXT("KodBudgetCheck")))
					{
						constexpr const TCHAR* Check = TEXT("KodBudgetCheck");
						auto Step = [Check, &Budget](const FString& Name, bool bOk)
						{
							return PackageStep(Check, Name, bOk, Budget->GetMessage());
						};
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							const bool bFounded = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
							bPassed = PackageStep(Check, TEXT("Found polity"), bFounded, Polities->GetMessage());
						}
						const uint32 State = Polities->GetActive();
						bPassed &= Step(TEXT("OpenTreasury"), Budget->OpenTreasury(State, 140000000));
						bPassed &= Step(TEXT("SetTaxBrackets Income"), Budget->SetTaxBrackets(State, KodTax::Income, {TPair<int64, int32>(0, 0), TPair<int64, int32>(200000000, 1500), TPair<int64, int32>(1000000000, 3000)}));
						bPassed &= Step(TEXT("SetTaxRate Customs"), Budget->SetTaxRate(State, KodTax::Customs, 800));
						bPassed &= Step(TEXT("SetTaxBase Income"), Budget->SetTaxBase(State, KodTax::Income, 2400000000));
						bPassed &= Step(TEXT("SetTaxBase Customs"), Budget->SetTaxBase(State, KodTax::Customs, 1500000000));
						const int64 Lines[KodSpend::Count] = {180000000, 240000000, 90000000, 40000000, 120000000, 60000000, 20000000};
						bPassed &= Step(TEXT("PlanBudget"), Budget->PlanBudget(State, Lines, 600000000, 200000000));
						bPassed &= Step(TEXT("ReleaseBudget"), Budget->ReleaseBudget(State));
						bPassed &= Step(TEXT("IssueBond"), Budget->IssueBond(State, 150000000, 450, 10));
						bPassed &= Step(TEXT("CollectTaxes"), Budget->CollectTaxes(State, nullptr));
						const FString Memo = TEXT("Haushaltsvollzug");
						for (uint8 C = 1; C < KodSpend::Count; ++C)
						{
							bPassed &= Step(FString::Printf(TEXT("Spend category %u"), static_cast<uint32>(C)), Budget->Spend(State, C, Lines[C] * 9 / 10, Memo));
						}
						if (FKodAdministrationRegistry* Adm = ViewModel->GetAdministrationRegistry())
						{
							if (Adm->Find(State))
							{
								bPassed &= Step(TEXT("FundAdministration"), Budget->FundAdministration(State, *Adm, Lines[KodSpend::Administration] / 2));
							}
						}
						Checks.Record(Check, bPassed);
					}
				}
				else if (Checks.IsRequested(TEXT("KodBudgetCheck")))
				{
					Checks.Record(TEXT("KodBudgetCheck"), PackageStep(TEXT("KodBudgetCheck"),
						TEXT("Create registry"), false, FText::FromString(FKodSimulationHandle::LastError())));
				}
				TSharedPtr<FKodPopulationRegistry> Population = MakeShared<FKodPopulationRegistry>();
				if (Population->Create())
				{
					ViewModel->SetPopulationRegistry(Population);
					// Packaged-game check of F-19: -KodPopulationCheck founds an exile polity (if none), registers its
					// provinces or two check regions with model cohorts (marked estimated), moves people internally and
					// from abroad, closes one year and, with a treasury, sets the income tax base (F-15).
					if (Checks.IsRequested(TEXT("KodPopulationCheck")))
					{
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
						}
						const uint32 State = Polities->GetActive();
						TArray<FKodPopRegionSeed> Seeds = ViewModel->PopulationSeeds(State);
						Seeds.RemoveAll([](const FKodPopRegionSeed& S) { return S.Population == 0; });
						if (Seeds.Num() < 2)
						{
							// Check data, not historical figures.
							Seeds = {FKodPopRegionSeed{900001, TEXT("Prüfregion Hauptstadt"), 1800000}, FKodPopRegionSeed{900002, TEXT("Prüfregion Land"), 4960000}};
						}
						bPassed &= Population->RegisterFromMap(State, Seeds, Year) == Seeds.Num() && Population->GetMessage().IsEmpty();
						bPassed &= Population->Migrate(Seeds[1].Id, Seeds[0].Id, 20000);
						bPassed &= Population->Migrate(KodPop::Abroad, Seeds[0].Id, 8000);
						bPassed &= Population->AdvanceYear();
						if (FKodBudgetRegistry* Bud = ViewModel->GetBudgetRegistry())
						{
							if (Bud->View(State).bOpen)
							{
								bPassed &= Population->SyncBudget(State, *Bud);
							}
						}
						Checks.Record(TEXT("KodPopulationCheck"), bPassed);
					}
				}
				TSharedPtr<FKodMarketRegistry> Markets = MakeShared<FKodMarketRegistry>();
				if (Markets->Create())
				{
					ViewModel->SetMarketRegistry(Markets);
					// Packaged-game check of F-16: -KodMarketCheck founds an exile polity (if none), opens markets on
					// its population regions or provinces (else two check markets), seeds stocks and production,
					// takes household demand from the population (F-19, with -KodPopulationCheck), ships grain,
					// and settles three months with a grain supply shock in the second (check data, not history).
					if (Checks.IsRequested(TEXT("KodMarketCheck")))
					{
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
						}
						const uint32 State = Polities->GetActive();
						TArray<FKodMarketSeed> Seeds = ViewModel->MarketSeeds(State);
						if (Seeds.Num() < 2)
						{
							Seeds = {FKodMarketSeed{900001, TEXT("Prüfmarkt Hauptstadt")}, FKodMarketSeed{900002, TEXT("Prüfmarkt Land")}};
						}
						bPassed &= Markets->OpenMarkets(State, Seeds, Year) == Seeds.Num() && Markets->GetMessage().IsEmpty();
						const uint32 A = Seeds[0].Id, B = Seeds[1].Id;
						const uint64 Stock[][3] = {{A, 1, 30000}, {A, 3, 12000}, {A, 2, 3000}, {A, 4, 2000}, {A, 6, 20000}, {B, 1, 60000}, {B, 5, 15000}};
						for (const auto& S : Stock)
						{
							bPassed &= Markets->Seed(static_cast<uint32>(S[0]), static_cast<uint32>(S[1]), S[2]);
						}
						bPassed &= Markets->Ship(B, A, 1, 20000);
						for (int32 Month = 0; Month < 3; ++Month)
						{
							const uint64 Grain = Month == 1 ? 5000 : 40000;
							bPassed &= Markets->Supply(B, 1, Grain, KodMkt::Production);
							bPassed &= Markets->Supply(A, 3, 9000, KodMkt::Production);
							bPassed &= Markets->Supply(A, 2, 1500, KodMkt::Production);
							bPassed &= Markets->Supply(A, 4, 400, KodMkt::Import);
							// Household demand from the population (F-19); without population data fixed check demand.
							const int32 Orders = Population.IsValid() ? Markets->SyncPopulation(State, *Population) : 0;
							bPassed &= !Population.IsValid() || Markets->GetMessage().IsEmpty();
							if (Orders == 0)
							{
								bPassed &= Markets->Demand(A, 1, 60000, KodMkt::Households);
								bPassed &= Markets->Demand(B, 1, 15000, KodMkt::Households);
								bPassed &= Markets->Demand(A, 3, 8000, KodMkt::Households);
							}
							bPassed &= Markets->Demand(A, 2, 1800, KodMkt::Industry);
							bPassed &= Markets->Demand(A, 3, 4000, KodMkt::Industry);
							bPassed &= Markets->Demand(A, 4, 300, KodMkt::Households);
							bPassed &= Markets->ClearPeriod();
						}
						Checks.Record(TEXT("KodMarketCheck"), bPassed);
					}
				}
				TSharedPtr<FKodSettlementRegistry> Settlements = MakeShared<FKodSettlementRegistry>();
				if (Settlements->Create())
				{
					ViewModel->SetSettlementRegistry(Settlements);
					// Packaged-game check of F-21: -KodSettlementCheck founds an exile polity (if none) and settlements on
					// its population regions or provinces (else a check town and a check village), takes inhabitants
					// from F-19 where population data exist, sets check funds and building materials, orders housing,
					// a school, a market square and a factory, and builds seven months (check data, not history).
					// Before the factory's year (1760) it switches the city building to sandbox so the factory is built (#178).
					if (Checks.IsRequested(TEXT("KodSettlementCheck")))
					{
						bool bPassed = true;
						if (!Polities->Find(Polities->GetActive()))
						{
							bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
						}
						const uint32 State = Polities->GetActive();
						TArray<FKodSettlementSeed> Seeds = ViewModel->SettlementSeeds(State);
						if (Seeds.IsEmpty())
						{
							Seeds = {FKodSettlementSeed{900001, TEXT("Prüfstadt"), 12000}, FKodSettlementSeed{900002, TEXT("Prüfdorf"), 900}};
						}
						bPassed &= Settlements->FoundSettlements(State, Seeds, Year, ViewModel->GetGeoEditor()) == Seeds.Num()
							&& Settlements->GetMessage().IsEmpty();
						if (Population.IsValid())
						{
							Settlements->SyncPopulation(State, *Population);
							bPassed &= Settlements->GetMessage().IsEmpty();
						}
						bPassed &= Settlements->SetFunds(State, 200000);
						bPassed &= Settlements->SetGoods(State, 5, 6000);
						bPassed &= Settlements->SetGoods(State, 2, 500);
						const uint32 Town = Seeds[0].Id, Village = Seeds.Num() > 1 ? Seeds[1].Id : Seeds[0].Id;
						if (Year < 1760)
						{
							bPassed &= Settlements->SetSandbox(true, TEXT("Paketprüfung: Fabrik vor 1760 (Prüfdaten)"));
						}
						// Factory and market square need plains, hills, coast or desert: when an order of the town fails for lack
						// of such land, the town gets 100 ha of check land on the plains once and the order is repeated (check data, #178).
						const TPair<uint32, uint32> Orders[] = {{Town, 1}, {Town, 1}, {Town, 3}, {Village, 1}, {Town, 7}, {Town, 2}};
						bool bCheckLand = false;
						for (const TPair<uint32, uint32>& Order : Orders)
						{
							bool bOrdered = Settlements->BuildOnPalette(State, Order.Key, Order.Value);
							if (!bOrdered && Order.Key == Town && !bCheckLand)
							{
								const FKodSettlementView TownView = Settlements->View(State, Town);
								const FKodPaletteInfo* Info = TownView.Selected.FindPalette(Order.Value);
								if (Info && (Info->Availability == 1 || Info->Availability == 3))
								{
									bCheckLand = Settlements->AddLand(Town, KodSet::Plains, 100);
									bOrdered = bCheckLand && Settlements->BuildOnPalette(State, Order.Key, Order.Value);
								}
							}
							if (!bOrdered)
							{
								bPassed = false;
								UE_LOG(LogKodSimulation, Warning, TEXT("KodSettlementCheck: building %u in settlement %u not ordered: %s"), Order.Value, Order.Key, *Settlements->GetMessage().ToString());
							}
						}
						for (int32 Month = 0; Month < 7; ++Month)
						{
							bPassed &= Settlements->AdvanceMonth();
						}
						Settlements->SetSettlement(Town);
						Settlements->SetBuilding(2);
						Checks.Record(TEXT("KodSettlementCheck"), bPassed);
					}
					TSharedPtr<FKodFirmRegistry> Firms = MakeShared<FKodFirmRegistry>();
					if (Firms->Create())
					{
						ViewModel->SetFirmRegistry(Firms);
						// Packaged-game check of F-17: -KodFirmCheck founds an exile polity (if none) and settlements (if none),
						// takes labour and industry jobs from F-21/F-19 and prices from F-16 where the polity has markets,
						// founds a state coal mine and a workers' sawmill, builds and staffs facilities, borrows from a bank,
						// and runs three months (check data, not history). A town with fewer than 1200 industry jobs or
						// workers (no factory, small first settlement) gets 1200 of each as check data so the facilities
						// can work (#199); a month without coal is logged as a warning.
						if (Checks.IsRequested(TEXT("KodFirmCheck")))
						{
							bool bPassed = true;
							if (!Polities->Find(Polities->GetActive()))
							{
								bPassed = Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {});
							}
							const uint32 State = Polities->GetActive();
							if (Settlements->View(State).Settlements.IsEmpty())
							{
								TArray<FKodSettlementSeed> Seeds = ViewModel->SettlementSeeds(State);
								if (Seeds.IsEmpty())
								{
									Seeds = {FKodSettlementSeed{900001, TEXT("Prüfstadt"), 12000}, FKodSettlementSeed{900002, TEXT("Prüfdorf"), 900}};
								}
								bPassed &= Settlements->FoundSettlements(State, Seeds, Year, ViewModel->GetGeoEditor()) == Seeds.Num()
									&& Settlements->GetMessage().IsEmpty();
								if (Population.IsValid())
								{
									Settlements->SyncPopulation(State, *Population);
									bPassed &= Settlements->GetMessage().IsEmpty();
								}
							}
							Firms->EnsureRecipes(Year, State);
							bPassed &= Firms->SyncSettlements(State, *Settlements) > 0;
							if (!Markets->View(State).Markets.IsEmpty())
							{
								bPassed &= Firms->SyncMarket(State, *Markets);
							}
							const FKodSettlementView Places = Settlements->View(State);
							const uint32 Town = Places.Settlements.IsEmpty() ? 0 : Places.Settlements[0].Id;
							const FKodFirmView Before = Firms->View(State);
							constexpr uint64 CheckPeople = 1200;
							if (const FKodSiteInfo* Site = Before.FindSite(Town); Site && (Site->Jobs < CheckPeople || Site->Labour < CheckPeople))
							{
								bPassed &= Firms->SetSite(Town, FMath::Max(Site->Labour, CheckPeople), FMath::Max(Site->Jobs, CheckPeople));
							}
							const uint32 Mine = Firms->FoundFirm(TEXT("Staatliche Kohlezeche"), State, {{FKodParty{KodFirmTag::Polity, State}, 20000}}, 3, Year);
							const uint32 Mill = Firms->FoundFirm(TEXT("Sägewerk der Belegschaft"), State, {{FKodParty{KodFirmTag::Workers, 0}, 6000}}, 2, Year);
							// Building staffs a facility to its jobs as far as the site's workforce allows.
							const uint32 Shaft = Firms->BuildFacility(Mine, Town, 1, 2);
							const uint32 Saw = Firms->BuildFacility(Mill, Town, 2, 1);
							const bool bLoan = Firms->Borrow(Mill, FKodParty{KodFirmTag::Bank, 1}, 1000, 500);
							if (!Mine || !Mill || !Shaft || !Saw || !bLoan)
							{
								bPassed = false;
								UE_LOG(LogKodSimulation, Warning, TEXT("KodFirmCheck: setup incomplete: %s"), *Firms->GetMessage().ToString());
							}
							for (int32 Month = 0; Month < 3; ++Month)
							{
								if (!Firms->AdvanceMonth())
								{
									bPassed = false;
									UE_LOG(LogKodSimulation, Warning, TEXT("KodFirmCheck: month not settled: %s"), *Firms->GetMessage().ToString());
								}
							}
							Firms->SetFirm(Mine);
							const FKodFirmView After = Firms->View(State, Mine);
							uint64 Batches = 0;
							for (const FKodFacilityInfo& F : After.Selected.Facilities)
							{
								Batches += F.Batches;
							}
							UE_LOG(LogKodSimulation, Display, TEXT("KodFirmCheck: %d firms, coal mine %llu batches last month, %d invariant errors"), After.Firms.Num(), Batches, After.Errors);
							if (After.Errors > 0)
							{
								bPassed = false;
							}
							if (Batches == 0)
							{
								bPassed = false;
								UE_LOG(LogKodSimulation, Warning, TEXT("KodFirmCheck: the coal mine produced nothing last month"));
							}
							Checks.Record(TEXT("KodFirmCheck"), bPassed);
						}
					}
				}
			}
		}
	}
	const bool bCurrencyCheck = Checks.IsRequested(TEXT("KodCurrencyCheck"));
	bool bCurrencyCheckReady = false;
	if (FKodPolityRegistry* Polities = ViewModel->GetPolityRegistry())
	{
		const TSharedRef<FKodCurrencyRegistry> Currencies = MakeShared<FKodCurrencyRegistry>();
		const bool bSandbox = FParse::Param(FCommandLine::Get(), TEXT("KodCurrencySandbox"));
		if (Currencies->Create(ViewModel->GetYear(), bSandbox))
		{
			ViewModel->SetCurrencyRegistry(Currencies);
			if (bCurrencyCheck)
			{
				bCurrencyCheckReady = [&]()
				{
					if (!Polities->Find(Polities->GetActive())
						&& !Polities->Found(TEXT("Prüfstaat"), 1, 0xC8102E, {}))
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: polity founding failed: %s"),
							*Polities->GetMessage().ToString());
						return false;
					}
					const uint32 State = Polities->GetActive();
					if (!Polities->Find(State))
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: no active polity after founding"));
						return false;
					}

					const FString Code = TEXT("IKR");
					constexpr int64 Trade = 2500;
					constexpr int64 Capital = -750;
					if (!Currencies->CreateCurrency(State, Code, TEXT("Eisenkrone"))
						|| !Currencies->SetPolicyRate(Code, 400)
						|| !Currencies->SetReserve(Code, EKodCurrencyReserve::Gold, FString(), 125000))
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: currency setup failed: %s"),
							*Currencies->GetMessage().ToString());
						return false;
					}
					const FKodCurrencyView Open = Currencies->View(State);
					if (!Open.Error.IsEmpty())
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: opening snapshot failed: %s"), *Open.Error.ToString());
						return false;
					}
					if (Open.Year != 1936 || Open.Month != 1)
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: expected January 1936, got %d-%02d"), Open.Year, Open.Month);
						return false;
					}
					if (!Currencies->AdvanceMonth(Open, State, Trade, Capital))
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: month close failed: %s"),
							*Currencies->GetMessage().ToString());
						return false;
					}
					const FKodCurrencyView Result = Currencies->View(State);
					if (!Result.Error.IsEmpty())
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: closing snapshot failed: %s"), *Result.Error.ToString());
						return false;
					}
					// January's flow, interest and backing contribute 1000, 20 and 100 bp.
					constexpr double ExpectedQuote = 1.112;
					const bool bExpectedBank = Result.Code == Code && Result.Year == 1936 && Result.Month == 2
						&& FMath::IsNearlyEqual(Result.Quote, ExpectedQuote, 0.0000000005)
						&& Result.PolicyRateBp == 400 && Result.MoneySupply == 0
						&& Result.Reserves.Num() == 1 && Result.Reserves[0].Asset == EKodCurrencyReserve::Gold
						&& Result.Reserves[0].Amount == 125000;
					const FKodCurrencyPayments* Payments = Result.Payments.IsSet() ? &Result.Payments.GetValue() : nullptr;
					const bool bExpectedPayments = Payments && Payments->Currency == Code
						&& Payments->Year == 1936 && Payments->Month == 1 && Payments->Trade == Trade
						&& Payments->ReportedCapital == Capital && Payments->SettlementCapital == -1750
						&& Payments->CapitalAccount == -2500 && Payments->ReserveChange == 0 && Payments->Total == 0;
					if (!bExpectedBank || !bExpectedPayments)
					{
						UE_LOG(LogKodSimulation, Warning,
							TEXT("KodCurrencyCheck: bank or payments mismatch (bank=%d, payments=%d): %s, %d-%02d, quote %.9f (expected %.9f), policy rate %u bp"),
							static_cast<int32>(bExpectedBank), static_cast<int32>(bExpectedPayments),
							*Result.Code, Result.Year, Result.Month, Result.Quote,
							ExpectedQuote, static_cast<uint32>(Result.PolicyRateBp));
						if (Payments)
						{
							UE_LOG(LogKodSimulation, Warning,
								TEXT("KodCurrencyCheck: payments %s %d-%02d, trade %lld, reported capital %lld, settlement %lld, capital account %lld, reserves %lld, total %lld"),
								*Payments->Currency, Payments->Year, Payments->Month, Payments->Trade, Payments->ReportedCapital,
								Payments->SettlementCapital, Payments->CapitalAccount, Payments->ReserveChange, Payments->Total);
						}
						return false;
					}
					UE_LOG(LogKodSimulation, Display, TEXT("KodCurrencyCheck: %s, open period %d-%02d, quote %.9f, policy rate %u bp"),
						*Result.Code, Result.Year, Result.Month, Result.Quote, static_cast<uint32>(Result.PolicyRateBp));
					return true;
				}();
				Checks.Record(TEXT("KodCurrencyCheck"), bCurrencyCheckReady);
			}
		}
		else
		{
			UE_LOG(LogKodSimulation, Warning, TEXT("Currency registry could not be created: %s"), *Currencies->GetMessage().ToString());
		}
	}
	else if (bCurrencyCheck)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("KodCurrencyCheck: polity registry unavailable"));
	}
	// F-22: transport, energy and water networks. The game registry starts empty in the atlas year
	// (-KodNetworkSandbox: sandbox, all network kinds available, #255); the package check runs on the
	// seed fixture (realism, January 1936) and a pre-industrial registry.
	const bool bNetworkCheck = Checks.IsRequested(TEXT("KodNetworkCheck"));
	{
		const TSharedRef<FKodNetworkRegistry> Networks = MakeShared<FKodNetworkRegistry>();
		const bool bNetworkSandbox = FParse::Param(FCommandLine::Get(), TEXT("KodNetworkSandbox"));
		if (bNetworkCheck ? Networks->CreateFixture() : Networks->Create(ViewModel->GetYear(), bNetworkSandbox))
		{
			ViewModel->SetNetworkRegistry(Networks);
		}
		else
		{
			UE_LOG(LogKodSimulation, Warning, TEXT("Network registry could not be created: %s"), *Networks->GetMessage().ToString());
		}
		if (bNetworkCheck)
		{
			const bool bPassed = [&]()
			{
				const FKodNetworkView Open = Networks->View(1);
				if (!Open.Error.IsEmpty() || Open.Year != 1936 || Open.Month != 1 || Open.Nodes.Num() != 6 || Open.Edges.Num() != 7)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: fixture snapshot invalid (%s, %d-%02d, %d nodes, %d edges)"),
						*Open.Error.ToString(), Open.Year, Open.Month, Open.Nodes.Num(), Open.Edges.Num());
					return false;
				}
				int32 Bottlenecks = 0;
				for (const FKodNetworkEdgeInfo& Edge : Open.Edges)
				{
					if (Edge.Flow > Edge.EffectiveCapacity || Edge.EffectiveCapacity > Edge.Capacity)
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: edge %u flow %llu exceeds capacity %llu"),
							Edge.Id, Edge.Flow, Edge.EffectiveCapacity);
						return false;
					}
					Bottlenecks += Edge.bBottleneck ? 1 : 0;
				}
				for (const FKodNetworkDemandInfo& Demand : Open.Demands)
				{
					if (Demand.Served > Demand.Amount)
					{
						UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: demand %u->%u served %llu of %llu"),
							Demand.From, Demand.To, Demand.Served, Demand.Amount);
						return false;
					}
				}
				// Interruption: closing the road Industriestadt-Westhafen cuts the ports off from the capital.
				const bool bBefore = Networks->Reachable(1, EKodNetworkLayer::Transport).Contains(4);
				const bool bClosed = Networks->SetOpen(3, false);
				const bool bAfter = Networks->Reachable(1, EKodNetworkLayer::Transport).Contains(4);
				const bool bReopened = Networks->SetOpen(3, true) && Networks->Reachable(1, EKodNetworkLayer::Transport).Contains(4);
				if (!bBefore || !bClosed || bAfter || !bReopened)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: reachability before %d, closed %d, after %d, reopened %d"),
						static_cast<int32>(bBefore), static_cast<int32>(bClosed), static_cast<int32>(bAfter), static_cast<int32>(bReopened));
					return false;
				}
				// Technology: in 1850 rail is available, power lines and power plants are not.
				FKodNetworkRegistry Early;
				uint32 A = 0, B = 0;
				const bool bEarly = Early.Create(1850) && Early.AddNode(EKodNetworkNode::Settlement, 1, 0, TEXT("Altstadt"), &A)
					&& Early.AddNode(EKodNetworkNode::Settlement, 1, 0, TEXT("Neustadt"), &B);
				const bool bRail = bEarly && Early.Build(EKodNetworkEdge::Rail, A, B, 100);
				const bool bPowerLine = bEarly && Early.Build(EKodNetworkEdge::PowerLine, A, B, 100);
				const bool bPlant = bEarly && Early.AddNode(EKodNetworkNode::PowerPlant, 1, 0, TEXT("Kraftwerk"));
				const FKodNetworkView EarlyView = Early.View(1);
				const FKodNetworkEdgeKind* PowerKind = EarlyView.FindEdgeKind(EKodNetworkEdge::PowerLine);
				if (!bRail || bPowerLine || bPlant || !PowerKind || PowerKind->bAvailable || PowerKind->FromYear != 1882)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: technology gate rail %d, power line %d, plant %d"),
						static_cast<int32>(bRail), static_cast<int32>(bPowerLine), static_cast<int32>(bPlant));
					return false;
				}
				// Month end: exactly the maintenance of the maintained edges is charged
				// to the start node's state and the period advances (#245).
				const FKodNetworkView BeforeClose = Networks->View(1);
				int64 Maintenance = 0;
				for (const FKodNetworkEdgeInfo& E : BeforeClose.Edges)
				{
					const FKodNetworkNodeInfo* Start = BeforeClose.FindNode(E.From);
					Maintenance += E.bMaintained && Start && Start->Polity == 1 ? E.MaintenanceCost : 0;
				}
				if (!Networks->AdvanceMonth(Open))
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: month close failed: %s"), *Networks->GetMessage().ToString());
					return false;
				}
				const FKodNetworkView Closed = Networks->View(1);
				if (Closed.Year != 1936 || Closed.Month != 2 || Maintenance <= 0 || Closed.Spending != BeforeClose.Spending + Maintenance)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodNetworkCheck: month end %d-%02d, spending %lld -> %lld, expected maintenance %lld"),
						Closed.Year, Closed.Month, BeforeClose.Spending, Closed.Spending, Maintenance);
					return false;
				}
				UE_LOG(LogKodSimulation, Display, TEXT("KodNetworkCheck: %d edges within capacity, %d bottlenecks, interruption cuts reachability, power lines from 1882, spending %lld"),
					Closed.Edges.Num(), Bottlenecks, Closed.Spending);
				return true;
			}();
			Checks.Record(TEXT("KodNetworkCheck"), bPassed);
		}
	}
	// F-27 diplomacy (#37): standalone registry for the current year (-KodDiplomacySandbox: sandbox);
	// the package check runs on the deterministic seed fixture (polities 1-3, January 1936).
	const bool bDiplomacyCheck = Checks.IsRequested(TEXT("KodDiplomacyCheck"));
	{
		const TSharedRef<FKodDiplomacyRegistry> Diplomacy = MakeShared<FKodDiplomacyRegistry>();
		const bool bDiplomacySandbox = FParse::Param(FCommandLine::Get(), TEXT("KodDiplomacySandbox"));
		if (bDiplomacyCheck ? Diplomacy->CreateFixture() : Diplomacy->Create(ViewModel->GetYear(), bDiplomacySandbox))
		{
			ViewModel->SetDiplomacyRegistry(Diplomacy);
		}
		else
		{
			UE_LOG(LogKodSimulation, Warning, TEXT("Diplomacy registry could not be created: %s"), *Diplomacy->GetMessage().ToString());
		}
		if (bDiplomacyCheck)
		{
			const bool bPassed = [&Diplomacy]()
			{
				auto Fail = [](const TCHAR* What)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodDiplomacyCheck: %s"), What);
					return false;
				};
				// Copies the partner record; false if the view lacks it (#268).
				auto PartnerOf = [&Diplomacy](uint32 Viewer, uint32 Of, FKodDiplomacyPartner& Out)
				{
					const FKodDiplomacyView View = Diplomacy->View(Viewer);
					const FKodDiplomacyPartner* Found = View.FindPartner(Of);
					if (Found == nullptr)
					{
						return false;
					}
					Out = *Found;
					return true;
				};
				FKodDiplomacyPartner Pair;
				const FKodDiplomacyView Seed = Diplomacy->View(1);
				const FKodDiplomacyPartner* Two = Seed.FindPartner(2);
				const FKodDiplomacyPartner* Three = Seed.FindPartner(3);
				if (!Seed.Error.IsEmpty() || !Two || !Three || Seed.Year != 1936 || Seed.Month != 1)
				{
					return Fail(TEXT("fixture snapshot invalid"));
				}
				if (Two->Status != EKodDiplomaticStatus::Cordial || Two->TradeFactor != 1300 || Two->TreatyBlock != EKodTreatyBlock::None
					|| !Two->EmbassyOut.bOpen || !Two->EmbassyIn.bOpen || Three->Status != EKodDiplomaticStatus::NoRelations
					|| Three->TradeFactor != 0 || Three->TreatyBlock != EKodTreatyBlock::NoRelations)
				{
					return Fail(TEXT("fixture relations differ"));
				}
				const FKodDiplomacyProposal* Offer = Seed.Proposals.FindByPredicate([](const FKodDiplomacyProposal& P)
				{
					return P.From == 3 && P.To == 1 && P.Status == EKodProposalStatus::Open;
				});
				if (!Offer)
				{
					return Fail(TEXT("open offer of polity 3 missing"));
				}
				const uint32 OfferId = Offer->Id;

				// Unilateral offers bind nobody; only the addressee answers; acceptance is all or nothing.
				FKodDiplomacyTerm Trade;
				Trade.Kind = EKodTermKind::Trade;
				uint32 TradeId = 0;
				if (!Diplomacy->Propose(1, 3, {Trade}, 0, &TradeId) || !PartnerOf(3, 1, Pair) || Pair.bTradeAgreement)
				{
					return Fail(TEXT("offer was binding or rejected"));
				}
				if (Diplomacy->Respond(1, TradeId, true) || Diplomacy->Respond(2, OfferId, true))
				{
					return Fail(TEXT("a polity other than the addressee answered"));
				}
				if (Diplomacy->Respond(3, TradeId, true) || !PartnerOf(1, 3, Pair) || Pair.bTradeAgreement)
				{
					return Fail(TEXT("trade agreement without relations was accepted"));
				}

				// Accepting polity 3's offer: relations, but the border dispute is a crisis.
				if (!Diplomacy->Respond(1, OfferId, true))
				{
					return Fail(TEXT("addressee could not accept"));
				}
				const FKodDiplomacyView Crisis = Diplomacy->View(1);
				const FKodDiplomacyPartner* InCrisis = Crisis.FindPartner(3);
				if (!InCrisis || !InCrisis->bRelations || InCrisis->Status != EKodDiplomaticStatus::Crisis || InCrisis->TradeFactor != 300
					|| InCrisis->TreatyBlock != EKodTreatyBlock::Crisis || Diplomacy->Respond(3, TradeId, true))
				{
					return Fail(TEXT("crisis does not limit trade and treaties"));
				}

				// Month end eases the tension; the treaty becomes possible and raises the trade factor.
				if (!Diplomacy->AdvanceMonth(Crisis))
				{
					return Fail(TEXT("month close failed"));
				}
				FKodDiplomacyPartner After;
				if (!PartnerOf(1, 3, After))
				{
					return Fail(TEXT("partner 3 missing after month close"));
				}
				if (After.Tension != 45 || After.TreatyBlock != EKodTreatyBlock::None || After.TradeFactor != 1000)
				{
					return Fail(TEXT("month end did not ease the crisis"));
				}
				if (!Diplomacy->Respond(3, TradeId, true))
				{
					return Fail(TEXT("trade agreement could not be concluded"));
				}
				FKodDiplomacyPartner Final;
				if (!PartnerOf(1, 3, Final) || !Final.bTradeAgreement || Final.TradeFactor != 1200)
				{
					return Fail(TEXT("trade agreement does not raise the trade factor"));
				}
				UE_LOG(LogKodSimulation, Display, TEXT("KodDiplomacyCheck: offers non-binding, only the addressee accepts, crisis blocks treaties (trade 300 permille), month end 1936-02, trade agreement 1200 permille"));
				return true;
			}();
			Checks.Record(TEXT("KodDiplomacyCheck"), bPassed);
		}
	}
	// F-35 autonomous states (#45): AI world of 20 seeded test states from the current year
	// (-KodAiSandbox: sandbox); the package check runs on the seed fixture (January 1936).
	const bool bAiCheck = Checks.IsRequested(TEXT("KodAiCheck"));
	{
		const TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		const bool bAiSandbox = FParse::Param(FCommandLine::Get(), TEXT("KodAiSandbox"));
		if (bAiCheck ? Ai->CreateFixture() : Ai->Create(20, ViewModel->GetYear(), bAiSandbox))
		{
			ViewModel->SetAiRegistry(Ai);
			// F-39 game session (#49) on the same world: clock, speeds, saves.
			ViewModel->SetGameRegistry(MakeShared<FKodGameRegistry>(Ai));
			// #167: founded states and their settlements (buildings, orders, funds)
			// are saved and loaded with the game. The view model owns all registries.
			if (FKodGameRegistry* Game = ViewModel->GetGameRegistry())
			{
				if (FKodPolityRegistry* Pol = ViewModel->GetPolityRegistry())
				{
					Game->AddSaveModule({TEXT("polity"), [Pol](TArray<uint8>& Out) { return Pol->SaveState(Out); },
						[Pol](const TArray<uint8>* Bytes) { return Pol->PrepareRestore(Bytes); }});
				}
				if (FKodSettlementRegistry* Set = ViewModel->GetSettlementRegistry())
				{
					Game->AddSaveModule({TEXT("settlement"), [Set](TArray<uint8>& Out) { return Set->SaveState(Out); },
						[Set](const TArray<uint8>* Bytes) { return Set->PrepareRestore(Bytes); }});
				}
			}
		}
		else
		{
			UE_LOG(LogKodSimulation, Warning, TEXT("AI registry could not be created: %s"), *Ai->GetMessage().ToString());
		}
		if (bAiCheck)
		{
			const bool bPassed = [&Ai]()
			{
				auto Fail = [&Ai](const TCHAR* What)
				{
					UE_LOG(LogKodSimulation, Warning, TEXT("KodAiCheck: %s (%s)"), What, *Ai->GetMessage().ToString());
					return false;
				};
				const FKodAiView World = Ai->View(0);
				if (!World.Error.IsEmpty() || World.Agents.Num() != 20 || World.Year != 1936 || World.Month != 1 || World.bSandbox)
				{
					return Fail(TEXT("fixture is not 20 states in January 1936 (realism)"));
				}
				const FKodAiView First = Ai->View(1);
				if (!First.bHasPolity || First.Goals.Num() != 5 || !First.bHasPlan || First.PlanTotal <= 0
					|| !First.Log.ContainsByPredicate([](const FKodAiDecision& D) { return D.Action == EKodAiAction::Budget && D.bExecuted; }))
				{
					return Fail(TEXT("state 1 has no goals, plan or budget decision"));
				}
				if (First.Knowledge.Num() == 0 || First.Knowledge.Num() >= 19)
				{
					return Fail(TEXT("knowledge is not limited to contacts"));
				}
				if (Ai->SetTraits(1, 50, 50, 50) || Ai->SetDecisionBudget(1, 2))
				{
					return Fail(TEXT("character changed outside the sandbox"));
				}
				// Player and AI share the commands: only the player-controlled state may act directly.
				if (!Ai->SetControl(1, false) || !Ai->Offer(1, 2, false))
				{
					return Fail(TEXT("player state could not make an offer"));
				}
				if (Ai->Offer(3, 4, false))
				{
					return Fail(TEXT("AI-controlled state accepted a direct command"));
				}
				if (!Ai->AdvanceMonths(120))
				{
					return Fail(TEXT("ten years could not be simulated"));
				}
				const FKodAiView Later = Ai->View(1);
				const FKodAiView Other = Ai->View(3);
				if (Later.Months != 120 || Later.Year != 1946 || Later.Month != 1
					|| Later.Log.ContainsByPredicate([](const FKodAiDecision& D) { return D.Year > 1936 || D.Month > 1; })
					|| !Other.Log.ContainsByPredicate([](const FKodAiDecision& D) { return D.Year > 1936 && D.Action != EKodAiAction::Budget; }))
				{
					return Fail(TEXT("AI decided for the player or not for itself"));
				}
				bool bEqual = false;
				if (!Ai->ReplayCheck(bEqual) || !bEqual)
				{
					return Fail(TEXT("replay is not identical"));
				}
				UE_LOG(LogKodSimulation, Display, TEXT("KodAiCheck: 20 states, goals and plans, knowledge limited to %d contacts, sandbox-only character, player acts via shared commands, 120 months to %d-%02d, replay identical"),
					First.Knowledge.Num(), Later.Year, Later.Month);
				return true;
			}();
			Checks.Record(TEXT("KodAiCheck"), bPassed);
		}
	}
	// F-39 game control (#49): its own session in a scratch save folder, so the
	// check never touches the player's saves.
	const bool bGameCheck = Checks.IsRequested(TEXT("KodGameCheck"));
	if (bGameCheck)
	{
		const TSharedRef<FKodAiRegistry> Ai = MakeShared<FKodAiRegistry>();
		FKodGameRegistry Game(Ai);
		const FString Dir = FPaths::ProjectSavedDir() / TEXT("KodGameCheck");
		IFileManager::Get().DeleteDirectory(*Dir, false, true);
		Game.SetSaveDirectory(Dir);
		const bool bPassed = [&Game, &Dir]()
		{
			auto Fail = [&Game](const TCHAR* What)
			{
				UE_LOG(LogKodSimulation, Warning, TEXT("KodGameCheck: %s (%s)"), What, *Game.GetMessage().ToString());
				return false;
			};
			if (!Game.NewGame(false, 1, 1936, 1, 1, true))
			{
				return Fail(TEXT("new game"));
			}
			FKodGameView V = Game.View();
			if (V.States != 20 || V.Player != 1 || !V.bPaused || V.bSandbox || FKodGameRegistry::DateText(V).ToString() != TEXT("1. Januar 1936"))
			{
				return Fail(TEXT("new game view"));
			}
			if (Game.JumpTo(false, 1950, 1, 1))
			{
				return Fail(TEXT("date jump allowed in realism"));
			}
			// Real time: speed 3 = 5 days per second.
			if (!Game.SetSpeed(3) || !Game.SetPaused(false) || Game.Tick(1.f) != 5 || Game.View().Day != 6 || !Game.SetPaused(true) || Game.Tick(1.f) != 0)
			{
				return Fail(TEXT("real-time clock"));
			}
			// Month end writes the monthly autosave.
			if (!Game.AdvanceDays(30) || Game.View().Month != 2 || Game.GetLastAutosave() == 0
				|| !IFileManager::Get().FileExists(*(Dir / FString::Printf(TEXT("autosave-%d.kodgame"), Game.GetLastAutosave()))))
			{
				return Fail(TEXT("month end autosave"));
			}
			if (!Game.Save(TEXT("Prüfstand"), 0))
			{
				return Fail(TEXT("manual save"));
			}
			const FKodGameView Saved = Game.View();
			const FString Path = Dir / TEXT("pr-fstand.kodgame");
			const FKodSaveInfo Info = FKodGameRegistry::ReadInfo(Path);
			if (Info.bBroken || Info.Name != TEXT("Prüfstand") || Info.Hash != Saved.Hash || Info.Day != Saved.Day || Info.Month != Saved.Month)
			{
				return Fail(TEXT("save manifest"));
			}
			if (!Game.AdvanceDays(90) || Game.View().Hash == Saved.Hash || !Game.Load(Path))
			{
				return Fail(TEXT("load"));
			}
			V = Game.View();
			if (V.Hash != Saved.Hash || V.Day != Saved.Day || V.Month != Saved.Month || V.SaveName != TEXT("Prüfstand"))
			{
				return Fail(TEXT("restored state differs"));
			}
			if (!Game.Save(TEXT("Prüfstand Abzweigung"), 2) || FKodGameRegistry::ReadInfo(Dir / TEXT("pr-fstand-abzweigung.kodgame")).Parent != TEXT("Prüfstand"))
			{
				return Fail(TEXT("fork"));
			}
			// A damaged file is rejected and the running game stays as it was.
			TArray<uint8> Bytes;
			const FString Broken = Dir / TEXT("broken.kodgame");
			if (!FFileHelper::LoadFileToArray(Bytes, *Path) || Bytes.Num() < 64)
			{
				return Fail(TEXT("read save bytes"));
			}
			Bytes[Bytes.Num() / 2] ^= 0x5A;
			if (!FFileHelper::SaveArrayToFile(Bytes, *Broken) || Game.Load(Broken) || Game.View().Hash != V.Hash
				|| !FKodGameRegistry::ReadInfo(Broken).bBroken)
			{
				return Fail(TEXT("damaged save accepted"));
			}
			if (!Game.SetObserver(0) || Game.View().Player != 0)
			{
				return Fail(TEXT("observer mode"));
			}
			bool bEqual = false;
			if (!Game.ReplayCheck(bEqual) || !bEqual)
			{
				return Fail(TEXT("replay"));
			}
			// Sandbox: no year zero between 1 BC and AD 1, forward jump.
			if (!Game.NewGame(true, 0, 0, 12, 31, false) || Game.View().States != 8 || !Game.View().bBc || Game.View().EraYear != 1
				|| !Game.AdvanceDays(1) || Game.View().bBc || Game.View().EraYear != 1 || Game.View().Month != 1
				|| !Game.JumpTo(false, 50, 6, 1) || Game.View().EraYear != 50 || Game.View().Month != 6)
			{
				return Fail(TEXT("sandbox calendar"));
			}
			UE_LOG(LogKodSimulation, Display, TEXT("KodGameCheck: 20 states 1. Januar 1936, realism blocks jumps, 5 days/s at 3x, monthly autosave, save/load hash %s, fork parent, damaged save rejected, observer, replay identical, sandbox 1 BC -> AD 1 -> 50"),
				*Saved.Hash.Left(8));
			return true;
		}();
		IFileManager::Get().DeleteDirectory(*Dir, false, true);
		Checks.Record(TEXT("KodGameCheck"), bPassed);
	}
	// F-38 (#48): statistics sampled from the game world, population and markets
	// once per game month; saved and loaded with the game, cleared by a new game.
	if (!ViewModel->AttachStats(MakeShared<FKodStatsRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Statistics registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	// F-09 (#19): dynasties, succession and biographies; the seed house starts in
	// the game year, ages with the clock and travels with the game save.
	if (!ViewModel->AttachDynasty(MakeShared<FKodDynastyRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Dynasty registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodDynastyCheck")))
	{
		// Packaged-game check of F-09: the game's seed house, then succession,
		// regency and a save round trip on a separate registry.
		const FKodDynastyRegistry* Live = ViewModel->GetDynastyRegistry();
		const FKodDynastyView V = Live ? Live->View() : FKodDynastyView();
		const FKodDynastyTitle* King = V.FindTitle(1);
		bool bOk = PackageStep(TEXT("KodDynastyCheck"), TEXT("seed house"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Members.Num() == 9
			&& King && King->Heirs.Num() == 6 && King->bHasPreview && King->PreviewHeir == 3);
		FKodDynastyRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodDynastyCheck"), TEXT("create"), Probe.Create(1936));
		bOk = bOk && PackageStep(TEXT("KodDynastyCheck"), TEXT("death and succession"), Probe.Die(1, FKodDynastyRegistry::CauseAge)
			&& Probe.View().FindTitle(1)->Holder == 3 && Probe.View().FindTitle(1)->History.Num() == 2, Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodDynastyCheck"), TEXT("regency"), Probe.Die(3, FKodDynastyRegistry::CauseBattle)
			&& Probe.View().FindTitle(1)->Regent == 6, Probe.GetMessage());
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodDynastyCheck"), TEXT("save"), Probe.SaveState(Bytes));
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodDynastyCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			bOk = PackageStep(TEXT("KodDynastyCheck"), TEXT("loaded state"), Probe.View().FindTitle(1)->Holder == 7 && Probe.View().Errors == 0);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodDynastyCheck: seed house %d members in %d, heirs 6, death -> succession, regency, save/load"),
				V.Members.Num(), V.Year);
		}
		Checks.Record(TEXT("KodDynastyCheck"), bOk);
	}
	// F-11 (#21): parties, ideologies and elections; the example parliament starts
	// in the game year, holds elections on their date and travels with the game save.
	if (!ViewModel->AttachElections(MakeShared<FKodElectionsRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Elections registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodElectionsCheck")))
	{
		// Packaged-game check of F-11: the game's parliament, then consent to
		// coalitions, suffrage, an election and a save round trip on a probe.
		const FKodElectionsRegistry* Live = ViewModel->GetElectionsRegistry();
		const FKodElectionsView V = Live ? Live->View() : FKodElectionsView();
		bool bOk = PackageStep(TEXT("KodElectionsCheck"), TEXT("parliament"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Parties.Num() == 5
			&& V.bHasLast && V.Last.TotalSeats == 165 && V.Last.Filled == 165 && V.Last.Majority == 83 && V.Last.Votes + V.Last.Abstained == V.Last.Eligible);
		FKodElectionsRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("create"), Probe.Create(1936));
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("coalition refused"), !Probe.ProposeCoalition({1, 2}) && !Probe.View().bHasCoalition
			&& Probe.View().Answers.Num() == 2 && Probe.View().Answers[1].Reason == FKodElectionsRegistry::Distance, Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("coalition formed"), Probe.ProposeCoalition({2, 4, 5})
			&& Probe.View().CoalitionSeats >= 83 && Probe.View().Opposition == TArray<uint32>({1, 3}), Probe.GetMessage());
		FKodElectoralLaw Census = Probe.View().Law;
		Census.bWomen = false;
		Census.bCensus = true;
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("suffrage"), Probe.SetLaw(Census) && Probe.View().Eligible < V.Eligible / 2, Probe.GetMessage());
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("save"), Probe.SaveState(Bytes));
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("election"), Probe.Hold() && Probe.View().Elections == 2 && !Probe.View().bHasCoalition
			&& Probe.View().Last.Eligible == Probe.View().Eligible, Probe.GetMessage());
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodElectionsCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodElectionsView Back = Probe.View();
			bOk = PackageStep(TEXT("KodElectionsCheck"), TEXT("loaded state"), Back.Elections == 1 && Back.bHasCoalition && Back.Law.bCensus && Back.Errors == 0);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodElectionsCheck: parliament %d seats in %d, coalition consent, suffrage, election, save/load"),
				V.Last.TotalSeats, V.Year);
		}
		Checks.Record(TEXT("KodElectionsCheck"), bOk);
	}
	// F-13 (#23): courts, rights and police; the example judiciary starts in the game
	// year, simulates one year per game year and travels with the game save.
	if (!ViewModel->AttachJustice(MakeShared<FKodJusticeRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Justice registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodJusticeCheck")))
	{
		// Packaged-game check of F-13: the game's judiciary, then constitutional review,
		// capacity, crime without cultural attribution and a save round trip on a probe.
		const FKodJusticeRegistry* Live = ViewModel->GetJusticeRegistry();
		const FKodJusticeView V = Live ? Live->View() : FKodJusticeView();
		bool bOk = PackageStep(TEXT("KodJusticeCheck"), TEXT("judiciary"), Live && V.Error.IsEmpty() && V.Errors == 0
			&& V.Courts.Num() == (V.Year >= 1920 ? 3 : 2) && V.Houses() == (V.Year >= 1920 ? 84 : 83) && V.Conflicts() == 1 && V.bHasLast && V.Pending > 0 && V.bHasDays);
		FKodJusticeRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("create"), Probe.Create(1936));
		const uint32 Court = Probe.View().ConstitutionalCourt;
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("no capacity"), Probe.SetJudges(Court, 0) && Probe.Challenge(3) != 0
			&& Probe.View().PendingCases == 1 && Probe.View().FindRule(3)->Status == FKodJusticeRegistry::InForce, Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("annulled"), Probe.SetJudges(Court, 1) && Probe.View().PendingCases == 0
			&& Probe.View().FindRule(3)->Status == FKodJusticeRegistry::Annulled && Probe.View().Conflicts() == 0, Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("upheld"), Probe.Challenge(2) != 0 && Probe.View().CaseOf(2)->Verdict == FKodJusticeRegistry::Upheld,
			Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("no crime by culture"), V.Groups.Num() == 4
			&& V.Groups.ContainsByPredicate([](const FKodJusticeGroup& G) { return !G.Culture.IsEmpty() && !G.Religion.IsEmpty(); }));
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("save"), Probe.SaveState(Bytes));
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("year"), Probe.SyncToYear(1937) && Probe.View().Year == 1937 && Probe.View().Last.Year == 1937,
			Probe.GetMessage());
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodJusticeCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodJusticeView Back = Probe.View();
			bOk = PackageStep(TEXT("KodJusticeCheck"), TEXT("loaded state"), Back.Year == 1936 && Back.Decisions.Num() == 2 && Back.Errors == 0);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodJusticeCheck: %d courts, %lld open cases, %d days in %d, review by capacity, save/load"),
				V.Houses(), V.Pending, V.Days, V.Year);
		}
		Checks.Record(TEXT("KodJusticeCheck"), bOk);
	}
	// F-20 (#30): cultures, languages and religions; the example state starts in the game
	// year, simulates one year per game year and travels with the game save.
	if (!ViewModel->AttachCulture(MakeShared<FKodCultureRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Culture registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodCultureCheck")))
	{
		// Packaged-game check of F-20: the game's culture state with multiple membership,
		// realism limit, a traced process, religious freedom and a save round trip on a probe.
		const FKodCultureRegistry* Live = ViewModel->GetCultureRegistry();
		const FKodCultureView V = Live ? Live->View() : FKodCultureView();
		const FKodCultureRegion* Capital = V.Regions.Num() > 0 ? &V.Regions[0] : nullptr;
		bool bOk = PackageStep(TEXT("KodCultureCheck"), TEXT("culture state"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Cultures.Num() == 3
			&& V.Languages.Num() == 3 && V.Religions.Num() == 3 && V.Regions.Num() == 4 && V.People == 6760000 && V.StepCount >= 4 && V.ActiveProcesses() == 4);
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("multiple membership"), Capital && Capital->Sum(FKodCultureRegistry::Culture) > 1000
			&& Capital->Sum(FKodCultureRegistry::Language) > 1000 && Capital->Sum(FKodCultureRegistry::Religion) <= 1000);
		FKodCultureRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("create"), Probe.Create(1936));
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("realism"), Probe.StartProcess(4, FKodCultureRegistry::Assimilation, 3, 1, 60) == 0, Probe.GetMessage());
		const uint32 Culture = Probe.Define(FKodCultureRegistry::Culture, TEXT("Insulanisch"));
		const uint32 Process = Culture != 0 ? Probe.StartProcess(4, FKodCultureRegistry::Assimilation, 3, Culture, 40) : 0;
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("process"), Process != 0 && Probe.View().FindRegion(4)->Share(FKodCultureRegistry::Culture, Culture) == 0,
			Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("freedom"), Probe.SetFreedom(FKodCultureRegistry::Suppressed)
			&& Probe.StartProcess(1, FKodCultureRegistry::Conversion, 1, 2, 5) == 0 && Probe.SetFreedom(FKodCultureRegistry::Tolerated), Probe.GetMessage());
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("save"), Probe.SaveState(Bytes));
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("year"), Probe.SyncToYear(1937) && Probe.View().Year == 1937
			&& Probe.View().FindRegion(4)->Share(FKodCultureRegistry::Culture, Culture) > 0 && Probe.View().StepCount == 9, Probe.GetMessage());
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodCultureCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodCultureView Back = Probe.View();
			bOk = PackageStep(TEXT("KodCultureCheck"), TEXT("loaded state"), Back.Year == 1936 && Back.Cultures.Num() == 4 && Back.StepCount == 4 && Back.Errors == 0);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodCultureCheck: %d regions, %d processes, %d steps in %d, multiple membership, save/load"),
				V.Regions.Num(), V.ActiveProcesses(), V.StepCount, V.Year);
		}
		Checks.Record(TEXT("KodCultureCheck"), bOk);
	}
	// F-23 (#33): education, health and welfare state; the example state starts in the game
	// year, simulates one year per game year and travels with the game save.
	if (!ViewModel->AttachWelfare(MakeShared<FKodWelfareRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Welfare registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodWelfareCheck")))
	{
		// Packaged-game check of F-23: the game's welfare state, benefits that need funding,
		// education with delay, health lowering mortality and a save round trip on a probe.
		const FKodWelfareRegistry* Live = ViewModel->GetWelfareRegistry();
		const FKodWelfareView V = Live ? Live->View() : FKodWelfareView();
		bool bOk = PackageStep(TEXT("KodWelfareCheck"), TEXT("welfare state"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Regions.Num() == 4
			&& V.People == 6760000 && V.Areas.Num() == 4 && V.Literacy > 0 && V.Coverage > 0);
		FKodWelfareRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("create"), Probe.Create(1936) && Probe.View().Benefits.Num() == 2 && Probe.View().PensionAmount == 40);
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("funding"), Probe.EnactBenefit(TEXT("Kindergeld"), FKodWelfareRegistry::Child, 1000, 10) == 0
			&& Probe.GetMessage().ToString().Contains(TEXT("Finanzierung")), Probe.GetMessage());
		const FKodWelfareView Funded = Probe.View();
		const FKodWelfareArea* Benefits = Funded.FindArea(FKodWelfareRegistry::Benefits);
		const uint32 Child = Benefits && Probe.SetAllocation(FKodWelfareRegistry::Benefits, Benefits->Allocation + 10000000)
			? Probe.EnactBenefit(TEXT("Kindergeld"), FKodWelfareRegistry::Child, 1000, 10) : 0;
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("funded benefit"), Child != 0, Probe.GetMessage());
		const FKodWelfareView Before = Probe.View();
		const FKodWelfareRegion* East = Before.FindRegion(4);
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("build"), East && Probe.ChangePlaces(4, FKodWelfareRegistry::SchoolPlace, 50000)
			&& Probe.ChangeStaff(4, FKodWelfareRegistry::Teacher, 2000) && Probe.ChangeBeds(4, 2000) && Probe.ChangeStaff(4, FKodWelfareRegistry::Doctor, 500), Probe.GetMessage());
		const FKodWelfareView Built = Probe.View();
		const FKodWelfareRegion* EastNow = Built.FindRegion(4);
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("health"), East && EastNow && EastNow->Mortality < East->Mortality && EastNow->LifeExpectancy > East->LifeExpectancy);
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("save"), Probe.SaveState(Bytes));
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("delay"), Probe.SyncToYear(1937) && Probe.View().Year == 1937 && East
			&& Probe.View().FindRegion(4)->Literacy == East->Literacy && Probe.View().FindRegion(4)->Enrolment > East->Enrolment, Probe.GetMessage());
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodWelfareCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodWelfareView Back = Probe.View();
			bOk = PackageStep(TEXT("KodWelfareCheck"), TEXT("loaded state"), Back.Year == 1936 && Back.Benefits.Num() == 3 && Back.Errors == 0);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodWelfareCheck: %d regions, literacy %d, coverage %d, %d benefits in %d, funding rule, delay, save/load"),
				V.Regions.Num(), V.Literacy, V.Coverage, V.Benefits.Num(), V.Year);
		}
		Checks.Record(TEXT("KodWelfareCheck"), bOk);
	}
	// F-24 (#34): public opinion, media and unrest; the example state starts in the game
	// year, simulates one year per game year and travels with the game save.
	if (!ViewModel->AttachOpinion(MakeShared<FKodOpinionRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Opinion registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodOpinionCheck")))
	{
		// Packaged-game check of F-24: the game's opinion state, a protest from a modelled
		// cause, escalation and de-escalation, demands, censorship and a save round trip on a probe.
		const FKodOpinionRegistry* Live = ViewModel->GetOpinionRegistry();
		const FKodOpinionView V = Live ? Live->View() : FKodOpinionView();
		bool bOk = PackageStep(TEXT("KodOpinionCheck"), TEXT("opinion state"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Regions.Num() == 4
			&& V.People == 6760000 && V.Groups.Num() == 7 && V.Conditions.Num() == 6 && V.Satisfaction > 0 && V.Legitimacy > 0);
		FKodOpinionRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("create"), Probe.Create(1936) && Probe.View().Outlets.Num() == 4);
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("realism"), !Probe.TriggerEvent(FKodOpinionRegistry::Recession)
			&& Probe.GetMessage().ToString().Contains(TEXT("Sandbox")), Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("censorship"), Probe.SetPressFreedom(FKodOpinionRegistry::Censored)
			&& Probe.FoundOutlet(TEXT("Freie Stimme"), FKodOpinionRegistry::Newspaper, 100, -500, false) == 0
			&& Probe.View().Trust < V.Trust && Probe.SetPressFreedom(FKodOpinionRegistry::Free), Probe.GetMessage());
		// Bad living conditions for the workers: a strike from a modelled cause.
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("sandbox"), Probe.SetMode(1)
			&& Probe.SetCondition(FKodOpinionRegistry::Wages, 100, TEXT("Probe")) && Probe.SetCondition(FKodOpinionRegistry::Prices, 100, TEXT("Probe")), Probe.GetMessage());
		const FKodOpinionView Angry = Probe.View();
		const FKodOpinionProtest* Existing = Angry.ActiveProtestOf(1);
		const uint32 Strike = Existing ? Existing->Id : Probe.StartProtest(1, 1, FKodOpinionRegistry::Strike);
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("strike"), Strike != 0, Probe.GetMessage());
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("save"), Probe.SaveState(Bytes));
		int32 Peak = 0;
		for (int32 Step = 1937; bOk && Step <= 1950; ++Step)
		{
			bOk = Probe.SyncToYear(Step);
			const FKodOpinionView YearView = Probe.View();
			if (const FKodOpinionProtest* P = YearView.FindProtest(Strike))
			{
				Peak = FMath::Max(Peak, P->Peak);
			}
		}
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("escalation"), Peak >= 2, Probe.GetMessage());
		// Repression lowers the level at once (de-escalation), if the strike still runs.
		const FKodOpinionView Late = Probe.View();
		const FKodOpinionProtest* Now = Late.FindProtest(Strike);
		const bool bActive = Now && Now->IsActive();
		const int32 Level = Now ? Now->Level : 0;
		bool bDown = Now && (!bActive || Probe.Repress(Strike));
		if (bDown && bActive)
		{
			const FKodOpinionView After = Probe.View();
			bDown = After.FindProtest(Strike) && After.FindProtest(Strike)->Level == Level - 1;
		}
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("de-escalation"), bDown, Probe.GetMessage());
		const FKodOpinionView Demanding = Probe.View();
		const FKodOpinionDemand* Open = Demanding.Demands.FindByPredicate([](const FKodOpinionDemand& D) { return D.State == 0; });
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("demand"), Open && Probe.GrantDemand(Open->Id), Probe.GetMessage());
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodOpinionCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodOpinionView Back = Probe.View();
			bOk = PackageStep(TEXT("KodOpinionCheck"), TEXT("loaded state"), Back.Year == 1936 && Back.Mode == 1 && Back.Errors == 0
				&& Back.FindProtest(Strike) && Back.FindProtest(Strike)->IsActive());
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodOpinionCheck: %d groups, satisfaction %d, legitimacy %d, %d protests in %d, peak %d, demand, censorship, save/load"),
				V.Groups.Num(), V.Satisfaction, V.Legitimacy, V.ActiveProtests, V.Year, Peak);
		}
		Checks.Record(TEXT("KodOpinionCheck"), bOk);
	}
	// F-25 (#35): environment, climate and agriculture; the example state starts in the game
	// year, simulates one year (seeded weather) per game year and travels with the game save.
	if (!ViewModel->AttachEnvironment(MakeShared<FKodEnvironmentRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Environment registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodEnvironmentCheck")))
	{
		// Packaged-game check of F-25: the game's environment, epoch rules, seeded weather, a
		// harvest shock that lowers the market supply and raises the grain price (F-16 probe
		// markets, check data), an exhausted deposit and a save round trip on probes.
		const FKodEnvironmentRegistry* Live = ViewModel->GetEnvironmentRegistry();
		const FKodEnvironmentView V = Live ? Live->View() : FKodEnvironmentView();
		bool bOk = PackageStep(TEXT("KodEnvironmentCheck"), TEXT("environment state"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Regions.Num() == 4
			&& V.Regions[0].Months.Num() == 12 && V.Forecast > 0 && V.Deposits.Num() == 5);
		FKodEnvironmentRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("create"), Probe.Create(1936) && Probe.View().Emissions == 8370 && Probe.View().Cropland == 740000);
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("realism"), Probe.TriggerDisaster(1, FKodEnvironmentRegistry::Drought, 500, TEXT("Probe")) == 0
			&& Probe.GetMessage().ToString().Contains(TEXT("Sandbox")), Probe.GetMessage());
		FKodEnvironmentRegistry Early;
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("epoch"), Early.Create(1900) && !Early.SetFertiliser(1, 100)
			&& Early.GetMessage().ToString().Contains(TEXT("1913")), Early.GetMessage());
		// The same seed brings the same weather.
		FKodEnvironmentRegistry Twin;
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("seeded weather"), Twin.Create(1936) && Twin.SyncToYear(1940) && Probe.SyncToYear(1940)
			&& Twin.View().Harvest == Probe.View().Harvest && Twin.View().Regions[1].Months[6].Temperature == Probe.View().Regions[1].Months[6].Temperature);
		// Harvest shock: drought in every region of the shocked probe.
		FKodEnvironmentRegistry Normal, Shocked;
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("sandbox"), Normal.Create(1936) && Shocked.Create(1936) && Normal.SetMode(1) && Shocked.SetMode(1));
		for (uint32 Region = 1; bOk && Region <= 4; ++Region)
		{
			bOk = PackageStep(TEXT("KodEnvironmentCheck"), TEXT("drought"), Shocked.TriggerDisaster(Region, FKodEnvironmentRegistry::Drought, 600, TEXT("Probe")) != 0, Shocked.GetMessage());
		}
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("harvest"), Normal.AdvanceYear(FKodEnvironmentRegistry::SeedOf(1937)) && Shocked.AdvanceYear(FKodEnvironmentRegistry::SeedOf(1937)));
		const int64 GrainNormal = Normal.MonthlySupply(FKodEnvironmentRegistry::Grain);
		const int64 GrainShocked = Shocked.MonthlySupply(FKodEnvironmentRegistry::Grain);
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("supply"), GrainShocked > 0 && GrainShocked * 2 < GrainNormal);
		auto PriceAfter = [](const FKodEnvironmentRegistry& Env, int64& Stock, int64& Price)
		{
			FKodMarketRegistry Markets;
			const uint32 Polity = 990001, Market = 990101;
			bool bMarket = Markets.Create() && Markets.OpenMarkets(Polity, {FKodMarketSeed{Market, TEXT("Prüfmarkt")}}, 1937) == 1
				&& Markets.Seed(Market, FKodEnvironmentRegistry::MarketGrain, 25000) && Env.SupplyMarket(Markets, Market) > 0
				&& Markets.Demand(Market, FKodEnvironmentRegistry::MarketGrain, 30000, KodMkt::Households) && Markets.ClearPeriod();
			const FKodMarketView M = Markets.View(Polity, Market);
			const FKodCommoditySituation* Grain = M.Situation(FKodEnvironmentRegistry::MarketGrain);
			bMarket = bMarket && Grain;
			Stock = Grain ? static_cast<int64>(Grain->Stock) : 0;
			Price = Grain ? Grain->Price : 0;
			return bMarket;
		};
		int64 StockNormal = 0, PriceNormal = 0, StockShocked = 0, PriceShocked = 0;
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("market"), PriceAfter(Normal, StockNormal, PriceNormal) && PriceAfter(Shocked, StockShocked, PriceShocked)
			&& StockShocked < StockNormal && PriceShocked > PriceNormal);
		// The old copper mine runs out in 1937.
		const FKodEnvironmentView After = Normal.View();
		const FKodEnvDeposit* Copper = After.Deposits.FindByPredicate([](const FKodEnvDeposit& D) { return D.Kind == FKodEnvironmentRegistry::Copper; });
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("exhausted"), Copper && Copper->bExhausted && Copper->Reserve == 0 && After.ExhaustedDeposits == 1);
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("save"), Normal.SaveState(Bytes) && Normal.SetIrrigation(1, 300));
		TFunction<void()> Restore = bOk ? Normal.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodEnvironmentCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodEnvironmentView Back = Normal.View();
			bOk = PackageStep(TEXT("KodEnvironmentCheck"), TEXT("loaded state"), Back.Year == 1937 && Back.Mode == 1 && Back.Errors == 0 && Back.Regions[0].Irrigation == 0);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodEnvironmentCheck: %d regions in %d, forecast %lld t, grain %lld/%lld t, price %lld/%lld, exhausted deposit, save/load"),
				V.Regions.Num(), V.Year, V.Forecast, GrainNormal, GrainShocked, PriceNormal, PriceShocked);
		}
		Checks.Record(TEXT("KodEnvironmentCheck"), bOk);
	}
	// F-26 (#36): research, inventions and knowledge transfer; the example country starts in
	// the game year, simulates one year per game year and travels with the game save.
	if (!ViewModel->AttachResearch(MakeShared<FKodResearchRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Research registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodResearchCheck")))
	{
		// Packaged-game check of F-26: the game's research, prerequisites, refused cycles, early
		// invention (alternative history), no patents before 1474, seeded progress, a licence
		// and a save round trip on probes.
		const FKodResearchRegistry* Live = ViewModel->GetResearchRegistry();
		const FKodResearchView V = Live ? Live->View() : FKodResearchView();
		bool bOk = PackageStep(TEXT("KodResearchCheck"), TEXT("research state"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Total == 43
			&& V.Slots == 3 && V.Foreign.Num() == 3 && V.Kinds.Num() == 6);
		FKodResearchRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("create"), Probe.Create(1936) && Probe.View().Active == 3 && Probe.View().OwnPatents == 1
			&& Probe.View().ForeignPatents == 3 && Probe.View().Known == 30);
		const FKodResearchView P = Probe.View();
		const FKodResTech* Ai = P.FindKey(TEXT("ai"));
		const FKodResTech* Writing = P.FindKey(TEXT("writing"));
		const FKodResTech* Computer = P.FindKey(TEXT("computer"));
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("catalogue"), Ai && Writing && Computer && Ai->Status == FKodResearchRegistry::Locked
			&& Computer->Status == FKodResearchRegistry::Available && Computer->PatentHolder > 0);
		// Unlocking needs the prerequisites.
		const uint32 Lab = bOk ? Probe.FoundInstitution(TEXT("Prüflabor"), FKodResearchRegistry::IndustrialLab) : 0;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("prerequisites"), Lab != 0 && !Probe.StartResearch(Lab, Ai->Id)
			&& Probe.GetMessage().ToString().Contains(TEXT("Voraussetzungen")), Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("realism"), !Probe.GrantTechnology(Ai->Id) && Probe.GetMessage().ToString().Contains(TEXT("Sandbox")), Probe.GetMessage());
		// A licence bypasses the foreign patent.
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("licence"), Probe.BuyLicence(Computer->Id)
			&& Probe.View().FindTech(Computer->Id)->Status == FKodResearchRegistry::Known && Probe.View().Licences > 0, Probe.GetMessage());
		// No cycles in the prerequisite graph, even in the sandbox.
		const uint32 Telescope = bOk && Probe.SetMode(1) ? Probe.AddTechnology(TEXT("telescope"), TEXT("Fernrohr"), FKodResearchRegistry::Basics, 1608, 500, {Writing->Id}, -1, true) : 0;
		const uint32 Microscope = Telescope ? Probe.AddTechnology(TEXT("microscope"), TEXT("Mikroskop"), FKodResearchRegistry::Medicine, 1620, 500, {Telescope}, -1, false) : 0;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("cycle"), Microscope != 0 && !Probe.SetPrerequisites(Telescope, {Microscope})
			&& Probe.GetMessage().ToString().Contains(TEXT("Kreis")), Probe.GetMessage());
		// Alternative history: early invention with the prerequisites known, at a surcharge.
		FKodResearchRegistry Early;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("early invention"), Early.Create(476)
			&& Early.View().Technologies.ContainsByPredicate([](const FKodResTech& T) { return T.Status == FKodResearchRegistry::Researching && T.Early > 0 && T.Surcharge > 0; }));
		FKodResearchRegistry Medieval;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("no patents before 1474"), Medieval.Create(1400) && Medieval.SyncToYear(1460) && Medieval.View().Patents.Num() == 0);
		// The same game years bring the same progress.
		FKodResearchRegistry Twin, Other;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("seeded progress"), Twin.Create(1936) && Other.Create(1936) && Twin.SyncToYear(1945) && Other.SyncToYear(1945)
			&& Twin.View().Known == Other.View().Known && Twin.View().Known > 30 && Twin.View().Spent == Other.View().Spent);
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("save"), Twin.SaveState(Bytes) && Twin.SetBudget(1500));
		TFunction<void()> Restore = bOk ? Twin.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodResearchCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodResearchView Back = Twin.View();
			bOk = PackageStep(TEXT("KodResearchCheck"), TEXT("loaded state"), Back.Year == 1945 && Back.Budget == 1000 && Back.Errors == 0 && Back.Known == Other.View().Known);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodResearchCheck: %d of %d technologies in %d, %d slots, %lld points, %d own and %d foreign patents, licence, no cycle, save/load"),
				V.Known, V.Total, V.Year, V.Slots, V.Points, V.OwnPatents, V.ForeignPatents);
		}
		Checks.Record(TEXT("KodResearchCheck"), bOk);
	}
	// F-28 (#38): treaties, alliances and international organizations; the example world starts
	// in the game year, simulates one year per game year and travels with the game save.
	if (!ViewModel->AttachTreaty(MakeShared<FKodTreatyRegistry>()))
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Treaty registry could not be created: %s"), *FKodSimulationHandle::LastError());
	}
	if (Checks.IsRequested(TEXT("KodTreatyCheck")))
	{
		// Packaged-game check of F-28: the game's treaties, ratification before entry into force,
		// expiring clauses, documented breaches with and without arbitration that act on
		// relations, epoch rules and a save round trip on probes.
		const FKodTreatyRegistry* Live = ViewModel->GetTreatyRegistry();
		const FKodTreatyView V = Live ? Live->View() : FKodTreatyView();
		bool bOk = PackageStep(TEXT("KodTreatyCheck"), TEXT("treaty state"), Live && V.Error.IsEmpty() && V.Errors == 0 && V.Parties.Num() == 5
			&& V.InForce == 3 && V.Awaiting == 1 && V.Drafts == 1);
		FKodTreatyRegistry Probe;
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("create"), Probe.Create(1936) && Probe.View().Organizations.Num() == 2 && Probe.View().Alliances == 1);
		const FKodTreatyView P = Probe.View();
		const FKodTrTreaty* Draft = P.FindTitle(TEXT("Handelsabkommen mit der Ostmark"));
		const FKodTrTreaty* Trade = P.FindTitle(TEXT("Handelsabkommen mit dem Westbund"));
		const FKodTrTreaty* Pact = P.FindTitle(TEXT("Nichtangriffspakt mit dem Nordreich"));
		const FKodTrTreaty* South = P.FindTitle(TEXT("Bündnis des Südens"));
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("fixture"), Draft && Trade && Pact && South && Draft->Status == FKodTreatyRegistry::Draft
			&& Trade->Status == FKodTreatyRegistry::InForce && South->Clauses.Num() == 2 && South->Clauses[1].bEnded);
		// Proposed is not in force: the own ratification is still needed.
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("propose"), Probe.Propose(Draft->Id) && Probe.View().FindTreaty(Draft->Id)->Status == FKodTreatyRegistry::Ratifying
			&& Probe.View().InForce == 3, Probe.GetMessage());
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("ratify"), Probe.Ratify(Draft->Id, true) && Probe.View().FindTreaty(Draft->Id)->Status == FKodTreatyRegistry::InForce
			&& Probe.View().InForce == 4, Probe.GetMessage());
		// Arbitration keeps the pact; a breach without it voids the alliance and costs opinion.
		const uint32 North = Pact ? Pact->Parties[1] : 0;
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("arbitrated breach"), Probe.Breach(Pact->Id, North) && Probe.View().FindTreaty(Pact->Id)->Status == FKodTreatyRegistry::InForce
			&& Probe.View().BreachList.Num() == 2 && Probe.View().BreachList.Last().bArbitrated, Probe.GetMessage());
		const uint32 Ally = South ? South->Parties[1] : 0;
		const int32 Before = Probe.View().FindParty(Ally) ? Probe.View().FindParty(Ally)->Opinion : 0;
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("breach"), Probe.Breach(South->Id, Probe.View().Own) && Probe.View().FindTreaty(South->Id)->Status == FKodTreatyRegistry::Broken
			&& Probe.View().FindParty(Ally)->Opinion < Before && Probe.View().Alliances == 0, Probe.GetMessage());
		// The trade agreement of 1933 for five years expires in 1938.
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("expiry"), Probe.SyncToYear(1938) && Probe.View().FindTreaty(Trade->Id)->Status == FKodTreatyRegistry::Expired);
		FKodTreatyRegistry Early;
		const uint32 Old = Early.Create(1800) ? Early.DraftTreaty(TEXT("Münzvertrag"), {Early.View().Own, 2u}, 5) : 0;
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("epoch"), Old != 0 && Early.View().Organizations.Num() == 0
			&& !Early.AddClause(Old, FKodTreatyRegistry::CommonCurrency, 0, 0) && Early.GetMessage().ToString().Contains(TEXT("Epoche")), Early.GetMessage());
		TArray<uint8> Bytes;
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("save"), Probe.SaveState(Bytes) && Probe.SetMode(1));
		TFunction<void()> Restore = bOk ? Probe.PrepareRestore(&Bytes) : TFunction<void()>();
		bOk = bOk && PackageStep(TEXT("KodTreatyCheck"), TEXT("load"), static_cast<bool>(Restore));
		if (bOk)
		{
			Restore();
			const FKodTreatyView Back = Probe.View();
			bOk = PackageStep(TEXT("KodTreatyCheck"), TEXT("loaded state"), Back.Year == 1938 && Back.Mode == 0 && Back.Errors == 0 && Back.BreachList.Num() == 3);
		}
		if (bOk)
		{
			UE_LOG(LogKodSimulation, Display, TEXT("KodTreatyCheck: %d treaties in force, %d awaiting, %d alliances, %d organizations in %d; ratification, expiry, breach, epoch, save/load"),
				V.InForce, V.Awaiting, V.Alliances, V.Organizations.Num(), V.Year);
		}
		Checks.Record(TEXT("KodTreatyCheck"), bOk);
	}
	// F-42 (#52): the player's preferences, shortcuts, tutorial and notifications
	// (Saved/KingsOfDawn/settings.kodux), applied before the first frame.
	{
		const TSharedRef<FKodUxRegistry> Ux = MakeShared<FKodUxRegistry>();
		if (Ux->Create())
		{
			Ux->ApplyToApp(false);
			ViewModel->SetUxRegistry(Ux);
			// Messages of the registries become notifications (category switches in the settings).
			const TWeakPtr<FKodUxRegistry> WeakUx = Ux;
			const TWeakPtr<FKodAtlasViewModel> WeakModel = ViewModel;
			auto Hook = [WeakUx, WeakModel](auto* Registry, uint8 Category)
			{
				if (!Registry)
				{
					return;
				}
				const TSharedRef<FString> Last = MakeShared<FString>();
				Registry->OnChanged().AddLambda([WeakUx, WeakModel, Registry, Category, Last]()
				{
					const FString Text = Registry->GetMessage().ToString();
					if (Text == *Last)
					{
						return;
					}
					*Last = Text;
					const TSharedPtr<FKodUxRegistry> U = WeakUx.Pin();
					const TSharedPtr<FKodAtlasViewModel> M = WeakModel.Pin();
					if (U && !Text.IsEmpty())
					{
						const FKodGameRegistry* G = M ? M->GetGameRegistry() : nullptr;
						const int64 Date = G && G->IsValid() ? FKodUxRegistry::EncodeDate(G->View().Year, G->View().Month, G->View().Day) : 0;
						U->Notify(Category, FText::FromString(Text), Date);
					}
				});
			};
			Hook(ViewModel->GetGameRegistry(), 0);
			Hook(ViewModel->GetDiplomacyRegistry(), 1);
			Hook(ViewModel->GetMarketRegistry(), 2);
			Hook(ViewModel->GetFirmRegistry(), 2);
			Hook(ViewModel->GetCurrencyRegistry(), 2);
			Hook(ViewModel->GetBudgetRegistry(), 2);
			Hook(ViewModel->GetSettlementRegistry(), 3);
			Hook(ViewModel->GetNetworkRegistry(), 3);
		}
	}
	ViewModel->SetHighlightPolity(HighlightPolity);
	UpdateTexture();
	ChangedHandle = ViewModel->OnChanged().AddUObject(this, &UKodAtlasViewSubsystem::UpdateTexture);

	TSharedRef<SKodAtlasPanel> Panel = SNew(SKodAtlasPanel).ViewModel(ViewModel).MapBrush(&MapBrush);
	// Packaged-game checks: -KodAtlasMode=terrain|climate|economy (GEBCO / Köppen / country layer staged and loaded).
	FString MapModeArg;
	if (FParse::Value(FCommandLine::Get(), TEXT("KodAtlasMode="), MapModeArg) && MapModeArg.Equals(TEXT("terrain"), ESearchCase::IgnoreCase))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::Terrain);
	}
	else if (MapModeArg.Equals(TEXT("climate"), ESearchCase::IgnoreCase))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::Climate);
	}
	else if (MapModeArg.Equals(TEXT("economy"), ESearchCase::IgnoreCase))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::Economy);
	}
	else if (MapModeArg.Equals(TEXT("culture"), ESearchCase::IgnoreCase))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::Culture);
	}
	else if (MapModeArg.Equals(TEXT("admin"), ESearchCase::IgnoreCase))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::Admin);
	}
	else if (MapModeArg.Equals(TEXT("states"), ESearchCase::IgnoreCase) || (MapModeArg.IsEmpty() && (bSymbolCheckReady || bCurrencyCheckReady || bNetworkCheck || bDiplomacyCheck)))
	{
		ViewModel->SetMapMode(EKodAtlasMapMode::States);
	}
	// Packaged-game checks of zoom LOD: -KodAtlasZoom=8 -KodAtlasLon=12.5 -KodAtlasLat=41.9
	double StartZoom = 1.0, Lon = 0.0, Lat = 0.0;
	if (FParse::Value(FCommandLine::Get(), TEXT("KodAtlasZoom="), StartZoom))
	{
		FParse::Value(FCommandLine::Get(), TEXT("KodAtlasLon="), Lon);
		FParse::Value(FCommandLine::Get(), TEXT("KodAtlasLat="), Lat);
		Panel->SetMapView(StartZoom, FVector2D((Lon + 180.0) / 360.0, (90.0 - Lat) / 180.0));
	}
	if (Checks.IsRequested(TEXT("KodPersonCheck")))
	{
		Panel->SetPersonEditorOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodDynastyCheck")))
	{
		Panel->SetDynastyOpen(true);
		// -KodDynastyTab=1 shows Erbfolge with the succession preview, 2 the biography.
		int32 Tab = 0;
		if (FParse::Value(FCommandLine::Get(), TEXT("KodDynastyTab="), Tab) && Tab == 1)
		{
			Panel->SimulateDynastySuccession();
		}
		else
		{
			Panel->SetDynastyTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		}
	}
	if (Checks.IsRequested(TEXT("KodElectionsCheck")))
	{
		Panel->SetElectionsOpen(true);
		// -KodElectionsTab=1 shows the parties, 2 the polls; -KodElectionsConfig the electoral law;
		// -KodElectionsCoalition proposes Volkspartei, Bauernbund and Nationale Sammlung.
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodElectionsTab="), Tab);
		if (FParse::Param(FCommandLine::Get(), TEXT("KodElectionsCoalition")))
		{
			Panel->ToggleCoalitionPartner(2);
			Panel->ToggleCoalitionPartner(4);
			Panel->ToggleCoalitionPartner(5);
			Panel->FormCoalition();
		}
		Panel->SetElectionsTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		Panel->SetElectionsConfig(FParse::Param(FCommandLine::Get(), TEXT("KodElectionsConfig")));
	}
	if (Checks.IsRequested(TEXT("KodJusticeCheck")))
	{
		Panel->SetJusticeOpen(true);
		// -KodJusticeTab=1 shows the rights, 2 the police; -KodJusticeReform the reform;
		// -KodJusticeChallenge challenges the first rule in conflict with the constitution.
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodJusticeTab="), Tab);
		Panel->SetJusticeTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		Panel->SetJusticeReform(FParse::Param(FCommandLine::Get(), TEXT("KodJusticeReform")));
		if (FParse::Param(FCommandLine::Get(), TEXT("KodJusticeChallenge")))
		{
			Panel->OpenJusticeRemedies();
			Panel->ChallengeJusticeRule();
		}
	}
	if (Checks.IsRequested(TEXT("KodCultureCheck")))
	{
		Panel->SetCultureOpen(true);
		// -KodCultureTab=1 shows the religions, 2 the languages; -KodCultureEdit "Sprache bearbeiten";
		// -KodCultureHolidays the holidays.
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodCultureTab="), Tab);
		Panel->SetCultureTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		if (FParse::Param(FCommandLine::Get(), TEXT("KodCultureEdit")))
		{
			Panel->EditCultureLanguage();
		}
		Panel->SetCultureHolidays(FParse::Param(FCommandLine::Get(), TEXT("KodCultureHolidays")));
	}
	if (Checks.IsRequested(TEXT("KodWelfareCheck")))
	{
		Panel->SetWelfareOpen(true);
		// -KodWelfareTab=1 shows health, 2 pensions; -KodWelfareBudget "Sozialbudget ändern".
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodWelfareTab="), Tab);
		Panel->SetWelfareTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		Panel->SetWelfareBudgetOpen(FParse::Param(FCommandLine::Get(), TEXT("KodWelfareBudget")));
	}
	if (Checks.IsRequested(TEXT("KodOpinionCheck")))
	{
		Panel->SetOpinionOpen(true);
		// -KodOpinionTab=1 shows the media, 2 the unrest; -KodOpinionDemands "Forderungen";
		// -KodOpinionEvents "Ereignisse".
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodOpinionTab="), Tab);
		Panel->SetOpinionTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		Panel->SetOpinionDemandsOpen(FParse::Param(FCommandLine::Get(), TEXT("KodOpinionDemands")));
		Panel->SetOpinionEventsOpen(FParse::Param(FCommandLine::Get(), TEXT("KodOpinionEvents")));
	}
	if (Checks.IsRequested(TEXT("KodEnvironmentCheck")))
	{
		Panel->SetEnvironmentOpen(true);
		// -KodEnvironmentTab=1 shows the climate, 2 the resources; -KodEnvironmentPlan "Maßnahmen planen".
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodEnvironmentTab="), Tab);
		Panel->SetEnvironmentTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		Panel->SetEnvironmentPlanOpen(FParse::Param(FCommandLine::Get(), TEXT("KodEnvironmentPlan")));
	}
	if (Checks.IsRequested(TEXT("KodResearchCheck")))
	{
		Panel->SetResearchOpen(true);
		// -KodResearchTab=1 shows the institutes, 2 the patents; -KodResearchField=0..3 the field.
		int32 Field = 1;
		FParse::Value(FCommandLine::Get(), TEXT("KodResearchField="), Field);
		Panel->SetResearchField(static_cast<uint8>(FMath::Clamp(Field, 0, 3)));
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodResearchTab="), Tab);
		Panel->SetResearchTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
	}
	if (Checks.IsRequested(TEXT("KodTreatyCheck")))
	{
		Panel->SetTreatyOpen(true);
		// -KodTreatyTab=1 shows the alliances, 2 the organizations; -KodTreatyPicker=1|2 the clause or party list.
		int32 Tab = 0;
		FParse::Value(FCommandLine::Get(), TEXT("KodTreatyTab="), Tab);
		Panel->SetTreatyTab(static_cast<uint8>(FMath::Clamp(Tab, 0, 2)));
		int32 Picker = 0;
		if (FParse::Value(FCommandLine::Get(), TEXT("KodTreatyPicker="), Picker) && Picker > 0)
		{
			const FKodTreatyView TV = ViewModel->GetTreatyRegistry()->View();
			if (const FKodTrTreaty* Draft = TV.FindTitle(TEXT("Handelsabkommen mit der Ostmark")))
			{
				Panel->SelectTreaty(Draft->Id);
			}
			Panel->SetTreatyPicker(static_cast<uint8>(FMath::Clamp(Picker, 1, 2)));
		}
	}
	if (Checks.IsRequested(TEXT("KodConstitutionCheck")))
	{
		Panel->SetConstitutionOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodAdministrationCheck")))
	{
		Panel->SetAdministrationOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodLegislationCheck")))
	{
		Panel->SetLegislationOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodBudgetCheck")))
	{
		Panel->SetBudgetOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodPopulationCheck")))
	{
		Panel->SetPopulationOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodMarketCheck")))
	{
		Panel->SetMarketOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodSettlementCheck")))
	{
		Panel->SetSettlementOpen(true);
	}
	if (Checks.IsRequested(TEXT("KodFirmCheck")))
	{
		Panel->SetFirmOpen(true);
	}
	if (bCurrencyCheckReady)
	{
		Panel->SetCurrencyOpen(true);
	}
	if (bNetworkCheck)
	{
		Panel->SetNetworkOpen(true);
	}
	if (bDiplomacyCheck)
	{
		Panel->SetDiplomacyOpen(true);
	}
	if (bAiCheck)
	{
		Panel->SetAiOpen(true);
		Panel->SetAiTab(1, 3);
	}
	if (bGameCheck && !bAiCheck)
	{
		Panel->SetGameOpen(true);
	}
	// Real-time driver: the clock runs on the core ticker; the atlas year follows the game.
	{
		TWeakPtr<FKodAtlasViewModel> WeakVM = ViewModel;
		GameTicker = FTSTicker::GetCoreTicker().AddTicker(FTickerDelegate::CreateLambda([WeakVM](float Delta)
		{
			const TSharedPtr<FKodAtlasViewModel> VM = WeakVM.Pin();
			FKodGameRegistry* Game = VM ? VM->GetGameRegistry() : nullptr;
			if (Game && Game->Tick(Delta) > 0 && Game->View().Year != VM->GetYear())
			{
				VM->SetYear(Game->View().Year);
			}
			return true;
		}));
	}
	Screen = Panel;
	Viewport->AddViewportWidgetContent(Screen.ToSharedRef(), 5);
	PC->SetShowMouseCursor(true);
	FInputModeUIOnly Mode;
	Mode.SetWidgetToFocus(Panel);
	PC->SetInputMode(Mode);
	UE_LOG(LogKodSimulation, Display, TEXT("Atlas view shown: %s, %u polities, %u owned cells, %u overlaps"),
		*FKodAtlasViewModel::YearLabel(ViewModel->GetYear()), ViewModel->GetYearInfo().Polities, ViewModel->GetYearInfo().OwnedCells, ViewModel->GetYearInfo().ConflictCells);

	FinishChecks();
	return true;
}

void UKodAtlasViewSubsystem::UpdateTexture()
{
	if (ViewModel.IsValid())
	{
		KodUpdateMapTexture(*ViewModel, MapTexture, MapBrush);
	}
}

void UKodAtlasViewSubsystem::Hide()
{
	if (Screen.IsValid() && GetLocalPlayer() && GetLocalPlayer()->ViewportClient)
	{
		GetLocalPlayer()->ViewportClient->RemoveViewportWidgetContent(Screen.ToSharedRef());
	}
	Screen.Reset();
	if (GameTicker.IsValid())
	{
		FTSTicker::RemoveTicker(GameTicker);
		GameTicker.Reset();
	}
	if (ViewModel.IsValid())
	{
		ViewModel->OnChanged().Remove(ChangedHandle);
	}
}

void UKodAtlasViewSubsystem::Deinitialize()
{
	Hide();
	ViewModel.Reset();
	MapTexture = nullptr;
	Super::Deinitialize();
}
