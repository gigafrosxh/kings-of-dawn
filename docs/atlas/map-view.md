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

## Grenzen dieser Version

- Die Karte hat noch keine Land/Meer-Maske und kein Gelände. Gebiete ohne Herrscher in den Daten erscheinen dunkel. Küstenlinien aus Natural Earth (Quelle E) folgen später.
- Die Auflösung ist auf das 100 × 100-Spielraster begrenzt. Kleine Staaten können darin verschwinden, wenn kein Zellmittelpunkt in ihrem Gebiet liegt.
- Der 3D-Prototyp aus #60 (`MapPrototypeMode`, Instanzen je Farbe) bleibt als Rendering-Benchmark erhalten. Die Atlas-Karte nutzt stattdessen eine Textur je Jahr, weil Instanzgruppen je Farbe mit rund 200 Staaten nicht skalieren.

![Kartenansicht 101 n. Chr. (verpackter Build)](../screenshots/f02-atlas-101.png)
