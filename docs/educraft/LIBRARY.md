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

Originaldateien und Ordner erhalten. Lokale Rekursion, sichere Pfadauflösung, Dateitypprüfung, optional Vorschaubilder und Metadaten-Cache. Unicode-Normalisierung und passende Groß-/Kleinschreibung für Suche, tatsächlichen Dateipfad unverändert referenzieren. Klammerzusätze und abschließende Variantennummern als mögliche Bedeutungs-/Variantenhinweise auswerten, nicht blind abschneiden. Mehrdeutigkeiten als Kandidaten führen. Keine automatische Löschung, Umbenennung oder Verschiebung von Dubletten.

Stabile semantische Gebärden-ID getrennt von Dateiname und Bildversion. Begriff, Grundform, Wortvarianten, Bedeutung, Kategorie, Schulsystem, alternative Gebärden, Bildstil/Version, Originaldatei, Prüfsumme, fachlicher Prüfstatus, Provenienz und Freigabe vorsehen. Bilddatei-ID und Gebärden-ID nicht gleichsetzen: Synonyme können dasselbe Bild verwenden, gleiche Wörter unterschiedliche Bedeutungen haben. Dokumente referenzieren zusätzlich eingebettete MediaIds. Index aktualisieren, ohne bestehende gespeicherte IDs zu destabilisieren. Lokaler Index z. B. SQLite oder geeignete einfache persistente Struktur; Wahl offen.

## 4. Auflösung und Prioritäten

Vorgeschlagene Reihenfolge, anhand realer Unterrichtsfälle zu prüfen:

1. Dokumentbezogene manuelle Festlegung bzw. ausdrückliches Auslassen.
2. Schulspezifische Regeln und ausdrücklich hinterlegte Standardzuordnungen; persönliche Präferenzen nur in definiertem Umfang übersteuerbar machen.
3. Exakte Suche, Grundformen, Varianten, Sonderregeln, Namen, Zahlen und Mehrwortausdrücke unter Berücksichtigung der Kontextsignale.
4. Relevante Alternativen anbieten, bei Unsicherheit sichtbar kennzeichnen statt falsche Sicherheit vortäuschen.
5. Fehlende Gebärde: Text erhalten, dezent markieren bzw. vorhandenes Platzhalterbild verwenden, manuelle Ergänzung ermöglichen.

Reihenfolge M vs. direkter Treffer bewusst festlegen; frühere VBA-Reihenfolge kann explizite M-Wünsche überschatten. Bei sprachlichen Mehrdeutigkeiten (z. B. Bank oder Band), trennbaren Verben, Komposita, Namen/Kollisionsfällen, Zahlen, Satzzeichen und mehreren Gebärden pro Wort Kandidaten und Kontext prüfen. Heuristiken nicht als unfehlbar behandeln. Automatische Lemmatisierung ist eine Suchhilfe; Originaltext niemals in Grundformen umschreiben. Keine automatische Übersetzung in DGS-Grammatik. Dauerhafte Wörterbuchänderungen erfordern eine bewusste Benutzerentscheidung, nicht jeden einzelnen Bildtausch.

## 5. Einheitliche Illustrationen als separates Projekt

Die bestehende Sammlung ist die fachliche Basis. Unterschiedliche Qualität und Stile sind kein Hindernis für den Softwarestart. Optional neue, einheitliche Varianten entwickeln: klare Figur, konsistente Strichstärken, Perspektiven, Proportionen, Bewegungspfeile, hoher Kontrast, geringe Ablenkung, möglichst druckfreundlich. Ob Schwarzweiß/Farbe pädagogisch sinnvoll ist, fachlich prüfen. Generative Bild-KI nur als kontrollierte Neuzeichnungshilfe; Handform, Fingerposition, Bewegung, Orientierung, Mimik und Körperhaltung dürfen nicht fachlich verfälscht werden. Keine automatische Massenfreigabe. Erst 20–30 repräsentative Fälle testen, fachlich prüfen und dann über Skalierung entscheiden.

Originale und neue Versionen parallel anbieten. Bibliotheks-/Stilwechsel soll über stabile IDs möglich sein, nicht über gleichlautende Dateinamen; bestehende Dokumente nicht ungefragt verändern. Rechte, Provenienz und Erlaubnis zur Bearbeitung bzw. Verbreitung vor Veröffentlichung klären.
