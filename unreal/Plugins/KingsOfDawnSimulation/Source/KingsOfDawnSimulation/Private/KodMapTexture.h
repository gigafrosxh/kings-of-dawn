// Renders an atlas view model into a transient texture for Slate (shared by the
// scenario selection and the atlas screen, #79).
#pragma once

#include "CoreMinimal.h"
#include "UObject/ObjectPtr.h"

class FKodAtlasViewModel;
class UTexture2D;
struct FSlateBrush;

/** (Re)creates `Texture` if needed, uploads the current map image and points `Brush` at it.
 *  The caller keeps `Texture` alive (UPROPERTY). */
void KodUpdateMapTexture(const FKodAtlasViewModel& ViewModel, TObjectPtr<UTexture2D>& Texture, FSlateBrush& Brush);
