// The Stream Deck side: keys, dials, the settings panel. One Link serves them all.
import { readFileSync } from 'node:fs';
import { Link } from './link.mjs';
import '../ui/strings.js';

const PLUGIN = 'com.zrzur.calls';
const TEXTS = globalThis.ZRZUR_TEXTS;

/** flag: what turns the key to its second state. call: only useful in a call. */
const ACTIONS = {
  mute: { flag: 'muted' },
  deafen: { flag: 'deafened' },
  camera: { flag: 'camera', call: true },
  share: { flag: 'sharing', call: true },
  leave: { call: true },
  show: {},
};
const MODES = ['toggle', 'on', 'off', 'talk'];

const images = new Map();
function image(name) {
  if (!images.has(name)) {
    const file = new URL(`../imgs/keys/${name}@2x.png`, import.meta.url);
    images.set(name, `data:image/png;base64,${readFileSync(file).toString('base64')}`);
  }
  return images.get(name);
}

export function parseArgs(argv) {
  const args = {};
  for (let i = 0; i + 1 < argv.length; i++) {
    if (argv[i].startsWith('-')) args[argv[i].slice(1)] = argv[++i];
  }
  return { port: args.port, uuid: args.pluginUUID, register: args.registerEvent, info: JSON.parse(args.info ?? '{}') };
}

export class Plugin {
  #deck;
  #uuid;
  #link = null;
  #linkOptions;
  #saved = null;
  #language;
  #deckLanguage;
  #keys = new Map();
  /** The settings panel that is open, if any */
  #panel = null;
  /** The keys that hold push to talk now */
  #talking = new Set();

  constructor({ port, uuid, register, info }, { link = {}, onClose = () => process.exit(0) } = {}) {
    this.#uuid = uuid;
    this.#linkOptions = link;
    this.#deckLanguage = pickLanguage(info.application?.language);
    this.#language = this.#deckLanguage;
    const deck = (this.#deck = new WebSocket(`ws://127.0.0.1:${port}`));
    deck.onopen = () => {
      this.#send({ event: register, uuid });
      this.#send({ event: 'getGlobalSettings', context: uuid });
    };
    deck.onmessage = (e) => this.#event(JSON.parse(e.data));
    deck.onerror = () => {};
    deck.onclose = () => {
      this.#link?.stop();
      onClose();
    };
  }

  close() {
    this.#deck.close();
  }

  #send(message) {
    if (this.#deck.readyState === 1) this.#deck.send(JSON.stringify(message));
  }

  /** Only fixed words reach the log, never a message or a setting */
  #log = (message) => this.#send({ event: 'logMessage', payload: { message } });

  #t(id) {
    return TEXTS[this.#language][id] ?? TEXTS.en[id];
  }

  // ---- what Stream Deck says ----

  #event(m) {
    const { event, context, payload = {} } = m;
    switch (event) {
      case 'didReceiveGlobalSettings':
        this.#settings(payload.settings ?? {});
        break;
      case 'willAppear':
        this.#keys.set(context, {
          context,
          action: m.action.slice(PLUGIN.length + 1),
          dial: payload.controller === 'Encoder',
          multi: payload.isInMultiAction === true,
          mode: pickMode(payload.settings),
          shown: {},
        });
        this.#startLink();
        this.#draw(this.#keys.get(context));
        break;
      case 'willDisappear':
        // the page changed under the finger: the key up will never come here
        this.#release(context);
        this.#keys.delete(context);
        break;
      case 'didReceiveSettings': {
        const key = this.#keys.get(context);
        if (!key) break;
        key.mode = pickMode(payload.settings);
        if (key.mode !== 'talk') this.#release(context);
        break;
      }
      case 'keyDown':
      case 'dialDown':
        this.#down(context, payload.userDesiredState);
        break;
      case 'keyUp':
      case 'dialUp':
        this.#release(context);
        break;
      case 'touchTap': {
        const key = this.#keys.get(context);
        // a touch has no "up", so it cannot hold the microphone open
        if (key && key.mode !== 'talk') this.#down(context);
        break;
      }
      case 'propertyInspectorDidAppear':
        this.#panel = context;
        this.#drawPanel();
        break;
      case 'propertyInspectorDidDisappear':
        if (this.#panel === context) this.#panel = null;
        break;
      case 'sendToPlugin':
        this.#fromPanel(context, payload);
        break;
    }
  }

  /** Comes once at the start; later the plugin is the only one that writes them */
  #settings(saved) {
    if (this.#saved) return;
    this.#saved = {
      token: typeof saved.token === 'string' ? saved.token : null,
      refused: saved.refused === true,
      language: TEXTS[saved.language] ? saved.language : null,
    };
    this.#language = this.#saved.language ?? this.#deckLanguage;
    this.#startLink();
    this.#drawAll();
  }

  #save(change) {
    Object.assign(this.#saved, change);
    const settings = Object.fromEntries(Object.entries(this.#saved).filter(([, v]) => v));
    this.#send({ event: 'setGlobalSettings', context: this.#uuid, payload: settings });
  }

  /** Nothing is asked in Zrzur before the first key is there */
  #startLink() {
    if (this.#link || !this.#saved || !this.#keys.size) return;
    this.#link = new Link({
      token: this.#saved.token,
      refused: this.#saved.refused,
      log: this.#log,
      onKeep: (k) => this.#save(k),
      onChange: () => {
        if (this.#link?.status !== 'ready') this.#talking.clear();
        this.#drawAll();
      },
      ...this.#linkOptions,
    });
    this.#link.start();
  }

  // ---- presses ----

  async #down(context, wanted) {
    const key = this.#keys.get(context);
    if (!key || !this.#link) return;
    const alert = () => this.#send({ event: 'showAlert', context });
    if (this.#link.status !== 'ready') {
      this.#link.press();
      return alert();
    }
    const { action } = key;
    let to = ACTIONS[action].flag ? 'toggle' : undefined;
    if (key.multi && ACTIONS[action].flag && typeof wanted === 'number') {
      to = wanted === 1 ? 'on' : 'off'; // the state chosen in the multi action
    } else if (action === 'mute' && key.mode === 'talk') {
      if (key.multi) to = 'toggle';
      else {
        this.#talking.add(context);
        if (this.#talking.size > 1) return; // another key holds it open already
        const ok = await this.#link.do('mute', { to: 'off', hold: true });
        if (!ok) alert();
        return;
      }
    } else if (action === 'mute') to = key.mode;
    if (!(await this.#link.do(action, { to }))) alert();
  }

  async #release(context) {
    if (!this.#talking.delete(context) || this.#talking.size) return;
    if (await this.#link.do('mute', { to: 'on' })) return;
    // never leave a microphone open: Zrzur mutes when the connection ends
    this.#send({ event: 'showAlert', context });
    this.#link.renew();
  }

  // ---- what people see ----

  #drawAll() {
    for (const key of this.#keys.values()) this.#draw(key);
    this.#drawPanel();
  }

  #look({ action }) {
    const { flag, call } = ACTIONS[action];
    const { status = 'off', state = null } = this.#link ?? {};
    const note = { off: 'keyOff', idle: 'keyOff', asking: 'keyAsking', refused: 'keyRefused' }[status];
    if (note) return { image: `${action}-away`, title: this.#t(note), state: undefined };
    if (!state) return null; // it follows at once
    const on = Boolean(flag && state[flag]);
    const name = flag ? `${action}-${on ? 1 : 0}` : action;
    const quiet = call && !(state.signedIn && state.inCall);
    return { image: quiet ? `${name}-quiet` : name, plain: !quiet, title: '', state: flag ? Number(on) : undefined };
  }

  #draw(key) {
    if (key.multi) return; // Stream Deck draws those itself
    const { context, shown } = key;
    const look = this.#look(key);
    if (!look) return;
    const say = (event, payload) => this.#send({ event, context, payload });
    if (key.dial) {
      const title = look.title.replace('\n', ' ') || this.#t(key.action);
      if (shown.image === look.image && shown.title === title) return;
      Object.assign(shown, { image: look.image, title });
      return say('setFeedback', { icon: image(look.image), title });
    }
    if (look.state !== undefined && shown.state !== look.state) {
      shown.state = look.state;
      say('setState', { state: look.state });
    }
    // without an image Stream Deck shows the one of the state, or the person's own
    if (shown.image !== look.image) {
      const wasPlain = shown.plain;
      Object.assign(shown, { image: look.image, plain: look.plain });
      if (!(look.plain && wasPlain)) say('setImage', look.plain ? {} : { image: image(look.image) });
    }
    if (shown.title !== look.title) {
      shown.title = look.title;
      say('setTitle', look.title ? { title: look.title } : {});
    }
  }

  // ---- the settings panel ----

  #drawPanel() {
    if (!this.#panel) return;
    const status = this.#link?.status ?? 'off';
    this.#send({
      event: 'sendToPropertyInspector',
      context: this.#panel,
      payload: { status: status === 'idle' ? 'off' : status, language: this.#language, chosen: this.#saved?.language ?? '' },
    });
  }

  #fromPanel(context, payload) {
    if (payload?.ask === 'status') {
      this.#panel = context;
      this.#drawPanel();
    } else if (payload?.ask === 'connect') this.#link?.press();
    else if (typeof payload?.language === 'string' && this.#saved) {
      const language = TEXTS[payload.language] ? payload.language : null;
      this.#save({ language });
      this.#language = language ?? this.#deckLanguage;
      this.#drawAll();
    }
  }
}

const pickMode = (settings) => (MODES.includes(settings?.mode) ? settings.mode : 'toggle');

function pickLanguage(code = 'en') {
  if (code.startsWith('zh')) return 'zh-Hans';
  return TEXTS[code] ? code : 'en';
}
