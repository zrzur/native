// The one connection to Zrzur, shared by all keys. It speaks docs/CALL-CONTROL.md.
// It knows nothing about Stream Deck.

import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';

export const PORTS = [48663, 48664, 48665];

const sha256 = (text) => createHash('sha256').update(text).digest('hex');
/** Which permission this is, without the token */
export const idOf = (token) => sha256(sha256(token)).slice(0, 16);
/** `who` proves to the other side, on this port, that it knows the token */
export const proof = (token, who, port, mine, theirs) =>
  createHmac('sha256', sha256(token)).update(`${who}:${port}:${mine}:${theirs}`).digest('hex');
const same = (a, b) => typeof a === 'string' && a.length === b.length && timingSafeEqual(Buffer.from(a), Buffer.from(b));

const DEFAULTS = {
  name: 'Stream Deck',
  ports: PORTS,
  /** Pauses between rounds: 1, 2, 4, 8, then 15 seconds */
  pauses: [1000, 2000, 4000, 8000, 15000],
  /** To open the connection and hear something Zrzur would say */
  greetMs: 4000,
  /** For the answer to an action */
  answerMs: 3000,
  WebSocket: globalThis.WebSocket,
  log: () => {},
  /** The status or the state is new */
  onChange: () => {},
  /** The token or the refusal is new: keep both */
  onKeep: () => {},
};

const FLAGS = ['signedIn', 'inCall', 'muted', 'deafened', 'camera', 'sharing'];

export class Link {
  /** 'idle' (not started), 'off', 'asking', 'ready' or 'refused' */
  status = 'idle';
  /** The last `state` of the app, null while not connected */
  state = null;

  #o;
  #token;
  #socket = null;
  #timer = null;
  #tries = 0;
  /** A new round makes the sockets of the old one meaningless */
  #round = 0;
  #pending = [];

  constructor({ token = null, refused = false, ...options } = {}) {
    this.#o = { ...DEFAULTS, ...options };
    this.#token = token;
    if (refused) this.status = 'refused';
  }

  /** Connects and stays connected. After a "no" it waits for `press()`. */
  start() {
    if (this.status !== 'idle') return;
    this.#set('off');
    this.#connect();
  }

  /** A person wants the connection now: a key or the Connect button. */
  press() {
    if (this.status === 'ready' || this.status === 'asking') return;
    if (this.status === 'refused') this.#keep(null, false);
    else if (this.status === 'off' && !this.#timer) return; // it is trying already
    this.#tries = 0;
    this.#set('off');
    this.#connect();
  }

  stop() {
    this.#round++;
    clearTimeout(this.#timer);
    this.#timer = null;
    this.#failPending();
    this.#socket?.close();
    this.#socket = null;
    this.state = null;
    this.status = 'idle';
  }

  /** Ends the connection and makes a new one. Zrzur mutes if a push to talk key was held. */
  renew() {
    if (this.status !== 'ready') return;
    this.#round++;
    this.#socket?.close();
    this.#lost();
  }

  /** Sends one action. Resolves to true for `done`, false for everything else. */
  do(action, { to, hold } = {}) {
    if (this.status !== 'ready' || this.#socket?.readyState !== 1) return Promise.resolve(false);
    return new Promise((resolve) => {
      const wait = { action, resolve };
      wait.timer = setTimeout(() => this.#answer(wait, false), this.#o.answerMs);
      this.#pending.push(wait);
      this.#socket.send(JSON.stringify({ type: 'do', action, to, hold }));
    });
  }

  #set(status) {
    if (this.status === status) return;
    this.status = status;
    this.#o.log(`Zrzur: ${status}`);
    this.#o.onChange();
  }

  #keep(token, refused) {
    this.#token = token;
    this.#o.onKeep({ token, refused });
  }

  #answer(wait, ok) {
    const at = this.#pending.indexOf(wait);
    if (at < 0) return;
    this.#pending.splice(at, 1);
    clearTimeout(wait.timer);
    wait.resolve(ok);
  }

  #failPending() {
    for (const wait of [...this.#pending]) this.#answer(wait, false);
  }

  async #connect() {
    const round = ++this.#round;
    clearTimeout(this.#timer);
    this.#timer = null;
    for (const port of this.#o.ports) {
      if (await this.#greet(port, round)) return;
      if (round !== this.#round) return;
    }
    this.#later();
  }

  #later() {
    const { pauses } = this.#o;
    const pause = pauses[Math.min(this.#tries++, pauses.length - 1)];
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => this.#connect(), pause);
  }

  /** Resolves to true once Zrzur answers on this port, to false if it is not there. */
  #greet(port, round) {
    return new Promise((resolve) => {
      const socket = new this.#o.WebSocket(`ws://127.0.0.1:${port}/`);
      let known = false;
      // what answers here has shown that it is the app this token is for
      let proven = false;
      const token = this.#token;
      const nonce = randomBytes(32).toString('hex');
      const giveUp = () => {
        clearTimeout(timer);
        socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
        // a socket that is still opening may only be closed quietly
        socket.onerror = () => {};
        try {
          socket.close();
        } catch {}
        resolve(false);
      };
      const timer = setTimeout(giveUp, this.#o.greetMs);
      socket.onopen = () => {
        if (round !== this.#round) return giveUp();
        const hello = { type: 'hello', version: 1, name: this.#o.name };
        // the token itself never leaves: another program may hold this port
        if (token) Object.assign(hello, { id: idOf(token), nonce });
        socket.send(JSON.stringify(hello));
      };
      socket.onmessage = (e) => {
        if (round !== this.#round) return known ? socket.close() : giveUp();
        const m = parse(e.data);
        if (!known) {
          if (m?.type === 'prove' && token && !proven) {
            const theirs = String(m.nonce);
            if (!same(m.proof, proof(token, 'zrzur', port, nonce, theirs))) return giveUp();
            proven = true;
            socket.send(JSON.stringify({ type: 'proof', proof: proof(token, 'controller', port, nonce, theirs) }));
            return;
          }
          if (m?.type === 'ready' ? !proven : !['ask', 'refused'].includes(m?.type)) return giveUp();
          known = true;
          clearTimeout(timer);
          this.#socket = socket;
          resolve(true);
        }
        if (m) this.#hear(m);
      };
      socket.onerror = () => {};
      socket.onclose = () => {
        if (!known) return giveUp();
        if (round === this.#round) this.#lost();
      };
    });
  }

  /** The connection ended by itself */
  #lost() {
    this.#socket = null;
    this.state = null;
    this.#failPending();
    if (this.status === 'refused') return;
    this.#set('off');
    this.#later();
  }

  #hear(m) {
    switch (m.type) {
      case 'ready':
        this.#allowed();
        break;
      case 'ask':
        this.#set('asking');
        break;
      case 'allowed':
        if (typeof m.token === 'string' && m.token) this.#keep(m.token, false);
        this.#allowed();
        break;
      case 'refused':
        this.#keep(null, true);
        this.state = null;
        this.#set('refused');
        this.#socket?.close();
        break;
      case 'state':
        if (this.status !== 'ready') break;
        this.state = Object.fromEntries(FLAGS.map((f) => [f, m[f] === true]));
        this.#o.onChange();
        break;
      case 'done':
      case 'failed': {
        const wait = this.#pending.find((w) => w.action === m.action);
        if (wait) this.#answer(wait, m.type === 'done');
        break;
      }
    }
  }

  #allowed() {
    this.#tries = 0;
    this.#set('ready');
  }
}

function parse(text) {
  try {
    const m = JSON.parse(text);
    return m && typeof m === 'object' ? m : null;
  } catch {
    return null;
  }
}
