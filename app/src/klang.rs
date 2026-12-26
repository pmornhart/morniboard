//! Audiodateien lesen: MP3, WAV, OGG, FLAC, M4A -> 48 kHz Stereo 16 Bit.

use crate::mixer::RATE;
use anyhow::{anyhow, bail, Result};
use std::io::Cursor;
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream,
    meta::MetadataOptions, probe::Hint,
};

pub struct Klang {
    pub pcm: Vec<i16>,
    pub ms: u32,
    /// Ausgleich, damit alle Sounds etwa gleich laut sind.
    pub gain: f32,
}

const MAX_SEKUNDEN: usize = 15 * 60;

pub fn lade(daten: Vec<u8>) -> Result<Klang> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(daten)), Default::default());
    let probe = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|_| anyhow!("Das ist keine Audiodatei, die ich lesen kann."))?;
    let mut format = probe.format;
    let spur = format.default_track().ok_or_else(|| anyhow!("Keine Tonspur gefunden."))?;
    let id = spur.id;
    let mut dec = symphonia::default::get_codecs()
        .make(&spur.codec_params, &DecoderOptions::default())
        .map_err(|_| anyhow!("Dieses Audioformat kann ich nicht lesen."))?;
    let mut roh: Vec<[f32; 2]> = Vec::new();
    let mut rate = spur.codec_params.sample_rate.unwrap_or(RATE);
    loop {
        let paket = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if paket.track_id() != id {
            continue;
        }
        match dec.decode(&paket) {
            Ok(buf) => {
                let spec = *buf.spec();
                rate = spec.rate;
                let ch = spec.channels.count().max(1);
                let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                sb.copy_interleaved_ref(buf);
                roh.extend(sb.samples().chunks_exact(ch).map(|c| [c[0], if ch > 1 { c[1] } else { c[0] }]));
                if roh.len() > MAX_SEKUNDEN * rate as usize {
                    bail!("Der Sound ist länger als 15 Minuten.");
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if roh.is_empty() {
        bail!("Die Datei enthält keinen Ton.");
    }
    let fertig = if rate == RATE { roh } else { umrechnen(&roh, rate) };
    let gain = ausgleich(&fertig);
    let pcm: Vec<i16> =
        fertig.iter().flat_map(|f| f.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16)).collect();
    Ok(Klang { ms: (pcm.len() as u64 / 2 * 1000 / RATE as u64) as u32, pcm, gain })
}

/// Lautheit über 50-ms-Fenster; leise Stellen zählen nicht mit.
fn ausgleich(f: &[[f32; 2]]) -> f32 {
    let mut fenster: Vec<f32> = f
        .chunks(RATE as usize / 20)
        .map(|c| (c.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / (2 * c.len()) as f32).sqrt())
        .collect();
    fenster.sort_by(f32::total_cmp);
    let laut = fenster[fenster.len() * 9 / 10].max(1e-4);
    (0.16 / laut).clamp(0.1, 6.0)
}

/// Abtastrate wandeln mit gefenstertem Sinc.
fn umrechnen(ein: &[[f32; 2]], von: u32) -> Vec<[f32; 2]> {
    const N: i64 = 12;
    let r = von as f64 / RATE as f64;
    let grenze = (1.0 / r).min(1.0);
    let n = (ein.len() as f64 / r) as usize;
    let halb = (N as f64 / grenze).ceil();
    // Vorberechneter Kern, linear interpoliert.
    const TAB: usize = 512;
    let kern: Vec<f32> = (0..=(halb as usize + 1) * TAB)
        .map(|i| {
            let x = i as f64 / TAB as f64;
            if x >= halb {
                return 0.0;
            }
            let s = std::f64::consts::PI * x * grenze;
            let sinc = if x == 0.0 { 1.0 } else { s.sin() / s };
            let w = 0.5 + 0.5 * (std::f64::consts::PI * x / halb).cos();
            (sinc * w * grenze) as f32
        })
        .collect();
    let h = halb as i64;
    (0..n)
        .map(|i| {
            let p = i as f64 * r;
            let m = p.floor() as i64;
            let mut o = [0f32; 2];
            for k in (m - h + 1).max(0)..=(m + h).min(ein.len() as i64 - 1) {
                let w = kern[((p - k as f64).abs() * TAB as f64) as usize];
                o[0] += ein[k as usize][0] * w;
                o[1] += ein[k as usize][1] * w;
            }
            o
        })
        .collect()
}

#[cfg(test)]
pub fn test_wav(rate: u32, hz: f32, sek: f32, amp: f32) -> Vec<u8> {
    let n = (rate as f32 * sek) as u32;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + n * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend((n * 2).to_le_bytes());
    for i in 0..n {
        let v = (i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * amp * 32767.0;
        b.extend((v as i16).to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wandelt_rate_und_haelt_tonhoehe() {
        let k = lade(test_wav(44100, 1000.0, 1.0, 0.5)).unwrap();
        assert!((k.ms as i32 - 1000).abs() <= 1, "{}", k.ms);
        let wechsel = k.pcm.iter().step_by(2).collect::<Vec<_>>().windows(2).filter(|w| *w[0] < 0 && *w[1] >= 0).count();
        assert!((999..=1001).contains(&wechsel), "{wechsel}");
        let max = k.pcm.iter().map(|v| v.abs()).max().unwrap();
        assert!((16000..16800).contains(&max), "{max}");
    }

    #[test]
    fn leise_sounds_werden_angehoben() {
        let laut = lade(test_wav(48000, 440.0, 0.5, 0.9)).unwrap().gain;
        let leise = lade(test_wav(48000, 440.0, 0.5, 0.05)).unwrap().gain;
        assert!(laut < 0.5 && leise > 4.0, "{laut} {leise}");
    }

    #[test]
    fn muell_gibt_fehler() {
        assert!(lade(b"<html>nope</html>".to_vec()).is_err());
        assert!(lade(vec![]).is_err());
    }
}
