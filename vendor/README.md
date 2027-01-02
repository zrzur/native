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
- Pointer leave: `WM_MOUSELEAVE` / `WM_NCMOUSELEAVE` only cleared the
  window's "hovered" flag, so GPUI kept hit-testing at the last position
  inside the window and the last hovered element (a message row, a channel,
  a button) stayed highlighted after the pointer went to another window or
  app. When the pointer is really outside (the root window under it is not
  this one), the window now sends `PlatformInput::MouseExited` with the
  pointer's real client position and remembers that position (so a move back
  in at the same point is not dropped as a repeat). The same check runs when
  a mouse capture ends (button released outside) and when the window is
  deactivated (another window came up over a still pointer). The exit is sent
  only after the real pointer was over the window at a client move
  (`pointer_inside`): a `WM_MOUSEMOVE` posted by a test tool while the
  pointer is elsewhere still hovers at its own coordinates (Windows answers
  its leave tracking with an immediate `WM_MOUSELEAVE`, which then changes
  nothing).
  `handle_mouse_leave_msg`, `report_pointer_outside`,
  `leave_if_pointer_outside` in `src/events.rs`.

- Which spawns run (development aid, off unless `ZRZUR_PERF_TASKS` is set):
  the dispatcher counts each runnable it runs by the place it was spawned
  and logs the twelve busiest places every 10 s. With the variable unset it is
  one read of a once-set flag per runnable. Used to find what wakes an idle app
  (plan 0058, A4). File: `src/dispatcher.rs` (`perf_tasks`).

## gpui_renderer_d3d11 0.3.0 (Apache-2.0, Zed Industries)

- The D3D11 device is created with
  `D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS`: the driver
  starts no worker threads of its own for this device. A chat window draws a
  few small batches a frame and gains nothing from them; each idle thread
  still costs stack and wakes. Measured (debug build, at rest, 2 runs):
  52-53 threads -> 33-34 threads, no change in frame time seen.
  File: `src/directx_devices.rs`.
- A lost graphics device never closes the app: when making the devices or a
  window's renderer again fails, it is tried again every second (was a
  panic: Maher's trial closed on 2026-12-23). `ZRZUR_TEST_LOST_GPU` tests it
  in development builds. Files: `src/gpui_renderer_d3d11.rs`, and
  `src/events.rs`, `src/platform.rs` of `gpui_platform_windows`.
- `ZRZUR_TEST_SCALE=1.5` in development builds draws as on a monitor set to
  150 %. Files: `src/display.rs`, `src/window.rs` of `gpui_platform_windows`.

## gpui_platform_apple 0.3.0 and gpui_renderer_wgpu 0.3.0 (Apache-2.0, Zed Industries)

- The macOS text system (Core Text, `gpui_platform_apple`) and the Linux one
  (cosmic-text, `gpui_renderer_wgpu`) build the `LineLayout` with every field
  named, so they no longer compiled once our gpui added `LineLayout::rtl`.
  Both now set it empty, as the Windows text system does through
  `..Default::default()`: a line the platform shaped carries no right-to-left
  ranges; they are set only by gpui-base's bidi layout. No other change.
  Files: `gpui_platform_apple/src/text_system.rs`,
  `gpui_renderer_wgpu/src/cosmic_text_system.rs`.
- `gpui_renderer_wgpu/Cargo.toml`: the dev-dependencies and the
  `layout_line` bench are left out (only the library is built here; as a
  path crate their dev-dependencies would otherwise enter the workspace's
  `Cargo.lock`).

## gpui 0.3.0 (Apache-2.0, Zed Industries)

- Round corners cut their content: a box with `overflow_hidden` and a radius
  masked its content along a rectangle only, so a header or a picture stood
  out over the round corners (Maher 2027-01-01). Solid rectangles that reach a
  corner are painted in the box's own shape, seen through their rectangle;
  pictures, gradients and bordered shapes get the corner's radius where they
  meet it. No shader changed. Files: `src/window.rs` (`RoundedClip`),
  `src/elements/div.rs`.
- The app's plus icon is drawn on whole pixels as one shape (`plus_path`):
  its two lines were half on each of two pixels, so the crossing was brighter
  than the arms (Maher 2026-12-23: "two colours").
  File: `src/svg_renderer.rs`.

- Drop shadows with a spread grow their corner radii as CSS does
  (`r + s`, less while `r < s`, square corners stay square). GPUI kept the
  element's radii for the spread shape, so a ring drawn as a spread shadow
  (focus rings: `0 0 0 1px accent`) was full width along the sides and thin
  or gone at the corners: the text fields' "cut corners".
  File: `src/window.rs` (`paint_drop_shadows`, `spread_corner_radii`).

- Hover follows the pointer when it does not move: `MouseExited` now sets
  `Window::mouse_position` to where the pointer went (so the next frame's
  hit test is empty) and then re-runs the mouse-move listeners there
  (`Window::resync_hover`), because hover styles, group hovers and
  `on_hover` only re-check on a move; every hover clears and its view
  repaints at once. After a scroll, the frame that follows re-runs them too,
  so the row that scrolled under a still pointer becomes the hovered one.
  Skipped while dragging, while a hitbox holds the pointer, and in keyboard
  modality. The synthetic move carries the last real pressed button.
  File: `src/window.rs` (`dispatch_event`, `draw`, `resync_hover`).

- `LineLayout::rtl`: byte ranges laid out right to left. Empty for GPUI's
  own shaping (nothing changes then). When set, the glyphs are in visual
  order and `x_for_index`, `index_for_x` and `closest_index_for_x` map
  offsets and x per cluster (before a right-to-left cluster = its right
  edge). `paint_line` looks a glyph's colour up again when the glyphs go back
  to an earlier offset. `ShapedLine::with_layout` swaps in such a layout.
  Every `LineLayout { .. }` literal in the vendored crates gained
  `..Default::default()`.
  Files: `src/text_system/line_layout.rs`, `src/text_system/line.rs`.
- Right-to-left lines keep their edge punctuation (fixE, 2026-12-19): a
  line whose first strong letter (outside isolates) is right to left and
  that carries no direction mark or embedding of its own is shaped inside
  a RIGHT-TO-LEFT EMBEDDING (RLE ... PDF) and its glyph indices mapped back
  (`reads_right_to_left`, `LineLayoutCache::layout_marked_rtl` in
  `src/text_system/line_layout.rs`). Every shaper lays a line out with a
  left-to-right base, so a plain Arabic string put its full stop or colon
  on the right ("إصدار التطبيق:" read ":إصدار التطبيق") and a Latin word at
  its end on the right ("مرحبا بك في Zrzur" began with "Zrzur"); the
  embedding makes the whole line a right-to-left paragraph, as the web's
  `dir="auto"` (fixF: two RLMs fixed only the edge neutrals). Text the app
  already arranged (marks, visual-order runs) is shaped as before. Tested
  against DirectWrite: `right_to_left_lines_read_as_right_to_left_paragraphs`
  in `gpui_platform_windows` (`src/direct_write.rs`).
- Chinese text has one font (2026-12-31): Windows chooses the fallback font by
  the text's locale, and with a western one it mixed a Japanese and a Chinese
  font within a word, in two weights. A line with Chinese characters is laid
  out in `zh-CN`, one with kana in `ja-JP`, unless the system's own locale is
  Chinese, Japanese or Korean (`east_asian_locale` in
  `gpui_platform_windows/src/direct_write.rs`, with its test).
- A right-to-left text over several rows starts on its first row (2026-12-23):
  GPUI cut the line from the left, so the end of an Arabic sentence stood
  above its start. `LineLayout::wrap_right_to_left` fills the rows in reading
  order. File: `src/text_system/line_layout.rs`.
- `Hitbox::covered_in(area, window)` and `Hitbox::was_drawn(window)`: what
  hitboxes drawn after an element cover of it in the last frame (later
  siblings, menus, popovers, dialogs): each one's bounds (clipped to its own
  content mask) and corner radius. A div records its hitbox's radius
  (`Window::set_hitbox_radius`, a side table of the frame, so the
  `Hitbox` struct and its literals in gpui-base stay as they are). The
  app's web players are native child windows that the system draws above
  GPUI's content, so they cut these shapes out (or hide) to keep menus and
  dialogs visible with their rounded corners (shadows are not cut: no
  shadow falls on a player). Files: `src/window.rs`, `src/elements/div.rs`.
- Drawing with the processor instead of the graphics card, chosen while the
  app runs (`set_processor_drawing`, used by Zrzur Voice): the card's driver
  keeps about 50 MB for each program that draws with it. The Windows frame
  thread makes the devices again when the choice changes. Files:
  `src/processor_drawing.rs`, `src/gpui.rs`; `src/directx_devices.rs`,
  `src/gpui_renderer_d3d11.rs` of `gpui_renderer_d3d11`; `src/platform.rs` of
  `gpui_platform_windows`.
- A press cancels a hint that has not come up yet; it stood over the dialog
  the press opened. File: `src/elements/div.rs`.
- Scrolling feel (Maher 2026-12-18, scroll fix): one wheel distance and
  speed everywhere, and smooth wheel scrolling. `src/scroll_feel.rs` holds
  the app's `ScrollFeel` (pixels per wheel line, 100/3 so a Windows notch is
  100 px as in a browser; a speed factor; smooth on/off) and
  `ScrollEvent::felt_delta`, used by `div` (`src/elements/div.rs`), `list`
  (`src/elements/list.rs`) and gpui-base's scroll areas instead of each
  element's own line height (20 px in `list`, the text line height in a
  `div`). A wheel notch from a mouse (`ScrollDelta::Lines`) is played out
  over a few frames (`Window::queue_smooth_scroll`, `step_smooth_scroll` in
  `src/window.rs`, exponential with `SMOOTH_TIME` 30 ms) as pixel events at
  the pointer; touchpads and reduced motion scroll directly.
- A list's scroll handler is called after the list is let go (`src/elements/list.rs`,
  27.0.1): a handler that asked the list anything closed the app.
- `ListState::estimate_unmeasured_heights` (`src/elements/list.rs`): items not
  measured yet count as the average measured height, items spliced in get
  that guess, and a width change keeps each item's old height as its guess,
  so a scrollbar over a long list has the right size and place before every
  row was drawn.
- Pictures decoded at the size they are drawn: an address ending in
  `#zrzur-fit=<w>x<h>` (`IMAGE_FIT_FRAGMENT`, device pixels) is fetched
  without the fragment, and `ImageAssetLoader` scales each decoded frame down
  (aspect kept, never up, area filter) until it just covers that box, frame
  by frame for GIF and animated WebP. Addresses without it decode as before.
  Discover's cards kept every uploaded banner (up to 1920 px, often animated)
  at full size: 1.0 GB in Discover > Servers. `fit_buffer`,
  `decode_*_fit` in `src/platform.rs`; `split_fit` in `src/elements/img.rs`.
- Animated pictures play as a browser plays them (27.0.1): an APNG plays
  (upstream decoded every PNG as a still; `decode_png_image_fit`); a frame of
  10 ms or less lasts 100 ms (`browser_delay`); frames follow real time
  whatever the drawing rate (`advance_frames`) and an `img` with no id plays
  on a shared clock (`frame_on_shared_clock`); they play while the window is
  on screen (`Window::is_visible`), not only while it has the focus. Each
  animation is held within `MAX_ANIMATION_BYTES` by first decoding it
  smaller, down to half its shown size, so every frame stays
  (`count_frames`, `animation_size`); only past that are frames thinned (each
  kept frame taking the dropped one's time). `decode_image_bytes` decodes
  bytes as `img()` does, for tests. Pictures made in code are held within a
  budget (`code_images` in `src/elements/img.rs`).

- An `img` with no id shows its `with_loading` view at once (upstream waits
  200 ms on state such an `img` does not keep, so it showed nothing until the
  picture was in): a design's still stands until its moving copy has loaded.
- A cached view (`src/view.rs`) is drawn again when any entity it read when
  last drawn was notified (`Window::dirty_entities`), and at the latest after
  one second (`CACHE_MAX_AGE`), so the server rail and the channel list can
  be cached without showing old state for longer.
- `src/perf_log.rs`: a log of frame times for development builds; nothing is
  written unless it is asked for.
- `App::hide_cursor_until_mouse_moves` (`src/app.rs`): the platform's own
  call, open to the app (a video full screen hides the pointer with its
  controls).

## gpui-base 1.0.0 (Apache-2.0, Longbridge)

- A field on a surface of its own colours (a dark profile in the light theme):
  its hint and its caret follow the text colour it was given
  (`own_ink`, `src/input/base/element.rs`).
- Inputs show mixed Arabic and Latin in visual order:
  `src/input/bidi_line.rs` splits a line into UAX #9 visual runs (direction
  from the first strong letter, like `dir="auto"`), shapes each on its own
  (spaces at the ends of a right-to-left run apart, on the right side) and
  sets `LineLayout::rtl`. Used for single-line inputs, placeholders and each
  wrapped row in `src/input/base/element.rs` `layout_lines`. Checked against
  Chrome with "مرحبا Zrzur سلام 123" and "سلام 1ك23 و Zrzur 2026 نعم"; a click
  puts the caret in the clicked cluster. A slash command's `/` reads with
  its name, as in messages ("اكتب /play" shows "/play", not "play/"): the
  analysis comes from `zrzur_bidi::command_bidi_info` (a path dependency on
  the workspace crate `crates/zrzur-bidi`), and inline-token rows
  (`visual_pieces`) use `zrzur_bidi::command_slashes`. Offsets are unchanged.
- An empty field puts its caret at the start edge of the field's own
  direction (right in a right-to-left layout), not at offset 0 of the
  placeholder: a Latin or digits-only placeholder (`you@example.com`,
  `000000`) in an Arabic UI used to pull it to the left. An empty text area
  also aligns its placeholder by the layout direction instead of the
  placeholder's first strong letter. `empty_field_align` and
  `empty_caret_x` in `src/input/base/element.rs` (`layout_cursors`,
  `caret_for`, and the line-alignment loops in prepaint), with tests.
- Text starts at the interface's edge, each line in its own reading order
  (Maher 2026-12-18, evening; replaces the per-text alignment of that
  morning): Arabic typed in the English interface starts at the left edge,
  English in the Arabic interface at the right edge. A single-line field
  keeps the alignment the `Input` gave it (`Field::ltr`, centred fields
  theirs); every paragraph of a text area is placed at `start_edge` (the
  prepaint line-alignment loops). Each paragraph is still ordered by its
  own first strong letter, a paragraph with no letter (empty, digits,
  emoji) by the whole text's, else the interface's (`paragraph_align`,
  `LineLayout::para_rtl`). Wrapped rows share one
  UAX #9 analysis of their paragraph (`paragraph_bidi`, `shape_row`), so a
  row starting with a Latin word in an Arabic paragraph stays right to left
  and a `/` at a row's edge is resolved in the paragraph. Neutrals at the
  ends of a right-to-left run (`**`, `#`, `»`, emoji) are shaped one
  grapheme each in reverse, paired marks mirrored (`»` reads `«`). Rows with
  inline tokens (custom emoji) are laid out in visual order too
  (`visual_pieces`; a token is a neutral, its Latin id not counted;
  `InlineFragment::rtl`, `InputLine::left_x_for_index`,
  `LineLayout::token_position_for_index`). Rules re-exported as `input::text_direction` (doc-hidden) and tested in
  the app (`apps/desktop/src/ui/chat.rs`, `composer_direction_tests`).
- Scrollbars can be hidden by the person's setting
  (`set_scrollbars_hidden`, `src/scrollbar.rs`), and scroll areas use
  GPUI's `felt_delta` (`src/virtual_list.rs`, `src/scroll_bounce.rs`,
  `src/scrollable_mask.rs`, which also lets smooth-wheel pixel steps count
  as vertical wheel input).
- A scrollbar is drawn only for real overflow: more than `MIN_OVERFLOW`
  (8 px) past the viewport, and, when the caller sets
  `Scrollbar::min_content_ratio`, content at least that many times the
  viewport (`overflows`, `shows_scrollbar`); a short pane draws none in any
  mode, `Always` included. In hover mode the bar also shows while the pointer
  is anywhere over the scroll area (`area_hovered`), as Discord's lists do.
  File: `src/scrollbar.rs`.

## Modified and added files (Apache-2.0 section 4(b))

Every file below differs from the published crate and carries a one-line
notice at its top. Compared with the crates.io sources (`gpui` 0.3.0,
`gpui_platform_windows` 0.3.0, `gpui_platform_apple` 0.3.0,
`gpui_renderer_wgpu` 0.3.0, `gpui_renderer_d3d11` 0.3.0, `gpui-base` 1.0.0).

- `vendor/gpui/src/app.rs`
- `vendor/gpui/src/elements/div.rs`
- `vendor/gpui/src/elements/img.rs`
- `vendor/gpui/src/elements/list.rs`
- `vendor/gpui/src/gpui.rs`
- `vendor/gpui/src/perf_log.rs` (added by Zrzur)
- `vendor/gpui/src/platform.rs`
- `vendor/gpui/src/scroll_feel.rs` (added by Zrzur)
- `vendor/gpui/src/text_system/line.rs`
- `vendor/gpui/src/text_system/line_layout.rs`
- `vendor/gpui/src/view.rs`
- `vendor/gpui/src/window.rs`
- `vendor/gpui_platform_apple/src/text_system.rs`
- `vendor/gpui_renderer_d3d11/Cargo.toml`
- `vendor/gpui_renderer_d3d11/src/directx_devices.rs`
- `vendor/gpui_renderer_wgpu/Cargo.toml`
- `vendor/gpui_renderer_wgpu/src/cosmic_text_system.rs`
- `vendor/gpui_platform_windows/src/dispatcher.rs`
- `vendor/gpui_platform_windows/src/direct_write.rs`
- `vendor/gpui_platform_windows/src/events.rs`
- `vendor/gpui_platform_windows/src/platform.rs`
- `vendor/gpui_platform_windows/src/window.rs`
- `vendor/gpui-base/Cargo.toml`
- `vendor/gpui-base/src/input/base/element.rs`
- `vendor/gpui-base/src/input/base/state.rs`
- `vendor/gpui-base/src/input/base/tab_stops.rs`
- `vendor/gpui-base/src/input/bidi_line.rs` (added by Zrzur)
- `vendor/gpui-base/src/input/editor/display_map/inline_line.rs`
- `vendor/gpui-base/src/input/editor/display_map/text_wrapper.rs`
- `vendor/gpui-base/src/input/mod.rs`
- `vendor/gpui-base/src/lib.rs`
- `vendor/gpui-base/src/scroll_bounce.rs`
- `vendor/gpui-base/src/scrollable_mask.rs`
- `vendor/gpui-base/src/scrollbar.rs`
- `vendor/gpui-base/src/text/inline.rs`
- `vendor/gpui-base/src/text_selection.rs`
- `vendor/gpui-base/src/virtual_list.rs`
