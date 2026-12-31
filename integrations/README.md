# Controllers

Plugins that control a Zrzur call from a device. They speak the protocol in
[`docs/CALL-CONTROL.md`](../docs/CALL-CONTROL.md) with the Zrzur desktop app on the same computer.

| Folder | What it is |
| --- | --- |
| `streamdeck/` | Plugin for Elgato's Stream Deck software, Windows and macOS |
| `streamcontroller/` | Plugin for StreamController, Linux |
| `mock/` | A fake Zrzur for the tests. `node mock/cli.mjs` runs it by hand |
| `shared/` | The texts in seven languages and the script that draws the icons, for both plugins |

After a change in `shared/texts.mjs` run `node shared/generate.mjs`. The language files are written by it.
