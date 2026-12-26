// Von Stream Deck aufgerufen, sobald die Einstellungen einer Taste offen sind.
let ws, uuid, einst = {};
const wahl = document.querySelector('select');
window.connectElgatoStreamDeckSocket = (port, id, event, _info, aktion) => {
  uuid = id;
  const a = JSON.parse(aktion);
  einst = a.payload.settings || {};
  ws = new WebSocket('ws://127.0.0.1:' + port);
  ws.onopen = () => { ws.send(JSON.stringify({ event, uuid })); ws.send(JSON.stringify({ event: 'sendToPlugin', action: a.action, context: uuid, payload: { liste: true } })); window.zeigen(null); };
  ws.onmessage = e => { const m = JSON.parse(e.data); if (m.event === 'sendToPropertyInspector') window.zeigen(m.payload); };
};
const speichern = neu => { einst = { ...einst, ...neu }; ws.send(JSON.stringify({ event: 'setSettings', context: uuid, payload: einst })); };
