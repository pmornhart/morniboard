// Geht auf echtem Windows den Weg eines Nutzers: Datei starten, einrichten, reden, Sound drücken, neu starten.
// Aufruf: node alltag.mjs <MorniBoard.exe> <Helfer.exe> <Bilderordner>
import { chromium } from 'playwright-core';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const [exe, helfer, bilder] = process.argv.slice(2).map(p => path.resolve(p));
fs.mkdirSync(bilder, { recursive: true });
const warte = ms => new Promise(r => setTimeout(r, ms));
const ps = s => { try { return execFileSync('pwsh', ['-NoProfile', '-Command', s], { encoding: 'utf8' }).trim(); } catch (e) { return `FEHLER ${e.message.slice(0, 300)}`; } };
const ergebnis = [];
const pruefe = (name, ok, dazu = '') => { ergebnis.push(ok); console.log(`${ok ? 'OK    ' : 'FEHLER'} ${name} ${typeof dazu === 'string' ? dazu : JSON.stringify(dazu)}`); };
const installiert = path.join(process.env.LOCALAPPDATA, 'Programs', 'MorniBoard', 'MorniBoard.exe');
const daten = path.join(process.env.APPDATA, 'MorniBoard');

let nr = 0;
function desktopbild(name) {
  const p = path.join(bilder, `${String(++nr).padStart(2, '0')}-${name}.png`);
  ps(`Add-Type -A System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size); $i.Save('${p}')`);
}
/** Startet wie ein Doppelklick. */
function starte(datei, ...args) {
  vorher = kennung();
  const k = spawn(datei, args, { detached: true, stdio: 'ignore' });
  k.on('error', e => console.log(`Start klappt nicht: ${e.message}`));
  k.unref();
}
const lies = () => { try { return JSON.parse(fs.readFileSync(path.join(daten, 'verbindung.json'), 'utf8')); } catch { return null; } };
const kennung = () => lies()?.geheim;
let vorher, browser;
/** Öffnet dieselbe Oberfläche im Browser, und zwar so früh wie möglich nach dem Start. */
async function oberflaeche(neu = true, sek = 25) {
  browser ??= await chromium.launch({ channel: 'msedge' });
  for (let i = 0; i < sek * 20; i++) {
    const v = lies();
    if (v && (!neu || v.geheim !== vorher)) {
      const s = await browser.newPage();
      s.on('pageerror', e => console.log('Oberfläche:', e.message));
      try { await s.goto(`http://127.0.0.1:${v.port}/?g=${v.geheim}`, { timeout: 5000 }); return s; } catch { await s.close(); }
    }
    await warte(50);
  }
  return null;
}
const taste = t => ps(`$w = New-Object -ComObject WScript.Shell; $p = Get-Process MorniBoard | ? MainWindowTitle | select -First 1; [void]$w.AppActivate($p.Id); Start-Sleep -m 400; $w.SendKeys('${t}')`);
const fenster = () => ps('Get-Process MorniBoard -ErrorAction SilentlyContinue | % { $_.MainWindowTitle }');
/** Wie ein Absturz: nur das Hauptprogramm verschwindet, nicht sein kleiner Helfer. */
const toete = async () => {
  ps(`Get-CimInstance Win32_Process -Filter "Name='MorniBoard.exe'" | ? { $_.CommandLine -notmatch '--waechter' } | % { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`);
  await warte(3000);
};
function probe(hoere, spiele = '(nichts)') {
  const nach = path.join(bilder, 'probe.json');
  fs.rmSync(nach, { force: true });
  execFileSync(helfer, ['--probe', hoere, '--spiele', spiele, '--nach', nach]);
  return JSON.parse(fs.readFileSync(nach, 'utf8'));
}
const MIKRO = 'VB-Audio Hi-Fi Cable'; // was hier hineinläuft, hört das „echte“ Mikrofon

// 1. Heruntergeladene Datei starten
console.log('vorher', probe('standard'));
starte(exe);
let s = await oberflaeche();
await warte(1500); desktopbild('erster-start');
pruefe('Fenster geht beim ersten Start auf', !!s && fenster().includes('MorniBoard'), fenster());
if (s) {
  pruefe('Einrichten wird angeboten', await s.locator('#d-einrichten').evaluate(d => d.open));
  // Echter Tastendruck im echten Fenster; der Knopf hat dort schon den Fokus.
  taste('{ENTER}');
  await warte(1500);
  if (!lies() || !(await s.locator('#schritte li[data-stand]').count())) { console.log('Tastendruck kam nicht an, klicke im Browser'); await s.click('#einrichten-los'); }
  await s.waitForFunction(() => { const l = document.querySelector('#schritte li:last-child').dataset.stand; return l && l !== 'läuft'; }, null, { timeout: 100000 }).catch(e => console.log(e.message));
  await warte(1000); desktopbild('eingerichtet');
  console.log('Schritte', await s.locator('#schritte li').evaluateAll(l => l.map(x => `${x.dataset.s}=${x.dataset.stand}`)));
  const f = await s.locator('#einrichten-fehler').evaluate(x => x.hidden ? '' : x.textContent);
  pruefe('Einrichten ohne Fehler', !f, f);
}
await warte(3000);
let p = probe('standard', MIKRO);
pruefe('Stimme kommt im Windows-Standardmikrofon an', p.standard_mikro?.includes('CABLE Output') && p.spitze > 0.003, p);

// 2. Sound holen und drücken
if (s) {
  await s.locator('#d-einrichten').evaluate(d => d.close()).catch(() => {});
  ps(`Set-Clipboard 'https://www.myinstants.com/en/instant/vine-boom-sound-70972/'`);
  await warte(8000);
  console.log('nach Zwischenablage', await s.locator('.taste').count(), await s.locator('#hinweise').textContent());
  const wav = path.join(bilder, 'Pruefton.wav'), n = 48000 * 4, b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(96000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.sin(i * 1000 * Math.PI * 2 / 48000) * 12000, 44 + i * 2);
  fs.writeFileSync(wav, b);
  await s.setInputFiles('#datei', wav);
  await s.locator('.taste', { hasText: 'Pruefton' }).waitFor({ timeout: 8000 }).catch(e => console.log(e.message));
  for (const [wo, geraet] of [['beim Freund', 'standard'], ['auf dem eigenen Kopfhörer', 'Hi-Fi Cable Output']]) {
    await s.locator('.taste', { hasText: 'Pruefton' }).click({ timeout: 5000 }).catch(e => console.log(e.message));
    p = probe(geraet);
    pruefe(`Sound kommt an: ${wo}`, p.spitze > 0.02, p);
    await s.click('#stopp').catch(() => {}); await warte(500);
  }
  // „Mich selbst hören“: erst aufnehmen, dann muss es auf dem Kopfhörer ankommen.
  const h = s.evaluate(() => sende('hoerprobe').catch(e => ({ fehler: e.message })));
  await warte(100); probe('standard', MIKRO);
  const r = await h;
  p = probe('Hi-Fi Cable Output');
  pruefe('Mich selbst hören', r.spitze > 0.003 && p.spitze > 0.02, { aufnahme: r, kopfhoerer: p.spitze });
  await s.locator('#d-kopf').waitFor({ timeout: 8000 }).catch(() => {});
  await s.evaluate(() => kopfDialog(true));
  await s.locator('#kopf-liste button').first().click();
  p = probe('Hi-Fi Cable Output'); const p2 = probe('Hi-Fi Cable Output');
  pruefe('Kopfhörer finden: Pling kommt an', Math.max(p.spitze, p2.spitze) > 0.02, [p.spitze, p2.spitze]);
  desktopbild('kopfhoerer-gewaehlt');
  await s.locator('#kopf-zu').click();
  const b2 = await s.evaluate(() => sende('bericht').catch(e => ({ text: e.message })));
  pruefe('Bericht nennt Geräte und verrät keinen Benutzernamen', b2.text.includes('CABLE Output') && !b2.text.includes('runneradmin'), b2.text.slice(0, 500));
  desktopbild('sounds');
}

// 3. Programm stürzt ab oder wird hart beendet: das echte Mikrofon muss zurückkommen
await s?.close();
await toete();
p = probe('standard', MIKRO);
pruefe('Nach Absturz ist das echte Mikrofon zurück', !p.standard_mikro?.includes('CABLE Output') && p.spitze > 0.003, p);

// 4. Wieder starten: so wie nach dem Hochfahren, dann per Verknüpfung
const link = path.join(ps(`[Environment]::GetFolderPath('Desktop')`), 'MorniBoard.lnk');
pruefe('Symbol auf dem Desktop', fs.existsSync(link), link);
starte(installiert, '--hintergrund');
await warte(5000);
starte(fs.existsSync(link) ? installiert : exe);
s = await oberflaeche(false);
await warte(3000); desktopbild('zweiter-start');
pruefe('Fenster geht beim zweiten Start auf', !!s && fenster().includes('MorniBoard'), fenster());
if (s) {
  pruefe('Einrichten kommt nicht noch einmal', !(await s.locator('#d-einrichten').evaluate(d => d.open)), await s.locator('#stand').textContent());
  pruefe('Sounds sind noch da', await s.locator('.taste').count() > 0);
}
p = probe('standard', MIKRO);
pruefe('Stimme kommt nach dem Neustart an', p.standard_mikro?.includes('CABLE Output') && p.spitze > 0.003, p);

// 5. Fünfmal kalt starten: nie darf das Einrichten kommen
let falsch = 0;
for (let i = 0; i < 5; i++) {
  await s?.close();
  await toete();
  starte(exe);
  s = await oberflaeche();
  await warte(1500);
  if (!s || await s.locator('#d-einrichten').evaluate(d => d.open)) falsch++;
}
desktopbild('fuenfter-kaltstart');
// Philips Fall: MorniBoard hält sich für nicht eingerichtet, das Kabel ist aber da. Dann richtet es sich selbst ein.
await s?.close(); await toete();
const bestand = path.join(daten, 'morniboard.json');
const j = JSON.parse(fs.readFileSync(bestand, 'utf8')); j.einstellungen.eingerichtet = false; fs.writeFileSync(bestand, JSON.stringify(j));
starte(exe); s = await oberflaeche(); await warte(6000);
const zu = s && !await s.locator('#d-einrichten').evaluate(d => d.open);
const wieder = JSON.parse(fs.readFileSync(bestand, 'utf8')).einstellungen.eingerichtet;
pruefe('Vergessenes Einrichten holt MorniBoard selbst nach', zu && wieder, { zu, wieder });
pruefe('Fünf Kaltstarts der heruntergeladenen Datei ohne Einrichten', falsch === 0, `falsch: ${falsch}`);
for (const f of ['fehler.log', 'protokoll.txt']) if (fs.existsSync(path.join(daten, f))) console.log(`--- ${f}\n${fs.readFileSync(path.join(daten, f), 'utf8').slice(-6000)}`);
await browser?.close().catch(() => {});
ps('Stop-Process -Name MorniBoard -Force -ErrorAction SilentlyContinue');
console.log(`${ergebnis.filter(Boolean).length} von ${ergebnis.length} bestanden`);
process.exit(ergebnis.every(Boolean) ? 0 : 1);
