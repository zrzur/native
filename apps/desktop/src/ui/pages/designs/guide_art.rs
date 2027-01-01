//! The Frame guide's pictures (FrameGuide.tsx): the template diagram with its
//! numbers, the colour legend, the room list, the pixel-scale star, the kit's
//! example frame on dark and light, and the do and don't cards. The drawings
//! are the web's own SVG, in the theme's colours; the words over them are
//! text, so they take the app's font.

use std::sync::Arc;

use gpui::{
    AnyElement, Hsla, Image, ImageFormat, IntoElement, ObjectFit, ParentElement, SharedString,
    Styled, StyledImage, div, img, prelude::FluentBuilder, px, relative,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use super::super::super::home_kit::{self as kit, hrow, tok};

/// `FRAME_FILE` and the template's rectangles in file pixels
const FILE: (f32, f32) = (800., 1020.);
const CARD: (f32, f32, f32, f32) = (60., 140., 740., 940.);
const SAFE: (f32, f32, f32, f32) = (80., 160., 720., 920.);
const CREST: (f32, f32, f32, f32) = (240., 160., 560., 220.);
const FIXED: (f32, f32) = (220., 100.);

/// `fill="#rrggbb" fill-opacity="a"` (or `stroke`) for a colour, times `mix`
/// (`color-mix(in srgb, c mix%, transparent)`)
fn paint(attr: &str, c: Hsla, mix: f32) -> String {
    let r = c.to_rgb();
    format!(
        r##"{attr}="#{:02x}{:02x}{:02x}" {attr}-opacity="{:.3}""##,
        (r.r * 255.).round() as u8,
        (r.g * 255.).round() as u8,
        (r.b * 255.).round() as u8,
        (r.a * mix).clamp(0., 1.)
    )
}

/// One picture per drawing and theme, kept (a new `Image` each render would
/// be rasterised again)
fn picture(key: String, svg: impl FnOnce() -> String) -> Arc<Image> {
    thread_local! {
        static CACHE: std::cell::RefCell<Vec<(String, Arc<Image>)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((_, p)) = c.iter().find(|(k, _)| *k == key) {
            return p.clone();
        }
        let p = Arc::new(Image::from_bytes(ImageFormat::Svg, svg().into_bytes()));
        if c.len() >= 16 {
            c.remove(0);
        }
        c.push((key, p.clone()));
        p
    })
}

fn theme_key() -> String {
    let t = crate::ui::frame::tok::current();
    format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
        t.bg_sidebar,
        t.border_strong,
        t.bg_raised,
        t.nav_selected,
        t.focus,
        t.accent_fill,
        t.accent_text
    )
}

/// `TemplateDiagram`: the template to scale, at most 320 wide, with the room
/// round the card in numbers
pub fn template_diagram() -> AnyElement {
    let t = crate::ui::frame::tok::current();
    let (vw, vh) = (FILE.0 + 80., FILE.1 + 16.);
    let svg = picture(format!("diagram{}", theme_key()), || {
        let (w, h) = FILE;
        let mut mocks = String::new();
        for (i, y) in [400., 440., 480., 560., 600.].iter().enumerate() {
            mocks += &format!(
                r#"<rect {} x="{}" y="{}" width="{}" height="16" rx="8"/>"#,
                paint("fill", t.border_strong, 1.),
                CARD.0 + 40.,
                CARD.1 + y,
                if i % 3 == 2 { 380. } else { 560. }
            );
        }
        let safe = format!(
            "M{} {}H{}V{}H{}ZM{} {}V{}H{}V{}Z",
            SAFE.0, SAFE.1, SAFE.2, SAFE.3, SAFE.0, CREST.0, CREST.1, CREST.3, CREST.2, CREST.1
        );
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="{ph}" viewBox="-40 -8 {vw} {vh}">
<rect {reach} {reach_line} stroke-width="2" width="{w}" height="{h}" rx="12"/>
<rect {stretch} y="{ft}" width="{sl}" height="{sh}"/>
<rect {stretch} x="{sr}" y="{ft}" width="{srw}" height="{sh}"/>
<rect {card} x="{cl}" y="{ct}" width="{cw}" height="{ch}" rx="28"/>
<rect {banner} x="{cl}" y="{ct}" width="{cw}" height="226"/>
<circle {mock} cx="{acx}" cy="{acy}" r="68"/>
<rect {mock} x="{mx}" y="{my}" width="320" height="36" rx="8"/>
{mocks}
<path {safe_fill} {safe_line} stroke-width="4" stroke-dasharray="16 12" fill-rule="evenodd" d="{safe}"/>
<rect fill="none" {crest} stroke-width="4" x="{xl}" y="{xt}" width="{xw}" height="{xh}"/>
</svg>"#,
            ph = (320. * vh / vw).round(),
            reach = paint("fill", t.bg_sidebar, 1.),
            reach_line = paint("stroke", t.border_strong, 1.),
            stretch = paint("fill", t.presence_online, 0.2),
            ft = FIXED.0,
            sl = SAFE.0,
            sh = h - FIXED.0 - FIXED.1,
            sr = SAFE.2,
            srw = w - SAFE.2,
            card = paint("fill", t.bg_raised, 1.),
            banner = paint("fill", t.nav_selected, 1.),
            mock = paint("fill", t.border_strong, 1.),
            cl = CARD.0,
            ct = CARD.1,
            cw = CARD.2 - CARD.0,
            ch = CARD.3 - CARD.1,
            acx = CARD.0 + 96.,
            acy = CARD.1 + 226.,
            mx = CARD.0 + 40.,
            my = CARD.1 + 316.,
            safe_fill = paint("fill", t.focus, 0.26),
            safe_line = paint("stroke", t.focus, 1.),
            crest = paint("stroke", t.fg_primary, 1.),
            xl = CREST.0,
            xt = CREST.1,
            xw = CREST.2 - CREST.0,
            xh = CREST.3 - CREST.1,
        )
    });
    // `.numbers`: 40 diagram units, bold, centred on their spot
    let number = |x: f32, y: f32, n: f32| {
        div()
            .absolute()
            .left(relative((x + 40.) / vw - 0.1))
            .w(relative(0.2))
            .top(relative((y + 8. - 34.) / vh))
            .flex()
            .justify_center()
            .text_size(px(14.))
            .line_height(px(16.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(tok::fg_primary())
            .child(format!("{}", n as u32))
    };
    let (room_top, room_side, room_bottom) = (CARD.1, CARD.0, FILE.1 - CARD.3);
    div()
        .relative()
        .w(px(320.))
        .h(px(320. * vh / vw))
        .child(
            img(svg)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Contain),
        )
        .child(number(FILE.0 / 2., CARD.1 / 2. + 12., room_top))
        .child(number(CARD.0 / 2., FILE.1 / 2., room_side))
        .child(number(FILE.0 - CARD.0 / 2., FILE.1 / 2., room_side))
        .child(number(
            FILE.0 / 2.,
            CARD.3 + room_bottom / 2. + 12.,
            room_bottom,
        ))
        .into_any_element()
}

/// `Legend` / `Keys`: what the diagram's colours mean
pub fn legend() -> AnyElement {
    let t = crate::ui::frame::tok::current();
    let key = |swatch: gpui::Div, label: String| {
        hrow()
            .gap(px(8.))
            .items_center()
            .child(swatch.flex_none().w(px(16.)).h(px(12.)).rounded(px(2.)))
            .child(label)
    };
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap_x(px(16.))
        .gap_y(px(8.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(key(
            div()
                .bg(t.bg_sidebar)
                .border_1()
                .border_color(t.border_strong),
            t_("Room for art"),
        ))
        .child(key(
            div()
                .bg(t.focus.opacity(0.3))
                .border_2()
                .border_dashed()
                .border_color(t.focus),
            t_("Keep clear"),
        ))
        .child(key(
            div().border_2().border_color(t.fg_primary),
            t_("Crest window"),
        ))
        .child(key(
            div().bg(t.presence_online.opacity(0.28)),
            t_("Stretches with the card"),
        ))
        .into_any_element()
}

/// A line that may wrap, in the page's direction (GPUI wraps an Arabic line
/// left to right)
fn line(id: SharedString, text: String) -> AnyElement {
    if crate::ui::is_rtl() {
        crate::ui::bidi_text::BidiText::new(id, text)
            .base(zrzur_bidi::BaseDirection::Fixed(zrzur_bidi::Direction::Rtl))
            .into_any_element()
    } else {
        text.into_any_element()
    }
}

fn t_(s: &str) -> String {
    t(s).into_owned()
}

/// `Reach`: the room round the card, cards of at least 200
pub fn reach(rows: &[(&'static str, String, u32)]) -> AnyElement {
    let phone = crate::ui::screens::phone();
    let mut list = div()
        .w_full()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(8.));
    for (icon, label, value) in rows {
        list = list.child(
            hrow()
                .when(!phone, |d| {
                    d.flex_grow(1.).flex_basis(px(200.)).min_w(px(200.))
                })
                .when(phone, |d| d.w_full())
                .gap(px(12.))
                .items_center()
                .p(px(12.))
                .rounded(px(10.))
                .bg(tok::bg_raised())
                .child(crate::ui::menus::icons::icon(
                    icon,
                    20.,
                    tok::fg_secondary(),
                ))
                .child(
                    kit::start(div())
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(tok::fg_primary())
                        .child(label.clone()),
                )
                // `<strong dir="ltr">`
                .child(
                    div()
                        .flex_none()
                        .text_size(px(15.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(format!("{value} px")),
                ),
        );
    }
    list.into_any_element()
}

/// an eight-point star in 4 px blocks (`STAR`)
/// (no cross shapes, Maher: the web's star reads as a plus; here a stepped diamond)
const STAR: [&str; 7] = [
    "...#...", "..###..", ".##o##.", "##ooo##", ".##o##.", "..###..", "...#...",
];

/// `ScaleDemo`: the star at 4, 3 and 2 px a block, on the sidebar's ground
pub fn scale_demo() -> AnyElement {
    let t = crate::ui::frame::tok::current();
    let mut row = hrow()
        .w_full()
        .items_end()
        .justify_center()
        .gap(px(32.))
        .p(px(24.))
        .rounded(px(10.))
        .bg(t.bg_sidebar);
    for cell in [4., 3., 2.] {
        let mut star = v_flex();
        for line in STAR {
            let mut r = hrow();
            for mark in line.chars() {
                let c = match mark {
                    'o' => Some(t.accent_text),
                    '#' => Some(t.accent_fill),
                    _ => None,
                };
                r = r.child(
                    div()
                        .size(px(cell))
                        .flex_none()
                        .when_some(c, |d, c| d.bg(c)),
                );
            }
            star = star.child(r);
        }
        row = row.child(
            v_flex().items_center().gap(px(12.)).child(star).child(
                div()
                    .text_size(px(13.))
                    .text_color(tok::fg_secondary())
                    .child(format!("{} px", cell as u32)),
            ),
        );
    }
    row.into_any_element()
}

/// The kit's example frame, drawn again as smooth vector art in the
/// template's 400 x 510 units (card at 30, 70 .. 370, 470): the same teal
/// band, ruby and teal gems and gold specks, every gem a diamond (Maher: never
/// a cross; the web's pixel gems have plus-shaped tips)
fn example_frame_svg() -> String {
    let gem = |cx: f32, cy: f32, r: f32, light: &str, dark: &str| {
        format!(
            r##"<path fill="#17142a" d="M{cx} {t}L{rr} {cy}L{cx} {b}L{l} {cy}Z"/><path fill="{light}" d="M{cx} {t2}L{rr2} {cy}L{cx} {b2}L{l2} {cy}Z"/><path fill="{dark}" d="M{rr2} {cy}L{cx} {b2}L{l2} {cy}Z" opacity="0.55"/><path fill="#ffffff" opacity="0.5" d="M{hx} {hy}l{hs} {hs}l-{hs} {hs}l-{hs} -{hs}Z"/>"##,
            t = cy - r,
            b = cy + r,
            l = cx - r,
            rr = cx + r,
            t2 = cy - r + 3.,
            b2 = cy + r - 3.,
            l2 = cx - r + 3.,
            rr2 = cx + r - 3.,
            hx = cx - r * 0.25,
            hy = cy - r * 0.45,
            hs = (r * 0.12).max(1.2),
        )
    };
    let mut s = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="255" viewBox="0 0 400 510">"##,
    );
    // the band: a dark outline, teal, a light inner edge
    s += r##"<rect x="27" y="67" width="346" height="406" rx="2" fill="none" stroke="#17142a" stroke-width="6"/>"##;
    s += r##"<rect x="31" y="71" width="338" height="398" fill="none" stroke="#2aa892" stroke-width="5"/>"##;
    s += r##"<path d="M34 466V74H366" fill="none" stroke="#5fe0cf" stroke-width="2"/>"##;
    for (x, y) in [(56., 24.), (112., 32.), (296., 24.), (344., 28.)] {
        s += &format!(r##"<circle cx="{x}" cy="{y}" r="2" fill="#f6e3a1"/>"##);
    }
    for (x, y) in [(16., 56.), (384., 56.), (16., 484.), (384., 484.)] {
        s += &gem(x, y, 13., "#e0245e", "#7c1640");
    }
    for (x, y) in [(148., 60.), (252., 60.), (200., 488.)] {
        s += &gem(x, y, 12., "#3fd2bb", "#1d7f70");
    }
    s += &gem(200., 50., 33., "#e0245e", "#7c1640");
    s += "</svg>";
    s
}

/// `ThemeCheck`: the example frame round a 104 px card on a dark and on a
/// light ground (`frameBorderImage`: the template scaled so its card is 104)
pub fn theme_check() -> AnyElement {
    let frame = picture("example-frame".into(), example_frame_svg);
    let k = 104. / 340.;
    let ground = |dark: bool| {
        let (bg, fg) = if dark {
            (super::art_ground(), super::wall::on_art())
        } else {
            (tok::hex(0xf5f6fb), tok::hex(0x171925))
        };
        v_flex()
            .items_center()
            .gap(px(12.))
            .pt(px(32.))
            .px(px(20.))
            .pb(px(12.))
            .rounded(px(10.))
            .bg(bg)
            .text_color(fg)
            .child(
                div()
                    .relative()
                    .w(px(104.))
                    .h(px(124.))
                    .mb(px(12.))
                    .rounded(px(8.))
                    .bg(fg.opacity(0.1))
                    .child(
                        img(frame.clone())
                            .absolute()
                            .left(px(-30. * k))
                            .top(px(-70. * k))
                            .w(px(400. * k))
                            .h(px(124. + 110. * k))
                            .object_fit(ObjectFit::Fill),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .child(if dark { t_("Dark") } else { t_("Light") }),
            )
    };
    hrow()
        .flex_wrap()
        .justify_center()
        .gap(px(16.))
        .child(ground(true))
        .child(ground(false))
        .into_any_element()
}

/// one do or don't (`Example`)
#[derive(Clone, Copy)]
pub enum Kind {
    Corners,
    Outline,
    Plain,
    Over,
    Letters,
    Specks,
}

/// a diamond of half-width `r` centred on `cx`, `cy`
fn diamond(fill: &str, cx: f32, cy: f32, r: f32) -> String {
    format!(
        r#"<path {fill} d="M{cx} {}L{} {cy}L{cx} {}L{} {cy}Z"/>"#,
        cy - r,
        cx + r,
        cy + r,
        cx - r
    )
}

fn example_svg(kind: Kind) -> String {
    let t = crate::ui::frame::tok::current();
    let card = paint("fill", t.bg_raised, 1.);
    let banner = paint("fill", t.nav_selected, 1.);
    let mock = paint("fill", t.border_strong, 1.);
    let band = format!(
        r#"fill="none" {} stroke-width="3""#,
        paint("stroke", t.accent_text, 1.)
    );
    let art = paint("fill", t.accent_fill, 1.);
    let bad = paint("fill", t.accent_fill, 0.85);
    let speck = paint("fill", t.accent_text, 1.);
    let band_rect = format!(r#"<rect {band} x="16" y="22" width="88" height="102" rx="10"/>"#);
    let extra = match kind {
        // the web's blocky stars read as crosses: diamonds in the same places
        Kind::Corners => format!(
            "{}{}{}{band_rect}",
            diamond(&art, 60., 20., 12.),
            diamond(&art, 14., 24., 8.),
            diamond(&art, 106., 24., 8.)
        ),
        Kind::Outline => format!(
            r#"<rect fill="none" {} stroke-width="6" x="14" y="20" width="92" height="106" rx="12"/>"#,
            paint("stroke", t.accent_text, 1.)
        ),
        Kind::Plain => format!("{band_rect}{}", diamond(&art, 60., 19., 13.)),
        Kind::Over => format!("{band_rect}{}", diamond(&bad, 70., 74., 18.)),
        // the letters "Aa" are text over the picture
        Kind::Letters => band_rect.clone(),
        Kind::Specks => {
            let mut s = band_rect.clone();
            for (i, x) in [12, 30, 47, 66, 81, 99, 108].iter().enumerate() {
                s += &format!(
                    r#"<rect {speck} x="{x}" y="{}" width="1.5" height="1.5"/>"#,
                    6 + (i * 7) % 13
                );
            }
            s
        }
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="210" viewBox="0 0 120 140">
<rect {sidebar} width="120" height="140"/>
<rect {card} x="20" y="26" width="80" height="94" rx="8"/>
<rect {banner} x="20" y="26" width="80" height="26"/>
<circle {mock} cx="38" cy="54" r="10"/>
<rect {mock} x="28" y="70" width="44" height="6" rx="3"/>
<rect {mock} x="28" y="84" width="64" height="4" rx="2"/>
<rect {mock} x="28" y="94" width="52" height="4" rx="2"/>
{extra}
</svg>"#,
        sidebar = paint("fill", t.bg_sidebar, 1.),
    )
}

/// `Examples`: cards of at least 160 (two a row on a phone), each a picture
/// and a line after a 6 px dot (success for a do, danger for a don't)
pub fn examples(items: Vec<(Kind, bool, String)>) -> AnyElement {
    let phone = crate::ui::screens::phone();
    let t = crate::ui::frame::tok::current();
    let key = theme_key();
    let mut grid = div()
        .w_full()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(12.));
    for (kind, good, text) in items {
        let k = kind as u8;
        let svg = picture(format!("example{k}{key}"), || example_svg(kind));
        let letters = matches!(kind, Kind::Letters).then(|| {
            // `.bad-text`: 16 units, bold, centred at 60, 18
            div()
                .absolute()
                .top(relative(4. / 140.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .text_size(px(20.))
                .line_height(px(22.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(t.accent_fill)
                .child("Aa")
        });
        // Maher: no circled checks or slashes as status, a 6 px dot instead
        let mark = if good { t.presence_online } else { t.danger };
        grid =
            grid.child(
                v_flex()
                    .when(!phone, |d| {
                        d.flex_grow(1.).flex_basis(px(160.)).min_w(px(160.))
                    })
                    .when(phone, |d| {
                        d.flex_grow(1.).flex_basis(px(120.)).min_w(px(120.))
                    })
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(tok::bg_raised())
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .aspect_ratio(120. / 140.)
                            .rounded(px(6.))
                            .overflow_hidden()
                            .child(
                                img(svg)
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            )
                            .children(letters),
                    )
                    .child(
                        hrow()
                            .items_start()
                            .gap(px(8.))
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(tok::fg_primary())
                            .child(
                                div()
                                    .mt(px(7.))
                                    .flex_none()
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(mark),
                            )
                            .child(kit::start(div()).flex_1().min_w_0().child(line(
                                SharedString::from(format!("guide-example-{k}")),
                                text,
                            ))),
                    ),
            );
    }
    grid.into_any_element()
}
