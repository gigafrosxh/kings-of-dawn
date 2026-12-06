#include "KodSymbolRegistry.h"

#include "Brushes/SlateDynamicImageBrush.h"
#include "KingsOfDawnSimulationLog.h"
#include "kod_ffi.h"

#define LOCTEXT_NAMESPACE "KodSymbol"

namespace
{
	struct FSymbolUtf8
	{
		explicit FSymbolUtf8(const FString& S) : Conv(*S) {}
		const uint8* Ptr() const { return reinterpret_cast<const uint8*>(Conv.Get()); }
		size_t Len() const { return static_cast<size_t>(Conv.Length()); }
		FTCHARToUTF8 Conv;
	};

	FString SymbolFromUtf8(const TArray<uint8>& Bytes)
	{
		const FUTF8ToTCHAR Conv(reinterpret_cast<const ANSICHAR*>(Bytes.GetData()), Bytes.Num());
		return FString(Conv.Length(), Conv.Get());
	}
}

FKodSymbolRegistry::~FKodSymbolRegistry()
{
	if (Handle)
	{
		kod_symbol_destroy(Handle);
	}
}

bool FKodSymbolRegistry::Create()
{
	if (Handle || kod_symbol_create(KOD_ABI_VERSION, &Handle) != KOD_STATUS_OK)
	{
		UE_LOG(LogKodSimulation, Error, TEXT("kod_symbol_create failed: %s"), *FKodSimulationHandle::LastError());
		return false;
	}
	return true;
}

FString FKodSymbolRegistry::GetText(uint32 Owner, uint8 Slot) const
{
	size_t Len = 0;
	if (kod_symbol_get_text(Handle, Owner, Slot, nullptr, 0, &Len) != KOD_STATUS_BUFFER_TOO_SMALL)
	{
		return FString();
	}
	TArray<uint8> Bytes;
	Bytes.SetNumUninitialized(static_cast<int32>(Len));
	kod_symbol_get_text(Handle, Owner, Slot, Bytes.GetData(), Len, &Len);
	return SymbolFromUtf8(Bytes);
}

FString FKodSymbolRegistry::ExportSvg(uint32 Owner, uint8 Slot) const
{
	size_t Len = 0;
	if (kod_symbol_export_svg(Handle, Owner, Slot, nullptr, 0, &Len) != KOD_STATUS_BUFFER_TOO_SMALL)
	{
		return FString();
	}
	TArray<uint8> Bytes;
	Bytes.SetNumUninitialized(static_cast<int32>(Len));
	kod_symbol_export_svg(Handle, Owner, Slot, Bytes.GetData(), Len, &Len);
	return SymbolFromUtf8(Bytes);
}

uint32 FKodSymbolRegistry::GetRevision(uint32 Owner) const
{
	uint32 Revision = 0;
	kod_symbol_revision(Handle, Owner, &Revision);
	return Revision;
}

TArray<uint8> FKodSymbolRegistry::Render(uint32 Owner, uint8 Slot, int32 Width, int32 Height) const
{
	TArray<uint8> Rgba;
	Rgba.SetNumUninitialized(Width * Height * 4);
	size_t Len = 0;
	if (kod_symbol_render(Handle, Owner, Slot, Width, Height, Rgba.GetData(), Rgba.Num(), &Len) != KOD_STATUS_OK)
	{
		Rgba.Reset();
	}
	return Rgba;
}

TArray<uint8> FKodSymbolRegistry::RenderText(const FString& Text, int32 Width, int32 Height, FString& OutError)
{
	TArray<uint8> Rgba;
	Rgba.SetNumUninitialized(Width * Height * 4);
	size_t Len = 0;
	const FSymbolUtf8 T(Text);
	if (kod_symbol_render_text(T.Ptr(), T.Len(), Width, Height, Rgba.GetData(), Rgba.Num(), &Len) != KOD_STATUS_OK)
	{
		OutError = FKodSimulationHandle::LastError();
		Rgba.Reset();
	}
	return Rgba;
}

TSharedPtr<FSlateDynamicImageBrush> FKodSymbolRegistry::MakeBrush(const TArray<uint8>& Rgba, int32 Width, int32 Height, const FString& Name)
{
	if (Rgba.Num() != Width * Height * 4)
	{
		return nullptr;
	}
	TArray<uint8> Bgra = Rgba;
	for (int32 i = 0; i < Bgra.Num(); i += 4)
	{
		Swap(Bgra[i], Bgra[i + 2]);
	}
	return FSlateDynamicImageBrush::CreateWithImageData(FName(*Name), FVector2D(Width, Height), Bgra);
}

bool FKodSymbolRegistry::Finish(EKodStatus Status, const uint32& Code)
{
	if (Status != EKodStatus::Ok || Code != 0)
	{
		Message = FText::Format(LOCTEXT("Rejected", "Abgelehnt: {0}"), FText::FromString(FKodSimulationHandle::LastError()));
		ChangedDelegate.Broadcast();
		return false;
	}
	Message = FText::GetEmpty();
	ChangedDelegate.Broadcast();
	return true;
}

bool FKodSymbolRegistry::SetText(uint32 Owner, uint8 Slot, const FString& Text)
{
	uint32 Code = 0;
	const FSymbolUtf8 T(Text);
	return Finish(static_cast<EKodStatus>(kod_symbol_set(Handle, Owner, Slot, T.Ptr(), T.Len(), &Code)), Code);
}

bool FKodSymbolRegistry::ImportSvg(uint32 Owner, uint8 Slot, const FString& Svg, const FString& License, const FString& Author, const FString& Source)
{
	uint32 Code = 0;
	const FSymbolUtf8 S(Svg), L(License), A(Author), Q(Source);
	return Finish(static_cast<EKodStatus>(kod_symbol_import_svg(Handle, Owner, Slot, S.Ptr(), S.Len(), L.Ptr(), L.Len(), A.Ptr(), A.Len(), Q.Ptr(), Q.Len(), &Code)), Code);
}

bool FKodSymbolRegistry::SetAnthem(uint32 Owner, const FString& Title, const FString& File, const FString& License, const FString& Author)
{
	uint32 Code = 0;
	const FSymbolUtf8 T(Title), F(File), L(License), A(Author);
	return Finish(static_cast<EKodStatus>(kod_symbol_set_anthem(Handle, Owner, T.Ptr(), T.Len(), F.Ptr(), F.Len(), L.Ptr(), L.Len(), A.Ptr(), A.Len(), &Code)), Code);
}

#undef LOCTEXT_NAMESPACE
