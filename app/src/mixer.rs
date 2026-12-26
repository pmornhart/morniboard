//! Mischt Mikrofon und Sounds. Kennt kein Betriebssystem und ist darum überall testbar.
//! Es gibt zwei Mischer: einen fürs virtuelle Mikrofon (Mikro + Sounds) und einen
//! für den Kopfhörer (nur Sounds, das eigene Mikrofon kommt dort nie an).

use nnnoiseless::DenoiseState;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

pub const RATE: u32 = 48_000;

/// Werte, die Oberfläche und Tonspuren gemeinsam nutzen (f32 als Bits in AtomicU32).
pub struct Regler {
    pub laut_andere: AtomicU32,
    pub laut_ich: AtomicU32,
    pub mikro_stumm: AtomicBool,
    pub rauschfilter: AtomicBool,
    pub mikro_rate: AtomicU32,
    pub pegel_mikro: AtomicU32,
    pub pegel_aus: AtomicU32,
    /// Geglätteter Füllstand des Mikrofonpuffers in Mikrosekunden.
    pub puffer_us: AtomicU32,
}

impl Default for Regler {
    fn default() -> Self {
        Self {
            laut_andere: AtomicU32::new(0.8f32.to_bits()),
            laut_ich: AtomicU32::new(0.5f32.to_bits()),
            mikro_stumm: AtomicBool::new(false),
            rauschfilter: AtomicBool::new(false),
            mikro_rate: AtomicU32::new(RATE),
            pegel_mikro: AtomicU32::new(0),
            pegel_aus: AtomicU32::new(0),
            puffer_us: AtomicU32::new(0),
        }
    }
}

pub fn setze(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Relaxed)
}
pub fn lies(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Relaxed))
}
fn spitze(a: &AtomicU32, v: f32) {
    if v > lies(a) {
        setze(a, v)
    }
}
/// Liest den Spitzenwert und setzt ihn zurück.
pub fn nimm_spitze(a: &AtomicU32) -> f32 {
    f32::from_bits(a.swap(0, Relaxed))
}

pub enum Befehl {
    /// PCM: 48 kHz, Stereo, verschachtelt.
    Spiele { id: String, pcm: Arc<Vec<i16>>, gain: f32 },
    Stopp(String),
    AllesStopp,
    /// Leiser Prüfton für den Stream-Schutz-Test, unabhängig von den Reglern.
    Ton { hz: f32, ms: u32, amp: f32 },
}

struct Stimme {
    id: String,
    pcm: Arc<Vec<i16>>,
    pos: usize,
    gain: f32,
    /// 1.0 = voll, sinkt nach Stopp in 5 ms auf 0 (kein Knacken).
    blende: f32,
    endet: bool,
}

struct Ton {
    phase: f32,
    schritt: f32,
    rest: u32,
    amp: f32,
}

pub struct Mischer {
    rx: Receiver<Befehl>,
    regler: Arc<Regler>,
    mikro: Option<MikroEingang>,
    stimmen: Vec<Stimme>,
    toene: Vec<Ton>,
}

const BLENDE: f32 = 1.0 / (0.005 * RATE as f32);

impl Mischer {
    pub fn new(rx: Receiver<Befehl>, regler: Arc<Regler>, mikro: Option<rtrb::Consumer<[f32; 2]>>) -> Self {
        Self {
            rx,
            regler,
            mikro: mikro.map(MikroEingang::new),
            stimmen: Vec::with_capacity(32),
            toene: Vec::new(),
        }
    }

    fn befehle(&mut self) {
        while let Ok(b) = self.rx.try_recv() {
            match b {
                Befehl::Spiele { id, pcm, gain } => {
                    // Mehr als 32 gleichzeitig will niemand hören.
                    if self.stimmen.len() >= 32 {
                        self.stimmen.remove(0);
                    }
                    self.stimmen.push(Stimme { id, pcm, pos: 0, gain, blende: 1.0, endet: false });
                }
                Befehl::Stopp(id) => self.stimmen.iter_mut().filter(|s| s.id == id).for_each(|s| s.endet = true),
                Befehl::AllesStopp => self.stimmen.iter_mut().for_each(|s| s.endet = true),
                Befehl::Ton { hz, ms, amp } => self.toene.push(Ton {
                    phase: 0.0,
                    schritt: hz * std::f32::consts::TAU / RATE as f32,
                    rest: ms * RATE / 1000,
                    amp,
                }),
            }
        }
    }

    /// Füllt `aus` mit Stereo-Frames. `block_frames` ist die Blockgröße der Ausgabe.
    pub fn fuelle(&mut self, aus: &mut [[f32; 2]]) {
        self.befehle();
        aus.fill([0.0; 2]);
        let r = self.regler.clone();

        let laut = lies(if self.mikro.is_some() { &r.laut_andere } else { &r.laut_ich });
        for s in &mut self.stimmen {
            let g = s.gain * laut / 32768.0;
            for f in aus.iter_mut() {
                if s.pos + 1 >= s.pcm.len() || s.blende <= 0.0 {
                    s.pos = usize::MAX - 1;
                    break;
                }
                f[0] += s.pcm[s.pos] as f32 * g * s.blende;
                f[1] += s.pcm[s.pos + 1] as f32 * g * s.blende;
                s.pos += 2;
                if s.endet {
                    s.blende -= BLENDE;
                }
            }
        }
        self.stimmen.retain(|s| s.pos + 1 < s.pcm.len());

        for t in &mut self.toene {
            for f in aus.iter_mut().take(t.rest as usize) {
                let v = t.phase.sin() * t.amp;
                f[0] += v;
                f[1] += v;
                t.phase = (t.phase + t.schritt) % std::f32::consts::TAU;
            }
            t.rest = t.rest.saturating_sub(aus.len() as u32);
        }
        self.toene.retain(|t| t.rest > 0);

        if let Some(m) = &mut self.mikro {
            m.mische_dazu(aus, &r);
        }
        let mut sp = 0f32;
        for f in aus.iter_mut() {
            for v in f.iter_mut() {
                *v = begrenze(*v);
                sp = sp.max(v.abs());
            }
        }
        if self.mikro.is_some() {
            spitze(&r.pegel_aus, sp);
        }
    }
}

/// Bis 0,8 unverändert, darüber weich gegen 1,0. So übersteuert nichts, auch bei lauten Memes.
fn begrenze(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.8 {
        v
    } else {
        v.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

/// Holt das Mikrofon aus dem Ringpuffer. Mikrofon und virtuelles Kabel haben eigene Uhren,
/// die leicht auseinanderlaufen. Statt den Puffer (und damit die Verzögerung) wachsen zu lassen,
/// wird die Abspielrate unhörbar um höchstens 0,5 % nachgeregelt.
struct MikroEingang {
    rx: rtrb::Consumer<[f32; 2]>,
    hist: [[f32; 2]; 4],
    frac: f64,
    laeuft: bool,
    fuell: f64,
    lautstaerke: f32,
    filter: Option<Filter>,
}

/// Ziel-Füllstand über der eigenen Blockgröße. Klein halten: das ist direkt Verzögerung.
const ZIEL_MS: f64 = 8.0;

impl MikroEingang {
    fn new(rx: rtrb::Consumer<[f32; 2]>) -> Self {
        Self { rx, hist: [[0.0; 2]; 4], frac: 0.0, laeuft: false, fuell: 0.0, lautstaerke: 1.0, filter: None }
    }

    fn mische_dazu(&mut self, aus: &mut [[f32; 2]], r: &Regler) {
        let rate = r.mikro_rate.load(Relaxed).max(8000) as f64;
        let basis = rate / RATE as f64;
        let ziel = rate * ZIEL_MS / 1000.0 + aus.len() as f64 * basis;
        let da = self.rx.slots() as f64;

        if !self.laeuft {
            if da < ziel {
                return;
            }
            self.laeuft = true;
            self.fuell = da;
        }
        // Zu viel angesammelt (z. B. nach einem Ruckler): alten Ton wegwerfen statt hinterherhinken.
        if da > ziel + rate * 0.040 {
            let weg = (da - ziel) as usize;
            if let Ok(c) = self.rx.read_chunk(weg) {
                c.commit_all();
            }
            self.fuell = ziel;
        }
        self.fuell += (self.rx.slots() as f64 - self.fuell) * 0.02;
        r.puffer_us.store((self.fuell / rate * 1e6) as u32, Relaxed);
        let schritt = basis * (1.0 + ((self.fuell - ziel) / ziel * 0.01).clamp(-0.005, 0.005));

        let soll = if r.mikro_stumm.load(Relaxed) { 0.0 } else { 1.0 };
        let filter_an = r.rauschfilter.load(Relaxed);
        if filter_an && self.filter.is_none() {
            self.filter = Some(Filter::new());
        } else if !filter_an {
            self.filter = None;
        }

        let mut sp = 0f32;
        for f in aus.iter_mut() {
            while self.frac >= 1.0 {
                match self.rx.pop() {
                    Ok(n) => {
                        self.hist = [self.hist[1], self.hist[2], self.hist[3], n];
                        self.frac -= 1.0;
                    }
                    Err(_) => {
                        // Leergelaufen: kurz neu puffern.
                        self.laeuft = false;
                        self.hist = [[0.0; 2]; 4];
                        self.frac = 0.0;
                        return;
                    }
                }
            }
            let t = self.frac as f32;
            let mut v = [hermite(&self.hist, 0, t), hermite(&self.hist, 1, t)];
            self.frac += schritt;
            if let Some(fi) = &mut self.filter {
                let m = fi.schritt((v[0] + v[1]) * 0.5);
                v = [m, m];
            }
            self.lautstaerke += (soll - self.lautstaerke) * 0.004;
            for k in 0..2 {
                let x = v[k] * self.lautstaerke;
                sp = sp.max(x.abs());
                f[k] += x;
            }
        }
        spitze(&r.pegel_mikro, sp);
    }
}

fn hermite(h: &[[f32; 2]; 4], k: usize, t: f32) -> f32 {
    let (a, b, c, d) = (h[0][k], h[1][k], h[2][k], h[3][k]);
    let c1 = 0.5 * (c - a);
    let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    ((c3 * t + c2) * t + c1) * t + b
}

/// RNNoise in 10-ms-Blöcken (kostet genau 10 ms Verzögerung).
struct Filter {
    st: Box<DenoiseState<'static>>,
    ein: Vec<f32>,
    aus: Vec<f32>,
    pos: usize,
}

impl Filter {
    fn new() -> Self {
        let n = DenoiseState::FRAME_SIZE;
        Self { st: DenoiseState::new(), ein: vec![0.0; n], aus: vec![0.0; n], pos: 0 }
    }
    fn schritt(&mut self, x: f32) -> f32 {
        let y = self.aus[self.pos] / 32768.0;
        self.ein[self.pos] = x * 32768.0;
        self.pos += 1;
        if self.pos == self.ein.len() {
            self.st.process_frame(&mut self.aus, &self.ein);
            self.pos = 0;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// Simuliert Mikrofon und Ausgabe mit unterschiedlich schnellen Uhren und misst die Verzögerung.
    fn simuliere(rate: u32, abweichung: f64, sekunden: usize) -> (f64, usize) {
        let r = Arc::new(Regler::default());
        r.mikro_rate.store(rate, Relaxed);
        let (mut tx, rx) = rtrb::RingBuffer::new(rate as usize);
        let (_c, crx) = channel();
        let mut m = Mischer::new(crx, r.clone(), Some(rx));
        let mut aus = vec![[0f32; 2]; 480];
        let (mut offen, mut pos, mut luecken, mut max_ms) = (0f64, 0u64, 0usize, 0f64);
        for block in 0..sekunden * 100 {
            offen += rate as f64 / 100.0 * (1.0 + abweichung);
            while offen >= 1.0 {
                // Rampe als Zeitstempel: der Wert verrät, wann der Frame aufgenommen wurde.
                pos += 1;
                let _ = tx.push([0.5, 0.5]);
                offen -= 1.0;
            }
            m.fuelle(&mut aus);
            if block > 100 {
                luecken += aus.iter().filter(|f| f[0] < 0.3).count();
                max_ms = max_ms.max(r.puffer_us.load(Relaxed) as f64 / 1000.0);
            }
        }
        assert!(pos > 0);
        (max_ms, luecken)
    }

    #[test]
    fn mikro_bleibt_unter_30_ms_und_lueckenlos() {
        for (rate, ab) in [(48000, 0.0), (48000, 0.0005), (48000, -0.0005), (44100, 0.0003), (16000, 0.0), (96000, -0.0002)] {
            let (ms, luecken) = simuliere(rate, ab, 60);
            assert!(ms < 30.0, "Puffer {ms} ms bei {rate} Hz, Abweichung {ab}");
            assert_eq!(luecken, 0, "Lücken bei {rate} Hz, Abweichung {ab}");
        }
    }

    #[test]
    fn stau_wird_abgebaut() {
        let r = Arc::new(Regler::default());
        let (mut tx, rx) = rtrb::RingBuffer::new(48000);
        let (_c, crx) = channel();
        let mut m = Mischer::new(crx, r, Some(rx));
        for _ in 0..40000 {
            tx.push([0.1, 0.1]).unwrap();
        }
        let mut aus = vec![[0f32; 2]; 480];
        m.fuelle(&mut aus);
        assert!(48000 - tx.slots() < 1000, "alter Ton muss sofort weg sein");
    }

    #[test]
    fn kopfhoerer_enthaelt_nie_das_mikro() {
        let r = Arc::new(Regler::default());
        let (_c, crx) = channel();
        let mut m = Mischer::new(crx, r, None);
        let mut aus = vec![[1f32; 2]; 480];
        m.fuelle(&mut aus);
        assert!(aus.iter().all(|f| f[0] == 0.0));
    }

    #[test]
    fn sound_spielt_stoppt_und_uebersteuert_nie() {
        let r = Arc::new(Regler::default());
        setze(&r.laut_ich, 1.0);
        let (tx, crx) = channel();
        let mut m = Mischer::new(crx, r, None);
        let pcm = Arc::new(vec![30000i16; 96000]);
        for i in 0..8 {
            tx.send(Befehl::Spiele { id: i.to_string(), pcm: pcm.clone(), gain: 2.0 }).unwrap();
        }
        let mut aus = vec![[0f32; 2]; 480];
        m.fuelle(&mut aus);
        assert!(aus.iter().all(|f| f[0] > 0.8 && f[0] <= 1.0));
        tx.send(Befehl::AllesStopp).unwrap();
        m.fuelle(&mut aus);
        m.fuelle(&mut aus);
        assert!(aus.iter().all(|f| f[0] == 0.0));
        assert!(m.stimmen.is_empty());
    }

    #[test]
    fn mikro_stumm_wirkt() {
        let r = Arc::new(Regler::default());
        r.mikro_stumm.store(true, Relaxed);
        let (mut tx, rx) = rtrb::RingBuffer::new(48000);
        let (_c, crx) = channel();
        let mut m = Mischer::new(crx, r, Some(rx));
        let mut aus = vec![[0f32; 2]; 480];
        for _ in 0..100 {
            for _ in 0..480 {
                let _ = tx.push([0.5, 0.5]);
            }
            m.fuelle(&mut aus);
        }
        assert!(aus.iter().all(|f| f[0].abs() < 0.001));
    }
}
