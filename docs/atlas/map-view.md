# Kartenansicht des historischen Atlas (F-02, Issue #12)

Die Kartenansicht zeigt den ausgelieferten Atlas (`Content/Atlas/cliopatria.koda`, erzeugt mit `scripts/build-atlas.sh`) auf dem 100 × 100-Zellenraster des Karten-Prototyps (#9/#60). Für die Zell-ID gilt `id = row × 100 + col`; Zeile 0 liegt im Süden, Spalte 0 bei 180° W. Das Raster ist äquirektangulär, eine Zelle misst 3,6° × 1,8°.

## Aufruf

- Im Spiel: Nach „Szenario starten“ öffnet sich die Karte im gewählten Startjahr.
- Direkt: `KingsOfDawn -KodAtlasView [-KodAtlasYear=476] [-KodAtlasScreenshot=datei.png]`. Jahre werden astronomisch angegeben, 100 v. Chr. ist also `-99`. Mit Screenshot wird nach 3 s das Fensterbild geschrieben und das Spiel nach 6 s beendet.

## Bedienung

- **Zeitstand:** Mit ±1, ±10 und ±100 verschiebst du das Jahr. Alternativ wählst du eines der 24 Abnahme-Jahre: die 22 Jahrhundert-Referenzjahre, 2024 und das aktuelle Jahr. Die Pfeiltasten ←/→ verschieben um 1 Jahr, mit Strg um 10 und mit Umschalt um 100.
- **Ebene:**
  - *Herrschaft* zeigt de facto, wer regiert.
  - *Anspruch* zeigt de jure die übergeordneten Gesamtgebilde, etwa Reiche mit Kolonien.
- **Klick auf eine Zelle** zeigt Herrscher, Anspruch und Unsicherheit. Dazu kommt die Herkunft: Quelle, Datensatz und Lizenz.
- **Darstellung:**
  - Grenzen zwischen Territorien sind dunkel.
  - Unsichere Grenzen sind schraffiert.
  - Gemeldete Überlappungen sind rot umrandet.
  - Die Auswahl ist golden umrandet.
- **Datenlücken** werden mit ihrem Grund angezeigt (z. B. 2026: Cliopatria endet 2024). Es wird nichts interpoliert.
- **Quellen:** Name, Version und Attribution aus dem Manifest, wie ADR-0004 es verlangt.

## Darstellung (ab v0.2.6, #86/#87)

- **Auflösung:** Die Karte wird direkt aus den Atlas-Polygonen gerastert, mit 4096 × 2048 Pixeln für die ganze Welt (`kod_atlas_render`, Pixelmittelpunkte, exakt ganzzahlig). Das 100 × 100-Raster bleibt nur für die Simulation (`SpatialCell`).
- **Land und Meer:** Die Grundkarte ist Natural Earth Land 1:50m v5.1.2 (gemeinfrei, Quelle I im Manifest). Land, Meer und Küsten sind in jedem Jahr sichtbar. Land ohne Staat in den Daten erscheint neutral (sandfarben). Staatsflächen werden auf das Land beschnitten.
- **Linien:** Grenzen zwischen Staaten sind dunkel, Küsten dunkelbraun, der gewählte oder hervorgehobene Staat ist golden umrandet.
- **Bedienung:**
  - Mausrad zoomt (bis 16×) um den Mauszeiger, Ziehen verschiebt die Karte.
  - Ein Klick wählt pixelgenau den Staat und zeigt Herrscher, Anspruch und Quelle.
  - In der Szenariowahl wählt der Klick das Land.

## Grenzen dieser Version

- Noch kein Gelände, keine Städte und keine Namensbeschriftung auf der Karte (F-03, #13).
- Unsichere Grenzen sind in der hochaufgelösten Ansicht noch nicht schraffiert.
- Der 3D-Prototyp aus #60 (`MapPrototypeMode`) bleibt als Rendering-Benchmark erhalten.

![Kartenansicht 1066 n. Chr.](../screenshots/f02-atlas-1066-hires.png)
