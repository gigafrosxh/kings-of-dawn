// F-02 historical atlas screen (#12): political map plus "Historischer Atlas" panel.
#pragma once

#include "CoreMinimal.h"
#include "KodUxRegistry.h"
#include "Widgets/SCompoundWidget.h"
#include "Styling/SlateBrush.h"
#include "Widgets/SLeafWidget.h"
#include "Widgets/Layout/SBox.h"
#include "KodAtlas.h"
#include "UObject/StrongObjectPtr.h"

class FKodAtlasViewModel;
class SVerticalBox;
class UTexture2D;
struct FSlateBrush;
enum class EKodCurrencyRegime : uint8;

/** Map click: UV of the clicked point on the whole world map (0..1, v = 0 at 90° N). */
DECLARE_DELEGATE_OneParam(FOnKodAtlasMapClicked, FVector2D /*UV*/);
DECLARE_DELEGATE_OneParam(FOnKodAtlasMapHovered, FVector2D /*UV*/);

/**
 * Draws the world map texture (2:1) with zoom (mouse wheel, up to 16x) and pan
 * (drag), and reports clicks as world UV (#86).
 */
class KINGSOFDAWNSIMULATION_API SKodAtlasMap : public SLeafWidget
{
public:
	SLATE_BEGIN_ARGS(SKodAtlasMap) {}
		SLATE_ARGUMENT(const FSlateBrush*, Brush)
		/** Source of zoom LOD detail renders (F-03); none = base image only. */
		SLATE_ARGUMENT(TSharedPtr<FKodAtlasViewModel>, ViewModel)
		SLATE_EVENT(FOnKodAtlasMapClicked, OnMapClicked)
		SLATE_EVENT(FOnKodAtlasMapHovered, OnMapHovered)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs);
	virtual int32 OnPaint(const FPaintArgs& Args, const FGeometry& Geometry, const FSlateRect& Culling, FSlateWindowElementList& Out, int32 LayerId, const FWidgetStyle& Style, bool bParentEnabled) const override;
	virtual FVector2D ComputeDesiredSize(float) const override { return FVector2D(800.0, 400.0); }
	virtual FReply OnMouseButtonDown(const FGeometry& Geometry, const FPointerEvent& Event) override;
	virtual FReply OnMouseButtonUp(const FGeometry& Geometry, const FPointerEvent& Event) override;
	virtual FReply OnMouseMove(const FGeometry& Geometry, const FPointerEvent& Event) override;
	virtual FReply OnMouseWheel(const FGeometry& Geometry, const FPointerEvent& Event) override;

	/** Zoom factor (1 = whole world) and view centre in world UV. */
	void SetView(double InZoom, const FVector2D& InCenter);
	double GetZoom() const { return Zoom; }
	FVector2D GetCenter() const { return Center; }

	/** World UV under a local position for the given view, or (-1,-1) outside the map. */
	static FVector2D UvAtLocal(const FVector2D& LocalSize, const FVector2D& Local, double Zoom, const FVector2D& Center);
	/** Simulation cell under a local position at zoom 1 (row 0 = south), INDEX_NONE outside. */
	static int32 CellAtLocal(const FVector2D& LocalSize, const FVector2D& Local, int32 Cols, int32 Rows);
	/** Zooms to a polity's polygon bounds, keeping antimeridian-spanning states visible. */
	void FocusRegion(const FVector2D& CenterUV, const FVector2D& ExtentUV);
	/** Zoom LOD (F-03): drops the detail image (map content changed) and requests a new one. */
	void InvalidateDetail();
	/** Renders the detail image for the current view now; false when the base image suffices. */
	bool UpdateDetailNow();
	bool HasDetail() const { return bDetailValid; }
	const FKodAtlasWindow& GetDetailWindow() const { return DetailWin; }

private:
	void RequestDetail();
	/** Visible part of the world in UV for a widget size and zoom (map fills the widget). */
	static FVector2D Span(const FVector2D& LocalSize, double Zoom);
	void ClampView(const FVector2D& LocalSize);
	mutable FVector2D LastSize = FVector2D(800.0, 400.0);
	const FSlateBrush* Brush = nullptr;
	mutable FSlateBrush ViewBrush;
	double Zoom = 1.0;
	FVector2D Center = FVector2D(0.5, 0.5);
	bool bPressed = false;
	bool bDragged = false;
	FVector2D PressLocal = FVector2D::ZeroVector;
	FVector2D PressCenter = FVector2D::ZeroVector;
	FOnKodAtlasMapClicked OnMapClicked;
	FOnKodAtlasMapHovered OnMapHovered;
	TWeakPtr<FKodAtlasViewModel> ViewModel;
	mutable float LastScale = 1.f;
	TStrongObjectPtr<UTexture2D> DetailTexture;
	FSlateBrush DetailBrush;
	FKodAtlasWindow DetailWin;
	bool bDetailValid = false;
	TSharedPtr<class FActiveTimerHandle> DetailTimer;
};

class KINGSOFDAWNSIMULATION_API SKodAtlasPanel : public SCompoundWidget
{
public:
	/** Flag thumbnail of a polity (null when none). */
	const struct FSlateBrush* FlagThumb(uint32 Owner) const;
	/** Cache key of the flag thumbnail; contains the revision, empty without a flag. */
	FString FlagThumbKey(uint32 Owner) const;
	/** F-08 character editor (replaces the side panel in states mode while open). */
	void SetPersonEditorOpen(bool bOpen);
	bool IsPersonEditorOpen() const { return bPersonEditor; }
	/** Procedural portrait brush of a seed (null without a rendering Slate renderer). */
	const struct FSlateBrush* PortraitBrush(uint32 Seed) const;
	/** Visible profile lines of the character editor, for tests: Name, Geburtsjahr, Rolle, Loyalität, Charisma. */
	TArray<FText> GetPersonTexts() const;
	/** F-07 constitution panel (replaces the side panel in states mode while open). */
	void SetConstitutionOpen(bool bOpen);
	bool IsConstitutionOpen() const { return bConstitution; }
	/** Visible detail lines of the constitution panel, for tests: Staatsform, Legislative, Exekutive, Gerichte, Amtszeit. */
	TArray<FText> GetConstitutionTexts() const;
	/** F-12 ministries panel (replaces the side panel in states mode while open). */
	void SetAdministrationOpen(bool bOpen);
	bool IsAdministrationOpen() const { return bAdministration; }
	/** Visible indicator and detail lines of the ministries panel, for tests: Kapazität, Personal, Finanzierung, Steuern, Budget, Kasse. */
	TArray<FText> GetAdministrationTexts() const;
	/** F-10 legislation panel (replaces the side panel in states mode while open). */
	void SetLegislationOpen(bool bOpen);
	bool IsLegislationOpen() const { return bLegislation; }
	/** Visible detail lines of the legislation panel, for tests: Einkommensteuer, Mindestlohn, Schulpflicht, Wehrpflicht, Inkrafttreten. */
	TArray<FText> GetLegislationTexts() const;
	/** F-15 budget panel (replaces the side panel in states mode while open). */
	void SetBudgetOpen(bool bOpen);
	bool IsBudgetOpen() const { return bBudget; }
	/** Visible detail lines of the budget panel, for tests: Einnahmen, Ausgaben, Saldo, Staatsschuld, Schuldendienst. */
	TArray<FText> GetBudgetTexts() const;
	/** F-19 population panel (replaces the side panel in states mode while open). */
	void SetPopulationOpen(bool bOpen);
	bool IsPopulationOpen() const { return bPopulation; }
	/** Visible detail lines of the population panel, for tests: Einwohner, Geburtenrate, Sterberate, Nettozuwanderung, Urbanisierung. */
	TArray<FText> GetPopulationTexts() const;
	/** F-16 market panel (replaces the side panel in states mode while open). */
	void SetMarketOpen(bool bOpen);
	bool IsMarketOpen() const { return bMarket; }
	/** Visible detail lines of the market panel, for tests: Getreide, Stahl, Kohle (prices), Nachfrage, Lagerbestand of the selected commodity. */
	TArray<FText> GetMarketTexts() const;
	/** F-21 city building panel (replaces the side panel in states mode while open). */
	void SetSettlementOpen(bool bOpen);
	bool IsSettlementOpen() const { return bSettlement; }
	/** Visible detail lines of the city building panel, for tests: Stadt, Einwohner, Wohnraumauslastung, Baukapazität, Bauzeit. */
	TArray<FText> GetSettlementTexts() const;
	/** F-17 firms panel (replaces the side panel in states mode while open). */
	void SetFirmOpen(bool bOpen);
	bool IsFirmOpen() const { return bFirm; }
	void SetCurrencyOpen(bool bOpen);
	bool IsCurrencyOpen() const { return bCurrency; }
	/** F-22 transport, energy and water panel (replaces the side panel in states mode while open). */
	void SetNetworkOpen(bool bOpen);
	bool IsNetworkOpen() const { return bNetwork; }
	/** Detail values of the network panel's active tab, for tests (capacity/utility, bottleneck, costs). */
	TArray<FText> GetNetworkTexts() const;
	/** F-27 diplomacy panel (replaces the side panel in states mode while open). */
	void SetDiplomacyOpen(bool bOpen);
	bool IsDiplomacyOpen() const { return bDiplomacy; }
	/** Selects the diplomacy tab (0 relations, 1 negotiations, 2 embassies) and partner (0 = first). */
	void SetDiplomacyTab(uint8 Tab, uint32 Partner = 0);
	/** Detail values of the relations tab, for tests: Partner, Beziehung, Anerkennung, Handelsinteresse, Vertrauen, Verträge. */
	TArray<FText> GetDiplomacyTexts() const;
	/** F-35 autonomous states panel (replaces the side panel in states mode while open). */
	void SetAiOpen(bool bOpen);
	bool IsAiOpen() const { return bAiPanel; }
	/** Selects the AI tab (0 goals, 1 decisions, 2 debug) and state (0 = keep). */
	void SetAiTab(uint8 Tab, uint32 Polity = 0);
	/** Detail values of the goals tab, for tests: Staat, Ziel, Priorität, Budget, Nächste Entscheidung. */
	TArray<FText> GetAiTexts() const;
	/** F-39 game control panel (#49): mode, time and saves; replaces the side panel while open. */
	void SetGameOpen(bool bOpen);
	bool IsGameOpen() const { return bGamePanel; }
	/** Selects the game tab (0 game mode, 1 time, 2 saves). */
	void SetGameTab(uint8 Tab);
	/** Detail values of the time tab, for tests: Modus, Datum, Geschwindigkeit, Pause, Autosave. */
	TArray<FText> GetGameTexts() const;
	/** Visible detail lines of the firms panel, for tests: Unternehmen, Eigentümer, Beschäftigte, Kapazität, Gewinn. */
	TArray<FText> GetFirmTexts() const;
	/** F-42 settings panel (#52): tabs 0 Anzeige, 1 Bedienung, 2 Audio, 3 Barrierefreiheit; replaces the side panel. */
	void SetSettingsOpen(bool bOpen);
	bool IsSettingsOpen() const { return bSettings; }
	void SetSettingsTab(uint8 Tab);
	uint8 GetSettingsTab() const { return SettingsTab; }
	/** Draft of the open settings panel ("Einstellungen übernehmen" applies it). */
	FKodUxPrefs& GetSettingsDraft() { return SettingsDraft; }
	/** Details of the settings panel, for tests: Sprache, Auflösung, UI-Skalierung, Farbmodus, Tutorial. */
	TArray<FText> GetSettingsTexts() const;
	/** F-42 notification centre. */
	void SetNotesOpen(bool bOpen);
	bool IsNotesOpen() const { return bNotes; }
	/** F-42 command centre: search over windows, commands and states. */
	void SetSearchOpen(bool bOpen);
	bool IsSearchOpen() const { return bSearch; }
	void SetSearchText(const FString& Text);
	/** Labels of the current command centre results. */
	TArray<FText> GetSearchResults() const;
	bool RunSearchResult(int32 Index);
	/** F-38 statistics panel (#48): tabs 0 Weltvergleich, 1 Zeitreihen, 2 Ranglisten; replaces the side panel. */
	void SetStatsOpen(bool bOpen);
	bool IsStatsOpen() const { return bStats; }
	void SetStatsTab(uint8 Tab);
	uint8 GetStatsTab() const { return StatsTab; }
	/** Selected metric (kod-stats tag) of chart and ranking. */
	void SetStatsMetric(uint8 Metric);
	uint8 GetStatsMetric() const { return StatsMetric; }
	/** Real (deflated) and per-capita switches of the value view. */
	void SetStatsReal(bool bReal);
	void SetStatsPerCapita(bool bPerCapita);
	uint8 GetStatsViewTag() const;
	/** Period of chart and export in months (12, 60 or 240). */
	void SetStatsRange(int32 Months);
	int32 GetStatsRange() const { return StatsRange; }
	/** Focus state (0 = the player's state, else the first). */
	void SetStatsPolity(uint32 Polity);
	uint32 GetStatsPolity() const;
	void SetStatsDashboard(uint8 Dashboard);
	/** Adds or removes a comparison state (at most 5, kept in kod-stats). */
	void ToggleStatsCompare(uint32 Polity);
	/** Writes the comparison CSV (focus and comparison states, selected metric and view, period); returns the file path. */
	FString ExportStats();
	/** Details for tests: BIP, BIP pro Kopf, Inflation, Wachstum, Vergleich. */
	TArray<FText> GetStatsTexts() const;
	/** Known points of the chart lines (focus first). */
	int32 GetStatsChartPoints() const;
	/** F-09 dynasties panel (#19): tabs 0 Stammbaum, 1 Erbfolge, 2 Biografie; replaces the side panel. */
	void SetDynastyOpen(bool bOpen);
	bool IsDynastyOpen() const { return bDynasty; }
	void SetDynastyTab(uint8 Tab);
	uint8 GetDynastyTab() const { return DynastyTab; }
	/** Selected house (0 or unknown: the first house). */
	void SetDynastyHouse(uint32 House);
	uint32 GetDynastyHouse() const;
	/** Selected member (default: head of the house). */
	void SelectDynastyMember(uint32 Member);
	uint32 GetDynastyMember() const;
	/** Selected title (default: highest title of the head). */
	void SelectDynastyTitle(uint32 Title);
	uint32 GetDynastyTitle() const;
	/** "Nachfolge simulieren": shows what would happen if the holder of the selected title died now (no change). */
	void SimulateDynastySuccession();
	bool IsDynastyPreviewShown() const { return bDynastyPreview; }
	/** "Erbfolge ändern": the next succession law for the selected title. */
	bool CycleDynastyRule();
	/** "Titel zuweisen": grants the selected vacant title to the selected member. */
	bool GrantDynastyTitle();
	/** "Mitglied hinzufügen": a child of the selected member (and spouse) born in the current year; returns its id. */
	uint32 AddDynastyChild();
	/** The holder of the selected title abdicates. */
	bool AbdicateDynastyTitle();
	/** The selected adult becomes regent of the selected title's minor holder. */
	bool SetDynastyRegent();
	/** Details for tests: Haus, Oberhaupt, Erbfolge, Regent, Ansprüche. */
	TArray<FText> GetDynastyDetails() const;
	/** F-11 parties and elections panel (#21): tabs 0 Parlament, 1 Parteien, 2 Umfragen; replaces the side panel. */
	void SetElectionsOpen(bool bOpen);
	bool IsElectionsOpen() const { return bElections; }
	void SetElectionsTab(uint8 Tab);
	uint8 GetElectionsTab() const { return ElectionsTab; }
	/** Selected party (default: the strongest party of the parliament). */
	void SelectElectionsParty(uint32 Party);
	uint32 GetElectionsParty() const;
	/** "Partei gründen": a new party on the selected party's ideology; returns its id. */
	uint32 FoundElectionsParty();
	/** Moves the selected party's programme on an axis (within the ideology's range). */
	bool ShiftElectionsProgram(int32 Axis, int32 Delta);
	/** Next campaign step of the selected party (0, 25, 50, 75, 100 %). */
	bool StepElectionsCampaign();
	/** "Wahl ansetzen": holds an election now. */
	bool CallElection();
	/** Adds or removes a party from the coalition draft (the first leads). */
	void ToggleCoalitionPartner(uint32 Party);
	const TArray<uint32>& GetCoalitionDraft() const { return CoalitionDraft; }
	/** "Koalition bilden": proposes the draft; true when every partner consented. */
	bool FormCoalition();
	bool DissolveElectionsCoalition();
	/** "Umfrage": a new opinion poll. */
	void RunElectionsPoll();
	int32 GetElectionsPollCount() const { return ElectionsPoll.Num(); }
	/** "Wahl konfigurieren": shows the electoral law section. */
	void SetElectionsConfig(bool bOpen);
	bool IsElectionsConfigOpen() const { return bElectionsConfig; }
	bool CycleElectionsSystem();
	bool StepElectionsThreshold(int32 Delta);
	bool CycleElectionsMinAge();
	bool ToggleElectionsWomen();
	bool ToggleElectionsCensus();
	bool StepElectionsTerm(int32 Delta);
	/** Details for tests: Sitze, Mehrheit, Wahltermin, Legitimität, Wahlrecht. */
	TArray<FText> GetElectionsDetails() const;
	/** F-13 (#23): justice and security panel (mockup f13); tabs 0 Gerichte, 1 Grundrechte, 2 Polizei. */
	void SetJusticeOpen(bool bOpen);
	bool IsJusticeOpen() const { return bJustice; }
	void SetJusticeTab(uint8 Tab);
	uint8 GetJusticeTab() const { return JusticeTab; }
	void SelectJusticeCourt(uint32 Court);
	/** Selected court (default: the local courts). */
	uint32 GetJusticeCourt() const;
	/** Judges of the selected court ±Percent (at least one judge per step). */
	bool StepJusticeJudges(int32 Percent);
	void SelectJusticeRight(uint8 Right);
	uint8 GetJusticeRight() const { return JusticeRight; }
	/** Next status of the selected right (garantiert, einschränkbar, ausgesetzt). */
	bool CycleJusticeRight();
	void SelectJusticeRule(uint32 Rule);
	/** Selected rule (default: the first rule in conflict, else the first rule). */
	uint32 GetJusticeRule() const;
	/** Rechtsmittel (mockup): opens the rights tab on the first rule in conflict with the constitution. */
	void OpenJusticeRemedies();
	/** Challenges the selected rule before the constitutional court; true when filed. */
	bool ChallengeJusticeRule();
	bool RepealJusticeRule();
	/** Enacts a rule restricting the selected right; returns its id (0: rejected). */
	uint32 EnactJusticeRule();
	/** Polizeibudget: officers of the first agency ±Percent. */
	bool StepJusticeOfficers(int32 Percent);
	bool StepJusticeAppealRate(int32 DeltaPermille);
	void SetJusticeReform(bool bOpen);
	bool IsJusticeReformOpen() const { return bJusticeReform; }
	/** Details for tests: Gerichte, Offene Fälle, Durchschnittsdauer, Polizeikräfte, Rechtsstaat. */
	TArray<FText> GetJusticeDetails() const;
	/** F-20 (#30): culture and religion panel (mockup f20); tabs 0 Kulturen, 1 Religion, 2 Sprachen. */
	void SetCultureOpen(bool bOpen);
	bool IsCultureOpen() const { return bCulture; }
	void SetCultureTab(uint8 Tab);
	uint8 GetCultureTab() const { return CultureTab; }
	void SelectCultureRegion(uint32 Region);
	/** Selected region (default: the first). */
	uint32 GetCultureRegion() const;
	/** Next region. */
	void CycleCultureRegion();
	void SelectCultureEntry(uint32 Id);
	/** Selected culture, religion or language of the tab (default: the largest). */
	uint32 GetCultureEntry() const;
	/** Kultur erstellen (0) / Religion erstellen (2): defines one with a generated name; returns its id (0: rejected). */
	uint32 CreateCultureEntry(uint8 Kind);
	/** Sprache bearbeiten: opens the language tab with official status and process rates. */
	void EditCultureLanguage();
	bool IsCultureEditOpen() const { return bCultureEdit; }
	/** Makes the selected language official or not. */
	bool ToggleCultureOfficial();
	/** Starts the tab's process toward the selected entry in the selected region (assimilation, acquisition or conversion); returns its id. */
	uint32 StartCultureProcess();
	bool StopCultureProcess(uint32 Process);
	/** Rate of the first active process toward the selected entry in the region ±Delta per mille. */
	bool StepCultureRate(int32 Delta);
	/** Founds the tab's institution (association, place of worship, school) for the selected entry in the region; returns its id. */
	uint32 FoundCultureInstitution();
	bool CloseCultureInstitution(uint32 Institution);
	/** Next level of religious freedom. */
	bool CycleCultureFreedom();
	/** The selected religion becomes the state religion (again: none). */
	bool ToggleCultureStateReligion();
	void SetCultureHolidays(bool bOpen);
	bool IsCultureHolidaysOpen() const { return bCultureHolidays; }
	/** Adds a holiday of the selected culture or religion (state holiday on the language tab); returns its id. */
	uint32 AddCultureHoliday();
	bool RemoveCultureHoliday(uint32 Holiday);
	/** Details of the tab (label, value), mockup: two largest, others, groups, institutions. */
	TArray<TPair<FText, FText>> GetCultureDetails() const;
	/** F-23 (#33): welfare state panel (mockup f23); tabs 0 Bildung, 1 Gesundheit, 2 Renten. */
	void SetWelfareOpen(bool bOpen);
	bool IsWelfareOpen() const { return bWelfare; }
	void SetWelfareTab(uint8 Tab);
	uint8 GetWelfareTab() const { return WelfareTab; }
	void SelectWelfareRegion(uint32 Region);
	/** Selected region (first region if none). */
	uint32 GetWelfareRegion() const;
	void CycleWelfareRegion();
	/** "Schulen": school places and teachers in the region. */
	bool BuildWelfareSchools();
	/** "Gesundheit": hospital beds and doctors in the region. */
	bool BuildWelfareHealth();
	/** Training (1) or university (2) places in the region, one step down (-1) or up (1). */
	bool StepWelfarePlaces(uint8 Kind, int32 Sign);
	/** "Renten": changes the pension per retiree (needs funding). */
	bool RaiseWelfarePension(int32 Delta);
	bool StepWelfarePensionAge(int32 Delta);
	/** "Versicherung": enacts health insurance or insures more people; returns the benefit id (0: rejected). */
	uint32 EnactWelfareInsurance();
	bool RepealWelfareBenefit(uint32 Benefit);
	/** "Sozialbudget ändern". */
	void SetWelfareBudgetOpen(bool bOpen);
	bool IsWelfareBudgetOpen() const { return bWelfareBudget; }
	/** Allocation of an area one step (5 % of the need) down (-1) or up (1). */
	bool StepWelfareAllocation(uint8 Area, int32 Sign);
	/** Allocation of an area to its need. */
	bool FundWelfareArea(uint8 Area);
	/** Sandbox: an epidemic in the region; returns its id (0: rejected). */
	uint32 StartWelfareEpidemic();
	/** Details (mockup): Alphabetisierung, Schulplätze, Lebenserwartung, Krankenhausbetten, Rentenbudget. */
	TArray<TPair<FText, FText>> GetWelfareDetails() const;
	/** F-24 (#34): public opinion panel (mockup f24); tabs 0 Stimmung, 1 Medien, 2 Unruhen. */
	void SetOpinionOpen(bool bOpen);
	bool IsOpinionOpen() const { return bOpinion; }
	void SetOpinionTab(uint8 Tab);
	uint8 GetOpinionTab() const { return OpinionTab; }
	/** Selected interest group (first group if none). */
	uint32 GetOpinionGroup() const;
	void SelectOpinionGroup(uint32 Group);
	/** "Gruppen": the next interest group. */
	void CycleOpinionGroup();
	/** "Forderungen": the open demands. */
	void SetOpinionDemandsOpen(bool bOpen);
	bool IsOpinionDemandsOpen() const { return bOpinionDemands; }
	/** "Ereignisse": the chronicle of changes and their causes. */
	void SetOpinionEventsOpen(bool bOpen);
	bool IsOpinionEventsOpen() const { return bOpinionEvents; }
	bool GrantOpinionDemand(uint32 Demand);
	bool RejectOpinionDemand(uint32 Demand);
	/** "Zeitungen": founds a balanced newspaper; returns its id (0: rejected). */
	uint32 FoundOpinionNewspaper();
	bool CloseOpinionOutlet(uint32 Outlet);
	bool SetOpinionFreedom(uint8 Freedom);
	/** "Dialog eröffnen": dialogue with the most severe protest. */
	bool OpenOpinionDialogue();
	bool DialogueOpinionProtest(uint32 Protest);
	bool RepressOpinionProtest(uint32 Protest);
	/** Sandbox: a protest of the selected group; returns its id (0: rejected). */
	uint32 StartOpinionProtest();
	/** Sandbox: an event happens now. */
	bool TriggerOpinionEvent(uint8 Kind);
	/** Details (mockup): Zufriedenheit, Gewerkschaften, Unternehmer, Streikrisiko, Pressefreiheit. */
	TArray<TPair<FText, FText>> GetOpinionDetails() const;
	/** F-25 (#35): environment and agriculture panel (mockup f25); tabs 0 Ernte, 1 Klima, 2 Ressourcen. */
	void SetEnvironmentOpen(bool bOpen);
	bool IsEnvironmentOpen() const { return bEnvironment; }
	void SetEnvironmentTab(uint8 Tab);
	uint8 GetEnvironmentTab() const { return EnvironmentTab; }
	/** Selected region (first region if none). */
	uint32 GetEnvironmentRegion() const;
	void SelectEnvironmentRegion(uint32 Region);
	void CycleEnvironmentRegion();
	/** "Maßnahmen planen": the measures of the selected region. */
	void SetEnvironmentPlanOpen(bool bOpen);
	bool IsEnvironmentPlanOpen() const { return bEnvironmentPlan; }
	/** "Landwirtschaft": crop rotation, else more fertiliser (epoch permitting). */
	bool RunEnvironmentAgriculture();
	/** "Wasser": irrigate 10 % more of the fields. */
	bool RunEnvironmentWater();
	/** "Klima": emission filters (from 1960 in realism). */
	bool RunEnvironmentClimate();
	/** "Wald": protect 10 % more forest and plant 1 000 ha a year more. */
	bool RunEnvironmentForest();
	bool StepEnvironmentIrrigation(int32 Sign);
	bool StepEnvironmentFertiliser(int32 Sign);
	bool StepEnvironmentLogging(int32 Sign);
	bool StepEnvironmentProtected(int32 Sign);
	bool ToggleEnvironmentRotation();
	bool ToggleEnvironmentFilters();
	bool BuildEnvironmentReservoir();
	bool StepEnvironmentExtraction(uint32 Deposit, int32 Sign);
	/** F-16: the monthly harvest supply goes to the first market of the active state; returns the grain (0: none). */
	int64 DeliverEnvironmentHarvest();
	/** Sandbox: a disaster in the selected region; returns its id (0: rejected). */
	uint32 TriggerEnvironmentDisaster(uint8 Kind);
	/** Details (mockup): Ernteprognose, Bodenfeuchte, Wasserreserve, Dürregefahr, Emissionen. */
	TArray<TPair<FText, FText>> GetEnvironmentDetails() const;
	/** The twelve months of the chart of the current tab (forecast, temperature or water). */
	TArray<double> GetEnvironmentChart() const;
	/** F-26 (#36): research panel (mockup f26); tabs 0 Technologien, 1 Institute, 2 Patente. */
	void SetResearchOpen(bool bOpen);
	bool IsResearchOpen() const { return bResearch; }
	void SetResearchTab(uint8 Tab);
	uint8 GetResearchTab() const { return ResearchTab; }
	/** Field of the technology list and of "Forschung starten" (actions Industrie, Medizin, Verkehr, Grundlagen); shows the Technologien tab. */
	void SetResearchField(uint8 Field);
	uint8 GetResearchField() const { return ResearchField; }
	/** Selected institution (first with a project, else the first). */
	uint32 GetResearchInstitution() const;
	void SelectResearchInstitution(uint32 Institution);
	/** "Forschung starten": the earliest available technology of the field on the least capable idle institution that can take it. */
	bool StartResearchInField();
	/** Researches a technology on the least capable idle institution that can take it. */
	bool StartResearchTech(uint32 Tech);
	bool CancelResearchProject(uint32 Institution);
	bool BuyResearchLicence(uint32 Tech);
	/** Sandbox: the technology is known at once. */
	bool GrantResearchTech(uint32 Tech);
	/** Founds an institution of `Kind`; returns its id (0: rejected). */
	uint32 FoundResearchInstitution(uint8 Kind);
	bool StepResearchBudget(int32 Sign);
	bool StepResearchEducation(int32 Sign);
	/** Details (mockup): Forschungsplätze, Budget, Aktiv, Fortschritt, Restzeit. */
	TArray<TPair<FText, FText>> GetResearchDetails() const;
	/** Technologies of the field in the list: the newest known, every open one and the next locked ones. */
	TArray<uint32> GetResearchList() const;
	/** F-28 (#38): treaty panel (mockup f28); tabs 0 Verträge, 1 Bündnisse, 2 Organisationen. */
	void SetTreatyOpen(bool bOpen);
	bool IsTreatyOpen() const { return bTreaty; }
	void SetTreatyTab(uint8 Tab);
	uint8 GetTreatyTab() const { return TreatyTab; }
	/** Selected treaty of the own country: the chosen one, else one waiting for the own answer, else a draft, else one in force. */
	uint32 GetTreatySelected() const;
	void SelectTreaty(uint32 Treaty);
	/** Selected alliance (first active one by default). */
	uint32 GetTreatyAlliance() const;
	void SelectTreatyAlliance(uint32 Alliance);
	uint32 GetTreatyOrganization() const;
	void SelectTreatyOrganization(uint32 Organization);
	/** Picker under the draft: 1 "Klausel hinzufügen", 2 "Partei einladen" (the same again closes it). */
	void SetTreatyPicker(uint8 Picker);
	uint8 GetTreatyPicker() const { return TreatyPicker; }
	/** New draft with the best-liked state; `Kind` < 7 adds that clause. Returns its id (0: rejected). */
	uint32 NewTreatyDraft(uint8 Kind);
	bool AddTreatyClause(uint8 Kind);
	/** Value of a clause: tariff ±1 %, fee ±100 Tsd., the next right. */
	bool StepTreatyClause(int32 Index, int32 Sign);
	bool StepTreatyClauseYears(int32 Index, int32 Sign);
	bool RemoveTreatyClause(int32 Index);
	bool InviteTreatyParty(uint32 Party);
	bool StepTreatyTerm(int32 Sign);
	bool SetTreatyTitle(const FString& Title);
	/** "Vertrag vorschlagen": the partners answer at once. */
	bool ProposeTreaty();
	/** "Ratifizieren" (or refuse) the selected treaty. */
	bool RatifyTreaty(bool bApprove);
	/** "Austritt": notice on the selected treaty (tab Bündnisse: the alliance's treaty). */
	bool WithdrawTreaty();
	/** The own country breaks the selected treaty (recorded). */
	bool BreakTreaty();
	bool DiscardTreaty();
	bool ApplyTreatyMembership();
	bool LeaveTreatyOrganization();
	uint32 FoundTreatyOrganization();
	/** Details (mockup): Vertrag, Parteien, Laufzeit, a row per clause, Status. */
	TArray<TPair<FText, FText>> GetTreatyDetails() const;
	/** Runs a shortcut action (kod-ux tags). */
	void RunAction(uint8 Action);
	/** The next key press is bound to `Action` (255 = cancel). */
	void CaptureShortcut(uint8 Action);
	uint8 GetCaptureAction() const { return CaptureAction; }
	/** Desired size of the top bar (after a prepass), for layout tests. */
	FVector2D GetClockBarSize() const;
	/** Square close button of the editors ("X"); sized to its label (#119). */
	TSharedRef<SWidget> MakeCloseButton(TFunction<void()> OnClick) const;
	SLATE_BEGIN_ARGS(SKodAtlasPanel) {}
		SLATE_ARGUMENT(TSharedPtr<FKodAtlasViewModel>, ViewModel)
		SLATE_ARGUMENT(const FSlateBrush*, MapBrush)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs);
	virtual ~SKodAtlasPanel() override;
	virtual bool SupportsKeyboardFocus() const override { return true; }
	virtual FReply OnKeyDown(const FGeometry& Geometry, const FKeyEvent& Event) override;
	/** F-42 shortcuts run before the focused child (a focused button would take Space/Enter, #384), not while typing (#385). */
	virtual FReply OnPreviewKeyDown(const FGeometry& Geometry, const FKeyEvent& Event) override;
	/** True for a text input with keyboard focus: shortcuts leave its keys alone (#385). */
	static bool IsTextInput(const TSharedPtr<SWidget>& Focused);

	/** Visible detail lines, for tests: Referenzjahr, Datensatz, Ebene, Abdeckung, Staaten. */
	TArray<FText> GetDetailTexts() const;
	/** Visible selection lines, for tests. */
	TArray<FText> GetSelectionTexts() const;
	/** Sets the map zoom and centre (world UV), e.g. from command-line checks. */
	void SetMapView(double Zoom, const FVector2D& CenterUV);

private:
	void Rebuild();
	TSharedRef<SWidget> MakeButton(const FText& Label, TFunction<void()> OnClick, bool bActive = false, bool bEnabled = true, const FText& Tip = FText::GetEmpty()) const;
	TSharedRef<SWidget> Section(const FText& Title, const TSharedRef<SWidget>& Body) const;
	// bWrapLabel: label and value share the width and both wrap (long user-defined names, #256).
	TSharedRef<SWidget> Row(const FText& Label, const FText& Value, bool bWarn = false, bool bWrapLabel = false) const;

	TSharedPtr<FKodAtlasViewModel> ViewModel;
	const FSlateBrush* MapBrush = nullptr;
	TSharedPtr<SKodAtlasMap> MapWidget;
	TSharedPtr<SVerticalBox> Side;
	TSharedPtr<class STextBlock> StatusLine;
	TSharedPtr<class STextBlock> HoverLine;
	FString SearchQuery;
	/** Name input of the province editor (new unit, split, rename, deposit kind). */
	FString GeoName;
	/** Builds the F-04 province editor section (admin mode). */
	TSharedRef<SWidget> BuildGeoEditor() const;
	/** Builds the F-05 state section (states mode). */
	TSharedRef<SWidget> BuildPolityPanel() const;
	/** Inputs of the state section: name, languages (comma-separated), anthem. */
	FString PolityName;
	FString PolityLanguages;
	FString PolityAnthem;
	/** F-06 symbol editor: tab (0 flag, 1 arms, 2 anthem), drafts per slot, owner the drafts belong to. */
	TSharedRef<SWidget> BuildSymbolPanel() const;
	uint8 SymbolTab = 0;
	FString SymbolDraft[2];
	uint32 SymbolDraftOwner = 0;
	FString SymbolLicense;
	FString SymbolMessage;
	/** F-08 character editor: open state, name and birth inputs, draft owner, office kind to assign. */
	TSharedRef<SWidget> BuildPersonPanel() const;
	bool bPersonEditor = false;
	FString PersonName;
	FString PersonBirth;
	uint32 PersonDraftId = 0;
	uint8 PersonOfficeKind = 0;
	FString PersonMessage;
	/** F-07 constitution panel: open state, template to found, reform draft, votes, sandbox reason. */
	TSharedRef<SWidget> BuildConstitutionPanel() const;
	bool bConstitution = false;
	uint8 ConstTemplate = 4;
	/** Draft kind: 0 article, 1 grant, 2 revoke, 3 procedure, 4 form, 5 template. */
	uint8 ConstDraftKind = 0;
	uint8 ConstOrgan = 0;
	uint8 ConstPower = 0;
	uint8 ConstProcedurePreset = 0;
	FString ConstTitle;
	FString ConstText;
	FString ConstLegYes = TEXT("70");
	FString ConstRefYes = TEXT("60");
	/** F-12 ministries panel: open state, selected ministry and agency, portfolio and function to found. */
	TSharedRef<SWidget> BuildAdministrationPanel() const;
	bool bAdministration = false;
	uint32 AdmMinistry = 0;
	uint32 AdmAgency = 0;
	uint8 AdmPortfolio = 0;
	uint8 AdmFunction = 0;
	/** F-10 legislation panel: open state, selected law, draft parameters, effective month, votes, preview. */
	TSharedRef<SWidget> BuildLegislationPanel() const;
	bool bLegislation = false;
	uint32 LegLaw = 0;
	int64 LegValues[4] = {25, 8, 8, 6};
	bool LegInclude[4] = {true, true, true, true};
	int32 LegMonth = 7;
	int32 LegYearOffset = 0;
	FString LegTitle = TEXT("Neues Gesetz");
	FString LegYes = TEXT("120");
	FString LegNo = TEXT("80");
	bool bLegPreview = false;
	/** F-15 budget panel: open state, budget editor shown, draft lines, selected bond, bond terms. */
	TSharedRef<SWidget> BuildBudgetPanel() const;
	bool bBudget = false;
	/** F-19 population panel: open state, details shown, region list shown, migration target and amount. */
	TSharedRef<SWidget> BuildPopulationPanel() const;
	bool bPopulation = false;
	/** F-16 market panel: open state, analysis shown, amount of player orders. */
	TSharedRef<SWidget> BuildMarketPanel() const;
	bool bMarket = false;
	bool bMktAnalysis = false;
	int64 MktAmount = 1000;
	/** F-21 city building panel: open state. */
	TSharedRef<SWidget> BuildSettlementPanel() const;
	bool bSettlement = false;
	/** F-17 firms panel: open state. */
	TSharedRef<SWidget> BuildFirmPanel() const;
	bool bFirm = false;
	TSharedRef<SWidget> BuildCurrencyPanel();
	bool bCurrency = false;
	enum class ECurrencyAction : uint8 { None, Rate, Regime, Quote, Reserves, Barter, Funding, Exchange, Reform, Union };
	ECurrencyAction CurrencyAction = ECurrencyAction::None;
	TOptional<EKodCurrencyRegime> CurrencyRegime;
	FText CurrencyInputError;
	TSharedRef<SWidget> BuildNetworkPanel();
	bool bNetwork = false;
	/** Network panel state: layer tab (0 transport, 1 power, 2 water), selected kinds, endpoints and inputs. */
	uint8 NetLayer = 0;
	uint8 NetEdgeKind = 0;
	uint8 NetNodeKind = 0;
	uint32 NetFrom = 0;
	uint32 NetTo = 0;
	FString NetName;
	FString NetCapacity = TEXT("100");
	FText NetInputError;
	TSharedRef<SWidget> BuildSettingsPanel();
	TSharedRef<SWidget> BuildStatsPanel();
	bool bStats = false;
	uint8 StatsTab = 0;
	uint8 StatsMetric = 3;
	bool bStatsReal = false;
	bool bStatsPerCapita = false;
	int32 StatsRange = 12;
	uint32 StatsPolity = 0;
	uint8 StatsDashboard = 1;
	FText StatsNote;
	TSharedPtr<class SKodStatsChart> StatsChart;
	TSharedRef<SWidget> BuildDynastyPanel();
	bool bDynasty = false;
	uint8 DynastyTab = 0;
	uint32 DynastyHouse = 0;
	uint32 DynastyMember = 0;
	uint32 DynastyTitle = 0;
	bool bDynastyPreview = false;
	FText DynastyNote;
	TSharedRef<SWidget> BuildElectionsPanel();
	bool bElections = false;
	uint8 ElectionsTab = 0;
	uint32 ElectionsParty = 0;
	TArray<uint32> CoalitionDraft;
	bool bElectionsConfig = false;
	TArray<TPair<uint32, int32>> ElectionsPoll;
	uint64 ElectionsPollSeed = 0;
	FText ElectionsNote;
	TSharedRef<SWidget> BuildJusticePanel();
	TSharedRef<SWidget> BuildCulturePanel();
	TSharedRef<SWidget> BuildWelfarePanel();
	TSharedRef<SWidget> BuildOpinionPanel();
	TSharedRef<SWidget> BuildEnvironmentPanel();
	TSharedRef<SWidget> BuildResearchPanel();
	TSharedRef<SWidget> BuildTreatyPanel();
	bool bTreaty = false;
	uint8 TreatyTab = 0;
	uint32 TreatySelected = 0;
	uint32 TreatyAllianceSelected = 0;
	uint32 TreatyOrganizationSelected = 0;
	uint8 TreatyPicker = 0;
	FText TreatyNote;
	bool bResearch = false;
	uint8 ResearchTab = 0;
	uint8 ResearchField = 1;
	uint32 ResearchInstitution = 0;
	FText ResearchNote;
	bool bEnvironment = false;
	uint8 EnvironmentTab = 0;
	uint32 EnvironmentRegion = 0;
	bool bEnvironmentPlan = false;
	FText EnvironmentNote;
	bool bOpinion = false;
	uint8 OpinionTab = 0;
	uint32 OpinionGroup = 0;
	bool bOpinionDemands = false;
	bool bOpinionEvents = false;
	FText OpinionNote;
	bool bWelfare = false;
	uint8 WelfareTab = 0;
	uint32 WelfareRegion = 0;
	bool bWelfareBudget = false;
	FText WelfareNote;
	bool bCulture = false;
	uint8 CultureTab = 0;
	uint32 CultureRegion = 0;
	uint32 CultureEntry[3] = {0, 0, 0};
	bool bCultureEdit = false;
	bool bCultureHolidays = false;
	FText CultureNote;
	bool bJustice = false;
	uint8 JusticeTab = 0;
	uint32 JusticeCourt = 0;
	uint8 JusticeRight = 0;
	uint32 JusticeRule = 0;
	bool bJusticeReform = false;
	FText JusticeNote;
	TSharedRef<SWidget> BuildNotesPanel();
	TSharedRef<SWidget> BuildSearchPanel();
	TSharedRef<SWidget> BuildTutorialHint();
	void FillSearchResults();
	/** Closes every panel that replaces the side panel. */
	void CloseAllPanels();
	struct FKodCommand
	{
		FText Label;
		FText Hint;
		TFunction<void()> Run;
	};
	TArray<FKodCommand> SearchCommands() const;
	bool bSettings = false;
	uint8 SettingsTab = 0;
	FKodUxPrefs SettingsDraft;
	FText SettingsNote;
	uint8 CaptureAction = 255;
	bool bNotes = false;
	bool bSearch = false;
	FString CommandQuery;
	TSharedPtr<SVerticalBox> SearchResultsBox;
	TSharedPtr<class SEditableTextBox> SearchBox;
	TSharedRef<SWidget> BuildGamePanel();
	TSharedRef<SWidget> BuildClockBar();
	bool bGamePanel = false;
	/** Game panel state: tab (0 game mode, 1 time, 2 saves), new-game settings, last note. */
	uint8 GameTab = 1;
	bool bNewSandbox = false;
	uint8 NewComplexity = 1;
	int32 NewYear = 1936;
	FText GameNote;
	TSharedPtr<SBox> ClockBar;
	TSharedRef<SWidget> BuildAiPanel();
	bool bAiPanel = false;
	/** AI panel state: tab (0 goals, 1 decisions, 2 debug), state, options and reasons shown, last note. */
	uint8 AiTab = 0;
	uint32 AiPolity = 0;
	bool bAiOptions = false;
	bool bAiReasons = false;
	FText AiNote;
	TSharedRef<SWidget> BuildDiplomacyPanel();
	bool bDiplomacy = false;
	/** Diplomacy panel state: tab (0 relations, 1 negotiations, 2 embassies), partner, draft terms and inputs. */
	uint8 DipTab = 0;
	uint32 DipPartner = 0;
	/** Polity the draft belongs to; a different active polity starts a fresh draft (#271). */
	uint32 DipDraftOwner = 0;
	/** Draft bits: 0 relations, 1 we recognize, 2 partner recognizes, 3 our embassy, 4 partner embassy, 5 trade. */
	uint32 DipDraft = 0;
	/** Draft claim waivers as (side << 32 | region); side 0 = we, 1 = partner. */
	TArray<uint64> DipClaims;
	FString DipRegion = TEXT("1");
	FString DipEnvoy = TEXT("0");
	FText DipInputError;
	bool bPopDetails = false;
	bool bPopRegions = false;
	uint32 PopTarget = 0;
	int64 PopAmount = 10000;
	bool bBudEdit = false;
	/** Draft budget lines and plan; loaded from the view when BudLoaded differs from the polity and year. */
	int64 BudSpend[7] = {};
	int64 BudRevenue = 0;
	int64 BudBorrow = 0;
	FString BudLoaded;
	uint32 BudBond = 0;
	int64 BudPrincipal = 50000000;
	int32 BudCoupon = 450;
	int32 BudYears = 10;
	/** Law whose clauses were loaded into LegValues/LegInclude (0 = none). */
	uint32 LegLoaded = 0;
	/** Selected law of the panel: LegLaw if it exists, else the first draft, else the first law; 0 = none. */
	uint32 LegSelected() const;
	/** Loads the clauses and effective date of a law into the draft inputs. */
	void LoadLaw(uint32 Law);
	/** Clauses of the draft inputs (one per included parameter). */
	TArray<struct FKodLawClauseInfo> LegClauses() const;
	/** Brushes stay alive while shown; keyed by content. */
	mutable TMap<FString, TSharedPtr<struct FSlateDynamicImageBrush>> SymbolBrushes;

	FDelegateHandle ChangedHandle;
};
