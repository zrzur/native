# Modifications

This file records how this repository relates to upstream software, as required by
section 5(a) of the GNU Affero General Public License and section 4(b) of the Apache
License 2.0. Latest summary: 2026-12-19.

## Zrzur web client and Stoat (formerly Revolt)

This repository is not a copy of an upstream repository. It is new Rust code, started in
December 2026, that ports (translates into Rust) the behaviour, texts and layout of the
Zrzur web client (`zrzur/web`), which is itself a modified version of `stoatchat/for-web`.
The web client's own record of changes is its `MODIFICATIONS.md`.

- The interface, logic, markdown dialect and translations follow the web client; the
  translations in `assets/i18n` are the web client's, including work by Stoat/Revolt
  translators.
- The REST models and permissions come from the Zrzur backend's crates `revolt-models`,
  `revolt-permissions` and `revolt-result` (derived from `stoatchat/stoatchat`), used as
  pinned Git dependencies and not modified here. `crates/zrzur-types` copies the events
  protocol enums from the backend's database crate; the file headers say so.
- `crates/zrzur-mls` is a copy (since 2026-12-31 with `join_as`) of the web client's encryption core
  (`packages/e2ee-core`), with its source commit and hashes in `crates/zrzur-mls/UPSTREAM.md`.
- The interface sounds in `apps/desktop/assets/sounds` are the web client's (from Stoat's
  for-web), unmodified.
- `apps/desktop/src/controls` and `integrations/` are new: calls controlled from a Stream Deck,
  StreamController, the Windows taskbar and the Mac's menus (`docs/CALL-CONTROL.md`).
- Product identity is Zrzur; nothing points at Stoat or Revolt services.

## Vendored crates (Apache-2.0)

`vendor/gpui`, `vendor/gpui_platform_windows`, `vendor/gpui_platform_apple`,
`vendor/gpui_renderer_wgpu` (Zed Industries) and `vendor/gpui-base`
(Longbridge) are copies of the crates.io releases with Zrzur's changes. Each modified file
carries a notice at its top, each change is marked `(Zrzur)` in the code, and every change
and file is listed in `vendor/README.md`. Their `LICENSE-APACHE` files are kept.

## Fonts

The bundled interface fonts are modified versions of IBM Plex Sans with IBM Plex Sans Arabic,
and of IBM Plex Mono, named "Zrzur Sans" and "Zrzur Mono" (renamed from "Zrzur Plex" on
2026-12-19: "Plex" is IBM's Reserved Font Name and no name record of a modified file uses it;
`apps/desktop/assets/fonts/README.md`). The fourteen display-name fonts are subset from the
`@fontsource` packages and renamed "Zrzur Name <Id>" (`apps/desktop/assets/fonts/names/README.md`);
the one made from IBM Plex Serif carries no "Plex" in any name record either. All are under
the SIL Open Font License 1.1, with the licence file beside each font.
