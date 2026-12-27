#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod bestand;
mod holen;
mod kern;
mod klang;
mod mixer;
mod server;
mod ton;
#[cfg(windows)]
mod ton_win;
#[cfg(windows)]
mod win;

use anyhow::{anyhow, Result};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// Startet Tonwerk und Server. Gibt Kern und die Adresse der Oberfläche zurück.
async fn hochfahren() -> Result<(Arc<kern::Kern>, String)> {
    let ordner = bestand::daten_ordner();
    let b = bestand::Bestand::laden(ordner.clone())?;
    let k = kern::Kern::new(b, ton::Tonwerk::starten());
    let mut offen = None;
    for p in server::PORT..server::PORT + 5 {
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", p)).await {
            offen = Some((l, p));
            break;
        }
    }
    let (l, port) = offen.ok_or_else(|| anyhow!("Kein freier Anschluss (47811 bis 47815)."))?;
    let geheim = format!("{}{}{}", bestand::neue_id(), bestand::neue_id(), bestand::neue_id());
    let app = server::router(k.clone(), &geheim, port);
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    #[cfg(windows)]
    let exe = win::start_exe();
    #[cfg(not(windows))]
    let exe = std::env::current_exe()?;
    let v = json!({"port": port, "geheim": geheim, "exe": exe, "version": env!("CARGO_PKG_VERSION")});
    bestand::schreibe(&ordner.join("verbindung.json"), v.to_string().as_bytes())?;
    k.dauerlauf();
    Ok((k, format!("http://127.0.0.1:{port}/?g={geheim}")))
}

/// Läuft MorniBoard schon? Dann den Befehl dorthin schicken.
async fn an_laufende(pfad: &str) -> bool {
    let Ok(t) = std::fs::read(bestand::daten_ordner().join("verbindung.json")) else { return false };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&t) else { return false };
    let url = format!("http://127.0.0.1:{}/{pfad}?g={}", v["port"], v["geheim"].as_str().unwrap_or(""));
    let c = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build();
    match c {
        Ok(c) => c.post(url).send().await.is_ok_and(|r| r.status().is_success()),
        Err(_) => false,
    }
}

/// Beendet ein laufendes MorniBoard und wartet, bis es wirklich weg ist.
#[cfg(windows)]
async fn laufende_beenden() -> bool {
    for _ in 0..25 {
        let port = std::fs::read(bestand::daten_ordner().join("verbindung.json"))
            .ok()
            .and_then(|t| serde_json::from_slice::<serde_json::Value>(&t).ok())
            .and_then(|v| v["port"].as_u64());
        let Some(p) = port else { return true };
        if tokio::net::TcpStream::connect(("127.0.0.1", p as u16)).await.is_err() {
            // Der Anschluss ist zu, das Programm räumt noch kurz auf (Mikrofon zurückstellen).
            tokio::time::sleep(Duration::from_millis(500)).await;
            return true;
        }
        an_laufende("beenden").await;
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    false
}

fn main() -> Result<()> {
    // Abstürze landen in fehler.log, weil ein Fensterprogramm keine Konsole hat.
    std::panic::set_hook(Box::new(|i| {
        use std::io::Write;
        let datei = std::fs::OpenOptions::new().create(true).append(true).open(bestand::daten_ordner().join("fehler.log"));
        if let Ok(mut f) = datei {
            let _ = writeln!(f, "{} {i}", env!("CARGO_PKG_VERSION"));
        }
        // Ohne den Hauptfaden gibt es kein Fenster: dann nicht stumm verschwinden.
        #[cfg(windows)]
        if std::thread::current().name() == Some("main") {
            win::meldung(&format!("MorniBoard ist abgestürzt.\n\n{i}\n\nMit Strg+C lässt sich diese Meldung kopieren."));
        }
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hat = |a: &str| args.iter().any(|x| x == a);
    #[cfg(windows)]
    if let Some(r) = win::sonderstart(&args) {
        return r;
    }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build()?;
    if hat("--beenden") {
        rt.block_on(an_laufende("beenden"));
        return Ok(());
    }
    #[cfg(windows)]
    if args.is_empty() && win::aus_fremdem_paket() {
        return Ok(());
    }
    #[cfg(windows)]
    if !hat(win::VOM_INSTALLER) && win::ersetzt_alte(&rt)? {
        return Ok(());
    }
    if rt.block_on(an_laufende("fenster")) {
        return Ok(());
    }
    let r = rt.block_on(hochfahren());
    #[cfg(windows)]
    return win::fenster(rt, r, hat("--hintergrund"));
    #[cfg(not(windows))]
    {
        let (k, url) = r?;
        println!("{url}");
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = k.fenster.set(Box::new(move |f| {
            if matches!(f, kern::Fenster::Beenden) {
                let _ = tx.send(());
            }
        }));
        let _ = rx.recv();
        Ok(())
    }
}
