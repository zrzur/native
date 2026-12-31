// Writes the language files of both plugins from texts.mjs.
//   node shared/generate.mjs          write them
//   node shared/generate.mjs --check  fail if one is out of date
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { LANGUAGES, TEXTS, inLanguage } from './texts.mjs';

const PLUGIN = new URL('../streamdeck/com.zrzur.calls.sdPlugin/', import.meta.url);
const CONTROLLER = new URL('../streamcontroller/', import.meta.url);
const json = (o) => JSON.stringify(o, null, 2) + '\n';

function streamDeck(language) {
  const t = inLanguage(language);
  const states = {
    mute: [t.muteOff, t.mute],
    deafen: [t.deafenOff, t.deafen],
    camera: [t.cameraOff, t.cameraOn],
    share: [t.shareOff, t.share],
  };
  const out = { Name: 'Zrzur Calls', Description: t.description };
  for (const action of ['mute', 'deafen', 'camera', 'share', 'leave', 'show']) {
    out[`com.zrzur.calls.${action}`] = {
      Name: t[action],
      Tooltip: t[`${action}Tip`],
      ...(states[action] && { States: states[action].map((Name) => ({ Name })) }),
      Encoder: { TriggerDescription: { Push: t[action], Touch: t[action] } },
    };
  }
  return json(out);
}

/** StreamController: one table, ";" between the columns */
function table() {
  const columns = { en: 'en_US', ar: 'ar_SA', de: 'de_DE', fr: 'fr_FR', es: 'es_ES', ru: 'ru_RU', 'zh-Hans': 'zh_CN' };
  const cell = (s) => `"${s.replaceAll('\n', '\\n').replaceAll('"', '""')}"`;
  const lines = [['key', ...LANGUAGES.map((l) => columns[l])].join(';')];
  for (const [id, t] of Object.entries(TEXTS)) {
    if (id.startsWith('language')) continue;
    lines.push([id, ...LANGUAGES.map((l) => cell(t[l]))].join(';'));
  }
  return lines.join('\n') + '\n';
}

const files = new Map([
  // Stream Deck reads these five; it has no Arabic and no Russian
  ...Object.entries({ en: 'en', de: 'de', fr: 'fr', es: 'es', 'zh-Hans': 'zh_CN' }).map(([l, f]) => [new URL(`${f}.json`, PLUGIN), streamDeck(l)]),
  [
    new URL('ui/strings.js', PLUGIN),
    `// Written by integrations/shared/generate.mjs. Change integrations/shared/texts.mjs instead.\nglobalThis.ZRZUR_TEXTS = ${JSON.stringify(Object.fromEntries(LANGUAGES.map((l) => [l, inLanguage(l)])), null, 2)};\n`,
  ],
  [new URL('locales.csv', CONTROLLER), table()],
]);

let stale = 0;
for (const [url, text] of files) {
  if (existsSync(url) && readFileSync(url, 'utf8').replaceAll('\r\n', '\n') === text) continue;
  stale++;
  console.log(`${process.argv.includes('--check') ? 'out of date' : 'written'}: ${url.pathname.split('/').slice(-2).join('/')}`);
  if (!process.argv.includes('--check')) writeFileSync(url, text);
}
if (process.argv.includes('--check') && stale) process.exit(1);
