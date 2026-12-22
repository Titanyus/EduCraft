# Bedienkonzept: direkte Manipulation und Automatik

Stand: 2026-12-12. Fachliche Anforderungen sind festgelegt; UI-Anordnung und Gesten sind Vorschläge, bis DeckCraft praktisch getestet wurde.

## Grundprinzip

Die Intelligenz gehört in die Engine, nicht in eine überladene Oberfläche. Der bisherige VBA-Funktionsumfang ist ein Lastenheft, nicht die Vorlage für die endgültige UI. Bestehende DeckCraft-Bedienkonventionen beibehalten; Zusatzfunktionen nur dann zeigen, wenn sie relevant sind.

## Funktionsreferenz des PowerPoint-Makros

| Bisher | Ziel in EduCraft |
|---|---|
| Bilder einfügen | Text auswählen/schreiben und Gebärden automatisch zuordnen |
| Wortabstand S/M/L (eng/mittel/weit) | Automatische kollisionsfreie Abstände; bei Bedarf direkt am Objekt vergrößern/verkleinern oder fein einstellen |
| Text rücksetzen | Gebärden deaktivieren oder zurück in normalen Text umwandeln; Originaltext unverändert erhalten |
| Gebärde suchen | Suchfeld mit Vorschaubildern, relevanten Alternativen, Grundformen, freier Suche |
| Bild tauschen | Klick auf einzelnes Gebärdenbild öffnet Alternativen; Klick auf Alternative ersetzt direkt |
| Bilder vergrößern/verkleinern | Relative Gebärdenbildgröße am Objekt verändern, Proportionen und Layout automatisch aktualisieren |
| Zeilen-Bilder löschen | Gebärden für ausgewählten Textbereich gezielt ausblenden; keine geometrische Näherung |
| Alle Bilder löschen | Gebärdenunterstützung des Objekts deaktivieren oder entfernen; dokumentweiter Löschvorgang nur bewusst |
| Auswahl automatisch einrahmen | Optionaler mitwachsender Rahmen am Gebärdentextobjekt; normales DeckCraft-Zeichenwerkzeug bleibt verfügbar |
| PMS/Fingeralphabet | Konfigurierbarer Modus, bevorzugte Einstellung merken; bestehende schulspezifische Regeln erhalten |

Die zuletzt betrachteten zwei Ribbon-Screenshots zeigen insbesondere die schlanke Oberfläche und die Untermenüs für Wortabstand und Bildtausch. Sie werden hier nur funktional beschrieben und nicht veröffentlicht.

Mit dem Rahmenbefehl berechnet das PowerPoint-Makro die äußeren Grenzen der aktuell ausgewählten Objekte und zeichnet mit etwas Abstand ein abgerundetes Rechteck dahinter. Sind Textfeld und Gebärdenbilder gemeinsam ausgewählt, umfasst der Rahmen beides. Er wird als eigene Form angelegt und folgt späteren Änderungen der Auswahl oder ihrer Objekte nicht automatisch.

In EduCraft gruppiert **Auswahl einrahmen** die ausgewählten Objekte mit einem abgerundeten Rahmen. Der Befehl steht im Menü **Anordnen**, im Kontextmenü der Auswahl und für Automatisierung als `arrange.frameSelection` zur Verfügung. Beim Bearbeiten der Gruppe passt sich der Rahmen an geänderte Objektmaße an.

## Natives Gebärdentextobjekt

Schreibe direkt in ein normales Textfeld auf der Folie. Wähle **Einfügen → Sign Text** oder **Convert to Sign Text** im Kontextmenü. Beim ersten Umwandeln fragt die Desktop-App nach dem lokalen Gebärdenordner. **Durchsuchen** öffnet die Ordnerauswahl des Betriebssystems. Unter **Optionen → Sign Text → Sign Library Folder** kannst du den gespeicherten Pfad jederzeit ansehen, eintippen, per Ordnerauswahl ändern oder durch Leeren des Feldes zurücksetzen. EduCraft wandelt das Textfeld an seiner Position um und bettet eindeutig zugeordnete Bilder oberhalb der Wörter ein. Zeichenformatierungen wie Schriftfamilie, Größe, Farbe, Fettdruck und Kursivschrift sowie linksbündige, zentrierte und rechtsbündige Absätze bleiben erhalten.

**Edit Sign Text** öffnet Text, Umbruchbreite und Rahmenoption erneut. Für einen manuellen Bildtausch oder ein fehlendes Bild lässt sich dort ein eindeutig vorkommender Ausdruck mit einem bereits eingebetteten Bild verbinden. Mit **Frame Selection** schaltest du den integrierten Rahmen ein. Mehrwortausdrücke bleiben beim Umbruch zusammen. Der Export als Bild oder PDF zeigt das Layout. PowerPoint-Export ist für Präsentationen mit nativen Gebärdentextobjekten gesperrt.

Die CLI verwendet `signtext.create`, `signtext.convert`, `signtext.set` und `signtext.inspect`. `signtext.convert` akzeptiert den lokalen Bildordner als `library`. Über `dictionary` und `images` können stattdessen bereits eingebettete Medien aufgelöst werden. Unbekannte oder mehrdeutige Wörter bleiben als Text stehen. Die automatische Flexionsanalyse ist noch offen.

## Drei Interaktionsebenen (Vorschlag)

1. Menüband: globale Aktionen wie Gebärdentext erstellen/konvertieren, Bibliothek öffnen und globale Einstellungen. Kein separater Bildtausch-Knopf nötig, wenn die direkte Interaktion genügt.
2. Kontextabhängiges Overlay am ausgewählten Gebärdentextobjekt: häufige Anpassungen wie Bildgröße +/−, Wortabstand +/−, optional Bild-Text-Abstand, Bildposition, Sichtbarkeit, Rahmen und Rücksetzen. Kompakt; erweiterte Werte bei Bedarf. Overlay am Objekt verankern, im sichtbaren Canvas halten, bei Zoom/Pan und Auswahl aktualisieren. Kein Bestandteil des Ausdrucks oder der Präsentation.
3. Direkte Bildinteraktion: ein Klick auf ein Gebärdenbild im geeigneten Bearbeitungszustand zeigt ein kleines Auswahlfenster am Bild mit tatsächlichen Vorschaubildern, Bedeutungslabels, aktueller Auswahl und weiteren Suchmöglichkeiten. Klick auf eine Alternative ersetzt sofort. Auswahl bei Abbruch unverändert. Manuelle Auswahl als Dokumententscheidung speichern; optional ausdrücklich als persönlicher oder schulspezifischer Standard merken (keine automatische globale Änderung).

## Interaktionsdetails

- Einfache Auswahl und Drag/Resize des ganzen Objekts dürfen nicht versehentlich den Bild-Popup öffnen. Die genaue Unterscheidung zwischen Klick und Ziehen bzw. ausgewähltem und nicht ausgewähltem Objekt im laufenden Editor testen.
- Änderung einer Gebärde: Seitenverhältnis respektieren, Wortblock und Zeilenumbruch neu berechnen, restliche manuelle Zuordnungen erhalten, ein Undo-Schritt. Kein Dialog für Routinefälle.
- Text bearbeiten: betroffene Bilder automatisch aktualisieren, bevorzugt ohne merkliche Verzögerung; Cursor und Selektion müssen dabei sinnvoll stabil bleiben.
- Wort, Wortgruppe oder Zeile markieren: Gebärde ausblenden, ersetzen, manuelle Entscheidung aufheben. Verborgene Bilder nicht zwingend löschen; Sichtbarkeit und echte Entfernung unterscheiden.
- Fehlende oder mehrdeutige Zuordnung dezent markieren, bei Bedarf Alternativen anbieten; keine modalen Dialoge für jeden unbekannten Begriff.
- Normale Texte bleiben normale Texte. Gebärdentext kann wieder in normalen Text überführt werden.
- Einstellungen wie Bildgrößenfaktor, Abstände und Modus dauerhaft speichern; Objektwerte übersteuerbar. Persönliche und gemeinsame Wörterbücher nicht ungefragt vermischen.
- Tastaturbedienung, Fokus, Escape zum Schließen, eindeutige Labels, ausreichender Kontrast und sichtbare Zustände. Overlay nur im passenden Kontext, nicht beim Schreiben über dem Text im Weg.
- Zoom- und DPI-unabhängige Bedienbarkeit; vertraute DeckCraft-Auswahlgriffe, Kontextmenüs und Befehlswege mitnutzen.

## Beispiel

Eingabe: „Peter kaufte 5 Äpfel.“ Das Dokument speichert den Originalsatz. Die Zuordnung arbeitet intern mit P (schulspezifische Initialenregel im gewählten Modus), kaufen, 5 und Apfel. Wenn ein Bild fehlt, bleibt der Text erhalten. Wird die Gebärde ersetzt oder der Textrahmen verkleinert, passt sich das Layout ohne zusätzliche Leerzeichen an.

## Offene UI-Fragen

Das unveränderte DeckCraft starten und testen: Auswahllogik, Texteditiermodus, Kontext-Registerkarten, bestehende Overlays und Gesten. Erst danach Position, Umfang, Trigger und konkrete grafische Gestaltung der Zusatzwerkzeuge verbindlich festlegen. Prototypen durch Lehrkräfte prüfen lassen. Keine vollständige Neugestaltung der vorhandenen Oberfläche.

## Optionaler KI-Bedienweg (2026-12-22)

Lehrkräfte können Arbeitsblätter per natürlichsprachlichem Auftrag erstellen lassen und anschließend wie gewohnt bearbeiten. Die KI ist eine zusätzliche Bedienmöglichkeit, keine Voraussetzung für die normale Nutzung. Vorschau, Korrektur und Kontrolle durch die Lehrkraft bleiben zentral. Siehe [AI.md](AI.md).
