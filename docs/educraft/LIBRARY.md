# Gebärdenbibliothek und Wortzuordnung

Stand: 2026-12-12. Die Originaldaten liegen in einem getrennten privaten Medienrepository. Diese öffentliche Dokumentation beschreibt die Schnittstellen und aggregierte technische Befunde, nicht die privaten Daten selbst.

## 1. Ausgangsbestand (statische Bestandsaufnahme)

Organisch gewachsene lokale Ordnerstruktur mit JPG, PNG und GIF. Der untersuchte Snapshot enthielt 5.011 Bilddateien (ca. 1,02 GB), darunter 4.966 JPG, 41 PNG und 4 GIF. Hauptordner 3.561 Bilder, Werkstatt 1.378, Fingeralphabet 31, PMS 24, Werken 15, Zahlen 2. 71 Gruppen identischer Git-Blobs mit 77 zusätzlichen Kopien; 383 Gruppen mehrfach vorkommender normalisierter Bildstämme; 350 Gruppen mit unterschiedlichen Bildbytes außerhalb PMS/Fingeralphabet (JPG/PNG). Identische Bytes sind nicht gleichbedeutend mit identischen sprachlichen Bedeutungen, unterschiedliche Bytes nicht zwingend mit unterschiedlichen Gebärden.

997 Konfigurations-Regelzeilen einschließlich Dubletten: G 88 Zeilen/282 Schlüssel, E 23, M 120 Zeilen/124 Schlüssel, N 766 Zeilen/761 unterschiedliche Namen. Alle 120 M-Ziele hatten bei einem case-insensitiven exakten Stammvergleich einen JPG/PNG-Treffer außerhalb der Sonderordner. 49 M-Schlüssel besitzen zugleich einen direkten Bildstamm (potenzieller Vorrangkonflikt im Makro). 16 G-Ziele und 2 E-Ziele ohne exakten Treffer im jeweiligen untersuchten Abgleich. Diese Befunde sind Hinweise für Tests, kein Beweis tatsächlich fehlender Gebärden: weitere Regeln, Ordner, Bedeutungen und visuelle Prüfung sind zu berücksichtigen. Vier Initialen-Ziele fehlten beim PMS-Abgleich, Fingeralphabet deckte die Namensziele ab. Keine fachliche oder visuelle Einzelbildprüfung erfolgt.

## 2. Import der vorhandenen Konfiguration

Textformat: UTF-8 im Repository, ältere Windows-Kodierung beim Import erkennen oder auswählbar machen; Legacy-Kompatibilität ausdrücklich prüfen. Leerzeilen und Kommentare (#) tolerieren, Umlaute erhalten, Zeilen mit mehreren durch Komma getrennten Schlüsseln korrekt auflösen. Rechts vom ersten Trennzeichen | steht das Ziel. Ungültige Zeilen, Konflikte und Dubletten diagnostizieren, ohne still Daten zu verlieren.

| Typ | Bedeutung | Synthetisches Beispiel |
|---|---|---|
| G | Flexionsvarianten → Grundform | G:kaufte,kauft,gekauft\|kaufen |
| E | Plural/Sonderform → Zielwort | E:äpfel\|apfel |
| M | Suchwort → konkreter Bildstamm | M:begriff\|Begriff (Bedeutung)1 |
| N | Name → Initiale im gewählten PMS-/Fingeralphabet-Modus | N:beispielname\|b |

Beispiele dienen der Formaterklärung, nicht als vollständiger oder fachlich geprüfter Wörterbuchbestand.

Das frühere Makro sucht Namen zunächst über N und den Modus, einzelne Zeichen im Modusordner, danach exakte Bilder, dann Grundform/Mapping und Einzahl-Heuristiken, schließlich ein Platzhalterbild. PMS und Fingeralphabet sind Sonderordner und aus normaler Wortsuche auszunehmen. Historische Heuristiken sind Vergleichsgrundlage, nicht zwingend die endgültige Priorität. Tatsächliche Zuordnungen gegen den Originalbestand lokal reproduzieren und Abweichungen bewusst entscheiden. Initialen statt vollständigem Buchstabieren sind eine etablierte schulspezifische Konvention; weitere Modi optional, kein ungefragter Wechsel.

## 3. Index und Datenmodell (Vorschlag)

Die Desktop-App kann einen lokalen Bildordner rekursiv durchsuchen. Als Ordner eignet sich etwa der lokale Checkout der vorhandenen Gebärdenbibliothek. Die Suche verwendet die Dateinamen von JPG-, PNG-, GIF-, WebP-, BMP- und TIFF-Dateien. Unterstriche gelten als Leerzeichen, Umlaute werden auch in Mac-Schreibweise und als ae/oe/ue/ss erkannt. Nummern (`Apfel2`, `01_Apfel`), Klammerzusätze und Anhänge nach ` - ` oder einem Komma kennzeichnen Varianten desselben Worts: Das Bild mit dem genauen Namen geht vor, sonst das erste in Zählreihenfolge. Passen mehrere verschiedene Bilder, wird das erste eingesetzt und das Wort mit einem Fragezeichen markiert; gleiche Dateien in mehreren Ordnern gelten als ein Bild. Gibt es im gewählten Ordner eine Datei `gebaerden_config.txt`, ergänzen deren G-, E- und M-Regeln die direkten Treffer, und N-Regeln setzen für Namen die Initiale aus dem Ordner PMS oder Fingeralphabet ein (Auswahl in den Einstellungen). Die beiden Ordner sind sonst von der Wortsuche ausgenommen. Beschädigte Dateien und Dateien über 16 MB werden übersprungen. Nur verwendete Bilder werden in die Präsentation eingebettet.

Originaldateien und Ordner erhalten. Lokale Rekursion, sichere Pfadauflösung, Dateitypprüfung, optional Vorschaubilder und Metadaten-Cache. Unicode-Normalisierung und passende Groß-/Kleinschreibung für Suche, tatsächlichen Dateipfad unverändert referenzieren. Klammerzusätze und abschließende Variantennummern als mögliche Bedeutungs-/Variantenhinweise auswerten, nicht blind abschneiden. Mehrdeutigkeiten als Kandidaten führen. Keine automatische Löschung, Umbenennung oder Verschiebung von Dubletten.

Stabile semantische Gebärden-ID getrennt von Dateiname und Bildversion. Begriff, Grundform, Wortvarianten, Bedeutung, Kategorie, Schulsystem, alternative Gebärden, Bildstil/Version, Originaldatei, Prüfsumme, fachlicher Prüfstatus, Provenienz und Freigabe vorsehen. Bilddatei-ID und Gebärden-ID nicht gleichsetzen: Synonyme können dasselbe Bild verwenden, gleiche Wörter unterschiedliche Bedeutungen haben. Dokumente referenzieren zusätzlich eingebettete MediaIds. Index aktualisieren, ohne bestehende gespeicherte IDs zu destabilisieren. Lokaler Index z. B. SQLite oder geeignete einfache persistente Struktur; Wahl offen.

## 4. Auflösung und Prioritäten

### Ziel für die Gebärdenliste

Pro Gebärde werden die ID, das Bild und der zugehörige Begriff als Grundform oder fester Ausdruck gepflegt. Bei mehreren Bedeutungen kann derselbe Begriff auf mehrere Gebärden verweisen. Gebeugte Formen sollen sich aus der lokalen Sprachanalyse ergeben, damit die Gebärdenliste ohne ein zusätzlich gepflegtes Flexionswörterbuch auskommt.

Die Suche prüft zuerst feste Ausdrücke und direkte Treffer in der Liste. Für übrige Wörter ermittelt sie mögliche deutsche Grundformen und sucht diese in derselben Liste. So kann etwa `kaufte` zur Gebärde für `kaufen` und `Äpfel` zur Gebärde für `Apfel` führen. Der Originaltext bleibt erhalten. Bei mehreren passenden Bildern bietet EduCraft Alternativen an. Bei unbekannten Wörtern oder fehlendem Bild bleibt die Zuordnung offen. Die vorhandenen Legacy-Regeln dienen als Vergleich und können bei Bedarf schulspezifische Sonderfälle abdecken.

### Erster ausführbarer Stand

Der Engine-Befehl `signs.resolve` nimmt Text und die Zuordnungen aus einer Gebärdenliste entgegen. Der Parameter `dictionary` bildet die Begriffe auf Gebärden-IDs ab. Ein synthetisches Beispiel für die CLI:

```sh
deckcraft-cli run --print --cmd 'signs.resolve={"text":"Guten Morgen! Äpfel.","dictionary":{"guten Morgen":["gruss"],"äpfel":["apfel"]}}'
```

Die Antwort enthält den Originaltext und die Zuordnungen in Lesereihenfolge. `start` und `end` begrenzen den Textbereich als UTF-8-Bytepositionen, wobei `end` exklusiv ist. Der längste passende Ausdruck gewinnt. Die Suche vergleicht kleingeschriebene Wörter und verbindet sie nur über Leerraum. `matched` kennzeichnet einen eindeutigen Kandidaten, `ambiguous` mehrere Kandidaten und `missing` einen fehlenden Eintrag.

Der Befehl liefert Zuordnungen zur Vorschau. Dieselbe Suche verwendet EduCraft bei der Umwandlung und der Direkteingabe.

### Geplanter Ausbau

Vorgeschlagene Reihenfolge, anhand realer Unterrichtsfälle zu prüfen:

1. Dokumentbezogene manuelle Festlegung bzw. ausdrückliches Auslassen.
2. Schulspezifische Regeln und ausdrücklich hinterlegte Standardzuordnungen; persönliche Präferenzen nur in definiertem Umfang übersteuerbar machen.
3. Exakte Suche, Grundformen, Varianten, Sonderregeln, Namen, Zahlen und Mehrwortausdrücke unter Berücksichtigung der Kontextsignale.
4. Relevante Alternativen anbieten, bei Unsicherheit sichtbar kennzeichnen statt falsche Sicherheit vortäuschen.
5. Fehlende Gebärde: Text erhalten, dezent markieren bzw. vorhandenes Platzhalterbild verwenden, manuelle Ergänzung ermöglichen.

Reihenfolge M vs. direkter Treffer bewusst festlegen; frühere VBA-Reihenfolge kann explizite M-Wünsche überschatten. Bei sprachlichen Mehrdeutigkeiten (z. B. Bank oder Band), trennbaren Verben, Komposita, Namen/Kollisionsfällen, Zahlen, Satzzeichen und mehreren Gebärden pro Wort Kandidaten und Kontext prüfen. Heuristiken nicht als unfehlbar behandeln. Automatische Lemmatisierung ist eine Suchhilfe; Originaltext niemals in Grundformen umschreiben. Keine automatische Übersetzung in DGS-Grammatik. Dauerhafte Wörterbuchänderungen erfordern eine bewusste Benutzerentscheidung, nicht jeden einzelnen Bildtausch.

### Deutsche Flexionsformen

EduCraft findet zu gebeugten Wörtern die Grundform ohne Zusatzprogramm. Einfache Regeln decken häufige Endungen und Umlaute ab, etwa bei „kaufte“ und „Häuser“. Für Formen, die diese Regeln verfehlen oder verwechseln, liegt eine Liste bei, zum Beispiel „ging“ → „gehen“, „ist“ → „sein“ oder „größte“ → „groß“. Sie steht in `crates/engine/data/german-forms.txt` und stammt aus den Flexionstabellen des deutschen Wiktionary (CC BY-SA 4.0). `crates/engine/data/make_german_forms.py` beschreibt, wie sie neu erzeugt wird.

Gelesen wird Wort für Wort. Bei getrennten Verben wie „fängt … an“ findet die Suche daher nur „fangen“. Kommen mehrere Grundformen infrage, etwa „waren“ zu „sein“ und „Ware“, bleiben alle passenden Kandidaten erhalten. Unbekannte Fachwörter und Eigennamen laufen nur über die Regeln; hier helfen Einträge in `gebaerden_config.txt`.

Bilder am besten nach der Grundform benennen: `Blume.png` erscheint auch bei „Blumen“, `Blumen.png` aber nicht bei „Blume“.

### Eigene Zuordnungen

Fehlt zu einem Wort ein Bild oder passt das gefundene nicht, legt die Pinnadel in der Gebärdenauswahl eine Ausnahme an: „freuen“ zeigt dann immer `Freude.jpg`. Lässt sich die Grundform sicher bestimmen, gilt die Ausnahme für sie und damit für alle gebeugten Formen, sonst für das Wort, wie es im Text steht.

Die Ausnahmen stehen in `gebaerden_ausnahmen.txt` im Gebärdenordner, eine je Zeile als `Wort|Bild`, der Bildpfad relativ zum Ordner. Wer den Ordner bekommt, hat auch die Ausnahmen. Sie gehen allen anderen Treffern vor, auch den Regeln aus `gebaerden_config.txt`, die EduCraft nicht verändert. Zieht ein Bild in einen Unterordner um, findet EduCraft es über den Dateinamen.

Die CLI verwendet `signtext.exceptions`, `signtext.setException` und `signtext.removeException`.

### Ordnerprüfung

**Ordner prüfen** in den Einstellungen unter **Verzeichnisse → Gebärden** (`signtext.checkLibrary`) nennt die Bilder, die kein Text zeigen kann: beschädigte oder zu große Dateien, Dateinamen ohne Wort und längere Namen in den Buchstabenordnern `PMS` und `Fingeralphabet`.

## 5. Einheitliche Illustrationen als separates Projekt

Die bestehende Sammlung ist die fachliche Basis. Unterschiedliche Qualität und Stile sind kein Hindernis für den Softwarestart. Optional neue, einheitliche Varianten entwickeln: klare Figur, konsistente Strichstärken, Perspektiven, Proportionen, Bewegungspfeile, hoher Kontrast, geringe Ablenkung, möglichst druckfreundlich. Ob Schwarzweiß/Farbe pädagogisch sinnvoll ist, fachlich prüfen. Generative Bild-KI nur als kontrollierte Neuzeichnungshilfe; Handform, Fingerposition, Bewegung, Orientierung, Mimik und Körperhaltung dürfen nicht fachlich verfälscht werden. Keine automatische Massenfreigabe. Erst 20–30 repräsentative Fälle testen, fachlich prüfen und dann über Skalierung entscheiden.

Originale und neue Versionen parallel anbieten. Bibliotheks-/Stilwechsel soll über stabile IDs möglich sein, nicht über gleichlautende Dateinamen; bestehende Dokumente nicht ungefragt verändern. Rechte, Provenienz und Erlaubnis zur Bearbeitung bzw. Verbreitung vor Veröffentlichung klären.
