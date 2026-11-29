# ADR-0005 – Datenmodell des historischen Atlas

- Status: angenommen (Issue #12, F-02, Schritt 1)
- Bereich: `rust/crates/atlas` (Crate `kod-atlas`)

## Kontext

F-02 verlangt zeitabhängige Grenzen mit Herkunftsnachweis, getrennte Ebenen für de facto und de jure, unsichere Gebiete, keine stille Interpolation und explizit gemeldete Lücken. Die Daten werden offline aus den Quellen in `data/sources/manifest.json` aufbereitet (ADR-0004) und mit dem Spiel ausgeliefert.

## Entscheidung

- **Gültigkeit** als halboffenes Intervall `[from, to)` in astronomischen Jahren (`ValidityInterval`, nie leer), wie in F-01.
- **Objekte:** `PolityAssertion` (Staat mit Name und Datengüte je Intervall) und `BorderVersion` (Territorium je Staat, Ebene `DeFacto`/`DeJure`, `Certainty`, `Precision` Jahr/Jahrhundert). Jedes Objekt trägt eine `SourceRef` (Quell-ID aus dem Manifest, Datensatz-ID, Lizenz des Datensatzes).
- **Geometrie** in ganzzahligen Mikrograd (WGS84 × 10⁶, `i32`). Alle Prüfungen sind exakt ganzzahlig und damit plattformunabhängig deterministisch, ohne Gleitkomma. Ringe müssen geschlossen, frei von Selbstüberschneidung und flächig sein. Löcher müssen strikt innerhalb des Außenrings liegen.
- **Abfrage** `Atlas::state_at(year)` liefert nur Objekte, deren Intervall das Jahr enthält. Zwischen zwei Versionen wird nichts interpoliert. Die Abdeckung ist `Covered`, `Gap` (deklarierte Lücke) oder `Undeclared` (fehlende Daten, müssen in Abnahmetests auffallen).
- **Lizenzregel des Inhabers (#57)** wird beim Erzeugen *und* beim Laden erzwungen. Ein Objekt ist nur zulässig, wenn
  - seine Quelle im Manifest steht,
  - die Manifest-Entscheidung Ausliefern erlaubt (`bundle`, `bundle-filtered`, `conditional`),
  - `commercial_use` gesetzt ist
  - und die Datensatzlizenz in der Liste der auslieferbaren Lizenzen dieser Quelle steht.
- **Invarianten:**
  - keine überlappenden Zusicherungen je Staat;
  - höchstens eine Grenzversion je Staat, Ebene und Jahr;
  - jede Grenzversion liegt vollständig in einer Zusicherung ihres Staats.
- **Datenformat:** kanonische Binärkodierung über `kod_core::codec` mit Kennung `KODA` und Formatversion 1. Beim Dekodieren werden alle Invarianten erneut geprüft. Die Prüfsumme ist `StateHash` über die kanonischen Bytes.

## Folgen

- Der Import (Schritt 2) muss Koordinaten runden und ungültige Geometrien reparieren oder ausschließen, statt sie zu übernehmen. Jede Korrektur wird protokolliert.
- Die Selbstüberschneidungsprüfung ist O(n²) je Ring, mit Bounding-Box-Vorfilter. Mit den echten Cliopatria-Daten wird gemessen; bei Bedarf folgt ein Sweep-Verfahren.
- `AtlasSource` (F-01) verlangt einen Datensatz je Staat. Die Anbindung folgt in Schritt 5 und fasst mehrere Zusicherungen eines Staats zusammen.

## Nachtrag: Rasterung auf SpatialCell (Schritt 3, Issue #12)

- **Gitter:** `CellGrid` ist ein äquirektangulares Gitter über Länge `[-180°, 180°)` und Breite `[-90°, 90°)`. Die Zell-ID ist zeilenweise wie im Karten-Prototyp (#9/#60): `id = row * cols + col`. Spalte 0 liegt bei -180°, Zeile 0 bei -90° (Süden). Zellgrößen müssen ganze Mikrograd ergeben.
- **Zuordnung:** Eine Zelle gehört zu einer Grenzversion, wenn ihr Mittelpunkt strikt im Territorium liegt (Löcher ausgenommen).
- **Ebenen:** de facto ergibt höchstens einen Herrscher je Zelle. de jure ergibt eine sortierte Liste von Anspruchstellern, Ansprüche dürfen sich überlappen. `uncertain` wird gesetzt, sobald eine beteiligte Grenze unsicher ist (schraffierte Darstellung).
- **Keine stille Auflösung:** Überlappende de-facto-Grenzen werden im `RasterReport` mit allen Grenz-IDs gemeldet. Für ein deterministisches Ergebnis gewinnt die niedrigste Staats-ID. Jahre mit Lücke oder ohne Daten werden als `year_gap` markiert.
- **Herkunft:** Jede Zelle führt die Grenz-ID, die ihren de-facto-Herrscher gesetzt hat. Über `Atlas::provenance` führt sie zur Quelle zurück.

## Nachtrag: Import-Pipeline (Schritt 2, Issue #12)

- **Werkzeug:** Crate `kod-atlas-import`, CLI `kod-atlas-import <config.json> <manifest.json> <input.geojson> <output.koda> [report.txt]`. Externe Abhängigkeiten gibt es keine. JSON liest ein eigener Parser, der Zahlen als Text behält, damit Koordinaten exakt in Mikrograd umgerechnet werden (kaufmännisch gerundet, ohne Gleitkomma).
- **Konfiguration:** Eine JSON-Datei je Quelle legt fest:
  - die Feldnamen für Schlüssel, Name, Von, Bis und Datensatz-ID;
  - die Jahreszählung (`historical` ohne Jahr 0, oder `astronomical`) und ob das Bis-Jahr inklusiv ist;
  - Datengüte und Präzision.
  Lizenz, Entscheidung und Attribution kommen aus `data/sources/manifest.json`. Die Datensatzlizenz muss dort für die Quelle eingetragen sein.
- **Keine stille Reparatur:** Ein Feature wird ausgeschlossen und mit Grund im Bericht aufgeführt, wenn
  - Felder fehlen,
  - es auf Jahr 0 fällt oder sein Intervall leer ist,
  - der Geometrietyp nicht unterstützt wird,
  - die Geometrie nach dem Runden ungültig ist,
  - oder es sich mit einem anderen Feature desselben Staats zeitlich überschneidet.
  Erhalten bleibt nur das Entfernen doppelter Punkte, die erst durch das Runden entstehen.
- **IDs:** Staats-IDs folgen den sortierten Schlüsseln (ab 1), Grenz-IDs der sortierten Reihenfolge nach Staat und Intervall. Eine dauerhafte ID-Registry über Datensatzversionen hinweg folgt mit den echten Daten.
- Die Cliopatria-Konfiguration steht in `data/import/cliopatria-v0.2.2.json`, der Abnahmebericht in `docs/atlas/acceptance-cliopatria-v0.2.2.md`.

## Nachtrag: Erkenntnisse aus dem echten Import (2026-11-29)

- **Geometrieregeln nach OGC:** Ein Loch darf den Außenring oder ein anderes Loch in genau einem Punkt berühren. Kreuzen, gemeinsame Kanten und mehrere Berührpunkte bleiben ungültig.
- **Protokollierte Reparatur:** Ringe ohne Fläche oder mit weniger als drei verschiedenen Punkten nach dem Runden werden entfernt. Der Bericht zählt sie je Datensatz (`repaired`).
- **Ungültige Geometrie:** Die Zusicherung des Staats bleibt erhalten, nur die Grenzversion fehlt. Der Bericht führt sie unter `missing territory`. Die Lücke ist damit je Staat sichtbar, nicht still.
- **Filter und Ebenen je Quelle:** Ein `filter` (z. B. `Type = POLITY`) schließt Bündnisse aus. Mit `de_jure_name_prefix` landen übergeordnete Gesamtgebilde auf der Anspruchsebene.
- **Deklarierte Lücken** stehen in der Import-Konfiguration (`gaps`).
- **Abnahme:** `kod_atlas::acceptance` prüft die 22 Jahrhundert-Referenzjahre, 2024 und das aktuelle Jahr. Aufruf über `kod-atlas-import check`.

## Nachtrag: Hochaufgelöste Karte und Land-Grundkarte (v0.2.6, #86, #87)

- **Darstellung entkoppelt vom Simulationsraster:** `kod_atlas::render` rastert die Polygone in beliebiger Auflösung. Das Bild ist äquirektangulär, Zeile 0 liegt bei 90° N. Ein Pixel gehört zum Gebiet, wenn sein Mittelpunkt darin liegt (Gerade-Ungerade-Regel, ganzzahlig). Bei Überlappung gewinnt die niedrigste Staats-ID. Das 100 × 100-Raster bleibt für die Simulation bestehen.
- **Land-Grundkarte:** Das Atlasformat ist jetzt Version 2 mit `basemap`, einer Liste von Landpolygonen mit Herkunft. Dateien im Format v1 bleiben lesbar. Die Grundkarte stammt aus Natural Earth Land 1:50m v5.1.2 (Quelle I, gemeinfrei, sha256 im Manifest). `kod-atlas-import land` fügt sie mit denselben Regeln hinzu: runden, Entartetes entfernen, Ungültiges ausschließen, alles protokolliert. `build-atlas.sh` prüft dabei die Prüfsumme.
- **FFI:** `kod_atlas_render`, Id-Bild je Ebene, und `kod_atlas_render_land`, Landmaske. Beide sind additiv, ABI v1 bleibt.
