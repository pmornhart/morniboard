@STAND.md

- Repo öffentlich, Update-Funktion ja, „Verfasst mit Claude 🤖“ ja (README, Commits, Releases).
- Bei jeder Änderung `paket/ANLEITUNG.txt`, `README.md` und die Word-Doku (`paket/doku.py`) mitziehen.
- Neue Version: Nummer in `app/Cargo.toml` und im Plugin-Manifest erhöhen, dann Release `vX.Y.Z` auf GitHub anlegen (aus Cloud-Sitzungen lassen sich keine Tags pushen, Philip bekommt den Link). GitHub baut und hängt die Dateien an.
- `app/src/ton_win.rs` läuft nur auf Windows; gemessen wird mit `MorniBoard.exe --selbsttest datei.json` (macht auch GitHub Actions).
