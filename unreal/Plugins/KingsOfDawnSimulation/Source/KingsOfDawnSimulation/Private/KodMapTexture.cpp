#include "KodMapTexture.h"

#include "Engine/Texture2D.h"
#include "KodAtlasViewModel.h"
#include "Styling/SlateBrush.h"

UTexture2D* KodUploadTexture(const TArray<FColor>& Pixels, int32 W, int32 H, UTexture2D* Texture, FSlateBrush& Brush, const TCHAR* Name)
{
	if (!Texture || Texture->GetSizeX() != W || Texture->GetSizeY() != H)
	{
		Texture = UTexture2D::CreateTransient(W, H, PF_B8G8R8A8, Name);
		Texture->Filter = TF_Bilinear; // smooth edges when zoomed (#86)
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
	return Texture;
}

void KodUpdateMapTexture(const FKodAtlasViewModel& ViewModel, TObjectPtr<UTexture2D>& Texture, FSlateBrush& Brush)
{
	TArray<FColor> Pixels;
	int32 W = 0, H = 0;
	ViewModel.RenderMap(Pixels, W, H);
	Texture = KodUploadTexture(Pixels, W, H, Texture, Brush, TEXT("KodAtlasMap"));
}
