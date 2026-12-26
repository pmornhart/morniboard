// Verbindet das Stream Deck mit der MorniBoard-App. Läuft die App nicht, wird sie beim Tastendruck gestartet.
import WebSocket from 'ws';
import { readFileSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join } from 'node:path';

const arg = n => process.argv[process.argv.indexOf(n) + 1];
const DATEN = process.env.MORNIBOARD_DATEN || join(process.env.APPDATA || '', 'MorniBoard');
const A = 'com.morni.morniboard.';

/** context -> {art, geraet, zeile, spalte, einst, bild} */
const tasten = new Map();
/** Gerät -> Seite innerhalb des Boards */
const seiten = new Map();
const spielt = new Map();
let z = null, app = null, nr = 0, piKontext = null;
const offen = new Map();

// ---------- Stream Deck ----------
const sd = new WebSocket(`ws://127.0.0.1:${arg('-port')}`);
const zumDeck = o => sd.readyState === 1 && sd.send(JSON.stringify(o));
sd.on('open', () => { zumDeck({ event: arg('-registerEvent'), uuid: arg('-pluginUUID') }); verbinden(); });
sd.on('close', () => process.exit(0));
sd.on('error', () => process.exit(1));
sd.on('message', d => {
  const m = JSON.parse(d), p = m.payload || {};
  if (m.event === 'willAppear') {
    tasten.set(m.context, { art: m.action.slice(A.length), geraet: m.device, zeile: p.coordinates?.row ?? 0, spalte: p.coordinates?.column ?? 0, einst: p.settings || {}, mehrfach: p.isInMultiAction });
    malen();
  } else if (m.event === 'willDisappear') { tasten.delete(m.context); malen(); }
  else if (m.event === 'didReceiveSettings') { const t = tasten.get(m.context); if (t) { t.einst = p.settings || {}; malen(); } }
  else if (m.event === 'keyDown') druck(m.context).catch(() => zumDeck({ event: 'showAlert', context: m.context }));
  else if (m.event === 'propertyInspectorDidAppear') { piKontext = m.context; listeSenden(); }
  else if (m.event === 'propertyInspectorDidDisappear') { if (piKontext === m.context) piKontext = null; }
  else if (m.event === 'sendToPlugin') { piKontext = m.context; listeSenden(); }
});
function listeSenden() {
  if (!piKontext) return;
  zumDeck({ event: 'sendToPropertyInspector', context: piKontext, payload: {
    da: !!z, boards: z ? z.boards.map(b => ({ name: b.name, sounds: b.sounds.map(sound).filter(Boolean).map(s => ({ id: s.id, name: s.name })) })) : [],
  } });
}

// ---------- App ----------
const zugang = () => JSON.parse(readFileSync(join(DATEN, 'verbindung.json'), 'utf8'));
function verbinden() {
  let v;
  try { v = zugang(); } catch { return void setTimeout(verbinden, 2000); }
  const w = new WebSocket(`ws://127.0.0.1:${v.port}/ws?g=${v.geheim}`, { handshakeTimeout: 2000 });
  w.on('open', () => { app = w; });
  w.on('error', () => {});
  w.on('close', () => {
    if (app === w) { app = null; z = null; spielt.clear(); malen(); }
    for (const [, nein] of offen.values()) nein(new Error('getrennt'));
    offen.clear();
    setTimeout(verbinden, 1000);
  });
  w.on('message', d => {
    const m = JSON.parse(d);
    if (m.t === 'zustand') {
      if (z && z.aktiv !== m.aktiv) for (const [g, s] of seiten) seiten.set(g, s === -1 ? letzteSeite(g, m) : 0);
      z = m; malen(); listeSenden();
    } else if (m.t === 'spielt') { merke(m.id, m.ms); malen(); }
    else if (m.t === 'gestoppt') { for (const id of m.id ? [m.id] : [...spielt.keys()]) vergiss(id); malen(); }
    else if (m.t === 'antwort') { const o = offen.get(m.nr); offen.delete(m.nr); if (o) m.ok ? o[0](m.wert) : o[1](new Error(m.fehler)); }
  });
}
const sende = (op, x = {}) => new Promise((ja, nein) => { offen.set(++nr, [ja, nein]); app.send(JSON.stringify({ nr, op, ...x })); });
function merke(id, ms) { vergiss(id); spielt.set(id, setTimeout(() => { spielt.delete(id); malen(); }, ms)); }
function vergiss(id) { clearTimeout(spielt.get(id)); spielt.delete(id); }

let startet = null;
/** Startet die App, falls nötig, und wartet, bis sie antwortet. */
function sicherstellen() {
  if (app && z) return Promise.resolve();
  return startet ||= (async () => {
    try { spawn(zugang().exe, ['--hintergrund'], { detached: true, stdio: 'ignore' }).on('error', () => {}).unref(); } catch { throw new Error('nicht installiert'); }
    for (let i = 0; i < 80 && !(app && z); i++) await new Promise(r => setTimeout(r, 100));
    if (!(app && z)) throw new Error('App startet nicht');
  })().finally(() => { startet = null; });
}

// ---------- Logik ----------
const sound = id => z?.sounds.find(s => s.id === id);
const board = (s = z) => s?.boards.find(b => b.id === s.aktiv);
const plaetze = g => [...tasten].filter(([, t]) => t.art === 'platz' && t.geraet === g && !t.mehrfach).sort(([, a], [, b]) => a.zeile - b.zeile || a.spalte - b.spalte).map(([c]) => c);
const letzteSeite = (g, s = z) => Math.max(0, Math.ceil((board(s)?.sounds.length || 0) / (plaetze(g).length || 1)) - 1);
function soundVon(c, t) {
  if (t.art === 'sound') return sound(t.einst.id) || z?.sounds.find(s => t.einst.name && s.name === t.einst.name);
  const p = plaetze(t.geraet);
  return sound(board()?.sounds[(seiten.get(t.geraet) || 0) * p.length + p.indexOf(c)]);
}
async function druck(c) {
  const t = tasten.get(c);
  if (!t) return;
  await sicherstellen();
  if (t.art === 'platz' || t.art === 'sound') {
    const s = soundVon(c, t);
    if (s) await sende('spiele', { id: s.id });
    else if (t.art === 'sound') throw new Error('kein Sound');
  } else if (t.art === 'stopp') await sende('stopp');
  else if (t.art === 'mikro') await sende('stumm');
  else if (t.art === 'seite') {
    const zurueck = t.einst.richtung === 'zurueck', s = (seiten.get(t.geraet) || 0) + (zurueck ? -1 : 1);
    if (plaetze(t.geraet).length && s >= 0 && s <= letzteSeite(t.geraet)) { seiten.set(t.geraet, s); malen(); }
    else if (z.boards.length > 1) { seiten.set(t.geraet, zurueck ? -1 : 0); await sende('board_schritt', { um: zurueck ? -1 : 1 }); }
    else { seiten.set(t.geraet, zurueck ? letzteSeite(t.geraet) : 0); malen(); }
  }
}

// ---------- Tastenbilder ----------
const esc = s => s.replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
function schrift(f) {
  const [r, g, b] = [1, 3, 5].map(i => { const v = parseInt(f.slice(i, i + 2), 16) / 255; return v <= .04 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; });
  return .2126 * r + .7152 * g + .0722 * b > .24 ? '#111' : '#fff';
}
/** Ungefähre Breite in Schriftgrößen (fette, schmale Groteske). */
const breite = t => [...t].reduce((n, c) => n + (/[iljI.,:;!'|()\[\] ]/.test(c) ? .32 : /[mwMW@%]/.test(c) ? .9 : /[A-ZÄÖÜ]/.test(c) ? .74 : .59), 0);
/** Bricht Text für eine Taste um: so groß wie möglich, höchstens fünf Zeilen. */
export function umbruch(text) {
  for (const [gr, max] of [[34, 3], [28, 4], [23, 4], [19, 5]]) {
    const letzte = gr === 19, passt = t => breite(t) * gr <= 128, zeilen = [''];
    for (let w of text.trim().split(/\s+/)) {
      if (!passt(w) && !letzte) { zeilen.length = 9; break; }
      while (!passt(w)) {
        let n = w.length; while (!passt(w.slice(0, n) + '-')) n--;
        if (zeilen.at(-1)) zeilen.push('');
        zeilen[zeilen.length - 1] = w.slice(0, n) + '-'; zeilen.push(''); w = w.slice(n);
      }
      const v = (zeilen.at(-1) + ' ' + w).trim();
      if (passt(v)) zeilen[zeilen.length - 1] = v; else zeilen.push(w);
    }
    if (zeilen.length <= max || letzte) return { gr, zeilen: zeilen.slice(0, max) };
  }
}
const kuerze = t => { if (breite(t) * 19 <= 130) return t; while (breite(t + '…') * 19 > 130) t = t.slice(0, -1); return t.trim() + '…'; };
const huelle = i => `<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144">${i}</svg>`;
const grund = (f, an) => `<rect width="144" height="144" fill="${f}"/><rect width="144" height="8" fill="#fff" opacity=".3"/><rect y="132" width="144" height="12" fill="#000" opacity=".25"/>` + (an ? '<rect x="5" y="5" width="134" height="134" rx="14" fill="#fff" fill-opacity=".35" stroke="#fff" stroke-width="10"/>' : '');
const wort = (t, f) => { const { gr, zeilen } = umbruch(t), h = gr * 1.08, y0 = 72 - (zeilen.length - 1) * h / 2 + gr * .35; return zeilen.map((x, i) => `<text x="72" y="${(y0 + i * h).toFixed(1)}" font-family="Bahnschrift,Arial,sans-serif" font-weight="700" font-size="${gr}" text-anchor="middle" fill="${f}">${esc(x)}</text>`).join(''); };
function bild(c, t) {
  if (t.art === 'stopp') return huelle(grund('#E2401F', false) + '<rect x="42" y="36" width="60" height="60" rx="6" fill="#fff"/><text x="72" y="124" font-family="Bahnschrift,Arial" font-weight="700" font-size="22" text-anchor="middle" fill="#fff">Stopp</text>');
  if (!z) return huelle('<rect width="144" height="144" fill="#23272A"/>' + wort(t.art === 'platz' || t.art === 'sound' ? 'Tippen zum Starten' : 'Aus', '#8b938d'));
  if (t.art === 'mikro') return huelle(grund(z.stumm ? '#E2401F' : '#2C3135') + `<g fill="none" stroke="#fff" stroke-width="8" stroke-linecap="round"><rect x="57" y="22" width="30" height="50" rx="15" fill="#fff"/><path d="M42 58a30 30 0 0 0 60 0M72 88v14"/>${z.stumm ? '<path d="M36 24l72 72" stroke="#E2401F" stroke-width="18"/><path d="M36 24l72 72"/>' : ''}</g><text x="72" y="126" font-family="Bahnschrift,Arial" font-weight="700" font-size="20" text-anchor="middle" fill="#fff">${z.stumm ? 'Stumm' : 'Mikro an'}</text>`);
  if (t.art === 'seite') {
    const zu = t.einst.richtung === 'zurueck', n = letzteSeite(t.geraet) + 1, s = (seiten.get(t.geraet) || 0) + 1, name = board().name;
    return huelle(grund('#2C3135') + `<path d="${zu ? 'M84 26L50 56l34 30' : 'M60 26l34 30-34 30'}" fill="none" stroke="#fff" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/><text x="72" y="112" font-family="Bahnschrift,Arial" font-weight="700" font-size="19" text-anchor="middle" fill="#fff">${esc(kuerze(name))}</text>` + (n > 1 && plaetze(t.geraet).length ? `<text x="72" y="131" font-family="Bahnschrift,Arial" font-size="17" text-anchor="middle" fill="#c9cfca">${s} von ${n}</text>` : ''));
  }
  const s = soundVon(c, t);
  if (!s) return huelle('<rect width="144" height="144" fill="#16191B"/>' + (t.art === 'sound' ? wort('Sound wählen', '#8b938d') : ''));
  return huelle(grund(s.farbe, spielt.has(s.id)) + wort(s.name, spielt.has(s.id) ? '#111' : schrift(s.farbe)));
}
let geplant = false;
/** Zeichnet gebündelt und schickt nur Tasten, die sich wirklich geändert haben. */
function malen() {
  if (geplant) return;
  geplant = true;
  setImmediate(() => {
    geplant = false;
    for (const [c, t] of tasten) {
      const b = bild(c, t);
      if (b === t.bild) continue;
      t.bild = b;
      zumDeck({ event: 'setImage', context: c, payload: { image: 'data:image/svg+xml;charset=utf8,' + encodeURIComponent(b), target: 0 } });
    }
  });
}
