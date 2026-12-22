# KI-gestützte Arbeitsblatterstellung

Stand: 2026-12-22. Produktgrundsatz festgelegt; technische Umsetzung und Anbieterwahl offen.

## Ziel

Eine optional angebundene KI soll die tatsächlichen EduCraft-Werkzeuge bedienen und vollständige Arbeitsblätter erstellen können, einschließlich der nativen Gebärdenbild-Funktion. Kein bloßer Chat und keine statische Bildgenerierung als Ersatz für editierbare Dokumente.

**Jede wesentliche EduCraft-Funktion soll sowohl durch die Benutzeroberfläche als auch programmatisch durch eine KI bedienbar sein.**

Beispielauftrag: „Erstelle ein Arbeitsblatt im A4-Hochformat zum Thema Frühling mit fünf einfachen Sätzen samt Gebärdenbildern, einer Zuordnungsaufgabe und drei Fragen zum Text.“

## Architekturprinzipien

- Gemeinsame Engine, Befehle, Datenmodelle, Gebärdenzuordnung und Layout für UI und KI.
- Bestehende Command-Registry und MCP-Schnittstelle als Integrationsbasis untersuchen; keine Behauptung, dass neue Tools bereits existieren.
- Strukturierte, validierte Werkzeuge für Dokument-/Seitenerstellung, Text, Formen, Bilder, Gebärdentext, Bibliothekssuche, Bildalternativen, Layout, Aufgabenbausteine, Vorlagen und Ausgabe. Lesende Werkzeuge für Dokumentzustand, Objektgeometrie, verfügbare Ressourcen und Layoutdiagnosen vorsehen.
- KI formuliert Inhalte und plant Werkzeugaufrufe; die deterministische Engine übernimmt Zuordnung, Bildgrößen, Umbrüche und Rendering. Schulspezifische Regeln und manuelle Overrides respektieren.
- Ergebnis besteht aus normalen, nativ editierbaren EduCraft-Objekten. Kein Zwang zur PowerPoint-Kompatibilität.
- Modell-/Anbieterunabhängigkeit anstreben; lokale oder externe Modelle evaluieren. Normale manuelle Offline-Nutzung ohne Konto oder KI weiterhin möglich.

## Sicherheit und Qualität (Umsetzungsvorschläge)

- KI-Zugriff auf ausdrücklich freigegebene Werkzeuge und Ressourcen begrenzen; keine beliebige Codeausführung oder unkontrollierten Dateizugriffe.
- Private Bildbibliothek lokal durchsuchen; personenbezogene Daten und private Bilder nicht ungefragt an externe Anbieter übertragen.
- Werkzeugaufrufe validieren, Fehler und fehlende Gebärden sichtbar machen. Vorschau und Korrektur durch Lehrkräfte, nachvollziehbare Änderungen und Undo/Redo; keine ungefragte Veröffentlichung oder Überschreibung.
- Fachliche Eignung, Lesbarkeit und Layout anhand echter Unterrichtsaufgaben prüfen. KI-Ausgaben sind Entwürfe, keine automatisch fachlich freigegebenen Materialien.

## Entwicklungsreihenfolge

Programmierbare Befehle und Tests bereits bei Entwicklung der Kernfunktionen berücksichtigen. KI-Anbindung erst auf stabiler Engine aufbauen; zunächst einen kleinen End-to-End-Prototyp mit Gebärdentext und A4-Arbeitsblatt, anschließend komplexere Aufgaben und Vorlagen. Modell, Anbieter, Berechtigungsdialoge und konkrete Tool-Schemas bleiben offen.
