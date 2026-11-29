#include "KodMapTexture.h"

#include "Engine/Texture2D.h"
#include "KodAtlasViewModel.h"
#include "Styling/SlateBrush.h"

namespace
{
	/** Pixels per cell horizontally (cells are 2:1 in an equirectangular map). */
	constexpr int32 PixelsPerCell = 12;
}

void KodUpdateMapTexture(const FKodAtlasViewModel& ViewModel, TObjectPtr<UTexture2D>& Texture, FSlateBrush& Brush)
{
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	ViewModel.RenderPixels(PixelsPerCell, Pixels, W, H);
	if (!Texture || Texture->GetSizeX() != W || Texture->GetSizeY() != H)
	{
		Texture = UTexture2D::CreateTransient(W, H, PF_B8G8R8A8, TEXT("KodAtlasMap"));
		Texture->Filter = TF_Nearest;
		Texture->SRGB = true;
		Texture->NeverStream = true;
		Brush.SetResourceObject(Texture);
		Brush.ImageSize = FVector2D(W, H);
		Brush.DrawAs = ESlateBrushDrawType::Image;
	}
	FTexture2DMipMap& Mip = Texture->GetPlatformData()->Mips[0];
	void* Data = Mip.BulkData.Lock(LOCK_READ_WRITE);
	FMemory::Memcpy(Data, Pixels.GetData(), Pixels.Num() * sizeof(FColor));
	Mip.BulkData.Unlock();
	Texture->UpdateResource();
}
