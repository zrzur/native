# Zrzur native

Zrzur's client rebuilt in Rust, the way Discord rebuilt theirs ("Phoenix"):
one Rust core shared by every app, a GPU desktop UI on GPUI, and later the
same core under the phone and web apps.

Blueprint: `docs/proposals/0042-desktop-in-rust-plan.md` in the Zrzur workspace.

| Crate | What it is |
|---|---|
| `zrzur-types` | the server's own models and permissions (backend crates, pinned) + the events protocol |
| `zrzur-core` | REST client, events socket (resume, reconnect), state store, partial updates |
| `zrzur-i18n` | the web app's translations (`assets/i18n`, 7 languages) with ICU plurals |
| `zrzur-bidi` | right-to-left paragraph layout, caret and selection for GPUI |
| `zrzur-markdown` | the message markdown dialect as a render tree |

Rust 1.100.1 (pinned). Tests against a local server:

    ZRZUR_STACK=http://127.0.0.1:54702 cargo test -p zrzur-core --test stack -- --nocapture

The test signs up fresh accounts through the real sign-up and the mail
catcher; no shared accounts or tokens are written anywhere.

Licence: AGPL-3.0-only. `zrzur-types` vendors MIT-licensed code from the
Zrzur backend (Revolt/Stoat contributors); see the file headers.
