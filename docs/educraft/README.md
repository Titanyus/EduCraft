# EduCraft – Projektdokumentation

Stand: 2026-12-12 · Initiale Spezifikation vor Implementierung.

EduCraft ist eine eigenständige, auf DeckCraft aufbauende Anwendung zur Erstellung von Unterrichtsmaterialien, Arbeitsblättern und Präsentationen mit integrierter Gebärdenunterstützung. Die vorhandene DeckCraft-Funktionalität bleibt grundsätzlich erhalten. Die Erweiterungen sollen den Arbeitsalltag von Lehrkräften erleichtern, insbesondere in der sonderpädagogischen Arbeit mit gehörlosen Kindern und Kindern mit kognitiven Beeinträchtigungen.

**Leitmotiv: So viel Automatik wie möglich, so viel manuelle Kontrolle wie nötig, so wenig Bedienaufwand wie möglich.**

## Einstieg für Entwicklung und KI-Agenten

1. [CONCEPT.md](CONCEPT.md) – Projektziele, Anforderungen und verbindliche Entscheidungen.
2. [UX.md](UX.md) – Bedienkonzept, Kontextwerkzeuge und funktionale Referenz des bisherigen Makros.
3. [ARCHITECTURE.md](ARCHITECTURE.md) – technische Ausgangslage, Integrationsvarianten und Codekarte.
4. [LIBRARY.md](LIBRARY.md) – Medienbestand, Wörterbuch, Zuordnungslogik und Bildqualität.
5. [ROADMAP.md](ROADMAP.md) – Entwicklungsphasen, Abnahmekriterien, Tests und offene Entscheidungen.

Vor Änderungen die bestehende [AGENTS.md](../../AGENTS.md), die relevante Codekarte und die zugehörigen Quelltexte prüfen. Die DeckCraft-Architekturregeln und Tests gelten weiter. Diese Dokumentation ergänzt sie, ersetzt sie aber nicht.

## Status und Geltung

- **Festgelegt:** vom Projektziel oder ausdrücklich besprochenen Anforderungen abgeleitet.
- **Vorschlag:** bevorzugte Umsetzung, durch Prototypen und Anwenderfeedback zu verifizieren.
- **Offen:** Entscheidung erst nach praktischem Test oder technischer Untersuchung.
- **Befund:** statische Quellcode- bzw. Bestandsanalyse, kein Nachweis eines erfolgreichen Builds oder Laufzeittests.

Die Dokumentation enthält keine privaten Bilddateien, Originalmakros, Namenlisten, Screenshots oder personenbezogenen Angaben. Die separate Medienbibliothek bleibt privat und ist nicht Bestandteil des öffentlichen EduCraft-Repositories. Keine Schul-, Schüler- oder Unterrichtsdaten in öffentliche Testdaten übernehmen.

Diese Spezifikation beschreibt den Entwicklungsstand vor dem ersten Build-Test. Die Funktionen sind nicht als bereits implementiert zu verstehen. Bei späteren Änderungen Entscheidungen, Codekarte, Tests und Status hier fortschreiben.

## KI als zusätzlicher Bedienweg (festgelegt, 2026-12-22)

EduCraft soll optional eine KI anbinden, die mit den tatsächlichen Anwendungswerkzeugen einschließlich Gebärdenfunktionen editierbare Arbeitsblätter erstellt. Siehe [AI.md](AI.md). Die manuelle Offline-Nutzung bleibt unabhängig davon möglich.
