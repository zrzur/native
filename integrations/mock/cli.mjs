// The fake Zrzur as a program, for tests in other languages and for trying a plugin by hand.
//   node cli.mjs [port,port,port]
// It prints one JSON object per line, and reads one per line from its input:
//   {"set":{"muted":true}}  {"answer":"no"}  {"fail":{"camera":"notInCall"}}  {"silent":["mute"]}
//   {"tokens":["…"]}  {"liar":true}  {"askMs":200}  {"drop":true}  {"stop":true}  {"start":true}  {"info":true}
import { createInterface } from 'node:readline';
import { MockZrzur, PORTS } from './zrzur.mjs';

const say = (o) => process.stdout.write(JSON.stringify(o) + '\n');
const ports = process.argv[2] ? process.argv[2].split(',').map(Number) : PORTS;
const mock = new MockZrzur({ ports, onEvent: say });

async function run(c) {
  if (c.set) mock.setState(c.set);
  if (c.answer) mock.answer = c.answer;
  if (c.fail) mock.fail = c.fail;
  if (c.silent) mock.silent = new Set(c.silent);
  if (c.tokens) mock.tokens = new Set(c.tokens);
  if ('liar' in c) mock.liar = c.liar;
  if (c.askMs) mock.askMs = c.askMs;
  if (c.drop) mock.drop();
  if (c.stop) await mock.stop();
  if (c.start) await mock.start();
  const { port, state, asked, connections, headers, refusedOrigins } = mock;
  say({ event: 'ok', port, state, asked, connections, refusedOrigins, headers: headers.map((h) => Object.keys(h)), tokens: [...mock.tokens] });
}

await mock.start();
say({ event: 'started', port: mock.port });
let queue = Promise.resolve();
createInterface({ input: process.stdin })
  .on('line', (line) => {
    if (line.trim()) queue = queue.then(() => run(JSON.parse(line))).catch((e) => say({ event: 'error', message: e.message }));
  })
  .on('close', () => process.exit(0));
