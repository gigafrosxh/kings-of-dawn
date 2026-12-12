#include "KodPolityRegistry.h"

#include "Dom/JsonObject.h"
#include "KingsOfDawnSimulationLog.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodPolity"

namespace
{
	EKodStatus PStatus(KodStatus Status) { return static_cast<EKodStatus>(static_cast<int32>(Status)); }

	struct FUtf8
	{
		explicit FUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	TArray<uint32> Ids(const TArray<TSharedPtr<FJsonValue>>& Values)
	{
		TArray<uint32> Out;
		for (const TSharedPtr<FJsonValue>& V : Values)
		{
			Out.Add(static_cast<uint32>(V->AsNumber()));
		}
		return Out;
	}
}

FKodPolityRegistry::~FKodPolityRegistry()
{
	if (Handle)
	{
		kod_polity_destroy(Handle);
	}
}

bool FKodPolityRegistry::Create()
{
	if (Handle || kod_polity_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_polity_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	Refresh();
	return true;
}

void FKodPolityRegistry::Refresh()
{
	size_t Len = 0;
	TArray<uint8> Bytes;
	if (kod_polity_view_json(Handle, nullptr, 0, &Len) == KOD_STATUS_BUFFER_TOO_SMALL)
	{
		Bytes.SetNumUninitialized(static_cast<int32>(Len));
		kod_polity_view_json(Handle, Bytes.GetData(), Len, &Len);
	}
	const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
	const FString Json(Conv.Length(), Conv.Get());
	TSharedPtr<FJsonObject> Root;
	Polities.Reset();
	Owners.Reset();
	if (FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Json), Root) && Root.IsValid())
	{
		Errors = Root->GetIntegerField(TEXT("errors"));
		for (const TSharedPtr<FJsonValue>& V : Root->GetArrayField(TEXT("polities")))
		{
			const TSharedPtr<FJsonObject> O = V->AsObject();
			FKodPolityInfo P;
			P.Id = static_cast<uint32>(O->GetIntegerField(TEXT("id")));
			P.Name = O->GetStringField(TEXT("name"));
			P.Form = static_cast<uint8>(O->GetIntegerField(TEXT("form")));
			P.Color = static_cast<uint32>(O->GetNumberField(TEXT("color")));
			P.Status = static_cast<uint8>(O->GetIntegerField(TEXT("status")));
			P.Capital = static_cast<uint32>(O->GetIntegerField(TEXT("capital")));
			P.Seat = static_cast<uint32>(O->GetIntegerField(TEXT("seat")));
			P.Citizenship = static_cast<uint8>(O->GetIntegerField(TEXT("citizenship")));
			P.Assets = static_cast<int64>(O->GetNumberField(TEXT("assets")));
			P.Debts = static_cast<int64>(O->GetNumberField(TEXT("debts")));
			P.Territory = Ids(O->GetArrayField(TEXT("territory")));
			for (const TSharedPtr<FJsonValue>& L : O->GetArrayField(TEXT("languages")))
			{
				P.Languages.Add(L->AsString());
			}
			O->TryGetStringField(TEXT("anthem"), P.Anthem);
			P.Overlord = static_cast<uint32>(O->GetIntegerField(TEXT("overlord")));
			P.Relation = static_cast<uint8>(O->GetIntegerField(TEXT("relation")));
			P.RecognizedBy = Ids(O->GetArrayField(TEXT("recognized_by")));
			for (const uint32 T : P.Territory)
			{
				Owners.Add(T, P.Id);
			}
			Polities.Add(MoveTemp(P));
		}
	}
	ChangedDelegate.Broadcast();
}

bool FKodPolityRegistry::Finish(EKodStatus Status, const uint32& Code)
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

uint32 FKodPolityRegistry::OwnerOf(uint32 Territory) const
{
	const uint32* Owner = Owners.Find(Territory);
	return Owner ? *Owner : 0;
}

void FKodPolityRegistry::SetActive(uint32 Id)
{
	Active = Find(Id) ? Id : 0;
	ChangedDelegate.Broadcast();
}

void FKodPolityRegistry::SetTab(EKodPolityTab NewTab)
{
	Tab = NewTab;
	ChangedDelegate.Broadcast();
}

FText FKodPolityRegistry::FormName(uint8 Form)
{
	switch (Form)
	{
	case 0: return LOCTEXT("FMonarchy", "Monarchie");
	case 1: return LOCTEXT("FRepublic", "Republik");
	case 2: return LOCTEXT("FFederation", "Bundesstaat");
	case 3: return LOCTEXT("FTheocracy", "Theokratie");
	case 4: return LOCTEXT("FConfederation", "Staatenbund");
	default: return LOCTEXT("FOther", "Sonstige");
	}
}

FText FKodPolityRegistry::StatusName(uint8 Status)
{
	return Status == 0 ? LOCTEXT("SSovereign", "souverän") : Status == 1 ? LOCTEXT("SExile", "Exil") : LOCTEXT("SDissolved", "aufgelöst");
}

FText FKodPolityRegistry::CitizenshipName(uint8 Rule)
{
	return Rule == 0 ? LOCTEXT("CDescent", "Abstammung") : Rule == 1 ? LOCTEXT("CBirth", "Geburtsort") : LOCTEXT("CMixed", "gemischt");
}

bool FKodPolityRegistry::RegisterTerritories(const TArray<uint32>& Territory)
{
	if (Territory.IsEmpty())
	{
		return true;
	}
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_register_territories(Handle, Territory.GetData(), Territory.Num(), &Code)), Code);
}

bool FKodPolityRegistry::Found(const FString& Name, uint8 Form, uint32 Color, const TArray<uint32>& Territory)
{
	uint32 Code = 0, Id = 0;
	const FUtf8 N(Name);
	const bool bOk = Finish(PStatus(kod_polity_found(Handle, N.Ptr(), N.Len(), Form, Color, Territory.GetData(), Territory.Num(),
		Territory.IsEmpty() ? 1 : 0, &Code, &Id)), Code);
	if (bOk)
	{
		SetActive(Id);
	}
	return bOk;
}

bool FKodPolityRegistry::Secede(const TArray<uint32>& Territory, const FString& Name)
{
	const FKodPolityInfo* From = Territory.Num() ? Find(OwnerOf(Territory[0])) : nullptr;
	if (!From)
	{
		Message = LOCTEXT("SecedeNeedsOwner", "Die Provinz gehört keinem Staat.");
		ChangedDelegate.Broadcast();
		return false;
	}
	uint32 Code = 0, Id = 0;
	const FUtf8 N(Name);
	const uint32 Color = (From->Color ^ 0x5A3C1E) & 0xFFFFFF;
	const bool bOk = Finish(PStatus(kod_polity_secede(Handle, From->Id, Territory.GetData(), Territory.Num(), N.Ptr(), N.Len(), From->Form, Color, &Code, &Id)), Code);
	if (bOk)
	{
		SetActive(Id);
	}
	return bOk;
}

bool FKodPolityRegistry::RenameActive(const FString& Name)
{
	uint32 Code = 0;
	const FUtf8 N(Name);
	return Finish(PStatus(kod_polity_rename(Handle, Active, N.Ptr(), N.Len(), &Code)), Code);
}

bool FKodPolityRegistry::DissolveActive()
{
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_dissolve(Handle, Active, &Code)), Code);
}

bool FKodPolityRegistry::MergeIntoActive(uint32 From)
{
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_merge(Handle, From, Active, &Code)), Code);
}

bool FKodPolityRegistry::TransferToActive(const TArray<uint32>& Territory)
{
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_transfer(Handle, Territory.GetData(), Territory.Num(), Active, &Code)), Code);
}

bool FKodPolityRegistry::SetCapital(uint32 Territory)
{
	const FKodPolityInfo* P = Find(Active);
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_set_seats(Handle, Active, Territory, P && P->Seat ? P->Seat : Territory, &Code)), Code);
}

bool FKodPolityRegistry::SetFormColorCitizenship(uint8 Form, uint32 Color, uint8 Citizenship)
{
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_set_form(Handle, Active, Form, Color, Citizenship, &Code)), Code);
}

bool FKodPolityRegistry::SetIdentity(const FString& LanguagesCsv, const FString& Anthem)
{
	TArray<FString> Parts;
	LanguagesCsv.ParseIntoArray(Parts, TEXT(","), true);
	for (FString& P : Parts)
	{
		P.TrimStartAndEndInline();
	}
	Parts.RemoveAll([](const FString& P) { return P.IsEmpty(); });
	const FUtf8 L(FString::Join(Parts, TEXT("\n"))), A(Anthem.TrimStartAndEnd());
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_set_identity(Handle, Active, L.Ptr(), L.Len(), A.Ptr(), A.Len(), nullptr, nullptr, nullptr, 0, 0, &Code)), Code);
}

bool FKodPolityRegistry::Recognize(uint32 By, bool bRecognized)
{
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_recognize(Handle, By, Active, bRecognized ? 1 : 0, &Code)), Code);
}

bool FKodPolityRegistry::SetRelation(uint32 Overlord, uint8 Kind)
{
	uint32 Code = 0;
	return Finish(PStatus(kod_polity_set_relation(Handle, Active, Overlord, Kind, &Code)), Code);
}

bool FKodPolityRegistry::SaveState(TArray<uint8>& Out) const
{
	size_t Len = 0;
	if (!Handle || kod_polity_save(Handle, nullptr, 0, &Len) != KOD_STATUS_BUFFER_TOO_SMALL)
	{
		return false;
	}
	Out.SetNumUninitialized(static_cast<int32>(Len));
	return kod_polity_save(Handle, Out.GetData(), Len, &Len) == KOD_STATUS_OK && Len == static_cast<size_t>(Out.Num());
}

TFunction<void()> FKodPolityRegistry::PrepareRestore(const TArray<uint8>* Bytes)
{
	KodPolity* Loaded = nullptr;
	const KodStatus Status = Bytes
		? kod_polity_load(KOD_ABI_VERSION, Bytes->GetData(), static_cast<size_t>(Bytes->Num()), &Loaded)
		: kod_polity_create(KOD_ABI_VERSION, &Loaded);
	if (Status != KOD_STATUS_OK || !Loaded)
	{
		UE_LOG(LogKodSimulation, Warning, TEXT("Game load: polity state rejected: %s"), *FKodSimulationHandle::LastError());
		return TFunction<void()>();
	}
	// The new handle is released if the load is abandoned before the step runs.
	const TSharedRef<KodPolity*> Hold = MakeShareable(new KodPolity*(Loaded), [](KodPolity** P) { if (*P) { kod_polity_destroy(*P); } delete P; });
	return [this, Hold]()
	{
		if (Handle)
		{
			kod_polity_destroy(Handle);
		}
		Handle = *Hold;
		*Hold = nullptr;
		Message = FText::GetEmpty();
		Refresh();
		if (!Find(Active))
		{
			Active = Polities.IsEmpty() ? 0 : Polities[0].Id;
			ChangedDelegate.Broadcast();
		}
	};
}

#undef LOCTEXT_NAMESPACE
