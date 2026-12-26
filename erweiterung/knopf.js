// Setzt auf myinstants.com an jeden Sound einen Plus-Knopf und unten rechts einen für die ganze Seite.
const fund = k => {
  const m = /play\('([^']+)'/.exec(k.getAttribute('onclick') || '');
  if (!m) return null;
  const kachel = k.closest('.instant'), a = kachel?.querySelector('.instant-link');
  const f = kachel?.querySelector('.small-button-background')?.style.backgroundColor.match(/\d+/g);
  return {
    name: (a?.textContent || k.title || 'Sound').trim(), mp3: new URL(m[1], location.origin).href,
    farbe: f ? '#' + f.slice(0, 3).map(x => (+x).toString(16).padStart(2, '0')).join('') : '', seite: a?.href || location.href,
  };
};
const einzel = () => {
  const mp3 = document.querySelector('meta[property="og:audio"]')?.content, h = document.querySelector('#instant-page-title');
  if (!mp3 || !h) return null;
  const f = document.querySelector('.large-button-background')?.style.backgroundColor.match(/\d+/g);
  return { h, f: { name: h.textContent.trim(), mp3, farbe: f ? '#' + f.slice(0, 3).map(x => (+x).toString(16).padStart(2, '0')).join('') : '', seite: location.href } };
};
async function schicke(knopf, nachricht) {
  const alt = knopf.textContent;
  knopf.disabled = true; knopf.textContent = '…';
  let r;
  try { r = await chrome.runtime.sendMessage(nachricht); } catch { r = { ok: false, fehler: 'Lade die Seite einmal neu.' }; }
  knopf.disabled = false;
  if (r?.ok) { knopf.textContent = nachricht.funde.length > 1 ? `${r.wert.neu} Sounds sind drin` : '✓'; knopf.classList.add('mb-drin'); }
  else { knopf.textContent = alt; melde(r?.fehler || 'Das hat nicht geklappt.'); }
}
function melde(t) {
  const d = document.createElement('div');
  d.className = 'mb-meldung'; d.textContent = t; document.body.append(d);
  setTimeout(() => d.remove(), 5000);
}
const knopf = (text, titel, klasse, klick) => {
  const b = document.createElement('button');
  b.type = 'button'; b.className = 'mb-knopf ' + klasse; b.textContent = text; b.title = titel;
  b.addEventListener('click', e => { e.preventDefault(); e.stopPropagation(); klick(b); });
  return b;
};
const alle = () => [...document.querySelectorAll('.instant .small-button')].map(fund).filter(Boolean);
function boardName() {
  const p = /\/profile\/([^/]+)/.exec(location.pathname);
  const n = p ? decodeURIComponent(p[1]) : [...document.querySelectorAll('#breadcrumbs span')].at(-1)?.textContent.trim();
  return (n || document.title.split(/[|-]/)[0].trim() || 'MyInstants').slice(0, 40);
}
function ausstatten() {
  for (const k of document.querySelectorAll('.instant .small-button:not([data-mb])')) {
    k.dataset.mb = 1;
    const f = fund(k);
    if (f) k.closest('.instant').append(knopf('+', `„${f.name}“ ins MorniBoard`, 'mb-plus', b => schicke(b, { funde: [f] })));
  }
}
ausstatten();
new MutationObserver(ausstatten).observe(document.body, { childList: true, subtree: true });
const e = einzel();
if (e) e.h.after(knopf('Ins MorniBoard', 'Diesen Sound übernehmen', 'mb-gross', b => schicke(b, { funde: [e.f] })));
else if (alle().length > 1) document.body.append(knopf('Ganze Seite ins MorniBoard', 'Alle Sounds, die gerade geladen sind, als eigenes Board', 'mb-seite', b => schicke(b, { funde: alle(), board_name: boardName() })));
