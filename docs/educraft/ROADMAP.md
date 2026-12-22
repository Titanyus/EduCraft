# Entwicklungsplan, Abnahme und Teststrategie

Stand: 2026-12-12. Alle Implementierungsschritte offen, sofern nicht anders angegeben.

## Reihenfolge

| Phase | Aufgabe | Ergebnis/Abnahme |
|---|---|---|
| 0 | Unverändertes DeckCraft unter Windows bauen und starten | Reproduzierbarer Build, normale Texte/Bilder/Gruppen, Seitenformat, Druck/PDF, Präsentation, Auswahl und Kontextwerkzeuge praktisch erprobt |
| 1 | Lokalen Bibliotheksindex und Legacy-Import erstellen | Vollständiger Scan ohne Veränderung der Originale, Dubletten/Konflikte sichtbar, Suche und Vorschau |
| 2 | Gebärdenauflösung entwickeln | Gebärdenliste mit Grundformen und festen Ausdrücken, lokale Sprachanalyse für gebeugte Eingaben, reproduzierbare Kandidaten; Legacy-Regeln als Vergleich und für schulspezifische Ausnahmen |
| 3 | Gebärdentext-Prototyp und native Modellentscheidung | Text bleibt editierbar, variable Bildbreiten, mehrere Zeilen, Skalierung/Reflow getrennt, Undo, Speichern/Öffnen, Ausgabe |
| 4 | Schlanke UI integrieren | Gebärden hinzufügen, Bild anklicken und Alternative direkt übernehmen, objektbezogene Größen-/Abstandsregler; Gesten und Tastatur getestet |
| 5 | Reale Arbeitsblätter im Unterrichtsworkflow testen | Lehrkräfte bestätigen Nutzen, Bedienbarkeit und fachliche Korrektheit; Stabilität vor Umstieg |
| 6 | Bibliotheksbausteine und Vorlagen | Editierbare Aufgabenblöcke, Drag/Drop, Wiederverwendung und Medienremapping; dynamische Vorlagen später |
| Parallel | Einheitlichen Bildstil prototypisieren | Kleiner fachlich geprüfter Pilot; keine Voraussetzung für die erste Softwareversion |

Branding und native Dateiendung nach Baseline prüfen; nicht zu Beginn alle internen DeckCraft-Namen umbenennen. Gezielte Upstream-Synchronisation mit Regressionstests.

## Build und Qualität

Laut Cargo.toml des analysierten Stands: Rust 1.95+, Git-Abhängigkeiten mit gepinnten Revisionen, Windows ggf. Visual Studio C++ Build Tools, ggf. craft-fonts/craft-i18n gemäß Build-Skripten. Anleitung anhand der tatsächlichen Umgebung prüfen. Erste Befehle im lokalen Repo:

    rustup update stable
    cargo check -p deckcraft
    cargo run --release -p deckcraft
    cargo run --release -p deckcraft -- --sample --control 7990

Die Befehle wurden im Rahmen der bisherigen Analyse nicht ausgeführt. Lokaler Control-Port nur bei Bedarf aktivieren und nicht ungeschützt exponieren. Bestehende Checks gemäß AGENTS.md: cargo fmt --all --check, cargo clippy -p <crate> --all-targets -- -D warnings, cargo test -p <crate>, cargo xtask layers, cargo xtask wasm, bei Assets cargo xtask assets; cargo xtask ci für das gesamte Workspace. Automatisierte Befehls-/Headless-Tests über die vorhandene CLI/Session und später UI-Tests. Nicht ausgeführte Checks ausdrücklich benennen. Keine bestehende Prüfung entfernen, um Grün zu erzwingen.

## Testfälle und Abnahmekriterien

- Import: UTF-8/Legacy-Kodierung, Umlaute/ß, Kommentare, leere Zeilen, mehrere Schlüssel, fehlerhafte Regeln, Dubletten, Groß-/Kleinschreibung, Sonderordner, gleiche Namen mit unterschiedlichen Bildbytes; Index erneuern ohne Quelldateien zu verändern.
- Auflösung: „Peter kaufte 5 Äpfel.“ → Originalsatz unverändert, interne Ziele Initiale/P, kaufen, 5, Apfel. Satzzeichen, Flexion, Mehrdeutigkeiten, Namens-/Wortkollision, PMS-Lücken, fehlendes Bild, mehrere mögliche Bilder, Mehrwortgebärde, mehrere Bilder pro Wort. Expliziter Override bleibt erhalten.
- Layout: extrem schmale/breite Bilder, schmale Rahmen, viele Zeilen, explizite Umbrüche, Unicode und Formatwechsel, unterschiedliche Schriftgrößen, verschiedene Positionen, Abstände und Ausrichtungen, überbreite Einheit. Keine Kollision, keine künstlichen Leerzeichen, kein verzerrtes Bild. Automatische Umbrüche vs. proportionale Skalierung prüfen.
- Editieren: Wort einfügen/löschen/ändern, Absatzwechsel, Copy/Paste, Selektion, Cursorposition, Texteingabe und IME, manuelle Zuordnungen unveränderter Wörter, versehentliche Übertragung auf andere Wörter vermeiden. Ein Bildtausch = ein Undo/Redo-Schritt. Abbruch lässt Dokument unverändert.
- UI: Auswahl, Ziehen, Resize, Doppelklick, direkter Bildklick, Popup schließen, Tastatur/Fokus, Zoom/DPI, Overlay nicht in Präsentation oder Export. Automatik soll keine Serie modaler Dialoge erzeugen.
- Dokument: speichern/öffnen, Bilder ohne lokale Bibliothek sichtbar, Variantenwechsel nur bewusst, Kopieren/Duplizieren mit Medienreferenzen, Undo/Redo, Dateiversion, beschädigte Eingaben, Speichern ohne Datenverlust. Bestehende DeckCraft-Dateien weiter öffnen.
- Ausgabe: Arbeitsfläche, PDF, Druck und Präsentation geometrisch konsistent; A4 Hoch-/Querformat mit Praxisvorlagen prüfen. PDF-Textschicht und Bildqualität kontrollieren. PPTX-Sonderobjekte nicht still verlieren, aber keine Pflicht zur verlustfreien Konvertierung.
- Leistung: kompletter privater Bestand lokal indexierbar; Suche und Textänderungen ohne störende Wartezeiten; nur benötigte Medien laden/einbetten. Benchmarks erst an realen Daten festlegen.
- Regression: normale Text-/Bild-/Formobjekte, Tabellen, Gruppen, Animationen, Medien, Raster, Undo, Dokumentformat und Präsentationen nicht unbeabsichtigt verschlechtern.

Für öffentliche Tests kleine synthetische oder ausdrücklich freigegebene Bildfixtures (verschiedene Seitenverhältnisse) verwenden, keine komplette 1-GB-Bibliothek und keine personenbezogenen Daten. Private Integrationsdaten lokal halten. Zielmessung mit tatsächlichen Unterrichtsaufgaben: bisherige vs. neue Bearbeitungszeit, Zahl manueller Korrekturen, Zahl notwendiger Klicks, Lesbarkeit und Zuverlässigkeit. Noch keine gemessenen Zielwerte.

## Offene Entscheidungen

- Konkrete native Objektrepräsentation und Integration in Textlayout/Editing; Prototyp vor Festlegung.
- Genauer Umfang und Position des Kontext-Overlays nach laufendem DeckCraft-Test.
- Deutsche Lemmatisierung: lokale Lösung, Lizenz, Integration und Performance; Regeln als Baseline.
- Priorität von persönlichem vs. schulspezifischem Wörterbuch, Behandlung mehrdeutiger Zuordnungen und PMS-Fallback.
- Indexspeicher, stabile IDs, Migrations-/Formatstrategie, Bibliotheksinstallation.
- Rechte und fachliche Freigabe neuer Bildstile, optionaler Stilwechsel.
- Umgang mit WASM/Plattformen und Packaging; Windows zuerst praktisch prüfen.

## Zusammenarbeit mit KI/Codex

Vor jeder Aufgabe diese Doku, bestehende AGENTS.md und relevante Quellstellen lesen. Nur den benötigten Teil der Codebase plus Schnittstellen und Tests in den Kontext holen. Keine globale Refaktorierung ohne konkreten Nutzen. Kleine überprüfbare Arbeitspakete: Anforderung → gezielte Analyse → Implementierung → Build/Test → Praxistest → Commit → Doku aktualisieren. Offene Entscheidungen und tatsächlichen Prüfstatus dokumentieren. Keine Schätzung als bereits erreichte Implementierung darstellen.

## Ergänzung: KI-Anbindung (2026-12-22)

Bereits in Phasen 1–4 die programmatische Nutzbarkeit der neuen Funktionen und ihre Befehls-/Tool-Tests berücksichtigen. Nach stabiler Gebärden-Engine und nativer Dokumentbearbeitung einen KI-Prototyp für Arbeitsblätter entwickeln; Vorlagen und Aufgabenbausteine schrittweise anbinden. Abnahme: natürlichsprachlicher Auftrag erzeugt ein editierbares, speicherbares und druckbares Arbeitsblatt mit echten Gebärdentextobjekten; fehlende Zuordnungen sichtbar, manuelle Nachbearbeitung möglich, keine Pflicht zur KI-Nutzung. Anbieterwahl und genaue Reihenfolge der späteren Integration offen. Siehe [AI.md](AI.md).
