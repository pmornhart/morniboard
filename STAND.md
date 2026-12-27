# Stand: 27.12.2026, Version 1.1.2

Fertig: App, Stream-Deck-Plugin, Browser-Erweiterung, Einrichtung, Update, Doku, Schutz für SteelSeries Sonar.

Gemessen auf echtem Windows (GitHub Actions, `windows.yml`, Lauf 52101834261): VB-CABLE installiert sich still, Kabel läuft im Exklusivmodus, Sound bis virtuelles Mikro 44 bis 80 ms, Stream-Schutz für Stimme und Sounds dicht. Sonar-Fall nachgestellt: Ein mitschneidendes Programm namens Discord hört nach dem Stummschalten nichts mehr.

Außerdem getestet: Kern-Tests, Import gegen das echte MyInstants, Plugin mit nachgebautem Stream Deck und Elgatos Prüfprogramm, Erweiterung auf der echten Seite, Bedienung unter Wine.

Von Philip am 27.12.2026 bestätigt: Mit echtem Sonar ist er im Discord-Stream nur noch einmal zu hören.

Ausgeliefert wird nur `MorniBoard.exe` (Philips Wunsch): Anleitung, Plugin, Erweiterung, Update und Entfernen stecken im Programm. Eine neu heruntergeladene .exe löst die installierte ältere Version beim Doppelklick ab (`ersetzt_alte`, unter Wine geprüft). Das Update prüft die Datei gegen die Prüfsumme, die GitHub im Release selbst angibt (`digest`).

Release v1.1.0 (27.12.2026) hatte bei Philip Probleme: nicht zu hören, Einrichten kam immer wieder, kein Desktop-Symbol. Auf echtem Windows nachgestellt und in 1.1.1 behoben: Nach einem Absturz oder harten Beenden blieb das Kabel Standardmikrofon (jetzt stellt ein Helfer `--waechter` zurück), Kopfhörer blieben still, wenn nur virtuelle Ausgabegeräte da sind, Desktop-Symbol fehlte. Aus dem Code, dort nicht nachgestellt: Die Oberfläche urteilte vor der ersten Geräteprüfung über „nicht eingerichtet“ (jetzt `geprueft`).

Neu dazu: „Mich selbst hören“ (nimmt auf, was Discord hört), rotes Warnband, Bericht kopieren (`protokoll.txt`), Erkennung, wenn Discord auf ein anderes Mikrofon hört oder ein Programm das Standardmikrofon ständig umstellt.

`tests/alltag.mjs` geht in GitHub Actions auf Windows ohne VB-CABLE den Weg eines Nutzers. Vor jedem Release muss der Job `alltag (neu)` grün sein.

Release v1.1.1 ist seit 27.12.2026 draußen, Datei geprüft, Update von 1.1.0 klappt (unter Wine).

Philips Rückmeldung zu 1.1.1: „Mich selbst hören“ meldet „So hört dich Discord“, das Mikrofon kommt also am Kabel an, aber er hört nichts. Und das Einrichten kam wieder. Ursache auf seinem PC nicht belegt. 1.1.2: „Kopfhörer finden“ (Geräte anklicken, bis es plingt), Warnung bei stummem Gerät, Sonar-Geräte ohne Exklusivmodus, Einrichten läuft von selbst, sobald das Kabel da ist, Start aus einer Store-App heraus wird umgeleitet.

Offen: Rückmeldung von Philips PC zu 1.1.2, echtes Stream Deck.

Sonar: `ton_win.rs`, `sonar_schutz` schaltet Discord-Sitzungen auf den Wiedergabegeräten „SteelSeries Sonar - Microphone“ und „- Stream“ stumm. Ist Sonar der Standard-Lautsprecher, spielt MorniBoard direkt auf den Kopfhörer, den Sonar benutzt.
