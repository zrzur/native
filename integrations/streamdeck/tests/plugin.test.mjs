import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { listen } from '../../mock/ws-server.mjs';
import { MockZrzur, PORTS as DOC_PORTS } from '../../mock/zrzur.mjs';
import { Plugin } from '../com.zrzur.calls.sdPlugin/bin/deck.mjs';
import { Link, PORTS, idOf, proof } from '../com.zrzur.calls.sdPlugin/bin/link.mjs';
import { FakeDeck } from './fake-deck.mjs';

// Never the real ports: a real Zrzur may be open on this computer.
let next = 20000 + (process.pid % 20000);
const freePorts = () => [next++, next++, next++];
const FAST = { pauses: [20, 40, 80], greetMs: 400, answerMs: 250 };

async function setup(t, { globals, app = true, mock: mockOptions = {}, before = () => {} } = {}) {
  const ports = freePorts();
  const zrzur = new MockZrzur({ ports, ...mockOptions });
  before(zrzur);
  if (app) await zrzur.start();
  const deck = await new FakeDeck(globals).start();
  const plugin = new Plugin(deck.args, { link: { ports, ...FAST }, onClose: () => {} });
  t.after(async () => {
    plugin.close();
    await zrzur.stop();
    await deck.stop();
  });
  await deck.until((d) => d.sent.some((m) => m.event === 'getGlobalSettings'));
  return { zrzur, deck, ports };
}
const ready = (deck, context) => deck.until((d) => d.last('setImage', context) !== undefined && d.sent.some((m) => m.payload?.message === 'Zrzur: ready') && d.last('setState', context), 3000, 'ready');
const KNOWN = { globals: { token: 'known' }, before: (z) => z.tokens.add('known') };

test('the ports are those of the protocol', () => {
  assert.deepEqual(PORTS, [48663, 48664, 48665]);
  assert.deepEqual(DOC_PORTS, PORTS);
});

test('registers first, then asks for its settings', async (t) => {
  const { deck } = await setup(t);
  assert.deepEqual(deck.sent[0], { event: 'registerPlugin', uuid: 'PLUGIN' });
});

test('nothing is asked in Zrzur before the first key is there', async (t) => {
  const { zrzur } = await setup(t);
  await sleep(100);
  assert.equal(zrzur.headers.length, 0);
});

test('pairing, yes: the token is kept and the key goes live', async (t) => {
  const { zrzur, deck } = await setup(t);
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  assert.deepEqual(zrzur.heard[0], { type: 'hello', version: 1, name: 'Stream Deck' });
  assert.deepEqual(deck.globals, { token: [...zrzur.tokens][0] });
  assert.deepEqual(deck.last('setTitle', 'k1') ?? {}, {});
});

test('pairing, no: it does not ask again until a key is pressed', async (t) => {
  const { zrzur, deck } = await setup(t, { before: (z) => (z.answer = 'no') });
  deck.appear('k1', 'mute');
  await deck.until((d) => d.last('setTitle', 'k1')?.title === 'Press to\nconnect');
  assert.deepEqual(deck.globals, { refused: true });
  await sleep(300); // longer than all pauses together
  assert.equal(zrzur.asked, 1);
  zrzur.answer = 'yes';
  deck.key('keyDown', 'k1', 'mute');
  await deck.until((d) => d.globals.token);
  assert.equal(zrzur.asked, 2);
  assert.equal(deck.globals.refused, undefined);
  assert.equal(zrzur.actions().length, 0, 'the press only connects');
});

test('a "no" is remembered after a restart, the Connect button asks again', async (t) => {
  const { zrzur, deck } = await setup(t, { globals: { refused: true } });
  deck.appear('k1', 'mute');
  await sleep(150);
  assert.equal(zrzur.headers.length, 0);
  deck.say({ event: 'propertyInspectorDidAppear', context: 'k1', action: 'com.zrzur.calls.mute' });
  await deck.until((d) => d.last('sendToPropertyInspector', 'k1')?.status === 'refused');
  deck.say({ event: 'sendToPlugin', context: 'k1', action: 'com.zrzur.calls.mute', payload: { ask: 'connect' } });
  await deck.until((d) => d.last('sendToPropertyInspector', 'k1')?.status === 'ready');
});

test('pairing, no answer: shows that it waits, then counts as a no', async (t) => {
  const { zrzur, deck } = await setup(t, { mock: { askMs: 200 }, before: (z) => (z.answer = 'nothing') });
  deck.appear('k1', 'mute');
  await deck.until((d) => d.last('setTitle', 'k1')?.title === 'Allow in\nZrzur');
  await deck.until((d) => d.last('setTitle', 'k1')?.title === 'Press to\nconnect');
  await sleep(200);
  assert.equal(zrzur.asked, 1);
});

test('a known token is not asked again', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  assert.deepEqual(zrzur.heard.slice(0, 2).map((m) => m.type), ['hello', 'proof']);
  // the token itself was never said
  assert.equal(JSON.stringify(zrzur.heard).includes('known'), false);
  assert.equal(zrzur.asked, 0);
});

test('a program that only holds the port gets nothing', async (t) => {
  const { zrzur, deck } = await setup(t, { globals: { token: 'known' }, before: (z) => { z.tokens.add('known'); z.liar = true; } });
  deck.appear('k1', 'mute');
  await zrzur.until((z) => z.heard.length > 0 && z.connections === 0);
  assert.deepEqual(zrzur.heard.map((m) => m.type), zrzur.heard.map(() => 'hello'));
  assert.equal(JSON.stringify(zrzur.heard).includes('known'), false);
  assert.deepEqual(deck.globals, { token: 'known' });
});

test('the proof is the one the app makes', () => {
  assert.equal(proof('known', 'zrzur', 48663, 'aa', 'bb'), '764b34a90b5ce3989a9ad205e52f5d2ac4291d28a2329b9a894ee9171d56f98a');
  assert.equal(idOf('known'), 'e56a01d2f06d4e31');
});

test('a dropped token is replaced by the new one', async (t) => {
  const { zrzur, deck } = await setup(t, { globals: { token: 'old' } });
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  assert.equal(zrzur.asked, 1);
  assert.deepEqual(deck.globals, { token: [...zrzur.tokens][0] });
});

test('a dropped token and a no: the old token is gone', async (t) => {
  const { deck } = await setup(t, { globals: { token: 'old' }, before: (z) => (z.answer = 'no') });
  deck.appear('k1', 'mute');
  await deck.until((d) => d.globals.refused);
  assert.deepEqual(deck.globals, { refused: true });
});

test('comes back after Zrzur closes, and looks away meanwhile', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  await zrzur.stop();
  await deck.until((d) => d.last('setTitle', 'k1')?.title === 'Zrzur:\nSettings');
  assert.match(deck.last('setImage', 'k1').image, /^data:image\/png;base64,/);
  await zrzur.start();
  await deck.until((d) => d.last('setTitle', 'k1') && !d.last('setTitle', 'k1').title);
  assert.deepEqual(deck.last('setImage', 'k1'), {});
  assert.equal(zrzur.asked, 0);
});

test('Zrzur starts later than Stream Deck', async (t) => {
  const { zrzur, deck } = await setup(t, { ...KNOWN, app: false });
  deck.appear('k1', 'mute');
  await deck.until((d) => d.last('setTitle', 'k1')?.title === 'Zrzur:\nSettings');
  await sleep(100);
  await zrzur.start();
  await zrzur.until((z) => z.connections === 1);
});

test('the pauses grow to 15 seconds', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const opened = [];
  class Closed {
    constructor(url) {
      opened.push(url);
      queueMicrotask(() => this.onclose?.());
    }
    close() {}
  }
  const link = new Link({ WebSocket: Closed });
  const settle = async () => {
    for (let i = 0; i < 30; i++) await Promise.resolve();
  };
  link.start();
  await settle();
  for (const [i, s] of [1, 2, 4, 8, 15, 15, 15].entries()) {
    assert.equal(opened.length, 3 * (i + 1), 'three ports each round');
    t.mock.timers.tick(s * 1000 - 1);
    await settle();
    assert.equal(opened.length, 3 * (i + 1), `not before ${s} s`);
    t.mock.timers.tick(1);
    await settle();
  }
  assert.deepEqual(opened.slice(0, 3), PORTS.map((p) => `ws://127.0.0.1:${p}/`));
  link.stop();
});

test('uses the next port when another program has the first', async (t) => {
  const ports = freePorts();
  // the first says nothing at all, the second talks about something else
  const silent = await listen(ports[0], () => true, () => {});
  const other = await listen(ports[1], () => true, (p) => p.send({ hello: 'world' }));
  const zrzur = await new MockZrzur({ ports }).start();
  const states = [];
  const link = new Link({ ports, ...FAST, onChange: () => states.push(link.status) });
  t.after(() => Promise.all([silent.close(), other.close(), zrzur.stop(), link.stop()]));
  assert.equal(zrzur.port, ports[2]);
  link.start();
  await zrzur.until((z) => z.connections === 1 && z.asked === 1);
});

test('a change reaches every key, over one connection', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute');
  deck.appear('k2', 'mute');
  deck.appear('k3', 'deafen');
  deck.appear('k4', 'share');
  await ready(deck, 'k4');
  zrzur.setState({ muted: true, deafened: true, sharing: true });
  await deck.until((d) => ['k1', 'k2', 'k3', 'k4'].every((k) => d.last('setState', k)?.state === 1));
  zrzur.setState({ muted: false, sharing: false });
  await deck.until((d) => ['k1', 'k2', 'k4'].every((k) => d.last('setState', k).state === 0));
  assert.equal(deck.last('setState', 'k3').state, 1);
  assert.equal(zrzur.headers.length, 1);
});

test('a key that appears later shows the state at once', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  zrzur.state.muted = true;
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  deck.appear('k2', 'mute');
  await deck.until((d) => d.last('setState', 'k2')?.state === 1);
});

test('each action says what the protocol wants', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  const all = ['mute', 'deafen', 'camera', 'share', 'show', 'leave'];
  for (const a of all) deck.appear(a, a);
  await ready(deck, 'mute');
  for (const a of all) deck.key('keyDown', a, a);
  await zrzur.until((z) => z.actions().length === 6);
  assert.deepEqual(zrzur.actions(), [
    { action: 'mute', to: 'toggle' },
    { action: 'deafen', to: 'toggle' },
    { action: 'camera', to: 'toggle' },
    { action: 'share', to: 'toggle' },
    { action: 'show' },
    { action: 'leave' },
  ]);
  await sleep(50);
  assert.equal(deck.count('showAlert'), 0);
});

test('the key follows the app, not the press', async (t) => {
  const { deck } = await setup(t, KNOWN);
  deck.appear('k1', 'share');
  await ready(deck, 'k1');
  deck.key('keyDown', 'k1', 'share'); // Zrzur asks what to share, nothing is shared yet
  await sleep(100);
  assert.equal(deck.last('setState', 'k1').state, 0);
});

test('only mute, only unmute', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute', { settings: { mode: 'on' } });
  deck.appear('k2', 'mute');
  await ready(deck, 'k2');
  deck.key('didReceiveSettings', 'k2', 'mute', { settings: { mode: 'off' } });
  deck.key('keyDown', 'k1', 'mute');
  deck.key('keyUp', 'k1', 'mute');
  deck.key('keyDown', 'k2', 'mute');
  await zrzur.until((z) => z.actions().length === 2);
  assert.deepEqual(zrzur.actions().map((a) => a.to), ['on', 'off']);
});

test('a multi action uses the state chosen there', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('m1', 'mute', { isInMultiAction: true });
  await zrzur.until((z) => z.connections === 1);
  await sleep(50);
  deck.key('keyDown', 'm1', 'mute', { isInMultiAction: true, userDesiredState: 1 });
  deck.key('keyDown', 'm1', 'mute', { isInMultiAction: true, userDesiredState: 0 });
  await zrzur.until((z) => z.actions().length === 2);
  assert.deepEqual(zrzur.actions().map((a) => a.to), ['on', 'off']);
  assert.equal(deck.count('setImage', 'm1'), 0);
});

const TALK = { settings: { mode: 'talk' } };
const DOWN = { action: 'mute', to: 'off', hold: true };
const UP = { action: 'mute', to: 'on' };

test('push to talk: down opens with hold, up mutes', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  zrzur.state.muted = true;
  deck.appear('k1', 'mute', TALK);
  await ready(deck, 'k1');
  deck.key('keyDown', 'k1', 'mute', TALK);
  await deck.until((d) => d.last('setState', 'k1').state === 0);
  deck.key('keyUp', 'k1', 'mute', TALK);
  await deck.until((d) => d.last('setState', 'k1').state === 1);
  assert.deepEqual(zrzur.actions(), [DOWN, UP]);
});

test('push to talk on a dial', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  const dial = { ...TALK, controller: 'Encoder' };
  deck.appear('d1', 'mute', dial);
  await deck.until((d) => d.last('setFeedback', 'd1')?.title === 'Mute');
  deck.key('dialDown', 'd1', 'mute', dial);
  deck.key('dialUp', 'd1', 'mute', dial);
  deck.key('touchTap', 'd1', 'mute', dial); // has no "up": must not open the microphone
  await zrzur.until((z) => z.actions().length === 2);
  await sleep(50);
  assert.deepEqual(zrzur.actions(), [DOWN, UP]);
});

test('push to talk ends when the page changes under the finger', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute', TALK);
  await ready(deck, 'k1');
  deck.key('keyDown', 'k1', 'mute', TALK);
  deck.key('willDisappear', 'k1', 'mute', TALK);
  await zrzur.until((z) => z.actions().length === 2);
  assert.deepEqual(zrzur.actions(), [DOWN, UP]);
});

test('two push to talk keys: muted when the last one is up', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute', TALK);
  deck.appear('k2', 'mute', TALK);
  await ready(deck, 'k2');
  for (const [e, k] of [['keyDown', 'k1'], ['keyDown', 'k2'], ['keyUp', 'k1']]) deck.key(e, k, 'mute', TALK);
  await zrzur.until((z) => z.actions().length === 1);
  await sleep(50);
  assert.deepEqual(zrzur.actions(), [DOWN]);
  deck.key('keyUp', 'k2', 'mute', TALK);
  await zrzur.until((z) => z.actions().length === 2);
});

test('the connection ends while the key is held: Zrzur mutes, the late up does nothing', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute', TALK);
  await ready(deck, 'k1');
  deck.key('keyDown', 'k1', 'mute', TALK);
  await zrzur.until((z) => z.actions().length === 1);
  zrzur.drop();
  await zrzur.until((z) => z.state.muted);
  await zrzur.until((z) => z.connections === 1);
  deck.key('keyUp', 'k1', 'mute', TALK);
  await sleep(80);
  assert.deepEqual(zrzur.actions(), [DOWN]);
});

test('an unanswered "up" ends the connection, so that Zrzur mutes', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'mute', TALK);
  await ready(deck, 'k1');
  deck.key('keyDown', 'k1', 'mute', TALK);
  await zrzur.until((z) => z.actions().length === 1);
  zrzur.silent.add('mute');
  deck.key('keyUp', 'k1', 'mute', TALK);
  await zrzur.until((z) => z.state.muted);
  await zrzur.until((z) => z.headers.length === 2 && z.connections === 1); // and it is back
});

test('a failed action shows the alert', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  zrzur.state.inCall = false;
  deck.appear('k1', 'camera');
  await ready(deck, 'k1');
  assert.ok(deck.last('setImage', 'k1').image, 'dimmed outside a call');
  deck.key('keyDown', 'k1', 'camera');
  await deck.until((d) => d.count('showAlert', 'k1') === 1);
  assert.equal(deck.last('setState', 'k1').state, 0);
});

test('no answer, no connection and too many presses show the alert', async (t) => {
  const { zrzur, deck } = await setup(t, KNOWN);
  deck.appear('k1', 'deafen');
  await ready(deck, 'k1');
  for (let i = 0; i < 11; i++) deck.key('keyDown', 'k1', 'deafen');
  await deck.until((d) => d.count('showAlert', 'k1') === 1, 3000, 'tooFast');
  zrzur.silent.add('deafen');
  deck.key('keyDown', 'k1', 'deafen');
  await deck.until((d) => d.count('showAlert', 'k1') === 2, 3000, 'no answer');
  await zrzur.stop();
  await deck.until((d) => d.last('setTitle', 'k1')?.title);
  deck.key('keyDown', 'k1', 'deafen');
  await deck.until((d) => d.count('showAlert', 'k1') === 3, 3000, 'no connection');
});

test('no Origin header, only this computer', async (t) => {
  const { zrzur, deck } = await setup(t);
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  assert.equal('origin' in zrzur.headers[0], false);
  assert.equal(zrzur.refusedOrigins, 0);
  assert.match(zrzur.headers[0].host, /^127\.0\.0\.1:/);
});

test('the token goes to the global settings and nowhere else', async (t) => {
  const { zrzur, deck } = await setup(t);
  const said = [];
  for (const f of ['log', 'info', 'warn', 'error', 'debug']) t.mock.method(console, f, (...a) => said.push(a.join(' ')));
  deck.appear('k1', 'mute');
  await ready(deck, 'k1');
  deck.say({ event: 'propertyInspectorDidAppear', context: 'k1', action: 'com.zrzur.calls.mute' });
  zrzur.drop();
  await zrzur.until((z) => z.headers.length === 2 && z.connections === 1);
  const [token] = zrzur.tokens;
  const elsewhere = JSON.stringify(deck.sent.filter((m) => m.event !== 'setGlobalSettings')) + said.join();
  assert.ok(deck.count('logMessage') > 2);
  assert.equal(elsewhere.includes(token), false);
});

test('the language can differ from Stream Deck', async (t) => {
  const { deck } = await setup(t, { app: false });
  deck.appear('k1', 'mute');
  await deck.until((d) => d.last('setTitle', 'k1')?.title === 'Zrzur:\nSettings');
  deck.say({ event: 'sendToPlugin', context: 'k1', action: 'com.zrzur.calls.mute', payload: { language: 'ar' } });
  await deck.until((d) => d.last('setTitle', 'k1').title === 'Zrzur:\nالإعدادات');
  assert.deepEqual(deck.globals, { language: 'ar' });
});

test('every language has every text', () => {
  const texts = globalThis.ZRZUR_TEXTS;
  assert.deepEqual(Object.keys(texts), ['en', 'ar', 'de', 'fr', 'es', 'ru', 'zh-Hans']);
  for (const [l, t] of Object.entries(texts)) {
    for (const id of Object.keys(texts.en)) assert.ok(t[id], `${l}: ${id}`);
    assert.ok(!t.where.includes('خادم'));
  }
  const manifest = JSON.parse(readFileSync(new URL('../com.zrzur.calls.sdPlugin/manifest.json', import.meta.url)));
  for (const f of ['en', 'de', 'fr', 'es', 'zh_CN']) {
    const names = JSON.parse(readFileSync(new URL(`../com.zrzur.calls.sdPlugin/${f}.json`, import.meta.url)));
    for (const a of manifest.Actions) assert.equal(names[a.UUID].States?.length ?? 1, a.States.length);
  }
});

test('the real program starts, registers and ends with Stream Deck', async (t) => {
  const deck = await new FakeDeck().start();
  const file = fileURLToPath(new URL('../com.zrzur.calls.sdPlugin/bin/plugin.mjs', import.meta.url));
  const { port, uuid, register, info } = deck.args;
  // no key appears, so it never looks for a Zrzur on this computer
  const child = spawn(process.execPath, [file, '-port', port, '-pluginUUID', uuid, '-registerEvent', register, '-info', JSON.stringify(info)]);
  t.after(() => child.kill());
  let output = '';
  child.stdout.on('data', (d) => (output += d));
  child.stderr.on('data', (d) => (output += d));
  await deck.until((d) => d.sent.length === 2, 10000);
  const ended = new Promise((r) => child.on('exit', r));
  await deck.stop();
  assert.equal(await ended, 0);
  assert.equal(output, '');
});
