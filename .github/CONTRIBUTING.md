# Contributing to Zrzur native

Thank you for helping. Keep each change small and focused, with the tests that show it works.

Zrzur is a volunteer project. It is built in free time, alongside work and school, so a review can take a while. Thank you for your patience.

## Where changes go

- `main` is the released version. `dev` is what comes next.
- Branch from `dev` and open your pull request into `dev`.
- One topic per pull request: `feat/…`, `fix/…`, `docs/…`, `ci/…`.

## Before you open a pull request

- Build and test as described in [README.md](../README.md) and [docs/BUILDING.md](../docs/BUILDING.md):
  `cargo test --workspace`, and run the app on your system.
- New user-facing text comes in all seven languages in `assets/i18n`: English, Arabic (Modern
  Standard Arabic), German, French, Spanish, Russian and Simplified Chinese. Check the Arabic
  interface right to left.
- Changes to `vendor/` are marked `(Zrzur)` in the code and listed in `vendor/README.md`; a newly
  modified file also gets the one-line notice at its top.
- Keep every licence file and copyright notice as it is. Code that came from Stoat (formerly
  Revolt) or from upstream crates keeps its notices.
- Never commit passwords, keys, tokens, `.env` files, real configuration, logs, crash dumps, build
  output, screenshots with user data, or other people's data.

## The publication guard

Every public Zrzur repository checks its files against `PUBLIC_SOURCE_MANIFEST.json`, so nothing
private is published by mistake. If CI stops with `source differs from reviewed manifest`:

```bash
python3 scripts/publication_guard.py --write   # writes a candidate manifest
git diff PUBLIC_SOURCE_MANIFEST.json            # check that only your files changed
python3 scripts/publication_guard.py            # must print PASS
```

Commit the manifest with your change. The maintainer reviews it before merging.
`python3 scripts/history_scan.py` scans the whole history for secrets and private data.

## Developer Certificate of Origin

Every commit must be signed off. By signing off you confirm the
[Developer Certificate of Origin 1.1](https://developercertificate.org/): that you wrote the
change, or have the right to submit it under this repository's licence.

```bash
git commit -s -m "Short description of the change"
```

Your contribution is published under the licence in [LICENSE](../LICENSE).

## Issues

- **Bugs and ideas:** open an issue in this repository.
- **Security problems:** do not open an issue. Follow [SECURITY.md](./SECURITY.md).
- **Illegal content on Zrzur:** report it at [zrzur.com/report](https://zrzur.com/report).

Please do not report Zrzur issues to the Stoat team.
