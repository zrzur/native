// A fake of Zrzur's side of docs/CALL-CONTROL.md, for tests. No real call, no real person.
import { createHash, createHmac, randomBytes } from 'node:crypto';
import { listen } from './ws-server.mjs';

const sha256 = (text) => createHash('sha256').update(text).digest('hex');
export const idOf = (token) => sha256(sha256(token)).slice(0, 16);
export const proof = (token, who, port, theirs, ours) =>
  createHmac('sha256', sha256(token)).update(`${who}:${port}:${theirs}:${ours}`).digest('hex');

export const PORTS = [48663, 48664, 48665];
const ACTIONS = new Set(['mute', 'deafen', 'camera', 'share', 'leave', 'show']);

export class MockZrzur {
  /** What the person answers: 'yes', 'no', or 'nothing' (then it times out) */
  answer = 'yes';
  /** Actions that fail, with the reason: { camera: 'notInCall' } */
  fail = {};
  /** Actions that get no answer at all */
  silent = new Set();
  tokens = new Set();
  liar = false;
  state = { signedIn: true, inCall: true, muted: false, deafened: false, camera: false, sharing: false };
  /** Everything heard, in order */
  heard = [];
  /** The headers of each connection, refused ones too */
  headers = [];
  asked = 0;
  refusedOrigins = 0;
  port = 0;
  #server = null;
  #peers = new Set();
  #waiting = [];

  constructor({ ports = PORTS, askMs = 120_000, helloMs = 10_000, onEvent = () => {} } = {}) {
    Object.assign(this, { ports, askMs, helloMs, onEvent });
  }

  async start() {
    for (const port of this.ports) {
      try {
        this.#server = await listen(port, (h) => this.#accept(h), (p) => this.#serve(p));
        this.port = this.#server.port;
        return this;
      } catch (e) {
        if (e.code !== 'EADDRINUSE') throw e;
      }
    }
    throw new Error('all ports are taken');
  }

  /** The app closes */
  async stop() {
    const server = this.#server;
    this.#server = null;
    this.port = 0;
    await server?.close();
  }

  /** Ends the connections, the app stays open */
  drop() {
    for (const p of this.#peers) p.cut();
  }

  get connections() {
    return this.#peers.size;
  }

  setState(change) {
    Object.assign(this.state, change);
    for (const p of this.#peers) if (p.allowed) this.#sendState(p);
  }

  actions() {
    return this.heard.filter((m) => m.type === 'do').map(({ type, ...rest }) => rest);
  }

  /** Resolves when `test(this)` is true */
  until(test, ms = 3000, what = String(test)) {
    if (test(this)) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const w = { test, resolve: () => (clearTimeout(t), resolve()) };
      const t = setTimeout(() => {
        this.#waiting = this.#waiting.filter((x) => x !== w);
        reject(new Error(`mock: waited too long for ${what}`));
      }, ms);
      this.#waiting.push(w);
    });
  }

  #changed(event) {
    this.onEvent(event);
    this.#waiting = this.#waiting.filter((w) => !(w.test(this) && (w.resolve(), true)));
  }

  #accept(headers) {
    this.headers.push(headers);
    if ('origin' in headers) {
      this.refusedOrigins++;
      return false;
    }
    return this.#peers.size < 4;
  }

  #serve(peer) {
    this.#peers.add(peer);
    peer.times = [];
    peer.timer = setTimeout(() => peer.close(), this.helloMs);
    peer.onText = (text) => this.#text(peer, text);
    peer.onClose = () => {
      clearTimeout(peer.timer);
      this.#peers.delete(peer);
      if (peer.held) this.setState({ muted: true });
      this.#changed({ event: 'closed' });
    };
    this.#changed({ event: 'open' });
  }

  #sendState(peer) {
    peer.send({ type: 'state', ...this.state });
  }

  #allow(peer, message) {
    clearTimeout(peer.timer);
    peer.allowed = true;
    peer.send(message);
    this.#sendState(peer);
  }

  #text(peer, text) {
    let m;
    try {
      if (Buffer.byteLength(text) > 4096) throw new Error('too long');
      m = JSON.parse(text);
    } catch {
      return peer.close();
    }
    this.heard.push(m);
    if (m.type === 'hello' && !peer.greeted) this.#hello(peer, m);
    else if (m.type === 'proof' && peer.owes) {
      if (m.proof === peer.owes) this.#allow(peer, { type: 'ready', version: 1 });
      else peer.close();
      peer.owes = null;
    } else if (m.type === 'do' && peer.allowed) this.#do(peer, m);
    else peer.close();
    this.#changed({ event: 'heard', message: m });
  }

  #hello(peer, m) {
    peer.greeted = true;
    clearTimeout(peer.timer);
    if (m.version !== 1 || typeof m.name !== 'string' || m.name.length > 40) return peer.close();
    const token = [...this.tokens].find((t) => idOf(t) === m.id);
    if (token) {
      const ours = randomBytes(32).toString('hex');
      peer.owes = proof(token, 'controller', this.port, m.nonce, ours);
      // `liar`: a program that only holds the port
      const mine = this.liar ? sha256('guess') : proof(token, 'zrzur', this.port, m.nonce, ours);
      return peer.send({ type: 'prove', nonce: ours, proof: mine });
    }
    this.asked++;
    peer.send({ type: 'ask' });
    const refuse = () => {
      peer.send({ type: 'refused' });
      peer.close();
    };
    if (this.answer === 'no') refuse();
    else if (this.answer === 'yes') {
      const token = randomBytes(32).toString('hex');
      this.tokens.add(token);
      this.#allow(peer, { type: 'allowed', token });
    } else peer.timer = setTimeout(refuse, this.askMs);
  }

  #do(peer, { action, to = 'toggle', hold = false }) {
    const failed = (why) => peer.send({ type: 'failed', action, why });
    if (this.silent.has(action)) return;
    const now = Date.now();
    peer.times = peer.times.filter((t) => now - t < 1000);
    const muting = action === 'mute' && to === 'on';
    if (!muting && peer.times.length >= 10) return failed('tooFast');
    peer.times.push(now);
    if (!ACTIONS.has(action) || !['on', 'off', 'toggle'].includes(to)) return failed('unknown');
    if (this.fail[action]) return failed(this.fail[action]);
    const s = this.state;
    if (action !== 'show' && !s.signedIn) return failed('notSignedIn');
    if (['camera', 'share', 'leave'].includes(action) && !s.inCall) return failed('notInCall');
    peer.send({ type: 'done', action });
    const want = (is) => (to === 'toggle' ? !is : to === 'on');
    if (action === 'mute') {
      peer.held = hold && to === 'off';
      this.setState({ muted: want(s.muted) });
    } else if (action === 'deafen') {
      const deafened = want(s.deafened);
      this.setState({ deafened, muted: deafened || s.muted });
    } else if (action === 'camera') this.setState({ camera: want(s.camera) });
    else if (action === 'share') {
      // on: the person still has to choose what to share, so nothing changes yet
      if (s.sharing && !want(true)) this.setState({ sharing: false });
    } else if (action === 'leave') this.setState({ inCall: false, camera: false, sharing: false });
  }
}
