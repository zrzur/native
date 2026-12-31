# Controlling a call from outside the app

A Stream Deck, StreamController or a program of your own can mute, deafen, switch the camera, start or stop a share and leave the call.

It is off until you switch it on in **Settings, Keyboard shortcuts, Stream Deck and other controllers**. A new controller has to be allowed once in the app.

## Connection

A WebSocket on this computer only: `ws://127.0.0.1:48663/`. If that port is taken, Zrzur uses 48664, then 48665.

- A request with an `Origin` header is refused, so no web page can connect. Some libraries send one by themselves; switch that off (`suppress_origin=True` in Python's `websocket-client`).
- Messages are JSON text, 4 KB at most. The app answers a WebSocket ping.
- Four controllers can be connected at a time.

## Hello

The controller speaks first, within 10 seconds:

```json
{ "type": "hello", "version": 1, "name": "Stream Deck", "id": "…", "nonce": "…" }
```

`name` is shown to the person, 40 characters at most. Leave `id` and `nonce` out the first time.

**The token itself is never sent**, because another program could hold the port. With a token, `S` is the SHA-256 of the token (as lower-case hex text), `id` is the first 16 characters of the SHA-256 of `S`, and `nonce` is 32 new random bytes as hex. The app then shows that it knows the token too:

```json
{ "type": "prove", "nonce": "…", "proof": "…" }
```

`proof` is HMAC-SHA256 as hex, with the text `S` as the key, over `zrzur:<port>:<your nonce>:<its nonce>`. If it is wrong, close the connection: that is not Zrzur. If it is right, answer with your own over `controller:<port>:<your nonce>:<its nonce>`:

```json
{ "type": "proof", "proof": "…" }
```

| Answer | Meaning |
| --- | --- |
| `{ "type": "ready", "version": 1 }` | Both proofs were right. A `state` follows. Without a proof before it, it is not Zrzur |
| `{ "type": "ask" }` | The app asks the person now. Keep the connection open |
| `{ "type": "allowed", "token": "…" }` | The person said yes. Keep the token in a private place; it is shown only once. A `state` follows |
| `{ "type": "refused" }` | No, no answer within two minutes, another controller is being asked about, three times no before, or the permission was taken back. The connection closes. Do not ask again by yourself |

A token that is no longer known gets `ask` again.

## State

Sent after `ready` or `allowed`, and each time something changes:

```json
{ "type": "state", "signedIn": true, "inCall": true, "muted": false, "deafened": false, "camera": false, "sharing": false }
```

It never says who you talk to or where.

## Do

```json
{ "type": "do", "action": "mute", "to": "toggle" }
```

`to` is `on`, `off` or `toggle` (the default).

| `action` | What it does |
| --- | --- |
| `mute` | Your microphone. `on` means muted |
| `deafen` | Hear nobody, and mute |
| `camera` | Your camera, in a call |
| `share` | `on` brings Zrzur forward with the choice of what to share; nothing is shared without that choice. `off` stops the share |
| `leave` | Leaves the call. `to` is not used |
| `show` | Brings the window forward. `to` is not used |

The answer is `{ "type": "done", "action": "mute" }`, or `{ "type": "failed", "action": "camera", "why": "notInCall" }`. `why` is `notInCall`, `notSignedIn`, `tooFast` or `unknown`.

### Push to talk

Key down: `{ "type": "do", "action": "mute", "to": "off", "hold": true }`. Key up: `{ "type": "do", "action": "mute", "to": "on" }`. If the connection ends while the key is held, Zrzur mutes by itself.

Ten actions a second at most. Muting is always accepted.
