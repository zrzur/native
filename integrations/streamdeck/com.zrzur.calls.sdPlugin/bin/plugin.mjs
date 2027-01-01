// Stream Deck starts this file with -port, -pluginUUID, -registerEvent and -info.
import { Plugin, parseArgs } from './deck.mjs';

new Plugin(parseArgs(process.argv.slice(2)));
