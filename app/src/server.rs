//! Lokaler Server auf 127.0.0.1 für Oberfläche, Stream Deck und Browser-Knopf.
//!
//! Zugriff: Oberfläche und Stream Deck kennen das Geheimnis aus `verbindung.json`.
//! Die Browser-Erweiterung hat es nicht, sie darf nur Sounds von MyInstants anliefern.
//! Fremde Webseiten kommen nicht durch: falscher Host, falsche Herkunft oder kein Geheimnis.

use crate::kern::{Fenster, Kern};
use axum::{
    body::Bytes,
    extract::{ws, DefaultBodyLimit, Path, Query, Request, State, WebSocketUpgrade},
    http::{header, HeaderMap, StatusCode},
    middleware::{from_fn_with_state, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use include_dir::{include_dir, Dir};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

static UI: Dir = include_dir!("$CARGO_MANIFEST_DIR/ui");
/// Ergibt sich fest aus dem Schlüssel in erweiterung/manifest.json.
pub const ERWEITERUNG: &str = include_str!("../../erweiterung/kennung.txt");
pub const PORT: u16 = 47811;

#[derive(Clone)]
struct S {
    k: Arc<Kern>,
    geheim: Arc<str>,
    port: u16,
}

pub fn router(k: Arc<Kern>, geheim: &str, port: u16) -> Router {
    let s = S { k, geheim: geheim.into(), port };
    let innen = Router::new()
        .route("/ws", get(ws_auf))
        .route("/datei", post(datei).layer(DefaultBodyLimit::max(100 * 1024 * 1024)))
        .route("/fenster", post(fenster))
        .route("/beenden", post(beenden))
        .layer(from_fn_with_state(s.clone(), nur_mit_geheimnis));
    let browser = Router::new()
        .route("/browser/hallo", get(|| async { Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})) }))
        .route("/browser/import", post(browser_import).layer(DefaultBodyLimit::max(2 * 1024 * 1024)))
        .layer(from_fn_with_state(s.clone(), nur_erweiterung));
    Router::new()
        .merge(innen)
        .merge(browser)
        .route("/", get(|| async { ui_datei("index.html") }))
        .route("/ui/{*p}", get(|Path(p): Path<String>| async move { ui_datei(&p) }))
        .layer(from_fn_with_state(s.clone(), richtiger_host))
        .with_state(s)
}

/// Gegen DNS-Rebinding: nur Aufrufe, die wirklich an diesen Rechner gerichtet sind.
async fn richtiger_host(State(s): State<S>, r: Request, n: Next) -> Response {
    let h = r.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if h == format!("127.0.0.1:{}", s.port) || h == format!("localhost:{}", s.port) {
        n.run(r).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

async fn nur_mit_geheimnis(State(s): State<S>, Query(q): Query<HashMap<String, String>>, r: Request, n: Next) -> Response {
    let da = q.get("g").map(String::as_str).or_else(|| r.headers().get("x-geheim").and_then(|h| h.to_str().ok())).unwrap_or("");
    let gleich = da.len() == s.geheim.len() && da.bytes().zip(s.geheim.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) == 0;
    if gleich { n.run(r).await } else { StatusCode::UNAUTHORIZED.into_response() }
}

async fn nur_erweiterung(State(_): State<S>, r: Request, n: Next) -> Response {
    let o = r.headers().get(header::ORIGIN).and_then(|h| h.to_str().ok()).unwrap_or("");
    // Bei GET schickt Chrome keine Herkunft mit; „hallo“ verrät nur, dass die App läuft.
    if o == format!("chrome-extension://{}", ERWEITERUNG.trim()) || (o.is_empty() && r.uri().path() == "/browser/hallo") {
        n.run(r).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

fn ui_datei(p: &str) -> Response {
    let art = match p.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    match UI.get_file(p) {
        Some(f) => (
            [
                (header::CONTENT_TYPE, art),
                (header::CACHE_CONTROL, "no-store"),
                (header::CONTENT_SECURITY_POLICY, "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ws://127.0.0.1:*; frame-ancestors 'none'"),
            ],
            f.contents(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn antwort(r: anyhow::Result<Value>) -> Response {
    match r {
        Ok(v) => Json(json!({"ok": true, "wert": v})).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"ok": false, "fehler": e.to_string()}))).into_response(),
    }
}

async fn datei(State(s): State<S>, Query(q): Query<HashMap<String, String>>, b: Bytes) -> Response {
    antwort(s.k.hochgeladen(q.get("name").map_or("Sound", |n| n), b.to_vec()).await)
}

async fn fenster(State(s): State<S>) -> StatusCode {
    if let Some(f) = s.k.fenster.get() {
        f(Fenster::Zeigen);
    }
    StatusCode::NO_CONTENT
}

async fn beenden(State(s): State<S>) -> StatusCode {
    s.k.sichern();
    if let Some(f) = s.k.fenster.get() {
        f(Fenster::Beenden);
    }
    StatusCode::NO_CONTENT
}

async fn browser_import(State(s): State<S>, _h: HeaderMap, Json(mut v): Json<Value>) -> Response {
    v["op"] = "uebernehmen".into();
    let r = s.k.befehl(&v).await;
    if let Ok(w) = &r {
        s.k.hinweis("gut", &format!("{} aus dem Browser übernommen", zahl(w["neu"].as_u64().unwrap_or(1))));
    }
    antwort(r)
}

pub fn zahl(n: u64) -> String {
    if n == 1 { "1 Sound".into() } else { format!("{n} Sounds") }
}

async fn ws_auf(State(s): State<S>, u: WebSocketUpgrade) -> Response {
    u.max_message_size(4 * 1024 * 1024).on_upgrade(move |w| verbunden(s.k, w))
}

async fn verbunden(k: Arc<Kern>, w: ws::WebSocket) {
    let (mut raus, mut rein) = w.split();
    let mut funk = k.funk.subscribe();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let _ = tx.send(k.zustand().to_string());
    let sender = tokio::spawn(async move {
        loop {
            let t: String = tokio::select! {
                m = rx.recv() => match m { Some(m) => m, None => break },
                m = funk.recv() => match m {
                    Ok(m) => m.to_string(),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
            };
            if raus.send(ws::Message::Text(t.into())).await.is_err() {
                break;
            }
        }
    });
    while let Some(Ok(m)) = rein.next().await {
        let ws::Message::Text(t) = m else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        let (k, tx) = (k.clone(), tx.clone());
        // Jeder Befehl für sich: ein langer Import hält keinen Tastendruck auf.
        tokio::spawn(async move {
            let r = k.befehl(&v).await;
            let a = match r {
                Ok(w) => json!({"t": "antwort", "nr": v["nr"], "ok": true, "wert": w}),
                Err(e) => json!({"t": "antwort", "nr": v["nr"], "ok": false, "fehler": e.to_string()}),
            };
            let _ = tx.send(a.to_string());
        });
    }
    sender.abort();
}
