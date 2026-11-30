# Provinzeditor (F-04, v0.4)

Der Provinzeditor fasst Kartenzellen zu Provinzen, Bezirken und Gemeinden zusammen. Die Fachlogik liegt im Rust-Crate `kod-geography` (Domain `kod.geography`, Schema 1). Unreal ruft sie über die C-ABI `kod_geo_*` auf (`FKodGeoEditor`) und zeigt sie als Kartenmodus „Provinzeditor“ im Atlas.

## Modell
- **Zelle:** Land oder Meer, Eigentümer (Blatt-Einheit oder „Status unbekannt“), Bevölkerung, Bestände, Gelände, Vorkommen.
- **Einheit:** Provinz (ohne Elternteil), Bezirk (Elternteil ist eine Provinz) oder Gemeinde (Elternteil ist ein Bezirk).
- **Invarianten** (werden nach jeder Änderung geprüft):
  - Jede Landzelle hat genau einen Blatt-Eigentümer oder den Status unbekannt.
  - Meer hat nie einen Eigentümer.
  - Keine Einheit hat zugleich Zellen und Untereinheiten.
- **Bearbeitung:** Jede Änderung ist eine atomare `EditTransaction` mit inversen Operationen. „Rückgängig“ stellt den Zustand bitgleich wieder her (gleicher `StateHash`). Gespeichert werden die letzten 256 Änderungen.
- **Erhalt der Summen:** Bevölkerung und Bestände gehören zur Zelle. Teilen und Vereinen ändern deshalb nur die Zuordnung, nie die Summen.

## Bedienung
1. Kartenmodus **Provinzeditor** wählen.
2. Im Reiter **Verwaltung** einen Namen eingeben und **Neue Provinz** anlegen. Mit **Neue Untereinheit** entsteht unter der aktiven Einheit ein Bezirk oder eine Gemeinde.
3. Auf der Karte Zellen anklicken; sie werden gold markiert. Mit **Zeichnen** oder **Änderung übernehmen** gehen sie an die aktive Einheit.
4. **Teilen** verschiebt die gewählten Zellen der aktiven Einheit in eine neue Nachbareinheit. Den Namen dafür liefert das Namensfeld.
5. **Vereinen** löst die Einheit, der die Auswahl gehört, in die aktive Einheit auf.
6. **Rückgängig** macht die letzte Änderung rückgängig, **Zuordnung entfernen** setzt Zellen auf „unbekannt“.
7. Reiter **Ressourcen**: Gelände und Vorkommen lassen sich nur im Sandbox-Modus ändern (Startparameter `-KodGeoSandbox`).

Weitere Startparameter für Tests: `-KodAtlasMode=admin`. Der UI-Smoke-Test heißt `KingsOfDawn.Geography.EditorUi`.

## Einschränkungen (v0.4)
- Das Gitter hat 1° × 1° (360 × 180 Zellen) aus der Natural-Earth-Landmaske. Feinere Zellen folgen mit dem Zoom-LOD.
- Bevölkerung und Bestände sind 0, weil noch keine Datenquelle angebunden ist. Es werden keine Werte erfunden.
- Die Zellauswahl geschieht per Klick auf einzelne Zellen. Pinsel und Rahmenauswahl fehlen noch.
- Zerteilte Einheiten (z. B. Inseln) sind erlaubt und erscheinen im Prüfbericht. Ein Verbot ist nicht vorgesehen.
- Der Editorstand wird noch nicht im Spielstand gespeichert. `kod_geo_save` und `kod_geo_load` existieren, sind aber noch nicht an die UI angeschlossen.

## Staaten (F-05, v0.5)

Der Kartenmodus **Staaten** zeigt die Staaten des Spielstands auf den Provinzen des Provinzeditors. Die Fachlogik liegt im Rust-Crate `kod-polity` (Domain `kod.polity`), Unreal ruft sie über `kod_polity_*` auf (`FKodPolityRegistry`).

- **Gründen:** Provinz auf der Karte anklicken, Namen eingeben, **Staat gründen**. Ohne gewählte Provinz wird der Staat im Exil gegründet. Gebiet, das schon einem Staat gehört, ist nicht erlaubt; dafür gibt es Sezession oder Übernahme.
- **Übersicht:** Staatsname, Staatsform, Hauptstadt, Amtssprache und Status. Dazu umbenennen und auflösen; aufgelöst werden kann ein Staat erst, wenn er keine abhängigen Staaten mehr hat.
- **Identität:** Staatsform, Bürgerrecht und Farbe; Amtssprachen und Hymne werden mit **Identität speichern** übernommen.
- **Territorium:** **Provinz übernehmen**, **Als Hauptstadt** und **Sezession**.
- **Fusion und Anerkennung** stehen je Zeile in der Staatenliste.
  - Eine Fusion addiert Vermögen und Schulden exakt.
  - Besitz und Anerkennung sind getrennt: Eine Übernahme ändert keine Anerkennung, und eine Anerkennung ändert keinen Besitz.

Startparameter: `-KodAtlasMode=states`. UI-Smoke-Test: `KingsOfDawn.Polity.StatesUi`.

Einschränkungen (v0.5):
- Vermögen und Schulden stehen auf 0, bis der Staatshaushalt (F-15) sie verwaltet; `kod_polity_set_finances` ist der vorläufige Einstieg dafür.
- Feiertage gibt es nur über die ABI, noch nicht in der UI.
- Kolonie-, Protektorats- und Vasallenbeziehungen gibt es im Kern und in der ABI, noch nicht in der UI.
- Staaten und Provinzen werden noch nicht im Spielstand gespeichert.
