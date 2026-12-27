//! Sounds, Boards und Einstellungen. Alles liegt in einem Ordner und übersteht Updates.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub struct Sound {
    pub id: String,
    pub name: String,
    pub farbe: String,
    pub datei: String,
    pub ms: u32,
    pub gain: f32,
    /// Lautstärke nur für diesen Sound, 1.0 = normal.
    #[serde(default = "eins")]
    pub laut: f32,
    #[serde(default)]
    pub quelle: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Board {
    pub id: String,
    pub name: String,
    pub sounds: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Nochmal {
    Neustart,
    Stopp,
    Zusammen,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Einstellungen {
    pub laut_andere: f32,
    pub laut_ich: f32,
    pub rauschfilter: bool,
    pub nochmal: Nochmal,
    pub zwischenablage: bool,
    pub autostart: bool,
    /// Hält die Stimme aus SteelSeries Sonar aus dem Discord-Stream heraus.
    pub sonar_schutz: bool,
    /// Geräte-IDs; leer = automatisch das Windows-Standardgerät.
    pub mikro: String,
    pub kopfhoerer: String,
    /// Das echte Mikrofon, das vor MorniBoard Standard war.
    pub echtes_mikro: String,
    pub eingerichtet: bool,
    pub plugin_version: String,
    /// Das Desktop-Symbol wird genau einmal angelegt. Wer es löscht, will es nicht.
    pub desktop_symbol: bool,
}

impl Default for Einstellungen {
    fn default() -> Self {
        Self {
            laut_andere: 0.8,
            laut_ich: 0.5,
            rauschfilter: false,
            nochmal: Nochmal::Neustart,
            zwischenablage: true,
            autostart: true,
            sonar_schutz: true,
            mikro: String::new(),
            kopfhoerer: String::new(),
            echtes_mikro: String::new(),
            eingerichtet: false,
            plugin_version: String::new(),
            desktop_symbol: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bestand {
    #[serde(default)]
    pub sounds: Vec<Sound>,
    pub boards: Vec<Board>,
    pub aktiv: String,
    #[serde(default)]
    pub einstellungen: Einstellungen,
    #[serde(skip)]
    ordner: PathBuf,
}

fn eins() -> f32 {
    1.0
}

pub fn neue_id() -> String {
    let mut b = [0u8; 6];
    getrandom::fill(&mut b).expect("Zufall");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn daten_ordner() -> PathBuf {
    if let Ok(p) = std::env::var("MORNIBOARD_DATEN") {
        return p.into();
    }
    let basis = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
    });
    basis.join("MorniBoard")
}

/// Kurzes Protokoll für die Fehlersuche. Fängt bei 300 KB von vorn an.
pub fn protokoll(t: &str) {
    use std::io::Write;
    let p = daten_ordner().join("protokoll.txt");
    let voll = std::fs::metadata(&p).is_ok_and(|m| m.len() > 300_000);
    let datei = std::fs::OpenOptions::new().create(true).write(true).append(!voll).truncate(voll).open(p);
    if let Ok(mut f) = datei {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "{:02}:{:02}:{:02} UTC [{}] {t}", s / 3600 % 24, s / 60 % 60, s % 60, std::process::id());
    }
}

/// Erst daneben schreiben, dann umbenennen: ein Absturz macht die Datei nie kaputt.
pub fn schreibe(pfad: &Path, daten: &[u8]) -> Result<()> {
    let tmp = pfad.with_extension("neu");
    std::fs::write(&tmp, daten).with_context(|| format!("{} ist nicht beschreibbar", pfad.display()))?;
    std::fs::rename(&tmp, pfad)?;
    Ok(())
}

impl Bestand {
    pub fn laden(ordner: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(ordner.join("sounds"))?;
        let datei = ordner.join("morniboard.json");
        // Ein Virenscanner hält die Datei manchmal kurz fest. Nie deshalb mit leeren Einstellungen anfangen.
        let mut inhalt = std::fs::read(&datei);
        for _ in 0..20 {
            if !inhalt.as_ref().is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
            inhalt = std::fs::read(&datei);
        }
        if let Err(e) = &inhalt {
            if e.kind() != std::io::ErrorKind::NotFound {
                anyhow::bail!("{} lässt sich nicht lesen: {e}", datei.display());
            }
        }
        if let Ok(t) = inhalt {
            match serde_json::from_slice::<Bestand>(&t) {
                Ok(mut b) if !b.boards.is_empty() => {
                    b.ordner = ordner;
                    if !b.boards.iter().any(|x| x.id == b.aktiv) {
                        b.aktiv = b.boards[0].id.clone();
                    }
                    return Ok(b);
                }
                // Unlesbar: beiseitelegen, nie still überschreiben.
                _ => std::fs::rename(&datei, ordner.join("morniboard.defekt.json"))?,
            }
        }
        let id = neue_id();
        Ok(Self {
            sounds: vec![],
            boards: vec![Board { id: id.clone(), name: "Mein Board".into(), sounds: vec![] }],
            aktiv: id,
            einstellungen: Default::default(),
            ordner,
        })
    }

    pub fn speichern(&self) -> Result<()> {
        schreibe(&self.ordner.join("morniboard.json"), &serde_json::to_vec_pretty(self)?)
    }

    pub fn sound(&self, id: &str) -> Option<&Sound> {
        self.sounds.iter().find(|s| s.id == id)
    }
    pub fn pfad(&self, s: &Sound) -> PathBuf {
        self.ordner.join("sounds").join(&s.datei)
    }
    pub fn board(&mut self, id: &str) -> Option<&mut Board> {
        self.boards.iter_mut().find(|b| b.id == id)
    }
    pub fn neues_board(&mut self, name: &str) -> String {
        let id = neue_id();
        self.boards.push(Board { id: id.clone(), name: kurz(name, "Board"), sounds: vec![] });
        id
    }
    pub fn ins_board(&mut self, board: &str, sound: &str) {
        if let Some(b) = self.board(board) {
            if !b.sounds.iter().any(|s| s == sound) {
                b.sounds.push(sound.into());
            }
        }
    }
    /// Löscht Sounddateien, die in keinem Board mehr stecken.
    pub fn aufraeumen(&mut self) {
        let boards = &self.boards;
        let (bleibt, weg): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.sounds).into_iter().partition(|s| boards.iter().any(|b| b.sounds.contains(&s.id)));
        self.sounds = bleibt;
        for s in weg {
            let _ = std::fs::remove_file(self.pfad(&s));
        }
    }
    pub fn board_loeschen(&mut self, id: &str) {
        self.boards.retain(|b| b.id != id);
        if self.boards.is_empty() {
            self.neues_board("Mein Board");
        }
        if !self.boards.iter().any(|b| b.id == self.aktiv) {
            self.aktiv = self.boards[0].id.clone();
        }
        self.aufraeumen();
    }
}

pub fn kurz(name: &str, sonst: &str) -> String {
    let n: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    if n.is_empty() { sonst.into() } else { n }
}

/// Nur echte Farbwerte annehmen, alles andere bekommt eine Farbe aus der Palette.
pub fn farbe(f: &str, name: &str) -> String {
    let hex = f.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
    if hex {
        return f.to_uppercase();
    }
    const P: [&str; 8] = ["#E8432E", "#F59B1C", "#F2CF1D", "#3FA75A", "#23A6B8", "#2F6FDE", "#8A56D6", "#E2559B"];
    P[name.bytes().map(usize::from).sum::<usize>() % P.len()].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speichert_laedt_und_raeumt_auf() {
        let o = std::env::temp_dir().join(format!("mb-{}", neue_id()));
        let mut b = Bestand::laden(o.clone()).unwrap();
        std::fs::write(o.join("sounds/a.mp3"), b"x").unwrap();
        b.sounds.push(Sound { id: "a".into(), name: "A".into(), farbe: farbe("", "A"), datei: "a.mp3".into(), ms: 1, gain: 1.0, laut: 1.0, quelle: String::new() });
        let akt = b.aktiv.clone();
        b.ins_board(&akt, "a");
        b.ins_board(&akt, "a");
        b.speichern().unwrap();
        let mut b = Bestand::laden(o.clone()).unwrap();
        assert_eq!(b.boards[0].sounds, ["a"]);
        b.board_loeschen(&akt);
        assert!(b.sounds.is_empty() && b.boards.len() == 1 && !o.join("sounds/a.mp3").exists());
        std::fs::write(o.join("morniboard.json"), b"{kaputt").unwrap();
        Bestand::laden(o.clone()).unwrap();
        assert!(o.join("morniboard.defekt.json").exists());
        std::fs::remove_dir_all(o).unwrap();
    }

    #[test]
    fn farbe_laesst_nur_hex_durch() {
        assert_eq!(farbe("#3ff1ff", "x"), "#3FF1FF");
        assert!(farbe("red;background:url(x)", "x").starts_with('#'));
    }
}
