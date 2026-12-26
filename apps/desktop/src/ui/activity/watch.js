// The page of "watch together": plays one video and keeps it at the moment
// the app names. It decides nothing: play, pause and the end go to the app.
(() => {
  const app = window.chrome.webview, YT = 'https://www.youtube-nocookie.com';
  const say = (t, more) => app.postMessage(JSON.stringify({ t, ...more }));
  const now = () => performance.now() / 1000;
  let on = null, may = false, volume = 1, player = null;
  const target = () => on.pos + (on.playing ? now() - on.since : 0);

  // A player: { time(), state(): 'play'|'pause'|'wait'|'end'|'none', length(), play(), pause(), seek(s), volume(v), rate?(r), gone() }
  function youtube(id, address, lang) {
    const f = document.createElement('iframe');
    let st = -1, at = 0, atSince = now(), length = 0, ready = false, silent = -1;
    const send = (func, ...args) => f.contentWindow && f.contentWindow.postMessage(JSON.stringify({ event: 'command', func, args, id: 1, channel: 'widget' }), YT);
    const q = new URLSearchParams({ enablejsapi: 1, origin: location.origin, widget_referrer: location.origin, autoplay: on.playing ? 1 : 0, controls: 0, disablekb: 1, fs: 0, rel: 0, playsinline: 1, iv_load_policy: 3, hl: lang, start: Math.floor(target()) });
    f.src = `${YT}/embed/${address}?${q}`;
    f.allow = 'autoplay; encrypted-media';
    f.referrerPolicy = 'strict-origin-when-cross-origin';
    f.sandbox = 'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-presentation';
    const hear = e => {
      if (e.source !== f.contentWindow || e.origin !== YT || typeof e.data !== 'string') return;
      let m; try { m = JSON.parse(e.data) } catch { return }
      if (!m || m.event === 'onError') { if (m) say('failed', { id }); return }
      if (!ready) { ready = true; send('addEventListener', 'onError'); send('addEventListener', 'onStateChange') }
      const i = m.info;
      if (m.event === 'onStateChange' && typeof i === 'number') st = i;
      if (!i || typeof i !== 'object') return;
      if (typeof i.playerState === 'number') st = i.playerState;
      if (typeof i.currentTime === 'number') { at = i.currentTime; atSince = now() }
      if (typeof i.duration === 'number') length = i.duration;
    };
    addEventListener('message', hear);
    const hello = setInterval(() => ready ? clearInterval(hello) : f.contentWindow && f.contentWindow.postMessage(JSON.stringify({ event: 'listening', id: 1, channel: 'widget' }), YT), 250);
    document.body.append(f);
    return {
      time: () => at + (st === 1 ? Math.min(now() - atSince, 1) : 0),
      state: () => !ready ? 'wait' : { 0: 'end', 1: 'play', 2: 'pause', 3: 'wait' }[st] || 'none',
      length: () => length, near: 0.4,
      play: () => send('playVideo'), pause: () => send('pauseVideo'),
      seek: s => { send('seekTo', s, true); at = s; atSince = now() },
      volume: v => { const n = Math.round(v * 100); if (ready && n !== silent) { silent = n; send(n ? 'unMute' : 'mute'); send('setVolume', n) } },
      gone: () => { clearInterval(hello); removeEventListener('message', hear); f.remove() },
    };
  }
  function file(id, address) {
    const v = document.createElement('video');
    v.src = address; v.playsInline = true; v.preload = 'auto'; v.disablePictureInPicture = true;
    v.onerror = () => say('failed', { id });
    v.onclick = () => { if (may) say(on.playing ? 'pause' : 'play', { s: Math.max(0, v.currentTime) }) };
    document.body.append(v);
    return {
      time: () => v.currentTime,
      state: () => v.ended ? 'end' : v.readyState < 2 || v.seeking ? 'wait' : v.paused ? 'pause' : v.readyState < 3 ? 'wait' : 'play',
      length: () => Number.isFinite(v.duration) ? v.duration : 0, near: 0.08,
      play: () => v.play().catch(() => {}), pause: () => v.pause(),
      seek: s => { v.currentTime = s }, volume: x => { v.volume = x; v.muted = !x }, rate: r => { if (v.playbackRate !== r) v.playbackRate = r },
      gone: () => { v.onerror = null; v.pause(); v.removeAttribute('src'); v.load(); v.remove() },
    };
  }

  // per video: what was told, what the player was last asked, how long it needs to jump
  let told, asked, askedAt, settled, lead, jumpAt, jumps, wrong, lastDrift = 0;
  function fresh() { told = {}; asked = ''; askedAt = -9; settled = false; lead = 0; jumpAt = -9; jumps = 0; wrong = 0 }
  const ask = what => { if (asked !== what || now() - askedAt > 2) { asked = what; askedAt = now(); player[what]() } };

  // The engine stops a film without sound while the page is covered, and goes
  // on with it afterwards: neither is the person's doing.
  let seen = now();
  const engines = () => document.hidden || now() - seen < 2;
  document.addEventListener('visibilitychange', () => {
    seen = now();
    // back in sight: where the room is by now
    settled = false; asked = ''; wrong = 1; jumps = 0; jumpAt = -9;
    if (!document.hidden) tick();
  });

  function tick() {
    if (!on || !player) return;
    player.volume(volume);
    const st = player.state(), len = player.length(), want = target(), t = player.time(), quiet = now() - Math.max(askedAt, on.since) > 1.5;
    if (len && told.length !== len) { told.length = len; say('length', { id: on.id, s: len }) }
    if (on.playing && (st === 'end' || len && want > len + 1)) { if (!told.end) { told.end = true; say('ended', { id: on.id }) } return }
    if (on.playing) {
      if (st === 'play') {
        settled = true;
        const off = want - t;
        if (Math.abs(off) <= player.near) { wrong = 0; jumps = 0; player.rate && player.rate(1) }
        else if (player.rate && Math.abs(off) < 1.5) player.rate(off > 0 ? 1.06 : 0.94);
        // twice in a row, so one late answer of the player moves nothing
        else if (++wrong >= 2 && now() - jumpAt > 2 + jumps * 3) {
          // it needs a while to jump: next time a little further
          if (now() - jumpAt < 12) lead = Math.min(3, Math.max(0, lead + off * 0.8));
          jumpAt = now(); jumps++; wrong = 0; player.rate && player.rate(1);
          player.seek(Math.max(0, want + lead));
        }
        if (now() - lastDrift > 5) { lastDrift = now(); say('drift', { s: off }) }
      } else if (st === 'pause' && document.hidden) {
        // it waits until it is seen
      } else if (st === 'pause' && settled && quiet && !engines() && len - t > 1.5) {
        // the person stopped the video itself
        settled = false;
        may ? say('pause', { s: Math.max(0, t) }) : ask('play');
      } else if (st !== 'wait') ask('play');
    } else {
      if (st === 'pause') {
        settled = true;
        if (Math.abs(want - t) > 0.5 && now() - jumpAt > 1) { jumpAt = now(); player.seek(want) }
      } else if (st === 'play') {
        if (settled && quiet && !engines()) { settled = false; may ? say('play', { s: Math.max(0, t) }) : ask('pause') } else ask('pause');
      }
    }
  }
  app.addEventListener('message', e => {
    const m = e.data;
    if (m.t !== 'set') return;
    may = m.may; volume = m.volume;
    const before = on;
    on = m.on && { ...m.on, since: now() };
    if (!on || !before || before.id !== on.id) {
      if (player) player.gone();
      player = null; fresh();
      if (on) player = on.youtube ? youtube(on.id, on.address, m.lang) : file(on.id, on.address);
    } else if (before.playing !== on.playing || Math.abs(before.pos + (before.playing ? on.since - before.since : 0) - on.pos) > 0.3) {
      settled = false; wrong = 1; jumps = 0; jumpAt = -9; told.end = false; asked = '';
    }
    tick();
  });
  setInterval(tick, 250);
  // tests look here
  window.zrzurWatch = () => on && player && { want: target(), at: player.time(), state: player.state(), lead, length: player.length() };
  say('ready');
})();
