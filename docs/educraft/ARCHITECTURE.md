# Architektur und Codekarte

Stand: 2026-12-12 · statische Analyse des Ausgangsstands im Repository, Baumreferenz 720c81d951b5e74f4c3d547334a27fc89d952405. Kein Build, Laufzeittest oder fertiges Gebärdenmodul nachgewiesen.

## 1. Technische Basis

DeckCraft ist ein modularer Rust-Workspace (Edition 2024, laut Cargo.toml Rust 1.95), mit egui/eframe, Vello CPU, HarfRust, eigenem Textlayout und gemeinsamem Craft-Ökosystem. Das Projekt bezeichnet sich im README noch als Alpha. Die Upstream-Architekturdokumentation nennt ca. 202.000 Rust-Zeilen und 320 registrierte Befehle; diese Angaben sind nicht neu ausgezählt. Bei der statischen Bestandsaufnahme wurden 523 Rust-Dateien (ca. 8,1 MB) gefunden. Größenordnungen sind keine Aufwandsschätzungen.

Die Schichtung wird durch cargo xtask layers geprüft. Unterhalb L6 keine egui/eframe/winit/rfd-Abhängigkeit. Neue Komponenten an passende Ebenen anbinden, keine zyklischen Abhängigkeiten. Siehe [Architektur](../architecture.md), [AGENTS.md](../../AGENTS.md) und [Cargo.toml](../../Cargo.toml).

| Ebene | Bestehende Crates | Rolle |
|---|---|---|
| L0 | geom, color | Geometrie, Transformationen, Farben |
| L1 | model, fonts | Datenmodell, Schriftverwaltung |
| L2 | text, anim, format, media | Textlayout, Animation, Dateiformat, Medien |
| L3 | render, pptx, ppt | Raster-Rendering, Austauschformate |
| L4 | pdf | PDF-Ausgabe |
| L5 | engine | Session, Befehle, Auswahl, History, Tools |
| L6 | ui-egui, mcp | Oberfläche und Automatisierung |
| Apps | deckcraft, deckcraft-cli, deckcraft-web | Desktop, CLI, Web/WASM |

## 2. Codekarte für gezielte KI-gestützte Arbeit

| Bereich | Datei/Pfad | Relevanter Befund |
|---|---|---|
| Objekte | [model/src/lib.rs](../../crates/model/src/lib.rs) | ShapeKind, Shape, ShapeId, Presentation, MediaId, tags, diagram; Gruppen und SmartArt als Beispiele für zusammengesetzte Objekte |
| Textmodell | [model/src/text.rs](../../crates/model/src/text.rs) | TextBody, Paragraph, Run, BodyProps, ParaProps, RunProps |
| Textlayout | [text/src/lib.rs](../../crates/text/src/lib.rs), [layout.rs](../../crates/text/src/layout.rs), [breaking.rs](../../crates/text/src/breaking.rs) | TextLayout, GlyphRuns, LineInfo, Caret-Geometrie, Zeilenumbruch, Autofit |
| Texteditieren | [engine/src/cmd/text/layout.rs](../../crates/engine/src/cmd/text/layout.rs), [editing.rs](../../crates/engine/src/cmd/text/editing.rs), [caret.rs](../../crates/engine/src/cmd/text/caret.rs) | text_frame, layout_for, TextSel, Editier- und Cursorlogik |
| Rendering | [render/src/text_draw.rs](../../crates/render/src/text_draw.rs), [slide.rs](../../crates/render/src/slide.rs), [placed.rs](../../crates/render/src/placed.rs), [renderer.rs](../../crates/render/src/renderer.rs) | Zeichnen von Text und Bildern, Transformationen, Folien-/Objektausgabe |
| Medien | [engine/src/cmd/insert/picture.rs](../../crates/engine/src/cmd/insert/picture.rs), [model/src/lib.rs](../../crates/model/src/lib.rs), [engine/src/media_refs.rs](../../crates/engine/src/media_refs.rs) | Einfügen, Presentation::add_media dedupliziert identische Bytes, Medienreferenzen für Kopie/Wiederverwendung |
| Undo/Redo | [engine/src/lib.rs](../../crates/engine/src/lib.rs), [cmd.rs](../../crates/engine/src/cmd.rs) | Session::execute, Session::edit, CommandSpec, History, Arc-Snapshots, Rollback bei fehlgeschlagenem äußeren Befehl |
| Objektverwaltung | [engine/src/cmd/arrange.rs](../../crates/engine/src/cmd/arrange.rs), [tools](../../crates/engine/src/tools) | Gruppen, Transformationslogik, Hit-Tests und Pointer-Interaktionen |
| Speicherung | [format/src/lib.rs](../../crates/format/src/lib.rs) | .deckcraft als ZIP + presentation.json + eingebettete Medien; Lesevalidierung |
| Ausgabe | [pdf/src/lib.rs](../../crates/pdf/src/lib.rs), [pptx/src/convert.rs](../../crates/pptx/src/convert.rs) | PDF mit gerenderter Folie und Textschicht; PPTX-Konvertierung kennt vorhandene ShapeKinds und Tags |
| UI | [ui-egui/src/ribbon.rs](../../crates/ui-egui/src/ribbon.rs), [canvas.rs](../../crates/ui-egui/src/canvas.rs), [canvas/context_menu.rs](../../crates/ui-egui/src/canvas/context_menu.rs), [canvas/handles.rs](../../crates/ui-egui/src/canvas/handles.rs), [canvas/tool.rs](../../crates/ui-egui/src/canvas/tool.rs) | Kontext-Registerkarten, Kontextmenüs, Overlay-Painting, Auswahlgriffe, Pointer-Tools; kein fertiges Gebärden-Overlay nachgewiesen |
| Seiten/Bausteine | [engine/src/cmd/design/slide_setup.rs](../../crates/engine/src/cmd/design/slide_setup.rs), [cmd/reuse.rs](../../crates/engine/src/cmd/reuse.rs), [templates.rs](../../crates/engine/src/templates.rs) | Benutzerdefinierte Seitenformate, Wiederverwendung und Medienremapping, Vorlagen als Ausgangspunkte |

Die Karte ist keine vollständige Abhängigkeitsanalyse. Vor einem Eingriff Aufrufstellen und Tests im aktuellen Stand suchen; Dateinamen und Symbole können sich durch Upstream-Updates ändern.

## 3. Eigene Module (Vorschlag)

- sign-library: Index, Import, stabile Gebärden-IDs, Varianten, Metadaten, Suchvorschläge, lokaler Medienzugriff.
- sign-language: Tokenisierung, Grundformen, schulspezifische Regeln, Namen, Kandidaten und Ranking; Schnittstelle unabhängig von konkretem Sprachmodell.
- sign-layout: reine geometrische Berechnung für Wort-/Phrasenblöcke, Umbruch und Positionierung.
- Integration im model/text/render/engine/ui-egui; an vorhandenen Schichten ausrichten. Namen und tatsächliche Crate-Grenzen nach Prototyp und Layer-Check festlegen. Keine zusätzliche GUI- oder Python-Pflichtabhängigkeit im Kern.

Der erste Befehl sucht deterministisch in der übergebenen Gebärdenliste. Für gebeugte Eingaben soll eine lokale Lemmatisierung die Suche nach der Grundform ergänzen. Legacy-Regeln dienen als Vergleich und für schulspezifische Ausnahmen. Der DWDSmor-Versuch ist in [LIBRARY.md](LIBRARY.md#kandidat-für-deutsche-flexionsformen) beschrieben. Vor einer Integration Offline-Nutzung, Lizenz, Installation, Laufzeit und WASM-Verfügbarkeit prüfen.

## 4. Native Gebärdentextobjekte

Das native Dokument speichert den Text und seine strukturierten Bildzuordnungen gemeinsam. Die sichtbaren Wort- und Bildpositionen werden beim Zeichnen berechnet.

Der erste native Stand speichert `SignText` als optionalen Bestandteil einer Form. Ein- und mehrzeiliger Text verwenden dasselbe Objekt. Gespeichert werden der Originaltext mit manuellen Umbrüchen, Wort- und Phrasenbereiche mit Gebärden-IDs und eingebetteten Bildern, die Umbruchbreite und die Rahmenoption. Editor und Export verwenden dieselbe Layoutberechnung. Ändert sich die Umbruchbreite, bleiben die Zuordnungen am Text verankert. Die Griffe des bestehenden Formeneditors skalieren das Objekt, während die Umbruchbreite im Gebärdentextdialog geändert wird. Individuelle Zeichenformatierung ist eine spätere Erweiterung.

Bestehende Shape::tags und SmartArt-Gruppen zeigen mögliche Metadaten-/Regenerationsmuster, sind aber kein Nachweis, dass sie für langfristige Textbearbeitung ausreichen. Neue ShapeKinds haben Auswirkungen auf exhaustive matches, Renderer, Editieren, Selektion, Hit-Tests, Serialisierung, Medienreferenzen, Copy/Paste und bestehende Exportpfade. Kein Umbau normaler Textlayoutpfade ohne konkreten Bedarf.

Beispiel eines konzeptionellen Datenmodells (kein fertiges Schema):

- Originaltext bzw. TextBody mit Formatierung und stabilen Textbereichen; Annotationen mit Wort-/Phrasenbezug, Gebärden-ID, eingebetteter MediaId, Zuordnungsquelle, manueller Festlegung, Sichtbarkeit.
- Layoutoptionen: Rahmenbreite, relative Bildhöhe, Wortabstand, Bild-Text-Abstand, Zeilenabstand, Position oben/unten, Ausrichtung, optionaler Rahmen.
- Layoutresultat: Wort-/Phrasenboxen, Bildrechtecke, Textpositionen, Zeilen, Caret-/Hit-Geometrie. Abgeleitete Daten aus einer gemeinsamen Berechnung; kein zweites kanonisches Textmodell.
- Breite einer einfachen Einheit = max(gemessene Textbreite, Bildbreite) plus definierte Abstände. Bilder proportional zur gewünschten Höhe skalieren; mehrere Bilder als zusammengehörige Gruppe messen. Zeilen vor Platzierung packen, lokale Höhen/Baselines bestimmen, explizite Umbrüche respektieren. Überbreite Einheiten sinnvoll handhaben, nicht still abschneiden.
- Schriftgröße und Layoutoptionen ändern die Geometrie, nicht den Inhalt. Automatische Änderungen und manuelle Overrides getrennt speichern. IDs/Spans bei Texteingaben konsistent aktualisieren; Unicode, Umlaute und Grapheme korrekt berücksichtigen.

## 5. Befehle und Dokumente

Vorschläge für Command-IDs (noch nicht vorhanden): signtext.create, signtext.convert, signtext.edit, signtext.refresh, signtext.resize, signtext.scale, signtext.replaceSign, signtext.remove, library.search, library.insert, library.saveSelection. Finale Namen an Registry-Konventionen anpassen. UI benutzt registrierte Befehle statt direkten Zustandsänderungen. Ein Klick zum Bildtausch = ein atomarer Undo-Schritt; Eingabe und Layoutkorrektur dürfen keine getrennten irreversiblen Aktionen erzeugen. Preview/Popup ohne Dokumentmutation bis zur Auswahl.

Die native Speicherung soll vorhandenen ZIP/JSON/Media-Mechanismus nutzen. Versionsschema, alte Dateien, neue optionale Felder, unbekannte Objekttypen, Reparatur und sichere Grenzen testen. Nur tatsächlich verwendete Bilder einbetten, MediaId-Remapping in Copy/Paste, Duplicate, Bibliothek, Undo/Redo und Export berücksichtigen. Keine Abhängigkeit von erreichbaren GitHub-URLs beim Öffnen. Export- und Druckpfade müssen die gemeinsame Layoutberechnung verwenden; PDF-Textschicht und Darstellung prüfen. PPTX-Export mit neuen Typen darf nicht crashen oder Erfolg bei Datenverlust vortäuschen; Kompatibilitätsarbeit ist nicht prioritär.

## 6. Entwicklungsorganisation

Upstream-Code und Funktionen erhalten; Erweiterungen in klar begrenzten Dateien/Modulen. Upstream-Updates gezielt und nach Tests übernehmen, nicht unkontrolliert. Die Craft-Regeln in AGENTS.md zusammen mit den ergänzenden EduCraft-Regeln lesen. Kleine Arbeitspakete, gezielte Dateisuche, Tests, nachvollziehbare Commits. Quellcode und technische Bezeichner vorzugsweise Englisch, Projektplanung Deutsch. Benutzertexte in vorhandene Lokalisierung integrieren.

Keine privaten Bilder, Makros oder Listen in das öffentliche Repository kopieren. Für Tests synthetische oder nachweislich freigegebene Bilder und Textbeispiele verwenden. Separate Bibliothek nur für lokale Integrationstests anbinden.

## 7. KI-fähige Befehlsarchitektur (2026-12-22)

Alle wesentlichen EduCraft-Funktionen einschließlich Gebärdentext, Bibliothek und Aufgabenbausteinen sollen über strukturierte, validierte Befehle programmatisch nutzbar sein. UI und KI verwenden dieselbe Engine und dieselben fachlichen Regeln. Vorhandene Command-Registry und MCP-Schicht sind Ausgangspunkte; konkrete Tool-Abdeckung, Schemas und Integration sind noch zu prüfen. Keine parallele KI-Layoutengine. Siehe [AI.md](AI.md).
