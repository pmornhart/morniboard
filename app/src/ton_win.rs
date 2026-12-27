//! WASAPI: Mikrofon aufnehmen, ins virtuelle Kabel und auf den Kopfhörer spielen.
//!
//! Der Schutz vor doppelter Stimme im Discord-Stream: Discord nimmt beim Bildschirmteilen
//! den Ton aller Programme auf, egal auf welchem Gerät er landet. Darum läuft das Kabel
//! im Exklusivmodus (am Windows-Mischer vorbei, dort kann niemand mitschneiden). Geht das
//! nicht, wird die Tonspur als „nicht mitschneiden“ markiert.
#![allow(non_snake_case)]

use crate::mixer::{Mischer, Regler, RATE};
use crate::ton::{Gemeinsam, Ziele};
use anyhow::{anyhow, bail, Result};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

/// AUDCLNT_STREAMFLAGS_PREVENT_LOOPBACK_CAPTURE aus audiosessiontypes.h.
/// In der Online-Hilfe von Microsoft fehlt das Flag, darum gibt es den eingebauten Stream-Test.
const NICHT_MITSCHNEIDEN: u32 = 0x0100_0000;
const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

pub fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

// ---------- Geräte ----------

#[derive(Clone, serde::Serialize)]
pub struct Geraet {
    pub id: String,
    pub name: String,
}

impl Geraet {
    pub fn ist_kabel(&self) -> bool {
        self.name.contains("VB-Audio Virtual Cable")
    }
    /// Gerät von SteelSeries Sonar.
    pub fn ist_sonar(&self) -> bool {
        self.name.contains("SteelSeries Sonar")
    }
    /// Auf diese Geräte spielt Sonar die gefilterte Stimme. Kein Programm spielt dort sonst etwas ab.
    pub fn ist_sonar_stimme(&self) -> bool {
        self.ist_sonar() && ["- Microphone", "- Stream"].iter().any(|n| self.name.contains(n))
    }
    /// Andere virtuelle Mikrofone nimmt die Automatik nie als echtes Mikrofon.
    fn ist_virtuell(&self) -> bool {
        self.ist_kabel() || ["Voicemod", "VoiceMeeter", "Steam Streaming", "VB-Audio"].iter().any(|v| self.name.contains(v))
    }
}

fn liste() -> Result<IMMDeviceEnumerator> {
    Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? })
}

fn geraet(d: &IMMDevice) -> Result<Geraet> {
    unsafe {
        let p = d.GetId()?;
        let id = p.to_string();
        CoTaskMemFree(Some(p.0 as _));
        let w = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
        let t = &w.Anonymous.Anonymous;
        let name = if t.vt == windows::Win32::System::Variant::VT_LPWSTR { t.Anonymous.pwszVal.to_string()? } else { String::new() };
        Ok(Geraet { id: id?, name })
    }
}

pub fn geraete(aufnahme: bool) -> Result<Vec<Geraet>> {
    unsafe {
        let c = liste()?.EnumAudioEndpoints(if aufnahme { eCapture } else { eRender }, DEVICE_STATE_ACTIVE)?;
        // Ein einzelnes kaputtes Gerät darf nicht die ganze Liste kosten.
        Ok((0..c.GetCount()?).filter_map(|i| geraet(&c.Item(i).ok()?).ok()).collect())
    }
}

pub fn standard(aufnahme: bool) -> Option<Geraet> {
    unsafe { geraet(&liste().ok()?.GetDefaultAudioEndpoint(if aufnahme { eCapture } else { eRender }, eConsole).ok()?).ok() }
}

/// Undokumentierte, aber seit Windows 7 stabile Schnittstelle, die auch die Windows-Systemsteuerung nutzt.
#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    unsafe fn a1(&self) -> HRESULT;
    unsafe fn a2(&self) -> HRESULT;
    unsafe fn a3(&self) -> HRESULT;
    unsafe fn a4(&self) -> HRESULT;
    unsafe fn a5(&self) -> HRESULT;
    unsafe fn a6(&self) -> HRESULT;
    unsafe fn a7(&self) -> HRESULT;
    unsafe fn a8(&self) -> HRESULT;
    unsafe fn a9(&self) -> HRESULT;
    unsafe fn a10(&self) -> HRESULT;
    unsafe fn SetDefaultEndpoint(&self, id: PCWSTR, rolle: ERole) -> HRESULT;
}
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn setze_standard(id: &str) -> Result<()> {
    unsafe {
        let p: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let id = HSTRING::from(id);
        for r in [eConsole, eMultimedia, eCommunications] {
            p.SetDefaultEndpoint(PCWSTR(id.as_ptr()), r).ok()?;
        }
    }
    Ok(())
}

pub struct Wahl {
    pub ziele: Ziele,
    /// Aufnahmeseite des Kabels, die Discord als Mikrofon bekommt.
    pub kabel_mikro: Option<String>,
    pub echtes_mikro: Option<Geraet>,
}

/// Entscheidet, welche Geräte benutzt werden. Leere Wünsche bedeuten Automatik.
/// `fest`: Nach dem Einrichten gilt das gemerkte Mikrofon, auch wenn Windows beim Einstecken
/// einer Webcam oder eines Controllers das Standardmikrofon wechselt.
pub fn waehle(wunsch_mikro: &str, wunsch_kopf: &str, gemerkt: &str, fest: bool) -> Result<Wahl> {
    let (ein, aus) = (geraete(true)?, geraete(false)?);
    let such = |l: &[Geraet], id: &str| l.iter().find(|g| g.id == id).cloned();
    let auto = |std: Option<Geraet>, l: &[Geraet], gemerkt: &str| {
        std.clone()
            .filter(|g| !g.ist_virtuell())
            .or_else(|| such(l, gemerkt))
            .or_else(|| l.iter().find(|g| !g.ist_virtuell()).cloned())
            // Lieber ein anderes virtuelles Gerät als gar keins: Stille ohne Grund versteht niemand.
            .or_else(|| std.filter(|g| !g.ist_kabel()))
            .or_else(|| l.iter().find(|g| !g.ist_kabel()).cloned())
    };
    let mikro = such(&ein, wunsch_mikro).or_else(|| such(&ein, gemerkt).filter(|g| fest && !g.ist_virtuell())).or_else(|| auto(standard(true), &ein, gemerkt));
    // Ist Sonar der Standard-Lautsprecher, würde Sonar die Sounds ein zweites Mal ausgeben, und zwar
    // ungeschützt. Darum direkt auf den Kopfhörer spielen, den Sonar selbst benutzt.
    let kopf = such(&aus, wunsch_kopf).or_else(|| match standard(false) {
        Some(g) if g.ist_sonar() => sonar_kopfhoerer(&aus).or(Some(g)),
        g => auto(g, &aus, ""),
    });
    let kabel = aus
        .iter()
        .find(|g| g.ist_kabel() && g.name.contains("CABLE Input"))
        .or_else(|| aus.iter().find(|g| g.ist_kabel() && !g.name.contains("16")));
    let kabel_mikro = ein.iter().find(|g| g.ist_kabel()).map(|g| g.id.clone());
    Ok(Wahl {
        ziele: Ziele { mikro: mikro.as_ref().map(|g| g.id.clone()), kabel: kabel.map(|g| g.id.clone()), kopf: kopf.map(|g| g.id) },
        kabel_mikro,
        echtes_mikro: mikro,
    })
}

/// Findet das Mikrofon, aus dem wirklich etwas kommt. Ein echtes Mikrofon rauscht immer ein wenig,
/// ein totes liefert nur Nullen. Reihenfolge: Windows-Standard, gemerktes, Sonar, alle anderen.
pub fn finde_mikro(gemerkt: &str) -> Option<Geraet> {
    let std = standard(true).map(|g| g.id).unwrap_or_default();
    let mut l: Vec<Geraet> = geraete(true).ok()?.into_iter().filter(|g| !g.ist_virtuell()).collect();
    l.sort_by_key(|g| if g.id == std { 0 } else if g.id == gemerkt { 1 } else if g.ist_sonar_stimme() { 2 } else { 3 });
    let proben: Vec<_> = l.iter().map(|g| { let id = g.id.clone(); std::thread::spawn(move || hoere(&id, 900)) }).collect();
    let spitzen: Vec<f32> = proben
        .into_iter()
        .map(|p| p.join().ok().and_then(Result::ok).map_or(-1.0, |x| x.iter().fold(0f32, |a, v| a.max(v.abs()))))
        .collect();
    for (g, s) in l.iter().zip(&spitzen) {
        crate::bestand::protokoll(&format!("Mikrofonprobe: {} -> {s}", g.name));
    }
    let i = spitzen.iter().position(|s| *s > 0.0).or_else(|| spitzen.iter().position(|s| *s >= 0.0)).unwrap_or(0);
    l.get(i).cloned()
}

/// Hört Discord auf ein anderes Mikrofon als unseres? Dann dessen Name.
pub fn discord_falsch() -> Option<String> {
    let mut falsch = None;
    for g in geraete(true).ok()? {
        let aktiv = sitzungen(&g.id, "discord").is_ok_and(|l| l.iter().any(|s| unsafe { s.GetState() } == Ok(AudioSessionStateActive)));
        if aktiv && g.ist_kabel() {
            return None;
        }
        if aktiv {
            falsch = Some(g.name);
        }
    }
    falsch
}

// ---------- SteelSeries Sonar ----------

/// Name der .exe zu einer Prozessnummer, klein geschrieben.
fn programmname(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut puf = [0u16; 1024];
        let mut n = puf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(puf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        let pfad = if ok { String::from_utf16_lossy(&puf[..n as usize]) } else { String::new() };
        pfad.rsplit('\\').next().unwrap_or("").to_lowercase()
    }
}

/// Alle Tonsitzungen, die ein Programm auf einem Wiedergabegerät offen hat.
fn sitzungen(id: &str, programm: &str) -> Result<Vec<IAudioSessionControl2>> {
    unsafe {
        let m: IAudioSessionManager2 = hole(id)?.Activate(CLSCTX_ALL, None)?;
        let l = m.GetSessionEnumerator()?;
        Ok((0..l.GetCount()?)
            .filter_map(|i| l.GetSession(i).ok()?.cast::<IAudioSessionControl2>().ok())
            .filter(|s| programmname(s.GetProcessId().unwrap_or(0)).contains(programm))
            .collect())
    }
}

/// Der Kopfhörer, auf den Sonar gerade ausgibt. Gemerkt, damit Pausen nichts umschalten.
/// Gibt Sonar inzwischen woanders aus, gilt das neue Gerät.
fn sonar_kopfhoerer(aus: &[Geraet]) -> Option<Geraet> {
    static ZULETZT: Mutex<String> = Mutex::new(String::new());
    let mut z = ZULETZT.lock().unwrap();
    let mut aktiv: Vec<&Geraet> = aus
        .iter()
        .filter(|g| {
            !g.ist_sonar() && !g.ist_virtuell()
                && sitzungen(&g.id, "steelseries").is_ok_and(|l| l.iter().any(|s| unsafe { s.GetState() } == Ok(AudioSessionStateActive)))
        })
        .collect();
    // Sonar bedient manchmal mehrere Geräte zugleich: Headset vor Monitor und Lautsprecher.
    aktiv.sort_by_key(|g| {
        let n = g.name.to_lowercase();
        !["arctis", "headset", "kopfh", "headphone"].iter().any(|w| n.contains(w))
    });
    if !aktiv.is_empty() && !aktiv.iter().any(|g| g.id == *z) {
        *z = aktiv[0].id.clone();
        crate::bestand::protokoll(&format!("Sonar gibt aus auf: {}", aktiv.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(" | ")));
    }
    aus.iter().find(|g| g.id == *z).cloned()
}

/// Ist das Gerät selbst oder MorniBoard im Windows-Lautstärkemixer stumm oder fast auf null?
pub fn leise(id: &str) -> Result<bool> {
    unsafe {
        let v: windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume = hole(id)?.Activate(CLSCTX_ALL, None)?;
        if v.GetMute()?.as_bool() || v.GetMasterVolumeLevelScalar()? < 0.02 {
            return Ok(true);
        }
        for s in sitzungen(id, "morniboard")? {
            let v: ISimpleAudioVolume = s.cast()?;
            if v.GetMute()?.as_bool() || v.GetMasterVolume()? < 0.02 {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Schaltet ein Programm auf den passenden Wiedergabegeräten stumm oder wieder laut.
/// Das betrifft auch das Mitschneiden: Ein stummer Mitschnitt liefert nur Stille.
/// Gibt zurück, wie viele Sitzungen es dort gibt.
pub fn stummschalten(passt: impl Fn(&Geraet) -> bool, programm: &str, an: bool) -> Result<usize> {
    let mut n = 0;
    for g in geraete(false)?.iter().filter(|g| passt(g)) {
        for s in sitzungen(&g.id, programm)? {
            let v: ISimpleAudioVolume = s.cast()?;
            unsafe {
                if v.GetMute()?.as_bool() != an {
                    v.SetMute(an, std::ptr::null())?;
                }
            }
            n += 1;
        }
    }
    Ok(n)
}

/// Sonar spielt die gefilterte Stimme auf ein eigenes virtuelles Gerät. Discord schneidet beim
/// Streamen auch dieses Gerät mit, und die Zuschauer hören dich doppelt.
pub fn sonar_schutz(an: bool) -> Result<usize> {
    stummschalten(Geraet::ist_sonar_stimme, "discord", an)
}

// ---------- Tonspuren ----------

pub fn starten(r: Arc<Regler>, g: Arc<Gemeinsam>, mut mic: rtrb::Producer<[f32; 2]>, mut kabel: Mischer, mut kopf: Mischer) {
    let (r1, g1) = (r, g.clone());
    std::thread::spawn(move || {
        schleife(0, &g1, |id, weiter| aufnahme(id, &mut mic, &r1, &g1, weiter));
    });
    let g2 = g.clone();
    std::thread::spawn(move || {
        schleife(1, &g2, |id, weiter| ins_kabel(id, &mut kabel, &g2, weiter));
    });
    std::thread::spawn(move || {
        schleife(2, &g, |id, weiter| auf_kopfhoerer(id, &mut kopf, &g, weiter));
    });
}

/// Hält eine Tonspur am Leben: Gerät weg, umgesteckt oder Fehler -> neu verbinden.
fn schleife(nr: usize, g: &Gemeinsam, mut lauf: impl FnMut(&str, &dyn Fn() -> bool) -> Result<()>) {
    com();
    unsafe {
        let mut i = 0;
        let _ = AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut i);
    }
    loop {
        let gen = g.gen[nr].load(Relaxed);
        let id = {
            let z = g.ziele.lock().unwrap();
            [&z.mikro, &z.kabel, &z.kopf][nr].clone()
        };
        let fehler = match &id {
            None => String::new(),
            Some(id) => lauf(id, &|| g.gen[nr].load(Relaxed) == gen).err().map(|e| e.to_string()).unwrap_or_default(),
        };
        let warte = id.is_none() || !fehler.is_empty();
        g.status(|s| {
            let f = [&mut s.fehler_mikro, &mut s.fehler_kabel, &mut s.fehler_kopf];
            *f.into_iter().nth(nr).unwrap() = fehler;
            if nr == 1 && warte {
                s.schutz.clear();
            }
        });
        if warte {
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

struct Ereignis(HANDLE);
impl Ereignis {
    fn neu() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, None)? }))
    }
    fn warte(&self) -> Result<()> {
        if unsafe { WaitForSingleObject(self.0, 2000) } != WAIT_OBJECT_0 {
            bail!("Das Gerät antwortet nicht mehr.");
        }
        Ok(())
    }
}
impl Drop for Ereignis {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn hole(id: &str) -> Result<IMMDevice> {
    Ok(unsafe { liste()?.GetDevice(&HSTRING::from(id))? })
}
fn client(id: &str) -> Result<IAudioClient> {
    Ok(unsafe { hole(id)?.Activate(CLSCTX_ALL, None)? })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Art {
    F32,
    I16,
    I24in32,
    I24,
}

fn format(art: Art, kanaele: u16, rate: u32) -> WAVEFORMATEXTENSIBLE {
    let (bits, gueltig, sub) = match art {
        Art::F32 => (32, 32, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT),
        Art::I16 => (16, 16, SUBTYPE_PCM),
        Art::I24in32 => (32, 24, SUBTYPE_PCM),
        Art::I24 => (24, 24, SUBTYPE_PCM),
    };
    let block = kanaele * bits / 8;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: kanaele,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * block as u32,
            nBlockAlign: block,
            wBitsPerSample: bits,
            cbSize: 22,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: gueltig },
        dwChannelMask: 3,
        SubFormat: sub,
    }
}
fn wfx(f: &WAVEFORMATEXTENSIBLE) -> *const WAVEFORMATEX {
    f as *const _ as *const _
}

/// Mikrofon mit der kleinsten Blockgröße, die der Treiber anbietet.
fn aufnahme(id: &str, tx: &mut rtrb::Producer<[f32; 2]>, r: &Regler, g: &Gemeinsam, weiter: &dyn Fn() -> bool) -> Result<()> {
    unsafe {
        let ev = Ereignis::neu()?;
        let schnell = || -> Result<(IAudioClient, usize, u32, f32)> {
            let c3: IAudioClient3 = hole(id)?.Activate(CLSCTX_ALL, None)?;
            let mix = c3.GetMixFormat()?;
            let (kan, rate, tag, bits) = ((*mix).nChannels, (*mix).nSamplesPerSec, (*mix).wFormatTag, (*mix).wBitsPerSample);
            let float = bits == 32
                && (tag == 3 || (tag == WAVE_FORMAT_EXTENSIBLE as u16 && { (*(mix as *const WAVEFORMATEXTENSIBLE)).SubFormat } == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT));
            let (mut std, mut grund, mut min, mut max) = (0, 0, 0, 0);
            let e = c3
                .GetSharedModeEnginePeriod(mix, &mut std, &mut grund, &mut min, &mut max)
                .and_then(|_| c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, mix, None));
            CoTaskMemFree(Some(mix as _));
            e?;
            if !float {
                bail!("kein Float-Format");
            }
            Ok((c3.cast()?, kan as usize, rate, min as f32 * 1000.0 / rate as f32))
        };
        let (c, kan, rate, ms) = match schnell() {
            Ok(x) => x,
            Err(_) => {
                let c = client(id)?;
                let f = format(Art::F32, 2, RATE);
                c.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    0,
                    0,
                    wfx(&f),
                    None,
                )?;
                (c, 2, RATE, 10.0)
            }
        };
        c.SetEventHandle(ev.0)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        r.mikro_rate.store(rate, Relaxed);
        let name = geraet(&hole(id)?)?.name;
        g.status(|s| {
            s.mikro = name;
            s.ms_mikro = ms;
            s.fehler_mikro.clear();
        });
        c.Start()?;
        while weiter() {
            ev.warte()?;
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let still = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let s = std::slice::from_raw_parts(p as *const f32, if still { 0 } else { n as usize * kan });
                for i in 0..n as usize {
                    let v = if still { [0.0; 2] } else { [s[i * kan], s[i * kan + usize::from(kan > 1)]] };
                    let _ = tx.push(v);
                }
                cap.ReleaseBuffer(n)?;
            }
        }
        let _ = c.Stop();
    }
    Ok(())
}

/// Exklusiv öffnen. Gibt Client, Format und Blockgröße zurück.
fn exklusiv(id: &str) -> Result<(IAudioClient, Art, u32)> {
    unsafe {
        let mut c = client(id)?;
        let art = [Art::I24in32, Art::I16, Art::F32, Art::I24]
            .into_iter()
            .find(|a| c.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, wfx(&format(*a, 2, RATE)), None).is_ok())
            .ok_or_else(|| anyhow!("kein exklusives Format"))?;
        let f = format(art, 2, RATE);
        let mut min = 0i64;
        c.GetDevicePeriod(None, Some(&mut min))?;
        let mut dauer = min.max(50_000);
        for versuch in 0..2 {
            match c.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, dauer, dauer, wfx(&f), None) {
                Ok(()) => break,
                Err(e) if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED && versuch == 0 => {
                    dauer = (1e7 / RATE as f64 * c.GetBufferSize()? as f64 + 0.5) as i64;
                    c = client(id)?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        let n = c.GetBufferSize()?;
        Ok((c, art, n))
    }
}

/// Geteilt öffnen (48 kHz Stereo Float, Windows wandelt). Zweiter Wert: vor Mitschnitt geschützt?
fn geteilt(id: &str, geschuetzt: bool) -> Result<(IAudioClient, bool)> {
    let f = format(Art::F32, 2, RATE);
    let basis = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    unsafe {
        if geschuetzt {
            let c = client(id)?;
            if c.Initialize(AUDCLNT_SHAREMODE_SHARED, basis | NICHT_MITSCHNEIDEN, 0, 0, wfx(&f), None).is_ok() {
                return Ok((c, true));
            }
        }
        let c = client(id)?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, basis, 0, 0, wfx(&f), None)?;
        Ok((c, false))
    }
}

unsafe fn schreibe(ziel: *mut u8, art: Art, puf: &[[f32; 2]]) {
    let w = puf.iter().flatten();
    match art {
        Art::F32 => w.enumerate().for_each(|(i, v)| *(ziel as *mut f32).add(i) = *v),
        Art::I16 => w.enumerate().for_each(|(i, v)| *(ziel as *mut i16).add(i) = (v * 32767.0) as i16),
        Art::I24in32 => w.enumerate().for_each(|(i, v)| *(ziel as *mut i32).add(i) = ((v * 8_388_607.0) as i32) << 8),
        Art::I24 => w.enumerate().for_each(|(i, v)| {
            let b = ((v * 8_388_607.0) as i32).to_le_bytes();
            std::ptr::copy_nonoverlapping(b.as_ptr(), ziel.add(i * 3), 3);
        }),
    }
}

/// Spielt, was `fuelle` liefert, bis `weiter` nein sagt.
unsafe fn abspielen(c: &IAudioClient, art: Art, exkl: bool, fuelle: &mut dyn FnMut(&mut [[f32; 2]]), weiter: &dyn Fn() -> bool) -> Result<()> {
    let ev = Ereignis::neu()?;
    c.SetEventHandle(ev.0)?;
    let gross = c.GetBufferSize()?;
    let r: IAudioRenderClient = c.GetService()?;
    let mut puf = vec![[0f32; 2]; gross as usize];
    r.GetBuffer(gross)?;
    r.ReleaseBuffer(gross, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
    c.Start()?;
    while weiter() {
        ev.warte()?;
        let n = if exkl { gross } else { gross - c.GetCurrentPadding()? };
        if n == 0 {
            continue;
        }
        fuelle(&mut puf[..n as usize]);
        let p = r.GetBuffer(n)?;
        schreibe(p, art, &puf[..n as usize]);
        r.ReleaseBuffer(n, 0)?;
    }
    let _ = c.Stop();
    Ok(())
}

fn ins_kabel(id: &str, m: &mut Mischer, g: &Gemeinsam, weiter: &dyn Fn() -> bool) -> Result<()> {
    let (c, art, schutz) = match exklusiv(id) {
        Ok((c, art, _)) => (c, art, "exklusiv"),
        Err(_) => {
            let (c, ok) = geteilt(id, true)?;
            (c, Art::F32, if ok { "markiert" } else { "offen" })
        }
    };
    let n = unsafe { c.GetBufferSize()? };
    g.status(|s| {
        s.schutz = schutz.into();
        s.ms_kabel = n as f32 * 1000.0 / RATE as f32;
        s.fehler_kabel.clear();
    });
    unsafe { abspielen(&c, art, schutz == "exklusiv", &mut |p| m.fuelle(p), weiter) }
}

fn auf_kopfhoerer(id: &str, m: &mut Mischer, g: &Gemeinsam, weiter: &dyn Fn() -> bool) -> Result<()> {
    // Ein Sonar-Gerät reicht den Ton erst durch Mitschneiden an den Kopfhörer weiter.
    // Mit dem Schutz käme dort Stille heraus, also lieber hörbar als geschützt.
    let g0 = geraet(&hole(id)?)?;
    let (c, ok) = geteilt(id, !g0.ist_sonar())?;
    let name = g0.name;
    g.status(|s| {
        s.kopfhoerer = name;
        s.schutz_kopf = ok;
        s.fehler_kopf.clear();
    });
    unsafe { abspielen(&c, Art::F32, false, &mut |p| m.fuelle(p), weiter) }
}

// ---------- Stream-Schutz-Test ----------

/// Prüftöne: ein absichtlich ungeschützter zur Kontrolle, einer im Kabel, einer im Kopfhörer.
pub const HZ: [f32; 3] = [1000.0, 1300.0, 1700.0];

/// Spielt den ungeschützten Kontrollton. Hört der Mitschnitt ihn nicht, ist der Test ungültig.
pub fn kontrollton(id: &str, ms: u64) -> Result<()> {
    let (c, _) = geteilt(id, false)?;
    let ende = Instant::now() + Duration::from_millis(ms);
    let mut n = 0u32;
    let mut f = |p: &mut [[f32; 2]]| {
        for x in p {
            let v = (n as f32 * HZ[0] * std::f32::consts::TAU / RATE as f32).sin() * 0.01;
            *x = [v, v];
            n = (n + 1) % RATE;
        }
    };
    unsafe { abspielen(&c, Art::F32, false, &mut f, &|| Instant::now() < ende) }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Fertig(HANDLE);
impl IActivateAudioInterfaceCompletionHandler_Impl for Fertig_Impl {
    fn ActivateCompleted(&self, _: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        unsafe { SetEvent(self.0) }
    }
}

/// Schneidet genau wie Discord den Ton eines Programms mit und misst die drei Prüftöne.
pub fn mitschnitt(pid: u32, ms: u64) -> Result<[f32; 3]> {
    use windows::Win32::System::Com::StructuredStorage::*;
    use windows::Win32::System::Variant::VT_BLOB;
    com();
    unsafe {
        let mut par = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        let mut pv: PROPVARIANT = std::mem::zeroed();
        (*pv.Anonymous.Anonymous).vt = VT_BLOB;
        (*pv.Anonymous.Anonymous).Anonymous.blob =
            BLOB { cbSize: std::mem::size_of_val(&par) as u32, pBlobData: &mut par as *mut _ as *mut u8 };
        let pv = std::mem::ManuallyDrop::new(pv);

        let da = Ereignis::neu()?;
        let h: IActivateAudioInterfaceCompletionHandler = Fertig(da.0).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*pv), &h)?;
        da.warte()?;
        let (mut hr, mut un) = (HRESULT(0), None);
        op.GetActivateResult(&mut hr, &mut un)?;
        hr.ok()?;
        let c: IAudioClient = un.ok_or_else(|| anyhow!("kein Mitschnitt möglich"))?.cast()?;
        let mut f = format(Art::I16, 2, RATE).Format;
        f.wFormatTag = 1;
        f.cbSize = 0;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 2_000_000, 0, &f, None)?;
        let ev = Ereignis::neu()?;
        c.SetEventHandle(ev.0)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let ende = Instant::now() + Duration::from_millis(ms);
        let mut x: Vec<f32> = Vec::new();
        while Instant::now() < ende {
            WaitForSingleObject(ev.0, 200);
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let s = std::slice::from_raw_parts(p as *const i16, n as usize * 2);
                x.extend(s.iter().step_by(2).map(|v| *v as f32 / 32768.0));
                cap.ReleaseBuffer(n)?;
            }
        }
        let _ = c.Stop();
        Ok(HZ.map(|hz| goertzel(&x, hz)))
    }
}

/// Schneidet ein ganzes Wiedergabegerät mit. Ergebnis: Kontrollton in der ersten und in der letzten Sekunde.
pub fn geraete_mitschnitt(id: &str, ms: u64) -> Result<[f32; 2]> {
    com();
    unsafe {
        let c = client(id)?;
        let f = format(Art::F32, 2, RATE);
        c.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            2_000_000, 0, wfx(&f), None,
        )?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let (start, mut vorn, mut hinten) = (Instant::now(), Vec::new(), Vec::new());
        while start.elapsed() < Duration::from_millis(ms) {
            std::thread::sleep(Duration::from_millis(10));
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let still = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let s = std::slice::from_raw_parts(p as *const f32, n as usize * 2);
                let t = start.elapsed().as_millis() as u64;
                let ziel = if t < 1000 { Some(&mut vorn) } else if t + 1000 > ms { Some(&mut hinten) } else { None };
                if let Some(z) = ziel {
                    z.extend(s.iter().step_by(2).map(|v| if still { 0.0 } else { *v }));
                }
                cap.ReleaseBuffer(n)?;
            }
        }
        let _ = c.Stop();
        Ok([goertzel(&vorn, HZ[0]), goertzel(&hinten, HZ[0])])
    }
}

/// Größte Amplitude eines Tons in 100-ms-Fenstern.
fn goertzel(x: &[f32], hz: f32) -> f32 {
    x.chunks_exact(RATE as usize / 10)
        .map(|c| {
            let k = 2.0 * (hz * std::f32::consts::TAU / RATE as f32).cos();
            let (mut a, mut b) = (0f32, 0f32);
            for (i, v) in c.iter().enumerate() {
                let w = 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / c.len() as f32).cos();
                (a, b) = (v * w + k * a - b, a);
            }
            (a * a + b * b - k * a * b).max(0.0).sqrt() * 4.0 / c.len() as f32
        })
        .fold(0.0, f32::max)
}

/// Hört ein Aufnahmegerät ab, so wie Discord es tut, und gibt den linken Kanal zurück.
pub fn hoere(id: &str, ms: u64) -> Result<Vec<f32>> {
    com();
    unsafe {
        let c = client(id)?;
        let f = format(Art::F32, 2, RATE);
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, wfx(&f), None)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let (ende, mut x) = (Instant::now() + Duration::from_millis(ms), Vec::new());
        while Instant::now() < ende {
            std::thread::sleep(Duration::from_millis(10));
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let still = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let s = std::slice::from_raw_parts(p as *const f32, n as usize * 2);
                x.extend(s.iter().step_by(2).map(|v| if still { 0.0 } else { *v }));
                cap.ReleaseBuffer(n)?;
            }
        }
        let _ = c.Stop();
        Ok(x)
    }
}

/// Für den Test auf echtem Windows: spielt einen Ton in ein Gerät und hört ein anderes ab.
pub fn probe(spiele: &str, hoere_an: &str, ms: u64) -> Result<serde_json::Value> {
    com();
    let ziel = if hoere_an == "standard" { standard(true) } else { geraete(true)?.into_iter().find(|g| g.name.contains(hoere_an)) }
        .ok_or_else(|| anyhow!("Aufnahmegerät fehlt"))?;
    let quelle = geraete(false)?.into_iter().find(|g| g.name.contains(spiele));
    let ton = quelle.map(|g| {
        std::thread::spawn(move || {
            com();
            kontrollton(&g.id, ms + 600)
        })
    });
    std::thread::sleep(Duration::from_millis(500));
    let x = hoere(&ziel.id, ms)?;
    if let Some(t) = ton {
        t.join().map_err(|_| anyhow!("Ton abgestürzt"))??;
    }
    let std = |a| standard(a).map(|g| g.name).unwrap_or_default();
    Ok(serde_json::json!({
        "geraet": ziel.name, "ton": goertzel(&x, HZ[0]), "spitze": x.iter().fold(0f32, |a, v| a.max(v.abs())),
        "standard_mikro": std(true), "standard_lautsprecher": std(false),
    }))
}

/// Misst die echte Verzögerung vom Kabel-Eingang bis zu dem, was Discord hört (nur für Tests).
pub fn hoere_kabel(ms: u64, treffer: Arc<Mutex<Option<Instant>>>) -> Result<()> {
    com();
    let id = geraete(true)?.into_iter().find(|g| g.ist_kabel()).ok_or_else(|| anyhow!("kein Kabel"))?.id;
    unsafe {
        let c = client(&id)?;
        let f = format(Art::F32, 2, RATE);
        c.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            0, 0, wfx(&f), None,
        )?;
        let ev = Ereignis::neu()?;
        c.SetEventHandle(ev.0)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let ende = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < ende {
            WaitForSingleObject(ev.0, 200);
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let still = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let s = std::slice::from_raw_parts(p as *const f32, n as usize * 2);
                if !still && s.iter().any(|v| v.abs() > 0.002) {
                    treffer.lock().unwrap().get_or_insert_with(Instant::now);
                }
                cap.ReleaseBuffer(n)?;
            }
        }
        let _ = c.Stop();
    }
    Ok(())
}
