# Stand: 27.12.2026, Version 1.0.0

Fertig: App, Stream-Deck-Plugin, Browser-Erweiterung, Einrichtung, Update, Doku, Schutz für SteelSeries Sonar.

Gemessen auf echtem Windows (GitHub Actions, `windows.yml`, Lauf 52101834261): VB-CABLE installiert sich still, Kabel läuft im Exklusivmodus, Sound bis virtuelles Mikro 44 bis 80 ms, Stream-Schutz für Stimme und Sounds dicht. Sonar-Fall nachgestellt: Ein mitschneidendes Programm namens Discord hört nach dem Stummschalten nichts mehr.

Außerdem getestet: Kern-Tests, Import gegen das echte MyInstants, Plugin mit nachgebautem Stream Deck und Elgatos Prüfprogramm, Erweiterung auf der echten Seite, Bedienung unter Wine.

Offen, nur auf Philips PC prüfbar: echtes Discord mit echtem Sonar, echtes Stream Deck, Fenster und Einrichtung per Klick, Umstellen des Standardmikros.

Sonar: `ton_win.rs`, `sonar_schutz` schaltet Discord-Sitzungen auf den Wiedergabegeräten „SteelSeries Sonar - Microphone“ und „- Stream“ stumm. Ist Sonar der Standard-Lautsprecher, spielt MorniBoard direkt auf den Kopfhörer, den Sonar benutzt.
