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

## Nachtrag: Rasterung auf SpatialCell (Schritt 2 der Umsetzung, Issue #12)

- **Gitter:** `CellGrid` ist ein äquirektangulares Gitter über Länge `[-180°, 180°)` und Breite `[-90°, 90°)`. Die Zell-ID ist zeilenweise wie im Karten-Prototyp (#9/#60): `id = row * cols + col`. Spalte 0 liegt bei -180°, Zeile 0 bei -90° (Süden). Zellgrößen müssen ganze Mikrograd ergeben.
- **Zuordnung:** Eine Zelle gehört zu einer Grenzversion, wenn ihr Mittelpunkt strikt im Territorium liegt (Löcher ausgenommen).
- **Ebenen:** de facto ergibt höchstens einen Herrscher je Zelle. de jure ergibt eine sortierte Liste von Anspruchstellern, Ansprüche dürfen sich überlappen. `uncertain` wird gesetzt, sobald eine beteiligte Grenze unsicher ist (schraffierte Darstellung).
- **Keine stille Auflösung:** Überlappende de-facto-Grenzen werden im `RasterReport` mit allen Grenz-IDs gemeldet. Für ein deterministisches Ergebnis gewinnt die niedrigste Staats-ID. Jahre mit Lücke oder ohne Daten werden als `year_gap` markiert.
- **Herkunft:** Jede Zelle führt die Grenz-ID, die ihren de-facto-Herrscher gesetzt hat. Über `Atlas::provenance` führt sie zur Quelle zurück.
