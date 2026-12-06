#include "KodPersonRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodPerson"

// Names are unique per file: the Shipping unity build merges anonymous namespaces.
namespace
{
	EKodStatus PersonStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FPersonUtf8
	{
		explicit FPersonUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	TArray<uint32> PersonIds(const TArray<TSharedPtr<FJsonValue>>& Values)
	{
		TArray<uint32> Out;
		for (const TSharedPtr<FJsonValue>& V : Values)
		{
			Out.Add(static_cast<uint32>(V->AsNumber()));
		}
		return Out;
	}

	int32 OptYear(const TSharedPtr<FJsonObject>& O, const TCHAR* Field)
	{
		const TSharedPtr<FJsonValue> V = O->TryGetField(Field);
		return V.IsValid() && V->Type == EJson::Number ? static_cast<int32>(V->AsNumber()) : MIN_int32;
	}

	uint32 PersonMask(const TArray<uint8>& Tags)
	{
		uint32 Mask = 0;
		for (const uint8 T : Tags)
		{
			Mask |= 1u << T;
		}
		return Mask;
	}
}

FKodPersonDraft FKodPersonDraft::From(const FKodPersonInfo& P)
{
	FKodPersonDraft D;
	D.Name = P.Name;
	D.Birth = P.Birth;
	D.Origin = P.Origin;
	D.Portrait = P.Portrait;
	D.Education = P.Education;
	D.Profession = P.Profession;
	FMemory::Memcpy(D.Skills, P.Skills, sizeof(D.Skills));
	D.Charisma = P.Charisma;
	D.Loyalty = P.Loyalty;
	D.Traits = PersonMask(P.Traits);
	D.Beliefs = PersonMask(P.Beliefs);
	D.Source = P.Source;
	D.Record = P.Record;
	return D;
}

FKodPersonRegistry::~FKodPersonRegistry()
{
	if (Handle)
	{
		kod_person_destroy(Handle);
	}
}

bool FKodPersonRegistry::Create()
{
	if (Handle || kod_person_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_person_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Refresh();
	return true;
}

void FKodPersonRegistry::Refresh()
{
	size_t Len = 0;
	TArray<uint8> Bytes;
	if (kod_person_view_json(Handle, nullptr, 0, &Len) == KOD_STATUS_BUFFER_TOO_SMALL)
	{
		Bytes.SetNumUninitialized(static_cast<int32>(Len));
		kod_person_view_json(Handle, Bytes.GetData(), Len, &Len);
	}
	const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
	const FString Json(Conv.Length(), Conv.Get());
	TSharedPtr<FJsonObject> Root;
	Persons.Reset();
	Offices.Reset();
	if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid())
	{
		Errors = Root->GetIntegerField(TEXT("errors"));
		for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("persons")))
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodPersonInfo P;
			P.Id = static_cast<uint32>(O->GetNumberField(TEXT("id")));
			P.Name = O->GetStringField(TEXT("name"));
			P.Birth = static_cast<int32>(O->GetNumberField(TEXT("birth")));
			P.Death = OptYear(O, TEXT("death"));
			P.Origin = static_cast<uint32>(O->GetNumberField(TEXT("origin")));
			P.Portrait = static_cast<uint32>(O->GetNumberField(TEXT("portrait")));
			P.Education = static_cast<uint8>(O->GetIntegerField(TEXT("education")));
			P.Profession = static_cast<uint8>(O->GetIntegerField(TEXT("profession")));
			const TArray<TSharedPtr<FJsonValue>>& Skills = O->GetArrayField(TEXT("skills"));
			for (int32 i = 0; i < 5 && i < Skills.Num(); ++i)
			{
				P.Skills[i] = static_cast<uint8>(Skills[i]->AsNumber());
			}
			P.Charisma = static_cast<uint8>(O->GetIntegerField(TEXT("charisma")));
			P.Loyalty = static_cast<uint8>(O->GetIntegerField(TEXT("loyalty")));
			for (const uint32 T : PersonIds(O->GetArrayField(TEXT("traits")))) P.Traits.Add(static_cast<uint8>(T));
			for (const uint32 B : PersonIds(O->GetArrayField(TEXT("beliefs")))) P.Beliefs.Add(static_cast<uint8>(B));
			const TSharedPtr<FJsonObject> Src = O->GetObjectField(TEXT("source"));
			P.bHistorical = Src->GetStringField(TEXT("status")) == TEXT("historical");
			Src->TryGetStringField(TEXT("source"), P.Source);
			Src->TryGetStringField(TEXT("record"), P.Record);
			P.Offices = PersonIds(O->GetArrayField(TEXT("offices")));
			for (const TSharedPtr<FJsonValue>& C : O->GetArrayField(TEXT("career")))
			{
				const TSharedPtr<FJsonObject> CO = C->AsObject();
				FKodCareerInfo Step;
				Step.Office = static_cast<uint32>(CO->GetNumberField(TEXT("office")));
				Step.Title = CO->GetStringField(TEXT("title"));
				Step.Polity = static_cast<uint32>(CO->GetNumberField(TEXT("polity")));
				Step.Kind = static_cast<uint8>(CO->GetIntegerField(TEXT("kind")));
				Step.From = static_cast<int32>(CO->GetNumberField(TEXT("from")));
				Step.To = OptYear(CO, TEXT("to"));
				P.Career.Add(MoveTemp(Step));
			}
			Persons.Add(MoveTemp(P));
		}
		for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("offices")))
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodOfficeInfo Off;
			Off.Id = static_cast<uint32>(O->GetNumberField(TEXT("id")));
			Off.Polity = static_cast<uint32>(O->GetNumberField(TEXT("polity")));
			Off.Kind = static_cast<uint8>(O->GetIntegerField(TEXT("kind")));
			Off.Title = O->GetStringField(TEXT("title"));
			Off.Seats = static_cast<uint8>(O->GetIntegerField(TEXT("seats")));
			Off.Holders = PersonIds(O->GetArrayField(TEXT("holders")));
			Offices.Add(MoveTemp(Off));
		}
	}
	if (!Find(Active))
	{
		Active = Persons.Num() > 0 ? Persons[0].Id : 0;
	}
	ChangedDelegate.Broadcast();
}

bool FKodPersonRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = FText::Format(LOCTEXT("Rejected", "Abgelehnt: {0}"), FText::FromString(FKodSimulationHandle::LastError()));
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	Refresh();
	return true;
}

uint32 FKodPersonRegistry::OfficeOf(uint32 Polity, uint8 Kind) const
{
	const FKodOfficeInfo* O = Offices.FindByPredicate([Polity, Kind](const FKodOfficeInfo& X) { return X.Polity == Polity && X.Kind == Kind; });
	return O ? O->Id : 0;
}

FText FKodPersonRegistry::RoleOf(const FKodPersonInfo& P) const
{
	for (const uint32 Id : P.Offices)
	{
		if (const FKodOfficeInfo* O = FindOffice(Id))
		{
			return FText::FromString(O->Title);
		}
	}
	return ProfessionName(P.Profession);
}

void FKodPersonRegistry::SetActive(uint32 Id)
{
	Active = Find(Id) ? Id : Active;
	ChangedDelegate.Broadcast();
}

void FKodPersonRegistry::SetTab(EKodPersonTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

FText FKodPersonRegistry::OfficeKindName(uint8 Kind)
{
	switch (Kind)
	{
	case 0: return LOCTEXT("KRuler", "Herrscher");
	case 1: return LOCTEXT("KMinister", "Minister");
	case 2: return LOCTEXT("KJudge", "Richter");
	case 3: return LOCTEXT("KOfficial", "Beamter");
	case 4: return LOCTEXT("KGeneral", "General");
	case 5: return LOCTEXT("KEntrepreneur", "Unternehmer");
	case 6: return LOCTEXT("KResearcher", "Forschung");
	default: return FText::GetEmpty();
	}
}

FText FKodPersonRegistry::EducationName(uint8 Education)
{
	switch (Education)
	{
	case 0: return LOCTEXT("ENone", "keine");
	case 1: return LOCTEXT("EBasic", "Volksschule");
	case 2: return LOCTEXT("ESecondary", "Gymnasium");
	case 3: return LOCTEXT("EUniversity", "Universität");
	case 4: return LOCTEXT("EMilitary", "Militärakademie");
	case 5: return LOCTEXT("EClerical", "Priesterseminar");
	default: return FText::GetEmpty();
	}
}

FText FKodPersonRegistry::ProfessionName(uint8 Profession)
{
	switch (Profession)
	{
	case 0: return LOCTEXT("PNone", "ohne Beruf");
	case 1: return LOCTEXT("PPolitician", "Politiker");
	case 2: return LOCTEXT("PJurist", "Jurist");
	case 3: return LOCTEXT("POfficial", "Beamter");
	case 4: return LOCTEXT("PSoldier", "Soldat");
	case 5: return LOCTEXT("PEntrepreneur", "Unternehmer");
	case 6: return LOCTEXT("PScientist", "Wissenschaftler");
	case 7: return LOCTEXT("PClergy", "Geistlicher");
	case 8: return LOCTEXT("PWorker", "Arbeiter");
	case 9: return LOCTEXT("PFarmer", "Bauer");
	default: return FText::GetEmpty();
	}
}

FText FKodPersonRegistry::TraitName(uint8 Trait)
{
	static const FText Names[] = {
		LOCTEXT("TAmbitious", "ehrgeizig"), LOCTEXT("TCautious", "vorsichtig"), LOCTEXT("THonest", "ehrlich"),
		LOCTEXT("TCorrupt", "korrupt"), LOCTEXT("TBrave", "mutig"), LOCTEXT("TCruel", "grausam"),
		LOCTEXT("TKind", "gütig"), LOCTEXT("TPious", "fromm"), LOCTEXT("TReformer", "Reformer"),
		LOCTEXT("TTraditionalist", "traditionsbewusst"), LOCTEXT("TScholarly", "gelehrt"), LOCTEXT("TPragmatic", "pragmatisch")};
	return Trait < UE_ARRAY_COUNT(Names) ? Names[Trait] : FText::GetEmpty();
}

FText FKodPersonRegistry::BeliefName(uint8 Belief)
{
	static const FText Names[] = {
		LOCTEXT("BConservative", "konservativ"), LOCTEXT("BLiberal", "liberal"), LOCTEXT("BSocialist", "sozialistisch"),
		LOCTEXT("BNationalist", "nationalistisch"), LOCTEXT("BMonarchist", "monarchistisch"), LOCTEXT("BRepublican", "republikanisch"),
		LOCTEXT("BReligious", "religiös"), LOCTEXT("BPacifist", "pazifistisch"), LOCTEXT("BMilitarist", "militaristisch")};
	return Belief < UE_ARRAY_COUNT(Names) ? Names[Belief] : FText::GetEmpty();
}

FText FKodPersonRegistry::SkillName(int32 Index)
{
	static const FText Names[] = {
		LOCTEXT("SAdministration", "Verwaltung"), LOCTEXT("SDiplomacy", "Diplomatie"), LOCTEXT("SMilitary", "Militär"),
		LOCTEXT("SEconomy", "Wirtschaft"), LOCTEXT("SScience", "Wissenschaft")};
	return Index >= 0 && Index < UE_ARRAY_COUNT(Names) ? Names[Index] : FText::GetEmpty();
}

TArray<uint8> FKodPersonRegistry::RenderPortrait(uint32 Seed, int32 Width, int32 Height)
{
	TArray<uint8> Rgba;
	Rgba.SetNumUninitialized(Width * Height * 4);
	size_t Len = 0;
	if (kod_person_render_portrait(Seed, Width, Height, Rgba.GetData(), Rgba.Num(), &Len) != KOD_STATUS_OK)
	{
		Rgba.Reset();
	}
	return Rgba;
}

namespace
{
	/** Fills the C draft; the UTF-8 buffers must outlive the call. */
	struct FPersonDraftC
	{
		explicit FPersonDraftC(const FKodPersonDraft& D) : Name(D.Name), Source(D.Source), Record(D.Record)
		{
			C.name = Name.Ptr();
			C.name_len = Name.Len();
			C.birth = D.Birth;
			C.origin = D.Origin;
			C.portrait = D.Portrait;
			C.education = D.Education;
			C.profession = D.Profession;
			FMemory::Memcpy(C.skills, D.Skills, sizeof(C.skills));
			C.charisma = D.Charisma;
			C.loyalty = D.Loyalty;
			C.traits = D.Traits;
			C.beliefs = D.Beliefs;
			C.source = Source.Ptr();
			C.source_len = Source.Len();
			C.record = Record.Ptr();
			C.record_len = Record.Len();
		}
		FPersonUtf8 Name, Source, Record;
		KodPersonDraft C{};
	};
}

bool FKodPersonRegistry::Add(const FKodPersonDraft& Draft)
{
	uint32 Code = 0, Id = 0;
	const FPersonDraftC D(Draft);
	const bool bOk = Finish(PersonStatus(kod_person_add(Handle, &D.C, &Code, &Id)), Code);
	if (bOk)
	{
		SetActive(Id);
	}
	return bOk;
}

bool FKodPersonRegistry::Edit(uint32 Person, const FKodPersonDraft& Draft)
{
	uint32 Code = 0;
	const FPersonDraftC D(Draft);
	return Finish(PersonStatus(kod_person_edit(Handle, Person, &D.C, &Code)), Code);
}

bool FKodPersonRegistry::Die(uint32 Person, int32 Year)
{
	uint32 Code = 0;
	return Finish(PersonStatus(kod_person_die(Handle, Person, Year, &Code)), Code);
}

bool FKodPersonRegistry::Remove(uint32 Person)
{
	uint32 Code = 0;
	return Finish(PersonStatus(kod_person_remove(Handle, Person, &Code)), Code);
}

bool FKodPersonRegistry::Generate(uint64 Seed, uint32 Origin, int32 Year, int32 Count)
{
	uint32 Code = 0, First = 0;
	const bool bOk = Finish(PersonStatus(kod_person_generate(Handle, Seed, Origin, Year, static_cast<uint16>(FMath::Clamp(Count, 0, 65535)), &Code, &First)), Code);
	if (bOk)
	{
		SetActive(First);
	}
	return bOk;
}

bool FKodPersonRegistry::CreateOffice(uint32 Polity, uint8 Kind, const FString& Title, uint8 Seats)
{
	uint32 Code = 0, Id = 0;
	const FPersonUtf8 T(Title);
	return Finish(PersonStatus(kod_person_create_office(Handle, Polity, Kind, T.Ptr(), T.Len(), Seats, &Code, &Id)), Code);
}

bool FKodPersonRegistry::Appoint(uint32 Office, uint32 Person, int32 Year)
{
	uint32 Code = 0;
	return Finish(PersonStatus(kod_person_appoint(Handle, Office, Person, Year, &Code)), Code);
}

bool FKodPersonRegistry::Dismiss(uint32 Office, uint32 Person, int32 Year)
{
	uint32 Code = 0;
	return Finish(PersonStatus(kod_person_dismiss(Handle, Office, Person, Year, &Code)), Code);
}

#undef LOCTEXT_NAMESPACE
