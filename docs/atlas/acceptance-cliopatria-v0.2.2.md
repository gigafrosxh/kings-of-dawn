# F-02 Abnahme: Cliopatria v0.2.2

- Datum: 2026-11-29
- Quelle A: `cliopatria-v0.2.2.zip` (Zenodo 24518977), sha256 `5bd7db6df02f142818cfe9cf8ed92f30ba4331b43c178cfd963c96822e607c44`, MD5 laut Zenodo bestätigt. Inhalt `LICENSE.md`: CC BY 4.0, keine Unterquellen mit abweichenden Bedingungen.
- Konfiguration: [`data/import/cliopatria-v0.2.2.json`](../../data/import/cliopatria-v0.2.2.json)
- Werkzeug: `kod-atlas-import` (Release-Build). Der Import dauert 3 s, die Prüfung 1,2 s.

## Entscheidungen beim Import

- **Jahre:** Cliopatria verwendet das Jahr 0 (`ToYear 0` → `FromYear 1`, z. B. Roman Empire). Die Daten werden deshalb als astronomische Jahre gelesen, `ToYear` inklusive.
- **`Type = RELATION`** (377 Bündnisse wie „Alliance between Elam and Babylonia“) wird ausgefiltert. Bündnisse sind keine Territorien.
- **Namen in Klammern** wie „(British Empire)“ oder „(Russian Federation)“ sind übergeordnete Gesamtgebilde. Sie kommen auf die de-jure-Ebene (Anspruch), ihre Mitglieder auf die de-facto-Ebene. Ohne diese Regel überlappen sich ab 501 n. Chr. bis zu 561 Zellen.
- **Löcher**, die den Außenring in genau einem Punkt berühren, sind nach OGC gültig (588 Fälle). Die Validierung erlaubt das jetzt.
- **Repariert (protokolliert):** 15 Einträge. Bei ihnen wurden Teilflächen entfernt, die nach dem Runden auf Mikrograd keine Fläche mehr hatten.
- **Ohne Territorium (protokolliert):** 14 Einträge mit sich selbst schneidenden Ringen. Der Staat bleibt für das Intervall erhalten, die Fläche fehlt sichtbar.
- **Lücke deklariert:** ab 2025 („Cliopatria endet 2024“).

## Import

```
features: 13246
imported: 12869
polities: 1594
repaired: 15
missing territory: 14
excluded: 377
checksum: dac49e77c8c4dab9833dacdce5a66c2c
```

## Abnahme (Gitter 100 × 100)

Prüfregeln je Jahr:
- Zurückgegeben werden nur Objekte, die in genau diesem Jahr gelten. Es wird nicht interpoliert.
- Jede Grenze ist auf einen Quell-Datensatz mit auslieferbarer Lizenz rückführbar.
- Das Jahr ist entweder abgedeckt oder eine deklarierte Lücke.
- Staaten ohne Fläche werden gezählt.
- Überlappungen in der de-facto-Ebene werden gemeldet.

```
dataset kod.atlas.cliopatria cliopatria-v0.2.2+kod1 checksum dac49e77c8c4dab9833dacdce5a66c2c
  -99 |   38 polities |   38 borders |   0 w/o territory | covered    |   257 cells |    0 conflicts | PASS
    1 |   44 polities |   44 borders |   0 w/o territory | covered    |   288 cells |    0 conflicts | PASS
  101 |   40 polities |   40 borders |   0 w/o territory | covered    |   307 cells |    0 conflicts | PASS
  201 |   40 polities |   40 borders |   0 w/o territory | covered    |   360 cells |    0 conflicts | PASS
  301 |   41 polities |   41 borders |   0 w/o territory | covered    |   267 cells |    0 conflicts | PASS
  401 |   51 polities |   51 borders |   0 w/o territory | covered    |   302 cells |    0 conflicts | PASS
  501 |   56 polities |   56 borders |   0 w/o territory | covered    |   371 cells |    0 conflicts | PASS
  601 |   72 polities |   71 borders |   1 w/o territory | covered    |   377 cells |    0 conflicts | PASS
  701 |   70 polities |   69 borders |   1 w/o territory | covered    |   423 cells |    0 conflicts | PASS
  801 |   80 polities |   80 borders |   0 w/o territory | covered    |   509 cells |    0 conflicts | PASS
  901 |  115 polities |  115 borders |   0 w/o territory | covered    |   456 cells |    0 conflicts | PASS
 1001 |  131 polities |  131 borders |   0 w/o territory | covered    |   485 cells |    0 conflicts | PASS
 1101 |  142 polities |  141 borders |   1 w/o territory | covered    |   543 cells |    0 conflicts | PASS
 1201 |  137 polities |  136 borders |   1 w/o territory | covered    |   537 cells |    0 conflicts | PASS
 1301 |  150 polities |  150 borders |   0 w/o territory | covered    |   699 cells |    0 conflicts | PASS
 1401 |  155 polities |  155 borders |   0 w/o territory | covered    |   667 cells |    1 conflicts | PASS
 1501 |  136 polities |  136 borders |   0 w/o territory | covered    |   761 cells |    0 conflicts | PASS
 1601 |  103 polities |  103 borders |   0 w/o territory | covered    |   792 cells |    0 conflicts | PASS
 1701 |  111 polities |  111 borders |   0 w/o territory | covered    |  1123 cells |    0 conflicts | PASS
 1801 |  128 polities |  128 borders |   0 w/o territory | covered    |  1335 cells |    0 conflicts | PASS
 1901 |   93 polities |   93 borders |   0 w/o territory | covered    |  2026 cells |    0 conflicts | PASS
 2001 |  191 polities |  191 borders |   0 w/o territory | covered    |  2417 cells |    0 conflicts | PASS
 2024 |  196 polities |  196 borders |   0 w/o territory | covered    |  2417 cells |    0 conflicts | PASS
 2026 |    0 polities |    0 borders |   0 w/o territory | gap        |     0 cells |    0 conflicts | PASS
24 years, 0 failed
```

Ergebnis: **24 von 24 Jahren bestanden**. Geprüft sind die 22 Jahrhundert-Referenzjahre, 2024 und das aktuelle Jahr 2026 (deklarierte Lücke). Im Jahr 1401 bleibt ein Konfliktfall: eine Zelle mit zwei de-facto-Herrschern. Er ist im `RasterReport` gemeldet und wird nicht still aufgelöst.

Reproduzieren:
```
kod-atlas-import data/import/cliopatria-v0.2.2.json data/sources/manifest.json cliopatria.geojson cliopatria.koda report.txt
kod-atlas-import check cliopatria.koda 2026
KOD_ATLAS_KODA=cliopatria.koda cargo test --release -p kod-atlas-import --test import -- --ignored
```
