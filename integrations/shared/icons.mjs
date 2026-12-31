// Draws the pictures of both plugins from Zrzur's own call icons and mark.
//   node shared/icons.mjs <folder that holds node_modules with @napi-rs/canvas>
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

const { createCanvas, loadImage } = createRequire(join(resolve(process.argv[2] ?? '.'), 'x.js'))('@napi-rs/canvas');

const ROOT = new URL('../../', import.meta.url);
const DECK = new URL('../streamdeck/com.zrzur.calls.sdPlugin/imgs/', import.meta.url);
const CONTROLLER = new URL('../streamcontroller/', import.meta.url);

const WHITE = '#FFFFFF';
const RED = '#D93A40'; // danger_strong: the hang up button of the app
const GREY = '#8A8FA3'; // reads on light and on dark
const PINK = '#E0195F'; // the brand

const glyph = (name) => readFileSync(new URL(`apps/desktop/assets/hugeicons/${name}.svg`, ROOT), 'utf8');
const MARK = readFileSync(new URL('apps/desktop/assets/frame/mark-white.svg', ROOT), 'utf8')
  .replace(/<title>.*?<\/title>/, '')
  .replace('viewBox="0 0 256 256"', 'viewBox="9 13 238 238"')
  .replaceAll('#FFFFFF', 'currentColor');

const PICTURES = {
  'mute-0': ['call-mic', WHITE],
  'mute-1': ['call-mic-off', RED],
  'deafen-0': ['call-headphones', WHITE],
  'deafen-1': ['call-headphones-off', RED],
  'camera-0': ['call-camera-off', WHITE],
  'camera-1': ['call-camera', WHITE],
  'share-0': ['call-share', WHITE],
  'share-1': ['call-share', RED],
  leave: ['call-end', RED],
  show: [null, PINK],
};
const svg = (name, colour) => (name ? glyph(name) : MARK).replaceAll('currentColor', colour);

/** A square picture with the glyph in it. `size` is the glyph's part of the width, `y` its middle. */
async function draw(source, px, { size = 0.6, y = 0.5, alpha = 1 } = {}) {
  const g = Math.round(px * size);
  const image = await loadImage(Buffer.from(source.replace('<svg ', `<svg width="${g}" height="${g}" `)));
  const canvas = createCanvas(px, px);
  const c = canvas.getContext('2d');
  c.globalAlpha = alpha;
  c.drawImage(image, Math.round((px - g) / 2), Math.round(px * y - g / 2), g, g);
  return canvas.toBuffer('image/png');
}

function save(folder, name, data) {
  const url = new URL(name, folder);
  mkdirSync(new URL('.', url), { recursive: true });
  writeFileSync(url, data);
}

async function both(folder, name, px, source, look) {
  save(folder, `${name}.png`, await draw(source, px, look));
  save(folder, `${name}@2x.png`, await draw(source, px * 2, look));
}

const QUIET = { alpha: 0.4 };
const AWAY = { alpha: 0.35, size: 0.46, y: 0.32 }; // leaves room for two lines of text

for (const [name, [icon, colour]] of Object.entries(PICTURES)) {
  const picture = svg(icon, colour);
  const look = icon ? {} : { size: 0.72 }; // the mark is wide and low
  await both(DECK, `keys/${name}`, 72, picture, look);
  save(CONTROLLER, `assets/${name}.png`, await draw(picture, 144, look));
  if (/^(camera|share|leave)/.test(name)) {
    await both(DECK, `keys/${name}-quiet`, 72, picture, QUIET);
    save(CONTROLLER, `assets/${name}-quiet.png`, await draw(picture, 144, QUIET));
  }
}
for (const [action, icon] of Object.entries({ mute: 'call-mic', deafen: 'call-headphones', camera: 'call-camera', share: 'call-share', leave: 'call-end', show: null })) {
  const picture = svg(icon, WHITE);
  await both(DECK, `keys/${action}-away`, 72, picture, AWAY);
  save(CONTROLLER, `assets/${action}-away.png`, await draw(picture, 144, AWAY));
  // StreamController's list is light or dark, as the person's theme is
  save(CONTROLLER, `assets/${action}-list.png`, await draw(svg(icon, GREY), 64, { size: 0.9 }));
  // Stream Deck's list. The share icon needs a mask, which not every SVG reader knows, so it is a PNG.
  if (icon === 'call-share') await both(DECK, `actions/${action}`, 20, picture, { size: 0.9 });
  else save(DECK, `actions/${action}.svg`, picture.replace('<svg ', '<svg width="20" height="20" ').trim() + '\n');
}
save(DECK, 'category.svg', MARK.replaceAll('currentColor', WHITE).replace('<svg ', '<svg width="28" height="28" ').trim() + '\n');
await both(DECK, 'plugin', 256, svg(null, PINK), { size: 0.86 });
save(CONTROLLER, 'store/thumbnail.png', await draw(svg(null, PINK), 512, { size: 0.86 }));
console.log('pictures drawn');
