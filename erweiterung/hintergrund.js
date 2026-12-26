// Reicht gefundene Sounds an die MorniBoard-App auf diesem Rechner weiter.
const PORTS = [47811, 47812, 47813, 47814, 47815];
let port = null;
async function finde() {
  for (const p of port ? [port, ...PORTS] : PORTS) {
    try { if ((await (await fetch(`http://127.0.0.1:${p}/browser/hallo`, { signal: AbortSignal.timeout(800) })).json()).ok) return (port = p); } catch { /* nächster */ }
  }
  throw new Error('MorniBoard läuft nicht. Starte es und klick noch einmal.');
}
chrome.runtime.onMessage.addListener((m, _von, antwort) => {
  (async () => {
    const r = await fetch(`http://127.0.0.1:${await finde()}/browser/import`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(m) });
    if (r.status === 403) throw new Error('MorniBoard kennt diese Erweiterung nicht. Lade sie aus dem Ordner der App neu.');
    return r.json();
  })().then(antwort, e => antwort({ ok: false, fehler: e.message }));
  return true;
});
