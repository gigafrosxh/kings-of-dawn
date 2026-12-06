#include "KodConstitutionRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "KodPersonRegistry.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodConstitution"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus ConstStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FConstUtf8
	{
		explicit FConstUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	FKodProcedure ConstProcedure(const TSharedPtr<FJsonObject>& O)
	{
		FKodProcedure P;
		P.Kind = static_cast<uint8>(O->GetIntegerField(TEXT("kind")));
		P.Legislature = static_cast<uint8>(O->GetIntegerField(TEXT("legislature")));
		P.Referendum = static_cast<uint8>(O->GetIntegerField(TEXT("referendum")));
		return P;
	}

	FKodConstChange ConstChange(const TSharedPtr<FJsonObject>& O)
	{
		FKodConstChange C;
		C.Kind = static_cast<uint8>(O->GetIntegerField(TEXT("kind")));
		C.Holder = static_cast<uint8>(FMath::Max(0, O->GetIntegerField(TEXT("holder"))));
		C.Value = static_cast<uint8>(FMath::Max(0, O->GetIntegerField(TEXT("value"))));
		C.Number = static_cast<uint32>(O->GetNumberField(TEXT("number")));
		C.Text = O->GetStringField(TEXT("text"));
		C.Body = O->GetStringField(TEXT("body"));
		const TSharedPtr<FJsonObject>* Proc = nullptr;
		if (O->TryGetObjectField(TEXT("procedure"), Proc))
		{
			const FKodProcedure P = ConstProcedure(*Proc);
			C.Value = P.Kind;
			C.Term = P.Legislature;
			C.Number = P.Referendum;
		}
		return C;
	}

	/** Builds the C struct; the UTF-8 buffers must outlive the call. */
	KodConstitutionChange ConstToC(const FKodConstChange& C, const FConstUtf8& Text, const FConstUtf8& Body)
	{
		KodConstitutionChange Out;
		Out.kind = C.Kind;
		Out.holder = C.Holder;
		Out.value = C.Value;
		Out.term = C.Term;
		Out.number = C.Number;
		Out.text = Text.Ptr();
		Out.text_len = Text.Len();
		Out.body = Body.Ptr();
		Out.body_len = Body.Len();
		return Out;
	}
}

FKodConstChange FKodConstChange::AddArticle(const FString& Title, const FString& Text)
{
	FKodConstChange C;
	C.Kind = 9;
	C.Text = Title;
	C.Body = Text;
	return C;
}

FKodConstChange FKodConstChange::Grant(uint8 Holder, uint8 Power)
{
	FKodConstChange C;
	C.Kind = 5;
	C.Holder = Holder;
	C.Value = Power;
	return C;
}

FKodConstChange FKodConstChange::Revoke(uint8 Holder, uint8 Power)
{
	FKodConstChange C = Grant(Holder, Power);
	C.Kind = 6;
	return C;
}

FKodConstChange FKodConstChange::Form(uint8 Form, const FString& Name)
{
	FKodConstChange C;
	C.Kind = 0;
	C.Value = Form;
	C.Text = Name;
	return C;
}

FKodConstChange FKodConstChange::Adopt(uint8 Template)
{
	FKodConstChange C;
	C.Kind = 12;
	C.Value = Template;
	return C;
}

FKodConstChange FKodConstChange::Procedure(uint8 Kind, uint8 Legislature, uint8 Referendum)
{
	FKodConstChange C;
	C.Kind = 8;
	C.Value = Kind;
	C.Term = Legislature;
	C.Number = Referendum;
	return C;
}

uint8 FKodConstitutionInfo::OrganWith(uint8 Power) const
{
	// The legislature first: in most forms it is the regular initiator.
	const uint8 Order[] = {KodOrgan::Legislature, KodOrgan::Government, KodOrgan::HeadOfState, KodOrgan::Court, KodOrgan::People};
	for (const uint8 H : Order)
	{
		if (Has(H, Power))
		{
			return H;
		}
	}
	return 255;
}

FKodConstitutionRegistry::~FKodConstitutionRegistry()
{
	if (Handle)
	{
		kod_constitution_destroy(Handle);
	}
}

bool FKodConstitutionRegistry::Create()
{
	if (Handle || kod_constitution_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_constitution_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Refresh();
	return true;
}

void FKodConstitutionRegistry::SetYear(int32 NewYear)
{
	if (NewYear != Year)
	{
		Year = NewYear;
		Refresh();
	}
}

void FKodConstitutionRegistry::SetTab(EKodConstitutionTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

void FKodConstitutionRegistry::Refresh()
{
	size_t Len = 0;
	TArray<uint8> Bytes;
	if (kod_constitution_view_json(Handle, 0, Year, nullptr, 0, &Len) == KOD_STATUS_BUFFER_TOO_SMALL)
	{
		Bytes.SetNumUninitialized(static_cast<int32>(Len));
		kod_constitution_view_json(Handle, 0, Year, Bytes.GetData(), Len, &Len);
	}
	const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
	const FString Json(Conv.Length(), Conv.Get());
	TSharedPtr<FJsonObject> Root;
	Constitutions.Reset();
	Log.Reset();
	if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid())
	{
		Errors = Root->GetIntegerField(TEXT("errors"));
		bSandbox = Root->GetIntegerField(TEXT("mode")) == 1;
		for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("polities")))
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodConstitutionInfo C;
			C.Polity = static_cast<uint32>(O->GetNumberField(TEXT("polity")));
			C.Form = static_cast<uint8>(O->GetIntegerField(TEXT("form")));
			C.Name = O->GetStringField(TEXT("name"));
			C.Legislature = static_cast<uint8>(O->GetIntegerField(TEXT("legislature")));
			C.Seats = O->GetIntegerField(TEXT("seats"));
			C.bCourtIndependent = O->GetBoolField(TEXT("court_independent"));
			C.Enacted = O->GetIntegerField(TEXT("enacted"));
			C.Procedure = ConstProcedure(O->GetObjectField(TEXT("procedure")));
			for (const TSharedPtr<FJsonValue>& OV : O->GetArrayField(TEXT("offices")))
			{
				const TSharedPtr<FJsonObject> OO = OV->AsObject();
				FKodConstOffice Off;
				Off.Holder = static_cast<uint8>(OO->GetIntegerField(TEXT("holder")));
				Off.Title = OO->GetStringField(TEXT("title"));
				Off.Term = static_cast<uint8>(OO->GetIntegerField(TEXT("term")));
				Off.Appointment = static_cast<uint8>(OO->GetIntegerField(TEXT("appointment")));
				C.Offices.Add(MoveTemp(Off));
			}
			for (const TSharedPtr<FJsonValue>& PV : O->GetArrayField(TEXT("powers")))
			{
				const TSharedPtr<FJsonObject> PO = PV->AsObject();
				const int32 H = PO->GetIntegerField(TEXT("holder"));
				if (H >= 0 && H < KodOrgan::Count)
				{
					for (const TSharedPtr<FJsonValue>& P : PO->GetArrayField(TEXT("effective")))
					{
						C.Powers[H].Add(static_cast<uint8>(P->AsNumber()));
					}
				}
			}
			const TSharedPtr<FJsonObject> Rule = O->GetObjectField(TEXT("emergency_rule"));
			C.EmergencyMaxYears = static_cast<uint8>(Rule->GetIntegerField(TEXT("max_years")));
			C.EmergencyTo = static_cast<uint8>(Rule->GetIntegerField(TEXT("transfers_to")));
			const TSharedPtr<FJsonObject>* Em = nullptr;
			C.bEmergencyActive = O->TryGetObjectField(TEXT("emergency"), Em) && (*Em)->GetBoolField(TEXT("active"));
			for (const TSharedPtr<FJsonValue>& AV : O->GetArrayField(TEXT("articles")))
			{
				const TSharedPtr<FJsonObject> AO = AV->AsObject();
				C.Articles.Add({static_cast<uint32>(AO->GetNumberField(TEXT("id"))), AO->GetStringField(TEXT("title")), AO->GetStringField(TEXT("text"))});
			}
			for (const TSharedPtr<FJsonValue>& AV : O->GetArrayField(TEXT("amendments")))
			{
				const TSharedPtr<FJsonObject> AO = AV->AsObject();
				FKodAmendmentInfo A;
				A.Id = static_cast<uint32>(AO->GetNumberField(TEXT("id")));
				A.By = static_cast<uint8>(AO->GetIntegerField(TEXT("by")));
				A.Proposed = AO->GetIntegerField(TEXT("proposed"));
				A.Status = AO->GetStringField(TEXT("status"));
				A.Procedure = ConstProcedure(AO->GetObjectField(TEXT("procedure")));
				A.Change = ConstChange(AO->GetObjectField(TEXT("change")));
				C.Amendments.Add(MoveTemp(A));
			}
			Constitutions.Add(MoveTemp(C));
		}
		for (const TSharedPtr<FJsonValue>& LV : Root->GetArrayField(TEXT("log")))
		{
			const TSharedPtr<FJsonObject> LO = LV->AsObject();
			FKodConstLogEntry E;
			E.bOverride = LO->GetStringField(TEXT("kind")) == TEXT("override");
			LO->TryGetNumberField(TEXT("polity"), E.Polity);
			E.Year = LO->GetIntegerField(TEXT("year"));
			E.Reason = LO->GetStringField(TEXT("reason"));
			Log.Add(MoveTemp(E));
		}
	}
	ChangedDelegate.Broadcast();
}

bool FKodConstitutionRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		const FString Raw = FKodSimulationHandle::LastError();
		UE_LOG(LogKodSimulation, Log, TEXT("Verfassungsaktion abgelehnt (Status %d, Code %u): %s"), static_cast<int32>(Status), Code, *Raw);
		switch (Code)
		{
		case 1:
			Message = LOCTEXT("Unauthorized", "Nicht erlaubt: Die Verfassung gibt diesem Organ die Befugnis nicht.");
			break;
		case 2:
			Message = LOCTEXT("UnknownTarget", "Der Staat oder die Reform wurde nicht gefunden.");
			break;
		case 3:
			// The ABI has no detail code for this validation failure.
			Message = Raw == TEXT("invalid argument: votes do not match the procedure")
				? LOCTEXT("VoteProcedure", "Die angegebenen Abstimmungen passen nicht zum Reformverfahren.")
				: LOCTEXT("InvalidArgument", "Die Eingaben zur Verfassungsaktion sind ungültig.");
			break;
		case 4:
			Message = LOCTEXT("Conflict", "Die Verfassungsaktion steht im Konflikt mit dem aktuellen Stand.");
			break;
		default:
			Message = LOCTEXT("Rejected", "Die Verfassungsaktion konnte nicht ausgeführt werden.");
			break;
		}
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Refresh();
	return true;
}

bool FKodConstitutionRegistry::Establish(uint32 Polity, uint8 Template)
{
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_establish(Handle, Polity, Template, Year, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::Propose(uint32 Polity, uint8 By, const FKodConstChange& Change, uint32* OutId)
{
	const FConstUtf8 Text(Change.Text), Body(Change.Body);
	const KodConstitutionChange C = ConstToC(Change, Text, Body);
	uint32 Code = 0, Id = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_propose(Handle, Polity, By, &C, Year, &Code, &Id));
	const bool bOk = Finish(Status, Code);
	if (OutId)
	{
		*OutId = Id;
	}
	if (bOk)
	{
		Message = FText::Format(LOCTEXT("Proposed", "Reform {0} eingebracht – Verfahren: {1}"), FText::AsNumber(Id),
			Find(Polity) ? ProcedureText(Find(Polity)->Procedure) : FText::GetEmpty());
	}
	return bOk;
}

bool FKodConstitutionRegistry::Decide(uint32 Amendment, int32 LegislatureYes, int32 ReferendumYes)
{
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_decide(Handle, Amendment, LegislatureYes, ReferendumYes, Year, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::Withdraw(uint32 Amendment)
{
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_withdraw(Handle, Amendment, Year, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::DeclareEmergency(uint32 Polity, uint8 By, uint8 Years)
{
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_declare_emergency(Handle, Polity, By, Year, Years, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::EndEmergency(uint32 Polity)
{
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_end_emergency(Handle, Polity, Year, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::Override(uint32 Polity, const FKodConstChange& Change, const FString& Reason)
{
	const FConstUtf8 Text(Change.Text), Body(Change.Body), Why(Reason);
	const KodConstitutionChange C = ConstToC(Change, Text, Body);
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_override(Handle, Polity, &C, Why.Ptr(), Why.Len(), Year, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::SetSandbox(bool bOn, const FString& Reason)
{
	const FConstUtf8 Why(Reason);
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_set_mode(Handle, bOn ? 1 : 0, Why.Ptr(), Why.Len(), Year, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::Abolish(uint32 Polity)
{
	uint32 Code = 0;
	const EKodStatus Status = ConstStatus(kod_constitution_abolish(Handle, Polity, &Code));
	return Finish(Status, Code);
}

bool FKodConstitutionRegistry::MayOrgan(uint32 Polity, uint8 By, uint8 Power) const
{
	const FKodConstitutionInfo* C = Find(Polity);
	return C && C->Has(By, Power);
}

uint8 FKodConstitutionRegistry::MayPerson(const FKodPersonRegistry& Persons, uint32 Person, uint32 Polity, uint8 ActionKind, uint8 Arg) const
{
	uint32 Code = 0;
	uint8 Organ = 255;
	if (!Persons.GetHandle()
		|| kod_constitution_authorize_person(Handle, Persons.GetHandle(), Person, Polity, ActionKind, Arg, Year, &Code, &Organ) != KOD_STATUS_OK
		|| Code != 0)
	{
		return 255;
	}
	return Organ;
}

FText FKodConstitutionRegistry::OrganName(uint8 Holder)
{
	switch (Holder)
	{
	case 0: return LOCTEXT("OHead", "Staatsoberhaupt");
	case 1: return LOCTEXT("OGov", "Regierung");
	case 2: return LOCTEXT("OLeg", "Legislative");
	case 3: return LOCTEXT("OCourt", "Gericht");
	case 4: return LOCTEXT("OPeople", "Volk");
	default: return LOCTEXT("ONone", "–");
	}
}

FText FKodConstitutionRegistry::PowerName(uint8 Power)
{
	switch (Power)
	{
	case 0: return LOCTEXT("PLegislate", "Gesetzgebung");
	case 1: return LOCTEXT("PBudget", "Haushalt");
	case 2: return LOCTEXT("PWar", "Kriegserklärung");
	case 3: return LOCTEXT("PPeace", "Friedensschluss");
	case 4: return LOCTEXT("PAppoint", "Ernennung");
	case 5: return LOCTEXT("PDismiss", "Entlassung");
	case 6: return LOCTEXT("PReview", "Normenkontrolle");
	case 7: return LOCTEXT("PVeto", "Veto");
	case 8: return LOCTEXT("PEmergency", "Notstand");
	case 9: return LOCTEXT("PAmend", "Verfassungsänderung");
	case 10: return LOCTEXT("PDissolve", "Auflösung");
	case 11: return LOCTEXT("PPardon", "Begnadigung");
	default: return LOCTEXT("PNone", "–");
	}
}

FText FKodConstitutionRegistry::TemplateName(uint8 Template)
{
	switch (Template)
	{
	case 0: return LOCTEXT("TAbs", "Absolute Monarchie");
	case 1: return LOCTEXT("TConst", "Konstitutionelle Monarchie");
	case 2: return LOCTEXT("TPres", "Präsidialrepublik");
	case 3: return LOCTEXT("TParl", "Parlamentarische Republik");
	case 4: return LOCTEXT("TFed", "Bundesstaat");
	default: return LOCTEXT("TNone", "–");
	}
}

FText FKodConstitutionRegistry::FormName(uint8 Form)
{
	switch (Form)
	{
	case 0: return LOCTEXT("FMon", "Monarchie");
	case 1: return LOCTEXT("FRep", "Republik");
	default: return LOCTEXT("FFree", "frei");
	}
}

FText FKodConstitutionRegistry::AppointmentName(uint8 Appointment)
{
	switch (Appointment)
	{
	case 0: return LOCTEXT("AHered", "Erbfolge");
	case 1: return LOCTEXT("AElect", "Volkswahl");
	case 2: return LOCTEXT("AHead", "durch Staatsoberhaupt");
	case 3: return LOCTEXT("ALeg", "durch Legislative");
	case 4: return LOCTEXT("AConsent", "mit Zustimmung der Legislative");
	default: return LOCTEXT("ACoopt", "Kooptation");
	}
}

FText FKodConstitutionRegistry::LegislatureName(uint8 Kind)
{
	switch (Kind)
	{
	case 0: return LOCTEXT("LNone", "keine");
	case 1: return LOCTEXT("LUni", "eine Kammer");
	default: return LOCTEXT("LBi", "zwei Kammern");
	}
}

FText FKodConstitutionRegistry::ProcedureText(const FKodProcedure& P)
{
	switch (P.Kind)
	{
	case 0: return LOCTEXT("ProcDecree", "Dekret");
	case 1: return FText::Format(LOCTEXT("ProcLeg", "Legislative {0} %"), FText::AsNumber(P.Legislature));
	case 2: return FText::Format(LOCTEXT("ProcRef", "Volksabstimmung {0} %"), FText::AsNumber(P.Referendum));
	default: return FText::Format(LOCTEXT("ProcBoth", "Legislative {0} % + Volk {1} %"), FText::AsNumber(P.Legislature), FText::AsNumber(P.Referendum));
	}
}

FText FKodConstitutionRegistry::TermText(uint8 Term)
{
	return Term == 0 ? LOCTEXT("TermLife", "auf Lebenszeit") : FText::Format(LOCTEXT("TermYears", "{0} Jahre"), FText::AsNumber(Term));
}

FText FKodConstitutionRegistry::ChangeText(const FKodConstChange& C)
{
	switch (C.Kind)
	{
	case 0: return FText::Format(LOCTEXT("CForm", "Staatsform: {0} ({1})"), FText::FromString(C.Text), FormName(C.Value));
	case 1: return FText::Format(LOCTEXT("COffice", "Amt {0}: {1}"), OrganName(C.Holder), FText::FromString(C.Text));
	case 2: return FText::Format(LOCTEXT("CRemoveOffice", "Amt abschaffen: {0}"), OrganName(C.Holder));
	case 3: return FText::Format(LOCTEXT("CLeg", "Legislative: {0}"), LegislatureName(C.Value));
	case 4: return C.Value ? LOCTEXT("CCourtInd", "Gericht unabhängig") : LOCTEXT("CCourtDep", "Gericht abhängig");
	case 5: return FText::Format(LOCTEXT("CGrant", "{0} erhält {1}"), OrganName(C.Holder), PowerName(C.Value));
	case 6: return FText::Format(LOCTEXT("CRevoke", "{0} verliert {1}"), OrganName(C.Holder), PowerName(C.Value));
	case 7: return LOCTEXT("CEmergency", "Notstandsregel");
	case 8: return FText::Format(LOCTEXT("CProc", "Verfahren: {0}"), ProcedureText({C.Value, C.Term, static_cast<uint8>(C.Number)}));
	// An empty title (draft not filled in yet) gets a placeholder instead of a dangling colon.
	case 9: return C.Text.TrimStartAndEnd().IsEmpty() ? LOCTEXT("CAddArtUntitled", "Artikel hinzufügen (ohne Titel)")
		: FText::Format(LOCTEXT("CAddArt", "Artikel hinzufügen: {0}"), FText::FromString(C.Text));
	case 10: return C.Text.TrimStartAndEnd().IsEmpty() ? LOCTEXT("CEditArtUntitled", "Artikel ändern (ohne Titel)")
		: FText::Format(LOCTEXT("CEditArt", "Artikel ändern: {0}"), FText::FromString(C.Text));
	case 11: return FText::Format(LOCTEXT("CRemoveArt", "Artikel {0} streichen"), FText::AsNumber(C.Number));
	default: return FText::Format(LOCTEXT("CAdopt", "Neue Verfassung: {0}"), TemplateName(C.Value));
	}
}

#undef LOCTEXT_NAMESPACE
