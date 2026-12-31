// Makes the installable file:
//   node build.mjs [--tools <folder with node_modules>] [--out <folder>] [--icons]
// It checks the texts, validates with Elgato's own tool and packs.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const option = (name, otherwise) => {
  const at = process.argv.indexOf(name);
  return at < 0 ? otherwise : resolve(process.argv[at + 1]);
};
const tools = option('--tools', here);
const out = option('--out', join(here, 'dist'));
const plugin = join(here, 'com.zrzur.calls.sdPlugin');
const elgato = join(tools, 'node_modules/@elgato/cli/bin/streamdeck.mjs');
if (!existsSync(elgato)) {
  console.error(`No @elgato/cli in ${tools}. See README.md, "Build".`);
  process.exit(1);
}

function node(...args) {
  const { status } = spawnSync(process.execPath, args, { stdio: 'inherit', cwd: here });
  if (status !== 0) process.exit(status ?? 1);
}

if (process.argv.includes('--icons')) node(join(here, '../shared/icons.mjs'), tools);
node(join(here, '../shared/generate.mjs'), '--check');
mkdirSync(out, { recursive: true });
node(elgato, 'validate', plugin, '--no-update-check');
node(elgato, 'pack', plugin, '--output', out, '--force', '--no-update-check', '--no-file-list');
