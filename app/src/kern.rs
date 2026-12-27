//! Steuerung: nimmt Befehle von Oberfläche, Stream Deck und Browser-Knopf an.

use crate::bestand::{self, Bestand, Nochmal, Sound};
use crate::holen::{self, Fund};
use crate::klang::{self, Klang};
use crate::mixer::{self, Befehl};
use crate::ton::Tonwerk;
use anyhow::{anyhow, bail, Result};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

pub enum Fenster {
    Zeigen,
    Beenden,
}

pub struct Kern {
    pub bestand: Mutex<Bestand>,
    pub ton: Tonwerk,
    pub netz: reqwest::Client,
    /// Nachrichten an alle verbundenen Oberflächen und Stream Decks.
    pub funk: broadcast::Sender<Arc<str>>,
    pub fenster: OnceLock<Box<dyn Fn(Fenster) + Send + Sync>>,
    laufend: Mutex<HashMap<String, Instant>>,
    cache: Mutex<Cache>,
    import_sperre: tokio::sync::Mutex<()>,
    vorschau: std::sync::atomic::AtomicU32,
    dirty: AtomicBool,
}

/// Entpackte Sounds im Speicher, damit ein Tastendruck sofort klingt.
#[derive(Default)]
struct Cache {
    daten: HashMap<String, Arc<Vec<i16>>>,
    reihe: VecDeque<String>,
    bytes: usize,
}
const CACHE_MAX: usize = 300 * 1024 * 1024;

impl Cache {
    fn lies(&mut self, id: &str) -> Option<Arc<Vec<i16>>> {
        let p = self.daten.get(id)?.clone();
        if let Some(i) = self.reihe.iter().position(|x| x == id) {
            self.reihe.remove(i);
            self.reihe.push_back(id.into());
        }
        Some(p)
    }
    fn merke(&mut self, id: &str, p: Arc<Vec<i16>>) {
        self.vergiss(id);
        self.bytes += p.len() * 2;
        self.daten.insert(id.into(), p);
        self.reihe.push_back(id.into());
        while self.bytes > CACHE_MAX && self.reihe.len() > 1 {
            let alt = self.reihe[0].clone();
            self.vergiss(&alt);
        }
    }
    fn vergiss(&mut self, id: &str) {
        if let Some(p) = self.daten.remove(id) {
            self.bytes -= p.len() * 2;
            self.reihe.retain(|x| x != id);
        }
    }
}

fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(|| anyhow!("Angabe „{k}“ fehlt."))
}

impl Kern {
    pub fn new(bestand: Bestand, ton: Tonwerk) -> Arc<Self> {
        let k = Arc::new(Self {
            bestand: Mutex::new(bestand),
            ton,
            netz: holen::client(),
            funk: broadcast::channel(256).0,
            fenster: OnceLock::new(),
            laufend: Default::default(),
            cache: Default::default(),
            import_sperre: Default::default(),
            vorschau: Default::default(),
            dirty: AtomicBool::new(false),
        });
        k.regler_setzen();
        k
    }

    fn regler_setzen(&self) {
        let e = self.bestand.lock().unwrap().einstellungen.clone();
        let r = &self.ton.regler;
        // Quadratisch: der Schieber fühlt sich dann gleichmäßig an.
        mixer::setze(&r.laut_andere, e.laut_andere * e.laut_andere * 1.4);
        mixer::setze(&r.laut_ich, e.laut_ich * e.laut_ich * 1.4);
        r.rauschfilter.store(e.rauschfilter, Relaxed);
    }

    pub fn zustand(&self) -> Value {
        let b = self.bestand.lock().unwrap();
        json!({
            "t": "zustand",
            "version": env!("CARGO_PKG_VERSION"),
            "sounds": b.sounds, "boards": b.boards, "aktiv": b.aktiv, "einstellungen": b.einstellungen,
            "stumm": self.ton.regler.mikro_stumm.load(Relaxed),
            "ton": *self.ton.gemeinsam.status.lock().unwrap(),
        })
    }
    pub fn melde(&self, v: Value) {
        let _ = self.funk.send(v.to_string().into());
    }
    pub fn hinweis(&self, art: &str, text: &str) {
        self.melde(json!({"t": "hinweis", "art": art, "text": text}));
    }
    /// Speichert (gebündelt durch `speichern_im_hintergrund`) und verteilt den neuen Stand.
    pub fn geaendert(&self) {
        self.dirty.store(true, Relaxed);
        self.melde(self.zustand());
    }
    pub fn sichern(&self) {
        if self.dirty.swap(false, Relaxed) {
            if let Err(e) = self.bestand.lock().unwrap().speichern() {
                self.dirty.store(true, Relaxed);
                self.hinweis("fehler", &format!("Speichern klappt nicht: {e}"));
            }
        }
    }

    /// Dauerläufe: speichern, Pegel und Gerätestatus verteilen.
    pub fn dauerlauf(self: &Arc<Self>) {
        let k = self.clone();
        tokio::spawn(async move {
            let mut alt = None;
            let mut takt = tokio::time::interval(Duration::from_millis(80));
            for i in 0u64.. {
                takt.tick().await;
                let r = &k.ton.regler;
                let (m, a) = (mixer::nimm_spitze(&r.pegel_mikro), mixer::nimm_spitze(&r.pegel_aus));
                if k.funk.receiver_count() > 0 {
                    let st = k.ton.gemeinsam.status.lock().unwrap().clone();
                    // Verzögerung: Mikro-Block + Puffer + Kabel (exklusiv: zwei Blöcke, sonst ist der Block schon der ganze Puffer).
                    let ms = st.ms_mikro + r.puffer_us.load(Relaxed) as f32 / 1000.0 + if st.schutz == "exklusiv" { 2.0 } else { 1.0 } * st.ms_kabel
                        + if r.rauschfilter.load(Relaxed) { 10.0 } else { 0.0 };
                    k.melde(json!({"t": "pegel", "mikro": m, "aus": a, "ms": ms.round()}));
                }
                if i % 10 == 0 {
                    k.sichern();
                    let st = k.ton.gemeinsam.status.lock().unwrap().clone();
                    if alt.as_ref() != Some(&st) {
                        alt = Some(st);
                        k.melde(k.zustand());
                    }
                }
            }
        });
        let k = self.clone();
        tokio::spawn(async move { k.aufwaermen().await });
    }

    /// Entpackt das aktive Board im Voraus.
    async fn aufwaermen(self: &Arc<Self>) {
        let ids = {
            let mut b = self.bestand.lock().unwrap();
            let a = b.aktiv.clone();
            b.board(&a).map(|b| b.sounds.clone()).unwrap_or_default()
        };
        for id in ids {
            let _ = self.pcm(&id).await;
        }
    }

    async fn pcm(self: &Arc<Self>, id: &str) -> Result<Arc<Vec<i16>>> {
        if let Some(p) = self.cache.lock().unwrap().lies(id) {
            return Ok(p);
        }
        let pfad = {
            let b = self.bestand.lock().unwrap();
            b.pfad(b.sound(id).ok_or_else(|| anyhow!("Diesen Sound gibt es nicht mehr."))?)
        };
        let k = tokio::task::spawn_blocking(move || -> Result<Klang> {
            klang::lade(std::fs::read(pfad).map_err(|_| anyhow!("Die Sounddatei fehlt."))?)
        })
        .await??;
        let p = Arc::new(k.pcm);
        self.cache.lock().unwrap().merke(id, p.clone());
        Ok(p)
    }

    pub async fn spiele(self: &Arc<Self>, id: &str, nochmal: Option<Nochmal>) -> Result<Value> {
        let (s, modus) = {
            let b = self.bestand.lock().unwrap();
            let s = b.sound(id).cloned().ok_or_else(|| anyhow!("Diesen Sound gibt es nicht mehr."))?;
            (s, nochmal.unwrap_or(b.einstellungen.nochmal))
        };
        let laeuft = self.laufend.lock().unwrap().get(id).is_some_and(|e| *e > Instant::now());
        if laeuft && modus != Nochmal::Zusammen {
            self.stopp(Some(id));
            if modus == Nochmal::Stopp {
                return Ok(json!({"laeuft": false}));
            }
        }
        let pcm = self.pcm(id).await?;
        let gain = s.gain * s.laut;
        self.ton.alle(|| Befehl::Spiele { id: id.into(), pcm: pcm.clone(), gain });
        let mut l = self.laufend.lock().unwrap();
        l.retain(|_, e| *e > Instant::now());
        l.insert(id.into(), Instant::now() + Duration::from_millis(s.ms as u64));
        drop(l);
        self.melde(json!({"t": "spielt", "id": id, "ms": s.ms}));
        Ok(json!({"laeuft": true}))
    }

    pub fn stopp(&self, id: Option<&str>) {
        let mut l = self.laufend.lock().unwrap();
        match id {
            Some(i) => {
                l.remove(i);
                self.ton.alle(|| Befehl::Stopp(i.into()));
            }
            None => {
                l.clear();
                self.ton.alle(|| Befehl::AllesStopp);
            }
        }
        self.melde(json!({"t": "gestoppt", "id": id}));
    }

    pub fn stumm(&self, an: Option<bool>) -> bool {
        let r = &self.ton.regler.mikro_stumm;
        let neu = an.unwrap_or(!r.load(Relaxed));
        r.store(neu, Relaxed);
        self.melde(self.zustand());
        neu
    }

    /// Kurzes „Pling“ nur auf dem Kopfhörer: Import hat geklappt, auch wenn das Fenster zu ist.
    fn pling(&self) {
        let n = 48_000 / 5;
        let pcm = (0..n)
            .flat_map(|i| {
                let t = i as f32 / 48_000.0;
                let hz = if t < 0.07 { 880.0 } else { 1320.0 };
                let v = ((t * hz * std::f32::consts::TAU).sin() * (-t * 14.0).exp() * 9000.0) as i16;
                [v, v]
            })
            .collect();
        self.ton.nur_kopf(Befehl::Spiele { id: "pling".into(), pcm: Arc::new(pcm), gain: 1.0 });
    }

    /// Legt eine Audiodatei als Sound an.
    async fn anlegen(self: &Arc<Self>, name: &str, farbe: &str, quelle: &str, daten: Vec<u8>, board: &str) -> Result<String> {
        let (k, daten) = tokio::task::spawn_blocking(move || klang::lade(daten.clone()).map(|k| (k, daten))).await??;
        let id = bestand::neue_id();
        let s = Sound {
            id: id.clone(),
            name: bestand::kurz(name, "Sound"),
            farbe: bestand::farbe(farbe, name),
            datei: format!("{id}.audio"),
            ms: k.ms,
            gain: k.gain,
            laut: 1.0,
            quelle: quelle.into(),
        };
        {
            let mut b = self.bestand.lock().unwrap();
            bestand::schreibe(&b.pfad(&s), &daten)?;
            b.sounds.push(s);
            b.ins_board(board, &id);
        }
        self.cache.lock().unwrap().merke(&id, Arc::new(k.pcm));
        self.geaendert();
        Ok(id)
    }

    /// Lädt Funde in ein Board. Bereits vorhandene Sounds werden nicht doppelt geladen.
    pub async fn uebernehmen(self: &Arc<Self>, funde: Vec<Fund>, board: &str) -> Result<Value> {
        let _s = self.import_sperre.lock().await;
        let gesamt = funde.len();
        if gesamt == 0 || gesamt > 1000 {
            bail!("Es müssen zwischen 1 und 1000 Sounds sein.");
        }
        // Reihenfolge der Seite behalten, auch wenn die Downloads durcheinander fertig werden.
        let (mut fertig, mut fehler, mut letzter) = (0, 0, String::new());
        let mut ids: Vec<Option<String>> = vec![None; gesamt];
        let mut strom = futures_util::stream::iter(funde.into_iter().enumerate())
            .map(|(i, f)| async move {
                let da = self.bestand.lock().unwrap().sounds.iter().find(|s| !f.mp3.is_empty() && s.quelle == f.mp3).map(|s| s.id.clone());
                if let Some(id) = da {
                    self.bestand.lock().unwrap().ins_board(board, &id);
                    return (i, Ok(id));
                }
                let r = async { self.anlegen(&f.name, &f.farbe, &f.mp3, holen::datei(&self.netz, &f.mp3).await?, board).await }.await;
                (i, r)
            })
            .buffer_unordered(6);
        while let Some((i, r)) = strom.next().await {
            match r {
                Ok(id) => ids[i] = Some(id),
                Err(e) => {
                    fehler += 1;
                    letzter = e.to_string();
                }
            }
            fertig += 1;
            if gesamt > 1 {
                self.melde(json!({"t": "import", "fertig": fertig, "gesamt": gesamt}));
            }
        }
        drop(strom);
        let ids: Vec<String> = ids.into_iter().flatten().collect();
        if ids.is_empty() {
            bail!(letzter);
        }
        if let Some(b) = self.bestand.lock().unwrap().board(board) {
            b.sounds.retain(|s| !ids.contains(s));
            b.sounds.extend(ids.iter().cloned());
        }
        self.geaendert();
        self.pling();
        Ok(json!({"ids": ids, "neu": ids.len(), "fehler": fehler, "board": board}))
    }

    pub async fn hochgeladen(self: &Arc<Self>, name: &str, daten: Vec<u8>) -> Result<Value> {
        let board = self.bestand.lock().unwrap().aktiv.clone();
        let id = self.anlegen(&holen::name_aus_url(name), "", "", daten, &board).await?;
        Ok(json!({"id": id}))
    }

    /// Ganze Listen bekommen ein eigenes Board, Einzelsounds landen im aktiven.
    pub async fn import_text(self: &Arc<Self>, t: &str) -> Result<Value> {
        let links = holen::links(t);
        if links.is_empty() {
            bail!("Das ist kein Link.");
        }
        let mut einzeln = Vec::new();
        let mut antwort = Value::Null;
        for l in links.into_iter().take(200) {
            let s = holen::aufloesen(&self.netz, l).await?;
            match s.board {
                Some(name) => antwort = self.als_board(&name, s.funde).await?,
                None => einzeln.extend(s.funde),
            }
        }
        if !einzeln.is_empty() {
            let b = self.bestand.lock().unwrap().aktiv.clone();
            antwort = self.uebernehmen(einzeln, &b).await?;
        }
        Ok(antwort)
    }

    pub async fn als_board(self: &Arc<Self>, name: &str, funde: Vec<Fund>) -> Result<Value> {
        // Gleicher Name: vorhandenes Board ergänzen statt ein zweites anlegen.
        let (id, neu) = {
            let mut b = self.bestand.lock().unwrap();
            let name = bestand::kurz(name, "MyInstants");
            match b.boards.iter().find(|x| x.name == name).map(|x| x.id.clone()) {
                Some(i) => (i, false),
                None => (b.neues_board(&name), true),
            }
        };
        let vorher = std::mem::replace(&mut self.bestand.lock().unwrap().aktiv, id.clone());
        self.geaendert();
        let r = self.uebernehmen(funde, &id).await;
        if r.is_err() && neu {
            let mut b = self.bestand.lock().unwrap();
            b.board_loeschen(&id);
            b.aktiv = vorher;
        }
        self.geaendert();
        r
    }

    async fn vorhoeren(self: &Arc<Self>, mp3: &str) -> Result<Value> {
        let nr = self.vorschau.fetch_add(1, Relaxed) + 1;
        self.ton.nur_kopf(Befehl::Stopp("vorschau".into()));
        let d = holen::datei(&self.netz, mp3).await?;
        let k = tokio::task::spawn_blocking(move || klang::lade(d)).await??;
        // Inzwischen etwas anderes angeklickt? Dann diesen nicht mehr abspielen.
        if self.vorschau.load(Relaxed) == nr {
            self.ton.nur_kopf(Befehl::Spiele { id: "vorschau".into(), pcm: Arc::new(k.pcm), gain: k.gain });
        }
        Ok(json!({"ms": k.ms}))
    }

    fn funde(v: &Value) -> Result<Vec<Fund>> {
        let f: Vec<Fund> = serde_json::from_value(v["funde"].clone()).map_err(|_| anyhow!("Ungültige Sound-Liste."))?;
        if f.iter().any(|f| !reqwest::Url::parse(&f.mp3).is_ok_and(|u| holen::ist_myinstants(&u))) {
            bail!("Von hier werden nur Sounds von MyInstants übernommen.");
        }
        Ok(f)
    }

    pub async fn befehl(self: &Arc<Self>, v: &Value) -> Result<Value> {
        let mut mit_aenderung = true;
        let antwort = match v["op"].as_str().unwrap_or("") {
            "spiele" => return self.spiele(text(v, "id")?, serde_json::from_value(v["nochmal"].clone()).ok()).await,
            "stopp" => {
                self.vorschau.fetch_add(1, Relaxed);
                self.stopp(v["id"].as_str());
                return Ok(Value::Null);
            }
            "stumm" => return Ok(json!({"stumm": self.stumm(v["an"].as_bool())})),
            "zustand" => return Ok(self.zustand()),
            "pling" => {
                self.pling();
                return Ok(Value::Null);
            }
            "import" => return self.import_text(text(v, "text")?).await,
            "suche" => {
                let f = holen::suche(&self.netz, v["wort"].as_str().unwrap_or(""), v["seite"].as_u64().unwrap_or(1) as u32).await?;
                return Ok(json!({"funde": f}));
            }
            "vorhoeren" => {
                let u = text(v, "mp3")?;
                if !reqwest::Url::parse(u).is_ok_and(|u| holen::ist_myinstants(&u)) {
                    bail!("Vorhören geht nur bei MyInstants.");
                }
                return self.vorhoeren(u).await;
            }
            "uebernehmen" => {
                let f = Self::funde(v)?;
                return match v["board_name"].as_str() {
                    Some(n) => self.als_board(n, f).await,
                    None => {
                        let b = self.bestand.lock().unwrap().aktiv.clone();
                        self.uebernehmen(f, &b).await
                    }
                };
            }
            "board_neu" => {
                let mut b = self.bestand.lock().unwrap();
                let id = b.neues_board(v["name"].as_str().unwrap_or("Neues Board"));
                b.aktiv = id.clone();
                json!({"id": id})
            }
            "board_name" => {
                let n = bestand::kurz(text(v, "name")?, "Board");
                self.bestand.lock().unwrap().board(text(v, "id")?).ok_or_else(|| anyhow!("Board fehlt."))?.name = n;
                Value::Null
            }
            "board_weg" => {
                self.bestand.lock().unwrap().board_loeschen(text(v, "id")?);
                Value::Null
            }
            "board_aktiv" | "board_schritt" => {
                {
                    let mut b = self.bestand.lock().unwrap();
                    let n = b.boards.len() as i64;
                    let i = match v["id"].as_str() {
                        Some(id) => b.boards.iter().position(|x| x.id == id).ok_or_else(|| anyhow!("Board fehlt."))? as i64,
                        None => b.boards.iter().position(|x| x.id == b.aktiv).unwrap_or(0) as i64 + v["um"].as_i64().unwrap_or(1),
                    };
                    b.aktiv = b.boards[i.rem_euclid(n) as usize].id.clone();
                }
                let k = self.clone();
                tokio::spawn(async move { k.aufwaermen().await });
                Value::Null
            }
            "sound_aendern" => {
                let mut b = self.bestand.lock().unwrap();
                let id = text(v, "id")?;
                let s = b.sounds.iter_mut().find(|s| s.id == id).ok_or_else(|| anyhow!("Sound fehlt."))?;
                if let Some(n) = v["name"].as_str() {
                    s.name = bestand::kurz(n, "Sound");
                }
                if let Some(f) = v["farbe"].as_str() {
                    s.farbe = bestand::farbe(f, &s.name);
                }
                if let Some(l) = v["laut"].as_f64() {
                    s.laut = (l as f32).clamp(0.0, 3.0);
                }
                Value::Null
            }
            "sound_weg" => {
                let id = text(v, "id")?;
                self.stopp(Some(id));
                let mut b = self.bestand.lock().unwrap();
                let akt = b.aktiv.clone();
                b.board(v["board"].as_str().unwrap_or(&akt)).ok_or_else(|| anyhow!("Board fehlt."))?.sounds.retain(|s| s != id);
                b.aufraeumen();
                drop(b);
                self.cache.lock().unwrap().vergiss(id);
                Value::Null
            }
            "sortieren" => {
                let neu: Vec<String> = serde_json::from_value(v["sounds"].clone())?;
                let mut b = self.bestand.lock().unwrap();
                let bo = b.board(text(v, "board")?).ok_or_else(|| anyhow!("Board fehlt."))?;
                // Nur umsortieren, nie dabei etwas verlieren oder erfinden.
                let mut r: Vec<String> = neu.into_iter().filter(|s| bo.sounds.contains(s)).collect();
                r.dedup();
                r.extend(bo.sounds.iter().filter(|s| !r.contains(s)).cloned().collect::<Vec<_>>());
                bo.sounds = r;
                Value::Null
            }
            "einstellungen" => {
                {
                    let mut b = self.bestand.lock().unwrap();
                    let mut e = serde_json::to_value(&b.einstellungen)?;
                    for k in ["laut_andere", "laut_ich", "rauschfilter", "nochmal", "zwischenablage", "autostart", "sonar_schutz", "mikro", "kopfhoerer"] {
                        if let Some(x) = v.get(k) {
                            e[k] = x.clone();
                        }
                    }
                    let mut neu: bestand::Einstellungen = serde_json::from_value(e).map_err(|_| anyhow!("Ungültige Einstellung."))?;
                    neu.laut_andere = neu.laut_andere.clamp(0.0, 1.0);
                    neu.laut_ich = neu.laut_ich.clamp(0.0, 1.0);
                    b.einstellungen = neu;
                }
                self.regler_setzen();
                #[cfg(windows)]
                if v["sonar_schutz"] == false {
                    let _ = tokio::task::spawn_blocking(|| {
                        crate::ton_win::com();
                        crate::ton_win::sonar_schutz(false)
                    })
                    .await?;
                }
                #[cfg(windows)]
                if v.get("autostart").is_some() {
                    crate::win::autostart(self.bestand.lock().unwrap().einstellungen.autostart)?;
                }
                Value::Null
            }
            op => {
                mit_aenderung = false;
                self.system(op, v).await?
            }
        };
        if mit_aenderung {
            self.geaendert();
        }
        Ok(antwort)
    }

    /// Alles, was Windows braucht: Geräte, Einrichtung, Stream-Test, Update.
    #[cfg(windows)]
    async fn system(self: &Arc<Self>, op: &str, _v: &Value) -> Result<Value> {
        let k = self.clone();
        let op = op.to_string();
        tokio::task::spawn_blocking(move || crate::win::befehl(&k, &op)).await?
    }
    #[cfg(not(windows))]
    async fn system(self: &Arc<Self>, op: &str, _v: &Value) -> Result<Value> {
        match op {
            "geraete" => Ok(json!({"mikros": [{"id": "m1", "name": "Mikrofon (RØDE NT-USB)"}], "kopfhoerer": [{"id": "k1", "name": "Kopfhörer (Arctis Nova 7)"}, {"id": "k2", "name": "SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)"}, {"id": "k3", "name": "LG ULTRAGEAR (NVIDIA High Definition Audio)"}]})),
            "einrichten" => {
                for (i, t) in ["kopieren", "kabel", "mikro", "streamdeck"].iter().enumerate() {
                    self.melde(json!({"t": "einrichtung", "schritt": t, "stand": "läuft"}));
                    tokio::time::sleep(Duration::from_millis(300 + 100 * i as u64)).await;
                    self.melde(json!({"t": "einrichtung", "schritt": t, "stand": "fertig"}));
                }
                self.bestand.lock().unwrap().einstellungen.eingerichtet = true;
                self.geaendert();
                Ok(json!({"neustart": false, "streamdeck": true}))
            }
            "schutztest" => Ok(json!({"gueltig": true, "mikro_dicht": true, "sounds_dicht": true})),
            "update_pruefen" => Ok(json!({"neu": null})),
            "hoerprobe" => {
                tokio::time::sleep(Duration::from_secs(3)).await;
                Ok(json!({"spitze": 0.2}))
            }
            "bericht" => Ok(json!({"text": "MorniBoard, Testbericht"})),
            _ => bail!("Unbekannter Befehl „{op}“."),
        }
    }
}
