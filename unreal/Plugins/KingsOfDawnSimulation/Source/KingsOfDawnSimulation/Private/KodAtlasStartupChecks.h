#pragma once

#include "CoreMinimal.h"

class FKodConstitutionRegistry;
class FKodLegislationRegistry;
class FKodPolityRegistry;
class FKodSymbolRegistry;

namespace KodAtlasStartupChecks
{
	bool SeedSymbols(FKodPolityRegistry& Polities, FKodSymbolRegistry& Symbols);
	bool SeedConstitution(FKodConstitutionRegistry& Constitutions, uint32 State);
	bool SeedLegislation(FKodLegislationRegistry& Legislation, const FKodConstitutionRegistry* Constitution, uint32 State);
}
