# Zrzur Calls for StreamController

Mute, deafen, camera, share screen, leave the call and show Zrzur, from a Stream Deck on Linux with
[StreamController](https://github.com/StreamController/StreamController).
The keys follow the app: mute in Zrzur and the key turns red too.

Needs StreamController 1.5.0 (beta 16 or later) and the Zrzur desktop app.

## Install by hand

1. Copy this folder into StreamController's plugin folder under the name `com_zrzur_Calls`. For the Flatpak:

   ```sh
   cp -r streamcontroller ~/.var/app/com.core447.StreamController/data/plugins/com_zrzur_Calls
   ```

2. Restart StreamController.
3. In Zrzur, switch it on in Settings, Keyboard shortcuts, Stream Deck and other controllers.
4. Add an action from "Zrzur Calls" to a key. Zrzur asks once whether to allow it.

A dimmed key is not connected. Its text says why, and the settings of the key say what to do.

## Settings

**When pressed** (Mute only): mute or unmute, push to talk, only mute, only unmute.
Push to talk opens the microphone while the key is down. A touch on the touch strip does not, because it has no release.

The language is the one of the system: English, Arabic, German, French, Spanish, Russian or Simplified Chinese.

## Tests

```sh
pip install websocket-client==1.9.0
python -m unittest discover -s tests
```

They need Node.js for the fake Zrzur in `../mock`. GTK and StreamController are replaced by `tests/stubs.py`.

## Privacy

The plugin talks to `127.0.0.1` only. The token from Zrzur is kept in the plugin's own settings file and is never logged.

Licence: AGPL-3.0. It uses `websocket-client` 1.9.0 (Apache-2.0), which StreamController also uses.
