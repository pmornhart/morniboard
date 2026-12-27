//! Alles rund um Windows: Fenster, Symbol neben der Uhr, Einrichtung, Update, Selbsttests.

use crate::kern::{Fenster, Kern};
use crate::mixer::Befehl;
use crate::ton_win as tw;
use crate::{bestand, holen};
use anyhow::{anyhow, bail, Context, Result};
use include_dir::{include_dir, Dir};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const REPO: &str = include_str!("../../repo.txt");
const KABEL_URL: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";
const KABEL_SHA: &str = "bc44e8974191a5a2427d6c979e2dab08dbb09925f3f435dfa2f0ba3e45b6eb90";
static PLUGIN: &[u8] = include_bytes!("../../ausgabe/com.morni.morniboard.streamDeckPlugin");
static ERWEITERUNG: Dir = include_dir!("$CARGO_MANIFEST_DIR/../erweiterung");
const OHNE_FENSTER: u32 = 0x0800_0000;

fn lokal() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
}
fn programm() -> PathBuf {
    lokal().join("Programs").join("MorniBoard").join("MorniBoard.exe")
}
/// Was Stream Deck und Autostart starten sollen.
pub fn start_exe() -> PathBuf {
    let p = programm();
    if p.exists() { p } else { std::env::current_exe().unwrap_or(p) }
}

pub fn meldung(t: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(t), w!("MorniBoard"), MB_OK | MB_ICONINFORMATION);
    }
}

fn oeffne(was: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(was), None, None, SW_SHOWNORMAL);
    }
}

// ---------- Start mit besonderen Aufgaben ----------

pub fn sonderstart(args: &[String]) -> Option<Result<()>> {
    let wert = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1));
    if let Some(pid) = wert("--mitschnitt") {
        // Kindprozess des Stream-Tests: Ergebnis als Datei, weil Fensterprogramme keine Konsole haben.
        let r = pid.parse().map_err(|_| anyhow!("pid")).and_then(|p| tw::mitschnitt(p, 1800));
        let j = match r {
            Ok(a) => json!({"ok": a}),
            Err(e) => json!({"fehler": e.to_string()}),
        };
        return Some(std::fs::write(wert("--nach")?, j.to_string()).map_err(Into::into));
    }
    if let Some(id) = wert("--geraete-mitschnitt") {
        let j = match tw::geraete_mitschnitt(id, 4000) {
            Ok(a) => json!({"ok": a}),
            Err(e) => json!({"fehler": e.to_string()}),
        };
        return Some(std::fs::write(wert("--nach")?, j.to_string()).map_err(Into::into));
    }
    if let Some(hoere) = wert("--probe") {
        let r = tw::probe(wert("--spiele").map_or("(nichts)", |s| s), hoere, 1500).unwrap_or_else(|e| json!({"fehler": e.to_string()}));
        return Some(std::fs::write(wert("--nach")?, r.to_string()).map_err(Into::into));
    }
    if let Some(nach) = wert("--selbsttest") {
        let r = selbsttest().unwrap_or_else(|e| json!({"fehler": e.to_string()}));
        return Some(std::fs::write(nach, serde_json::to_string_pretty(&r).unwrap()).map_err(Into::into));
    }
    if args.iter().any(|a| a == "--deinstallieren") {
        return Some(deinstallieren());
    }
    if let Some(pid) = wert("--waechter") {
        return Some(pid.parse().map_err(|_| anyhow!("pid")).map(mikro_waechter));
    }
    if args.iter().any(|a| a == "--update") {
        let r = tokio::runtime::Runtime::new().map_err(anyhow::Error::from).and_then(|rt| {
            rt.block_on(async {
                let c = holen::client();
                match neueste(&c).await? {
                    None => Ok("Du hast schon die neueste Version.".to_string()),
                    Some(n) => {
                        crate::laufende_beenden().await;
                        einspielen(&c, &n).await?;
                        Ok(format!("Version {} ist installiert.", n.version))
                    }
                }
            })
        });
        match r {
            Ok(t) => meldung(&t),
            Err(e) => meldung(&format!("Update hat nicht geklappt:\n{e}")),
        }
        let _ = Command::new(start_exe()).spawn();
        return Some(Ok(()));
    }
    None
}

// ---------- Fenster ----------

pub fn fenster(rt: tokio::runtime::Runtime, r: Result<(Arc<Kern>, String)>, versteckt: bool) -> Result<()> {
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::windows::EventLoopBuilderExtWindows;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let (k, url) = match r {
        Ok(x) => x,
        Err(e) => {
            meldung(&format!("MorniBoard kann nicht starten:\n{e}"));
            return Err(e);
        }
    };
    let _drin = rt.enter();
    let ereignisse = EventLoopBuilder::<Fenster>::with_user_event().with_any_thread(true).build();
    let proxy = Mutex::new(ereignisse.create_proxy());
    let _ = k.fenster.set(Box::new(move |f| {
        let _ = proxy.lock().unwrap().send_event(f);
    }));
    // Nach einem Update steht unter „Apps“ sonst noch die alte Version.
    if std::env::current_exe().is_ok_and(|e| e == programm()) {
        let _ = in_apps_eintragen(&programm());
    }
    bestand::protokoll(&format!("Start {} aus {:?}, versteckt: {versteckt}, Paket: {:?}", env!("CARGO_PKG_VERSION"), std::env::current_exe(), paket()));
    if programm().exists() && !k.bestand.lock().unwrap().einstellungen.desktop_symbol {
        symbol_anlegen(&k);
    }
    // Stürzt MorniBoard ab, stellt dieser kleine Helfer das echte Mikrofon wieder ein.
    let _ = Command::new(start_exe()).args(["--waechter", &std::process::id().to_string()]).creation_flags_(OHNE_FENSTER).spawn();
    geraete_waechter(k.clone());
    zwischenablage_waechter(k.clone());

    let rgba = include_bytes!("../assets/symbol32.rgba").to_vec();
    let f = tao::window::WindowBuilder::new()
        .with_title("MorniBoard")
        .with_inner_size(tao::dpi::LogicalSize::new(1120.0, 760.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(560.0, 480.0))
        .with_window_icon(tao::window::Icon::from_rgba(rgba.clone(), 32, 32).ok())
        .with_visible(!versteckt)
        .build(&ereignisse)?;
    let mut ctx = wry::WebContext::new(Some(lokal().join("MorniBoard").join("WebView")));
    let ansicht = wry::WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(&url)
        // Links nach außen gehören in den Browser, nicht ins Soundboard.
        .with_navigation_handler(|u| {
            let eigen = u.starts_with("http://127.0.0.1:") || u.starts_with("about:");
            if !eigen && u.starts_with("https://") {
                oeffne(&u);
            }
            eigen
        })
        .with_new_window_req_handler(|u, _| {
            if u.starts_with("https://") {
                oeffne(&u);
            }
            wry::NewWindowResponse::Deny
        })
        .build(&f);
    // Ohne WebView2 (sehr altes Windows 10) läuft die Oberfläche im Browser.
    let ansicht = match ansicht {
        Ok(a) => Some(a),
        Err(e) => {
            bestand::protokoll(&format!("Fenster ohne WebView2: {e}"));
            f.set_visible(false);
            if !versteckt {
                oeffne(&url);
            }
            None
        }
    };

    let menue = Menu::new();
    let zeigen = MenuItem::new("Öffnen", true, None);
    let ruhe = MenuItem::new("Alle Sounds stoppen", true, None);
    let stumm = MenuItem::new("Mikrofon stumm an/aus", true, None);
    let ende = MenuItem::new("Beenden", true, None);
    menue.append_items(&[&zeigen, &ruhe, &stumm, &PredefinedMenuItem::separator(), &ende])?;
    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menue))
        .with_menu_on_left_click(false)
        .with_tooltip("MorniBoard")
        .with_icon(tray_icon::Icon::from_rgba(rgba, 32, 32)?)
        .build()?;

    let p = ereignisse.create_proxy();
    let (kk, zid, rid, sid, eid) = (k.clone(), zeigen.id().clone(), ruhe.id().clone(), stumm.id().clone(), ende.id().clone());
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if e.id == zid {
            let _ = p.send_event(Fenster::Zeigen);
        } else if e.id == rid {
            kk.stopp(None);
        } else if e.id == sid {
            kk.stumm(None);
        } else if e.id == eid {
            let _ = p.send_event(Fenster::Beenden);
        }
    }));
    let p = ereignisse.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
            let _ = p.send_event(Fenster::Zeigen);
        }
    }));

    ereignisse.run(move |e, _, fluss| {
        *fluss = ControlFlow::Wait;
        match e {
            Event::UserEvent(Fenster::Zeigen) => {
                if ansicht.is_some() {
                    f.set_visible(true);
                    f.set_minimized(false);
                    f.set_focus();
                } else {
                    oeffne(&url);
                }
            }
            // Schließen heißt verstecken: sonst wäre das Mikrofon in Discord plötzlich weg.
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => f.set_visible(false),
            Event::UserEvent(Fenster::Beenden) => *fluss = ControlFlow::Exit,
            Event::LoopDestroyed => {
                k.sichern();
                mikro_zurueck(&k);
            }
            _ => {}
        }
    });
}

/// Beim Beenden bekommt Windows das echte Mikrofon als Standard zurück.
fn mikro_zurueck(k: &Kern) {
    let id = k.bestand.lock().unwrap().einstellungen.echtes_mikro.clone();
    let _ = std::thread::spawn(move || {
        tw::com();
        if !id.is_empty() && tw::standard(true).is_some_and(|g| g.ist_kabel()) {
            let _ = tw::setze_standard(&id);
        }
    })
    .join();
}

/// Läuft als eigener Prozess und wartet, bis MorniBoard weg ist.
fn mikro_waechter(pid: u32) {
    use windows::Win32::System::Threading::{OpenProcess, INFINITE, PROCESS_SYNCHRONIZE};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        WaitForSingleObject(h, INFINITE);
        let _ = CloseHandle(h);
    }
    std::thread::sleep(Duration::from_millis(500));
    tw::com();
    let Ok(b) = bestand::Bestand::laden(bestand::daten_ordner()) else { return };
    let id = b.einstellungen.echtes_mikro;
    if !id.is_empty() && tw::standard(true).is_some_and(|g| g.ist_kabel()) {
        let r = tw::setze_standard(&id);
        bestand::protokoll(&format!("Wächter: echtes Mikrofon zurückgestellt, ok: {}", r.is_ok()));
    }
}

// ---------- Wächter ----------

/// Prüft jede Sekunde, ob Geräte ein- oder ausgesteckt wurden, und hält das
/// MorniBoard-Mikrofon als Windows-Standard. So muss in Discord nichts eingestellt werden.
fn geraete_waechter(k: Arc<Kern>) {
    std::thread::spawn(move || {
        tw::com();
        let (beginn, mut alt, mut versucht) = (Instant::now(), String::new(), false);
        loop {
            let mut r = geraete_abgleich(&k);
            let mut eingerichtet = k.bestand.lock().unwrap().einstellungen.eingerichtet;
            // Ist das Kabel schon da, braucht es weder Klick noch Erlaubnis: still selbst einrichten.
            if !eingerichtet && !versucht && !EINRICHTEN_LAEUFT.load(Relaxed) && k.ton.gemeinsam.status.lock().unwrap().kabel_da {
                versucht = true;
                let e = einstellen(&k);
                bestand::protokoll(&format!("Selbst eingerichtet: {:?}", e.map_err(|e| e.to_string())));
                r = geraete_abgleich(&k);
                eingerichtet = true;
            }
            k.ton.gemeinsam.status(|s| {
                // Nach dem Hochfahren tauchen Tongeräte oft erst nach einigen Sekunden auf.
                let bereit = s.kabel_da && !s.mikro.is_empty() && !s.kopfhoerer.is_empty();
                s.geprueft |= bereit || (!eingerichtet && beginn.elapsed() > Duration::from_secs(3)) || beginn.elapsed() > Duration::from_secs(20);
            });
            let st = serde_json::to_string(&*k.ton.gemeinsam.status.lock().unwrap()).unwrap_or_default();
            let neu = format!("{st} Abgleich: {:?}", r.err().map(|e| e.to_string()));
            if neu != alt {
                bestand::protokoll(&neu);
                alt = neu;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

fn geraete_abgleich(k: &Kern) -> Result<()> {
    let e = k.bestand.lock().unwrap().einstellungen.clone();
    let w = tw::waehle(&e.mikro, &e.kopfhoerer, &e.echtes_mikro, e.eingerichtet)?;
    k.ton.gemeinsam.status(|s| {
        s.kabel_da = w.ziele.kabel.is_some();
        if w.ziele.mikro.is_none() {
            s.mikro.clear();
        }
        if w.ziele.kopf.is_none() {
            s.kopfhoerer.clear();
        }
    });
    if let Some(m) = &w.echtes_mikro {
        if m.id != e.echtes_mikro {
            k.bestand.lock().unwrap().einstellungen.echtes_mikro = m.id.clone();
            k.geaendert();
        }
    }
    k.ton.gemeinsam.setze_ziele(w.ziele);
    let sonar = if !tw::geraete(false)?.iter().any(|g| g.ist_sonar_stimme()) {
        ""
    } else if e.eingerichtet && e.sonar_schutz && tw::sonar_schutz(true).unwrap_or(0) > 0 {
        "dicht"
    } else {
        "bereit"
    };
    let falsch = if e.eingerichtet { tw::discord_falsch().unwrap_or_default() } else { String::new() };
    let kopf = k.ton.gemeinsam.ziele.lock().unwrap().kopf.clone();
    let leise = kopf.is_some_and(|id| tw::leise(&id).unwrap_or(false));
    k.ton.gemeinsam.status(|s| {
        s.sonar = sonar.into();
        s.discord_falsch = falsch;
        s.kopf_leise = leise;
    });
    if let (true, Some(kabel)) = (e.eingerichtet, &w.kabel_mikro) {
        let std = tw::standard(true);
        if !std.as_ref().is_some_and(|g| g.ist_kabel()) {
            let name = std.map(|g| g.name).unwrap_or_default();
            // Mehr als fünfmal in einer Minute: nicht mitstreiten, sonst reißt der Ton in Discord dauernd ab.
            static WANN: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
            let mut w = WANN.lock().unwrap();
            w.retain(|t| t.elapsed() < Duration::from_secs(60));
            let streit = w.len() >= 5;
            k.ton.gemeinsam.status(|s| s.streit = if streit { name.clone() } else { String::new() });
            if !streit {
                w.push(Instant::now());
                bestand::protokoll(&format!("Standardmikrofon war „{name}“, stelle es auf das Kabel"));
                tw::setze_standard(kabel)?;
            }
        } else {
            k.ton.gemeinsam.status(|s| s.streit.clear());
        }
        // Die Kabel-Installation macht sich gern selbst zum Lautsprecher: rückgängig machen.
        if tw::standard(false).is_some_and(|g| g.ist_kabel()) {
            if let Some(kopf) = &k.ton.gemeinsam.ziele.lock().unwrap().kopf {
                tw::setze_standard(kopf)?;
            }
        }
    }
    Ok(())
}

fn zwischenablage_waechter(k: Arc<Kern>) {
    let rt = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let mut alt = unsafe { GetClipboardSequenceNumber() };
        loop {
            std::thread::sleep(Duration::from_millis(150));
            let neu = unsafe { GetClipboardSequenceNumber() };
            if neu == alt {
                continue;
            }
            alt = neu;
            if !k.bestand.lock().unwrap().einstellungen.zwischenablage {
                continue;
            }
            // Direkt nach dem Kopieren hält der Browser die Ablage manchmal noch fest.
            let text = (0..5).find_map(|_| {
                let t = arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok();
                if t.is_none() {
                    std::thread::sleep(Duration::from_millis(40));
                }
                t
            });
            let Some(u) = text.as_deref().and_then(holen::zwischenablage_link) else { continue };
            let k = k.clone();
            rt.spawn(async move {
                k.hinweis("info", "Link erkannt, Sound wird geholt …");
                match k.import_text(u.as_str()).await {
                    Ok(w) => k.hinweis("gut", &format!("{} importiert", crate::server::zahl(w["neu"].as_u64().unwrap_or(1)))),
                    Err(e) => k.hinweis("fehler", &e.to_string()),
                }
            });
        }
    });
}

// ---------- Befehle der Oberfläche ----------

pub fn befehl(k: &Arc<Kern>, op: &str) -> Result<Value> {
    tw::com();
    match op {
        "geraete" => {
            let ohne = |l: Vec<tw::Geraet>| l.into_iter().filter(|g| !g.ist_kabel()).collect::<Vec<_>>();
            Ok(json!({"mikros": ohne(tw::geraete(true)?), "kopfhoerer": ohne(tw::geraete(false)?)}))
        }
        "einrichten" => einrichten(k),
        "streamdeck" => Ok(json!({"streamdeck": plugin_oeffnen(k)?})),
        "erweiterung" => {
            let z = erweiterung_ablegen()?;
            oeffne(&z.display().to_string());
            Ok(json!({"ordner": z}))
        }
        // Ein zweiter Prozess räumt auf: Er beendet zuerst dieses Programm.
        "entfernen" => {
            Command::new(start_exe()).arg("--deinstallieren").spawn()?;
            Ok(Value::Null)
        }
        "hoerprobe" => hoerprobe(k),
        "bericht" => Ok(json!({"text": bericht(k)})),
        "schutztest" => schutztest(&k.ton),
        "update_pruefen" => {
            let n = tokio::runtime::Handle::current().block_on(neueste(&k.netz))?;
            Ok(json!({"neu": n.map(|n| n.version)}))
        }
        "update_machen" => {
            let rt = tokio::runtime::Handle::current();
            let n = rt.block_on(neueste(&k.netz))?.ok_or_else(|| anyhow!("Du hast schon die neueste Version."))?;
            rt.block_on(einspielen(&k.netz, &n))?;
            // Kurz warten, damit die neue Version nicht die alte noch als „läuft schon“ erkennt.
            Command::new("cmd")
                .args(["/C", "ping -n 3 127.0.0.1 >nul & start \"\"", &format!("{}", start_exe().display())])
                .creation_flags_(OHNE_FENSTER)
                .spawn()?;
            if let Some(f) = k.fenster.get() {
                f(Fenster::Beenden);
            }
            Ok(Value::Null)
        }
        _ => bail!("Unbekannter Befehl „{op}“."),
    }
}

trait Flags {
    fn creation_flags_(&mut self, f: u32) -> &mut Self;
}
impl Flags for Command {
    fn creation_flags_(&mut self, f: u32) -> &mut Self {
        std::os::windows::process::CommandExt::creation_flags(self, f)
    }
}

/// Nimmt drei Sekunden lang auf, was Discord hört, und spielt es auf dem eigenen Kopfhörer ab.
fn hoerprobe(k: &Arc<Kern>) -> Result<Value> {
    let kabel = tw::geraete(true)?.into_iter().find(|g| g.ist_kabel()).ok_or_else(|| anyhow!("Das virtuelle Mikrofon fehlt. Bitte einmal „Neu einrichten“ klicken."))?;
    let x = tw::hoere(&kabel.id, 3000)?;
    let spitze = x.iter().fold(0f32, |a, v| a.max(v.abs()));
    // Leise Aufnahmen anheben, damit man sich beim Abspielen gut hört.
    let mal = if spitze > 0.003 { (0.6 / spitze).min(8.0) } else { 1.0 };
    let pcm = x.iter().flat_map(|v| [(v * mal * 32767.0) as i16; 2]).collect();
    k.ton.nur_kopf(Befehl::Spiele { id: "hoerprobe".into(), pcm: Arc::new(pcm), gain: 1.0 });
    Ok(json!({"spitze": spitze}))
}

/// Alles, was man für die Fehlersuche braucht. Der Benutzername im Pfad wird ersetzt.
fn bericht(k: &Kern) -> String {
    let namen = |l: Result<Vec<tw::Geraet>>| l.map_or_else(|e| e.to_string(), |l| l.into_iter().map(|g| g.name).collect::<Vec<_>>().join(" | "));
    let std = |a| tw::standard(a).map(|g| g.name).unwrap_or_default();
    let log = std::fs::read(bestand::daten_ordner().join("protokoll.txt")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let ab = log.char_indices().rev().nth(8000).map_or(0, |(i, _)| i);
    let t = format!(
        "MorniBoard {}\nEingerichtet: {}\nAufnahme: {}\nWiedergabe: {}\nStandard: {} / {}\nStatus: {}\n\n{}",
        env!("CARGO_PKG_VERSION"), k.bestand.lock().unwrap().einstellungen.eingerichtet, namen(tw::geraete(true)), namen(tw::geraete(false)), std(true), std(false),
        serde_json::to_string(&*k.ton.gemeinsam.status.lock().unwrap()).unwrap_or_default(), &log[ab..],
    );
    match std::env::var("USERNAME") {
        Ok(n) if !n.is_empty() => t.replace(&format!("\\{n}\\"), "\\…\\"),
        _ => t,
    }
}

// ---------- Einrichtung ----------

/// Solange jemand auf „Einrichten“ geklickt hat, mischt sich der Wächter nicht ein.
static EINRICHTEN_LAEUFT: AtomicBool = AtomicBool::new(false);

fn einrichten(k: &Arc<Kern>) -> Result<Value> {
    EINRICHTEN_LAEUFT.store(true, Relaxed);
    let r = einrichten_jetzt(k);
    EINRICHTEN_LAEUFT.store(false, Relaxed);
    r
}

fn einrichten_jetzt(k: &Arc<Kern>) -> Result<Value> {
    let schritt = |s: &str, stand: &str| k.melde(json!({"t": "einrichtung", "schritt": s, "stand": stand}));
    schritt("kopieren", "läuft");
    // Klappt hier etwas nicht, läuft der Rest trotzdem: Ohne Kabel und Mikrofon hört dich niemand.
    let kopiert = ablegen(k);
    schritt("kopieren", if kopiert.is_ok() { "fertig" } else { "fehlt" });

    schritt("kabel", "läuft");
    let neustart = !kabel_installieren(k)?;
    schritt("kabel", if neustart { "neustart" } else { "fertig" });

    schritt("mikro", "läuft");
    mikro_merken(k);
    // Klappt das Umstellen nicht, läuft der Rest trotzdem; die Oberfläche sagt, was von Hand zu tun ist.
    let von_hand = !neustart && geraete_abgleich(k).is_err();
    schritt("mikro", if neustart { "neustart" } else if von_hand { "von Hand" } else { "fertig" });

    schritt("streamdeck", "läuft");
    let sd = plugin_oeffnen(k)?;
    schritt("streamdeck", if sd { "fertig" } else { "fehlt" });
    if let Err(e) = kopiert {
        bestand::protokoll(&format!("Einrichten, Ablegen: {e:#}"));
    }
    Ok(json!({"neustart": neustart, "streamdeck": sd, "von_hand": von_hand}))
}

/// Alles vom Einrichten, was ohne Klick und ohne Erlaubnis geht.
fn einstellen(k: &Arc<Kern>) -> Result<()> {
    let r = ablegen(k);
    mikro_merken(k);
    r
}

fn ablegen(k: &Arc<Kern>) -> Result<()> {
    installieren()?;
    symbol_anlegen(k);
    let auto = k.bestand.lock().unwrap().einstellungen.autostart;
    autostart(auto)
}

fn mikro_merken(k: &Arc<Kern>) {
    let gemerkt = k.bestand.lock().unwrap().einstellungen.echtes_mikro.clone();
    let mikro = tw::finde_mikro(&gemerkt);
    {
        let mut b = k.bestand.lock().unwrap();
        if let Some(m) = mikro {
            b.einstellungen.echtes_mikro = m.id;
        }
        b.einstellungen.eingerichtet = true;
    }
    k.geaendert();
    k.sichern();
}

fn installieren() -> Result<()> {
    let (ziel, jetzt) = (programm(), std::env::current_exe()?);
    let ordner = ziel.parent().unwrap();
    std::fs::create_dir_all(ordner)?;
    if jetzt != ziel {
        let neu = ziel.with_extension("neu");
        std::fs::copy(&jetzt, &neu)?;
        tausche(&neu)?;
    }
    verknuepfung(&PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs\MorniBoard.lnk"))?;
    in_apps_eintragen(&ziel)
}

fn verknuepfung(wo: &std::path::Path) -> Result<()> {
    let ziel = programm();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
        l.SetPath(&HSTRING::from(ziel.as_path()))?;
        l.SetWorkingDirectory(&HSTRING::from(ziel.parent().unwrap()))?;
        l.SetDescription(w!("Soundboard mit Stream-Deck-Plugin"))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(wo), true)?;
    }
    Ok(())
}

/// Der Desktop liegt oft in OneDrive, darum Windows nach dem Ort fragen.
fn desktop_symbol() -> Result<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let t = p.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        Ok(PathBuf::from(t?).join("MorniBoard.lnk"))
    }
}

fn symbol_anlegen(k: &Kern) {
    let r = desktop_symbol().and_then(|p| verknuepfung(&p));
    bestand::protokoll(&format!("Desktop-Symbol: {:?}", r.as_ref().map_err(|e| e.to_string())));
    if r.is_ok() {
        k.bestand.lock().unwrap().einstellungen.desktop_symbol = true;
        k.geaendert();
    }
}

/// Eintrag in den Windows-Einstellungen unter „Apps“, damit man MorniBoard dort entfernen kann.
const APPS: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MorniBoard");
fn in_apps_eintragen(exe: &std::path::Path) -> Result<()> {
    let p = exe.display();
    let werte = [
        (w!("DisplayName"), "MorniBoard".to_string()),
        (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").into()),
        (w!("DisplayIcon"), format!("{p}")),
        (w!("Publisher"), REPO.split('/').next().unwrap_or("").into()),
        (w!("InstallLocation"), exe.parent().unwrap().display().to_string()),
        (w!("UninstallString"), format!("\"{p}\" --deinstallieren")),
    ];
    unsafe {
        let mut h = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, APPS, None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None).ok()?;
        for (name, wert) in werte {
            let t: Vec<u8> = format!("{wert}\0").encode_utf16().flat_map(u16::to_le_bytes).collect();
            let _ = RegSetValueExW(h, name, None, REG_SZ, Some(&t));
        }
        for n in [w!("NoModify"), w!("NoRepair")] {
            let _ = RegSetValueExW(h, n, None, REG_DWORD, Some(&1u32.to_le_bytes()));
        }
        let _ = RegCloseKey(h);
    }
    Ok(())
}

/// Damit sich zwei Fassungen nie endlos gegenseitig starten.
pub const VOM_INSTALLER: &str = "--installiert";

/// Neue .exe heruntergeladen und gestartet: Sie löst die installierte ältere Version ab.
/// Aus einer Store-App heraus gestartete Programme sehen einen eigenen, umgeleiteten Datenordner.
/// Einstellungen und Installation wären beim nächsten Start über das Desktop-Symbol weg.
fn paket() -> String {
    unsafe {
        let mut n = 256u32;
        let mut b = [0u16; 256];
        let r = windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName(&mut n, Some(windows::core::PWSTR(b.as_mut_ptr())));
        if r.is_err() { String::new() } else { String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1).min(256)]) }
    }
}

/// Startet sich in dem Fall über den Explorer neu, der außerhalb der Umleitung läuft.
pub fn aus_fremdem_paket() -> bool {
    let p = paket();
    if p.is_empty() {
        return false;
    }
    // Höchstens einmal in 30 Sekunden, damit nie eine Schleife entsteht.
    let merker = std::env::temp_dir().join("MorniBoard-Neustart");
    let gerade = std::fs::metadata(&merker).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() < 30));
    if gerade || std::fs::write(&merker, b"").is_err() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    Command::new("explorer.exe").arg(exe).spawn().is_ok()
}

pub fn ersetzt_alte(rt: &tokio::runtime::Runtime) -> Result<bool> {
    if !programm().exists() || std::env::current_exe()? == programm() {
        return Ok(false);
    }
    // Die zuletzt gelaufene Version steht in der Verbindungsdatei.
    let alt = std::fs::read(bestand::daten_ordner().join("verbindung.json"))
        .ok()
        .and_then(|t| serde_json::from_slice::<Value>(&t).ok())
        .and_then(|v| v["version"].as_str().map(String::from))
        .unwrap_or_default();
    if zahlen(&alt) >= zahlen(env!("CARGO_PKG_VERSION")) {
        // Schon installiert: Die heruntergeladene Datei öffnet einfach das installierte Programm.
        return Ok(Command::new(programm()).arg(VOM_INSTALLER).spawn().is_ok());
    }
    if !rt.block_on(crate::laufende_beenden()) {
        meldung("Die alte Version lässt sich nicht beenden.\nBitte neben der Uhr mit Rechtsklick „Beenden“ wählen und die neue Datei noch einmal starten.");
        return Ok(true);
    }
    installieren()?;
    Command::new(programm()).arg(VOM_INSTALLER).spawn()?;
    Ok(true)
}

/// Eine laufende .exe lässt sich nicht überschreiben, aber umbenennen.
fn tausche(neu: &std::path::Path) -> Result<()> {
    let (ziel, alt) = (programm(), programm().with_extension("alt"));
    let _ = std::fs::remove_file(&alt);
    if ziel.exists() {
        std::fs::rename(&ziel, &alt).context("Die alte Version lässt sich nicht ersetzen")?;
    }
    if let Err(e) = std::fs::rename(neu, &ziel) {
        let _ = std::fs::rename(&alt, &ziel);
        return Err(e.into());
    }
    Ok(())
}

pub fn autostart(an: bool) -> Result<()> {
    unsafe {
        let mut h = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Run"), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None).ok()?;
        let r = if an {
            let t: Vec<u8> = format!("\"{}\" --hintergrund\0", start_exe().display()).encode_utf16().flat_map(u16::to_le_bytes).collect();
            RegSetValueExW(h, w!("MorniBoard"), None, REG_SZ, Some(&t)).ok()
        } else {
            let _ = RegDeleteValueW(h, w!("MorniBoard"));
            Ok(())
        };
        let _ = RegCloseKey(h);
        r?;
    }
    Ok(())
}

fn kabel_da() -> bool {
    let da = |a| tw::geraete(a).is_ok_and(|l| l.iter().any(|g| g.ist_kabel()));
    da(true) && da(false)
}

/// Lädt VB-CABLE vom Hersteller, prüft die Datei und installiert still.
/// Gibt false zurück, wenn Windows erst neu gestartet werden muss.
fn kabel_installieren(k: &Arc<Kern>) -> Result<bool> {
    if kabel_da() {
        return Ok(true);
    }
    let vorher = (tw::standard(true), tw::standard(false));
    let zip = tokio::runtime::Handle::current().block_on(holen::datei(&k.netz, KABEL_URL)).context("VB-CABLE lässt sich nicht herunterladen")?;
    if hex(&zip) != KABEL_SHA {
        bail!("Der Hersteller hat VB-CABLE geändert, die Datei passt nicht mehr zur geprüften Fassung. Bitte MorniBoard aktualisieren.");
    }
    let ziel = std::env::temp_dir().join(format!("MorniBoard-Kabel-{}", bestand::neue_id()));
    zip::ZipArchive::new(std::io::Cursor::new(zip))?.extract(&ziel)?;
    let setup = ziel.join(if cfg!(target_pointer_width = "64") { "VBCABLE_Setup_x64.exe" } else { "VBCABLE_Setup.exe" });
    let gestartet = als_admin(&setup, "-i -h");
    let ende = Instant::now() + Duration::from_secs(25);
    while gestartet.is_ok() && !kabel_da() && Instant::now() < ende {
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = std::fs::remove_dir_all(&ziel);
    gestartet?;
    if let Some(m) = vorher.0 {
        k.bestand.lock().unwrap().einstellungen.echtes_mikro = m.id.clone();
        let _ = tw::setze_standard(&m.id);
    }
    if let Some(l) = vorher.1 {
        let _ = tw::setze_standard(&l.id);
    }
    Ok(kabel_da())
}

fn als_admin(exe: &std::path::Path, args: &str) -> Result<u32> {
    let (datei, args, ordner) = (HSTRING::from(exe), HSTRING::from(args), HSTRING::from(exe.parent().unwrap()));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND::default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(datei.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(ordner.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut i).map_err(|_| anyhow!("Windows braucht einmal dein „Ja“, damit das virtuelle Mikrofon installiert werden kann."))?;
        WaitForSingleObject(i.hProcess, 120_000);
        let mut code = 0;
        GetExitCodeProcess(i.hProcess, &mut code)?;
        let _ = CloseHandle(i.hProcess);
        Ok(code)
    }
}

/// Öffnet das Plugin-Paket; das Stream-Deck-Programm fragt einmal nach und installiert es.
fn plugin_oeffnen(k: &Kern) -> Result<bool> {
    let da = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Elgato\StreamDeck").exists();
    if !da {
        return Ok(false);
    }
    let p = std::env::temp_dir().join("com.morni.morniboard.streamDeckPlugin");
    std::fs::write(&p, PLUGIN)?;
    oeffne(&p.display().to_string());
    k.bestand.lock().unwrap().einstellungen.plugin_version = env!("CARGO_PKG_VERSION").into();
    k.geaendert();
    Ok(true)
}

fn erweiterung_ablegen() -> Result<PathBuf> {
    let z = lokal().join("MorniBoard").join("Browser-Erweiterung");
    std::fs::create_dir_all(&z)?;
    ERWEITERUNG.extract(&z)?;
    Ok(z)
}

fn deinstallieren() -> Result<()> {
    if let Ok(rt) = tokio::runtime::Runtime::new() {
        rt.block_on(crate::laufende_beenden());
    }
    autostart(false)?;
    let _ = std::fs::remove_file(PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs\MorniBoard.lnk"));
    if let Ok(p) = desktop_symbol() {
        let _ = std::fs::remove_file(p);
    }
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, APPS);
    }
    tw::com();
    let b = bestand::Bestand::laden(bestand::daten_ordner())?;
    if tw::standard(true).is_some_and(|g| g.ist_kabel()) && !b.einstellungen.echtes_mikro.is_empty() {
        let _ = tw::setze_standard(&b.einstellungen.echtes_mikro);
    }
    let _ = tw::sonar_schutz(false);
    let _ = std::fs::rename(programm(), std::env::temp_dir().join(format!("MorniBoard-{}.alt", bestand::neue_id())));
    let _ = std::fs::remove_file(programm().with_extension("alt"));
    let _ = std::fs::remove_dir(programm().parent().unwrap());
    // Zwischenspeicher der Oberfläche und die abgelegte Browser-Erweiterung, keine Sounds.
    let _ = std::fs::remove_dir_all(lokal().join("MorniBoard"));
    meldung("MorniBoard ist entfernt, dein Mikrofon ist wieder normal eingestellt.\n\nDeine Sounds liegen noch in %APPDATA%\\MorniBoard. Das virtuelle Kabel (VB-CABLE) entfernst du bei Bedarf in den Windows-Einstellungen unter Apps.");
    Ok(())
}

// ---------- Stream-Schutz-Test ----------

/// Für Tests auf echtem Windows: misst Geräte, Verzögerung bis zum virtuellen Mikrofon und den Stream-Schutz.
fn selbsttest() -> Result<Value> {
    tw::com();
    let erstes = |a| -> Result<Option<String>> { Ok(tw::geraete(a)?.into_iter().find(|g| !g.ist_kabel()).map(|g| g.id)) };
    let alle = json!({"aufnahme": tw::geraete(true)?, "wiedergabe": tw::geraete(false)?});
    let ton = crate::ton::Tonwerk::starten();
    let mut z = tw::waehle(&erstes(true)?.unwrap_or_default(), &erstes(false)?.unwrap_or_default(), "", false)?.ziele;
    if z.kopf.is_none() {
        z.kopf = erstes(false)?;
    }
    ton.gemeinsam.setze_ziele(z);
    std::thread::sleep(Duration::from_millis(1500));
    let mut ms = Vec::new();
    for _ in 0..5 {
        let treffer = Arc::new(Mutex::new(None));
        let t2 = treffer.clone();
        let h = std::thread::spawn(move || tw::hoere_kabel(1200, t2));
        std::thread::sleep(Duration::from_millis(600));
        let start = Instant::now();
        ton.nur_kabel(Befehl::Ton { hz: 1000.0, ms: 100, amp: 0.2 });
        h.join().map_err(|_| anyhow!("Hörtest abgestürzt"))??;
        let t: Option<Instant> = *treffer.lock().unwrap();
        ms.push(t.map(|t| if t < start { -1.0 } else { (t - start).as_secs_f64() * 1000.0 }));
    }
    let puffer = ton.regler.puffer_us.load(std::sync::atomic::Ordering::Relaxed);
    let status = serde_json::to_value(&*ton.gemeinsam.status.lock().unwrap())?;
    let schutz = schutztest(&ton).unwrap_or_else(|e| json!({"fehler": e.to_string()}));
    let sonar = sonartest().unwrap_or_else(|e| json!({"fehler": e.to_string()}));
    Ok(json!({"geraete": alle, "sonar": sonar, "status": status, "kabel_ms": ms, "mikro_puffer_ms": puffer as f32 / 1000.0, "schutz": schutz}))
}

/// Stellt den Sonar-Fall nach: Ein Programm namens Discord schneidet ein Gerät mit, auf dem ein Ton läuft.
/// Nach der Hälfte wird es dort stummgeschaltet. Danach darf es nichts mehr hören.
fn sonartest() -> Result<Value> {
    let g = tw::geraete(false)?.into_iter().find(|g| !g.ist_kabel()).ok_or_else(|| anyhow!("Kein zweites Gerät für den Sonar-Test."))?;
    let ordner = std::env::temp_dir().join(format!("morniboard-sonar-{}", bestand::neue_id()));
    std::fs::create_dir_all(&ordner)?;
    let (exe, nach) = (ordner.join("DiscordTest.exe"), ordner.join("ergebnis.json"));
    std::fs::copy(std::env::current_exe()?, &exe)?;
    let id = g.id.clone();
    let ton = std::thread::spawn(move || {
        tw::com();
        tw::kontrollton(&id, 6000)
    });
    std::thread::sleep(Duration::from_millis(500));
    let mut kind = Command::new(&exe).args(["--geraete-mitschnitt", &g.id, "--nach"]).arg(&nach).creation_flags_(OHNE_FENSTER).spawn()?;
    std::thread::sleep(Duration::from_millis(2300));
    let n = tw::stummschalten(|x| x.id == g.id, "discord", true);
    kind.wait()?;
    let _ = tw::stummschalten(|x| x.id == g.id, "discord", false);
    ton.join().map_err(|_| anyhow!("Prüfton abgestürzt"))??;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&nach).context("Der Sonar-Test hat kein Ergebnis geliefert")?)?;
    let _ = std::fs::remove_dir_all(&ordner);
    let w = |i: usize| v["ok"][i].as_f64();
    Ok(json!({
        "geraet": g.name, "sitzungen": n.map_err(|e| e.to_string()).map_or_else(Value::from, Value::from),
        "vorher": w(0), "nachher": w(1), "fehler": v["fehler"],
        "dicht": w(0).is_some_and(|x| x > 0.003) && w(1).is_some_and(|x| x < 0.0008),
    }))
}

/// Spielt drei leise Prüftöne und schneidet das eigene Programm so mit, wie Discord es tut.
fn schutztest(ton: &crate::ton::Tonwerk) -> Result<Value> {
    let nach = std::env::temp_dir().join(format!("morniboard-test-{}.json", bestand::neue_id()));
    let mut kind = Command::new(std::env::current_exe()?)
        .args(["--mitschnitt", &std::process::id().to_string(), "--nach"])
        .arg(&nach)
        .creation_flags_(OHNE_FENSTER)
        .spawn()?;
    std::thread::sleep(Duration::from_millis(500));
    let kopf = ton.gemeinsam.ziele.lock().unwrap().kopf.clone().ok_or_else(|| anyhow!("Kein Kopfhörer gefunden."))?;
    let kontrolle = std::thread::spawn(move || {
        tw::com();
        tw::kontrollton(&kopf, 900)
    });
    ton.nur_kabel(Befehl::Ton { hz: tw::HZ[1], ms: 900, amp: 0.01 });
    ton.nur_kopf(Befehl::Ton { hz: tw::HZ[2], ms: 900, amp: 0.01 });
    let _ = kontrolle.join();
    kind.wait()?;
    let t = std::fs::read_to_string(&nach).context("Der Test hat kein Ergebnis geliefert")?;
    let _ = std::fs::remove_file(&nach);
    let v: Value = serde_json::from_str(&t)?;
    let Some(a) = v["ok"].as_array() else {
        bail!("Auf diesem Windows lässt sich der Mitschnitt nicht prüfen ({}).", v["fehler"].as_str().unwrap_or("?"));
    };
    let a: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
    Ok(json!({"gueltig": a[0] > 0.003, "mikro_dicht": a[1] < 0.0008, "sounds_dicht": a[2] < 0.0008, "werte": a}))
}

// ---------- Update ----------

struct Neu {
    version: String,
    exe: String,
    sha: String,
}

fn hex(d: &[u8]) -> String {
    Sha256::digest(d).iter().map(|b| format!("{b:02x}")).collect()
}

fn zahlen(v: &str) -> Vec<u32> {
    v.split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

async fn neueste(c: &reqwest::Client) -> Result<Option<Neu>> {
    let a = c.get(format!("https://api.github.com/repos/{}/releases/latest", REPO.trim())).send().await.map_err(|_| anyhow!("GitHub ist gerade nicht erreichbar."))?;
    if a.status().as_u16() == 404 {
        return Ok(None);
    }
    let v: Value = serde_json::from_str(&a.error_for_status()?.text().await?)?;
    let version = v["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if zahlen(&version) <= zahlen(env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let (exe, sha) = datei(&v).ok_or_else(|| anyhow!("Die neue Version ist noch nicht vollständig hochgeladen."))?;
    Ok(Some(Neu { version, exe, sha }))
}

/// Adresse und Prüfsumme der .exe aus der Antwort von GitHub. Die Prüfsumme berechnet GitHub selbst.
fn datei(v: &Value) -> Option<(String, String)> {
    let a = v["assets"].as_array()?.iter().find(|a| a["name"] == "MorniBoard.exe" && a["state"] == "uploaded")?;
    let sha = a["digest"].as_str()?.strip_prefix("sha256:")?;
    Some((a["browser_download_url"].as_str()?.into(), sha.to_lowercase()))
}

async fn einspielen(c: &reqwest::Client, n: &Neu) -> Result<()> {
    let exe = holen::datei(c, &n.exe).await?;
    if n.sha != hex(&exe) {
        bail!("Der Download ist beschädigt, bitte noch einmal versuchen.");
    }
    std::fs::create_dir_all(programm().parent().unwrap())?;
    let neu = programm().with_extension("neu");
    std::fs::write(&neu, exe)?;
    tausche(&neu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versionen_werden_als_zahlen_verglichen() {
        assert!(zahlen("1.10.0") > zahlen("1.9.9"));
        assert!(zahlen("") < zahlen("1.0.0"));
        assert!(zahlen("1.1.0") == zahlen("1.1.0"));
    }

    #[test]
    fn release_liefert_exe_und_pruefsumme() {
        let mit = |a: Value| datei(&json!({"assets": [{"name": "anderes.txt"}, a]}));
        let gut = json!({"name": "MorniBoard.exe", "state": "uploaded", "digest": "sha256:ABC1", "browser_download_url": "https://x/MorniBoard.exe"});
        assert_eq!(mit(gut.clone()), Some(("https://x/MorniBoard.exe".into(), "abc1".into())));
        for (feld, wert) in [("state", json!("starter")), ("digest", Value::Null), ("name", json!("x.exe"))] {
            let mut a = gut.clone();
            a[feld] = wert;
            assert_eq!(mit(a), None, "{feld}");
        }
    }
}
