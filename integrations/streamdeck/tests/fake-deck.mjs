// The Stream Deck software's side of its plugin WebSocket, as docs.elgato.com describes it.
import { listen } from '../../mock/ws-server.mjs';

export class FakeDeck {
  /** Everything the plugin sent */
  sent = [];
  globals = {};
  #server;
  #peer = null;
  #waiting = [];

  constructor(globals = {}) {
    this.globals = globals;
  }

  async start() {
    this.#server = await listen(0, () => true, (peer) => {
      this.#peer = peer;
      peer.onText = (text) => this.#hear(JSON.parse(text));
    });
    this.args = {
      port: this.#server.port,
      uuid: 'PLUGIN',
      register: 'registerPlugin',
      info: { application: { language: 'en', platform: 'windows', version: '7.6' } },
    };
    return this;
  }

  stop() {
    return this.#server.close();
  }

  #hear(m) {
    this.sent.push(m);
    if (m.event === 'getGlobalSettings') this.say({ event: 'didReceiveGlobalSettings', payload: { settings: this.globals } });
    if (m.event === 'setGlobalSettings') this.globals = m.payload;
    this.#waiting = this.#waiting.filter((w) => !(w.test(this) && (w.resolve(), true)));
  }

  say(m) {
    this.#peer.send(m);
  }

  key(event, context, action, { settings = {}, controller = 'Keypad', ...rest } = {}) {
    const payload = { controller, settings, isInMultiAction: false, coordinates: { column: 0, row: 0 }, resources: {}, ...rest };
    this.say({ event, context, action: `com.zrzur.calls.${action}`, device: 'D', payload });
  }

  appear(context, action, more) {
    this.key('willAppear', context, action, more);
  }

  /** The last value the plugin set, for example ('setTitle', 'k1') */
  last(event, context) {
    return this.sent.filter((m) => m.event === event && m.context === context).at(-1)?.payload;
  }

  count(event, context) {
    return this.sent.filter((m) => m.event === event && (!context || m.context === context)).length;
  }

  until(test, ms = 3000, what = String(test)) {
    if (test(this)) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const w = { test, resolve: () => (clearTimeout(t), resolve()) };
      const t = setTimeout(() => reject(new Error(`deck: waited too long for ${what}`)), ms);
      this.#waiting.push(w);
    });
  }
}
