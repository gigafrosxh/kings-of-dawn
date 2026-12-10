# Kartenansicht des historischen Atlas (F-02, Issue #12)

Die Kartenansicht zeigt den ausgelieferten Atlas (`Content/Atlas/cliopatria.koda`, erzeugt mit `scripts/build-atlas.sh`) auf dem 100 × 100-Zellenraster des Karten-Prototyps (#9/#60). Für die Zell-ID gilt `id = row × 100 + col`; Zeile 0 liegt im Süden, Spalte 0 bei 180° W. Das Raster ist äquirektangulär, eine Zelle misst 3,6° × 1,8°.

## Aufruf

- Im Spiel: Nach „Szenario starten“ öffnet sich die Karte im gewählten Startjahr.
- Direkt: `KingsOfDawn -KodAtlasView [-KodAtlasYear=476] [-KodAtlasScreenshot=datei.png]`. Jahre werden astronomisch angegeben, 100 v. Chr. ist also `-99`. Mit Screenshot wartet das Spiel 3 s, schreibt das Fensterbild und beendet sich anschließend. Der Exit-Code ist 0 bei Erfolg und 1, wenn mindestens eine der angeforderten Atlas-Paketprüfungen (`-Kod*Check`) fehlschlägt. Ohne Screenshot beendet ein Prüffehler das Spiel mit Exit-Code 1.

## Paketprüfung

- `-KodAdministrationCheck` und `-KodBudgetCheck` starten den Atlas für den gesamten Prüflauf im Jahr 1936. Ihre Prüfdaten verwenden moderne Ressorts und die Einkommensteuer im Realismus-Modus. Das gilt auch bei einem abweichenden `-KodAtlasYear`.
- Das Log meldet das Prüfjahr auf Stufe `Display`. Fehlgeschlagene Schritte der Verwaltungs- und Haushaltsprüfung erscheinen als Warnungen mit Prüfname, Schritt und verfügbarer Fehlermeldung. Für einen Währungs-Negativtest mit `-KodAtlasYear=1935 -KodCurrencyCheck` die beiden anderen Prüfflags weglassen.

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

## Gelände (F-03)

- **Zoom-LOD (F-03):** Ab der Zoomstufe, in der das 4096 × 2048-Grundbild gröber als der Bildschirm wird, rendert die Karte den sichtbaren Ausschnitt nach kurzer Ruhe (0,12 s) neu aus den Polygonen (`kod_atlas_render_window`, virtuelle Weltbreite bis 131072 px, Ausschnitt bis 2048 px). Der Ausschnitt ist pixelgleich mit einem Vollbild dieser Auflösung und läuft über den Antimeridian. Politisch und Land/Meer; Gelände bleibt beim GEBCO-Raster.
- Der Modus **Gelände** zeigt GEBCO_2026 mit einer abgestuften Höhenfarbskala und leichter Reliefschattierung. Hover zeigt die Höhe in Metern.
- Das ausgelieferte Raster ist 4096 × 2048, nordorientiert, west-nach-ost, signed int16 in Metern. Es entsteht durch flächengewichtete Mittelung des globalen 15-Bogensekunden-Rasters.
- Reproduktion: `python3 -m pip install -r scripts/requirements-gebco.txt`, danach `scripts/build-gebco-terrain.sh /pfad/zu/GEBCO_2026.zip`. Die Quelldatei ist 4 GB groß und wird nicht ins Repo kopiert. Das reduzierte Raster (16 MB) wird ebenfalls nicht committet: es liegt im Datencache unter `gebco-2026/` (Standard `../data-cache/gebco-2026`), `scripts/stage-gebco-terrain.sh` prüft seine SHA-256 gegen `data/sources/manifest.json` (`shipped_asset`) und kopiert es nach `unreal/Content/Atlas/`; `scripts/package-mac.sh` ruft das vor dem Packen auf. Fehlt das Raster im Editor, bleibt der Geländemodus ohne Höhen und meldet das im Hover.
- Der Modus **Klima** zeigt das **heutige Klima (1991–2020)** als Köppen-Geiger-Klassen aus Beck et al. (2023), 0,1°-Karte (3600 × 1800, uint8, 0 = Meer, 1–30 laut `legend.txt`, Originalfarben der Veröffentlichung). Er ist ausdrücklich keine historische Klimarekonstruktion; Hover zeigt Klasse und Beschreibung. Quelle K im Manifest: figshare v2 (doi:10.6084/m9.figshare.21789074.v2), CC BY 4.0 laut figshare-Datensatz (die GloH2O-Seite verlinkt fälschlich BY-NC). Reproduktion: `python3 -m pip install -r scripts/requirements-koppen.txt`, dann `scripts/build-koppen-climate.sh <data-cache>/koppen-geiger-v2/koppen_geiger_tif.zip`; das Raster bleibt im Datencache und `scripts/stage-data-asset.sh K` stagt es beim Packen.
- Datencredit: GEBCO Bathymetric Compilation Group 2026, *The GEBCO_2026 Grid*, DOI [10.5285/4f68d5c7-45eb-f999-e063-7086abc036fa](https://doi.org/10.5285/4f68d5c7-45eb-f999-e063-7086abc036fa). Die Quelle ist Public Domain; die GEBCO-Attribution erscheint in den Kartenquellen. Nutzungsbedingungen: <https://www.gebco.net/data-products/gridded-bathymetry/terms-of-use> – kein Anschein offizieller Billigung durch GEBCO/IHO/IOC, das Raster ist als gemittelte Ableitung gekennzeichnet und nicht für Navigation geeignet.

## Grenzen dieser Version

- Noch keine Städte und keine Namensbeschriftung auf der Karte (F-03, #13).
- Unsichere Grenzen sind in der hochaufgelösten Ansicht noch nicht schraffiert.
- Der 3D-Prototyp aus #60 (`MapPrototypeMode`) bleibt als Rendering-Benchmark erhalten.

## F-03 in Arbeit

- Die Staatssuche ist auf Jahr und gewählte Herrschafts- oder Anspruchsebene begrenzt. Ein Suchtreffer nutzt dieselbe Auswahl wie ein Kartenklick und rahmt die Staatsfläche ein; am Antimeridian wird das kürzere Längengradintervall verwendet.
- Verschieben und Zoom um den Mauszeiger laufen horizontal über den Antimeridian weiter.
- `Land & Meer` nutzt Landmaske und Küstenlinien von Natural Earth. Dieser Modus zeigt keine Höhen.
- `Gelände` zeigt GEBCO_2026 für Land und Meeresboden (4096 × 2048, Höhen in Metern) mit Quellenangabe. Der Wechsel des Kartenmodus ändert nur die Darstellung.
- Bevölkerung, Wirtschaft, Ressourcen, Versorgung, Kultur, Religion, Klima und Militär erscheinen erst, sobald belegte Wertequellen vorliegen. Die Simulation enthält dafür noch keine autoritativen Daten.

![Kartenansicht 1066 n. Chr.](../screenshots/f02-atlas-1066-hires.png)
