# DVDmanager

[English](README.md) | **Deutsch**

DVDmanager ist ein Windows-Programm für **eigene, ungeschützte Video-DVDs**. Es verkleinert DVDs auf Rohlinggröße, stellt Titel neu zusammen, schneidet sie und gibt sie als DVD, ISO oder Videodatei aus. Bild und Ton werden dabei nicht neu kodiert, nur an bildgenauen Schnittstellen und Blenden.

Kopiergeschützte DVDs (CSS) verarbeitet das Programm bewusst nicht.

## Was es kann

**Verkleinern (Ganze DVD)**
- Passt eine DVD 9 auf einen DVD-5-Rohling (4,7 GB) oder auf eine eigene Zielgröße an.
- Das Bild wird neu quantisiert statt neu kodiert, Menüs und Struktur bleiben erhalten.
- Pro Titel, Tonspur und Untertitel lässt sich einstellen, was bleibt und wie stark verkleinert wird.

**Neu zusammenstellen**
- Titel und Kapitel in eigener Reihenfolge zu einer neuen DVD zusammenstellen.
- Schneiden am Schlüsselbild (ohne Neukodierung) oder bildgenau.
- Zwei Schnittmodi: „Behalten“ (nur der markierte Bereich bleibt) und „Ausschneiden“ (der markierte Bereich fällt weg, davor und danach laufen nahtlos zusammen, auf Wunsch mit Blende an der Nahtstelle). Das ausgeschnittene Stück wird in der Vorschau abgedunkelt.
- Blenden aus und nach Schwarz oder Weiß, auf Wunsch mit Ton, mit eigener Dauer für Ein- und Ausblende.
- Einträge am Schnitt oder an Kapiteln teilen, markierte Einträge zusammenführen, Einträge umbenennen.
- Szenenerkennung: einen Titel an Szenenwechseln teilen.
- Kapitel-Editor mit eigenen Kapitelmarken. Der Mindestabstand zwischen zwei Marken ist einstellbar (ab 0,5 s); zu nah gesetzte Marken lösen eine Rückfrage aus. Auf Wunsch steht an jedem Schnitt eine Kapitelmarke, und alle Schnitte laufen als ein Titel.
- Je Titel: Ton nur von einer Seite auf beide Lautsprecher legen (Dolby Digital und MPEG-Ton), Tonversatz ausgleichen, Kamerawinkel wählen.
- Saubere Schnittstellen im Ton: angeschnittene Tonrahmen werden entfernt, eine kurze Blende verhindert Knacken.

**Quellen**
- DVD-Laufwerk, VIDEO_TS-Ordner, ISO-Abbild.
- Einzelne oder mehrere VOB- und MPEG-2-Dateien sowie MKV-Dateien mit MPEG-2-Bild. Sie werden ohne Neukodierung in eine DVD-Struktur umgepackt.

**Ausgabe**
- DVD-Ordner (VIDEO_TS), ISO-Abbild oder direkt auf Rohling (über den Windows-Brenner).
- Eine VOB-Datei, eine schlichte MPEG-2-Datei oder eine MKV-Datei mit allen Ton- und Untertitelspuren. In der MKV beginnt jeder Eintrag ein Kapitel und gibt ihm seinen Namen, dazu kommen eigene Marken und die Kapitel der DVD. Auf Wunsch wird ein Titelbild eingebettet und einige Sekunden als Vorspann gezeigt.
- Auf Wunsch eine eigene Datei je Eintrag, mit Namensvorlage; Dateiendungen wahlweise groß oder klein.
- Nach dem Export wird die Ausgabe automatisch auf beschädigte Tonrahmen und Zeitsprünge geprüft; vorhandene Dateien lassen sich mit „Datei prüfen“ ebenso untersuchen.
- Auf Wunsch entsteht ein Übersichtsbild (JPG) mit Vorschaubildern in einstellbarem Abstand.

**Cover-Scans zerlegen**
- Ein gescanntes, aufgeklapptes DVD-Cover wird gerade gedreht, vom Scannerrand befreit und in Vorder- und Rückseite geteilt („Name_a.jpg“ vorn, „Name_b.jpg“ hinten, je 1000 Pixel breit).
- Schief aufgelegte Scans werden automatisch gerade gerückt (bis 5°, von Hand nachstellbar).
- Rand und Rücken werden automatisch erkannt; der Rücken lässt sich entfernen oder behalten. Die Rahmen für Vorder- und Rückseite lassen sich an Kanten und Ecken anpassen und verschieben.
- Mehrere Scans auf einmal: durchblättern, einzeln markieren und die markierten im Hintergrund speichern.
- Helligkeit, Kontrast, Farbton und Sättigung je Scan sowie eine automatische Bildverbesserung (Tonwertkorrektur).

**Bedienung**
- Vorschau mit Ton und zoombarer Zeitleiste mit Standbildern und Lautstärkeverlauf, „Alle Schnitte abspielen“ und „Übergang anhören“.
- Rückgängig und Wiederholen für alle Änderungen (Strg+Z, Strg+Y).
- Projekte speichern und laden, die letzten stehen auf der Startseite; Warteschlange für mehrere DVDs.
- Nicht gespeicherte Arbeit wird automatisch gesichert und nach einem Absturz wieder angeboten.
- Geöffnete Quelle und Projektdatei sind gegen versehentliches Löschen gesperrt.
- Oberfläche auf Deutsch und Englisch, hell und dunkel.

## Bauen

Benötigt wird [Rust](https://www.rust-lang.org/) (stabile Version).

```bash
cargo build --release
```

Das Programm liegt danach unter `target/release/dvdmanager.exe`. Die Tests laufen mit `cargo test` und nutzen eine eingebaute Beispiel-DVD.

## Änderungen

Was sich in welcher Version geändert hat, steht in [CHANGELOG.md](CHANGELOG.md) und im Programm unter „Über“.
