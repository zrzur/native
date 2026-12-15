//! Appearance, ported from the web's
//! `settings/user/appearance/AppearanceMenu.tsx` (`ThemeLibrary`,
//! `ThemeTile`/`Thumb`/`TileName`, Mode, `Swatches`, Layout and text).
//! The desktop app draws one theme (Midnight Pulse, dark) and one accent;
//! the message text size is live. Other choices show the web's layout.

use gpui::{Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, prelude::FluentBuilder, px, relative, rgb};
use gpui_component::{Icon, h_flex, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, hrow, row, section, segmented, slider, slider_value, text, toggle};
use crate::state::AppState;
use crate::ui::colors;

/// Kept for other views: the sizes the old picker offered.
pub const TEXT_SIZES: [f32; 5] = [13., 14., 15., 16., 18.];

/// `APPEARANCE_PRESETS`: id, name, swatches (app, sidebar, chat, raised),
/// accent, light.
const PRESETS: [(&str, &str, [u32; 4], u32, bool); 4] = [
    ("signature-dark", "Midnight Pulse", [0x0A0B12, 0x11121C, 0x11121C, 0x191B2A], 0xE0195F, false),
    ("graphite", "Graphite", [0x101114, 0x17191E, 0x1E2128, 0x282C34], 0xE0195F, false),
    ("amoled", "AMOLED", [0x000000, 0x070708, 0x0E0E10, 0x18181C], 0xE0195F, false),
    ("daylight", "Daylight", [0xE9EBF2, 0xF3F4F8, 0xFFFFFF, 0xFFFFFF], 0xE0195F, true),
];

/// `ACCENTS`
const ACCENTS: [u32; 11] = [0xE0195F, 0x9075FF, 0xFF5BA8, 0x4F5DFF, 0x6B9CFF, 0x3DBFB8, 0x3DCF8E, 0xE8B44C, 0xE07A4F, 0xE06B6B, 0x9AA4B8];

pub struct AppearancePage {
    state: Entity<AppState>,
    density: &'static str,
    radius: f32,
    blur: bool,
}

impl AppearancePage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state, density: "comfortable", radius: 10., blur: true }
    }
}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

/// `ThemeTile` with its `Thumb` (rail 12 %, side 30 %, chat).
fn tile(p: &crate::theme::Palette, preset: (&str, &str, [u32; 4], u32, bool), active: bool) -> impl IntoElement {
    let (id, name, sw, accent, light) = preset;
    let line = if light { gpui::rgba(0x15182024) } else { gpui::rgba(0xEEF1F724) };
    let bar = |w: f32, color: Hsla| div().h(px(4.)).w(relative(w)).rounded(px(2.)).bg(color);
    let hover = p.hover;
    v_flex()
        .id(SharedString::from(format!("theme-{id}")))
        .flex_1()
        .min_w(px(156.))
        .gap(px(8.))
        .p(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(if active { p.accent } else { parts::btn_border() })
        .cursor_pointer()
        .when(!active, |d| d.hover(move |d| d.bg(hover)))
        .child(
            hrow()
                .h(px(60.))
                .rounded(px(8.))
                .overflow_hidden()
                .border_1()
                .border_color(line)
                .bg(c(sw[0]))
                .child(div().w(relative(0.12)).h_full().bg(c(sw[0])))
                .child(
                    v_flex()
                        .w(relative(0.30))
                        .h_full()
                        .gap(px(4.))
                        .py(px(8.))
                        .px(px(5.))
                        .bg(c(sw[1]))
                        .child(bar(1., c(accent).opacity(0.85)))
                        .child(bar(1., line.into()))
                        .child(bar(1., line.into())),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .gap(px(4.))
                        .py(px(8.))
                        .px(px(6.))
                        .justify_end()
                        .bg(c(sw[2]))
                        .child(bar(0.7, line.into()))
                        .child(bar(0.5, line.into()))
                        .child(div().h(px(8.)).w_full().rounded(px(3.)).bg(c(sw[3]))),
                ),
        )
        .child(
            hrow()
                .items_center()
                .justify_between()
                .gap(px(4.))
                .px(px(2.))
                .child(text(t(name), 13., 18., FontWeight::MEDIUM, if active { p.fg_primary } else { p.fg_secondary }).truncate())
                .child(if active {
                    div()
                        .size(px(16.))
                        .flex_none()
                        .rounded_full()
                        .bg(p.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(L::Check).size(px(12.)).text_color(gpui::white()))
                } else {
                    h_flex().flex_none().gap(px(3.)).child(div().size(px(8.)).rounded_full().bg(c(accent)))
                }),
        )
}

impl Render for AppearancePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let size = self.state.read(cx).text_size;

        // Theme: the library above the Mode row, inside the panel
        let mut grid = h_flex().w_full().flex_wrap().gap(px(10.));
        for preset in PRESETS {
            grid = grid.child(tile(&p, preset, preset.0 == "signature-dark"));
        }
        let library = div().w_full().p(px(14.)).border_b_1().border_color(parts::border_subtle()).child(grid);
        let mode = row("ap-mode", t("Mode")).icon(L::SunMoon).control(segmented(
            &p,
            "ap-mode-s",
            &"dark",
            vec![
                ("dark", t("Dark").into_owned().into(), Some(L::Moon)),
                ("light", t("Light").into_owned().into(), Some(L::Sun)),
                ("system", t("System").into_owned().into(), Some(L::Monitor)),
            ],
            |_, _, _| {},
        ));
        let theme = section(t("Theme")).child(library).row(mode);

        // Colours: `Swatches`
        let mut swatches = hrow().flex_wrap().justify_end().gap(px(6.)).max_w(px(400.));
        for (i, a) in ACCENTS.into_iter().enumerate() {
            let chosen = i == 0;
            let ring = p.bg_sidebar;
            swatches = swatches.child(
                div()
                    .id(SharedString::from(format!("accent-{i}")))
                    .size(px(24.))
                    .rounded_full()
                    .bg(c(a))
                    .cursor_pointer()
                    .when(chosen, move |d| d.border_2().border_color(ring).shadow(vec![gpui::BoxShadow {
                        color: c(a),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(2.), inset: false
                    }])),
            );
        }
        let colours = section(t("Colours")).row(row("ap-accent", t("Accent colour")).icon(L::Palette).control(swatches));

        // Layout and text
        let page = cx.entity();
        let page2 = cx.entity();
        let page3 = cx.entity();
        let st = self.state.clone();
        let radius = self.radius;
        let layout = section(t("Layout and text"))
            .row(
                row("ap-screen", t("Screen layout"))
                    .icon(L::Columns2)
                    .description(t("Parts on top of each other for a tall screen, each showing what you choose."))
                    .navigational(),
            )
            .row(row("ap-density", t("Density")).icon(L::List).description(t("How much space lists and messages use.")).control(segmented(
                &p,
                "ap-density-s",
                &self.density,
                vec![
                    ("compact", t("Compact").into_owned().into(), None),
                    ("comfortable", t("Comfortable").into_owned().into(), None),
                    ("spacious", t("Spacious").into_owned().into(), None),
                ],
                move |v, _, cx| page.update(cx, |this, cx| {
                    this.density = v;
                    cx.notify();
                }),
            )))
            .row(row("ap-size", t("Message text size")).icon(L::CaseSensitive).control(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .child(slider(&p, "ap-size-s", (size - 12.) / 8., 188., move |f, _, cx| {
                        let v = (12. + f * 8.).round();
                        st.update(cx, |s, cx| {
                            if (s.text_size - v).abs() > 0.1 {
                                s.set_text_size(v, cx)
                            }
                        });
                    }))
                    .child(slider_value(&p, format!("{size:.0}px"))),
            ))
            .row(row("ap-radius", t("Corner rounding")).icon(L::Square).control(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .child(slider(&p, "ap-radius-s", (radius - 4.) / 12., 188., move |f, _, cx| {
                        page2.update(cx, |this, cx| {
                            this.radius = (4. + f * 12.).round();
                            cx.notify();
                        })
                    }))
                    .child(slider_value(&p, format!("{radius:.0}px"))),
            ))
            .row(
                row("ap-blur", t("Transparency and blur"))
                    .icon(L::Sparkles)
                    .description(t("Frosted menus and overlays. Turn off on older computers."))
                    .control(toggle(&p, "ap-blur-t", self.blur, move |v, _, cx| {
                        page3.update(cx, |this, cx| {
                            this.blur = v;
                            cx.notify();
                        })
                    })),
            );

        // Fonts and Emoji
        let fonts = section(t("Fonts"))
            .row(row("ap-font", t("Interface font")).icon(L::Type).control(parts::select(&p, "ap-font-s", "Inter", 240., |m, _, _| m)))
            .row(row("ap-code", t("Code font")).icon(L::Code).control(parts::select(&p, "ap-code-s", "Fira Code", 240., |m, _, _| m)));
        let emoji = section(t("Emoji")).row(
            row("ap-emoji", t("Emoji style"))
                .icon(L::FaceSlightlySmiling)
                .description("😀 ❤️ 👋🏽 🎮 🎉")
                .control(parts::select(&p, "ap-emoji-s", t("System"), 240., |m, _, _| m)),
        );

        v_flex()
            .w_full()
            .gap(px(28.))
            .child(theme.render(&p))
            .child(colours.render(&p))
            .child(layout.render(&p))
            .child(fonts.render(&p))
            .child(emoji.render(&p))
    }
}
