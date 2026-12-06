// F-06 flags, coats of arms and anthems (#16): C++ adapter over kod_symbol_*.
// Symbols cross the ABI in the text form of kod_symbol::text; rendering,
// validation, SVG export and the sanitising import all happen in Rust.
#pragma once

#include "CoreMinimal.h"
#include "KodSimulationHandle.h"

struct KodSymbol;
struct FSlateDynamicImageBrush;

class KINGSOFDAWNSIMULATION_API FKodSymbolRegistry
{
public:
	FKodSymbolRegistry() = default;
	~FKodSymbolRegistry();
	FKodSymbolRegistry(const FKodSymbolRegistry&) = delete;
	FKodSymbolRegistry& operator=(const FKodSymbolRegistry&) = delete;

	bool Create();
	bool IsValid() const { return Handle != nullptr; }

	/** Slot 0 = flag, 1 = coat of arms. Empty when unset. */
	FString GetText(uint32 Owner, uint8 Slot) const;
	uint32 GetRevision(uint32 Owner) const;
	/** RGBA preview of a stored symbol; empty when unset. */
	TArray<uint8> Render(uint32 Owner, uint8 Slot, int32 Width, int32 Height) const;
	/** RGBA preview of a draft; empty and `OutError` set when invalid. */
	static TArray<uint8> RenderText(const FString& Text, int32 Width, int32 Height, FString& OutError);
	/** Slate brush (BGRA upload) of RGBA pixels; unique `Name` per content. */
	static TSharedPtr<FSlateDynamicImageBrush> MakeBrush(const TArray<uint8>& Rgba, int32 Width, int32 Height, const FString& Name);
	FString ExportSvg(uint32 Owner, uint8 Slot) const;

	bool SetText(uint32 Owner, uint8 Slot, const FString& Text);
	bool ImportSvg(uint32 Owner, uint8 Slot, const FString& Svg, const FString& License, const FString& Author, const FString& Source);
	bool SetAnthem(uint32 Owner, const FString& Title, const FString& File, const FString& License, const FString& Author);
	const FText& GetMessage() const { return Message; }

	DECLARE_MULTICAST_DELEGATE(FOnChanged);
	FOnChanged& OnChanged() { return ChangedDelegate; }

private:
	bool Finish(EKodStatus Status, const uint32& Code);
	KodSymbol* Handle = nullptr;
	FText Message;
	FOnChanged ChangedDelegate;
};
