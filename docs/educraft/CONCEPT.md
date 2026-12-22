# Konzept und Projektentscheidungen

Stand: 2026-12-12. Siehe [Übersicht](README.md).

## 1. Zweck und Zielgruppe (festgelegt)

EduCraft soll die Erstellung von Arbeitsblättern, Unterrichtsmaterialien und Präsentationen erleichtern. Die erste Zielgruppe sind Lehrkräfte in einer Schule für gehörlose Kinder und Kinder mit kognitiven Beeinträchtigungen. Die dort genutzten Gebärden sind an DGS angelehnt und folgen schulspezifischen pädagogischen Konventionen. EduCraft ist ausdrücklich **kein DGS-Übersetzer**; es unterstützt die geschriebene deutsche Sprache durch zugeordnete Bilder. Der Originaltext bleibt sprachlich und typografisch unverfälscht. Weitere Schulen und Bibliotheken können später unterstützt werden.

Der bisherige Arbeitsablauf verwendet PowerPoint mit einem VBA-Modul, das Wörter erkennt, Bilder sucht und oberhalb der Wörter platziert. Es musste künstliche Leerzeichen, getrennte Objekte und manuelle Korrekturen nutzen. Dieses Modul ist die funktionale Referenz, kein Architektur- oder Bedienideal. Ziel ist eine messbare Arbeitserleichterung und nicht die bloße Reproduktion seiner Workarounds.

## 2. Verbindliche Produktentscheidungen

- DeckCraft als vollständige Grundlage behalten: normale Texte, Formen, Bilder, Raster, Hilfslinien, Seitenformate, Präsentationen, vorhandene Werkzeuge und bestehende Bedienkonventionen nicht unnötig entfernen.
- Eigenständige Anwendung statt PowerPoint-Add-in. Für komfortable Bearbeitung von Gebärdenmaterial ist EduCraft der maßgebliche Editor.
- Keine PowerPoint-Exportkompatibilität als Entwicklungsziel für Gebärdenobjekte. Bestehende PPT/PPTX-Funktionen möglichst erhalten, aber keine Kompromisse im eigenen Datenmodell oder Layout allein für PowerPoint. Ein Export ohne native Gebärdenobjekte bzw. mit vereinfachter Darstellung ist später optional; Einschränkungen transparent anzeigen, nichts stillschweigend verlieren.
- Native, dynamische Gebärdentextobjekte mit einem zentralen, editierbaren Text- und Zuordnungsmodell; keine losen Bilder und durch Leerzeichen manipulierten Texte als primäre Datenhaltung. Die genaue interne Repräsentation (neue ShapeKind-Variante oder spezialisierter Text) ist noch offen.
- Lokale Nutzung ohne verpflichtenden Cloud-Dienst, Konto oder generative KI. Die getrennte Bildbibliothek ist lokal konfigurierbar; nur benutzte Bilder gehören ins Dokument.
- Die schulspezifisch etablierten Zuordnungen und manuellen Korrekturen haben Vorrang vor einer allgemeinen Sprachanalyse. Keine stillen fachlichen Änderungen.
- Originalbilder und ursprüngliche Zuordnungsdaten unverändert archivieren. Neue Bildstile als zusätzliche, überprüfte Varianten.
- Schlanke Bedienung: Automatik übernimmt Suche, Zuordnung, Größen und Umbrüche. Häufige objektbezogene Aktionen direkt am Objekt, globale Funktionen im Menüband. Konkrete UI erst am laufenden DeckCraft erproben.
- Lehrkräfte als fachliche und praktische Prüfinstanz; iterativ nach tatsächlicher Zeitersparnis und Verständlichkeit optimieren.

## 3. Kernanforderungen

### Gebärdentext

Normalen Text in Gebärdentext umwandeln oder direkt erstellen; lesbaren Text unabhängig von den zugeordneten Bildern bearbeiten. Bilder pro Wort oder Wortgruppe automatisch zuordnen und gemeinsam mit dem Text anordnen. Mehrwortausdrücke dürfen eine Gebärde erhalten; ein Wort darf mehrere Bilder erhalten. Einzelne Zuordnungen bewusst auslassen, ersetzen, zurücksetzen oder festschreiben.

Textänderungen aktualisieren betroffene Zuordnungen, nicht das gesamte Dokument blind. Unveränderte manuelle Entscheidungen bleiben erhalten. Bei geänderten oder aufgelösten Wortgruppen muss die Engine die betroffene Zuordnung gezielt neu bewerten; keine versehentliche Übernahme auf ein anderes Wort. Satzzeichen bleiben sichtbar und beeinflussen nicht unnötig die Bildsuche.

Automatische Breitenberechnung aus tatsächlicher Text- und Bildbreite, Bildproportionen, Innenabständen und Rahmenbreite. Wort-Bild-Einheiten bleiben beim normalen Zeilenumbruch zusammen. Mehrzeilige Texte, explizite Absatzumbrüche, Ausrichtung, unterschiedliche Bildbreiten und skalierbare Schrift unterstützen. Horizontale Rahmenänderung = Umbruch neu berechnen; proportionale Skalierung = Gesamterscheinung skalieren. Beide Bedienungen unterscheiden. Bildgröße, Wortabstand, Bild-Text-Abstand und Zeilenabstand relativ zur Schriftgröße einstellbar. Gebärden oben/unten, sichtbar/ausgeblendet, optionaler mitwachsender Rahmen. Keine künstlichen Leerzeichen zur Layoutsteuerung.

### Bibliothek und Wiederverwendung

Suche mit Bildvorschau, Synonymen, Grundformen, Bedeutungsvarianten, Kategorien und lokalen Ergänzungen. Bestehende Ordner und Dateinamen importieren, ohne sie zu reorganisieren. Einzelbilder und wiederverwendbare editierbare Objektgruppen als Bibliothekselemente. Vorlagen für Aufgabenblöcke, Wort-/Bildkarten und Arbeitsblätter; dynamische Vorlagen und Serienerzeugung sind spätere Ideen. Austausch freigegebener Bausteine zwischen Lehrkräften vorsehen.

### Ausgabe

Natives Dokumentformat (Arbeitsname .educraft; Formatkennung, Migration und Endung technisch noch festzulegen), Druck, PDF und Präsentation sind zentral. Vorhandene Bildexporte nach Möglichkeit mitnutzen. Dieselbe Layoutgeometrie muss auf Arbeitsfläche, Druck/PDF und in Präsentationen gelten. Eingebettete Bilder sorgen für darstellbare Dokumente auch ohne installierte Bibliothek; neue Zuordnungen benötigen eine Bibliothek. Kein unbeabsichtigtes externes Nachladen oder Überschreiben bereits gespeicherter Zuordnungen.

## 4. Nicht-Ziele

Keine Neuentwicklung eines allgemeinen Layoutprogramms, kein kommerzielles Produkt als Voraussetzung, keine vollautomatische DGS-Übersetzung, keine Pflicht zur Neuerstellung aller Bilddateien vor dem ersten Nutzwert, keine erzwungene PowerPoint-Rückkonvertierung. Keine öffentliche Veröffentlichung privater Bibliotheksinhalte ohne gesonderte Freigabe.

## 5. KI-gestützte Arbeitsblatterstellung (festgelegt, 2026-12-22)

Eine optionale KI-Anbindung soll vollständige, nativ editierbare Arbeitsblätter aus natürlichsprachlichen Aufträgen erstellen können. Die KI verwendet dieselben Werkzeuge, Gebärdenzuordnungen und Layoutregeln wie die Lehrkraft. Diese programmatische Bedienbarkeit ist von Anfang an als Architekturziel zu berücksichtigen; die konkrete KI-Integration kann später erfolgen. Siehe [AI.md](AI.md).
