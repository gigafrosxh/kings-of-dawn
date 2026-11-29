// Window capture for visual release checks (development/test aid, #63).
#pragma once

#include "CoreMinimal.h"

class ULocalPlayer;

/** Writes a PNG of the player's game window including UI. Relative paths and
 *  paths outside the macOS sandbox container end up in Saved/Screenshots;
 *  the real path is logged. */
bool KodCaptureWindow(const ULocalPlayer* Player, const FString& Path);
