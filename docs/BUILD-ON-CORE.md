# Build on Zrzur Core

Zrzur Core is the Rust code under every Zrzur app: the desktop app draws with GPUI on top of it,
the phone apps reach it through UniFFI (`zrzur-ffi`). Bots, tools, services and other clients use
the same code. This page is the short way in.

## The crates

| crate | what it does | needs |
|---|---|---|
| `zrzur-core` | **start here.** `Client` (sign in, events, send, upload), the typed REST API, the events socket, the state (`Store`), the outbox, saved accounts, platform traits | tokio, reqwest |
| `zrzur-types` | the server's wire types (`models`, `EventV1`, `ClientMessage`), from the backend's own crates | serde |
| `zrzur-logic` | the web client's rules without UI (search syntax, `@silent`, link safety, keybinds, synced stores) | — |
| `zrzur-voice` | voice calls: LiveKit room, devices, mute/deafen, speaking, noise filters, `VoiceSession` | WebRTC (big) |
| `zrzur-cache` | the encrypted local cache: last Ready, recent messages, drafts, outbox, small values (SQLite) | SQLite |
| `zrzur-media` | audio/video player engine (Media Foundation on Windows) | cpal |
| `zrzur-i18n` | the seven languages, with the web's own catalogues (`t("Settings")`) | ICU |
| `zrzur-markdown` | message Markdown → a render tree any UI can draw | — |
| `zrzur-bidi` | right-to-left text: direction, line breaking, carets | — |
| `zrzur` | one crate to depend on: `zrzur-core` + the others behind features `voice`, `cache`, `media`, `i18n`, `markdown`, `bidi`, `text`, `full` | — |

No core crate depends on GPUI or any other UI toolkit (`crates/zrzur/tests/no_gpui.rs` checks it).

```toml
# in your Cargo.toml (inside this workspace)
zrzur-core = { path = "../../crates/zrzur-core" }
# or everything behind features:
zrzur = { path = "../../crates/zrzur", features = ["text", "cache"] }
```

## Start a project

```sh
scripts/new-project.sh my-bot --from bot     # echo bot as a binary crate in tools/my-bot
scripts/new-project.sh my-tool --from cli    # terminal chat in tools/my-tool
scripts/new-project.sh my-app                # GPUI window (apps/template) in apps/my-app
# Windows: scripts/new-project.ps1 my-app [-From app|bot|cli]
```

The script copies the template, names it, adds it to the workspace members and prints the next
steps. Nothing is committed.

## Sign in

A token comes from the environment, never from a file in the repository and never printed:

| variable | meaning |
|---|---|
| `ZRZUR_TOKEN` | the token (a person's session token, or a bot's) |
| `ZRZUR_BOT=1` | the token is a bot's (sent as `X-Bot-Token`) |
| `ZRZUR_API` | the API address; default Zrzur's own server `https://api.zrzur.com`; set `http://127.0.0.1:54702` for the local stack |

A bot token comes from the developer portal (Settings → Developers → your bot). Invite the bot to a
server before it can see anything there.

**Intents.** A bot receives what its gateway intents allow. Without any it gets the default set
(servers, messages without their text, DMs, reactions, voice states, interactions). To read
message text it asks for `MESSAGE_CONTENT`, which the owner switches on for the bot first
(developer portal → Bot → privileged intents), else the server closes the socket (4014):

```rust
let client = ClientBuilder::from_env()?
    .intents(Intents::DEFAULT | Intents::MESSAGE_CONTENT)   // or ZRZUR_INTENTS=1087
    .build()?;
```

Local test bots (debug desktop build, a lane signed in with `lane.sh`): the dev command
`dev-bot-token <name> [server]` creates the bot (or reuses it), switches `MESSAGE_CONTENT` on,
adds it to `server` and writes its token to `native-test/lanes/<lane>/bot.token` (never printed).
Then `ZRZUR_BOT=1 ZRZUR_TOKEN="$(cat …/bot.token)" cargo run -p zrzur-core --example hello`.

```rust
use zrzur_core::prelude::*;

fn main() -> zrzur_core::Result<()> {
    block_on(async {                          // the core's one tokio runtime
        let client = Client::from_env()?;     // or Client::builder()…build()?
        let me = client.me().await?;
        println!("signed in as {}", me.username);
        Ok(())
    })
}
```

Or explicitly:

```rust
let client = Client::builder()
    .api("http://127.0.0.1:54702")
    .bot_token(token)            // .user_token(token) for a person
    .data_dir("E:/my-tool/data") // saved accounts, cached instance config (default: temp dir)
    .user_agent("my-bot/1.0")    // default: ZrzurCore/<version> (bot|client)
    .ready_fields(ReadyFields::only(["servers", "channels", "users"])) // default: ReadyFields::app()
    .build()?;
```

`build()` also installs the TLS provider (aws-lc-rs) once per process, so HTTPS servers work with
nothing else to set up.

Errors are one type, `zrzur_core::Error` (`Api`, `NotSignedIn`, `MissingEnv`, `LoggedOut`,
`Timeout`, `Io`, `NoFileServer`, …); `ApiError::kind()` gives the server's error name
(`"MissingPermission"`).

## Servers, channels, messages

```rust
let mut events = client.connect().await?;   // opens the socket, waits for Ready
for server in client.servers() {
    for channel in client.channels_of(&server.id) {
        println!("{} / {}", server.name, channel.id());
    }
}
let last = client.messages(&channel_id, 20).await?;     // oldest first
let sent = client.send(&channel_id, "hello").await?;    // outbox: nonce, @silent, retried offline
client.reply(&last[0], "answer", false).await?;
client.react(&channel_id, &sent.id, "👍", true);
```

The state (`Store`) follows every event: `client.with_store(|s| s.users.len())`, or
`client.store()` for the lock. Everything else of the API is a typed method on `client.api()?`
(servers, roles, invites, members, events, polls, …). Their request types are under
`zrzur_core::routes::{auth, instance, messages, servers, media, voice, events, tournaments, badges}`
(e.g. `routes::messages::SearchIn`), whichever file the route's code is in.

## Events

```rust
let mut events = client.connect().await?;
while let Some(event) = events.next().await {           // also a futures::Stream
    match &event {
        CoreEvent::Gateway(GatewayEvent::Event(e)) => match e.as_ref() {
            EventV1::Message(m) => println!("{}: {:?}", m.author, m.content),
            EventV1::ServerMemberJoin { .. } => {}
            _ => {}
        },
        CoreEvent::Gateway(GatewayEvent::Disconnected { .. }) => {} // reconnects by itself
        CoreEvent::Gateway(GatewayEvent::LoggedOut) => break,
        _ => {}
    }
}
```

Shortcuts: `events.next_message()`, `events.next_server_event()`, `event.message()`,
`event.is_ready()`, `events.try_next()` (no waiting, for a UI's frame). The stream has one reader;
`client.events()` opens the socket without waiting for Ready.

## Upload a file

```rust
let message = client.send_file(&channel_id, Path::new("photo.png"), "look").await?;
let id = client.upload("avatars", "me.png", &bytes, "image/png").await?;  // other buckets
```

Size limits: `zrzur_core::session::attachment_limits(Some(&client.config().await?))`.

## Voice (feature `voice`, crate `zrzur-voice`)

```rust
use zrzur_voice::{Settings, Voice};
let api = client.api()?;
let node = client.config().await?.voice_nodes().into_iter().next().map(|n| n.name);
let voice = Voice::new(Settings::default());
let (tx, mut call_events) = tokio::sync::mpsc::unbounded_channel();
let call = voice.joining(&channel_id, node, Default::default())
    .connect(api, client.my_id().unwrap_or_default(), tx).await?;
call.set_muted(true);
// … call_events: people, speaking, mute, connection
call.leave().await;
```

`zrzur_voice::session::VoiceSession` adds what an app shows (phase, people, rights, ringing,
saved settings). The TLS provider it needs is installed by `ClientBuilder::build`; a program
that uses `zrzur-voice` without a `Client` installs it itself:
`rustls::crypto::aws_lc_rs::default_provider().install_default()`.

### Planned: voice inside the core (not done yet)

Today `zrzur-voice` depends on `zrzur-core` (it takes the core's `Api` to ask for a room token),
so the core cannot own a call. The plan turns that around with one small trait in zrzur-core:

```rust
// zrzur-core: what a voice engine needs from the session, and nothing else
pub trait VoiceBackend: Send + Sync {
    /// Joins `channel`: the session asks the server for a room token, the
    /// engine connects; call events come back on `events`.
    fn join(&self, api: Api, channel: &str, me: &str, node: Option<String>,
            events: mpsc::UnboundedSender<VoiceEvent>) -> BoxFuture<'static, Result<Box<dyn VoiceCall>>>;
}
pub trait VoiceCall: Send + Sync {
    fn set_muted(&self, muted: bool);
    fn set_deafened(&self, deafened: bool);
    fn leave(self: Box<Self>) -> BoxFuture<'static, ()>;
}
pub enum VoiceEvent { Joined, Left, Speaking { user: String, on: bool }, Muted { user: String, on: bool }, Dropped(String) }
```

`zrzur-voice` implements `VoiceBackend` (its `Voice`/`Call` already do all of it) and no longer
needs zrzur-core's internals; `ClientBuilder::voice(Box<dyn VoiceBackend>)` plugs it in, and
`Client::join_voice(channel)` / `CoreEvent::Voice(VoiceEvent)` join the one event stream. A phone
app can pass its own engine through `zrzur-ffi` the same way. Until then, use `zrzur-voice`
directly as above.

## Cache (feature `cache`, crate `zrzur-cache`)

```rust
let mut cache = zrzur_cache::Cache::open(Path::new("E:/my-app/cache"), &user_id)?;
cache.save_messages(&channel_id, &messages)?;
let kept = cache.load_messages(&channel_id, 50)?;
cache.set_value("last_channel", &channel_id)?;
```

Synchronous and `Send`, not `Sync`: own it on one thread. Never stores tokens. `wipe()` on sign-out.

## Translate (feature `i18n`, crate `zrzur-i18n`)

```rust
use zrzur_i18n::{Locale, set_locale, t, t_args};
set_locale(Locale::from_tag("ar").unwrap_or(Locale::En));
let title = t("Settings");                               // the web's msgid
let line = t_args("Hello {name}", &[("name", "Maher".into())]);
let rtl = zrzur_i18n::locale().is_rtl();
```

Every user-facing string in a Zrzur app exists in all seven languages (en, ar, de, fr, es, ru,
zh-Hans): reuse web msgids; new ones go to the web catalogues first.

## Platform traits

An app hands `Platform` to `ClientBuilder::platform` (default `Platform::plain(dir)`: a folder,
secrets in memory, no notifications). Implement for a real app:

| trait | what | desktop impl |
|---|---|---|
| `Paths` | the data folder | `apps/desktop/src/platform/services.rs` |
| `SecureStore` | tokens in the OS credential store | keyring |
| `Notifier` | show a notification | Windows toast / notify-rust |
| `IdleSource` | time since the last input (auto-away) | `parity::idle` |
| `FileSource` | read a picked file (a content URI on phones) | `std::fs` |

## A UI on top

`apps/template` is a ~200-line GPUI window: channels on the left, messages on the right, live.
The pattern holds for any toolkit: network work through `zrzur_core::runtime::run(..)` (or
`block_on` in a CLI), the `Events` stream read on the UI's executor (tokio channels can be
awaited there), state read from `client.with_store(..)`.

## Run the examples

```sh
export CARGO_TARGET_DIR=../zrzur-target    # optional: keep build output outside the repository
ZRZUR_TOKEN=... cargo run -p zrzur-core --example hello
ZRZUR_BOT=1 ZRZUR_TOKEN=... cargo run -p zrzur-core --example echo_bot
ZRZUR_TOKEN=... cargo run -p zrzur-core --example cli_chat -- <channel id>
ZRZUR_TOKEN=... cargo run -p zrzur-core --example watch_events
ZRZUR_TOKEN=... cargo run -p zrzur-core --example upload_file -- <channel id> <path> [text]
ZRZUR_TOKEN=... cargo run -p zrzur-app-template
```

Tests: `cargo test -p zrzur-core` (unit, doc), `cargo test -p zrzur` (no GPUI in core crates),
`ZRZUR_STACK=http://127.0.0.1:54702 cargo test -p zrzur-core --test stack` (against the local stack).
