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
- Provinzen werden noch nicht im Spielstand gespeichert. Staaten speichert seit v1.0.0-rc.2 der Spielstand der Spielsteuerung (F-39, #167).

## Nationale Symbole (F-06, v0.6)

Im Kartenmodus **Staaten** folgt für den aktiven Staat der Bereich **Nationale Symbole** mit den Reitern Flagge, Wappen und Hymne. Die Fachlogik liegt im Rust-Crate `kod-symbol` (Domain `kod.symbol`), Unreal ruft sie über `kod_symbol_*` auf (`FKodSymbolRegistry`).

- **Entwurf und Vorschau:** Das Vorschaubild rendert Rust aus dem Entwurf. Nach „Flagge anwenden“ bzw. „Wappen anwenden“ ist das gespeicherte Symbol bildgleich mit der Vorschau.
- **Bearbeiten:**
  - **Ebenen** fügt eine Ebene hinzu (Streifen, Kreuz, Andreaskreuz, Kreis, Stern).
  - **Farben** schaltet die Farben der obersten Ebene weiter.
  - **Formen** wechselt das Seitenverhältnis der Flagge bzw. die Schildform des Wappens.
  - **Ebene entfernen** löscht die oberste Ebene.
- **SVG exportieren** schreibt `Saved/Symbols/<Staat>-flagge.svg` bzw. `-wappen.svg`. Der Export entspricht der Vorschau pixelgenau (Test).
- **Import** liest `Saved/Symbols/import.svg`. Dafür braucht es die Angabe `Lizenz|Urheber|Quelle`; erlaubt sind own-work, CC0-1.0, PDDL-1.0, Public-Domain, CC-BY-4.0 und CC-BY-SA-4.0. Skripte, Ereignis-Attribute, externe Verweise, eingebettete Bilder und DOCTYPE/ENTITY werden entfernt.
- **Hymne:** Eine eigene Audiodatei (.ogg, .wav, .mp3, .flac) wird nur als Dateiname mit Lizenz eingetragen. Pfadangaben werden abgelehnt.
- **Aktualisierung:** Jede Änderung erhöht eine Revision. Flaggen-Miniaturen in der Staatenliste und alle anderen Ansichten laden dann neu.

Es werden keine fremden Flaggen- oder Wappenbilder mitgeliefert. UI-Smoke-Test: `KingsOfDawn.Symbol.EditorUi`. Paketprüfung: `-KodSymbolCheck` gründet einen Prüfstaat mit Beispielsymbolen.

Einschränkungen (v0.6):
- Text-Ebenen (Schriftzüge) gibt es noch nicht.
- Pfade werden nur mit geraden Segmenten importiert (M/L/H/V/Z); Kurven werden entfernt.
- Die Hymne wird noch nicht abgespielt.
- Symbole werden noch nicht im Spielstand gespeichert. `kod_symbol_save` und `kod_symbol_load` existieren, sind aber noch nicht an die UI angeschlossen.

## Personen und Ämter (F-08, v0.7)

Im Modus „Staaten“ öffnet die Schaltfläche **Charaktereditor** (Reiter „Übersicht“ des Staats) den Editor für Personen des gewählten Staats. **X** schließt ihn wieder. Alle Regeln prüft der Rust-Kern `kod-person`.

- **Profil:** Porträt, Name, Geburtsjahr, Staat und Jahr; Details mit Rolle, Loyalität, Charisma, Status und Quellenstatus.
  - **Porträt wählen** würfelt ein neues prozedurales Porträt. Es werden keine Fotos oder fremden Bilder verwendet.
  - **Person erstellen** legt eine fiktive Person mit dem eingegebenen Namen und Geburtsjahr an.
  - **Personen erzeugen** legt fünf fiktive Erwachsene an; die Namen stammen aus eigenen Silbenlisten.
  - **Tod eintragen** und **Person entfernen** wirken auf die gewählte Person. Eine Person mit Amt lässt sich nicht entfernen.
  - **Person speichern** übernimmt Name und Geburtsjahr.
- **Ämter:** Ämter des Staats mit Inhabern und Plätzen.
  - **Amt: …** wählt die Art: Herrscher, Minister, Richter, Beamter, General, Unternehmer oder Forschung.
  - **Amt anlegen**: Herrscher haben genau einen Platz, andere Ämter fünf.
  - **Ernennen** und **Entlassen** wirken auf die gewählte Person; darunter steht ihre Laufbahn.
- **Fähigkeiten:** Verwaltung, Diplomatie, Militär, Wirtschaft, Wissenschaft, Charisma, Loyalität, Bildung, Beruf, Eigenschaften und Überzeugungen.
- **Regeln:**
  - Ein Amt übernehmen nur lebende Personen ab 16 Jahren.
  - Ein Amt wird nicht über seine Plätze hinaus besetzt.
  - Je Staat gibt es nur ein Herrscheramt, und eine Person herrscht über höchstens einen Staat.
  - Ein Richter ist nie zugleich Herrscher oder Minister desselben Staats.
  - Der Tod beendet alle Ämter.
- **Quellenstatus:** Personen sind „fiktiv“ oder „historisch“. „Historisch“ verlangt Quelle und Datensatz. Ein historischer Personendatensatz ist noch nicht eingebunden.

UI-Smoke-Test: `KingsOfDawn.Person.EditorUi`. Paketprüfung: `-KodPersonCheck` gründet bei Bedarf einen Prüfstaat, erzeugt fiktive Personen, besetzt Herrscher- und Ministeramt und öffnet den Editor.

## Ministerien und Verwaltung (F-12, v0.9)

Im Modus „Staaten“ öffnet die Schaltfläche **Ministerien** (Reiter „Übersicht“ des Staats) das Ministerienpanel des gewählten Staats. **X** schließt es wieder. Alle Regeln prüft der Rust-Kern `kod-administration`.

- **Verwaltung einrichten:** Ohne Verwaltung zeigt das Panel nur diese Schaltfläche. Die Staatskasse startet leer, denn Staatseinnahmen kommen erst mit dem Staatshaushalt (F-15). Szenarien setzen einen Eröffnungsbestand.
- **Verwaltung:**
  - Indikatoren I–IV: Verwaltungskapazität, Personalquote, Finanzierung und Steuerdurchsetzung.
  - Details: Personal je Ministerium, Verwaltungskapazität, Budget, Staatskasse, Korruptionsrisiko, Föderalismus und Lokalautonomie.
  - **Ressort: …** wählt das Ressort, **Ministerium gründen** legt es mit einer Zentralstelle an. Je Staat gibt es ein Ministerium pro Ressort.
  - **Minister ernennen** macht die aktive Person aus dem Charaktereditor zum Minister des gewählten Ministeriums.
  - **Budget ändern** wechselt zum Reiter Budget.
- **Personal:** Ministerien und ihre Behörden mit Personal und Soll, Leistung, Personalquote und Korruptionsrisiko.
  - **−10 % / +10 % Personal** und **Soll besetzen** wirken auf die gewählte Behörde.
  - **Aufgabe: …** und **Behörde gründen** legen eine neue Behörde an. Steuerbehörden gehören ins Finanzministerium.
  - **Behörde schließen**: Ein Ministerium behält mindestens eine Behörde.
- **Budget:** Staatskasse mit Eröffnung, Einlagen und Zahlungen, Gehalt je Stelle, Budgets und Personalkosten je Ministerium, die letzten Buchungen.
  - **−10 % / +10 %** und **= Personalkosten** ändern das Budget des gewählten Ministeriums.
  - **Modus: Realismus/Sandbox**; im Sandbox-Modus zahlt **Einlage +10 Mio.** in die Kasse ein. Jede Einlage und jeder Moduswechsel wird protokolliert.
- **Budget … bestätigen** verbucht die Budgets des Jahres aus der Staatskasse. Reicht die Kasse nicht, wird anteilig gekürzt. Jedes Jahr wird einmal gebucht.
- **Regeln:**
  - Leistung = Personalquote × Finanzierung × (1 − Korruptionsrisiko / 4). Fehlendes Personal senkt die Leistung.
  - Korruptionsrisiko = Grundkorruption + Unterfinanzierung / 2 + Lokalautonomie / 10.
  - Steuerdurchsetzung = Leistung der Steuerbehörden, gemindert um die halbe Lokalautonomie.
  - Ein Ministerwechsel ändert nur die Verantwortlichkeit; Kasse, Budgets und Personal bleiben gleich. Minister sind lebende Personen des Staats (Herkunft oder Amt).
  - Im Realismus-Modus haben Ressorts ein Mindestjahr: Bildung 1774, Wirtschaft 1800, Infrastruktur 1830, Gesundheit 1880. Es sind spielmechanische Näherungen.
  - Diese Formeln sind Spielregeln, keine historischen Messwerte.

UI-Smoke-Test: `KingsOfDawn.Administration.EditorUi`. Paketprüfung: `-KodAdministrationCheck` gründet bei Bedarf einen Prüfstaat, richtet die Verwaltung mit Eröffnungsbestand ein, besetzt drei Ministerien, ernennt mit `-KodPersonCheck` einen Finanzminister, verbucht das Budget des Jahres und öffnet das Panel.

## Gesetzgebung (F-10, v0.10)

Im Staatenmodus öffnet **Gesetzgebung** im Staatspanel den Gesetzeseditor des aktiven Staats. Er ersetzt die Seitenleiste wie die anderen Editoren; es ist immer nur ein Editor offen. Alle Regeln liegen im Rust-Kern (`kod-legislation`, C-ABI `kod_legislation_*`); das Panel sendet nur Commands und liest Snapshot und Vorschau.

- **Entwürfe:**
  - **Parameter / Vorschau:** Regler für Einkommensteuer (0–90 %), Mindestlohn (Regler 0–40 je Tag, Kern bis 10 000), Schulpflicht (0–13 Jahre) und Wehrpflicht (0–48 Monate). **geregelt / nicht geregelt** nimmt einen Parameter in den Entwurf auf oder lässt ihn weg.
  - **Details:** die Werte des Entwurfs und das Inkrafttreten. **Gültig ab: Monat …** und **Jahr …** setzen das Datum (1. des Monats, bis drei Jahre nach dem Kartenjahr).
  - **Entwurf bearbeiten** speichert die Eingaben in den gewählten Entwurf; ohne Entwurf legt es einen neuen an. **Neuer Entwurf** legt immer einen neuen an.
  - **Wirkung prüfen** speichert und zeigt die **Folgenvorschau**: Beamtengehalt und Personalkosten der Verwaltung (F-12) vorher und nachher, wirksame Steuer nach Durchsetzung, die Rechtslage danach und Normenkonflikte. Der Kern rechnet die Vorschau in einer isolierten Kopie zum Datum des Gesetzes.
  - **Abstimmung** bringt einen Entwurf ein und stimmt mit den Ja/Nein-Stimmen ab. Es gilt die einfache Mehrheit der abgegebenen Stimmen.
  - **Gesetz einbringen** speichert und bringt den Entwurf durch die Legislative ein. Mit Verfassung (F-07) braucht die Legislative die Befugnis Gesetzgebung. **Zurückziehen** zieht ein eingebrachtes Gesetz zurück.
- **Aktive Gesetze:** geltendes Recht am 1. Januar des Kartenjahrs und alle beschlossenen, abgelehnten, zurückgezogenen und aufgehobenen Gesetze mit Datum und Abstimmung. **Modus: Realismus/Sandbox**; im Sandbox-Modus hebt **Aufheben (Sandbox)** ein Gesetz ohne Verfahren auf. Jeder Eingriff wird protokolliert.
- **Verfassung:** welches Organ die Befugnis Gesetzgebung hat und ob die Legislative einbringen darf. **Verfassung öffnen** wechselt in den Verfassungseditor.
- **Regeln:**
  - Ungültige Parameter, Daten oder leere Entwürfe lehnt der Kern ab; das Panel zeigt die Meldung.
  - Ein Gesetz wirkt erst ab seinem Datum. Vorher bleibt die Rechtslage unverändert.
  - Regelt ein neues Gesetz einen Parameter, den ein geltendes Gesetz schon regelt, ist das ein Normenkonflikt. Der Entwurf muss das alte Gesetz aufheben.
  - Wirkung auf F-12: Beim Jahreswechsel erhält jede Verwaltung mit geltendem Mindestlohn mindestens Mindestlohn × 250 als Gehalt je Stelle und Jahr. Das ändert die Personalkosten. Steuersatz × Steuerdurchsetzung ergibt die wirksame Steuer der Vorschau.
  - Diese Formeln sind Spielregeln, keine historischen Messwerte.

UI-Smoke-Test: `KingsOfDawn.Legislation.EditorUi`. Paketprüfung: `-KodLegislationCheck` gründet bei Bedarf einen Prüfstaat mit Verfassung und Verwaltung, beschließt ein Arbeits- und Steuergesetz ab 1. Juli des Kartenjahrs, legt eine Schulgesetz-Novelle als Entwurf an und öffnet das Panel.

Einschränkungen: Haushaltseinnahmen aus der Steuer kommen erst mit dem Staatshaushalt (F-15). Schul- und Wehrpflicht wirken bis zu Bildung und Militär nur auf die Rechtslage. Adressaten, Durchsetzung und Sanktionen setzt das Panel mit Standardwerten; der Kern unterstützt sie vollständig.

## Staatshaushalt (F-15, v0.11)

Im Staatenmodus öffnet **Staatshaushalt** im Staatspanel den Haushalt des aktiven Staats. Er ersetzt die Seitenleiste wie die anderen Editoren. Alle Regeln liegen im Rust-Kern (`kod-budget`, C-ABI `kod_budget_*`); das Panel sendet nur Commands und liest den Snapshot.

- **Staatskasse eröffnen:** Ohne Kasse zeigt das Panel nur diese Schaltfläche. Die Kasse startet leer in der Spielwährung KDS; Geld kommt aus Steuern und Anleihen. Szenarien setzen einen Eröffnungsbestand.
- **Übersicht:**
  - Haushaltsbilanz des Kartenjahrs: I Einnahmen, II Ausgaben (mit Zinsen), III Neuverschuldung, IV Schuldendienst.
  - Details: Einnahmen, Ausgaben, Saldo, Staatsschuld (Anleihen und Rückstände), Schuldendienst des Jahres, Kasse.
  - **Steuern** und **Anleihen** wechseln den Reiter. **Budget** zeigt den Budgetentwurf. **Tilgung** zahlt alle bis 31. Dezember fälligen Kupons und Tilgungen.
  - Budget: Linien je Bereich (Verwaltung, Militär, Bildung, Gesundheit, Infrastruktur, Transfers, Sonstiges), geplante Einnahmen und Kreditrahmen, je mit −/+. **Bedarf / Deckung** vergleicht Ausgaben plus Schuldendienst mit Kasse, Einnahmen und Kreditrahmen. Nach dem Beschluss zeigt jede Linie die freien Mittel. **Verwaltung finanzieren** überweist die freie Linie Verwaltung in die Staatskasse der Verwaltung (F-12).
- **Steuern:** je Steuerart Satz (progressiv oder flach), Basis und Ertrag. **−1 % / +1 %** setzt einen flachen Satz, **Basis −/+** ändert die Steuerbasis. **Steuern … einziehen** bucht einmal je Jahr Satz × Basis × Steuerdurchsetzung der Verwaltung. **Satz aus Gesetz (F-10)** übernimmt die geltende Einkommensteuer.
- **Schulden:** Anleihen, Rückstände, Schuldendienst und Kasse; Liste der Anleihen mit Betrag, Kupon, Fälligkeit und Status.
  - **Sondertilgung** zahlt eine laufende Anleihe aus der Kasse vorzeitig zurück. Bei Zahlungsausfall zahlt **Rückstände zahlen** die offenen Beträge.
  - **Umschulden (−20 %)** ersetzt Anleihe und Rückstände durch eine neue Anleihe mit 3 % Kupon und 20 Jahren Laufzeit, mit 20 % Schuldenschnitt.
  - **Anleihe ausgeben** mit Betrag, Kupon und Laufzeit, nur im Kreditrahmen des beschlossenen Budgets.
  - Schuldenplan der nächsten Zahlungen und die letzten Buchungen. Ausgaben lassen sich mit **Storno** zurückbuchen; nichts wird gelöscht.
  - **Modus: Realismus/Sandbox**: Im Sandbox-Modus sind Ausgaben ohne Budgetlinie erlaubt, aber nie ohne Kasse.
- **Haushalt … beschließen** speichert die Budgetlinien und gibt das Budget frei, wenn es finanziert ist.
- **Regeln:**
  - Jede Buchung ist ausgeglichen (Soll = Haben) und in genau einer Währung. Buchungen werden nie geändert; Fehler werden storniert.
  - Keine unfinanzierten Ausgaben: Ausgaben brauchen eine freigegebene Budgetlinie und Kasse; die Kasse wird nie negativ.
  - Kupons und Tilgungen werden erst am Fälligkeitstag gezahlt. Was die Kasse nicht deckt, wird Rückstand, und die Anleihe gerät in Zahlungsausfall.
  - Ein Defizit ist immer durch Kasse, Anleihen oder Rückstände finanziert.
  - Im Realismus-Modus gibt es die Einkommensteuer ab 1799 und die Körperschaftsteuer ab 1900. Das sind Spielregeln, keine historischen Messwerte.

UI-Smoke-Test: `KingsOfDawn.Budget.EditorUi`. Paketprüfung: `-KodBudgetCheck` gründet bei Bedarf einen Prüfstaat, eröffnet die Kasse mit 140 Mio. KDS, setzt eine progressive Einkommensteuer und Zölle mit Basis, beschließt ein finanziertes Budget, gibt eine Anleihe über zehn Jahre aus, zieht die Steuern ein, bucht die Ausgaben und finanziert mit `-KodAdministrationCheck` die Verwaltung. Danach öffnet sie das Panel.

Einschränkungen: Steuerbasen sind Eingaben, bis es ein Wirtschafts- und Bevölkerungsmodell gibt. Es gibt keine Wechselkurse, keine Marktzinsen und kein Rating. Haushalte werden noch nicht im Spielstand gespeichert.

## Bevölkerung (F-19, v0.12)

Im Staatenmodus öffnet **Bevölkerung** im Staatspanel die Bevölkerung des aktiven Staats. Sie ersetzt die Seitenleiste wie die anderen Editoren. Alle Regeln liegen im Rust-Kern (`kod-population`, C-ABI `kod_population_*`); das Panel sendet nur Commands und liest den Snapshot.

- **Provinzen erfassen:** Ohne Bevölkerungsdaten zeigt das Panel nur diese Schaltfläche. Sie legt jede Provinz des Staats (F-04) als Region an und übernimmt deren Einwohner aus der Karte. Die Einwohner werden nach einer Modellannahme auf sieben Altersgruppen, Stadt/Land, Berufe und Bildung verteilt; Geburten-, Sterbe- und Urbanisierungsraten sowie Löhne und Existenzminimum ebenso. Alle so erzeugten Kohorten sind als **geschätzt** markiert und tragen den Quellenvermerk „Modellannahme Kings of Dawn“. Es sind keine historischen Messwerte. Startjahr ist das Kartenjahr.
- **Reiter:**
  - **Demografie:** Altersverteilung als Pyramide (Männer links, Frauen rechts, älteste Gruppe oben) und Details: Einwohner, Geburtenrate und Sterberate in ‰, Nettozuwanderung und Urbanisierung. Raten und Zuwanderung gelten für das abgeschlossene Vorjahr; vor dem ersten Jahresabschluss steht „–“.
  - **Migration:** Zu- und Abwanderung mit dem Ausland, Binnenzuzug und -wegzug, Nettozuwanderung, Zuzug in Städte und die letzten Wanderungen. Für den ganzen Staat heben sich Binnenzuzug und -wegzug auf. Mit gewählter Region ordnet **Umsiedeln** eine Wanderung in eine andere Region oder ins Ausland an (Ziel mit **Wechseln**, Personen mit −/+); **Zuwanderung** holt Menschen aus dem Ausland. Der Kern prüft Sender und Empfänger.
  - **Berufe:** Erwerbspersonen, Arbeitslosenquote, Berufe (Kinder, Landwirtschaft, Industrie und Handwerk, Dienstleistungen, arbeitslos, Ruhestand) und Bildung. **Einkommen … als Steuerbasis (F-15)** setzt das Haushaltseinkommen als Basis der Einkommensteuer der Staatskasse.
- **Aktionen:** **Alter**, **Berufe** und **Migration** wechseln den Reiter. **Regionen** zeigt die Regionen; ein Klick beschränkt die Ansicht auf eine Region, **Ganzer Staat** hebt das auf. **Jahr … abschließen** rechnet Sterbefälle, Geburten, Alterung, Verstädterung und Erwerbsstatus.
- **Bevölkerungsdetails:** Stadtbevölkerung, Haushalte, Haushaltseinkommen, Vermögen, Lebensstandard in Prozent des Existenzminimums, Geburten und Sterbefälle des Vorjahrs, Kennzeichen geschätzt/erhoben und die Quellenvermerke.
- **Regeln:** Die Bevölkerungsbilanz stimmt in jedem Jahr (Ende = Anfang + Erfassung + Geburten − Sterbefälle + Zuwanderung − Abwanderung). Keine Kohorte wird negativ; Rundung ist deterministisch. Binnenwanderung hebt sich national auf.

UI-Smoke-Test: `KingsOfDawn.Population.EditorUi`. Paketprüfung: `-KodPopulationCheck` gründet bei Bedarf einen Prüfstaat, erfasst seine Provinzen mit Einwohnern oder sonst zwei Prüfregionen (1,8 und 4,96 Mio. Prüfdaten), siedelt 20.000 Personen um, holt 8.000 aus dem Ausland, schließt ein Jahr ab und setzt mit offener Staatskasse (`-KodBudgetCheck`) die Steuerbasis. Danach öffnet sie das Panel.

Einschränkungen: Startwerte kommen aus der Karte und einer Modellannahme, nicht aus historischen Quellen (Vorschlag HYDE 3.3, noch nicht freigegeben). Kultur und Religion der erfassten Kohorten sind noch unbestimmt (0). Raten und Löhne lassen sich im Panel noch nicht ändern; der Kern unterstützt es. Bevölkerung wird noch nicht im Spielstand gespeichert.

## Waren & Märkte (F-16, v0.13)

Im Staatenmodus öffnet **Waren & Märkte** im Staatspanel die Märkte des aktiven Staats. Das Panel ersetzt die Seitenleiste wie die anderen Editoren. Alle Regeln liegen im Rust-Kern (`kod-market`, C-ABI `kod_market_*`); das Panel sendet nur Commands und liest den Snapshot. Eine Periode ist ein Monat.

- **Märkte eröffnen:** Ohne Märkte zeigt das Panel nur diese Schaltfläche. Sie eröffnet je Bevölkerungsregion (sonst je Provinz) einen Regionalmarkt und verbindet sie zu einer Kette (Marktzugang). Dazu kommt der Warenkatalog des Spiels:
  - Getreide, Stahl, Kohle, Textilien, Holz und Kartoffeln mit Spielpreisen in KDS. Das sind keine historischen Preise.
  - Kartoffeln ersetzen bis zur Hälfte fehlenden Getreides.
  - Das Warenkorbgewicht ist der Bedarf je 1.000 Einwohner und Monat.
  - Die Lager starten leer.
  - Vor 650 v. Chr. gibt es im Realismus-Modus nur Tauschmärkte; deren Preise stehen in Einheiten des ersten Guts.
- **Reiter:**
  - **Waren:** Auswahl der Güter, Details mit den Preisen der ersten drei Güter sowie Nachfrage und Lagerbestand des gewählten Guts. Eine Knappheit im Vormonat wird gemeldet.
  - **Preise:** Preis je Gut mit Änderung zum Vormonat und Basispreis, Preisindex des Warenkorbs (Basis 100), Inflation zum Vormonat und Verlauf der letzten zwölf Monate.
  - **Bestände:** Lager, Angebot und Nachfrage je Gut. Mit gewähltem Regionalmarkt kann man für das gewählte Gut Aufträge erteilen:
    - Menge mit −/+ wählen;
    - **Produktion** oder **Import** als Angebot melden;
    - **Staatsbedarf** oder **Export** als Nachfrage melden;
    - **Versand** in den verbundenen Markt;
    - **Haushaltsbedarf (F-19)**: Einwohner × Bedarf je Gut.
- **Aktionen:** Die Gut-Schaltflächen wählen ein Gut. **Monat … abrechnen** räumt alle Märkte:
  1. Verfügbar sind Lager plus Angebot.
  2. Fehlt ein Gut, geht ein Teil der Nachfrage an sein Substitut.
  3. Verbraucht wird höchstens, was verfügbar ist; der Rest bleibt ungedeckt.
  4. Danach passt sich der Preis gedämpft an.
- **Markt analysieren:** Angebot und Nachfrage des laufenden Monats sowie die Lagerbilanz des Vormonats: Anfang, Produktion/Import, Zulieferung/Versand, Verbrauch je Verbraucher, ungedeckt, Substitution, Schluss. Darunter stehen die regionalen Märkte mit Preisindex und Inflation; ein Klick wählt einen Markt, **Alle Märkte** zeigt den Staat.
- **Regeln:**
  - Bestände sind nie negativ, und die Lagerbilanz stimmt in jedem Monat: Schluss = Anfang + Erfassung + Produktion + Import + Zulieferung − Versand − Verbrauch.
  - Preise reagieren auf Knappheit, aber gedämpft: Zielpreis = Preis × (Nachfrage + Lagerziel) / verfügbar, das Lagerziel ist ein Monat Nachfrage. Der Preis geht den halben Weg, höchstens ±10 % je Monat, und bleibt zwischen einem Zehntel und dem Zehnfachen des Basispreises.
  - Der Preisindex ist der Warenkorb zu aktuellen Preisen über dem Warenkorb zu Basispreisen, je Markt und Staat; Inflation ist seine Änderung zum Vormonat.

UI-Smoke-Test: `KingsOfDawn.Market.EditorUi`. Paketprüfung `-KodMarketCheck` (Prüfdaten, keine Geschichte):
1. Bei Bedarf gründet sie einen Prüfstaat.
2. Sie eröffnet Märkte auf seinen Bevölkerungsregionen, mit `-KodPopulationCheck`. Ohne solche Regionen eröffnet sie zwei Prüfmärkte.
3. Sie legt Lager und Produktion an und versendet Getreide.
4. Die Nachfrage kommt aus der Bevölkerung, sonst sind es feste Prüfmengen.
5. Sie rechnet drei Monate ab, mit einem Getreide-Angebotsschock im zweiten Monat.
6. Danach öffnet sie das Panel.

Einschränkungen:
- Produktion ist eine Eingabe, bis Betriebe und Produktion (F-21, v0.14) kommen.
- Es gibt keinen automatischen Handel zwischen Märkten.
- Löhne und Existenzminimum der Bevölkerung folgen den Preisen noch nicht.
- Märkte werden noch nicht im Spielstand gespeichert.

## Städtebau (F-21, v0.14)

Im Staatenmodus öffnet **Städtebau** im Staatspanel die Siedlungen des aktiven Staats. Das Panel ersetzt die Seitenleiste wie die anderen Editoren. Alle Regeln liegen im Rust-Kern (`kod-settlement`, C-ABI `kod_settlement_*`); das Panel sendet nur Commands und liest den Snapshot. Eine Periode ist ein Monat.

- **Siedlungen gründen:** Ohne Siedlungen zeigt das Panel nur diese Schaltfläche. Sie gründet je Bevölkerungsregion (sonst je Provinz) eine Siedlung mit deren Einwohnern. Dazu kommen:
  - der Gebäudekatalog des Spiels: Wohnhaus, Fabrik, Schule, Krankenhaus, Werkstätten, Verwaltungsgebäude, Marktplatz und Monument mit Spielwerten für Kosten, Baustoffe, Bauzeit, Fläche und Kapazität. Das sind keine historischen Werte;
  - 500 ha Land je Siedlung, aufgeteilt nach dem Anteil der Geländeklassen ihrer Provinzzellen (Feuchtgebiet = Sumpf, Tundra = Eis, ungeklassifiziert = Ebene). Anteile auf Meer und Eis sind nicht bebaubar; eine reine Eisprovinz erhält keine Siedlung. Ohne Kartenzellen gilt das Standardland: 300 ha Ebene, 100 ha Hügel, 100 ha Wald.
- **Reiter:**
  - **Städte:** Auftragsübersicht und Details der gewählten Siedlung (Einwohner, Wohnraumauslastung, Bauplätze, Bauzeit des gewählten Gebäudes), die Bauwarteschlange mit **Vor** und **Abbruch** sowie die Liste der Siedlungen.
  - **Baupalette:** Gebäude des Katalogs mit Kosten, Bauzeit, Kapazität und Verfügbarkeit (verfügbar oder mit Grund: Gelände, Epoche, Land, Warteschlange voll, Mittel, Baustoffe).
  - **Wohnraum:** Kapazität, Bewohner, Obdachlose und freie Plätze, Landnutzung je Gelände und die Wanderungen der letzten Monate.
- **Aktionen:** **Monat … abrechnen** baut einen Monat weiter. **Einwohner (F-19)**, **Baumittel (F-15)** und **Baustoffe (F-16)** übernehmen Einwohner, Kasse und Lager aus den anderen Systemen. Baumittel sind die Kasse abzüglich aller gezahlten Baukosten (abzüglich Erstattungen), Baustoffe das Lager abzüglich aller verbauten Baustoffe. Bezahlte Baukosten bleiben also abgezogen, wie oft man auch abgleicht. **Sandkasten**/**Realismus-Modus** schaltet die Epochenregel für den Städtebau aus bzw. wieder ein. **Bau in Auftrag geben: …** bestellt das gewählte Gebäude auf dem ersten erlaubten Gelände mit freiem Land.
- **Regeln:**
  - Kosten und Baustoffe werden bei Auftrag sofort bezahlt. Fehlen Mittel, Baustoffe oder Land, wird der Auftrag mit Grund abgelehnt und nichts ändert sich.
  - Kapazität entsteht erst bei Fertigstellung. Ein Abbruch erstattet den Anteil der restlichen Monate (höchstens bis zum Geldlimit).
  - Auf Ozean und Eis wird nicht gebaut; jedes Gebäude hat erlaubte Gelände. Im Realismus-Modus gilt das Jahr der Erfindung (z. B. Fabrik ab 1760); im Sandkasten nicht.
  - Die Zahl gleichzeitiger Baustellen hängt von der Siedlungsgröße ab: Dorf 1, Stadt (ab 2.000 Einwohnern) 2, Großstadt (ab 20.000) 4.
  - Obdachlose ziehen monatlich zu einem Teil in freien Wohnraum anderer Siedlungen desselben Staats.
  - Der Einwohner-Abgleich (F-19) verteilt je Region die Regionsbevölkerung plus die Netto-Wanderung ihrer Siedlungen nach den aktuellen Anteilen; höchstens 100 Mio. Einwohner je Siedlung. Wäre ein Wert ungültig, ändert der Abgleich nichts.
  - Wechselt eine Provinz den Besitzer, übernimmt der neue Staat mit **Siedlungen gründen** bzw. **Siedlungen in neuen Provinzen** ihre Siedlung samt Land, Gebäuden und Aufträgen. Erstattungen offener Aufträge gehen an den Staat, der sie bezahlt hat.

UI-Smoke-Test: `KingsOfDawn.Settlement.EditorUi`. Paketprüfung `-KodSettlementCheck` mit `-KodAtlasMode=states` (Prüfdaten, keine Geschichte):
1. Bei Bedarf gründet sie einen Prüfstaat.
2. Sie gründet Siedlungen auf seinen Bevölkerungsregionen, mit `-KodPopulationCheck`. Ohne solche Regionen gründet sie Prüfstadt und Prüfdorf. Bei nur einer Region baut sie alles dort.
3. Sie setzt Mittel und Baustoffe und gibt Wohnhäuser, eine Schule, einen Marktplatz und eine Fabrik in Auftrag. Liegt das Kartenjahr vor 1760, schaltet sie den Städtebau in den Sandkasten, damit die Fabrik baubar ist. Scheitert ein Auftrag der Stadt an fehlendem Land für Fabrik oder Marktplatz, erhält sie einmal 100 ha Prüfland in der Ebene, und der Auftrag wird wiederholt. Nicht angelegte Aufträge schreibt sie als Warnung ins Log.
4. Sie rechnet sieben Monate ab.
5. Danach öffnet sie das Panel.

Einschränkungen:
- Die Landfläche je Siedlung ist ein Spielwert (500 ha); ein Standort auf der Karte lässt sich noch nicht wählen.
- Baukosten werden noch nicht im Haushalt (F-15) gebucht und Baustoffe nicht vom Markt (F-16) abgezogen; der Abgleich zieht sie von den übernommenen Ständen ab.
- Gebäude produzieren noch nichts.
- Siedlungen mit Gebäuden, Bauaufträgen, Mitteln und Baustoffen speichert seit v1.0.0-rc.2 der Spielstand der Spielsteuerung (F-39, #167), zusammen mit den Staaten. Bevölkerung und Märkte werden noch nicht gespeichert. Der Rust-Kern speichert und lädt Siedlungen (`kod_settlement_save`/`_load`, Schema 2, Saves von v0.14.0 werden migriert).

## Unternehmen, Produktion und Lieferketten (F-17)

Im Staatenmodus öffnet **Unternehmen** in den Aktionen eines Staats das Panel nach Mockup F-17. Es ersetzt die Seitenleiste, bis es mit X geschlossen wird. Die Regeln liegen im Rust-Kern `kod-firm`; Unreal zeigt nur den Stand und leitet Befehle weiter (`kod_firm_*`).

- **Gründen:** **Betrieb gründen** gründet einen Staatsbetrieb mit 5.000 KDS Gründungskapital (Spielwert). Die Staatskasse (F-15) zahlt es aus der Haushaltslinie Sonstiges. Ohne offene Staatskasse oder ohne freigegebene Mittel wird nichts gegründet; scheitert die Gründung im Kern, wird die Zahlung storniert.
- **Reiter:**
  - **Unternehmen:** Prozesskette (**Betrieb gründen**, **Erweitern** = +1 Maschine in der ersten Anlage, **Verstaatlichen** zum Buchwert der nicht staatlichen Anteile aus der Staatskasse), Details (Unternehmen, Rechtsform, Eigentümer, Beschäftigte, Kapazitätsauslastung (Chargen des letzten Monats gegen dessen Kapazität), Gewinn, Kasse, Eigenkapital, Schulden, Status), die Unternehmen des Staats und die Eigentümerwechsel.
  - **Produktion:** Anlagen mit Maschinen, Arbeitern, Chargen und dem engsten Faktor (Maschinen, Arbeitskräfte, Vorprodukte, Kasse) und den Knöpfen **+1 Maschine**, **+10 Arbeiter**, **Schließen**; Produktionsrezepte mit Verfügbarkeit; Standorte mit Arbeitskräften und Industrieplätzen.
  - **Lieferketten:** Input und Output der genutzten Rezepte, Lager, Marktpreise des Staats, Erfolgsrechnung des letzten Monats, Kredite und Buchungen.
- **Aktionen:** **Monat … abrechnen**, **Orte (F-21)** (Arbeitskräfte = 40 % der Einwohner, Spielregel; Arbeitsplätze = Industriekapazität fertiger Gebäude), **Preise (F-16)** (Preise der Märkte des Staats; Waren ohne Marktpreis verlieren ihren Preis), **Kredit 1.000 KDS** (Bank, 5 %), **Kredit tilgen**, **Privatisieren an Belegschaft** (Buchwert der Staatsanteile), **Liquidieren**, **Sandkasten**/**Realismus-Modus**. **Fabrik bauen: …** baut eine Anlage des gewählten Rezepts am gewählten Standort.
- **Regeln (Kern):** Produktion ist durch Maschinen, Arbeitskräfte, Vorprodukte und Kasse begrenzt. Insolvenz verkauft das Lager zum Marktpreis und die Maschinen zu 50 % ihrer Kosten, bedient zuerst die Löhne, dann die Kredite anteilig, und bucht ungedeckte Forderungen als Abschreibung. Jeder Eigentümerwechsel wird mit Datum, Anteil und Preis protokolliert. Eine Siedlung gehört dem Staat, der sie zuletzt abgeglichen hat (**Orte (F-21)**); nur dessen Unternehmen bauen dort und beschäftigen ihre Arbeitskräfte. Jeder Gründer muss mindestens 0,01 % erhalten. Rezepte gelten im Realismus-Modus ab ihrem Erfindungsjahr (Stahlwerk ab 1760), auch für das Erweitern bestehender Anlagen. Eine Anlage lässt sich nur schließen, wenn ihr Verkaufserlös vollständig in der Kasse gebucht werden kann.

UI-Smoke-Test: `KingsOfDawn.Firm.EditorUi`. Paketprüfung `-KodFirmCheck` mit `-KodAtlasMode=states` (Prüfdaten, keine Geschichte):
1. Bei Bedarf gründet sie einen Prüfstaat und Siedlungen (Bevölkerungsregionen, sonst Prüfstadt und Prüfdorf).
2. Sie übernimmt Orte (F-21) und, falls der Staat Märkte hat, Preise (F-16). Hat die Stadt weniger als 1.200 Industrieplätze oder Arbeitskräfte, erhält sie je 1.200 als Prüfdaten.
3. Sie gründet eine staatliche Kohlezeche und ein Sägewerk der Belegschaft und baut je eine Anlage; der Bau besetzt die Stellen, soweit der Standort Arbeitskräfte hat. Das Sägewerk nimmt einen Bankkredit auf. Dann rechnet sie drei Monate ab und schreibt Firmenzahl, Chargen der Kohlezeche und Invariantenfehler ins Log; gescheiterte Schritte und ein Monat ohne Kohle erscheinen als Warnung.
4. Danach öffnet sie das Panel mit der Kohlezeche.

Einschränkungen:
- Die Erwerbsbeteiligung ist eine feste Spielregel (40 %); F-19 liefert sie noch nicht.
- Verkaufserlöse, Privatisierungserlöse und Löhne werden nicht in Staatskasse, Märkten oder Haushalten gebucht; Märkte (F-16) liefern nur Preise. Die Entschädigung bei Verstaatlichung zahlt die Staatskasse, die Empfänger (Personen, Belegschaft) haben noch keine Konten. Banken sind externe Kreditgeber ohne eigene Bilanz.
- Unternehmen werden noch nicht im Spielstand gespeichert (wie Siedlungen). Der Rust-Kern schreibt mit `kod_firm_save` ab v0.16.3 das Schema `kod.firm` 4. `kod_firm_load` lädt weiterhin die Schemata 1–3, einschließlich des Epoch-Tags aus v0.16.1 und v0.16.2.
- Große Beträge über 2^53 verlieren in der JSON-Ansicht an Genauigkeit.

## Währungen und Zentralbank (F-14)

Der Rust-Kern `kod-currency` (Schema 1) führt Währungen, Notenentwürfe, Zentralbanken und Zahlungsbilanzen je Staat. Er berechnet Monatskurse aus Handels- und Kapitalflüssen, Geldmenge, Leitzins und Reserven. Ein fester Kurs verwendet Devisen der Ankerwährung. Bei Erschöpfung dieser Reserven wechselt die Währung auf einen flexiblen Kurs. Umtausch und Währungsreform buchen beide Währungsseiten im Journal. Eine Union teilt Währung und Zentralbank.

In der Atlasansicht öffnet **Staaten → Währung** das Panel **Währung & Zentralbank** für den aktiven Staat. Ein Staat ohne Währung kann einen dreistelligen Buchstabencode und einen Namen eingeben und seine Startwährung erstellen. Das Panel zeigt Referenzkurs, Geldmenge, Leitzins, Regime und Reserven aus der Rust-Ansicht an. Der Regimewähler verwendet die Epochenfreigaben des Kerns für die offene Währungsperiode. Ein fester Kurs erfordert Devisenreserven der Ankerwährung. Mit `-KodCurrencySandbox` sind epochenunabhängige Regime und manuelle Kursvorgaben erlaubt, soweit das Regime freie Kurse zulässt. Beträge und Zinssätze können mit Dezimalkomma eingegeben werden.

Ein Staat ohne Währung kann direkt **Tauschwirtschaft übernehmen** und anschließend den Monat abrechnen. Ein Staat mit Währung gibt seine Zuordnung über **Zur Tauschwirtschaft wechseln** und **Tauschwirtschaft übernehmen** auf. Das Panel bietet beide Wege an, wenn der Rust-Kern die Tauschwirtschaft für die offene Periode freigibt. In der anschließenden Ansicht zeigt das Panel übernehmbare Währungen an. Mit **IKR übernehmen** kann der Staat beispielsweise seine bisherige Eisenkrone samt Zentralbank und Reserven wieder übernehmen, sofern der Rust-Kern sie zur Übernahme freigibt.

**Monat abrechnen** schließt die offene Währungsperiode und zeigt die Zahlungsbilanz des Staats mit Handelsbilanz, Kapitalflüssen, Reserveänderung und Saldo. Die Atlas-Registry beginnt im Januar des gewählten Startjahrs. Ihre Monatsabrechnung läuft eigenständig mit leeren Handels- und Kapitalflüssen. Haushalts- und Marktdaten sowie der Atlas-Spielstand sind in diesem Panel noch nicht angebunden. Ein Kursverlauf benötigt gespeicherte Monatswerte.

Eine neue Währung beginnt mit leerem Zentralbankbestand und ohne Staatsguthaben. Unter **Emission & Zuteilung** erhöht **Geld emittieren** den Bestand der Zentralbank, sofern der Rust-Kern die Emission im aktuellen Regime zulässt. Bei Metallbindung bestimmen die Reserven die Geldmenge. **Dem Staat zuteilen** überträgt den eingegebenen Betrag aus dem Bestand der Zentralbank in das Guthaben des aktiven Staats. Staatsguthaben, Geldmenge und verfügbarer Bestand stammen aus dem Rust-Snapshot.

**Umtausch** verwendet die Codes der Ausgangs- und Zielwährung und einen Betrag in der Ausgangswährung. Der Kern bucht zum aktuellen Kurs. Der Staat benötigt Guthaben in der Ausgangswährung und die Zentralbank der Zielwährung benötigt ausreichend Bestand für die Gegenbuchung. Für eine **Währungsreform** gibt man den Code einer bereits definierten Nachfolgewährung und die Zahl neuer Einheiten je alter Einheit ein. Für eine **Währungsunion** gibt man den Code der gemeinsamen Währung und die Nummern weiterer Mitgliedstaaten ein. Das Panel zeigt ihre Nummern und Namen an und schließt den aktiven Staat ein. Der Kern prüft die Eingaben, Guthaben und Regime und meldet abgelehnte Aktionen im Panel.

Im Realismus leitet der Kern die Metall- und Goldparität aus dem unabhängigen Marktkurs ab. Das Panel zeigt die gültige Parität sowie die Kursfreigabe und ihren Sperrgrund aus dem Snapshot. Beträge wie `1.250,50` lassen sich mit Tausenderpunkten eingeben.

**Einschränkungen:** Der Kurs von Warengeld wird derzeit wie bei flexiblem Fiatgeld berechnet. Für eine Bindung an den Warenpreis fehlen die Marktdaten in der Währungsabrechnung. Neue Warengeld-Regime erfordern eine Warennummer aus dem F‑16-Katalog, den das Spiel beim Öffnen der ersten Märkte befüllt. Ältere Spielstände mit einer unbekannten, von null verschiedenen Warennummer bleiben ladbar und verwenden dieselbe Kursberechnung.

UI-Smoke-Test ist `KingsOfDawn.Currency.EditorUi`. Die Paketprüfung `-KodAtlasView -KodAtlasYear=1936 -KodAtlasMode=states -KodCurrencyCheck` legt bei Bedarf einen Prüfstaat an, richtet die fiktive Währung IKR ein, setzt Leitzins und Goldreserven und schließt Januar mit vorgegebenen Handels- und Kapitalflüssen ab. Sie prüft den Februarkurs von 1,112 und die Januar-Zahlungsbilanz. Einrichtungsfehler und Abweichungen erzeugen einen Warnlog. Zusammen mit `-KodAtlasScreenshot=datei.png` beendet sich das Spiel nach der Aufnahme mit Exit-Code 0, wenn alle angeforderten Atlas-Paketprüfungen erfolgreich waren, und mit Exit-Code 1, wenn mindestens eine fehlgeschlagen ist.

## Verkehr, Energie und Versorgung (F-22)

Der Rust-Kern `kod-network` (Schema 1) führt einen Netzgraphen aus Knoten (Knotenpunkt, Siedlung, Hafen, Flughafen, Kraftwerk, Wasserwerk) und Verbindungen (Straße, Schiene, Kanal, Seeweg, Flugroute, Stromleitung, Wasserleitung). Jede Verbindung gehört zu genau einem Netz: Verkehr, Strom oder Wasser. Ihre wirksame Kapazität ist die gebaute Kapazität mal Zustand; eine gesperrte Verbindung hat keine Kapazität. Der Kern berechnet die Flüsse deterministisch als maximalen Fluss (Edmonds–Karp). Transportbedarfe werden nacheinander über die verbleibende Kapazität bedient; Strom und Wasser fließen von den Kraftwerken und Wasserwerken zu den Verbrauchern. Kein Fluss überschreitet die wirksame Kapazität. Eine Verbindung gilt ab 90 % Auslastung als Engpass.

Bau und Ausbau kosten Kapazität mal Einheitskosten der Verbindungsart und werden dem Staat des Startknotens berechnet. Seewege verbinden nur Häfen, Flugrouten nur Flughäfen. Im Realismus gibt der Kern Wasserleitungen und Wasserwerke ab 1800, Schienen ab 1825, Stromleitungen und Kraftwerke ab 1882 und Flugrouten und Flughäfen ab 1919 frei; im Sandkasten sind alle Arten verfügbar. Ein geladener Spielstand muss dieselben Regeln erfüllen (Freigabejahre im Realismus, Endpunkt- und Erzeugerarten, gültige ID-Zähler, keine negativen Ausgaben und mindestens die Bau- und Ausbaukosten der eigenen Verbindungen); sonst lehnt der Kern ihn ab. Zum Monatsende setzt der Kern gewartete Verbindungen instand und berechnet 1 % der Baukosten als Wartung. Ungewartete Verbindungen verlieren Zustand und damit Kapazität.

In der Atlasansicht öffnet **Staaten → Infrastruktur** das Panel **Infrastruktur** mit den Reitern **Verkehr**, **Energie** und **Versorgung**. **Details** zeigt Kapazität, Auslastung oder Versorgungsgrad, den ersten **Engpass**, die Erreichbarkeit ab dem gewählten Startknoten, die Wartung je Monat und die Ausgaben. **Verbindungen** listet die Verbindungen des Netzes mit Fluss, wirksamer Kapazität und Zustand (gesperrte zusätzlich mit „gesperrt“); jede lässt sich sperren oder freigeben, ihre Wartung aus- oder einschalten und um die eingegebene Kapazität ausbauen. Unter **Aktionen** wählt man die Verbindungsart, Start- und Zielknoten und die Kapazität; **Ausbaukosten** zeigt den Preis, **Netz ausbauen** baut. Im Verkehrsnetz legt **Transportbedarf festlegen** den Bedarf zwischen Start und Ziel fest, in Strom und Wasser setzt der Startknoten seine Erzeugung oder seinen Bedarf. **Neuer Knoten** legt Knoten der Netzart an; ein Staat ohne Knoten kann seine Siedlungen übernehmen. Gesperrte Arten zeigen das Freigabejahr aus dem Rust-Kern. **Monat abschließen** führt die Monatsabrechnung aus. Mit `-KodNetworkSandbox` beginnt das Netz im Sandkasten, in dem alle Netzarten unabhängig vom Jahr verfügbar sind. Knotennamen dürfen wie Siedlungsnamen bis zu 120 Zeichen lang sein; lange Namen in **Verbindungen** brechen um.

**Einschränkungen:** Die Atlas-Registry beginnt leer im Januar des gewählten Startjahrs und ist noch nicht mit Siedlungen, Märkten, Haushalt oder Spielstand des Atlas verbunden; Ausgaben werden im Netzmodul gezählt, aber nicht vom Staatshaushalt abgebucht. Knoten haben keine Kartenposition, und Verbindungen werden nicht auf der Karte gezeichnet. Transportbedarfe werden in fester Schlüsselreihenfolge (Startknoten, dann Zielknoten) statt in Eingabereihenfolge, nach Kosten oder Priorität bedient. Technologie ist an Jahreszahlen statt an einen Forschungsbaum gebunden.

UI-Smoke-Test ist `KingsOfDawn.Network.EditorUi`. Die Paketprüfung `-KodAtlasView -KodNetworkCheck` lädt das Seed-Netz (Realismus, Januar 1936: Hauptstadt, Industriestadt, zwei Häfen, Kraftwerk, Wasserwerk) und prüft, dass kein Fluss die Kapazität und kein bedienter Bedarf den Bedarf überschreitet, dass das Sperren der Straße Industriestadt–Westhafen den Osthafen von der Hauptstadt abschneidet und dass 1850 Schienen, aber keine Stromleitungen oder Kraftwerke gebaut werden können. Danach schließt sie den Monat ab und erwartet Februar und eine Ausgabenzunahme um genau die Wartung der gewarteten Verbindungen. Fehler setzen den Exit-Code 1 wie bei den übrigen Atlas-Paketprüfungen.

## Beziehungen, Anerkennung und Verhandlungen (F-27)

Der Rust-Kern `kod-diplomacy` (Schema 1) führt für jedes Staatenpaar eine Beziehung: Meinung von −100 bis +100, Vertrauen von 0 bis 100 %, ob diplomatische Beziehungen bestehen und ob ein Handelsabkommen gilt. Daraus folgt der Status: ohne Beziehungen **Keine Beziehungen**, unter −50 **Feindlich**, bei einem Grenzstreit ab Spannung 50 **Krise**, sonst **Angespannt** (−50 bis −11), **Neutral** (−10 bis +10), **Freundlich** (+11 bis +50) oder **Sehr freundlich**. Der Status bestimmt den Handelsfaktor (Embargo ohne Beziehungen und bei Feindschaft, 300 ‰ in der Krise, 600 ‰ angespannt, 1000 ‰ neutral, 1100 ‰ freundlich, 1200 ‰ sehr freundlich, ein Handelsabkommen +200 ‰) und ob Verträge möglich sind: dafür braucht es Beziehungen, gegenseitige Anerkennung, keine Krise und keine Feindschaft. Entfallen diese Bedingungen, endet ein Handelsabkommen sofort.

Einseitig handelt ein Staat, wenn er einen anderen anerkennt oder die Anerkennung entzieht, Beziehungen abbricht (beide Botschaften und Akkreditierungen enden), eine Botschaft eröffnet, schließt oder ausweist und einen Grenzstreit um eine Region erhebt (+25 Spannung je Region; das Panel nimmt nur Regionen des Atlas an). Alles Gegenseitige läuft über strukturierte Angebote mit 1 bis 8 Bedingungen: Beziehungen aufnehmen, Anerkennung durch eine Seite, Akkreditierung einer Botschaft, Handelsabkommen und Verzicht einer Seite auf eine umstrittene Region. Verlangt ein Angebot nur etwas vom angesprochenen Staat (seine Anerkennung, seine Akkreditierung, seinen Verzicht), ist es eine Forderung; das Panel zeigt es als „Forderung“. Ein Angebot bindet niemanden, bis der angesprochene Staat es annimmt; nur er darf annehmen, ablehnen oder ein Gegenangebot machen, nur der Absender darf es zurückziehen. Die Annahme setzt alle Bedingungen gemeinsam um, unabhängig von ihrer Reihenfolge im Angebot in der festen Folge Beziehungen, Anerkennung, Anspruchsverzicht, Akkreditierung, Handelsabkommen; ein Verzicht, der eine Krise beendet, macht so ein Handelsabkommen im selben Angebot möglich. Ist eine Bedingung nicht möglich, ändert sich nichts; eine Anerkennung, die inzwischen schon besteht, gilt dabei als erfüllt. Eine bereits bestehende Anerkennung kann nicht erneut angeboten oder gefordert werden, und eine Annahme, die nichts mehr ändert, bringt keinen Zuwachs an Meinung oder Vertrauen. Ein Gegenangebot schließt das ursprüngliche Angebot und setzt dieselbe Verhandlung fort. Ständige Botschaften brauchen Beziehungen, die Anerkennung durch den Gaststaat und eine vereinbarte Akkreditierung; im Realismus gibt es sie vorläufig ab 1500, im Sandkasten immer. Zum Monatsende nähert sich jede Meinung um einen Punkt dem Ausgleich, Grenzspannungen sinken um 5, gegenseitige Botschaften erhöhen das Vertrauen um einen Punkt, und Angebote verfallen nach sechs Monaten ohne Antwort. Ein Grenzstreit-Ereignis meldet stets die Spannung des Paares (die höhere beider Richtungen), wie die Ansicht. Ein geladener Spielstand muss dieselben Regeln erfüllen; sonst lehnt der Kern ihn ab: kein offenes Angebot über die Sechsmonatsfrist hinaus, kein Streit um eine einzige Region mit einer Spannung über 80 (mehr ist mit einem Anspruch nicht erreichbar), kein verfallenes Angebot vor Ablauf dieser Frist, genau ein Gegenangebot je gekontertem Angebot, nicht vor ihm datiert und innerhalb seiner Sechsmonatsfrist erstellt und im Realismus keine Botschaft, die vor 1500 eröffnet wurde.

In der Atlasansicht öffnet **Staaten → Diplomatie** das Panel **Diplomatie** mit den Reitern **Beziehungen**, **Verhandlungen** und **Botschaften**. **Partner** wechselt zwischen den übrigen Staaten. **Beziehungen** zeigt Partner, Beziehung (Meinung und Status), Anerkennung in beide Richtungen, Handelsinteresse mit Faktor, Vertrauen, ob Verträge möglich sind, das Handelsabkommen, die Grenzspannung und die Ansprüche beider Seiten. Die Schnellaktionen **Gespräch** (Beziehungen und Anerkennung), **Handel** (Handelsabkommen), **Botschaft** (Akkreditierungen, erst ab der Epoche ständiger Botschaften) und **Abkommen** (fehlende Voraussetzungen und Handelsabkommen) bereiten einen Entwurf im Reiter **Verhandlungen** vor; außerdem lassen sich hier Anerkennung erteilen oder entziehen, Beziehungen abbrechen, ein Grenzstreit erheben und der Monat abschließen. **Verhandlungen** setzt die Bedingungen des neuen Angebots zusammen (höchstens acht; darüber sind Senden und Gegenangebot gesperrt; inzwischen erfüllte Bedingungen, etwa eine eben erteilte Anerkennung, fallen aus dem Entwurf heraus; Akkreditierungen lassen sich nur mit bestehenden oder im selben Angebot vorgesehenen Beziehungen wählen, die Schnellaktion **Botschaft** nimmt sie dann mit auf) und sendet es mit **Angebot senden**; die Liste zeigt alle Angebote mit dem Partner, ihre Bedingungen und ihren Stand, eingehende offene Angebote mit **Annehmen**, **Ablehnen** und **Gegenangebot** (der aktuelle Entwurf), eigene mit **Zurückziehen**. Ist ein Anspruch inzwischen beigelegt, verschwindet sein Verzicht auch aus dem Entwurf. Der Entwurf gehört zum aktiven Staat; wechselt dieser, beginnt ein leerer Entwurf. **Botschaften** zeigt die eigene Botschaft beim Partner und seine Botschaft bei uns mit Gesandtem und Eröffnungsmonat; die eigene lässt sich mit einem Gesandten eröffnen oder schließen, die fremde ausweisen. Mit `-KodDiplomacySandbox` beginnt die Diplomatie im Sandkasten.

**Einschränkungen:** Die Atlas-Registry beginnt leer im Januar des gewählten Startjahrs und ist noch nicht mit Märkten (F-16), Haushalt oder Spielstand des Atlas verbunden; der Handelsfaktor wird berechnet und angezeigt, aber noch nicht von den Märkten gelesen. Staaten, Gesandte (F-08) und Regionen (F-04) werden über ihre Kennungen geführt; der Simulationskern prüft sie nicht gegen die anderen Register. Das Atlas-Panel nimmt für einen Grenzstreit nur Regionen an, die es im Atlas gibt. Andere Staaten antworten noch nicht selbst; zum Annehmen eines Angebots wählt man in **Staaten** den angesprochenen Staat als aktiven Staat. Weitere Vertragsarten folgen mit F-28.

UI-Smoke-Test ist `KingsOfDawn.Diplomacy.EditorUi`. Die Paketprüfung `-KodAtlasView -KodDiplomacyCheck` lädt das Seed (Realismus, Januar 1936: Staaten 1 und 2 mit Beziehungen, gegenseitiger Anerkennung, Botschaften und Handelsabkommen; Staat 3 erkennt 1 an, erhebt Ansprüche auf zwei Regionen und bietet 1 Anerkennung und Beziehungen an). Sie prüft, dass ein Handelsangebot an Staat 3 nichts bindet, dass weder der Absender noch ein Dritter annehmen kann, dass ein Handelsabkommen ohne Beziehungen scheitert, dass nach Annahme des Angebots von Staat 3 die Krise den Handel auf 300 ‰ senkt und Verträge sperrt und dass nach dem Monatsabschluss (Spannung 45) das Handelsabkommen zustande kommt und den Faktor auf 1200 ‰ hebt. Fehler setzen den Exit-Code 1 wie bei den übrigen Atlas-Paketprüfungen.

## Autonome Staaten (F-35)

Der Rust-Kern `kod-ai` (Schema 2; Spielstände mit Schema 1 werden beim Laden migriert: Plan = Haushalt des offenen Jahres, Wissen neu erhoben) führt eine KI-Welt aus Haushalt (F-15) und Diplomatie (F-27). Jeder Staat ist entweder **KI-gesteuert** oder **Spieler-gesteuert**. Beide handeln nur über denselben Befehl `Act` mit Haushalts- oder Diplomatiebefehlen und denselben Regeln dieser Kerne; ein Spieler darf nur für einen spielergesteuerten Staat handeln, die KI nur für ihren eigenen. Vorbereitungen des Hosts (Kasse eröffnen, Steuerbasen, Buchungen, Moduswechsel) und der Monatsabschluss bleiben dem System vorbehalten. Charakter (Sparsamkeit, Offenheit, Ehrgeiz, je 0–100) und Entscheidungsbudget (1–8 Entscheidungen je Zug) lassen sich nur im Sandkasten ändern; die Steuerung kann jederzeit wechseln.

Ein Agent kennt nur seine Kontakte (Nachbarn im Testring sowie Staaten, mit denen er offene oder angenommene Angebote ausgetauscht hat), deren Beziehung zu ihm, den Handelsfaktor, die Grenzspannung und seine eigenen Bücher; fremde Haushalte sieht er nicht. Aus Charakter und Wissen folgen fünf Ziele mit Priorität 0–100: **Haushaltsdisziplin** (Rückstände, Kassenreichweite, Schuldenquote), **Handelswachstum** (Partner ohne Handelsabkommen), **Entwicklung** (Ehrgeiz, gebremst durch Haushaltsdruck), **Anerkennung** (Kontakte ohne Beziehungen oder Anerkennung) und **Sicherheit** (höchste Grenzspannung). Jede mögliche Handlung erhält einen Nutzen = Priorität × Eignung / 100 − Kosten. Die KI ordnet die Kandidaten nach Nutzen, dann Handlungsart und Zielstaat, und führt im Rahmen ihres Entscheidungsbudgets die besten mit positivem Nutzen aus. So sind die Entscheidungen bei gleichen Befehlen immer gleich (Replay).

Im Januar macht jeder KI-Staat seinen Haushaltszug: Er bucht die Steuern des Vorjahres und den Schuldendienst, wertet danach das Vorjahr aus (Einnahmen = die für das Vorjahr eingezogenen Steuern, auch wenn sie schon im Vorjahr gebucht wurden) und beschließt den Jahreshaushalt nach Plan; der Plan in der Ansicht ist stets der Haushalt, den der Haushaltskern für das Jahr führt (bei einem schon bestehenden Haushalt dieser). Erwartete Einnahmen sind die Steuern, die die Regeln auf die Steuerbasen des Jahres bei 80 % Durchsetzung ergeben, je Steuerart gerundet wie beim Einzug; sie stehen im Haushalt. Das Ausgabenvolumen ist ein Anteil davon – 90 % minus 0,3 Prozentpunkte je Punkt Sparsamkeit, bei hohem Haushaltsdruck nochmals 15 Punkte weniger –, höchstens aber die Kasse nach Schuldendienst; eine Entwicklungsanleihe kommt danach zum Ausgabenvolumen hinzu. Der Plan in der Ansicht ist für KI- und Spielerstaaten der Haushalt des laufenden Jahres im Haushaltskern. Ein Entwicklungsstaat mit gesunden Finanzen nimmt eine zehnjährige Anleihe auf. Danach kann er die Verbrauchsteuer um 1 Prozentpunkt ändern (3–25 %) oder Rückstände bezahlen. Am Ende jedes Monats folgt der Diplomatiezug: Angebote beantworten, Beziehungen mit gegenseitiger Anerkennung anbieten (höchstens alle zwölf Monate je Partner), Handelsabkommen anbieten oder einen Staat anerkennen. Eine Anerkennung erwidert die KI auch dann, wenn zwischen beiden noch ein Angebot offen ist. Erkennt sie einen Staat im selben Zug an, enthält ihr Beziehungsangebot diese Anerkennung nicht mehr. Was erst eine spätere Entscheidung desselben Zuges möglich macht (etwa eine Akkreditierung nach der Beziehungsaufnahme), wartet und wird danach im selben Zug ausgeführt. Was eine frühere Entscheidung desselben Zuges schon erledigt oder unmöglich gemacht hat (etwa eine Anerkennung durch ein angenommenes Angebot, die Annahme eines zweiten Angebots mit denselben Beziehungen oder eines Angebots, dessen Anerkennungen schon bestehen; ein solches Angebot wird ohne Entscheidung angenommen und damit geschlossen, auch bei verbrauchtem Budget oder schlechter Meinung), entfällt, ohne eine Entscheidung zu verbrauchen; ein Angebot, das sich noch nicht umsetzen lässt, bleibt offen, bis eine frühere Entscheidung es möglich macht oder es verfällt. Vor jeder Entscheidung bewertet und ordnet die KI alle offenen Kandidaten nach dem aktuellen Stand neu; eigene Angebote folgen dabei der aktuellen Priorität und entfallen, wenn ihre Voraussetzungen (etwa eine nicht negative Meinung für eine Anerkennung) nicht mehr gelten. Jede Antwort wird nach dem Stand beim Antworten bewertet; schon bestehende Anerkennungen zählen dabei nicht mit, und die Begründung zeigt diese Bewertung. Das Ziel einer Antwort hängt nicht von der Reihenfolge der Bedingungen ab: ein Anspruchsverzicht macht es zu Sicherheit, sonst ein Handelsabkommen zu Handelswachstum, sonst Anerkennung. Die Wirtschaftsleistung jedes Staates ist eine Host-Eingabe; sie wächst jährlich mit seinen Ausgaben für Infrastruktur, Bildung und Militär und mit seinen Handelsfaktoren und bestimmt die Steuerbasen des nächsten Jahres. Das Simulationsprotokoll behält die letzten 256 Entscheidungen mit Ziel, Priorität, Eignung, Kosten, Nutzen, Ergebnis und Zahl der ausgeführten Befehle. Ein geladener Spielstand muss diese Regeln erfüllen (auch: Diplomatiedaten nur zwischen Staaten der KI-Welt, Monatszähler innerhalb des Kalenders); sonst lehnt der Kern ihn ab. Die KI-Welt hält einen Monat vor dem letzten unterstützten Monat an, damit jeder gespeicherte Stand wieder lädt. Beim Anlegen müssen Kontakte bereits existieren; spätere Staaten werden mit einem eigenen Setup-Schritt als Kontakte ergänzt. Staaten und Kontakte lassen sich nur vor dem ersten Monatsabschluss anlegen. Diplomatiebefehle an Staaten außerhalb der KI-Welt lehnt der Kern ab. Nach einem Diplomatiebefehl aktualisieren der Handelnde und die Gegenseite ihr Wissen sofort. Ein Angebot mit denselben Bedingungen (in beliebiger Reihenfolge, auch als Gegenangebot) an denselben Staat lässt sich erst erneut senden, wenn das offene beantwortet, zurückgezogen oder abgelaufen ist. Beim Laden gilt als Plan stets der Haushalt des offenen Jahres.

In der Atlasansicht öffnet **Staaten → Autonome Staaten** das Panel mit den Reitern **KI-Ziele**, **Entscheidungen** und **Debug**. **Staat** wechselt zwischen den KI-Staaten. **KI-Ziele** zeigt die **Indikatoren** (ein Balken je Ziel), die **Details** Staat, Ziel, Priorität, Budget (Ausgabenplan des Jahres) und Nächste Entscheidung (bei Spielersteuerung „Spieler entscheidet“, im letzten offenen Monat November 5000, der sich nicht mehr schließen lässt (letzter schließbarer Monat ist Oktober 5000), „Kalenderende“, ebenso beim nächsten Haushalt) sowie die **Aktionen** **Ziele**, **Optionen** (Steuerung übernehmen oder an die KI übergeben, Entscheidungsbudget im Sandkasten), **Begründung** und **Replay** (alle Befehle erneut ausführen und vergleichen). **Entscheidungen** zeigt das Simulationsprotokoll des Staates, auf Wunsch mit Begründung; ein spielergesteuerter Staat beantwortet hier seine Angebote selbst und bietet Kontakten Beziehungen an (wie bei der KI mit den Anerkennungen, die noch fehlen). Jedes eingehende Angebot zeigt vor der Antwort alle seine Bedingungen aus Sicht des Empfängers, etwa „Beziehungen, du erkennst Staat 2 an“ oder „Handelsabkommen, du verzichtest auf deinen Anspruch auf Region 7“. **Debug** zeigt Charakter, eigene Bücher und das Wissen über die Kontakte. **Simulation prüfen** simuliert zwölf Monate. Mit `-KodAiSandbox` beginnt die KI-Welt im Sandkasten.

**Einschränkungen:** Die KI-Welt hat 20 eigene Teststaaten („Staat 1“ bis „Staat 20“, Ringnachbarschaft) ab Januar des gewählten Startjahrs und ist noch nicht mit den Staaten, der Diplomatie-Registry oder den Märkten des Atlas verbunden; gespeichert wird sie mit der Spielsitzung (F-39). Die Wirtschaftsleistung ist ein einfaches Wachstumsmodell statt der Märkte (F-16) und Unternehmen (F-17); Bauen läuft über die Haushaltslinie Infrastruktur, nicht über den Städtebau (F-21). Die KI nutzt aus der Diplomatie Beziehungen, Anerkennung und Handelsabkommen, aber keine Botschaften, Gebietsansprüche oder Gegenangebote; Charakter-KI für Ämter (F-08/F-12) folgt später. Der Spieler hat im Panel nur Angebote und Antworten; weitere Befehle gibt es über die C-ABI.

UI-Smoke-Test ist `KingsOfDawn.Ai.EditorUi`; die Rust-Tests in `kod-ai` simulieren 20 Teststaaten über 100 Jahre. Die Paketprüfung `-KodAtlasView -KodAiCheck` lädt das Seed (Realismus, Januar 1936, 20 KI-Staaten). Sie prüft fünf Ziele, Haushaltsplan und Haushaltsentscheidung von Staat 1, dass sein Wissen auf Kontakte begrenzt ist, dass Charakter und Entscheidungsbudget im Realismus gesperrt sind, dass ein spielergesteuerter Staat ein Angebot machen kann, ein KI-Staat aber keinen direkten Befehl annimmt, dass nach 120 Monaten die KI für den Spieler nichts entschieden hat, für sich selbst aber schon, und dass das Replay identisch ist. Fehler setzen den Exit-Code 1 wie bei den übrigen Atlas-Paketprüfungen.

## Spielmodi, Zeitsteuerung und Speichern (F-39)

Der Rust-Kern `kod-game` (Spielstand-Schema 2) führt eine Spielsitzung über der KI-Welt (F-35): **Spieluhr** (`GameClock`: Tagesdatum, Pause, Geschwindigkeit 1–5), **Regeln** (`RuleSet`: Realismus oder Sandkasten, Komplexität Einfach/Standard/Voll mit 8/20/64 Staaten), **Autosave** (Aus, Monatlich, Jährlich) und **Steuerung** (ein Spielerstaat oder Beobachtermodus). Alle Änderungen laufen über typisierte Befehle (`SetPaused`, `SetSpeed`, `Advance` um 1–3660 Tage, `JumpTo`, `SetObserver`, `SetAutosave`, `Ai`); jeder Monatswechsel schließt den KI-Monat ab, sodass Haushalt und Diplomatie dieselben Regeln wie in F-35 durchlaufen. Ein Datumssprung ist nur im Sandkasten erlaubt, nur vorwärts und höchstens 100 Jahre; der Kalender kennt kein Jahr null (31. Dezember 1 v. Chr. → 1. Januar 1 n. Chr.). Es gibt keine feste Endzeit; die Uhr hält erst an der Grenze des unterstützten Zeitraums (5000 n. Chr.), damit jeder Stand wieder lädt. Monatsabschlüsse über den Uhrbefehl melden je Befehl höchstens ein fälliges Autosave in drei rotierenden Plätzen.

Ein **Spielstand** besteht aus Kennung `KODGAME`, Schema-Version, Manifest (`SaveManifest`: Name bis 64 Bytes, Art Manuell/Autosave/Abzweigung, Elternstand, Datum, Regeln, Zustands-Hash, Zahl der Befehle), Snapshot des Ausgangszustands, Befehlsprotokoll (`CommandLog`), **Module** und Prüfsumme. Module sind die Stände weiterer Register des Spiels (seit Schema 2, #167): Unreal übergibt vor jedem Speichern (auch Autosave) den Stand der Staaten (`polity`) und der Siedlungen (`settlement`) als Ausgabe ihres eigenen `kod_*_save` (`kod_game_set_module`), der Kern legt sie unverändert unter die Prüfsumme. Beim Laden prüft jedes Register seinen Stand selbst (`kod_game_module`, dann `kod_*_load`); erst wenn alle ihn annehmen, ersetzen Welt, Staaten und Siedlungen den laufenden Stand, sonst bleibt alles unverändert. Spielstände aus v1.0.0-rc.1 (Schema 1) haben keine Module; beim Laden beginnen Staaten und Siedlungen leer. Beim Laden prüft der Kern Kennung, Schema (ältere Schemas laufen durch die Migration, neuere werden abgelehnt) und Prüfsumme, spielt das Protokoll auf dem Snapshot erneut ab und vergleicht Hash, Datum und Regeln mit dem Manifest; jede Abweichung lehnt den Stand ab, das laufende Spiel bleibt unverändert. So erzeugen gleicher Stand und gleiche Befehle denselben Hash, und ein geladener Stand setzt exakt fort. Ein Protokoll mit mehr als 4096 Befehlen wird beim Speichern in einen neuen Snapshot gefaltet. Geschrieben wird atomar (temporäre Datei, Synchronisieren, Umbenennen). Eine **Abzweigung** speichert den aktuellen Stand unter neuem Namen mit dem bisherigen Stand als Elternstand. In der Atlasansicht heißt sie „Abzweigung <Stand>“; gibt es den Namen schon, folgt „(2)“, „(3)“ usw., gekürzt auf 64 Bytes. Ein Spielstand überschreibt nie einen anderen: Ergeben zwei Namen denselben Dateinamen, erhält der neue eine Nummer (`rom-1-2.kodgame`); nur ein Stand mit gleichem Namen und gleicher Art ersetzt seine Datei, und Autosave-Plätze bleiben den Autosaves vorbehalten (#379). **Replay** spielt alle Befehle ab dem Ausgangszustand erneut ab und vergleicht den Hash.

In der Atlasansicht zeigt die obere Leiste Datum, **Pause**, **Start**, **»** (nächste Geschwindigkeit), die Geschwindigkeit und **System**. Läuft die Uhr, vergehen je Sekunde 1, 2, 5, 10 oder 30 Tage (Stufe 1–5); erreicht das Spiel ein neues Jahr, folgt das Atlasjahr. **System** öffnet das Panel **Spielsteuerung** mit den Reitern **Spielmodus** (laufendes Spiel, Beobachtermodus oder Staat übernehmen, neues Spiel mit Modus, Komplexität und Startjahr), **Zeit** (Zeit / Auswahl: Pause, 1×–5×; Details: Modus, Datum, Geschwindigkeit, Pause, Autosave, Steuerung; Aktionen: +1 Tag, +30 Tage, Sprung +1/+10 Jahre im Sandkasten, Replay, Spiel speichern) und **Spielstände** (Spiel speichern, Abzweigung speichern, Autosave-Einstellung, Liste mit Art, Datum und Modus, **Laden**; beschädigte Dateien werden markiert und lassen sich nicht laden). Spielstände liegen unter `Saved/SaveGames/KingsOfDawn` (`spielstand-N.kodgame`, `autosave-1…3.kodgame`). Das KI-Panel (F-35) zeigt dieselbe Welt; „Steuerung übernehmen“ macht den Staat zum Spielerstaat.

**Einschränkungen:** Der Spielstand umfasst die Spielsitzung mit der KI-Welt (F-35, Teststaaten); Staaten und Siedlungen werden mitgespeichert (#167); Atlas, Provinzen, Verfassung, Märkte, Unternehmen und die übrigen Registries noch nicht. Ein neues Spiel lässt Staaten und Siedlungen unverändert. Ein Tag ohne Monatswechsel ändert nur das Datum, weil die KI-Welt monatlich rechnet. Ein neues Spiel beginnt immer am 1. Januar des gewählten Jahres; Spielstände haben einen automatischen Namen. Die Echtzeit läuft nur bei geöffneter Atlasansicht.

UI-Smoke-Test ist `KingsOfDawn.Game.EditorUi`; die Rust-Tests in `kod-game` und `kod-ffi` (`game_abi`) prüfen Uhr, Geschwindigkeiten, Sandkasten-Sprung ohne Jahr null, Beobachter, Komplexität, Autosave-Rotation, gleichen Hash bei gleichem Stand und gleichen Befehlen, exakte Fortsetzung, beschädigte und veränderte Stände sowie Abzweigung und langes Protokoll. Die Paketprüfung `-KodAtlasView -KodGameCheck` startet das Seed (Realismus, Standard, 1. Januar 1936, Staat 1 als Spieler) in einem eigenen Prüfordner und prüft gesperrte Sprünge im Realismus, 5 Tage je Sekunde bei 3×, das monatliche Autosave, Speichern, Manifest, Laden mit gleichem Hash, Abzweigung mit Elternstand, die Ablehnung einer beschädigten Datei, Beobachtermodus, Replay und im Sandkasten den Übergang 1 v. Chr. → 1 n. Chr. sowie einen Sprung. Fehler setzen den Exit-Code 1.

## UX, Einstellungen und Onboarding (F-42)

Der Rust-Kern `kod-ux` (Schema `kod.ux` 1) hält alles, was dem Spieler gehört und nicht der Spielwelt: **Einstellungen** (`Preferences`: Sprache Deutsch/English, Auflösung 1280×720 bis 3840×2160, UI-Skalierung 75–150 % in 5-%-Schritten, Farbmodus Standard/Protanopie/Deuteranopie/Tritanopie/Hoher Kontrast, Informationsdichte Kompakt/Standard/Großzügig, Tutorial und Tooltips an/aus, Meldungen je Bereich Spiel/Diplomatie/Wirtschaft/Bau, Lautstärke Gesamt/Musik/Effekte 0–100, Bildrate 30/60/120/unbegrenzt, Kartendetail Niedrig/Mittel/Hoch), **Tastenkürzel** (jede Aktion hat genau eine Taste mit Strg/Umschalt/Alt; eine Taste gehört nie zwei Aktionen), das **Tutorial** (sechs Schritte in fester Reihenfolge: Karte, Zeit, Staat, Suche, Einstellungen, Speichern) und **Meldungen** (höchstens 64, die älteste fällt zuerst heraus; Text 1–200 Bytes, Spieldatum, gelesen/ungelesen). Alle Änderungen laufen über typisierte Befehle (`Apply`, `Bind`, `ResetShortcuts`, `CompleteStep`, `SkipTutorial`, `RestartTutorial`, `Notify`, `MarkRead`, `MarkAllRead`, `Dismiss`, `ClearNotifications`). Einstellungen werden nur als Ganzes übernommen: ist ein Wert ungültig, bleibt alles unverändert. Eine Meldung eines abgeschalteten Bereichs wird nicht gespeichert. Die C-ABI heißt `kod_ux_*`; die Ansicht kommt als JSON.

Unreal hält den Stand in `Saved/KingsOfDawn/settings.kodux` (geschrieben über eine temporäre Datei, die dann die alte ersetzt) und wendet ihn beim Start und nach „Einstellungen übernehmen“ an: Kultur (Zahlen- und Datumsformat), Anwendungsskalierung = UI-Skalierung × Dichte (0,9 / 1,0 / 1,1), Tooltips, Farbmodus von Karte, Detailkarte und Legende, Auflösung des Detailbilds (×0,5 / ×1 / ×1,5), Bildrate und Gesamtlautstärke; die Fensterauflösung nur nach „Übernehmen“ (die Engine merkt sie sich selbst). Ist die Datei beschädigt, startet das Spiel mit den Standardwerten und meldet das; die Datei wird bei der nächsten Änderung ersetzt.

In der Atlasansicht stehen in der oberen Leiste neben **System** die Knöpfe **Suche**, **Meldungen** (mit Zahl der ungelesenen) und **Einstellungen**; die Tooltips nennen die Taste. Das Panel **Einstellungen** (Mockup f42) hat die Reiter **Anzeige** (Parameter / Vorschau: Regler für Sprache, Auflösung und UI-Skalierung, Informationsdichte, Kartendetail, Bildrate, Vorschau des Zahlenformats), **Bedienung** (Tastenkürzel mit „Ändern“ – die nächste Taste wird zugeordnet, Esc bricht ab, eine belegte Taste wird abgelehnt –, „Standardtasten“, Tooltips, Tutorial an/aus, neu starten, beenden, Warnungen und Meldungen je Bereich) und **Audio** (Gesamt, Musik, Effekte). Details zeigen die übernommenen Werte (Sprache, Auflösung, UI-Skalierung, Farbmodus, Tutorial); die Aktionen **Grafik**, **Tastatur**, **Audio** und **Barrierefreiheit** springen zu den Reitern, Barrierefreiheit zeigt Farbmodus mit Farbvorschau und UI-Skalierung. Änderungen gelten erst mit **Einstellungen übernehmen**; **Verwerfen** stellt den Entwurf zurück. Die **Befehlszentrale** sucht Fenster, Befehle, Kartenmodi und Staaten des angezeigten Jahres; Enter führt den ersten Treffer aus. Wird das Panel neu aufgebaut (Monatswechsel, neue Meldung), bleibt der Fokus im Suchfeld (#386). Die **Meldungen** zeigen das Neueste zuerst mit Bereich und Datum, „Gelesen“, Entfernen, „Alle gelesen“ und „Alle löschen“; sie entstehen aus den Meldungen der Spielsteuerung (Bereich Spiel), Diplomatie, Märkte, Unternehmen, Währung, Haushalt (Wirtschaft), Siedlungen und Netze (Bau) sowie bei einer Schnellspeicherung. Das **Tutorial** steht als Hinweis über jedem Panel („Tutorial 1/6 · Karte“) mit „Erledigt“ und „Tutorial überspringen“; Zeit, Staat, Suche, Einstellungen und Speichern gelten auch als erledigt, wenn der Spieler sie ausführt. Wird das abgeschlossene oder übersprungene Tutorial in den Einstellungen wieder auf „Aktiv“ gestellt, beginnt es von vorn; wer es mittendrin ausschaltet und wieder einschaltet, macht beim offenen Schritt weiter (#387).

Standardtasten: Leertaste Pause/Weiter, Num + schneller, Num − langsamer, Strg+F Befehlszentrale, F10 Einstellungen, F9 Spielsteuerung, F5 Schnellspeichern (immer derselbe Stand „Schnellspeicherung“), Esc schließt das offene Fenster. Auf dem Mac gilt Cmd wie Strg. ← und → wechseln weiter das Atlasjahr. Die Kürzel wirken vor dem fokussierten Knopf (Leertaste löst also nie den zuletzt geklickten Knopf aus, #384) und ruhen, solange ein Textfeld den Fokus hat (#385); nur Esc schließt auch dann das offene Fenster, wenn das Textfeld die Taste nicht selbst braucht (#389).

**Farbmodi:** Für Protanopie und Deuteranopie wird der Rot-Grün-Unterschied einer Farbe zusätzlich in den Blauanteil gelegt, für Tritanopie der Blau-Gelb-Unterschied in Rot und Grün; Hoher Kontrast streckt jeden Kanal von der Mitte weg. Der Test simuliert die Farbwahrnehmung (LMS-Modell nach Fidaner et al.) und verlangt, dass verwechselbare Farbpaare danach mindestens doppelt so weit auseinander liegen. Für ausreichenden Kontrast wurde Messing (Titel und aktive Knöpfe) aufgehellt: Alle Textfarben erreichen auf allen Panelhintergründen mindestens 4,5 : 1 (WCAG AA).

**Einschränkungen:** Die Texte der Oberfläche sind deutsch; „English“ stellt bisher nur Zahlen- und Datumsformat um (Übersetzungen folgen mit der Lokalisierung). Das Spiel hat außer den Hymnen (eigene Audiodateien) noch keinen Ton; Musik- und Effektlautstärke werden gespeichert, wirken aber erst, wenn es sie gibt. Der Farbmodus färbt Karte und Legende, nicht die Panels. Die Einstellungen werden beim Öffnen der Atlasansicht geladen und angewendet.

Die UI-Tests `KingsOfDawn.Ux.Settings`, `KingsOfDawn.Ux.Shortcuts`, `KingsOfDawn.Ux.SearchTutorialNotifications` und `KingsOfDawn.Ux.Accessibility` prüfen Panel und Mockup-Bereiche, Übernehmen und Ablehnen als Ganzes, Zahlenformat, Skalierung, Speichern und Laden der Datei, beschädigte Datei, alle Standardtasten, Neubelegung mit Konfliktprüfung, Schnellspeichern, Befehlszentrale, Tutorialfortschritt, Meldungen mit Bereichsschaltern, Kontrast, Farbmodi und die Breite bei 1080p und 1440p mit 150 % Skalierung. Die Rust-Tests in `kod-ux` und `kod-ffi` (`ux_abi`) prüfen Standardwerte, Validierung, eindeutige Tasten, Tutorialreihenfolge, Meldungsgrenze, Speichern/Laden mit Invariantenprüfung und die C-ABI.

## Statistiken, Ranglisten und Analyse (F-38)

Der Rust-Kern `kod-stats` (Schema `kod.stats` 1) erfasst einmal pro Spielmonat Kennzahlen aus den Domänen. Quellen:

- Spielwelt (F-35/F-39): BIP als Jahresoutput, Steuereinnahmen, Staatsausgaben, Saldo, Schulden, Gesundheits-, Bildungs- und Militärausgaben des laufenden Jahres sowie die Zahl der Handelspartner mit Handelsabkommen.
- Bevölkerung (F-19): Einwohner, Stadtanteil, Erwerbspersonen, Geburten- und Sterberate des Vorjahres, Anteil mit Schulbildung. Ohne Spielwelt-Eintrag gilt das Haushaltseinkommen als BIP (Einkommensansatz).
- Märkte (F-16): Verbraucherpreisindex sowie Produktions-, Export- und Importwert des letzten abgeschlossenen Monats.

Die 24 Kennzahlen (`Metric`) gehören zu acht Dashboards: Bevölkerung, Produktion, Haushalt, Handel, Gesundheit, Bildung, Militär und Umwelt. Jede Kennzahl hat Einheit und Quelle.

Abgeleitete Werte rechnet der Kern selbst; der Host kann sie nicht senden:

- Wachstum und Inflation vergleichen mit dem Wert zwölf Monate zuvor.
- Die Schuldenquote ist das Verhältnis Schulden zu BIP, die Militärquote das Verhältnis Militärausgaben zu BIP.

Geldbeträge gibt es in vier Ansichten: nominal, real (mit dem Preisindex desselben Staats deflationiert), pro Kopf und real pro Kopf. Andere Kennzahlen bleiben in jeder Ansicht unverändert.

Was keine Quelle hält, bleibt **unbekannt**: in JSON `null`, im CSV ein leeres Feld, in der Oberfläche „unbekannt“, nie 0. Ein abgeleiteter Wert ist unbekannt, sobald eine Eingabe fehlt.

Pro Reihe bleiben höchstens 240 Monate (20 Jahre) erhalten; der älteste Monat fällt zuerst heraus. Bis zu fünf Vergleichsstaaten werden mit dem Spielstand gespeichert.

Weitere Regeln:

- **Rangliste:** bekannte Werte absteigend, gleiche Werte nach Staat; unbekannte Werte stehen am Ende.
- **Export:** CSV mit den Spalten `period,polity,metric,view,value`. Die Zeilen entsprechen genau den Zeitreihen der Abfragen.
- **Erfassung:** Nur `Sample` und `Clear` des Systems ändern die Reihen. Ein Monat lässt sich nicht zweimal erfassen.

Die C-ABI heißt `kod_stats_*`:

- `kod_stats_sample` liest die Handles von Spiel, Bevölkerung und Märkten; jeder darf null sein.
- `kod_stats_view_json` liefert alle Kennzahlen eines Staats in einer Ansicht, `kod_stats_ranking_json` die Rangliste.
- `kod_stats_export_csv` erzeugt den Export; dazu kommen `kod_stats_set_comparison`, `kod_stats_clear`, `kod_stats_save` und `kod_stats_load`.

In Unreal erfasst `FKodStatsRegistry` jeden Monatswechsel der Partie (`FKodAtlasViewModel::AttachStats`). Die Statistik reist als Modul `stats` im Spielstand mit; eine neue Partie beginnt sie neu.

Das Panel **Statistiken** (Mockup f38) öffnet sich über die obere Leiste oder die Befehlszentrale. Es hat drei Reiter:

- **Weltvergleich:** Staat wählen, Verlauf als Liniendiagramm für den Staat und die Vergleichsländer (ein unbekannter Monat bleibt eine Lücke), Schalter nominal/real und pro Kopf, Zeitraum 12 Monate, 5 Jahre oder 20 Jahre. Details zeigen BIP, BIP pro Kopf, Inflation, Wachstum und die Zahl der Vergleichsstaaten. Darunter die Vergleichsländer (höchstens fünf) und die Aktionen BIP, Bevölkerung, Inflation und Export.
- **Zeitreihen:** die acht Dashboards mit allen Kennzahlen, ihrem letzten Wert und ihrer Quelle.
- **Ranglisten:** BIP, Wachstum, Steuereinnahmen, Schuldenquote, Handelspartner oder Militärquote im letzten Monat.

Das Diagramm füllt die Breite des Seitenpanels. Alle drei Reiter passen bei 150 % UI-Skalierung in das Seitenpanel (v1.2.1, #394).

**Vergleich exportieren** schreibt `Saved/KingsOfDawn/Exports/statistik-<Staat>-m<Kennzahl>-<Jahr>-<Monat>.csv` mit dem Staat und den Vergleichsländern im gewählten Zeitraum.

Tests:

- Rust: `kod-stats` prüft Herkunft aus den Domänen, Summen über Regionen und Märkte, Ableitungen, Ansichten, Ranglisten, Validierung, Export gleich Zeitreihen sowie Speichern und Laden mit Invariantenprüfung. `kod-ffi` (`stats_abi`) prüft die C-ABI.
- UI: `KingsOfDawn.Stats.Sampling` prüft die Monatserfassung im Spiel, Rangliste, Export, Vergleich, Speichern/Laden und die neue Partie. `KingsOfDawn.Stats.Panel` prüft die Bereiche und Bedienelemente des Mockups, Details, Diagrammlinien, die Ansicht pro Kopf ohne Bevölkerung, den Export, die Dashboards und die Ranglisten.

**Verbleibende Einschränkungen:**

1. Die Staaten der Spielwelt haben keine eigene Bevölkerung und keine Märkte. Für sie sind Bevölkerung, Preise, Inflation, Pro-Kopf- und reale Werte unbekannt, bis Bevölkerung (F-19) und Märkte (F-16) mit der Spielwelt verbunden sind.
2. Umwelt hat noch keine Datenquelle; die Kennzahl ist immer unbekannt.
3. Ein Sprung über mehrere Monate (Sandbox) erfasst nur den Zielmonat; die übersprungenen Monate bleiben unbekannt.
4. Staatennamen der Spielwelt erscheinen als „Staat N“, wie im KI-Panel.

## Dynastien, Erbfolge und Biografien (F-09)

Der Rust-Kern `kod-dynasty` (Schema `kod.dynasty` 1) führt Häuser, Stammbäume, Ehen, Adelstitel und Lebensereignisse. Alle Änderungen geschehen im laufenden Jahr der Domäne.

- **Dynastie:** Haus mit Namen und Gründungsjahr. Eine Person gehört höchstens einem Haus an.
- **Abstammung:** höchstens ein Vater (männlich) und eine Mutter (weiblich), beide mindestens 12 Jahre älter als das Kind. Eine Mutter muss bei der Geburt leben, ein Vater darf bis zu einem Jahr vorher gestorben sein. Ein Elternverweis, der einen Kreis bilden würde, wird abgelehnt (`Conflict`); die Konsistenzprüfung meldet jeden Kreis.
- **Ehe:** zwei lebende Volljährige (ab 16), beide unverheiratet, nicht Eltern und Kind, nicht Geschwister. Der Tod beendet die Ehe; der Partner ist verwitwet.
- **Titel:** Name, Rang (Baronie, Grafschaft, Herzogtum, Königreich, Kaiserreich), optional ein Staat, Erbfolgegesetz, Träger, Regent, Krisenzustand und die vollständige Titelhistorie. Einträge der Historie werden nur angehängt und geschlossen, nie entfernt.
- **Erbfolgegesetze:** agnatische Primogenitur (nur Männer und Männerlinien), Primogenitur mit Männervorrang, absolute Primogenitur (nur das Alter zählt), Seniorat (älteste lebende Person des Hauses, Männer zuerst) und Wahlmonarchie (kein Erbe von Rechts wegen). Bei Primogenitur folgen erst die Nachkommen des Trägers, dann die Linien seiner Vorfahren. Nur lebende, ehelich geborene Personen erben; der bisherige Träger erbt nie von sich selbst.
- **Nachfolge:** Stirbt der Träger oder dankt er ab, erbt der erste Erbe im selben Jahr. Ohne rechtmäßigen Erben wird der Titel frei und gerät in eine **Nachfolgekrise**, bis ihn jemand erhält (`Grant`).
- **Regentschaft:** Ein minderjähriger Träger erhält einen Regenten: den lebenden volljährigen Elternteil (Mutter zuerst), sonst die älteste volljährige Person seines Hauses. Ohne Regenten ist auch das eine Krise, bis ein Regent eingesetzt wird. Mit der Volljährigkeit endet die Regentschaft. Stirbt der Regent, folgt der nächste.
- **Altern und Tod:** Das Alter folgt aus Geburtsjahr und Domänenjahr. `AdvanceYear` geht ein Jahr weiter und wendet die veröffentlichte Sterbetafel (`mortality_permille`, 5 ‰ bis 350 ‰, ab 110 Jahren 1000 ‰) mit einem Zufallswurf pro Person aus Seed und Personen-ID an. Derselbe Seed ergibt dieselben Todesfälle. Ab 60 Jahren lautet die Ursache „Alter“, darunter „Krankheit“.
- **Lebensereignisse:** Geburt, Ehe, Witwenschaft, Tod (mit Ursache und Alter), Verleihung, Erbe, Abdankung, Beginn und Ende einer Regentschaft, Krise und Gesetzesänderung. Die Biografie einer Person sind ihre Ereignisse und die Regentschaften für sie.

Die Abfrage **Nachfolge simulieren** (`Simulate`) zeigt Erben, Regenten und Krise für den Fall, dass der Träger jetzt stirbt. Sie ändert nichts.

Die C-ABI heißt `kod_dynasty_*`:

- `kod_dynasty_create` und `kod_dynasty_create_fixture` (fiktives Haus Aurelian, in ein beliebiges Startjahr verschoben).
- Befehle: `found`, `add_member` (`KodDynastyMember`), `set_parents`, `marry`, `die`, `create_title`, `grant`, `abdicate`, `set_rule`, `set_regent`, `sync_year` und `advance_year`. Optionale IDs sind 0.
- `kod_dynasty_view_json` liefert Häuser, Personen, Titel mit Historie, den ersten zehn Erben und der Vorschau. `kod_dynasty_biography_json` liefert die Lebensereignisse einer Person.
- `kod_dynasty_save` und `kod_dynasty_load` prüfen beim Laden die Invarianten.

In Unreal beginnt `FKodDynastyRegistry` mit dem Seed-Haus im Spieljahr (`FKodAtlasViewModel::AttachDynasty`). Jedes neue Spieljahr ist ein Sterbeschritt mit einem Seed aus dem Jahr; Sprünge über mehr als 200 Jahre verschieben nur das Jahr. Die Dynastien reisen als Modul `dynasty` im Spielstand mit. Eine neue Partie oder ein älterer Spielstand ohne Dynastien startet das Seed-Haus im Spieljahr neu.

Das Panel **Dynastien** (Mockup f09) öffnet sich über die Staatsaktionen oder die Befehlszentrale. Paketprüfung: `-KodDynastyCheck` prüft Seed-Haus, Nachfolge, Regentschaft und Speichern/Laden und öffnet das Panel; `-KodDynastyTab=1` zeigt die Erbfolge mit Simulation, `=2` die Biografie. Es hat drei Reiter:

- **Stammbaum:** Haus wählen. Hierarchie/Struktur zeigt den Stammbaum nach Generationen eingerückt, mit Lebensdaten, Ehepartner und Titelträgern. Details zeigen Haus, Oberhaupt, Erbfolge, Regent, Ansprüche und die Auswahl. Aktionen: Mitglied hinzufügen (Kind der gewählten Person und ihres Ehepartners), Titel zuweisen, Erbenliste und Biografie.
- **Erbfolge:** Titel mit Krisenmarke, Rang, Erbfolgegesetz, Träger, Regentschaft und Lage, Erbenliste, Titelhistorie und die Vorschau „Nachfolge simulieren“. Aktionen: Nachfolge simulieren, Abdanken, Titel zuweisen und Als Regent einsetzen.
- **Biografie:** Leben, Haus, Eltern, Ehe, Kinder, Todesursache und die Lebensereignisse der gewählten Person.

**Erbfolge ändern** schaltet das Gesetz des gewählten Titels weiter.

Tests:

- Rust: `kod-dynasty` prüft das Seed-Haus, die Erbenlisten aller fünf Gesetze, uneheliche und verstorbene Personen, Kreisfreiheit, Ehen, Tod mit Nachfolge und intakter Titelhistorie, Krise und Verleihung, Regentschaft bis zur Volljährigkeit, Abdankung, die unveränderte Simulation, reproduzierbares Altern und Sterben, Validierung sowie Kodierung und Spielstand. `kod-ffi` (`dynasty_abi`) prüft die C-ABI.
- UI: `KingsOfDawn.Dynasty.Succession` prüft Erben, Tod und Nachfolge, Regentschaft, Biografie, das reproduzierbare Altern und ältere Spielstände. `KingsOfDawn.Dynasty.GameSave` prüft das Altern mit der Spieluhr, Speichern/Laden und die neue Partie. `KingsOfDawn.Dynasty.PanelUi` prüft die Bereiche und Bedienelemente des Mockups, Details, Mitglied hinzufügen, die Simulation ohne Änderung, Erbfolge ändern, Krise und Verleihung sowie die Biografie.

**Verbleibende Einschränkungen:**

1. Die Dynastien sind noch nicht mit den Personen (F-08) und den Staatsoberhäuptern der Verfassung (F-07) verbunden. Das Seed-Haus ist fiktiv; ein Titel kann einen Staat nennen, steuert ihn aber nicht.
2. Geburten entstehen nur über „Mitglied hinzufügen“; die Simulation erzeugt keine Kinder von selbst.
3. Ehen enden nur durch den Tod; Scheidung und Annullierung fehlen.
4. Eine Nachfolgekrise löst noch keine Thronansprüche oder Kriege aus.

## Parteien, Ideologien und Wahlen (F-11)

Der Rust-Kern `kod-elections` (Schema `kod.elections` 1) führt Ideologien, Parteien, Wahlkreise, Wählergruppen, das Wahlrecht, Wahlen und Koalitionen.

- **Ideologie:** Name und Werteprofil auf vier Achsen von −100 bis +100: Wirtschaft (Plan – Markt), Gesellschaft (progressiv – traditionell), Staat (liberal – autoritär) und Nation (international – national).
- **Partei:** Sie wird auf einer Ideologie gegründet. Ihr Wahlprogramm darf je Achse höchstens 40 vom Profil der Ideologie abweichen. Eine Kampagne (0–100 %) erhöht ihre Anziehung bis zur nächsten Wahl.
- **Wahlkreis:** Name und feste Sitzzahl (1–500, zusammen höchstens 1000).
- **Wählergruppe:** Erwachsene eines Wahlkreises nach Schicht (Bauern, Arbeiter, Mittelschicht, Oberschicht) und Geschlecht, mit Werteprofil, Anzahl je Altersstufe (18, 21, 25, 30) und Wahlbeteiligung.
- **Wahlrecht:** Verfahren (D'Hondt, Sainte-Laguë oder relative Mehrheitswahl), landesweite Sperrklausel (0–20 %, nur bei Verhältniswahl), Wahlalter, Frauenwahlrecht und Zensus (nur Mittel- und Oberschicht). Nur wen das Gesetz berechtigt, wählt.
- **Wahl:** Jede wahlberechtigte Person wählt genau eine Partei oder enthält sich. Je Wahlkreis gilt `Wahlberechtigte = Σ Stimmen + Enthaltungen`. Die Stimmen einer Gruppe verteilen sich nach der Nähe ihres Profils zum Wahlprogramm und nach der Kampagne. Die Sitze werden je Wahlkreis nach dem gewählten Verfahren vergeben (Höchstzahlen; bei Gleichstand gewinnt die Partei mit mehr Stimmen, dann die kleinere ID). Bei relativer Mehrheitswahl erhält die stärkste Partei alle Sitze des Wahlkreises. Scheitern alle Parteien an der Sperrklausel, zählen alle. Ein Seed fügt je Gruppe und Partei eine reproduzierbare Schwankung von bis zu ±5 % hinzu.
- **Mehrheit:** mehr als die Hälfte aller Sitze. Die **Legitimität** ist der Anteil der Stimmen an allen Erwachsenen.
- **Koalition:** Sie entsteht nur, wenn alle Partner zustimmen. Ein Partner lehnt ab, wenn sein Programm mehr als 200 vom Programm der führenden (ersten) Partei entfernt ist, wenn er keinen Sitz hat oder wenn der Koalition die Mehrheit fehlt. Parteien mit Sitzen außerhalb der Regierung sind die Opposition. Eine Wahl beendet die Regierung.
- **Wahltermin:** Nach jeder Wahl liegt der nächste Termin eine Wahlperiode (1–10 Jahre) später. Ein früherer Termin kann angesetzt werden. Erreicht das Jahr den Termin, findet die Wahl mit einem Seed aus dem Jahr statt.
- **Umfrage:** dasselbe Modell mit einem Seed, als landesweite Stimmenanteile in Promille. Sie ändert nichts. Die **Sitzprojektion** zeigt die Sitze einer Wahl heute ohne Schwankung.
- **Epochenregeln (Realismus):** D'Hondt ab 1878 und Sainte-Laguë ab 1910 (Jahre der Veröffentlichung), Frauenwahlrecht ab 1893 (erstes nationales Frauenwahlrecht, Neuseeland). Die Sandbox erlaubt alles.

Die C-ABI heißt `kod_elections_*`:

- `kod_elections_create` und `kod_elections_create_fixture` (fiktives Beispielparlament, in ein beliebiges Startjahr verschoben).
- Befehle: `set_mode`, `create_ideology`, `found_party`, `set_program`, `campaign`, `add_district`, `add_group` (`KodElectionsGroup`), `set_law`, `set_term`, `schedule`, `hold`, `propose_coalition`, `dissolve_coalition`, `sync_year` und `advance_year`.
- `kod_elections_view_json` liefert Gesetz, Wählerschaft, Ideologien, Parteien mit Sitzen und Stimmen, Wahlkreise, die letzte Wahl mit Ergebnissen je Wahlkreis, Projektion, Regierung, Opposition und den letzten Koalitionsvorschlag mit Antworten. `kod_elections_poll_json` liefert eine Umfrage.
- `kod_elections_save` und `kod_elections_load` prüfen beim Laden die Invarianten.

Das Beispielparlament ist fiktiv: sechs Ideologien, fünf Parteien (gegründet 12 bis 50 Jahre vor dem Start), vier Wahlkreise mit 165 Sitzen und 32 Wählergruppen mit 5,52 Mio. Erwachsenen. Es wählt im Startjahr nach dem Gesetz seiner Epoche (Wahlalter 21; vor 1878 Mehrheitswahl ohne Sperrklausel, sonst D'Hondt mit 4 %; Frauenwahlrecht ab 1893).

In Unreal beginnt `FKodElectionsRegistry` mit dem Beispielparlament im Spieljahr (`FKodAtlasViewModel::AttachElections`). Jedes neue Spieljahr ist ein Jahresschritt, der eine fällige Wahl abhält; Sprünge über mehr als 200 Jahre verschieben nur das Jahr. Die Wahlen reisen als Modul `elections` im Spielstand mit. Eine neue Partie oder ein älterer Spielstand ohne Wahlen startet das Beispielparlament im Spieljahr neu.

Das Panel **Parteien & Wahlen** (Mockup f11) öffnet sich über die Staatsaktionen oder die Befehlszentrale. Paketprüfung: `-KodElectionsCheck` prüft Parlament, Koalitionszustimmung, Wahlrecht, Wahl und Speichern/Laden und öffnet das Panel. `-KodElectionsTab=1` zeigt die Parteien, `=2` die Umfragen. `-KodElectionsConfig` öffnet das Wahlgesetz, `-KodElectionsCoalition` schlägt Volkspartei, Bauernbund und Nationale Sammlung vor. Es hat drei Reiter:

- **Parlament:** Sitzverteilung als Punktraster (ein Punkt je Sitz, ab 400 Sitzen je mehrere) mit Legende, Sitzen und Stimmenanteil. Details zeigen Sitze, Mehrheit, Wahltermin, Legitimität, Wahlrecht und Wahlbeteiligung. Danach folgen Regierung und Opposition sowie **Koalition bilden**: Partner wählen (die erste Partei führt), Sitze der Auswahl gegen die Mehrheit und die Antworten. Aktionen: Partei gründen, Wahl ansetzen (Neuwahl jetzt), Koalition und Regierung auflösen.
- **Parteien:** Parteiliste mit Sitzen; für die gewählte Partei Ideologie, Gründungsjahr, Stimmen und Kampagne, das Wahlprogramm mit ±10 je Achse und die Aktionen Kampagne (Stufen von 25 %) und Partei gründen.
- **Umfragen:** Umfrage mit Balken (beim Öffnen und mit „Neue Umfrage“), Sitzprojektion und Wahlkreise mit Wahlberechtigten.

**Wahl konfigurieren** öffnet das Wahlgesetz: Verfahren, Sperrklausel, Wahlalter (18, 21, 25, 30), Frauenwahlrecht, Zensus und Wahlperiode. Das Gesetz gilt ab der nächsten Wahl.

Tests:

- Rust: `kod-elections` prüft das Beispielparlament, die Sitzvergabe nach D'Hondt, Sainte-Laguë und Mehrheitswahl, die Sperrklausel, die Wahlberechtigung, die Epochenregeln, die Koalitionszustimmung, Programme, Kampagnen und Umfragen, Wahltermine, Validierung sowie Kodierung und Spielstand. `kod-ffi` (`elections_abi`) prüft die C-ABI.
- UI: `KingsOfDawn.Elections.Parliament` prüft Sitze, bilanzierte Stimmen, Wahlrecht, Mehrheitswahl, Epochenregeln, Koalitionen und Umfragen. `KingsOfDawn.Elections.GameSave` prüft die Wahl am Termin mit der Spieluhr, Speichern/Laden und die neue Partie. `KingsOfDawn.Elections.PanelUi` prüft die Bedienelemente des Mockups, die Details, Koalition bilden mit Ablehnung und Zustimmung, Programm, Kampagne, Parteigründung, Umfragen, das Wahlgesetz, die Neuwahl und die Breite jedes Reiters.

**Verbleibende Einschränkungen:**

1. Das Parlament ist noch nicht mit den Staaten, der Verfassung (F-07), den Personen (F-08) und der Bevölkerung (F-10) verbunden. Das Beispielparlament ist fiktiv, und die Wählergruppen ändern sich nicht von selbst.
2. Neue Ideologien, Wahlkreise und Wählergruppen gibt es über die C-ABI, im Panel noch nicht. Eine im Panel gegründete Partei trägt einen erzeugten Namen.
3. Es gibt keine Direktkandidaten, Stichwahlen, Zweitstimmen oder Überhangmandate. Die Wahlbeteiligung jeder Gruppe ist fest.
4. Eine Regierung ohne Mehrheit (Minderheitsregierung), Misstrauensvoten und Parteispaltungen fehlen.

## Justiz, Sicherheit und Bürgerrechte (F-13)

Das Panel **Justiz & Sicherheit** (Staatsaktion oder Befehlszentrale) zeigt die Justiz des Spiels. Die Regeln liegen im Rust-Crate `kod-justice`; Unreal stellt nur dar und leitet weiter.

- **Gerichte:** Indikatoren I–IV (Grundrechte in Kraft, Normen ohne Verfassungskonflikt, Verfahrensdauer, Aufklärungsquote). Der Rechtsstaat ist ihr Mittelwert. Die Details zeigen Gerichtsorte, offene Fälle, Durchschnittsdauer, Polizeikräfte und Rechtsstaat. Der Fallbestand listet jede Instanz mit Eingängen, Erledigungen und offenen Straf- und Zivilfällen. Richter lassen sich in Schritten von 10 % ändern.
- **Kapazität:** Ein Richter entscheidet im Jahr 200 Fälle in erster Instanz, 60 in der Berufung und 20 am Verfassungsgericht. Was die Kapazität übersteigt, bleibt offen. Strafsachen gehen vor Zivilsachen. Die Durchschnittsdauer ergibt sich aus dem Rückstand im Verhältnis zur Erledigung, mindestens 60 Tage. Ohne erstinstanzliches Gericht bleiben Fälle ungehört.
- **Grundrechte und Rechtsmittel:** Sieben Grundrechte sind garantiert, einschränkbar oder ausgesetzt. Eine Norm, die ein garantiertes Recht einschränkt, steht im Verfassungskonflikt. „Rechtsmittel“ wählt sie aus, „Rechtsmittel einlegen“ legt sie dem Verfassungsgericht vor. Hat das Gericht in diesem Jahr Kapazität, entscheidet es sofort; sonst bleibt der Fall anhängig, bis Richter oder ein neues Jahr Kapazität schaffen. Verfassungswidrige Normen werden für nichtig erklärt, alle anderen bestätigt.
- **Polizei und Kriminalität:** Die Aufklärungsquote folgt den Beamten je Einwohner (höchstens 80 %). Kriminalität ist ein Aggregat je Region aus Arbeitslosigkeit, Armut, Anteil junger Erwachsener, Verstädterung, Aufklärungsquote und Rechtsstaat. Kultur und Religion der Regionen werden gespeichert, fließen aber nicht ein und werden im Panel nicht gezeigt.
- **Reform vorlegen:** Richter der gewählten Instanz, Berufungsquote (höchstens 50 %) und eine neue Norm, die das gewählte Grundrecht einschränkt.
- **Spiel:** Die Beispieljustiz startet im Spieljahr und simuliert je Spieljahr ein Jahr. Sie wird mit dem Spielstand gespeichert und geladen. Im Realismusmodus gibt es ein Verfassungsgericht erst ab 1920; im Sandbox-Modus darf es jederzeit gegründet werden.
- **Paketprüfung:** `-KodJusticeCheck` prüft im gepackten Spiel Justiz, Normenkontrolle nach Kapazität, Speichern und Laden. `-KodJusticeTab=0|1|2`, `-KodJusticeChallenge` und `-KodJusticeReform` öffnen das Panel für Screenshots.

**Grenzen:** Die Justiz ist ein Beispielstaat mit vier Regionen, nicht an die Provinzen des Atlas gebunden. Einzelne Strafverfahren, Richterpersonen und Gerichtsorte auf der Karte gibt es noch nicht. Die Zahlen sind Spielmodelle, keine historischen Daten.

## Kultur, Religion und Sprache (F-20)

Das Panel **Kultur & Religion** (Staatsaktion oder Befehlszentrale) zeigt Kulturen, Religionen und Sprachen des Spiels. Die Regeln liegen im Rust-Crate `kod-culture`; Unreal stellt nur dar und leitet weiter.

- **Indikatoren I–IV:** kulturelle Vielfalt (1 − Herfindahl-Index der Kulturanteile), Mehrsprachigkeit (Untergrenze der Einwohner mit mindestens zwei Sprachen), Religionsfreiheit (frei 100 %, toleriert 70 %, Staatskirche 45 %, unterdrückt 10 %) und Integration (Untergrenze der Einwohner, die eine Amtssprache sprechen).
- **Details:** die zwei größten Gruppen des Reiters, die übrigen, Kulturgruppen, Religionslose oder Amtssprachen und offene Institutionen.
- **Mehrfachzugehörigkeit:** Je Region hält jede Kultur, Sprache und Religion einen Anteil in Promille. Kultur- und Sprachanteile dürfen zusammen über 100 % liegen, weil Menschen zwei Kulturen angehören oder zwei Sprachen sprechen. Religionsanteile ergeben höchstens 100 %; der Rest gehört keiner Religion an.
- **Prozesse:** Nach der Erhebung einer Region ändern sich Anteile nur über Prozesse: Assimilation (Kultur A zu B), Spracherwerb (eine Sprache kommt hinzu), Sprachwechsel (Sprache A zu B) und Konversion (Religion A zu B oder zu keiner). Jedes simulierte Jahr schreibt je Prozess einen Schritt mit der bewegten Menge in den Verlauf. Die wirksame Rate hängt nur von der Grundrate, von Institutionen der Ziel- und der Ausgangsgruppe in der Region (Mitglieder je Einwohner), von der Politik (Staatsreligion, Amtssprachen) und von ±10 % Zufall ab. Keine Kultur, Sprache oder Religion hat einen festen Leistungswert. Im Realismus ändert ein Prozess höchstens 5 % im Jahr, im Sandbox-Modus bis 100 %.
- **Institutionen:** Schulen (Sprache), Gotteshäuser (Religion) und Kulturvereine (Kultur). Das Panel gründet sie mit einem Mitglied je hundert Einwohner der Region.
- **Religionsfreiheit:** Staatskirche und Unterdrückung brauchen eine Staatsreligion. Unter Unterdrückung darf nur die Staatsreligion durch Konversion wachsen und Gotteshäuser eröffnen. Konversionen zur Staatsreligion sind unter der Staatskirche um die Hälfte, unter Unterdrückung um das Doppelte schneller.
- **Aktionen:** „Kultur erstellen“ und „Religion erstellen“ definieren eine neue Gruppe ohne Anteile; sie verbreitet sich nur über Prozesse. „Sprache bearbeiten“ schaltet die Amtssprache und die Rate der Prozesse zur gewählten Sprache in der Region. „Feiertage“ listet Feiertage der Kulturen, Religionen und des Staates und trägt neue ein.
- **Spiel:** Der Beispielstaat startet im Spieljahr und simuliert je Spieljahr ein Jahr. Er wird mit dem Spielstand gespeichert und geladen.
- **Paketprüfung:** `-KodCultureCheck` prüft im gepackten Spiel Mehrfachzugehörigkeit, Realismusgrenze, einen nachvollziehbaren Prozess, Religionsfreiheit, Speichern und Laden. `-KodCultureTab=0|1|2`, `-KodCultureEdit` und `-KodCultureHolidays` öffnen das Panel für Screenshots.

**Grenzen:** Kultur und Religion gehören zu einem Beispielstaat mit vier Regionen, nicht zu den Provinzen des Atlas. Die Bevölkerung (F-19) wandert noch nicht mit ihren Zugehörigkeiten in diese Anteile. Namen und Traditionen lassen sich über die C-ABI vergeben; das Panel erzeugt Namen. Der Fuß des Panels zeigt „Feiertage“ statt „Änderungen speichern“, weil jede Änderung sofort gilt. Die Zahlen sind Spielmodelle, keine historischen Daten.

## Bildung, Gesundheit und Sozialstaat (F-23)

Das Panel **Sozialstaat** (Staatsaktion oder Befehlszentrale) zeigt Bildung, Gesundheit, Renten und Sozialleistungen des Spiels. Die Regeln liegen im Rust-Crate `kod-welfare`; Unreal stellt nur dar und leitet weiter.

- **Indikatoren I–IV:** Alphabetisierung der Erwachsenen, Gesundheitsversorgung, Finanzierung der Renten und Finanzierung der Sozialleistungen (Anteil des Bedarfs, den das letzte Jahr bezahlt hat).
- **Details:** Alphabetisierung, Schulplätze, Lebenserwartung, Krankenhausbetten und Rentenbudget wie im Mockup.
- **Bildung mit Verzögerung:** Schulplätze, Lehrkräfte (eine je 30 Schüler), Ausbildungs- (ab 1850) und Studienplätze bestimmen den Bildungsstand des heutigen Jahrgangs. Er wird zehn Jahre später erwachsen und ersetzt dann ein Vierzigstel der Erwachsenen. Die Alphabetisierung steigt deshalb erst Jahre nach dem Bau von Schulen. Der Reiter zeigt den Bildungsstand der Erwachsenen (ohne Schulbildung, Schule, Ausbildung, Hochschule) neben dem des heutigen Jahrgangs.
- **Gesundheit als Gesamtgröße:** Versorgung ergibt sich aus Betten (Bedarf 5 je 1.000 Einwohner) und Ärzten (1 je 1.000), dem Zugang und dem bezahlten Anteil des Etats. Sie senkt die Sterblichkeit und hebt die Lebenserwartung. Sterbefälle sind Gesamtzahlen je Region mit ±5 % Zufall; das Modell sagt keinen einzelnen Todesfall voraus.
- **Epidemien:** Im Realismus brechen Epidemien zufällig aus, bei guter Versorgung seltener. Sie verlaufen als Ansteckungsmodell; Versorgung bremst die Ausbreitung und senkt die Sterblichkeit. Im Sandbox-Modus löst „Epidemie auslösen“ eine Epidemie aus.
- **Renten und Leistungen brauchen Finanzierung:** Rente (Realismus ab 1889), Sozialhilfe, Krankenversicherung (ab 1883), Kindergeld (ab 1900) und Arbeitslosenversicherung (ab 1911) entstehen oder steigen nur, wenn der Etat des Bereichs alle Zusagen deckt. Ein Etat darf nicht unter die Zusagen sinken. Jedes Jahr fließen die Einnahmen in die Sozialkasse; jeder Bereich erhält seinen Bedarf bis zu seinem Etat. Reicht die Kasse nicht, wird anteilig gekürzt und die Indikatoren III und IV sinken.
- **Aktionen:** „Schulen“ (10.000 Schulplätze und 334 Lehrkräfte in der Region), „Gesundheit“ (1.000 Betten und 200 Ärzte), „Renten“ (Rente je Rentner +5) und „Versicherung“ (Krankenversicherung einführen oder 10 % mehr Menschen versichern). „Sozialbudget ändern“ öffnet die Etats mit Schritten von 5 % des Bedarfs und „= Bedarf“.
- **Spiel:** Der Beispielstaat startet im Spieljahr und simuliert je Spieljahr ein Jahr. Er wird mit dem Spielstand gespeichert und geladen.
- **Paketprüfung:** `-KodWelfareCheck` prüft im gepackten Spiel die Finanzierungsregel, eine finanzierte Leistung, Bau von Schulen und Krankenhäusern, die Bildungsverzögerung, die Wirkung auf die Sterblichkeit, Speichern und Laden. `-KodWelfareTab=0|1|2` und `-KodWelfareBudget` öffnen das Panel für Screenshots.

**Grenzen:** Der Sozialstaat gehört zu einem Beispielstaat mit vier Regionen, nicht zu den Provinzen des Atlas. Die Sozialkasse ist noch nicht mit dem Staatshaushalt (F-08) verbunden, und Bevölkerung (F-19) und Sozialstaat teilen keine Einwohnerzahlen. Der Fuß des Panels zeigt „Sozialbudget ändern“ statt „Änderungen speichern“, weil jede Änderung sofort gilt. Die Zahlen und Jahreszahlen der Einführung sind Spielmodelle, keine historischen Daten.

## Öffentliche Meinung, Medien und Unruhen (F-24)

Das Panel **Öffentliche Meinung** (Staatsaktion oder Befehlszentrale) zeigt Stimmung, Medien und Unruhen des Spiels. Die Regeln liegen im Rust-Crate `kod-opinion`; Unreal stellt nur dar und leitet weiter.

- **Indikatoren I–IV:** Zufriedenheit der Bevölkerung, Legitimität der Regierung, Vertrauen in die Medien und Ruhe im Land.
- **Details:** Zufriedenheit, Gewerkschaften (organisierter Anteil der Arbeiterschaft), Unternehmer, Streikrisiko und Pressefreiheit wie im Mockup.
- **Interessengruppen:** Sieben Gruppen (Arbeiterschaft, Bauernschaft, Unternehmerverband, Bürgertum, Klerus, Offizierskorps, Studentenschaft). Jede hat eine eigene Sicht auf sechs Lebensbedingungen (Löhne, Preise, Arbeit, Sozialstaat, Bürgerrechte, Ordnung) mit eigenen Gewichten. Ihre Zufriedenheit bewegt sich jedes Jahr halb zum Ziel aus dieser Sicht samt Medienwirkung und schwankt zufällig um höchstens ihren Eigensinn. Keine Gruppe reagiert deshalb zweimal gleich.
- **Erklärbar:** Für die gewählte Gruppe zeigt das Panel den Vorjahreswert, das Ziel, die Medienwirkung und den Zufall. „Ereignisse“ öffnet die Chronik: jede Änderung mit ihrem Grund.
- **Forderungen:** Fällt die Sicht einer Gruppe auf ein Thema unter 45 %, fordert sie Besserung (höchstens drei offene Forderungen). Gewähren verbessert die Lage für die Gruppe; Gruppen mit der gegenteiligen Sicht verlieren. Ablehnen radikalisiert die Gruppe.
- **Medien:** Zeitungen (Realismus ab 1605), Rundfunk (ab 1920) und Fernsehen (ab 1936) mit Reichweite und Haltung. Pressefreiheit „Frei“, „Eingeschränkt“ oder „Zensiert“: Einschränkung und Zensur dämpfen kritische Medien, senken aber das Vertrauen und die Bürgerrechte. Unter Zensur darf nur der Staat Medien gründen. „Zeitungen“ gründet eine ausgewogene Zeitung.
- **Proteste und Streiks:** Sie entstehen nur aus Unzufriedenheit, Organisation und Radikalität einer Gruppe (Druck ab 10 %). Ursache und Druck beim Beginn werden gespeichert und angezeigt. Organisierte Arbeiter und Bauern streiken; im Realismus gibt es Gewerkschaften und Streiks erst ab 1824 (Spielschwelle), davor nur Kundgebungen. Jedes Jahr eskalieren Proteste (bis Aufstand oder Revolution) oder beruhigen sich. „Dialog“ senkt die Radikalität; „unterdrücken“ senkt die Stufe sofort, radikalisiert aber und kostet Legitimität. „Dialog eröffnen“ wendet sich an den schwersten Protest.
- **Krise:** Eine Revolution oder Legitimität unter 30 % löst eine politische Krise aus. Sie endet, wenn kein schwerer Protest mehr läuft und die Legitimität wieder 40 % erreicht.
- **Realismus und Sandbox:** Im Realismus treten Ereignisse (Teuerung, Wirtschaftskrise, Lohnerhöhung, Sozialreform, Skandal, Polizeigewalt) zufällig auf. Im Sandbox-Modus lassen sie sich auslösen, ebenso Proteste einer Gruppe.
- **Spiel:** Der Beispielstaat startet im Spieljahr und simuliert je Spieljahr ein Jahr. Er wird mit dem Spielstand gespeichert und geladen.
- **Paketprüfung:** `-KodOpinionCheck` prüft im gepackten Spiel den Zustand, Zensur, einen Streik aus schlechten Lebensbedingungen, Eskalation und Abschwächung, eine Forderung, Speichern und Laden. `-KodOpinionTab=0|1|2`, `-KodOpinionDemands` und `-KodOpinionEvents` öffnen das Panel für Screenshots.

**Grenzen:** Die Meinung gehört zu einem Beispielstaat mit vier Regionen, nicht zu den Provinzen des Atlas. Die Lebensbedingungen sind noch nicht mit Wirtschaft, Haushalt, Justiz oder Sozialstaat verbunden; sie ändern sich durch Forderungen, Ereignisse und den Sandbox-Modus. Die Zahlen sind Spielmodelle, keine historischen Daten.

## Umwelt, Klima und Landwirtschaft (F-25)

Das Panel **Umwelt & Landwirtschaft** (Staatsaktion oder Befehlszentrale) zeigt Ernte, Klima und Ressourcen des Spiels. Die Regeln liegen im Rust-Crate `kod-environment`; Unreal stellt nur dar und leitet weiter.

- **Ernte:** Jede Region hat ein Klima (Ozeanisch, Kontinental, Mediterran, Alpin, Arid), Ackerflächen mit Feldfrüchten, Bodenfruchtbarkeit und Bodenfeuchte. Die Ernte ergibt sich aus Fläche, Ertrag, Fruchtbarkeit, Wetter und Verlusten. Im Realismus gibt es Mais ab 1550, Kartoffeln ab 1570 und Zuckerrüben ab 1802.
- **Wetter:** Temperatur und Niederschlag entstehen monatlich aus dem Klima und einem Seed. Derselbe Seed ergibt dasselbe Wetter. Die Vorhersage zeigt eine Spanne; vor 1850 (Meteorologie) ist sie deutlich unsicherer.
- **Katastrophen:** Dürren entstehen aus schlechtem Wetter, Hochwasser aus Starkregen. Im Realismus treten Sturm, Schädlinge und Waldbrand zufällig auf. Im Sandbox-Modus lassen sich Dürre und Hochwasser auslösen. Fällt eine Ernte um mehr als 20 % unter ihr Potenzial, meldet das Spiel einen Ernteschock.
- **Markt:** „An den Markt“ liefert das Monatsangebot an Getreide und Kartoffeln an den Markt des Spiels. Eine schlechte Ernte senkt damit das Angebot und hebt den Preis.
- **Nachhaltige Maßnahmen:** Bewässerung (aus dem Wasservorrat), Fruchtwechsel (Realismus ab 1730), Kunstdünger (ab 1913, belastet das Wasser), Talsperren (ab 1900), Abgasfilter (ab 1960), Aufforstung, Holzeinschlag und Schutzgebiete. Schutzgebiete werden nie gerodet.
- **Ressourcen:** Lagerstätten (Kohle ab 1750, Eisenerz, Kupfer, Erdöl ab 1859, Erdgas ab 1900) haben einen Vorrat und eine Förderung. Das Panel zeigt die Restjahre; erschöpfte Lagerstätten fördern nichts mehr.
- **Klima:** Emissionen entstehen aus Förderung und Holzeinschlag; Filter senken sie. Die Erwärmung folgt den kumulierten Emissionen. Alle Werte sind Modellwerte; das Panel weist darauf hin, dass es keine historischen Messwerte sind (Messreihe erst ab 1958).
- **Spiel:** Der Beispielstaat startet im Spieljahr und simuliert je Spieljahr ein Jahr. Er wird mit dem Spielstand gespeichert und geladen.
- **Paketprüfung:** `-KodEnvironmentCheck` prüft im gepackten Spiel den Zustand, die Epochenregeln, deterministisches Wetter, eine Sandbox-Dürre mit Ernteschock, das Marktangebot und den Preis, eine erschöpfte Lagerstätte, Speichern und Laden. `-KodEnvironmentTab=0|1|2` und `-KodEnvironmentPlan` öffnen das Panel für Screenshots.

**Grenzen:** Umwelt und Landwirtschaft gehören zu einem Beispielstaat mit vier Regionen, nicht zu den Provinzen des Atlas. Wetter, Erträge und Emissionen sind Spielmodelle, keine historischen Daten. Die Industrie des Spiels erzeugt noch keine Emissionen; sie stammen aus Lagerstätten und Holzeinschlag.

## Forschung, Erfindungen und Wissenstransfer (F-26)

Das Panel **Forschung** (Staatsaktion oder Befehlszentrale) zeigt Technologien, Institute und Patente des Spiels. Die Regeln liegen im Rust-Crate `kod-research`; Unreal stellt nur dar und leitet weiter.

- **Technologiebaum:** 43 Technologien in vier Bereichen (Grundlagen, Industrie, Medizin, Verkehr) von der Schrift bis zur Fusion. Jede Technologie hat ein historisches Jahr, Kosten in Forschungspunkten, Voraussetzungen und ein Mindestinstitut. Der Voraussetzungsgraph ist immer kreisfrei: Auch in der Sandbox lehnt das Spiel Voraussetzungen ab, die einen Kreis bilden würden.
- **Freischaltung:** Erforschen lässt sich nur, was alle Voraussetzungen erfüllt. Gesperrte Technologien zeigen, was noch fehlt.
- **Alternativgeschichte:** Sind die Voraussetzungen bekannt, darf auch vor dem historischen Jahr geforscht werden. Jedes Jahr Vorsprung kostet 0,5 % mehr, höchstens 300 %. In der Sandbox entfällt der Aufschlag, und Technologien lassen sich direkt gewähren.
- **Institute:** Werkstatt, Klosterschule, Universität, Akademie, Industrielabor und Forschungszentrum leisten unterschiedlich viele Punkte und kosten Unterhalt. Im Realismus brauchen Klosterschulen und Universitäten die Schrift, Akademien den Buchdruck, Industrielabore die Elektrizität und Forschungszentren den Computer. Jedes Institut ist ein Forschungsplatz mit einem Projekt. Budget und Bildung beschleunigen alle Institute.
- **Wissenstransfer:** Was das Ausland schon kennt, wird billiger und verbreitet sich mit der Zeit von selbst, schneller mit mehr Bildung und mehr Staaten, die es kennen. Ein ausländisches Patent halbiert die Verbreitung.
- **Patente:** Im Realismus gibt es Patente ab 1474; sie gelten 20 Jahre. Wer eine Technologie zuerst erfindet, erhält das Patent. Ein ausländisches Patent lässt sich mit einer Lizenz umgehen. Nutzt das Ausland eigene Patente, fließen Lizenzgebühren.
- **Ausland:** Drei Staaten (Nordreich, Westbund, Südliga) liegen dem historischen Pfad voraus oder hinterher und lernen jedes Jahr hinzu.
- **Bedienung:** Die Aktionen Industrie, Medizin, Verkehr und Grundlagen wählen den Bereich; „Forschung starten“ beginnt die früheste erforschbare Technologie des Bereichs auf dem kleinsten freien Institut, das sie erforschen kann. „Hierarchie / Struktur“ zeigt die Forschungsplätze und woran jeder arbeitet.
- **Spiel:** Das Beispielland startet im Spieljahr und simuliert je Spieljahr ein Jahr. Es wird mit dem Spielstand gespeichert und geladen.
- **Paketprüfung:** `-KodResearchCheck` prüft im gepackten Spiel den Zustand, fehlende Voraussetzungen, abgelehnte Kreise, eine Lizenz, frühe Erfindung im Jahr 476, keine Patente vor 1474, deterministischen Fortschritt, Speichern und Laden. `-KodResearchTab=0|1|2` und `-KodResearchField=0..3` öffnen das Panel für Screenshots.

**Grenzen:** Forschung gehört zu einem fiktiven Beispielland mit drei fiktiven Nachbarn, nicht zu den Staaten des Atlas. Die Jahre der Technologien folgen grob der Geschichte; Kosten, Leistungen und Verbreitung sind Spielmodelle, keine historischen Daten. Erforschte Technologien schalten in anderen Systemen (Industrie, Militär, Gesundheit) noch nichts frei.

## Verträge, Bündnisse und internationale Organisationen (F-28)

Das Panel **Verträge & Bündnisse** (Staatsaktion oder Befehlszentrale) zeigt Verträge, Bündnisse und Organisationen des Spiels. Die Regeln liegen im Rust-Crate `kod-treaty`; Unreal stellt nur dar und leitet weiter.

- **Verträge:** Ein Vertrag hat einen Titel, zwei bis zwölf Parteien, eine Laufzeit (0 = unbefristet) und bis zu acht Klauseln: Handel (Zollreduktion in Prozent), Bündnis, Nichtangriff, Rechte (Durchmarsch, Militärzugang, Handelsniederlassung), Mitgliedsbeitrag, gemeinsame Währung und Schlichtung. Eine Klausel kann kürzer laufen als der Vertrag.
- **Entwurf:** Das eigene Land legt Entwürfe an, ändert Vertragstitel, Laufzeit und Klauseln und lädt Parteien ein. Zu jedem Entwurf zeigt das Panel, ob die Partner voraussichtlich zustimmen.
- **Ratifikation:** „Vertrag vorschlagen“ fragt alle Parteien. Ausländische Parteien antworten sofort; sie wägen Meinung und Vertrauen gegenüber den anderen Parteien gegen die Last der Klauseln ab. Der Vertrag gilt erst, wenn alle Parteien ratifiziert haben; eine Ablehnung verwirft ihn. Ein Angebot, auf das niemand antwortet, verfällt nach zwei Jahren.
- **Laufzeit:** Abgelaufene Klauseln enden; ein Vertrag endet mit seiner Laufzeit oder wenn alle Klauseln abgelaufen sind. Ein Bündnis endet mit seiner Bündnisklausel.
- **Austritt:** Eine Partei kündigt mit einem Jahr Frist. Bleiben weniger als zwei Parteien, ist der Vertrag gekündigt.
- **Vertragsbruch:** Jeder Bruch wird dokumentiert. Ohne Schlichtung ist der Vertrag nichtig, die Partner verlieren Meinung und Vertrauen, alle anderen Staaten etwas Vertrauen in den Vertragsbrecher. Mit Schlichtungsklausel spricht ein Schiedsgericht Entschädigung zu; der Vertrag bleibt in Kraft und der Schaden für die Beziehungen ist kleiner. Verträge stärken das Vertrauen ihrer Parteien jedes Jahr.
- **Organisationen:** Ein Staat gründet eine Organisation mit Zweck, Jahresbeitrag und Mehrheit für die Aufnahme. Ein Beitritt ist ein Beitrittsvertrag, den der Bewerber und die verlangte Mehrheit der Mitglieder ratifizieren müssen; Anträge anderer Staaten warten auf die eigene Stimme. Mitglieder zahlen jedes Jahr den Beitrag, ein Austritt gilt sofort.
- **Epochenregeln (Realismus):** Schlichtungsklauseln ab 1794, gemeinsame Währungen und internationale Organisationen ab 1865 (Spielschwellen). Die Sandbox kennt keine Epochengrenzen.
- **Beispielwelt:** Das eigene Beispielland und vier Nachbarn (Nordreich, Westbund, Südliga, Ostmark) mit sechs Jahren Vorgeschichte: Handelsabkommen, Nichtangriffspakt, Bündnis des Südens mit abgelaufenem Durchmarschrecht, ein gebrochenes Fischereiabkommen, ein offenes Angebot des Westbunds, ein Entwurf mit der Ostmark und ab 1865 die Liga der Staaten und die Zollunion des Nordens. Sie startet im Spieljahr, simuliert je Spieljahr ein Jahr und wird mit dem Spielstand gespeichert und geladen.
- **Paketprüfung:** `-KodTreatyCheck` prüft im gepackten Spiel den Zustand, Vorschlag und Ratifikation, einen geschlichteten und einen ungeschlichteten Vertragsbruch, das Auslaufen, die Epochenregeln, Speichern und Laden. `-KodTreatyTab=0|1|2` und `-KodTreatyPicker=1|2` öffnen das Panel für Screenshots.

**Grenzen:** Verträge gehören zu einer fiktiven Beispielwelt, nicht zu den Staaten des Atlas; die Beziehungen sind eigene Werte, nicht die der Diplomatie (F-27). Klauseln wirken noch nicht auf Märkte, Militär oder Währungen, Bündnisse lösen keinen Kriegseintritt aus. Ausländische Staaten schlagen selbst keine Verträge vor und brechen keine von sich aus.
