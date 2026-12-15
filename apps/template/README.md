# Zrzur app template

A window that signs in with `ZRZUR_TOKEN`, lists your servers' channels and shows the
messages of the one you click, live. It uses only `zrzur-core` and plain GPUI (~200 lines),
so it is the place to start a new app:

```sh
scripts/new-project.sh my-app            # or: scripts/new-project.ps1 my-app
ZRZUR_TOKEN=... cargo run -p my-app      # ZRZUR_API defaults to the local stack
```

See `docs/BUILD-ON-CORE.md`.
