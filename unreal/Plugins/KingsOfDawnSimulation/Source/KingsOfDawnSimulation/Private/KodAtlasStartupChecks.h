#pragma once

#include "CoreMinimal.h"

class FKodConstitutionRegistry;
class FKodLegislationRegistry;

namespace KodAtlasStartupChecks
{
	bool SeedConstitution(FKodConstitutionRegistry& Constitutions, uint32 State);
	bool SeedLegislation(FKodLegislationRegistry& Legislation, const FKodConstitutionRegistry* Constitution, uint32 State);
}
