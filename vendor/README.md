# Vendored upstream crates

Copies of upstream crates, at the same version as on crates.io, used through
`[patch.crates-io]` in the workspace `Cargo.toml` (Maher 2026-12-18, decision
K29). Each keeps its own licence file and its upstream copyright. Every change
we make is marked `(Zrzur)` in the code and listed here, so it can be reapplied
on an upgrade and offered upstream.

## gpui_platform_windows 0.3.0 (Apache-2.0, Zed Industries)

- Frames on demand: the vsync thread used to invalidate every window at every
  vsync, so GPUI's frame callback ran 60+ times a second even when idle or
  minimised. The window now implements `PlatformWindow::frame_waker` (GPUI
  0.3's hook for demand-driven platforms): it marks the window as wanting a
  frame and unparks the vsync thread. The vsync thread repaints only windows
  that want a frame and can present, and parks (checking presentability and
  the GPU device every 250 ms) when none does. A window shown again is marked,
  and a re-entrant draw that had to be deferred marks itself.
  Measured (debug build, home, 30 s): 1.9 % -> 0.8 % of a core shown,
  2.8 % -> 1.1 % minimised; the VSyncProvider thread idles.
  Files: `src/platform.rs`, `src/window.rs`, `src/events.rs`.
