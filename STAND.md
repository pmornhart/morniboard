# Stand: 27.12.2026, Version 1.1.0

Fertig: App, Stream-Deck-Plugin, Browser-Erweiterung, Einrichtung, Update, Doku, Schutz für SteelSeries Sonar.

Gemessen auf echtem Windows (GitHub Actions, `windows.yml`, Lauf 52101834261): VB-CABLE installiert sich still, Kabel läuft im Exklusivmodus, Sound bis virtuelles Mikro 44 bis 80 ms, Stream-Schutz für Stimme und Sounds dicht. Sonar-Fall nachgestellt: Ein mitschneidendes Programm namens Discord hört nach dem Stummschalten nichts mehr.

Außerdem getestet: Kern-Tests, Import gegen das echte MyInstants, Plugin mit nachgebautem Stream Deck und Elgatos Prüfprogramm, Erweiterung auf der echten Seite, Bedienung unter Wine.

Von Philip am 27.12.2026 bestätigt: Mit echtem Sonar ist er im Discord-Stream nur noch einmal zu hören.

Ausgeliefert wird nur `MorniBoard.exe` (Philips Wunsch): Anleitung, Plugin, Erweiterung, Update und Entfernen stecken im Programm. Eine neu heruntergeladene .exe löst die installierte ältere Version beim Doppelklick ab (`ersetzt_alte`, unter Wine geprüft). Das Update prüft die Datei gegen die Prüfsumme, die GitHub im Release selbst angibt (`digest`).

Release v1.1.0 ist seit 27.12.2026 draußen, die Datei ist geprüft. Das Update von einer älteren Version gegen dieses Release klappt (unter Wine).

Offen: Rückmeldung zum echten Stream Deck.

Sonar: `ton_win.rs`, `sonar_schutz` schaltet Discord-Sitzungen auf den Wiedergabegeräten „SteelSeries Sonar - Microphone“ und „- Stream“ stumm. Ist Sonar der Standard-Lautsprecher, spielt MorniBoard direkt auf den Kopfhörer, den Sonar benutzt.
