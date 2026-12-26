// Spielt Stream Deck: startet das Plugin, legt 15 Tasten auf und drückt sie. Braucht eine laufende App (MORNIBOARD_DATEN).
import { WebSocketServer } from 'ws';
import { spawn } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import assert from 'node:assert';
setTimeout(() => { console.error('Zeit abgelaufen'); process.exit(1); }, 20000);
const A = 'com.morni.morniboard.', bilder = {}, ereignisse = [];
const srv = new WebSocketServer({ port: 0 });
const port = srv.address().port;
const kind = spawn(process.execPath, ['com.morni.morniboard.sdPlugin/bin/plugin.js', '-port', port, '-pluginUUID', 'X', '-registerEvent', 'registerPlugin', '-info', '{}'], { stdio: 'inherit' });
const sock = await new Promise(r => srv.on('connection', r));
sock.on('message', d => { const m = JSON.parse(d); ereignisse.push(m); if (m.event === 'setImage') bilder[m.context] = decodeURIComponent(m.payload.image.split(',').slice(1).join(',')); });
const warte = ms => new Promise(r => setTimeout(r, ms));
const zeige = (c, art, r, s, settings = {}) => sock.send(JSON.stringify({ event: 'willAppear', action: A + art, context: c, device: 'D', payload: { coordinates: { row: r, column: s }, settings } }));
const druck = c => sock.send(JSON.stringify({ event: 'keyDown', context: c, action: 'x', device: 'D', payload: {} }));
const text = c => [...bilder[c].matchAll(/<text[^>]*>([^<]*)/g)].map(m => m[1]).join(' ');
try {
  await warte(300);
  assert.equal(ereignisse[0].event, 'registerPlugin');
  for (let i = 14; i >= 0; i--) { const r = Math.floor(i / 5), s = i % 5; if (i < 11) zeige('k' + i, 'platz', r, s); }
  zeige('zu', 'seite', 2, 1, { richtung: 'zurueck' }); zeige('we', 'seite', 2, 2); zeige('mi', 'mikro', 2, 3); zeige('st', 'stopp', 2, 4);
  await warte(1500);
  const erste = text('k0');
  assert(erste && !erste.includes('starten'), 'Tasten füllen sich von selbst');
  assert.match(text('we'), /1 von 4/);
  druck('k0'); await warte(60);
  assert(bilder.k0.includes('fill-opacity=".35"'), 'gespielte Taste leuchtet');
  druck('st'); await warte(60);
  assert(!bilder.k0.includes('fill-opacity=".35"'), 'Stopp macht sie dunkel');
  druck('mi'); await warte(60); assert.match(text('mi'), /Stumm/);
  druck('mi'); await warte(60); assert.match(text('mi'), /Mikro an/);
  writeFileSync(process.env.BILD || '/dev/null', JSON.stringify(bilder));
  druck('we'); await warte(60);
  assert.match(text('we'), /2 von 4/); assert.notEqual(text('k0'), erste, 'Blättern zeigt andere Sounds');
  druck('zu'); await warte(60); assert.equal(text('k0'), erste);
  druck('zu'); await warte(150); assert.match(text('zu'), /Mein Board/, 'zurück geht ins vorige Board');
  druck('we'); await warte(150); assert.equal(text('k0'), erste);
  const vor = ereignisse.length;
  sock.send(JSON.stringify({ event: 'propertyInspectorDidAppear', action: A + 'sound', context: 'k0', device: 'D' })); await warte(60);
  const l = ereignisse.slice(vor).find(e => e.event === 'sendToPropertyInspector');
  assert(l.payload.boards.length === 2 && l.payload.boards[1].sounds.length === 36);
  assert(!ereignisse.some(e => e.event === 'showAlert'));
  console.log('Stream-Deck-Test: alles gut');
} catch (e) { console.error(e); process.exitCode = 1; } finally { kind.kill(); srv.close(); process.exit(); }
