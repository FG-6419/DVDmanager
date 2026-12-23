# Änderungen

Jede Version zählt die letzte Stelle hoch. Neueste Version oben.

## 1.0.093 · 2026-12-23 09:24

- MKV-Export: Das Titelbild lässt sich zusätzlich am Anfang des Videos zeigen („Am Anfang des Videos zeigen“, 1 bis 30 Sekunden, auf Wunsch weich ein- und ausgeblendet). So ist es in jedem Player zu sehen. Das Bild wird ganz gezeigt, mittig vor Schwarz; der Ton ist solange stumm, in allen Tonspuren. Der Film selbst wird dafür nicht neu kodiert.
- Der Vorspann ist ein eigenes Kapitel „Vorspann“ und lässt sich damit überspringen; Kapitelmarken und Untertitel rücken entsprechend nach hinten.

## 1.0.092 · 2026-12-22 20:27

- Nicht gespeicherte Änderungen werden automatisch gesichert: das erste Mal nach 10 Sekunden, danach höchstens einmal je Minute. Wird das Programm nicht richtig beendet (Absturz, Stromausfall), bietet der nächste Start die Arbeit zum Wiederherstellen an. Beim Speichern und beim normalen Beenden wird die Sicherung gelöscht; die Projektdatei selbst wird nie von allein überschrieben.
- Startseite: Die zuletzt geöffneten Projekte (bis zu 8) lassen sich mit einem Klick öffnen. Fehlt die DVD oder Datei zu einem Projekt, steht das dabei. Rechtsklick nimmt einen Eintrag aus der Liste.
- README um die Neuerungen seit 1.0.089 ergänzt.

## 1.0.091 · 2026-12-22 20:24

- Rückgängig (Strg+Z) nimmt jetzt alle Änderungen zurück, nicht nur entfernte und zusammengeführte Einträge: Schnitte, Kapitelmarken, Blenden, Reihenfolge, Namen, Ton, Kompression und Zielgröße, bis zu 100 Schritte. Strg+Y (oder Strg+Umschalt+Z) wiederholt. Ein gezogener Regler oder ein getippter Name zählt als ein Schritt.
- Die Knöpfe für Rückgängig und Wiederholen stehen oben in der Kopfzeile neben „Projekt speichern“; ihr Hinweis nennt den nächsten Schritt. Der bisherige Knopf unter der Liste „Neue DVD“ entfällt.

## 1.0.090 · 2026-12-22 20:21

- Cover-Scan zerlegen: Schief aufgelegte Scans werden automatisch gerade gerückt (bis 5°). Der neue Regler „Neigung“ zeigt den erkannten Winkel und lässt sich auf Hundertstelgrad nachstellen; beim Ziehen erscheinen Hilfslinien. Von Hand gesetzte Rahmen bleiben dabei stehen. „Neu erkennen“ sucht auch die Neigung neu, ein Doppelklick auf den Regler schaltet sie ab.

## 1.0.089 · 2026-12-22 20:17

- MKV-Export: Benannte Einträge der Liste „Neue DVD“ geben ihrem Kapitel den Namen; Kapitel ohne eigenen Namen heißen weiter „Kapitel 2“, „Kapitel 3“ usw.
- MKV-Export: Ein Titelbild (JPG oder PNG) lässt sich in die Datei einbetten. Liegt neben Quelle oder Ziel schon ein zerlegtes Cover („Name_a.jpg“), schlägt der Export-Dialog es vor. Das Titelbild wird im Projekt gespeichert.
- MKV-Export: Trägt ein Bild auf der DVD einen falschen Zeitstempel (gesehen am Ende einer Diashow), lief die Datei an dieser Stelle zeitlich zurück. Solche Bilder schließen jetzt an das vorige an.

## 1.0.088 · 2026-12-16 10:51

- README (Deutsch und Englisch) um die neuen Funktionen ergänzt: Schnittmodi Behalten/Ausschneiden, Teilen und Zusammenführen von Einträgen, einstellbarer Mindestabstand der Kapitelmarken, Ton auf beide Seiten, Tonversatz und Kamerawinkel je Titel, mehrere Quelldateien und MKV als Quelle, MKV mit allen Spuren und Kapitel je Eintrag, Einzeldateien je Eintrag, „Datei prüfen“, zoombare Zeitleiste und „Cover-Scans zerlegen“.

## 1.0.087 · 2026-12-16 10:33

- Hinweis zu „An Schnitten Kapitelmarken einfügen“ ergänzt: Eine einzelne Datei (MKV, VOB, MPEG) bekommt ohnehin ein Kapitel je Eintrag; die Option setzt dort nur zusätzlich eine Marke, wo ein ausgeschnittenes Stück fehlt.

## 1.0.086 · 2026-12-16 10:25

- MKV-Export (und VOB/MPEG als eine Datei): Jeder Eintrag der Liste „Neue DVD“ beginnt jetzt ein Kapitel, auch ohne „An Schnitten Kapitelmarken einfügen“. Bisher gab es dann nur ein Kapitel am Anfang sowie eigene Marken und DVD-Kapitel innerhalb der Einträge. Ausnahme wie beim DVD-Ordner: Nach einem ausgeschnittenen Stück läuft der Rest nahtlos ohne neues Kapitel weiter (mit „An Schnitten“ beginnt dort eines).

## 1.0.085 · 2026-12-11 10:18

- Cover-Scan zerlegen: Der Doppelklick zum Zurücksetzen der Regler funktionierte nicht. Der Regler meldet selbst nur Ziehen, keine Klicks, deshalb kam der Doppelklick nie an. Jetzt wird er direkt bei der Maus abgefragt: Ein Doppelklick auf den Knopf (oder die Schiene) setzt den Regler auf 0. Mit simuliertem Doppelklick auf den Knopf geprüft.

## 1.0.084 · 2026-12-11 09:52

- Cover-Scan zerlegen: Ein Doppelklick auf die Schiene eines Reglers (Helligkeit, Kontrast, Farbton, Sättigung) setzt ihn auf 0 zurück. Ein Doppelklick ins Zahlenfeld daneben bleibt zum Eintippen eines Werts.

## 1.0.083 · 2026-12-11 09:45

- Cover-Scan zerlegen: Beim Ziehen der Regler wanderte „Automatisch verbessern“ hin und her, weil die Zahlenfelder mit dem Wert breiter wurden (etwa „0 %“ → „-50 %“). Die Felder haben jetzt eine feste Breite.

## 1.0.082 · 2026-12-11 09:35

- Cover-Scan zerlegen: Regler für Farbton (−180° bis +180°) und Sättigung (−100 bis +100 %, −100 % = Graustufen), je Scan, unter Helligkeit und Kontrast. Grautöne bleiben beim Drehen des Farbtons grau, die Helligkeit der Bildpunkte bleibt weitgehend erhalten. „Zurücksetzen“ und „Für alle“ gelten für alle vier Regler.

## 1.0.081 · 2026-12-09 18:24

- Kapitelmarken: Der Mindestabstand zwischen zwei Marken ist jetzt einstellbar (Einstellungen → Kapitelmarken, 0,5 bis 10 s, Vorgabe wie bisher 1,0 s). Weniger als 0,5 s ist nicht sinnvoll: Ein Kapitel beginnt auf der DVD immer am Anfang einer Bildgruppe (VOBU, meist 0,4–0,6 s lang), und Marken in derselben Gruppe werden beim Export zu einem Kapitel. Die Rückfrage „Marke zu nah“ nennt den eingestellten Abstand und zeigt den tatsächlichen auf Hundertstel genau.

## 1.0.080 · 2026-12-09 09:50

- Cover-Scan zerlegen: Regler für Helligkeit und Kontrast (je −50 bis +50 %) je Scan; „Zurücksetzen“ stellt beide auf 0, „Für alle“ übernimmt sie für alle gewählten Scans. Die Vorschau zeigt die Wirkung sofort.
- Cover-Scan zerlegen: „Automatisch verbessern“ (gilt für alle Scans) korrigiert die Tonwerte. Der dunkelste Ton in den beiden Rahmen wird Schwarz, der hellste Weiß (ohne die äußersten 0,5 %). Das hilft vor allem bei flauen oder zu dunklen Scans, die Farben bleiben dabei erhalten. Helligkeit und Kontrast wirken danach zusätzlich.

## 1.0.079 · 2026-12-08 18:03

- Cover-Scan zerlegen: Beim Fassen einer Rahmenkante wurde manchmal der ganze Rahmen verschoben, vor allem an der rechten Kante am Bildrand. Das Ziehen wird erst nach ein paar Pixeln Bewegung gemeldet; bis dahin war der Zeiger schon von der Kante weg in den Rahmen gerutscht. Jetzt zählt die Stelle, an der die Maustaste gedrückt wurde. Kanten am Bildrand lassen sich zusätzlich auch knapp außerhalb des Bildes fassen.

## 1.0.078 · 2026-12-08 17:35

- Cover-Scan zerlegen: Die Vorschau ist etwa 50 % größer (bis 1080 × 630 Punkte; auf kleineren Bildschirmen passt sie sich an), der Dialog entsprechend breiter.
- Cover-Scan zerlegen: Hinweis zum Überschreiben bei genau einem Scan in der Einzahl.

## 1.0.077 · 2026-12-08 16:48

- Cover-Scan zerlegen: Rück- und Vorderseite sind in der Vorschau je mit einem Rahmen markiert (grün hinten, blau vorn). Die Rahmen lassen sich an Kanten und Ecken in der Größe ändern und in der Mitte gefasst verschieben, um den Ausschnitt anzupassen. Außerhalb der Rahmen ist der Scan abgedunkelt. Jeder Rahmen zeigt Zieldatei und Größe der gespeicherten Seite. „Neu erkennen“, „Um 180° drehen“ und „Rücken entfernen“ setzen die Rahmen des angezeigten Scans auf die Erkennung zurück.
- Cover-Scan zerlegen mit mehreren Scans: Mit ‹ und › wird zwischen den Scans geblättert, und jeder Scan behält dabei seine Rahmen. „Diesen Scan zerlegen“ markiert, was beim Speichern zerlegt wird; anfangs sind alle markiert. „n Scans zerlegen“ speichert alle markierten im Hintergrund, angesehene mit ihren Rahmen, die übrigen mit der automatischen Erkennung. Danach zeigt eine Übersicht je Scan das Ergebnis. Das bisherige „Speichern und weiter“ / „Überspringen“ entfällt.

## 1.0.076 · 2026-12-08 16:12

- Cover-Scan zerlegen: Neue Option „Rücken entfernen“ (standardmäßig an). Ist sie aus, wird in der Mitte des Rückens geteilt, und jede Seite behält ihre Hälfte.
- Cover-Scan zerlegen: Im Dateidialog lassen sich mehrere Scans auf einmal wählen. Nach „Speichern“ geht es zum nächsten Scan, „Überspringen“ lässt einen aus. „Alle n speichern“ speichert den angezeigten Scan mit den eingestellten Werten und alle übrigen mit der automatischen Erkennung im Hintergrund, mit Fortschrittsbalken und „Anhalten“. Am Ende zeigt eine Übersicht je Scan, was gespeichert wurde, was übersprungen wurde und welche Fehler es gab.

## 1.0.075 · 2026-12-08 13:48

- Neu: „Cover-Scan zerlegen“ (Bilder-Symbol oben rechts). Ein gescanntes, aufgeklapptes DVD-Cover wird liegend gedreht (hochkant gescannt: im Uhrzeigersinn), vom weißen Scannerrand befreit und am Rücken in Rück- und Vorderseite geteilt. Die Rückenkanten werden über die Farbkanten nahe der Mitte gesucht (sonst nach Maß: 14 von 273 mm) und lassen sich in der Vorschau mit der Maus verschieben; „Um 180° drehen“ hilft, wenn das Cover auf dem Kopf steht. Beide Seiten werden 1000 Pixel breit als JPEG neben dem Scan gespeichert: „Name_a.jpg“ (Vorderseite) und „Name_b.jpg“ (Rückseite).

## 1.0.074 · 2026-12-06 12:17

- Ton nur von einer Seite: „Links auf beide“ / „Rechts auf beide“ gibt es jetzt auch für MPEG-Ton (Layer II, 48 kHz, Stereo). Beim Export wird der Ton mit Decoder und Encoder von Windows bei gleicher Datenrate neu kodiert; jeder Rahmen ersetzt den alten an derselben Stelle, Bild und Ton bleiben auf den Abtastwert genau beisammen.
- Kanal umlegen allgemein: Lag der Kopf eines Tonrahmens genau auf der Grenze zwischen zwei Paketen, blieb dieser Rahmen unverändert (bei MPEG-Ton etwa einer je halbe Sekunde, bei Dolby Digital seltener). Jetzt wird auf den Rest des Kopfes gewartet und jeder Rahmen umgelegt.

## 1.0.073 · 2026-12-03 18:40

- Vorschau: „Ein Schlüsselbild weiter“ (Pfeil rechts neben Abspielen, auch gedrückt gehalten) blieb an manchen Stellen hängen, etwa bei importierten MPEG-Dateien, wenn zwischen zwei Schlüsselbild-Abschnitten ein Bild fehlt. Der Schritt sprang dann immer wieder an denselben Abschnitt zurück. Er geht jetzt nach der Adresstabelle direkt zum nächsten Abschnitt und kommt so immer voran.

## 1.0.072 · 2026-12-02 09:28

- Schnitt „Ausschneiden“: Liegt das Bild in der großen Vorschau im Stück, das entfällt, wird es abgedunkelt und mit „Wird ausgeschnitten“ beschriftet (in „Ganzer Titel“ und „Nur Schnitt“).

## 1.0.071 · 2026-12-01 19:54

- Schnitt „Ausschneiden“: In „Nur Schnitt“ sprang die Vorschau über das markierte Stück hinweg. Nach dem Setzen des Anfangs landete sie dadurch sofort am Titelende, und das Ende ließ sich nicht mehr setzen. „Nur Schnitt“ zeigt beim Ausschneiden jetzt den ganzen Titel mit dem abgedunkelten Stück, beide Marken sind frei setzbar. Das zusammengeführte Ergebnis (vorderer und hinterer Teil nahtlos hintereinander) zeigt „Alle Schnitte“.

## 1.0.070 · 2026-12-01 18:27

- Schnitt „Ausschneiden“: Beim Umschalten eines frisch hinzugefügten Eintrags wurde alles ausgeschnitten (0,0 MB), weil Anfang und Ende schon am Titelanfang und -ende vorbelegt sind. Stehen beide Marken noch am Rand, wird jetzt nichts ausgeschnitten; erst wenn eine Marke versetzt wird, entfällt das Stück dazwischen. Zeitleiste und Hinweistext richten sich danach.

## 1.0.069 · 2026-12-01 17:16

- Schnitt: Statt der Rückfrage aus 1.0.068 gibt es jetzt zwei Schnittmodi, umschaltbar oben im Bereich SCHNITT.
  - „Behalten“ (Standard, wie bisher): Nur das Stück zwischen Anfang und Ende bleibt.
  - „Ausschneiden“: Das Stück zwischen Anfang und Ende entfällt, was davor und danach liegt, wird zusammengeführt. Der Eintrag bleibt ein Eintrag in der Liste und wird auf der DVD und in Dateien ein Titel, ohne zusätzliches Kapitel an der Nahtstelle (außer mit „An Schnitten Kapitelmarken einfügen“).
  - Blenden (bei bildgenauem Schnitt): Ein- und Ausblenden wirken am Anfang und Ende des Ganzen. Im Modus „Ausschneiden“ gibt es zusätzlich eine eigene Blende für die Nahtstelle (Ausblenden davor, Einblenden danach, nach Schwarz oder Weiß, mit eigener Dauer).
  - Vorschau: Die Zeitleiste dunkelt das entfernte Stück ab. „Nur Schnitt“ springt beim Abspielen darüber hinweg, „Alle Schnitte“ spielt beide Teile hintereinander. Die Blenden sind wie in der Ausgabe zu sehen.
  - Kapitelmarken im entfernten Stück entfallen, die danach rücken nach vorn. Länge und Größe in der Liste zählen nur, was bleibt.
  - Szenenerkennung und Teilen an Kapiteln gibt es im Modus „Ausschneiden“ nicht.

## 1.0.068 · 2026-12-01 16:04

- Schnitt: Nach dem Setzen des Endes fragt das Programm, was mit dem markierten Bereich geschehen soll (über die Stecknadel neben „Ende“ und über das Kontextmenü der Zeitleiste).
  - „Neuer Titel“ (Standard, auch mit Esc): Nur der Bereich bleibt, wie bisher.
  - „Ausschneiden“: Der Bereich entfällt. Liegt davor und danach noch etwas, wird der Eintrag in zwei Teile geteilt. Sie laufen auf der DVD und in Dateien als ein Titel nahtlos durch, ohne zusätzliches Kapitel an der Schnittstelle (außer mit „An Schnitten Kapitelmarken einfügen“). Liegt der Bereich am Anfang oder Ende, wird der Eintrag nur gekürzt.
  - Was vor dem Setzen des Anfangs schon weggeschnitten war, bleibt weggeschnitten. Blenden bleiben am äußeren Anfang und Ende.
  - Der zweite Teil steht in der Liste als „Fortsetzung“. Verschieben oder Kopieren hebt die Verbindung auf; dann ist er wieder ein eigener Titel.
  - Export als Einzeldateien: Beide Teile kommen in eine Datei.

## 1.0.067 · 2026-12-01 11:20

- MKV öffnen: Neben VOB- und MPEG-Dateien lassen sich jetzt MKV-Dateien mit MPEG-2-Bild öffnen (Dateiauswahl, Ziehen, „Öffnen mit“, auch mehrere zusammen), z. B. die vom DVDmanager selbst erzeugten oder von MakeMKV. Sie werden wie VOB/MPEG ohne Neukodierung umgepackt; danach gehen Vorschau, Schnitt, Szenen und alle Ausgaben wie bei einer DVD.
  - Übernommen werden das Bild, Ton in Dolby Digital, MPEG und PCM (48/96 kHz, 16/24 Bit; bis 8 Spuren) und die Kapitel der Datei. DTS, AAC und andere Tonformate sowie Untertitel entfallen.
  - MKV-Dateien ohne MPEG-2-Bild (z. B. H.264) werden mit einer Meldung abgelehnt, die das gefundene Bildformat nennt.
  - Umgepackte Einzeldateien haben jetzt Kapitel, wenn die Quelle welche hat (je Kapitel eine Zelle).
- Zwischenspeicher der Importe: Beim Aufräumen bleiben Importe der letzten zehn Minuten stehen, damit ein zweites Fenster (oder ein gleichzeitiger Import) nicht den Ordner des anderen löscht.

## 1.0.066 · 2026-12-01 11:02

- Kapitelmarken: Landet eine neue oder verschobene Marke weniger als eine Sekunde neben einer vorhandenen, fragt ein Dialog nach („Marke zu nah an einer vorhandenen“) und nennt beide Zeiten und den Abstand. „Vorhandene ersetzen“ setzt die neue Marke an Stelle der alten, „Vorhandene belassen“ (auch Esc) ändert nichts und hebt die vorhandene Marke hervor. Bisher wurde die neue Marke stillschweigend verworfen.

## 1.0.065 · 2026-12-01 10:47

- Kapitelmarken: Die zuletzt gesetzte Marke ist in der Liste hervorgehoben (Rahmen und farbige Zeit), und die Liste rollt zu ihr. Das gilt für „Marke hier“, „Neu: Marke hier“ und für eine Marke, die mit den Pfeilen oder „Auf die Stelle der Vorschau setzen“ verschoben wurde; nach dem Einsortieren bleibt sie markiert. Fällt die neue Marke auf eine schon vorhandene (weniger als eine Sekunde Abstand), wird diese markiert. „Verteilen“ hebt die Markierung auf.

## 1.0.064 · 2026-11-29 18:10

- Tonversatz: Unter den Tonspuren eines Titels bzw. Eintrags steht jetzt „Versatz“ mit Zahlenfeld (ms, eintippen oder ziehen), Schieber von −1000 bis +1000 ms und Knopf zum Zurücksetzen. Positiv: Ton kommt später als das Bild, negativ: früher. Gilt für alle Tonspuren des Titels und wird im Projekt gespeichert.
  - Vorschau: sofort hörbar, auch während der Wiedergabe. Die Vorschau dekodiert dafür etwa eine Sekunde voraus.
  - Export (ganze DVD, neu zusammengestellt, Einzeldatei): Nur die Zeitstempel der Tonpakete werden verschoben, nichts wird neu kodiert. Eine Ton-Blende folgt dabei dem Bild.

## 1.0.063 · 2026-11-24 16:52

- Vorschau „Ganzer Titel“: Die Blende des gewählten Eintrags wirkt nur noch innerhalb seines Schnitts. Bisher blieb das Bild vor dem Schnittanfang bzw. hinter dem Schnittende ganz schwarz (oder weiß), mit „Ton mitblenden“ auch stumm, sodass es aussah, als bliebe die Wiedergabe stehen. „Nur Schnitt“, „Alle Schnitte“ und der Export sind unverändert.

## 1.0.062 · 2026-11-24 13:55

- Blenden: Ein- und Ausblenden haben jetzt jeweils eine eigene Dauer (0,2 bis 5 s). Das Feld steht direkt rechts neben der jeweiligen Blendenart und erscheint nur, wenn dort eine Blende gewählt ist; die gemeinsame Zeile „Dauer“ entfällt. Ältere Projekte behalten ihre bisherige Dauer für beide Blenden. „Für alle Einträge übernehmen“ überträgt beide Zeiten.

## 1.0.061 · 2026-11-24 11:33

- Szenen erkennen: Unter jedem Vorschaubild liegt jetzt ein Schieber, mit dem man durch die ganze Szene fahren kann; rechts neben dem Namen steht die Stelle in der Szene. Das Mausrad über Bild oder Schieber fährt ebenfalls durch die Szene (je Rastung etwa ein Vierzigstel der Szene, mindestens ein Bild, höchstens zwei Sekunden; mit Umschalt genau ein Bild), die Liste rollt dabei nicht mit. Ein Hintergrund-Thread dekodiert immer nur die zuletzt gewünschte Stelle, so bleibt das Schieben auch vom DVD-Laufwerk flüssig. Die Endlosschleife beim Darüberfahren entfällt; ein Klick aufs Bild wählt die Szene wie bisher.

## 1.0.060 · 2026-11-23 18:08

- Kamerawinkel wählen: Hat ein Titel mehrere Winkel, zeigen seine Einstellungen über TON den Abschnitt „KAMERAWINKEL“ mit „Winkel 1“, „Winkel 2“ usw. Die Wahl gilt je Titel bzw. Eintrag und wird im Projekt gespeichert.
  - Vorschau, Zeitleiste und Szenen-Erkennung zeigen den gewählten Winkel.
  - Neu zusammenstellen und Export als Datei: Nur der gewählte Winkel kommt in die Ausgabe.
  - Ganze DVD kopieren: Alle Winkel bleiben erhalten; die Wahl gilt dort nur für die Vorschau.
  - Hat ein Abschnitt des Titels weniger Winkel als gewählt, gilt dort der erste.

## 1.0.059 · 2026-11-23 17:37

- Vorschau bei DVDs mit mehreren Kamerawinkeln: Das Bild sprang ständig ein Stück zurück. Die Stücke der Winkel liegen auf der DVD abwechselnd hintereinander (je etwa eine Sekunde), die Vorschau las den Bereich am Stück und zeigte so abwechselnd Winkel 1 und Winkel 2 derselben Stelle. Jetzt liest sie wie der Export nur die Stücke des ersten Winkels laut Zelladresstabelle. Das gilt auch für Sprünge in der Zeitleiste, Standbilder und den Lautstärkeverlauf. Gemessen an einer DVD mit zwei Winkeln: vorher 96 Rücksprünge in den ersten 400 VOBUs, jetzt keiner.
- Neu: `tests/probe.rs`, eine Untersuchung echter DVDs von Hand (`DVDMANAGER_PROBE=Laufwerk`).

## 1.0.058 · 2026-11-22 11:35

- „Seiten“ (Ton auf beide Seiten legen) gilt jetzt für jeden Titel bzw. Eintrag getrennt statt für alle zugleich. Die Einstellung steht bei den übrigen Einstellungen des Titels (Bild, Tonspuren, Untertitel) und wird mit ihnen gespeichert; neue Einträge aus einem Titel übernehmen sie.
  - Vorschau: Es gilt die Einstellung des gezeigten Titels.
  - Export: Beim Schreiben merkt sich der Export, ab welcher Stelle welcher Titel liegt; umgelegt wird nur dort. Bei Dolby Digital läuft die Spur dabei ohne Unterbrechung durch Decoder und Encoder, ersetzt werden nur die Rahmen der gewählten Titel, der Rest bleibt Byte für Byte gleich.
  - Projekte aus 1.0.057 werden übernommen: Die damals gemeinsame Einstellung geht an alle Titel und Einträge des Projekts.

## 1.0.057 · 2026-11-22 10:09

- Ton nur von einer Seite: Unter jeder Stereo-Tonspur (Dolby Digital oder LPCM) gibt es jetzt „Seiten“ mit „Wie auf der DVD“, „Links auf beide“ und „Rechts auf beide“. Die Einstellung gilt für die Spur in allen Titeln und wird im Projekt gespeichert.
  - Vorschau: sofort hörbar, ohne Neuladen.
  - Export (alle Ausgabearten): Nach dem Schreiben wird der Ton dieser Spur in den fertigen Dateien umgelegt. LPCM wird direkt kopiert. Dolby Digital wird mit dem Windows-Decoder dekodiert und mit dem Windows-Encoder in gleicher Datenrate neu kodiert; jeder Rahmen bleibt gleich groß und ersetzt den alten an derselben Stelle, Pakete, Zeitstempel und Navigation bleiben unberührt. Die Laufzeit von Decoder und Encoder (288 Abtastwerte) wird ausgeglichen, der Ton liegt abtastgenau wie vorher. Die Dialognormierung des Originals bleibt erhalten.
  - MPEG-Ton lässt sich so nicht neu kodieren und bleibt; die Rückmeldung nennt das.

## 1.0.056 · 2026-11-19 17:05

- Fortschritt beim Export stimmt wieder, wenn mehrere Abschnitte aus einem langen Titel ausgegeben werden: Jeder Abschnitt zählte bisher mit dem ganzen Titel, bei zehn Abschnitten stand die Anzeige so nur bei etwa einem Zehntel des wahren Werts. Jetzt zählt jeder nur mit seinem eigenen Stück, und nach jedem Abschnitt springt die Anzeige genau auf dessen Anteil.
- Restzeit im Export-Fenster: Sie richtet sich jetzt nach dem Tempo der letzten Minute statt nach dem Durchschnitt seit Beginn und erscheint schon nach wenigen Sekunden (vorher erst ab 2 %). Bis dahin steht dort „Restzeit wird ermittelt …“.

## 1.0.055 · 2026-11-19 13:45

- Schnellerer Export von DVD-Laufwerk (und überhaupt bei Schnitten):
  - Liegt der Schnittanfang mitten in einer langen Zelle, sucht der Export die Stelle jetzt über die VOBU-Adresstabelle mit wenigen Lesezugriffen und beginnt dort. Bisher las er die Zelle ab ihrem Anfang durch und verwarf alles bis zum Schnitt; bei einem Schnitt nach 50 Minuten waren das fast 2 GB, auf einem DVD-Laufwerk mehrere Minuten. Gemessen: ein Abschnitt von zehn Minuten in 26 statt 53 Sekunden, mit voller Laufwerksgeschwindigkeit ab der ersten Sekunde.
  - Während ein Export (oder die Warteschlange) läuft, warten Lautstärkeverlauf und Standbilder der Zeitleiste und lesen erst danach weiter. Liefen sie gleichzeitig, sprang der Lesekopf ständig hin und her; gemessen fiel der Export dabei von 26 auf 2,4 MB/s.

## 1.0.054 · 2026-11-19 12:42

- Klick auf die Zeitleiste während der Wiedergabe: Das Bild zitterte kurz zurück und vor. Beim Drücken sprang die Vorschau zum Schlüsselbild vor der Stelle und lief von dort an, beim Loslassen sprang sie ein zweites Mal an dieselbe Stelle, inzwischen aber schon um die Klickdauer weitergelaufen. Jetzt springt sie bei laufender Wiedergabe gleich beim Drücken bildgenau und beim Loslassen nicht noch einmal. Gilt für die schmale und die zoombare Zeitleiste; angehalten bleibt alles wie bisher.

## 1.0.053 · 2026-11-19 12:19

- Zusammenführen blieb oft grau, obwohl die markierten Titel lückenlos aus einem Titel geschnitten waren. Das Menü zählte die markierten Einträge gegen eine falsche Zahl (die der Kapitelteile des angeklickten Eintrags) und verwarf dabei die hinteren. Jetzt werden alle markierten berücksichtigt. Der Menüpunkt heißt „x gewählte Titel zu einem zusammenführen“.

## 1.0.052 · 2026-11-19 11:57

- Einträge zusammenführen: Mehrere Einträge in „Neue DVD“ markieren (Strg- oder Umschalt-Klick), Rechtsklick, „… zu einem zusammenführen“. Das geht für Teile desselben Titels, die lückenlos aneinander anschließen, etwa nach „An Kapiteln in Einträge teilen“ oder bei einzeln hinzugefügten Kapiteln; die Reihenfolge in der Liste spielt keine Rolle. Der neue Eintrag steht an der Stelle des ersten markierten, übernimmt dessen Einstellungen und Einblende, die Ausblende des letzten Teils und den Namen ohne „– Teil n“. Die Nahtstellen werden Kapitelmarken (liegen sie auf Kapiteln der DVD, bleiben einfach deren Kapitel). Strg+Z holt die Teile zurück. Bei verschiedenen Titeln oder einer Lücke bleibt der Menüpunkt grau und nennt den Grund.

## 1.0.051 · 2026-11-19 11:11

- MKV mit allen Spuren: Der MKV-Export übernimmt jetzt alle in den Einträgen angehakten Tonspuren und die DVD-Untertitel (als VobSub, mit Bildgröße und Farbpalette der DVD), jeweils mit Sprache und Namen („Deutsch“, „Englisch“). Die erste Tonspur ist voreingestellt, Untertitel sind zuschaltbar. Die Auswahl einer einzelnen Tonspur gibt es nur noch bei MPEG-2.
- Namensvorlage beim Export als Einzeldateien: Ein Feld „Dateinamen“ mit Platzhaltern {Name} (Titelname), {Nr} (laufende Nummer, zweistellig) und {DVD} (Name der DVD bzw. Datei), z. B. „Serie S01E{Nr} - {Name}“. Bei {Nr} lässt sich die erste Nummer einstellen; gezählt werden nur die gewählten Titel. Der Zusatz „_Neu“ kommt weiterhin ans Ende. Die Vorlage bleibt gespeichert.
- Neu: „Datei prüfen“ (Stethoskop oben rechts). Untersucht VOB- und MPEG-Dateien und meldet mit Zeitangaben: Ton oder Bild kommt zu spät beim Player an (dort stocken Player), verfälschte AC3-Rahmen (Prüfsumme), zerrissene Tonrahmen, Zeitsprünge im Ton und eine rückwärts laufende Systemuhr. Eine 21-Minuten-Folge ist in etwa einer Sekunde geprüft.
- Umpacken von VOB-/MPEG-Dateien: Beginnt der Ton erst deutlich nach dem Bild, wartet das Umpacken jetzt auch am Dateianfang auf ihn; bisher kam er dort zu spät an.

## 1.0.050 · 2026-11-18 10:04

- Umpacken von VOB-/MPEG-Dateien: Der Ton kommt jetzt gleichmäßig 120 ms vor seiner Abspielzeit beim Player an, wie auf gekauften DVDs (dort etwa 100 ms). In 1.0.049 waren es über 260 ms, was den kleinen Tonpuffer mancher Hardware-Player überfüllen kann. Dafür läuft die Systemuhr einer VOBU jetzt gleichmäßig über ihre ganze Dauer, statt am Anfang gedrängt; das Bild kommt 200–260 ms vor seiner Dekodierzeit. Gemessen an einer echten Folge mit zwei Tonspuren: beide Spuren 117–120 ms, nirgends zu spät. Umgepackte Kopien im Zwischenspeicher werden dafür einmal neu angelegt.

## 1.0.049 · 2026-11-18 09:35

- Hänger im Ton bei geöffneten VOB-/MPEG-Dateien behoben: Beim Umpacken kam bei Dateien mit mehreren Tonspuren die zweite Spur fast durchgehend zu spät beim Player an (bis zu 0,2 s nach ihrer Abspielzeit), die erste nur knapp rechtzeitig. Player stockten dann, vor allem auf der zweiten Spur, und der Export übernahm das. Ursache: Der Ton liegt in vielen Quellen ein Stück hinter dem Bild und landete in der nächsten VOBU, dort zudem Spur für Spur statt nach Zeit einsortiert. Jetzt wartet das Umpacken, bis der Ton einer Bildgruppe gelesen ist, verzahnt alle Spuren nach Zeit und hält mindestens 100 ms Vorlauf ein (gemessen an einer echten Folge: jetzt über 260 ms auf beiden Spuren). Alte umgepackte Kopien im Zwischenspeicher werden dafür einmal neu angelegt; bereits exportierte Dateien bitte neu exportieren.

## 1.0.048 · 2026-11-17 17:37

- Mehrere VOB-/MPEG-Dateien auf einmal öffnen: Im Dialog „VOB-/MPEG-Datei“ lassen sich jetzt mehrere Dateien wählen (auch per Ziehen ins Fenster oder „Öffnen mit“). Sie werden zusammen wie eine DVD geöffnet, jede Datei als eigener Titel in der Reihenfolge der Dateinamen. Die Einträge in „Neue DVD“ und die Titel links heißen wie die Dateien; oben steht „3 Dateien“. Projekte merken sich alle Dateien, auch in der Warteschlange.
- Export als Einzeldateien: Neue Option „Zusatz an die Dateinamen hängen“ mit änderbarem Text (Vorgabe „_Neu“). Aus „Hochzeit“ wird so „Hochzeit_Neu.mkv“, und der Export kann neben den gleichnamigen Quelldateien liegen. Die Einstellung bleibt gespeichert. Bei zusammen geöffneten Dateien ist „Jeden Titel als eigene Datei speichern“ gleich angehakt.

## 1.0.047 · 2026-11-17 17:01

- Geöffnete Dateien sind gegen Löschen gesperrt. Solange eine DVD, ein ISO-Abbild oder eine Videodatei geöffnet ist (auch während die Warteschlange sie abarbeitet), lassen sich ihre Dateien im Explorer nicht löschen, umbenennen oder verschieben; Windows meldet dann „Die Datei ist in einem anderen Programm geöffnet“. Gleiches gilt für die geöffnete Projektdatei, die sich weiterhin speichern lässt. Nach dem Schließen oder Beenden ist alles wieder frei. Eingelegte DVDs im Laufwerk werden nicht gesperrt, damit sie sich auswerfen lassen.

## 1.0.046 · 2026-11-17 16:32

- ISO-Abbilder mit einer VOB-Datei von genau 1 GiB werden wieder vollständig gelesen. Manche Brennprogramme tragen diese Länge so ein, dass sie in die Typ-Bits des UDF-Eintrags überläuft. Die Datei (z. B. VTS_01_2.VOB) galt dann als leer und fehlte, alle folgenden Teile rutschten um 1 GiB nach vorn. In der Vorschau sprang der Zeitmarker dadurch plötzlich zurück und das Bild lief im Zeitraffer; auch ein Backup aus so einem Abbild war unvollständig.

## 1.0.045 · 2026-11-17 11:35

- Wechsel zu „Alle Schnitte“ springt nicht mehr an den Anfang des Schnitts. Liegt das gezeigte Bild im Schnitt des Eintrags, läuft die Wiedergabe einfach weiter, wie beim Wechsel zu „Ganzer Titel“. Nur wenn das Bild außerhalb des Schnitts steht, geht es am Schnittanfang weiter, laufend oder angehalten wie zuvor.

## 1.0.044 · 2026-11-17 11:23

- Zoombare Zeitleiste bei „Alle Schnitte“: Sie zeigt jetzt alle Einträge der neuen DVD hintereinander, mit Standbildern, Tonspur und einer Zeitskala über die ganze Länge, so wie die schmale Leiste. Bisher zeigte sie wie bei „Nur Schnitt“ nur den gerade laufenden Eintrag. Grüne Linien markieren die Übergänge zwischen den Einträgen, ein farbiger Streifen den laufenden Eintrag. Klicken springt an die Stelle, auch in einen anderen Eintrag. Beim Darüberfahren steht der Eintrag dabei. Das Kontextmenü setzt Schnittmarken im Eintrag unter dem Zeiger.

## 1.0.043 · 2026-11-17 10:46

- Vorschau-Ton ohne Knacken: Die Zeit jedes Tonstücks wird je Bildgruppe aus der Zellzeit der DVD abgeleitet, und die ist nur bildgenau (bei NTSC zusätzlich gerundet). Weicht sie um ein paar Millisekunden ab, schob die Vorschau eine winzige Stille ein oder übersprang Abtastwerte, was als Knacken zu hören war. Stücke, die bis auf 45 ms an das vorige anschließen, laufen jetzt nahtlos weiter. Echte Sprünge (Schnitte, Springen in der Zeitleiste) bleiben Sprünge. Die Ausgabe war davon nie betroffen.

## 1.0.042 · 2026-11-17 10:32

- Kapitelmarken zeigen jetzt nur, was zum gewählten Eintrag gehört. „Kapitel bearbeiten“ übernimmt nur die DVD-Kapitel im geschnittenen Bereich, nicht mehr alle Kapitel des ursprünglichen Titels. Bei einem ausgeschnittenen Teil beginnst du so mit einer leeren oder passenden Liste und kannst eigene Marken ergänzen.
- Die Markenliste blendet Marken außerhalb des Schnitts aus. Darunter steht, wie viele das sind. Sie kommen wieder, wenn du den Schnitt vergrößerst.
- Der Hinweis zu den DVD-Kapiteln nennt die Zahl im Schnitt („Im Schnitt liegen 2 Kapitel der DVD …“).
- „Marke hier“ und „Neu: Marke hier“ sind nur aktiv, wenn die Vorschau im Schnitt steht. Verschieben mit den Pfeilen oder der Stecknadel hält die Marke im Schnitt.

## 1.0.041 · 2026-11-17 10:18

- Behoben: „Neu: Marke hier“ war bei schmalerem Fenster nicht zu sehen. Einige Zeilen im Bereich rechts waren breiter als die Spalte, dadurch ragte die ganze Spalte aus dem Fenster und Knöpfe am rechten Rand wurden abgeschnitten. Die Zeilen für Schnitt und Kapitelmarken sind jetzt kompakter, und Knopfreihen brechen um, statt abgeschnitten zu werden.
- „Marke hier“ und die Marken-Knöpfe beim Schnitt sind jetzt auch nutzbar, während das nächste Vorschaubild noch lädt (nach einem Sprung oder Neuladen). Sie nehmen dann die angesteuerte Stelle. Der Knopf „Auf die Stelle der Vorschau setzen“ in der Markenliste bleibt immer sichtbar und ist höchstens ausgegraut.
- Neu: „An Kapiteln in Einträge teilen“ unter den Kapitelmarken und im Kontextmenü der Liste. Der Eintrag wird an jedem Kapitelanfang im geschnittenen Bereich geteilt, mit deinen eigenen Kapitelmarken oder sonst den Kapiteln der DVD. Schnitt und Einstellungen bleiben erhalten. Die Einblende bekommt der erste Teil, die Ausblende der letzte, und ein eigener Name wird durchnummeriert („Name – Teil 1“ …).
- Entfernt: „Am Schnitt in Einträge teilen“ und „In … Einzeltitel zerlegen“. Beides geht jetzt über „An Kapiteln in Einträge teilen“.

## 1.0.040 · 2026-11-16 17:06

- Neu: „Am Schnitt in Einträge teilen“ im Bereich Schnitt und im Kontextmenü der Liste. Was vor der Anfangsmarke und nach der Endmarke liegt, wird je ein eigener Eintrag davor und dahinter. Aus einem Titel mit beiden Marken werden so drei Einträge. Der mittlere behält Schnitt, Namen, Blenden und Kapitelmarken und bleibt ausgewählt. Ist nur eine Marke gesetzt, entstehen zwei Einträge.

## 1.0.039 · 2026-11-15 18:03

- „Alle Schnitte abspielen“ über der Liste der neuen DVD spielt jetzt nicht mehr alles von vorn bis hinten, sondern geht die Schnitte durch: Die Vorschau springt kurz vor jeden Schnitt, spielt ihn bis kurz danach ab und springt dann zum nächsten. Dazu gehören der Anfang des ersten Eintrags (wenn er geschnitten ist), jeder Übergang zwischen zwei Einträgen und das Ende des letzten Eintrags (wenn es geschnitten ist). Liegen zwei Stellen dicht beieinander, laufen sie in einem Stück durch. Ohne Schnitte läuft alles wie bisher von vorn bis hinten.

## 1.0.038 · 2026-11-15 12:12

- Die Titelliste im Export sieht jetzt immer gleich aus, mit Standbildern von Anfang und Ende, Unterzeile und Größe. Mit „Jeden Titel als eigene Datei speichern“ steht in jeder Zeile statt des Namens ein Eingabefeld für den Dateinamen. Ohne die Option bleibt der Name fest.

## 1.0.037 · 2026-11-15 11:58

- Lange Titelnamen werden in der Liste „Neue DVD“ und in der Titelliste des Exports sauber mit „…“ gekürzt statt mitten im Buchstaben abgeschnitten. Der volle Name erscheint, wenn die Maus über der Zeile steht.
- Export als VOB, MPEG-2 oder MKV mit nur einem Titel: Auch hier gibt es jetzt die Option „Titel einzeln speichern, Dateiname aus der Liste“. Mit Häkchen wird der Name aus der Titelliste zum Dateinamen, ohne Häkchen gilt wie bisher der Dateiname im Pfad oben.
- „1 Datei“ statt „1 Dateien“ in der Dateiübersicht des Exports.

## 1.0.036 · 2026-11-15 11:37

- Einträge der Liste „Neue DVD“ lassen sich umbenennen: Doppelklick auf den Eintrag, F2 oder „Umbenennen“ im Kontextmenü. Enter oder ein Klick daneben übernimmt den Namen, Esc bricht ab, ein leeres Feld stellt „Titel …“ wieder her. Der Name gilt auch beim Export (Titelliste und Dateinamen der Einzeldateien).

## 1.0.035 · 2026-11-15 10:04

- Export als eine Datei: Die Titelliste zeigt jede Zeile wie die Liste „Neue DVD“, mit Standbildern von Anfang und Ende (bei geschnittenen Einträgen von Schnittanfang und -ende), Name, Kapiteln bzw. Schnittlänge und Größe. Ein Klick auf die Zeile setzt oder entfernt das Häkchen. Bei „Ganze DVD“ stehen dort die Titel der DVD mit Länge und Kapiteln. Mit „Jeden Titel als eigene Datei speichern“ bleiben die Namensfelder wie bisher.

## 1.0.034 · 2026-11-14 18:32

- „Titel dieser DVD“ steht jetzt in der Reihenfolge der DVD (Titel 1, 2, 3 …). Bisher stand der längste Titel als vermeintlicher Hauptfilm ganz oben, was bei DVDs mit mehreren gleich langen Teilen wie eine falsche Reihenfolge aussah. Intern bleibt die Reihenfolge gleich, gespeicherte Projekte passen also weiter.

## 1.0.033 · 2026-11-14 18:11

- Export als Datei: Ohne „Jeden Titel als eigene Datei speichern“ zeigt die Liste nur noch Häkchen mit dem Titelnamen als Text, ohne Namensfelder. Die Namen werden nur für Einzeldateien gebraucht; mit der Option erscheinen die Felder wie bisher.

## 1.0.032 · 2026-11-14 17:57

- Zwischenablage: Einfügen (Strg+V), Kopieren (Strg+C) und Ausschneiden (Strg+X) funktionieren jetzt in allen Textfeldern, etwa bei den Titelnamen im Export. Die Anbindung an die Windows-Zwischenablage war bisher nicht eingebaut.

## 1.0.031 · 2026-11-14 17:39

- Zeitleiste: Die Standbilder liegen jetzt bei jeder Zoomstufe lückenlos nebeneinander. Bisher standen sie auf festen Zeitabständen, so dass je nach Zoom fast eine Kachel breite Lücken blieben. Jetzt zeigt jede Kachel das Bild an ihrem Anfang (auf ein feines Zeitraster gerundet, damit schon fertige Bilder beim Zoomen weiterverwendet werden). Solange ein Bild noch fehlt, steht dort etwas abgedunkelt ein fertiges Bild aus der Nähe statt einer leeren Fläche.

## 1.0.030 · 2026-11-14 17:17

- Tonspur in der Zeitleiste deutlicher: Bisher war sie logarithmisch (in dB) dargestellt, bei Filmton sah das fast überall gleich hoch aus wie eine breite Linie. Jetzt:
  - linear und auf den lautesten Ausschlag des Titels bezogen, so dass leise und laute Stellen klar unterschiedlich hoch sind;
  - außen hell der Spitzenpegel, innen kräftig der mittlere Pegel (RMS), der zeigt, wie laut es tatsächlich ist; Dialoge, Musik und Pausen heben sich so voneinander ab;
  - das Band ist höher (56 statt 36 Bildpunkte).

## 1.0.029 · 2026-11-14 17:08

- Tonspur in der Zeitleiste: Unter den Standbildern zeigt ein Band den Lautstärkeverlauf der Tonspur, die auch die Vorschau abspielt (Spitzenpegel von −48 dB bis 0 dB, um die Mittellinie gespiegelt). Pausen und Szenenwechsel sind so beim Schneiden gut zu erkennen.
  - Ein- und ausschalten mit dem Knopf „Tonspur“ in der Werkzeugzeile der Zeitleiste; die Wahl bleibt gespeichert.
  - Für den Verlauf wird der Titel einmal im Hintergrund ganz gelesen. Bis er fertig ist, füllt sich das Band von links, und rechts steht der Fortschritt. Das Ergebnis bleibt für die zuletzt gezeigten Titel erhalten.
  - Weggeschnittene Bereiche sind auch in der Tonspur abgedunkelt.

## 1.0.028 · 2026-11-14 16:56

- Die zoombare Zeitleiste steht jetzt direkt unter dem Vorschaubild, an Stelle der schmalen Leiste. Der Knopf „Zeitleiste“ schaltet zwischen beiden um, es ist immer nur eine zu sehen; die Wahl bleibt gespeichert. Beim Ziehen in der Zeitleiste zeigt die Zeitangabe die Stelle unter dem Zeiger.

## 1.0.027 · 2026-11-14 16:44

- Zoombare Zeitleiste mit Standbildern unter der Vorschau, zum genauen Setzen von Schnitten:
  - Oben eine Zeitskala, darunter eine Reihe kleiner Standbilder der jeweiligen Stellen. Abspielposition, Schnittmarken (grün, Weggeschnittenes abgedunkelt) und Kapitelmarken liegen darüber.
  - Zoomen mit dem Mausrad (um die Mausposition), mit dem Schieberegler oder mit Lupe +/−, bis hin zu einzelnen Bildern. Der Knopf daneben zeigt wieder die ganze Länge.
  - Verschieben mit Umschalt+Mausrad, mit der mittleren Maustaste oder mit dem Rollbalken darunter. Beim Abspielen folgt der Ausschnitt der Abspielposition.
  - Klicken oder Ziehen setzt die Abspielposition, beim Loslassen bildgenau. Der Rechtsklick setzt wie auf der schmalen Leiste Schnittanfang oder -ende an dieser Stelle.
  - Die Standbilder entstehen im Hintergrund, die nächstgelegenen zuerst, und bleiben zwischengespeichert. Ihre Abstände verdoppeln bzw. halbieren sich beim Zoomen, damit schon fertige Bilder wiederverwendet werden.
  - Ein- und ausklappen mit dem Knopf „Zeitleiste“ unter der Vorschau; die Wahl bleibt gespeichert. Die bisherige schmale Leiste bleibt unverändert als Übersicht erhalten.

## 1.0.026 · 2026-11-14 12:51

- Schnelleres Einlesen einer DVD:
  - Die Titel-Vorschaubilder im Ladefenster entfallen. Sie haben parallel zur Analyse an ganz anderen Stellen der DVD gelesen und den Lesekopf ständig springen lassen.
  - Der eigene Durchgang zur Kopierschutz-Prüfung vor der Analyse entfällt. Die Analyse erkennt den Kopierschutz selbst, die DVD wird also nur noch einmal abgefahren.
  - Die Schnellanalyse nimmt weniger Stichproben: Der größte Titelbereich bekommt weiter 24, kleinere entsprechend weniger, Menüs 4 statt 8. Bei einer Test-DVD mit 44 Titelsets sind das rund 320 statt 860 Lesezugriffe, bei praktisch gleichen Größenangaben.
  - Dadurch kommt auch das mitlaufende Bild früher. Der Fortschrittsbalken zählt jetzt die tatsächlichen Lesezugriffe und läuft dadurch gleichmäßiger.

## 1.0.025 · 2026-11-14 12:30

- Mitlaufendes Vorschaubild: Beim Einlesen einer DVD, eines Ordners oder einer VOB-/MPEG-Datei und beim Export zeigt ein kleines Bild die Stelle, die gerade verarbeitet wird. Es aktualisiert sich etwa jede Sekunde. Eingeschaltet wird es mit dem Knopf „Bild anzeigen“ im jeweiligen Fenster; standardmäßig ist es aus, und die Wahl bleibt fürs nächste Mal gespeichert. Ausgeschaltet kostet es keine Rechenzeit.

## 1.0.024 · 2026-11-14 11:17

- Dateiendung für MPEG-2: Neben .mpg und .MPG stehen jetzt auch .mpeg und .MPEG zur Wahl (Einstellungen → Export). Eine eingetippte .mpg- oder .mpeg-Endung wird passend ersetzt, statt eine zweite anzuhängen.

## 1.0.023 · 2026-11-14 11:08

- Neue Einstellung „Dateiendung beim Export“ (Einstellungen → Export): Für VOB, MPEG-2 und MKV getrennt wählbar, ob die Endung klein (.vob, .mpg, .mkv) oder groß (.VOB, .MPG, .MKV) geschrieben wird. Gilt für einzelne Dateien und für den Export als Einzeldateien; eine eingetippte Endung wird entsprechend angepasst.
- Überschreibt man eine Datei, deren Name sich nur in Groß-/Kleinschreibung unterscheidet (film.vob → film.VOB), gilt jetzt die neue Schreibweise. Windows hätte sonst den alten Namen behalten.
- Der Abschnitt „Backup“ in den Einstellungen heißt jetzt „Export“.

## 1.0.022 · 2026-11-14 10:48

- Export: „Brennen“ ist keine eigene Ausgabe mehr, sondern die Option „Danach brennen“ beim ISO-Abbild.
- Export als Einzeldateien: Bei VOB, MPEG-2 und MKV mit mehreren Titeln speichert „Jeden Titel als eigene Datei speichern“ jeden gewählten Titel in eine eigene Datei im gewählten Ordner. Dateiname ist der Name des Titels in der Liste darunter; gleiche Namen werden durchnummeriert. Die Tiefenanalyse läuft nur einmal, „Zur Warteschlange“ legt je Datei einen Eintrag an. Bei Abbruch bleiben schon fertige Dateien erhalten.
- Die Namen in der Titelliste des Export-Dialogs lassen sich ändern. Beim Neu-Zusammenstellen bleibt der Name am Eintrag, wird im Projekt gespeichert und erscheint auch in der Liste „Neue DVD“.
- Neue Einstellungen unter „Vorschau“: „Vorschaubilder der Einträge dauerhaft abspielen“ lässt die kleinen Anfangs- und Endbilder in „Neue DVD“ ohne Maus als Schleife laufen, „Länge der Schleife“ stellt die Sekunden ein (gilt auch beim Überfahren mit der Maus). Liegt die Quelle auf einer DVD im Laufwerk, laufen die Schleifen nur beim Überfahren mit der Maus.

## 1.0.021 · 2026-11-13 12:04

- „Titel bei Klicken automatisch abspielen“ gilt jetzt auch für die Liste „Neue DVD“: Ein Klick auf einen hinzugefügten, geschnittenen oder zerlegten Eintrag spielt ihn gleich ab dem Schnittanfang ab. Strg+Klick und Umschalt+Klick (Mehrfachauswahl) starten nichts.

## 1.0.020 · 2026-11-13 11:48

- Neue Einstellung „Titel bei Klicken automatisch abspielen“ (Einstellungen → Vorschau): Ein Klick auf einen Titel in der Liste links lädt ihn und spielt ihn sofort ab, mit Ton. Gilt für die Titelliste bei „Neu zusammenstellen“ und bei „Ganze DVD“. Standardmäßig aus.

## 1.0.019 · 2026-11-13 10:15

- Startseite: „Mehrere DVDs nacheinander“ heißt jetzt „Warteschlange abarbeiten“.
- Exportierte Dateien behalten den Namen der Quelle und bekommen nur „_converted“ angehängt: Aus Test.vob wird Test_converted.vob (bisher „Test (klein).vob“). Punkte, Klammern und andere in Windows erlaubte Zeichen bleiben im Namen erhalten. Gilt auch für ISO, DVD-Ordner, MPEG, MKV und die Warteschlange.

## 1.0.018 · 2026-11-12 09:40

- Neue Ausgabe „MKV“ im Export: Bild und eine Tonspur wie bei MPEG-2, ohne Neukodierung, aber als Matroska-Datei mit Kapiteln. VLC, Kodi und viele Fernseher zeigen die Kapitel an. Mit „An Schnitten Kapitelmarken einfügen“ beginnt an jedem Schnitt ein Kapitel, dazu kommen eigene Marken bzw. die Kapitel der DVD. VOB- und MPEG-Dateien können grundsätzlich keine Kapitel enthalten.
- „An Schnitten Kapitelmarken einfügen“ ist jetzt sichtbar: In „Alle Schnitte“ zeigt die Zeitleiste die Übergänge als Kapitelmarken, und unter dem Häkchen steht, wie viele Kapitel entstehen.
- „Backup erstellen“ heißt jetzt „Exportieren …“, auch im Dialog („Export starten“, „Export fertig“ usw.).

## 1.0.017 · 2026-11-11 20:17

- Neue Option „An Schnitten Kapitelmarken einfügen“ unter Kapitelmarken: Alle Einträge der Liste „Neue DVD“ laufen als ein Titel nahtlos hintereinander, und jeder Eintrag beginnt ein Kapitel. Weiter und Zurück am Player springen so von Schnitt zu Schnitt. Eigene Marken und die Kapitel der DVD innerhalb der Einträge bleiben erhalten. Einträge mit anderem Bild- oder Tonformat beginnen einen neuen Titel. Die Einstellung wird im Projekt gespeichert und gilt für DVD-Ordner, ISO und Brennen.

## 1.0.016 · 2026-11-11 18:18

- Umschalt+Klick in der Liste „Neue DVD“ rechnet den Bereich jetzt immer vom zuletzt ohne Umschalt geklickten Eintrag aus, wie im Explorer. Bisher galt der vorige Umschalt+Klick als Anfang, und ein weiterer Umschalt+Klick markierte nur den Rest.

## 1.0.015 · 2026-11-11 18:06

- Mehrfachauswahl in der Liste „Neue DVD“: Strg+Klick wählt einzelne Einträge dazu oder ab, Umschalt+Klick einen Bereich. Entfernen (Papierkorb, Rechtsklick-Menü) gilt dann für alle gewählten.
- Entf-Taste entfernt den gewählten Eintrag bzw. alle gewählten.
- Rückgängig: Strg+Z oder der neue Pfeil-Knopf unter der Liste holt die zuletzt entfernten Einträge an ihre alte Stelle zurück.

## 1.0.014 · 2026-11-11 17:40

- Vorschau „Ganzer Titel“: Beim Wechsel zu einem geschnittenen Eintrag steht der Zeitleisten-Punkt jetzt am Anfang des Schnitts (grüner Rahmen) statt am Titelanfang.

## 1.0.013 · 2026-11-11 17:01

- Blockartefakte an bildgenauen Schnitten behoben: Die neu kodierten Bilder einer angeschnittenen Bildgruppe bekamen nur ihren Anteil am Original. Blieb ein einziges Bild übrig, musste es als I-Bild mit einem Zwölftel auskommen und wurde grob (Quantisierer bis 19). Jetzt bekommt das erste Bild so viel wie das I-Bild im Original, begrenzt durch die DVD-Datenrate; in den Tests liegt der Quantisierer überall bei 2 bis 5.
- Zeitsprünge an Schnittstellen in MPEG- und VOB-Dateien behoben: Ließ ein angeschnittener Block der Systemuhr wenig Spielraum, wurde der ganze nächste Eintrag um bis zu 0,2 s verschoben. Jetzt rückt nur die Systemuhr weiter. Außerdem werden Abstände ab 30 ms zwischen zwei Szenen ausgeglichen (bisher erst ab 0,5 s), sonst entstand eine kurze Pause in Bild und Ton.
- „Von ursprünglich …“ im Abschlussfenster zählt beim Neu-Zusammenstellen nur die geschnittenen Teile, nicht für jeden Eintrag den ganzen Film.

## 1.0.012 · 2026-11-11 11:24

- Einzelne VOB- und MPEG-Dateien öffnen: neue Karte „VOB-/MPEG-Datei“ im Startbild (auch per Ziehen und Ablegen und in der Warteschlange). Die Datei wird ohne Neukodierung in eine DVD-Struktur umgepackt; danach gehen Vorschau, Schnitt, Szenenerkennung, Blenden und alle Ausgabearten wie bei einer DVD. „Ganze DVD“ entfällt dabei, der Film steht gleich in der Liste.
- Unterstützt werden MPEG-2-Programmströme mit AC-3-, MPEG- oder LPCM-Ton. Untertitel und DTS-Ton werden nicht übernommen. Die umgepackte Fassung liegt im Temp-Ordner und wird beim erneuten Öffnen derselben Datei wiederverwendet.
- Schnittstellen: Ein zufälliges Sync-Muster im Ton konnte am Anfang eines Ausschnitts für einen Rahmenanfang gehalten werden; dann blieb ein angeschnittener Tonrahmen stehen. Behoben.

## 1.0.011 · 2026-11-11 11:03

- Zeitleiste bei „Alle Schnitte“ und „Übergang anhören“: Beim Wechsel zum nächsten Eintrag sprang der Punkt kurz ans rechte Ende, bis das erste Bild geladen war. Er steht jetzt sofort an der Schnittstelle.

## 1.0.010 · 2026-11-11 10:44

- „Übergang anhören“ sprang nur an den Anfang des Titels. Sprungstelle und Start gingen an die alte Vorschau und beim Neuladen verloren. Jetzt spielt der Knopf wie gedacht 2,5 s vor bis 2,5 s nach der Schnittstelle und hält dann an.

## 1.0.009 · 2026-11-11 10:24

- Mini-Blende: Der Ton wird an jeder Schnittstelle 15 ms weich aus- und eingeblendet, damit der harte Übergang zwischen zwei Szenen nicht knackt. Abschaltbar im Backup-Dialog.
- Übergang anhören: Neuer Knopf (Ohr) unter der Liste „Neue DVD“ und im Rechtsklick-Menü. Spielt je 2,5 s vor und nach der Schnittstelle zum nächsten Eintrag und hält danach an.
- Ausgabe prüfen: Nach dem Backup wird die Ausgabe gelesen und auf beschädigte Tonrahmen und Zeitsprünge im Ton untersucht. Das Ergebnis steht im Abschlussfenster, mit den Stellen im Film.
- Übersichtsbild: Auf Wunsch entsteht neben der Ausgabe eine JPG-Datei mit Vorschaubildern im einstellbaren Zeitabstand (Raster mit vier Spalten, Zeitangabe je Bild).
- Schnitt: Liegt der Ton einer DVD weit hinter dem Bild, begann der Ton des nächsten Eintrags bis zu 0,1 s zu früh. Behoben.

## 1.0.008 · 2026-11-10 19:49

- Knacken im Ton an Schnittstellen behoben (vor allem in Kodi hörbar): Am Anfang und Ende jedes Eintrags blieben angeschnittene Tonrahmen stehen. Sie werden jetzt aus den Paketen entfernt, der Ton beginnt und endet mit vollständigen Rahmen (AC-3 und MPEG-Ton).
- Bildgenauer Schnitt: Ton am Ende eines Abschnitts ging verloren, weil er auf vielen DVDs etwas nach dem Bild im Datenstrom liegt. Er wird jetzt mitgenommen, auch aus dem Block hinter dem Schnitt.
- Bildgenauer Schnitt: Die Systemuhr eines angeschnittenen Blocks rückt mit dem Schnitt mit. Bisher entstand dadurch beim Aneinanderfügen eine Lücke von bis zu einer halben Sekunde in Bild und Ton.
- Ton und Bild treffen an jeder Schnittstelle auf etwa einen Tonrahmen genau zusammen.

## 1.0.007 · 2026-11-10 19:12

- Überschriebene Dateien (MPEG, VOB, ISO, DVD-Ordner, Projekte) bekommen ein neues Erstelldatum. Windows behielt beim Überschreiben bisher das alte, und der Explorer zeigte deshalb die Uhrzeit der ersten Ausgabe.

## 1.0.006 · 2026-11-10 18:02

- Neuer Knopf „Auf alle Einträge übertragen“ bei den Blenden: übernimmt Ein- und Ausblenden, Dauer und Ton-Blende für alle anderen Einträge, z. B. alle Szenen nach der Szenenerkennung. Weil Blenden nur bei bildgenauem Schnitt wirken, wird das dort mit eingeschaltet.

## 1.0.005 · 2026-11-10 17:36

- Neuer Projektordner in den Einstellungen: Projekte öffnen und speichern standardmäßig dort. Wählt man einen anderen Ort, gilt dieser bis zum Neustart.
- Die Meldung „Projekt gespeichert“ zeigt die Uhrzeit der Speicherung (der Explorer zeigt nur Minuten, zweimal Speichern in derselben Minute sah dort aus wie keine Änderung).
- Der Hinweis „Vorschau wird geladen“ im Hauptbild entfällt; bis das Bild da ist, bleibt die Fläche dunkel.

## 1.0.004 · 2026-11-10 15:01

- MPEG- und VOB-Datei enden mit einem kleinen Abschlusspaket, das die Endzeit trägt. VLC sucht die Länge nur in den letzten 200 KB der Datei; viele DVDs tragen Zeitstempel aber nur alle halbe Sekunde ein, und bei einer großen letzten Bildgruppe fand VLC keinen. Es schätzte die Länge dann aus der Datenrate und zeigte z. B. 8:35:37 statt 21:04.

## 1.0.003 · 2026-11-10 13:37

- Falsche oder negative Gesamtlänge in VLC bei einzelnen Kapiteln (z. B. nach „In Einzeltitel zerlegen“) behoben: Beginnt ein Kapitel mitten im Film, liegt sein Ton etwas vor dem ersten Bild. Dieser Ton rutschte bisher unter 0:00 und ließ die Uhr der Datei überlaufen.

## 1.0.002 · 2026-11-10 11:54

- MPEG- und VOB-Datei beginnen jetzt immer bei 0:00. Bisher blieb die Uhrzeit der DVD erhalten; bei manchen DVDs lief sie dadurch über, und Player wie VLC zeigten eine falsche oder negative Gesamtlänge.

## 1.0.001 · 2026-11-10 11:28

Erste Version mit Versionsnummer. Enthält:

- DVDs verkleinern: Bild wird neu quantisiert statt neu kodiert, Menüs und Struktur bleiben (Ganze DVD).
- Neu zusammenstellen: Titel und Kapitel in eigener Reihenfolge, Ausgabe als Ordner, ISO, VOB, MPEG-2 oder direkt auf Rohling.
- Schnitt am Schlüsselbild ohne Neukodierung oder bildgenau.
- Blenden aus/nach Schwarz oder Weiß bei bildgenauem Schnitt, Ton auf Wunsch mitgeblendet (AC-3, MPEG-Ton, LPCM).
- Szenenerkennung: Eintrag an Szenenwechseln teilen, Szenen mit Vorschaubild auswählen.
- Kapitel-Editor mit eigenen Kapitelmarken.
- Projekte speichern und laden, Warteschlange für mehrere DVDs.
- Vorschau mit Ton, Zeitleiste aktualisiert das Bild schon beim Ziehen.
- Oberfläche auf Deutsch und Englisch.
- Versionsnummer oben links, Änderungsliste unter „Über“.
