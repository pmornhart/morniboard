'use strict';
const $ = id => document.getElementById(id);
const G = new URLSearchParams(location.search).get('g') || '';
let z = null, ws = null, nr = 0, erstmals = true;
const offen = new Map(), spielt = new Map();

// ---------- Verbindung ----------
function verbinden() {
  ws = new WebSocket(`ws://${location.host}/ws?g=${G}`);
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    (({
      antwort: () => { const w = offen.get(m.nr); offen.delete(m.nr); if (w) m.ok ? w[0](m.wert) : w[1](new Error(m.fehler)); },
      zustand: () => { z = m; zeichne(); },
      spielt: () => leuchte(m.id, m.ms),
      gestoppt: () => { for (const id of m.id ? [m.id] : [...spielt.keys()]) dunkel(id); },
      pegel: () => pegel(m),
      hinweis: () => hinweis(m.text, m.art),
      import: () => hinweis(m.fertig < m.gesamt ? `${m.fertig} von ${m.gesamt} Sounds geholt` : 'Alle Sounds sind da', '', 'import'),
      einrichtung: () => { const li = document.querySelector(`[data-s=${m.schritt}]`); if (li) li.dataset.stand = m.stand; },
    })[m.t] || (() => {}))();
  };
  ws.onclose = () => {
    for (const w of offen.values()) w[1](new Error('MorniBoard läuft gerade nicht.'));
    offen.clear();
    $('stand').textContent = 'Verbindung wird wiederhergestellt';
    setTimeout(verbinden, 1000);
  };
}
const sende = (op, x = {}) => new Promise((ja, nein) => {
  if (ws.readyState !== 1) return nein(new Error('MorniBoard läuft gerade nicht.'));
  offen.set(++nr, [ja, nein]);
  ws.send(JSON.stringify({ nr, op, ...x }));
});
/** Wie sende, zeigt Fehler aber gleich als Hinweis. */
const tu = (op, x) => sende(op, x).catch(e => { hinweis(e.message, 'fehler'); return null; });

function hinweis(text, art = '', fest = '') {
  let d = fest && document.querySelector(`#hinweise [data-f=${fest}]`);
  if (!d) { d = document.createElement('div'); $('hinweise').append(d); }
  d.textContent = text; d.className = art; if (fest) d.dataset.f = fest;
  clearTimeout(d.uhr); d.uhr = setTimeout(() => d.remove(), art === 'fehler' ? 7000 : 2600);
}

// ---------- Anzeige ----------
const el = (tag, x = {}, ...k) => { const e = Object.assign(document.createElement(tag), x); e.append(...k); return e; };
/** Schwarze oder weiße Schrift, je nachdem was auf der Farbe besser lesbar ist. */
function schrift(f) {
  const [r, g, b] = [1, 3, 5].map(i => { const v = parseInt(f.slice(i, i + 2), 16) / 255; return v <= .04 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; });
  return .2126 * r + .7152 * g + .0722 * b > .24 ? '#111' : '#fff';
}
const board = () => z.boards.find(b => b.id === z.aktiv);

let altTasten = '', altBoards = '';
function zeichne() {
  const e = z.einstellungen;
  const b = JSON.stringify([z.boards.map(b => [b.id, b.name, b.sounds.length]), z.aktiv]);
  if (b !== altBoards) {
    altBoards = b;
    $('boards').replaceChildren(...z.boards.map(b => {
      const k = el('button', { type: 'button', title: 'Doppelklick zum Umbenennen', onclick: () => b.id === z.aktiv || tu('board_aktiv', { id: b.id }), ondblclick: () => boardDialog(b) }, b.name, el('small', { textContent: b.sounds.length }));
      k.setAttribute('aria-current', b.id === z.aktiv);
      k.oncontextmenu = ev => { ev.preventDefault(); boardDialog(b); };
      return k;
    }), el('button', { type: 'button', textContent: 'Neues Board', onclick: () => boardDialog(null) }));
    $('boards').querySelector('[aria-current=true]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }
  const liste = board().sounds.map(id => z.sounds.find(s => s.id === id)).filter(Boolean);
  const t = JSON.stringify([z.aktiv, liste.map(s => [s.id, s.name, s.farbe])]);
  if (t !== altTasten) {
    altTasten = t;
    $('flaeche').replaceChildren(...(liste.length ? liste.map(taste) : [leer()]));
    for (const [id, x] of spielt) leuchte(id, x.ms, x.start);
  }
  for (const k of ['laut_andere', 'laut_ich']) if (document.activeElement !== $(k)) $(k).value = e[k];
  $('mikro').textContent = z.stumm ? 'Mikro stumm' : 'Mikro an';
  $('mikro').setAttribute('aria-pressed', z.stumm);
  $('version').textContent = z.version;
  for (const k of ['zwischenablage', 'rauschfilter', 'sonar_schutz', 'autostart']) $(k).checked = e[k];
  $('nochmal').value = e.nochmal;
  for (const x of [$('sonar_schutz'), document.querySelector('label[for=sonar_schutz]')]) x.hidden = !z.ton.sonar;
  stand();
  // Erst fragen, wenn die Tongeräte geprüft sind. Sonst käme das Einrichten bei jedem Start wieder.
  // Wer einmal eingerichtet hat, sieht das Fenster nie wieder von selbst. Fehlt etwas, sagt es das rote Band.
  if (erstmals && z.ton.geprueft) { erstmals = false; if (!e.eingerichtet) { $('d-einrichten').dataset.selbst = 1; $('d-einrichten').showModal(); } }
  if (e.eingerichtet && $('d-einrichten').dataset.selbst) $('d-einrichten').close();
}

let ms = 0;
function stand() {
  const t = z.ton, s = $('stand');
  if (!t.geprueft) { s.className = ''; s.textContent = 'Tongeräte werden geprüft'; return; }
  const offen = !z.einstellungen.eingerichtet || !t.kabel_da;
  const problem = !z.einstellungen.eingerichtet ? 'Noch nicht eingerichtet'
    : !t.kabel_da ? 'Das virtuelle Mikrofon fehlt. Starte Windows einmal neu. Kommt das hier wieder, klick auf „Jetzt einrichten“.'
    : !t.mikro ? 'Kein Mikrofon gefunden'
    : t.fehler_mikro ? 'Dein Mikrofon lässt sich nicht öffnen'
    : t.fehler_kabel ? 'Das virtuelle Mikrofon lässt sich nicht öffnen'
    : !t.kopfhoerer || t.fehler_kopf ? 'Dein Kopfhörer lässt sich nicht öffnen, du hörst die Sounds nicht. Wähle ihn in den Einstellungen aus.'
    : t.streit ? `Ein anderes Programm stellt dein Mikrofon ständig auf „${t.streit}“ um. Wähle in Discord unter Sprache & Video als Eingabegerät „CABLE Output“.`
    : t.discord_falsch ? `Discord hört gerade auf „${t.discord_falsch}“. Stell in Discord unter Sprache & Video das Eingabegerät auf „Default“.`
    : t.kopf_leise ? `„${t.kopfhoerer}“ ist in Windows stumm oder ganz leise, du hörst die Sounds nicht.`
    : still > 125 && !z.stumm ? 'Von deinem Mikrofon kommt kein Ton. Ist es stumm oder das falsche?'
    : t.schutz === 'offen' ? 'Stream-Schutz fehlt, bitte Stream testen' : '';
  s.className = problem ? 'schlecht' : '';
  warne(problem, offen);
  s.textContent = problem ? 'Problem, siehe oben' : `${t.mikro.replace(/ \(.*/, '')}, ${ms || '…'} ms Verzögerung`;
  s.title = t.fehler_mikro || t.fehler_kabel || t.mikro;
}
/** Probleme stehen groß oben im Fenster, mit dem Knopf, der weiterhilft. */
function warne(text, einrichten) {
  const w = $('warnung'), [t, k] = w.children;
  w.hidden = !text; t.textContent = text;
  k.textContent = einrichten ? 'Jetzt einrichten' : 'Einstellungen';
  k.onclick = () => $(einrichten ? 'neu-einrichten' : 'zahnrad').click();
}
let still = 0;
function pegel(m) {
  // Ein echtes Mikrofon rauscht immer. Zehn Sekunden reine Nullen heißen: Da kommt nichts.
  const vorher = still > 125;
  still = m.mikro > 0 ? 0 : still + 1;
  if (z && vorher !== still > 125) stand();
  const db = 20 * Math.log10(Math.max(m.aus, 1e-4));
  $('pegel').style.clipPath = `inset(0 ${Math.min(100, Math.max(0, -db / 50 * 100))}% 0 0)`;
  if (z && m.ms !== ms) { ms = m.ms; stand(); }
}

function taste(s) {
  const k = el('button', { type: 'button', className: 'taste', draggable: true, title: s.name }, el('span', { textContent: s.name }));
  k.dataset.id = s.id;
  k.style.setProperty('--f', s.farbe);
  k.style.setProperty('--t', schrift(s.farbe));
  k.onclick = () => tu('spiele', { id: s.id });
  k.oncontextmenu = e => { e.preventDefault(); soundDialog(s); };
  k.ondragstart = e => { e.dataTransfer.setData('text/x-sound', s.id); e.dataTransfer.effectAllowed = 'move'; k.classList.add('zieht'); };
  k.ondragend = () => k.classList.remove('zieht');
  k.ondragover = e => { if (e.dataTransfer.types.includes('text/x-sound')) { e.preventDefault(); k.classList.add('ziel'); } };
  k.ondragleave = () => k.classList.remove('ziel');
  k.ondrop = e => {
    k.classList.remove('ziel');
    const von = e.dataTransfer.getData('text/x-sound');
    if (!von) return;
    e.preventDefault(); e.stopPropagation();
    if (von === s.id) return;
    const l = [...board().sounds], nach = l.indexOf(s.id);
    l.splice(l.indexOf(von), 1); l.splice(nach, 0, von);
    tu('sortieren', { board: z.aktiv, sounds: l });
  };
  return el('div', { className: 'platz' }, k, el('button', { type: 'button', className: 'stift', textContent: 'Ändern', onclick: () => soundDialog(s) }));
}
function leer() {
  return el('div', { className: 'leer' },
    el('h2', { textContent: 'Hier ist noch Platz für Sounds' }),
    el('p', { textContent: 'Kopiere einfach einen Link von MyInstants, der Sound taucht dann von selbst hier auf. Auch ganze Seiten wie Kategorien oder Suchergebnisse gehen, die bekommen ein eigenes Board.' }),
    el('div', { className: 'knoepfe' }, el('button', { type: 'button', textContent: 'Beliebte Sounds ansehen', onclick: () => suche('') })));
}
function leuchte(id, dauer, start = performance.now()) {
  dunkel(id);
  const rest = dauer - (performance.now() - start);
  if (rest <= 0) return;
  spielt.set(id, { ms: dauer, start, uhr: setTimeout(() => dunkel(id), rest) });
  for (const k of document.querySelectorAll(`.taste[data-id="${id}"]`)) {
    k.style.setProperty('--ms', dauer + 'ms');
    void k.offsetWidth;
    k.classList.add('an');
  }
}
function dunkel(id) {
  clearTimeout(spielt.get(id)?.uhr); spielt.delete(id);
  for (const k of document.querySelectorAll(`.taste[data-id="${id}"]`)) k.classList.remove('an');
}

// ---------- Suche und Import ----------
let wort = '', seite = 1, funde = [];
const istLink = t => /^(https?:\/\/|(www\.)?myinstants\.com\/)\S/i.test(t.trim());
$('feld').oninput = () => { $('los').textContent = istLink($('feld').value) ? 'Importieren' : 'Suchen'; };
// Ein eingefügter Link braucht keinen weiteren Klick.
$('feld').onpaste = e => { const t = e.clipboardData.getData('text'); if (istLink(t)) { e.preventDefault(); holeLink(t); } };
$('eingabe').onsubmit = e => { e.preventDefault(); const t = $('feld').value; istLink(t) ? holeLink(t) : suche(t); };
async function holeLink(t) {
  hinweis('Sound wird geholt', '', 'import');
  $('feld').value = ''; $('feld').oninput();
  const r = await tu('import', { text: t });
  if (r) fertig(r);
}
function fertig(r) {
  hinweis(`${r.neu === 1 ? '1 Sound' : r.neu + ' Sounds'} importiert` + (r.fehler ? `, ${r.fehler} nicht erreichbar` : ''), '', 'import');
}
async function suche(w) {
  wort = w.trim(); seite = 1; funde = [];
  $('fund').hidden = false;
  $('fund-titel').textContent = wort ? `„${wort}“` : 'Gerade beliebt';
  $('fund-liste').replaceChildren(el('p', { className: 'nichts', textContent: 'Wird gesucht' }));
  await ladeFunde();
}
async function ladeFunde() {
  const w = wort, r = await tu('suche', { wort: w, seite });
  if (w !== wort) return;
  const neu = (r?.funde || []).filter(f => !funde.some(x => x.mp3 === f.mp3));
  if (!funde.length) $('fund-liste').replaceChildren();
  funde.push(...neu);
  const da = new Set(z.sounds.map(s => s.quelle));
  $('fund-liste').append(...neu.map(f => {
    const zeichen = el('em', { textContent: da.has(f.mp3) ? 'drin' : '' });
    const farbe = /^#[0-9a-f]{6}$/i.test(f.farbe) ? f.farbe : '#888888';
    const ton = el('button', { type: 'button', className: 'ton', title: 'Nur für dich anhören', onclick: () => tu('vorhoeren', { mp3: f.mp3 }) });
    ton.setAttribute('aria-label', `${f.name} anhören`);
    ton.style.setProperty('--f', farbe);
    return el('div', { className: 'treffer' }, ton, el('button', {
      type: 'button', className: 'rein', textContent: f.name, title: 'Ins Board holen', onclick: async () => {
        zeichen.textContent = '…';
        const r = await tu('uebernehmen', { funde: [f] });
        zeichen.textContent = r ? 'drin' : '';
      },
    }), zeichen);
  }));
  if (!funde.length) $('fund-liste').replaceChildren(el('p', { className: 'nichts', textContent: 'Nichts gefunden. Versuch es mit einem anderen Wort.' }));
  $('fund-alle').disabled = !funde.length;
  $('fund-mehr').disabled = !neu.length;
}
$('fund-mehr').onclick = () => { seite++; ladeFunde(); };
$('fund-alle').onclick = async () => { const r = await tu('uebernehmen', { funde, board_name: wort || 'Beliebt' }); if (r) fertig(r); };
$('fund-zu').onclick = () => { $('fund').hidden = true; tu('stopp', { id: 'vorschau' }); };

async function hochladen(dateien) {
  for (const d of dateien) {
    const r = await fetch(`/datei?name=${encodeURIComponent(d.name)}`, { method: 'POST', headers: { 'x-geheim': G }, body: d }).then(r => r.json()).catch(() => ({ fehler: 'Das hat nicht geklappt.' }));
    r.ok ? hinweis(`${d.name} ist drin`) : hinweis(`${d.name}: ${r.fehler}`, 'fehler');
  }
}
$('datei-knopf').onclick = () => $('datei').click();
$('datei').onchange = e => { hochladen([...e.target.files]); e.target.value = ''; };
let tief = 0;
const fremd = e => !e.dataTransfer.types.includes('text/x-sound');
ondragenter = e => { if (fremd(e)) { tief++; $('ablage').hidden = false; } };
ondragleave = e => { if (fremd(e) && --tief <= 0) { tief = 0; $('ablage').hidden = true; } };
ondragover = e => { if (fremd(e)) e.preventDefault(); };
ondrop = e => {
  if (!fremd(e)) return;
  e.preventDefault(); tief = 0; $('ablage').hidden = true;
  if (e.dataTransfer.files.length) hochladen([...e.dataTransfer.files]);
  else { const t = e.dataTransfer.getData('text/uri-list') || e.dataTransfer.getData('text'); if (istLink(t)) holeLink(t); }
};

// ---------- Dialoge ----------
let sAlt = null, bAlt = null;
function soundDialog(s) {
  sAlt = s;
  $('s-name').value = s.name; $('s-farbe').value = s.farbe.toLowerCase(); $('s-laut').value = s.laut;
  $('d-sound').showModal();
}
$('f-sound').onsubmit = () => { tu('sound_aendern', { id: sAlt.id, name: $('s-name').value, farbe: $('s-farbe').value, laut: +$('s-laut').value }); };
$('s-weg').onclick = () => { $('d-sound').close(); tu('sound_weg', { id: sAlt.id, board: z.aktiv }); };
$('s-zu').onclick = () => $('d-sound').close();

function boardDialog(b) {
  bAlt = b;
  $('b-titel').textContent = b ? 'Board bearbeiten' : 'Neues Board';
  $('b-name').value = b?.name || '';
  $('b-weg').hidden = !b; $('b-weg').textContent = 'Board löschen'; $('b-weg').dataset.sicher = '';
  $('d-board').showModal();
}
$('f-board').onsubmit = () => { const name = $('b-name').value; bAlt ? tu('board_name', { id: bAlt.id, name }) : tu('board_neu', { name: name || 'Neues Board' }); };
$('b-weg').onclick = e => {
  const k = e.currentTarget;
  if (!k.dataset.sicher) { k.dataset.sicher = 1; k.textContent = `Wirklich löschen (${bAlt.sounds.length} Sounds)`; return; }
  $('d-board').close(); tu('board_weg', { id: bAlt.id });
};
$('b-zu').onclick = () => $('d-board').close();

$('einrichten-los').onclick = async e => {
  const k = e.currentTarget, f = $('einrichten-fehler');
  if (k.dataset.fertig) return $('d-einrichten').close();
  delete $('d-einrichten').dataset.selbst;
  k.disabled = true; f.hidden = true;
  try {
    const r = await sende('einrichten');
    k.dataset.fertig = 1; k.textContent = 'Fertig'; $('einrichten-zu').hidden = true; $('danach').hidden = false;
    if (r.neustart) { f.textContent = 'Starte Windows einmal neu, dann ist das virtuelle Mikrofon da. MorniBoard startet von selbst mit.'; f.hidden = false; }
    if (r.von_hand) { f.textContent = 'Windows hat das Standardmikrofon nicht umgestellt. Wähle in Discord als Eingabegerät „CABLE Output (VB-Audio Virtual Cable)“.'; f.hidden = false; }
  } catch (x) { f.textContent = x.message; f.hidden = false; k.textContent = 'Noch einmal versuchen'; }
  k.disabled = false;
};
$('einrichten-zu').onclick = () => $('d-einrichten').close();

$('zahnrad').onclick = async () => {
  $('d-einstellungen').showModal();
  const g = await tu('geraete');
  if (!g) return;
  const fuelle = (s, l, wert) => { s.replaceChildren(new Option('Automatisch', ''), ...l.map(g => new Option(g.name, g.id))); s.value = wert; if (s.selectedIndex < 0) s.value = ''; };
  fuelle($('mikro-wahl'), g.mikros, z.einstellungen.mikro);
  fuelle($('kopf-wahl'), g.kopfhoerer, z.einstellungen.kopfhoerer);
};
$('ein-zu').onclick = () => $('d-einstellungen').close();
$('neu-einrichten').onclick = () => {
  $('d-einstellungen').close();
  const k = $('einrichten-los'); delete k.dataset.fertig; k.textContent = 'Jetzt einrichten'; $('einrichten-zu').hidden = false; $('danach').hidden = true;
  document.querySelectorAll('#schritte li').forEach(l => delete l.dataset.stand);
  $('d-einrichten').showModal();
};
$('mikro-wahl').onchange = e => tu('einstellungen', { mikro: e.target.value });
$('kopf-wahl').onchange = e => tu('einstellungen', { kopfhoerer: e.target.value });
$('nochmal').onchange = e => tu('einstellungen', { nochmal: e.target.value });
for (const k of ['zwischenablage', 'rauschfilter', 'sonar_schutz', 'autostart']) $(k).onchange = e => tu('einstellungen', { [k]: e.target.checked });
for (const k of ['laut_andere', 'laut_ich']) $(k).oninput = e => tu('einstellungen', { [k]: +e.target.value });

const warte = async (knopf, op, dabei) => { knopf.disabled = true; const alt = knopf.textContent; knopf.textContent = dabei; const r = await tu(op); knopf.disabled = false; knopf.textContent = alt; return r; };
$('test').onclick = async e => {
  const r = await warte(e.currentTarget, 'schutztest', 'Test läuft');
  if (!r) return;
  $('test-text').textContent = !r.gueltig ? 'Der Test hat seinen Kontrollton nicht gehört. Bitte noch einmal starten.'
    : !r.mikro_dicht ? 'Achtung: Deine Stimme wäre im Stream doppelt zu hören.'
    : r.sounds_dicht ? 'Alles dicht: Weder deine Stimme noch die Sounds landen doppelt im Stream.'
    : 'Deine Stimme ist dicht. Nur die Sounds sind im Stream zusätzlich zu hören.';
};
for (const k of document.querySelectorAll('.hoerprobe')) k.onclick = async () => {
  const r = await warte(k, 'hoerprobe', 'Jetzt reden …');
  if (r?.spitze > 0.003) { hinweis('So hört dich Discord', 'gut'); setTimeout(() => kopfDialog(false), 3200); }
  else if (r) hinweis( 'Es kam nichts an. Wähle in den Einstellungen unter „Mein Mikrofon“ das richtige aus.', 'fehler');
};
/** Geräte zum Durchklicken: Jeder Klick stellt um und plingt genau auf dem Weg, den später die Sounds nehmen. */
async function kopfDialog(nurSuchen) {
  const g = await tu('geraete');
  if (!g) return;
  $('d-kopf').querySelector('h2').textContent = nurSuchen ? 'Kopfhörer finden' : 'Hast du dich gehört?';
  $('kopf-text').hidden = $('d-kopf').querySelector('h3').hidden = nurSuchen;
  $('kopf-liste').replaceChildren(...g.kopfhoerer.map(x => {
    const k = el('button', { type: 'button', className: 'leise', textContent: x.name });
    const an = () => z.einstellungen.kopfhoerer ? z.einstellungen.kopfhoerer === x.id : z.ton.kopfhoerer === x.name;
    k.setAttribute('aria-pressed', an());
    k.onclick = async () => {
      for (const y of $('kopf-liste').children) { y.disabled = true; y.setAttribute('aria-pressed', y === k); }
      // Steht der eigene Regler auf null, hört man auch auf dem richtigen Gerät nichts.
      await tu('einstellungen', { kopfhoerer: x.id, ...(z.einstellungen.laut_ich < .15 ? { laut_ich: .5 } : {}) });
      for (let i = 0; i < 20 && z.ton.kopfhoerer !== x.name; i++) await new Promise(r => setTimeout(r, 200));
      await new Promise(r => setTimeout(r, 300));
      await tu('pling');
      for (const y of $('kopf-liste').children) y.disabled = false;
      if (z.ton.kopf_leise) hinweis('Dieses Gerät ist in Windows stumm oder ganz leise.', 'fehler');
    };
    return k;
  }));
  if (!$('d-kopf').open) $('d-kopf').showModal();
}
$('kopf-zu').onclick = () => $('d-kopf').close();
$('kopf-finden').onclick = () => kopfDialog(true);
$('bericht').onclick = async e => {
  const r = await warte(e.currentTarget, 'bericht', 'Moment');
  if (r) navigator.clipboard.writeText(r.text).then(() => hinweis('Bericht kopiert, jetzt einfach einfügen', 'gut'), () => hinweis('Kopieren klappt nicht', 'fehler'));
};
$('sd').onclick = async e => { const r = await warte(e.currentTarget, 'streamdeck', 'Moment'); if (r) hinweis(r.streamdeck ? 'Bestätige die Installation im Stream-Deck-Programm' : 'Das Stream-Deck-Programm ist nicht installiert', r.streamdeck ? '' : 'fehler'); };
$('hilfe').onclick = () => $('d-hilfe').showModal();
$('hilfe-zu').onclick = () => $('d-hilfe').close();
$('entfernen').onclick = () => $('d-entfernen').showModal();
$('entf-zu').onclick = () => $('d-entfernen').close();
$('entf-los').onclick = () => tu('entfernen');
$('erw').onclick = e => warte(e.currentTarget, 'erweiterung', 'Moment');
function neueVersion(v) { const k = $('update'); k.dataset.neu = 1; k.textContent = 'Installieren'; $('update-text').textContent = `Version ${v} ist da.`; }
// Einmal nach dem Start still nachsehen; ohne Internet passiert einfach nichts.
setTimeout(() => sende('update_pruefen').then(r => { if (r?.neu) { neueVersion(r.neu); hinweis(`Version ${r.neu} ist da: Einstellungen, „Installieren“`); } }).catch(() => {}), 6000);
$('update').onclick = async e => {
  const k = e.currentTarget;
  if (k.dataset.neu) { $('update-text').textContent = 'Wird geladen, MorniBoard startet gleich neu.'; tu('update_machen'); return; }
  const r = await warte(k, 'update_pruefen', 'Moment');
  if (!r) return;
  if (r.neu) neueVersion(r.neu);
  else $('update-text').textContent = 'Du hast die neueste Version.';
};

$('mikro').onclick = () => tu('stumm');
$('stopp').onclick = () => tu('stopp');
onkeydown = e => { if (e.key === 'Escape' && !document.querySelector('dialog[open]')) tu('stopp'); };
verbinden();
