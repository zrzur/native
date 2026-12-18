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

## gpui 0.3.0 (Apache-2.0, Zed Industries)

- `LineLayout::rtl`: byte ranges laid out right to left. Empty for GPUI's
  own shaping (nothing changes then). When set, the glyphs are in visual
  order and `x_for_index`, `index_for_x` and `closest_index_for_x` map
  offsets and x per cluster (before a right-to-left cluster = its right
  edge). `paint_line` looks a glyph's colour up again when the glyphs go back
  to an earlier offset. `ShapedLine::with_layout` swaps in such a layout.
  Every `LineLayout { .. }` literal in the vendored crates gained
  `..Default::default()`.
  Files: `src/text_system/line_layout.rs`, `src/text_system/line.rs`.

## gpui-base 1.0.0 (Apache-2.0, Longbridge)

- Inputs show mixed Arabic and Latin in visual order:
  `src/input/bidi_line.rs` splits a line into UAX #9 visual runs (direction
  from the first strong letter, like `dir="auto"`), shapes each on its own
  (spaces at the ends of a right-to-left run apart, on the right side) and
  sets `LineLayout::rtl`. Used for single-line inputs, placeholders and each
  wrapped row in `src/input/base/element.rs` `layout_lines`. Checked against
  Chrome with "مرحبا Zrzur سلام 123" and "سلام 1ك23 و Zrzur 2026 نعم"; a click
  puts the caret in the clicked cluster.
- An empty field puts its caret at the start edge of the field's own
  direction (right in a right-to-left layout), not at offset 0 of the
  placeholder: a Latin or digits-only placeholder (`you@example.com`,
  `000000`) in an Arabic UI used to pull it to the left. An empty text area
  also aligns its placeholder by the layout direction instead of the
  placeholder's first strong letter. `empty_field_align` and
  `empty_caret_x` in `src/input/base/element.rs` (`layout_cursors`,
  `caret_for`, and the line-alignment loops in prepaint), with tests.
