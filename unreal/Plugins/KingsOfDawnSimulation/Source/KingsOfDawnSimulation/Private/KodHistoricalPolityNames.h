#pragma once

#include "CoreMinimal.h"

namespace KodHistoricalPolityNames
{
	inline FText DisplayName(const FString& DatasetName)
	{
		static const TMap<FString, FText> Names = {
			// Staatliche Museen zu Berlin, Museum für Asiatische Kunst (OAS1959-23).
			{TEXT("Han Dynasty"), NSLOCTEXT("KodHistoricalPolityNames", "Han", "Han-Dynastie")},
			// LMU München: https://www.dh-lehre.gwi.uni-muenchen.de/?p=58650
			{TEXT("Visigothic Kingdom"), NSLOCTEXT("KodHistoricalPolityNames", "Visigothic", "Westgotenreich")},
			// Bode-Museum, Glossar zur Ausstellung „Der zweite Blick: Frauen“, Eintrag Byzanz.
			{TEXT("Roman Empire"), NSLOCTEXT("KodHistoricalPolityNames", "Roman", "Römisches Reich")},
			{TEXT("Eastern Roman Empire"), NSLOCTEXT("KodHistoricalPolityNames", "EasternRoman", "Oströmisches Reich")},
			{TEXT("Western Roman Empire"), NSLOCTEXT("KodHistoricalPolityNames", "WesternRoman", "Weströmisches Reich")},
			{TEXT("Byzantine Empire"), NSLOCTEXT("KodHistoricalPolityNames", "Byzantine", "Byzantinisches Reich")},
			// Deutsches Archäologisches Institut: https://arachne.dainst.org/entity/2719
			{TEXT("Parthian Empire"), NSLOCTEXT("KodHistoricalPolityNames", "Parthian", "Partherreich")},
			// Münzkabinett Berlin: https://ikmk.smb.museum/ndp/person/509
			{TEXT("Seleucid Empire"), NSLOCTEXT("KodHistoricalPolityNames", "Seleucid", "Seleukidenreich")},
			// Deutsches Historisches Museum, LeMO: Erster Weltkrieg, Kriegserklärungen.
			{TEXT("Ottoman Empire"), NSLOCTEXT("KodHistoricalPolityNames", "Ottoman", "Osmanisches Reich")},
		};
		const FText* Name = Names.Find(DatasetName);
		return Name ? *Name : FText::FromString(DatasetName);
	}
}
