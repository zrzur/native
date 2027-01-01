// The settings panel. It talks to the plugin through Stream Deck and never sees the token.
(() => {
  const TEXTS = globalThis.ZRZUR_TEXTS;
  const $ = (id) => document.getElementById(id);
  let language = 'en';
  let status = 'off';

  function draw() {
    const t = TEXTS[language];
    document.documentElement.lang = language;
    document.documentElement.dir = language === 'ar' ? 'rtl' : 'ltr';
    for (const el of document.querySelectorAll('[data-text]')) el.textContent = t[el.dataset.text];
    $('status').textContent = t[status];
    $('where').hidden = status !== 'off';
    $('connect').hidden = status === 'ready' || status === 'asking';
  }

  // Stream Deck calls this once the page is there
  globalThis.connectElgatoStreamDeckSocket = (port, uuid, registerEvent, info, actionInfo) => {
    const app = JSON.parse(info).application ?? {};
    const { action, payload } = JSON.parse(actionInfo);
    const socket = new WebSocket(`ws://127.0.0.1:${port}`);
    const send = (event, payload) => socket.send(JSON.stringify({ event, context: uuid, action, payload }));
    const code = app.language ?? 'en';
    language = code.startsWith('zh') ? 'zh-Hans' : TEXTS[code] ? code : 'en';

    if (action === 'com.zrzur.calls.mute') {
      $('mode-row').hidden = false;
      $('mode').value = payload.settings?.mode ?? 'toggle';
      $('mode').onchange = () => send('setSettings', { mode: $('mode').value });
    }
    $('connect').onclick = () => send('sendToPlugin', { ask: 'connect' });
    $('language').onchange = () => send('sendToPlugin', { language: $('language').value });

    socket.onopen = () => {
      socket.send(JSON.stringify({ event: registerEvent, uuid }));
      send('sendToPlugin', { ask: 'status' });
    };
    socket.onmessage = (e) => {
      const m = JSON.parse(e.data);
      if (m.event !== 'sendToPropertyInspector') return;
      if (TEXTS[m.payload.language]) language = m.payload.language;
      status = m.payload.status;
      $('language').value = m.payload.chosen;
      draw();
    };
    draw();
  };
})();
