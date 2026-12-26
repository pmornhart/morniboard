//! Sounds von MyInstants holen: Einzelseite, ganze Liste, Suche oder direkter Audiolink.

use anyhow::{anyhow, bail, Result};
use regex::Regex;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use std::time::Duration;

pub const SEITE: &str = "https://www.myinstants.com";
const MAX_BYTES: usize = 40 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fund {
    pub name: String,
    pub mp3: String,
    #[serde(default)]
    pub farbe: String,
    #[serde(default)]
    pub seite: String,
}

pub struct Seite {
    /// Nur bei ganzen Listen: Name für das neue Board.
    pub board: Option<String>,
    pub funde: Vec<Fund>,
}

pub fn client() -> Client {
    Client::builder()
        .user_agent(concat!("MorniBoard/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(25))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .expect("HTTP-Client")
}

pub fn ist_myinstants(u: &Url) -> bool {
    matches!(u.scheme(), "http" | "https") && matches!(u.host_str(), Some("www.myinstants.com" | "myinstants.com"))
}

/// Alle Links aus eingefügtem Text, auch mehrere auf einmal.
pub fn links(text: &str) -> Vec<Url> {
    text.split_whitespace()
        .map(|t| if t.starts_with("www.myinstants.com") || t.starts_with("myinstants.com") { format!("https://{t}") } else { t.into() })
        .filter_map(|t: String| Url::parse(&t).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .collect()
}

/// Was die Zwischenablage-Automatik übernehmen darf: genau ein MyInstants-Link, sonst nichts.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn zwischenablage_link(text: &str) -> Option<Url> {
    if text.len() > 500 || text.trim().contains(char::is_whitespace) {
        return None;
    }
    let u = links(text).into_iter().next()?;
    let p = u.path().to_string();
    let passt = ["/instant/", "/media/sounds/", "/index/", "/categories/", "/search/", "/profile/", "/trending", "/recent", "/best_of_all_time", "/favorites"]
        .iter()
        .any(|t| p.contains(t));
    (ist_myinstants(&u) && passt).then_some(u)
}

fn entschluesseln(s: &str) -> String {
    static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#(x?)([0-9a-fA-F]+);").unwrap());
    let s = NUM.replace_all(s, |c: &regex::Captures| {
        u32::from_str_radix(&c[2], if c[1].is_empty() { 10 } else { 16 }).ok().and_then(char::from_u32).map(String::from).unwrap_or_default()
    });
    s.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&").trim().to_string()
}

pub fn liste(html: &str) -> Vec<Fund> {
    static KNOPF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"(?s)small-button-background"[^>]*?background-color:\s*(#[0-9A-Fa-f]{3,8})"#,
            r#".{0,200}?class="small-button"[^>]*?onclick="play\('([^']+)'"#,
            r#".{0,900}?<a href="([^"]+)"[^>]*class="instant-link[^"]*"[^>]*>(.*?)</a>"#
        ))
        .unwrap()
    });
    KNOPF
        .captures_iter(html)
        .filter_map(|c| {
            Some(Fund {
                farbe: c[1].to_string(),
                mp3: Url::parse(SEITE).ok()?.join(&entschluesseln(&c[2])).ok()?.to_string(),
                seite: format!("{SEITE}{}", &c[3]),
                name: entschluesseln(&c[4]),
            })
        })
        .collect()
}

fn einzeln(html: &str, url: &Url) -> Option<Fund> {
    static MP3: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"property="og:audio" content="([^"]+)""#).unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)id="instant-page-title"[^>]*>(.*?)</h1>"#).unwrap());
    static FARBE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"large-button-background"[^>]*background-color:\s*(#[0-9A-Fa-f]{3,8})"#).unwrap());
    let mp3 = entschluesseln(&MP3.captures(html)?[1]);
    Some(Fund {
        name: NAME.captures(html).map(|c| entschluesseln(&c[1])).unwrap_or_else(|| name_aus_url(&mp3)),
        farbe: FARBE.captures(html).map(|c| c[1].to_string()).unwrap_or_default(),
        mp3,
        seite: url.to_string(),
    })
}

fn listenname(html: &str) -> String {
    static KRUMEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)id="breadcrumbs".*?<span>(.*?)</span>"#).unwrap());
    let n = KRUMEN.captures(html).map(|c| entschluesseln(&c[1])).unwrap_or_default();
    let n: String = n.chars().take(40).collect();
    if n.is_empty() { "MyInstants".into() } else { n }
}

pub fn name_aus_url(u: &str) -> String {
    let datei = u.split(['?', '#']).next().unwrap_or(u).rsplit('/').next().unwrap_or("");
    let stamm = datei.rsplit_once('.').map_or(datei, |x| x.0);
    let n = stamm.replace("%20", " ").replace(['-', '_'], " ").trim().to_string();
    if n.is_empty() { "Sound".into() } else { n }
}

async fn html(c: &Client, u: Url) -> Result<String> {
    let a = c.get(u).send().await.map_err(|_| anyhow!("MyInstants ist gerade nicht erreichbar."))?;
    match a.status().as_u16() {
        200 => Ok(a.text().await?),
        403 | 429 | 503 => bail!("Diese Seite lässt MyInstants nur im Browser zu. Öffne sie dort und nimm den MorniBoard-Knopf „Ganze Seite“."),
        404 => bail!("Diesen Sound gibt es auf MyInstants nicht mehr."),
        s => bail!("MyInstants antwortet mit Fehler {s}."),
    }
}

pub async fn aufloesen(c: &Client, u: Url) -> Result<Seite> {
    let pfad = u.path().to_string();
    let audio = [".mp3", ".wav", ".ogg", ".flac", ".m4a"].iter().any(|e| pfad.to_lowercase().ends_with(e));
    if audio {
        let mp3 = u.to_string();
        return Ok(Seite { board: None, funde: vec![Fund { name: name_aus_url(&mp3), mp3, farbe: String::new(), seite: String::new() }] });
    }
    if !ist_myinstants(&u) {
        bail!("Das ist weder ein MyInstants-Link noch ein direkter Link auf eine Audiodatei.");
    }
    let t = html(c, u.clone()).await?;
    if pfad.contains("/instant/") {
        let f = einzeln(&t, &u).ok_or_else(|| anyhow!("Auf dieser Seite habe ich keinen Sound gefunden."))?;
        return Ok(Seite { board: None, funde: vec![f] });
    }
    let funde = liste(&t);
    if funde.is_empty() {
        bail!("Auf dieser Seite habe ich keine Sounds gefunden.");
    }
    Ok(Seite { board: Some(listenname(&t)), funde })
}

pub async fn suche(c: &Client, wort: &str, seite: u32) -> Result<Vec<Fund>> {
    let mut u = Url::parse(SEITE)?;
    if wort.trim().is_empty() {
        u.set_path("/en/index/de/");
    } else {
        u.set_path("/en/search/");
        u.query_pairs_mut().append_pair("name", wort.trim());
    }
    if seite > 1 {
        u.query_pairs_mut().append_pair("page", &seite.to_string());
    }
    Ok(liste(&html(c, u).await?))
}

pub async fn datei(c: &Client, url: &str) -> Result<Vec<u8>> {
    let mut a = c.get(url).send().await.map_err(|_| anyhow!("Download fehlgeschlagen."))?;
    if !a.status().is_success() {
        bail!("Download fehlgeschlagen (Fehler {}).", a.status().as_u16());
    }
    let mut b = Vec::new();
    while let Some(t) = a.chunk().await? {
        b.extend_from_slice(&t);
        if b.len() > MAX_BYTES {
            bail!("Die Datei ist größer als 40 MB.");
        }
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOPF: &str = r##"<div class="instant">
<div class="circle small-button-background" style="background-color:#3FF1FF;"></div>
<button class="small-button" onclick="play('/media/sounds/papa-frita.mp3', 'loader-641595', 'papa-frita-46090')" title="Play" type="button"></button>
<div id="loader-641595" class="loader"></div><div class="small-button-shadow"></div>
<a href="/en/instant/papa-frita-46090/" class="instant-link link-secondary">Papa &amp; Frita&#39;s</a></div>"##;

    #[test]
    fn liest_liste() {
        let f = liste(&format!("{KNOPF}\n{KNOPF}"));
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].name, "Papa & Frita's");
        assert_eq!(f[0].mp3, "https://www.myinstants.com/media/sounds/papa-frita.mp3");
        assert_eq!(f[0].farbe, "#3FF1FF");
    }

    #[test]
    fn zwischenablage_nur_myinstants() {
        for ja in ["https://www.myinstants.com/en/instant/bruh/", "www.myinstants.com/de/instant/x-1/", " https://www.myinstants.com/en/index/de/ "] {
            assert!(zwischenablage_link(ja).is_some(), "{ja}");
        }
        for nein in ["https://evil.de/instant/x", "https://www.myinstants.com/", "hallo", "schau mal https://www.myinstants.com/en/instant/bruh/", "https://myinstants.com.evil.de/instant/x/"] {
            assert!(zwischenablage_link(nein).is_none(), "{nein}");
        }
    }

    #[test]
    fn mehrere_links_in_einem_text() {
        assert_eq!(links("https://a.de/x.mp3\nhttps://www.myinstants.com/en/instant/bruh/ quatsch file:///etc/passwd").len(), 2);
    }
}
