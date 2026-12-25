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

Mehrere Objekte wählst du mit der Maus aus: auf einer freien Stelle der Folie oder daneben ansetzen und einen Rahmen aufziehen. Es genügt, wenn der Rahmen ein Objekt berührt.

In EduCraft gruppiert **Auswahl einrahmen** die ausgewählten Objekte mit einem abgerundeten Rahmen. Der Befehl steht im Menü **Anordnen**, im Kontextmenü der Auswahl und für Automatisierung als `arrange.frameSelection` zur Verfügung. Beim Bearbeiten der Gruppe passt sich der Rahmen an geänderte Objektmaße an.

## Natives Gebärdentextobjekt

Schreibe direkt in ein normales Textfeld auf der Folie. Wähle **Gebärden → Gebärdentext** oder **In Gebärdentext umwandeln** im Kontextmenü. Beim ersten Umwandeln fragt die Desktop-App nach dem lokalen Gebärdenordner. **Durchsuchen** öffnet die Ordnerauswahl des Betriebssystems. Den gespeicherten Ordner erreichst du in den Einstellungen unter **Verzeichnisse → Gebärden**. Solange kein Ordner festgelegt ist, führt der Knopf **Gebärdenordner festlegen** im Tab **Gebärden** dorthin. EduCraft wandelt das Textfeld an seiner Position um und bettet eindeutig zugeordnete Bilder oberhalb der Wörter ein. Das gilt auch, wenn für kein Wort ein Bild gefunden wird: Jedes Wort ohne Gebärde trägt dann ein rotes X.

Schriftfamilie, Größe, Farbe, Fettdruck, Kursivschrift und Ausrichtung bleiben beim Konvertieren erhalten, solange keine Vorlage den Stern hat. Wähle das Gebärdenobjekt aus, um diese Eigenschaften über **Start** weiterhin zu ändern. Die häufigsten Funktionen stehen auch im Werkzeugfenster am Objekt: Schriftart, Schriftgröße, Schriftfarbe, Fett, Kursiv, Unterstreichen sowie linksbündig, zentriert, rechtsbündig und Blocksatz. Durchstreichen, Hochstellen, Tiefstellen und das Löschen der Formatierung stehen nur im Tab **Start**.

Am ausgewählten Objekt erscheint ein Werkzeugfenster. Schreibe direkt auf der Folie weiter, ein Doppelklick setzt den Cursor. Nach rund 300 ms Tipp-Pause sucht EduCraft die passenden Bilder im eingestellten Gebärdenordner. Bereits zugeordnete Bilder an unveränderten Wörtern bleiben erhalten.

Die Regler für Schriftgröße, Bildgröße, Wortabstand, Zeilenabstand und Abstand zwischen Bild und Text stehen darunter. Klicke für eine genaue Eingabe auf den Zahlenwert. 100 % Zeilenabstand entspricht 5 pt zusätzlichem Platz zwischen zwei vollständigen Wort-Bild-Zeilen. Der Abstand zwischen Bild und Text beträgt anfangs 25 % der jeweiligen Schriftgröße. Bei 16 pt sind das 4 pt, bei 32 pt sind es 8 pt. Die unabhängige Bildskalierung ändert diesen Abstand nicht. Beim Tippen und Einstellen bleibt das Werkzeugfenster an seinem Platz. Wird das Objekt verschoben, gedreht oder breiter gezogen, geht es mit und liegt neben, über oder unter dem Rahmen. Nur wenn dort nirgends Platz ist, liegt es über dem rechten Ende.

Alle Zahlenfelder des Werkzeugfensters nehmen ganze Zahlen an, auch beim Ziehen. Einen krummen Wert aus einem umgewandelten Textfeld zeigen sie, bis du ihn änderst. Gebärdentext, Rezeptseite und Rezept-Deckblatt haben dieselben Knöpfe an denselben Stellen, Vorbild ist der Gebärdentext. Was es nur bei einem Objekt gibt, etwa Zeilen oder Felder hinzufügen, steht rechts neben der Schriftgröße. In der ersten Zeile stehen bei allen dreien:

- **Vorlagen für Gebärdentext** speichert die Werte des Objekts unter einem Namen und wendet sie mit einem Klick auf andere Gebärdenobjekte an, auch in anderen Präsentationen. Alle drei Objekte teilen sich dieselben Vorlagen. Dazu gehören Schriftart, Schriftgröße, Farben, Fett und die übrigen Auszeichnungen, Ausrichtung, Bildgröße, alle Abstände, der Rahmen mit seiner Farbe und der Hintergrund. Text, Breite, Position und Drehung bleiben, wie sie sind. Unterscheidet sich eine Auszeichnung oder Farbe zwischen den Wörtern, speichert die Vorlage sie nicht mit. Rezeptseiten und Deckblätter übernehmen die Rahmenfarbe für ihre Linien, aber nicht den übrigen Rahmen und den Hintergrund. Auf einem Deckblatt bleiben dabei Bildgröße und Ausrichtung der Felder sowie Größe und Fettdruck der Überschrift, wie sie sind. Diese Werte überträgt nur eine Vorlage, die auf einem Deckblatt gespeichert wurde. Die Vorlagen liegen in den Einstellungen auf diesem Computer.
  - Der **Stern** macht eine Vorlage zum Standard: Neue Gebärdentexte, Rezeptseiten und Deckblätter beginnen mit ihr, auch umgewandelte Textfelder. Es gibt einen Stern für alle drei. Ein Klick auf den gesetzten Stern nimmt ihn wieder weg.
  - Die **kreisenden Pfeile** überschreiben die Vorlage mit den Werten des ausgewählten Objekts. Objekte, die sie schon verwenden, ändern sich dadurch nicht.
- **Drehwinkel auf 0° zurücksetzen** stellt ein gedrehtes Objekt wieder gerade.

Für Automatisierung liest `signtext.look` die Werte aus, `signtext.applyLook` überträgt sie. `app.signPreset` verwaltet die gespeicherten Vorlagen der Desktop-App.

Ziehe einen seitlichen Griff, um die Umbruchbreite zu ändern. Oben und unten kannst du eine Mindesthöhe vorgeben. Das Objekt wächst mit dem Inhalt. Ziehe den unteren Griff bis zum Inhalt zurück, um überschüssigen Platz zu entfernen.

Im Werkzeugfenster findest du auch die weiteren Optionen. Dort kannst du **Gebärdentext bearbeiten** öffnen, den Rahmen ein- und ausschalten, die Bilder unabhängig von der Schrift skalieren und den Wortabstand ändern. Die Ausgangsgröße der Bilder richtet sich nach der Schriftgröße. Die Bilder folgen ihren Wörtern beim Verschieben und Umbruch. Ein Klick auf ein Wort oder Bild des ausgewählten Objekts zeigt verfügbare Alternativen aus dem Gebärdenordner. Das Suchfeld ist dabei sofort bereit, du kannst direkt tippen. **Hintergrundfarbe** färbt alles innerhalb des Rahmens, bei ausgeschaltetem Rahmen dieselbe Fläche. Neben der Schriftfarbe schieben zwei Symbole das Objekt eine Ebene nach vorn oder nach hinten. **Rahmenfarbe** steht neben Eckradius und Linienstärke, sobald der Rahmen eingeschaltet ist, und zeigt die aktuelle Farbe. Ein Trennstrich in der ersten Zeile setzt die Vorlagen und **Eigene Zuordnungen** ab. Der Tab **Gebärden** enthält, jeweils durch einen Trennstrich getrennt, die Foliengröße und das Einfügen von Bildern, die drei Gebärdenobjekte **Gebärdentext**, **Rezeptseite** und **Rezept-Deckblatt**, die Knöpfe **Shapes** (Formen zeichnen) und **Icons** (eingebaute Strichsymbole) wie im Tab **Insert** sowie die **Icon-Bibliothek** mit den Bildern aus den Icon-Paketen.

Ein Klick auf ein Bild in der Gebärdenauswahl gilt nur für diese Stelle. Die Pinnadel am Bild merkt es für das Wort: Ab dann erscheint es in jedem neuen Text, und im selben Objekt auch an den übrigen Stellen ohne Bild. Das Listensymbol in der Gebärdenauswahl und im Werkzeugfenster öffnet **Eigene Zuordnungen**. Dort lassen sich alle Ausnahmen suchen, ändern, löschen und neu anlegen. Bereits eingesetzte Bilder bleiben, wie sie sind.

Mehrwortausdrücke bleiben beim Umbruch zusammen. Der Export als Bild oder PDF zeigt das Layout. Für PowerPoint wird jeder Gebärdentext in eine Gruppe aus einzelnen Bildern und Textfeldern zerlegt, ein Textfeld je Wort. Das geht nur in eine Richtung: In der PowerPoint-Datei lässt er sich nicht mehr als Gebärdentext bearbeiten.

- **Exportieren** fragt vorher nach und schreibt eine Kopie. Die geöffnete Präsentation behält ihren Gebärdentext.
- **Speichern** und **Speichern unter** als PowerPoint bieten stattdessen eine EduCraft-Datei an. Speichern fragt je Präsentation nur einmal, bis das Programm geschlossen wird.
- CLI und Automatisierung fragen nicht. Sie melden die Zahl der zerlegten Objekte als `splitSignTexts` und einen Text in `warning`.

Die CLI verwendet `signtext.create`, `signtext.convert`, `signtext.set` und `signtext.inspect`. `signtext.convert` akzeptiert den lokalen Bildordner als `library`. Über `dictionary` und `images` können stattdessen bereits eingebettete Medien aufgelöst werden. Unbekannte oder mehrdeutige Wörter bleiben als Text stehen. Die Grundformsuche ist in [LIBRARY.md](LIBRARY.md#deutsche-flexionsformen) beschrieben.

## Rezeptseite

**Gebärden → Rezeptseite** fügt eine Tabelle mit zwei Spalten ein. Sie bleibt ein einziges Objekt.

- Links nimmt jedes Feld ein eigenes Bild auf. Klicke auf **Bild einfügen**. Bei ausgewählter Tabelle ändert ein Klick das Bild, das × entfernt es. Das Bild wird vollständig und unverzerrt gezeigt.
- Rechts schreibst du mit einem Doppelklick in das Feld. Nach kurzer Tipp-Pause erscheinen die Gebärden über den Wörtern. Mit Tab geht es in die nächste Zeile, in der letzten Zeile kommt eine neue dazu.
- Ein Klick auf ein Wort der ausgewählten Tabelle öffnet die Gebärdenauswahl wie beim Gebärdentext.
- Ein Rahmen auf der Folie zeigt die Zeile, für die das Werkzeugfenster gilt: die zuletzt angeklickte. Darüber und darunter fügt es eine neue ein, das Minus löscht sie. Der Stift setzt den Cursor in ihren Text. Bildgröße, Abstände und Schriftgröße gelten für die ganze Tabelle.
- **Hintergrundfarbe** färbt die umrandete Zeile mit Bild und Satz. Sind Felder markiert, färbt sie nur diese. **Rahmenfarbe** färbt alle Linien der Tabelle.
- Linien und Spaltenbreiten änderst du wie bei jeder Tabelle. Felder lassen sich hier nicht verbinden oder teilen.

In der Gebärdenauswahl setzt **+ Weitere Gebärde daneben** die nächste gewählte Gebärde neben die vorhandene, etwa Nuss und Creme über „Nusscreme“. Das gilt auch im Gebärdentext. Ein Wort kann bis zu acht Gebärden haben.

In PowerPoint wird daraus eine gewöhnliche Tabelle. Bilder, Gebärden und Wörter liegen als Gruppe darüber.

Die CLI verwendet `signtable.create`, `signtable.picture` und `signtable.lineColor`. Den Hintergrund setzt `table.cellFill`. Die Befehle `signtext.*` nehmen das Feld als `cell` an, zum Beispiel `[0, 1]`.

## Rezept-Deckblatt

**Gebärden → Rezept-Deckblatt** fügt eine Überschrift und darunter Felder in Reihen zu höchstens vier ein. Alles zusammen bleibt ein einziges Objekt.

- Die Überschrift zeigt ihre Gebärden hinter dem Text, auch mehrere.
- In jedem Feld steht unten zentriert das Wort, rechts darüber eine Gebärde und links oben das Bild. Mit Tab geht es ins nächste Feld, nach dem letzten kommt ein neues dazu.
- Mengen wie „170g“ bleiben Text. Passen mehrere Wörter eines Feldes zu Gebärden, zeigt es die des längsten Wortes. Wählst du für ein anderes Wort eine Gebärde aus, tritt sie an ihre Stelle.
- Das Bild kommt aus dem **Bilder-Ordner**, den du in den Einstellungen unter **Verzeichnisse** festlegst. Die Dateien heißen nach dem Gegenstand, etwa `Schneebesen.jpg`. Ändert sich das Wort, ändert sich auch das Bild. Ein selbst gewähltes Bild bleibt.
- Ein Klick auf das Bild sucht im Bilder-Ordner oder fügt ein eigenes Bild ein. Ohne Bilder-Ordner öffnet sich gleich die Dateiauswahl.
- Ein Rahmen auf der Folie zeigt das Feld oder die Überschrift, für die das Werkzeugfenster gilt. Es fügt Felder hinzu, verschiebt und entfernt sie. Der Stift setzt den Cursor in den Text. Bildgröße, Abstände und Schriftgröße gelten für alle Felder, oder für die Überschrift, solange du dort arbeitest.
- **Hintergrundfarbe** färbt das umrandete Feld oder die Überschrift. Sind mehrere Felder markiert, färbt sie alle. **Rahmenfarbe** färbt alle Linien.

In PowerPoint wird daraus wie bei der Rezeptseite eine gewöhnliche Tabelle mit einer Gruppe darüber.

Die CLI verwendet `signcover.create`, `signcover.addField`, `signcover.removeField`, `signcover.moveField`, `signcover.set` und `signcover.findPictures`. Einzelne Bilder setzt `signtable.picture`.

## Icon-Bibliothek

Öffne in der Desktop-App **Gebärden → Icon-Bibliothek**. Sie zeigt die Icons aller Pakete als Raster. Ein Klick auf ein Icon fügt es als Bild auf der aktuellen Folie ein.

Das Suchfeld durchsucht alle Pakete auf einmal, bei einem gewählten Paket nur dieses. Die Suche verwendet Namen, Kategorien, Beschreibungen und Schlagwörter der Icons sowie den Namen des Pakets. Treffer im Namen stehen oben. Das Raster zeigt höchstens 500 Icons.

In der Zeile darunter wählst du ein Paket und eine Kategorie. Die Paketliste hat ein eigenes Suchfeld und nennt die Zahl der Icons, eigene Bilder stehen als **Eigene Bilder** oben. Die drei Symbole daneben zeigen nur farbige, schwarz-weiße oder Umrissbilder. Ein zweiter Klick zeigt wieder alle.

Über **+** fügst du ein Icon-Paket (WCAP) oder eigene Bilder hinzu. Hinter den drei Punkten stehen **Neu einlesen**, **Ordnerpfad kopieren**, **Gewähltes Paket entfernen** für selbst hinzugefügte Pakete, Hinweise zu Paketen ohne Icons und der Weg zum Ordner in den Einstellungen. Ein eigenes Bild entfernst du über einen Rechtsklick aus der Bibliothek.

Die Bilder bleiben in den Paketen. Beim Start liest EduCraft im Hintergrund nur Namen und Schlagwörter in einen Katalog, sodass auch Ordner mit vielen Gigabyte wenig Speicher brauchen. Ein Bild wird erst gelesen, wenn es in der Liste sichtbar ist oder eingefügt wird. Liegt neben den Paketen ein Ordner `Previews` mit Dateien wie `1033.wcap-preview`, kommen die kleinen Vorschaubilder von dort. Eingefügt wird immer das Original.

EduCraft merkt sich die Pfade der Bibliotheksquellen. Eingefügte Bilder werden in der Präsentation gespeichert. Der Gebärdenordner für die automatische Wortzuordnung wird separat ausgewählt.

Kopiere weitere WCAP-Dateien direkt in den Ordner, dessen Pfad hinter den drei Punkten angezeigt wird. EduCraft erkennt sie beim Programmstart. Über **Neu einlesen** kannst du neue oder entfernte Dateien sofort übernehmen. Der Standardordner heißt `icon-library` und liegt neben den EduCraft-Einstellungen. Einen anderen Ordner wählst du in den Einstellungen unter **Verzeichnisse → Icons**.

## Gemeinsamer EduCraft-Ordner

In den Einstellungen unter **Verzeichnisse → Gemeinsamer Ordner** wählst du einen Ordner für alles. EduCraft verwendet darin die Unterordner `Gebärden`, `Icons` und `Bilder` (Rezeptbilder) und legt fehlende an. Für einen anderen PC kopierst du den ganzen Ordner und wählst dort nur ihn aus.

- Jeder der drei Ordner bleibt einzeln wählbar.
- Es werden keine Dateien verschoben, kopiert oder gelöscht.
- Ist ein Unterordner noch leer und der bisherige Ordner nicht, bleibt der bisherige eingestellt. **Unterordner verwenden** stellt nach dem Kopieren um.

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

## Stand der Bedienung: Gebärdentext auf der Folie

- Doppelklick auf den Text bearbeitet ihn direkt auf der Folie. Nach einer kurzen Tipppause ergänzt die App die Bilder (`signtext.refresh`, kein eigener Rückgängig-Schritt).
- Neue Bilder in den Ordnern füllen die Lücken von selbst, auf allen Folien und auch im Rezept: sobald das Fenster wieder den Fokus bekommt, eine Präsentation geöffnet oder ein Ordner gewählt wird (`signtext.fillMissing`, kein eigener Rückgängig-Schritt). Vorhandene Bilder, ausgeblendete Wörter und von Hand entfernte Bilder bleiben, wie sie sind.
- Klick auf ein Wort öffnet die Gebärden zur Auswahl. Das Auge blendet die Gebärde des Worts aus und wieder ein. Das Suchfeld durchsucht den ganzen Ordner beim Tippen und zeigt die drei besten Treffer.
- Ein rotes X steht an der Stelle des Bildes, wenn keine Gebärde gefunden wurde, ein Fragezeichen, wenn mehrere passen. Beide sind nur beim Bearbeiten sichtbar und kommen nie in Export, Druck oder Präsentation.
- **In Einzelteile auflösen** steht bei allen drei Gebärdenobjekten rechts oben in der Werkzeugpalette (`signtext.split`). Aus dem Objekt werden gewöhnliche Bilder und Textfelder, eines je Wort, bei Rezeptseite und Deckblatt dazu eine gewöhnliche Tabelle. Alles sieht aus wie vorher und ist danach zusammen markiert. „Rückgängig“ setzt das Objekt in einem Schritt wieder zusammen.
- „In normalen Text umwandeln“ steht beim Gebärdentext im Kontextmenü.
- Bilder und Text stehen senkrecht mittig im Objekt, auch in einem größer gezogenen Rahmen. Der Eckradius des Rahmens bleibt bei jeder Rahmengröße gleich (Standard 12 pt) und lässt sich in der Werkzeugpalette einstellen (`cornerRadius`).
- Die Linienstärke des Rahmens steht neben dem Eckradius (`frameWidth`) und geht mit nach PowerPoint.
- Die Werkzeugpalette zeigt Symbole statt Beschriftungen, bei Werten im Zahlenfeld, der Name erscheint beim Zeigen. Werte ändern sich durch Tippen, mit den Pfeilen oder durch Ziehen mit der Maus auf Symbol oder Feld. Die Folie folgt sofort, ein Zug ist ein Schritt für „Rückgängig“.
- **Gebärden → Gebärdentext** ohne markiertes Textfeld legt einen leeren Gebärdentext mit Cursor an, ein leeres Textfeld wird dazu umgewandelt. Die Bilder erscheinen beim Tippen.
