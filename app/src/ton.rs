//! Tonwerk: verbindet die Mischer mit den Geräten. Auf Windows über WASAPI (ton_win),
//! sonst über eine Attrappe im Takt der Uhr, damit sich alles andere testen lässt.

use crate::mixer::{Befehl, Mischer, Regler};
use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

#[derive(Clone, Serialize, Default, PartialEq)]
pub struct Status {
    /// Erst wenn die Geräte einmal in Ruhe geprüft sind, darf die Oberfläche über „nicht eingerichtet“ urteilen.
    pub geprueft: bool,
    /// Mikrofon, auf das Discord gerade hört, falls es nicht das von MorniBoard ist.
    pub discord_falsch: String,
    /// Ein anderes Programm stellt das Windows-Standardmikrofon ständig um: dessen Gerät.
    pub streit: String,
    /// Der Kopfhörer (oder MorniBoard darauf) ist in Windows stumm oder fast auf null.
    pub kopf_leise: bool,
    pub kabel_da: bool,
    pub mikro: String,
    pub kopfhoerer: String,
    /// "exklusiv" | "markiert" | "offen" | "" (läuft noch nicht)
    pub schutz: String,
    pub schutz_kopf: bool,
    /// SteelSeries Sonar: "" = nicht da, "bereit" = da, Discord hört gerade nicht zu, "dicht" = Discord dort stumm.
    pub sonar: String,
    pub fehler_mikro: String,
    pub fehler_kabel: String,
    pub fehler_kopf: String,
    /// Blockgrößen der Geräte in Millisekunden, für die Anzeige der Verzögerung.
    pub ms_mikro: f32,
    pub ms_kabel: f32,
}

/// Welche Geräte gerade benutzt werden sollen (Windows-IDs).
#[derive(Clone, Default, PartialEq)]
pub struct Ziele {
    pub mikro: Option<String>,
    pub kabel: Option<String>,
    pub kopf: Option<String>,
}

#[derive(Default)]
pub struct Gemeinsam {
    pub ziele: Mutex<Ziele>,
    /// Zählt hoch, wenn sich das jeweilige Ziel ändert: Mikro, Kabel, Kopfhörer.
    pub gen: [AtomicU32; 3],
    pub status: Mutex<Status>,
}

impl Gemeinsam {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn setze_ziele(&self, neu: Ziele) {
        let mut z = self.ziele.lock().unwrap();
        for (i, anders) in [z.mikro != neu.mikro, z.kabel != neu.kabel, z.kopf != neu.kopf].into_iter().enumerate() {
            if anders {
                self.gen[i].fetch_add(1, Relaxed);
            }
        }
        *z = neu;
    }
    pub fn status(&self, f: impl FnOnce(&mut Status)) {
        f(&mut self.status.lock().unwrap())
    }
}

pub struct Tonwerk {
    kabel: Mutex<Sender<Befehl>>,
    kopf: Mutex<Sender<Befehl>>,
    pub regler: Arc<Regler>,
    pub gemeinsam: Arc<Gemeinsam>,
}

impl Tonwerk {
    pub fn starten() -> Self {
        let regler = Arc::new(Regler::default());
        let gemeinsam = Arc::new(Gemeinsam::default());
        // 1 Sekunde Platz bei 192 kHz; der Mischer hält den Füllstand bei wenigen ms.
        let (mic_tx, mic_rx) = rtrb::RingBuffer::new(192_000);
        let (kabel, kabel_rx) = channel();
        let (kopf, kopf_rx) = channel();
        let m_kabel = Mischer::new(kabel_rx, regler.clone(), Some(mic_rx));
        let m_kopf = Mischer::new(kopf_rx, regler.clone(), None);
        #[cfg(windows)]
        crate::ton_win::starten(regler.clone(), gemeinsam.clone(), mic_tx, m_kabel, m_kopf);
        #[cfg(not(windows))]
        attrappe(regler.clone(), gemeinsam.clone(), mic_tx, m_kabel, m_kopf);
        Self { kabel: Mutex::new(kabel), kopf: Mutex::new(kopf), regler, gemeinsam }
    }

    pub fn alle(&self, f: impl Fn() -> Befehl) {
        let _ = self.kabel.lock().unwrap().send(f());
        let _ = self.kopf.lock().unwrap().send(f());
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn nur_kabel(&self, b: Befehl) {
        let _ = self.kabel.lock().unwrap().send(b);
    }
    pub fn nur_kopf(&self, b: Befehl) {
        let _ = self.kopf.lock().unwrap().send(b);
    }
}

#[cfg(not(windows))]
fn attrappe(regler: Arc<Regler>, g: Arc<Gemeinsam>, mut mic: rtrb::Producer<[f32; 2]>, mut a: Mischer, mut b: Mischer) {
    regler.mikro_rate.store(48_000, Relaxed);
    g.status(|s| {
        *s = Status {
            geprueft: true,
            kabel_da: true,
            mikro: "Mikrofon (RØDE NT-USB)".into(),
            kopfhoerer: "Kopfhörer (Arctis Nova 7)".into(),
            schutz: "exklusiv".into(),
            schutz_kopf: true,
            sonar: "dicht".into(),
            ms_mikro: 10.0,
            ms_kabel: 5.0,
            ..Default::default()
        }
    });
    std::thread::spawn(move || {
        let mut aus = vec![[0f32; 2]; 480];
        let mut naechster = std::time::Instant::now();
        let mut n = 0u32;
        loop {
            for _ in 0..480 {
                n = n.wrapping_add(1);
                // Sprachähnliches An- und Abschwellen für die Pegelanzeige.
                let huelle = ((n as f32 / 9000.0).sin() * (n as f32 / 31000.0).sin()).abs();
                let v = (n as f32 * 0.03).sin() * huelle * 0.4;
                let _ = mic.push([v, v]);
            }
            a.fuelle(&mut aus);
            b.fuelle(&mut aus);
            naechster += std::time::Duration::from_millis(10);
            std::thread::sleep(naechster.saturating_duration_since(std::time::Instant::now()));
        }
    });
}
