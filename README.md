<p align="center"><img src="docs/logo.png" width="110" alt=""></p>
<h1 align="center">MorniBoard</h1>
<p align="center">Soundboard für Windows mit eigenem Mikrofon, Stream-Deck-Plugin und Import von MyInstants mit einem Klick.</p>
<p align="center">
<img src="https://img.shields.io/github/v/release/pmornhart/morniboard?label=Version&color=1a1d1b" alt="Aktuelle Version">
<img src="https://img.shields.io/badge/Windows-10%20%7C%2011-1a1d1b" alt="Windows 10 und 11">
<img src="https://img.shields.io/badge/Stream%20Deck-6.6%2B-e2401f" alt="Stream Deck 6.6 oder neuer">
<img src="https://img.shields.io/badge/Lizenz-MIT-1f7a3d" alt="MIT-Lizenz">
</p>

![MorniBoard mit einem importierten Board](docs/board.png)

## Was es kann

- **Nichts einstellen:** Ein Klick richtet das virtuelle Mikrofon ein und macht es zum Windows-Standard. Discord auf „Default“ nimmt es von selbst.
- **Sounds holen:** MyInstants-Link kopieren, fertig. Ganze Seiten werden ein eigenes Board. Dazu eine Suche in der App und ein Plus-Knopf direkt auf der Website.
- **Stream Deck:** Die Tasten füllen sich von selbst mit deinem Board und zeigen Name und Farbe.
- **Echtzeit:** Dein Mikrofon ist wenige Hundertstelsekunden später bei den anderen.
- **Kein doppeltes Mikro im Discord-Stream:** MorniBoard hält seine Tonspuren aus dem geteilten Bildschirmton heraus und kann das selbst nachmessen.
- **SteelSeries Sonar:** ClearCast bleibt an. MorniBoard nimmt das gefilterte Sonar-Mikrofon und schaltet Discord auf Sonars Mikrofon-Gerät stumm, damit deine Stimme nicht noch einmal im Stream landet.
- **Gleich laut:** Leise und laute Memes werden angeglichen, nichts übersteuert.

## Installieren

1. `MorniBoard.exe` aus den [Releases](../../releases/latest) laden. Mehr braucht es nicht, Plugin und Browser-Erweiterung stecken mit drin.
2. Starten und „Jetzt einrichten“ klicken. Danach liegt MorniBoard als Symbol auf dem Desktop.
3. In Discord unter „Sprache & Video“ die Rauschunterdrückung auf „Keine“ stellen, sonst filtert Discord die Sounds weg.

Prüfen geht mit „Mich selbst hören“ in den Einstellungen: drei Sekunden reden, dann hörst du dich so, wie Discord dich hört.

Windows warnt beim ersten Start, weil das Programm kein gekauftes Zertifikat hat: „Weitere Informationen“, dann „Trotzdem ausführen“.

## Stream Deck

![Tasten auf dem Stream Deck](docs/streamdeck.png)

„Board-Platz“ auf beliebig viele Tasten ziehen, dazu „Blättern“, „Alles stoppen“ und „Mikro stumm“.

## So läuft der Ton

![Signalweg](docs/signalweg.png)

Discord nimmt beim Bildschirmteilen den Ton aller Programme auf, egal auf welchem Gerät er landet. Programme, die dein Mikrofon normal an ein virtuelles Gerät weitergeben, sind darum im Stream doppelt zu hören. MorniBoard schreibt im WASAPI-Exklusivmodus ins virtuelle Kabel, also am mitschneidbaren Windows-Mischer vorbei. Geht das nicht, markiert es die Tonspur als nicht mitschneidbar.

## Update und Entfernen

MorniBoard meldet neue Versionen beim Start, in den Einstellungen reicht dann ein Klick auf „Installieren“. Sounds und Einstellungen bleiben erhalten. Entfernen geht auch dort oder in den Windows-Einstellungen unter „Apps“.

Die Anleitung steckt im Programm. Zum Nachlesen: [Kurzanleitung](docs/ANLEITUNG.txt) und [Word-Doku mit Bildern](docs/MorniBoard-Doku.docx).

## Selbst bauen

```bash
cd streamdeck && npm ci && npm run build && npm run pack
```
```bash
cd app && cargo test --release && cargo build --release
```

Auf Linux startet die App mit simulierten Tongeräten und gibt die Adresse der Oberfläche aus.

## Hinweise

Das virtuelle Mikrofon ist [VB-CABLE von VB-Audio](https://vb-cable.com). VB-CABLE ist Donationware, jede Spende ist willkommen. Es wird bei der Einrichtung direkt vom Hersteller geladen.
Sounds: Powered by [Myinstants](https://www.myinstants.com). MorniBoard gehört nicht zu MyInstants.

---
Verfasst mit Claude 🤖
