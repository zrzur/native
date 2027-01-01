//! Appearance, ported from the web's
//! `settings/user/appearance/AppearanceMenu.tsx` (`ThemeLibrary`,
//! `ThemeTile`/`Thumb`/`TileName`, Mode, `Swatches`, Layout and text).
//! The desktop app draws one theme (Midnight Pulse, dark) and one accent;
//! the message text size is live. Other choices show the web's layout.

use gpui::{
    Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
    relative, rgb,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, hrow, row, section, segmented, slider, slider_value};
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::reading::Kind;

/// Kept for other views: the sizes the old picker offered.
pub const TEXT_SIZES: [f32; 5] = [13., 14., 15., 16., 18.];

/// `APPEARANCE_PRESETS`: id, name, swatches (app, sidebar, chat, raised),
/// accent, light.
const PRESETS: [(&str, &str, [u32; 4], u32, bool); 4] = [
    (
        "signature-dark",
        "Midnight Pulse",
        [0x0A0B12, 0x11121C, 0x11121C, 0x191B2A],
        0xE0195F,
        false,
    ),
    (
        "graphite",
        "Graphite",
        [0x101114, 0x17191E, 0x1E2128, 0x282C34],
        0xE0195F,
        false,
    ),
    (
        "amoled",
        "AMOLED",
        [0x000000, 0x070708, 0x0E0E10, 0x18181C],
        0xE0195F,
        false,
    ),
    (
        "daylight",
        "Daylight",
        [0xE9EBF2, 0xF3F4F8, 0xFFFFFF, 0xFFFFFF],
        0xE0195F,
        true,
    ),
];

/// `ACCENTS`
const ACCENTS: [u32; 11] = [
    0xE0195F, 0x9075FF, 0xFF5BA8, 0x4F5DFF, 0x6B9CFF, 0x3DBFB8, 0x3DCF8E, 0xE8B44C, 0xE07A4F,
    0xE06B6B, 0x9AA4B8,
];

pub struct AppearancePage {
    state: Entity<AppState>,
}

impl AppearancePage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

/// `ThemeTile` with its `Thumb` (rail 12 %, side 30 %, chat).
fn tile(
    p: &crate::theme::Palette,
    preset: (&str, &str, [u32; 4], u32, bool),
    active: bool,
) -> gpui::Stateful<gpui::Div> {
    let (id, name, sw, accent, light) = preset;
    let line = if light {
        gpui::rgba(0x15182024)
    } else {
        gpui::rgba(0xEEF1F724)
    };
    let bar = |w: f32, color: Hsla| div().h(px(4.)).w(relative(w)).rounded(px(2.)).bg(color);
    let hover = p.hover;
    let rtl = crate::ui::is_rtl();
    v_flex()
        .id(SharedString::from(format!("theme-{id}")))
        .flex_1()
        .min_w(px(156.))
        .gap(px(8.))
        .p(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(if active {
            p.accent
        } else {
            parts::btn_border()
        })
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
                .child(
                    div()
                        .w(relative(0.12))
                        .h_full()
                        .map(|d| {
                            if rtl {
                                d.rounded_r(px(7.))
                            } else {
                                d.rounded_l(px(7.))
                            }
                        })
                        .bg(c(sw[0])),
                )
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
                        // the box does not cut its parts round
                        .map(|d| {
                            if rtl {
                                d.rounded_l(px(7.))
                            } else {
                                d.rounded_r(px(7.))
                            }
                        })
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
                .child(
                    crate::ui::settings::parts::text_one(
                        t(name),
                        13.,
                        18.,
                        FontWeight::MEDIUM,
                        if active { p.fg_primary } else { p.fg_secondary },
                    )
                    .truncate(),
                )
                // (lane sweep) Maher's rule: the accent border marks the
                // chosen theme; no circled check, every card keeps its dot
                .child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .gap(px(3.))
                        .child(div().size(px(8.)).rounded_full().bg(c(accent))),
                ),
        )
}

impl Render for AppearancePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let size = self.state.read(cx).text_size;
        // the theme in force (ui/kit): every choice below writes it back
        let ts = crate::ui::kit::theme_settings(cx);
        let set = |cx: &mut gpui::App, change: &dyn Fn(&mut crate::theme::ThemeSettings)| {
            let mut next = crate::ui::kit::theme_settings(cx);
            change(&mut next);
            save_theme(&next, None);
            crate::ui::kit::set_theme(next, cx);
            crate::ui::apply_theme(
                crate::ui::is_rtl(),
                crate::session::load_text_size().unwrap_or(16.),
                cx,
            );
        };
        let mode_now = crate::logic::stores().lock().theme.mode.clone();

        // Theme: the library above the Mode row, inside the panel
        let mut grid = crate::ui::kit::hrow().w_full().flex_wrap().gap(px(10.));
        for preset in PRESETS {
            let id = preset.0;
            grid = grid.child(
                tile(&p, preset, preset.0 == ts.preset).on_click(move |_, _, cx| {
                    // `applyAppearancePreset`
                    if let Some(pr) = crate::theme::library::appearance_preset(id) {
                        set(cx, &|s| s.apply_preset(&pr));
                    }
                }),
            );
        }
        let library = div().w_full().p(px(14.)).child(grid);
        let mode = row("ap-mode", t("Mode"))
            .icon(L::SunMoon)
            .control(segmented(
                &p,
                "ap-mode-s",
                &if mode_now == "system" {
                    "system"
                } else if ts.dark {
                    "dark"
                } else {
                    "light"
                },
                vec![
                    ("dark", t("Dark").into_owned().into(), Some(L::Moon)),
                    ("light", t("Light").into_owned().into(), Some(L::Sun)),
                    ("system", t("System").into_owned().into(), Some(L::Monitor)),
                ],
                move |v, _, cx| {
                    let dark = match v {
                        "light" => false,
                        "system" => !matches!(
                            cx.window_appearance(),
                            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
                        ),
                        _ => true,
                    };
                    set(cx, &|s| s.dark = dark);
                    save_theme(&crate::ui::kit::theme_settings(cx), Some(v));
                },
            ));
        let theme = section(t("Theme")).child(library).row(mode);

        // Colours: `Swatches`
        let mut swatches = hrow()
            .flex_wrap()
            .map(crate::ui::kit::justify_row_end)
            .gap(px(6.))
            .max_w(px(400.));
        for (i, a) in ACCENTS.into_iter().enumerate() {
            let chosen = ts.accent.unwrap_or(ACCENTS[0]) == a;
            let ring = p.bg_sidebar;
            swatches = swatches.child(
                div()
                    .id(SharedString::from(format!("accent-{i}")))
                    .size(px(24.))
                    .rounded_full()
                    .bg(c(a))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| set(cx, &|s| s.accent = Some(a)))
                    .when(chosen, move |d| {
                        d.border_2()
                            .border_color(ring)
                            .shadow(vec![gpui::BoxShadow {
                                color: c(a),
                                offset: gpui::point(px(0.), px(0.)),
                                blur_radius: px(0.),
                                spread_radius: px(2.),
                                inset: false,
                            }])
                    }),
            );
        }
        let colours = section(t("Colours")).row(
            row("ap-accent", t("Accent colour"))
                .icon(L::Palette)
                .control(swatches),
        );

        // Layout and text
        let st = self.state.clone();
        let radius = ts.radius;
        let layout = section(t("Layout and text"))
            .row(
                row("ap-screen", t("Screen layout"))
                    .icon(L::Columns2)
                    .description(t("Parts on top of each other for a tall screen, each showing what you choose."))
                    .navigational()
                    // (lane tall) it opened nothing: the row goes to its page
                    .on_click({
                        let st = st.clone();
                        move |_, cx| st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::User("screen-layout".into()), cx))
                    }),
            )
            .row(row("ap-density", t("Density")).icon(L::List).description(t("How much space lists and messages use.")).control(segmented(
                &p,
                "ap-density-s",
                &ts.density.key(),
                vec![
                    ("compact", t("Compact").into_owned().into(), None),
                    ("comfortable", t("Comfortable").into_owned().into(), None),
                    ("spacious", t("Spacious").into_owned().into(), None),
                ],
                move |v, _, cx| {
                    if let Some(d) = crate::theme::Density::from_key(v) {
                        set(cx, &|s| s.density = d);
                    }
                },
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
                        let r = (4. + f * 12.).round();
                        set(cx, &|s| s.radius = r);
                    }))
                    .child(slider_value(&p, format!("{radius:.0}px"))),
            ));

        // Fonts and Emoji
        let fonts = section(t("Fonts"))
            .row(
                row("ap-font", t("Interface font"))
                    .icon(L::Type)
                    .control(font_select(&p, "ap-font-s", Kind::Interface)),
            )
            .row(
                row("ap-code", t("Code font"))
                    .icon(L::Code)
                    .control(font_select(&p, "ap-code-s", Kind::Code)),
            );

        v_flex()
            .w_full()
            .gap(px(28.))
            .child(theme.render(&p))
            .child(colours.render(&p))
            .child(layout.render(&p))
            .child(fonts.render(&p))
            .child(super::animations::animations_section(&p, cx))
    }
}

/// The app's own font first, then the known ones this computer has.
fn font_select(p: &crate::theme::Palette, id: &'static str, kind: Kind) -> gpui::AnyElement {
    let chosen = kind.chosen();
    let shown = chosen.clone().unwrap_or_else(|| kind.own_name().to_owned());
    parts::select(p, id, shown, 280., move |mut menu, _, cx| {
        use crate::ui::kit::select::SelectItem;
        menu = menu.item(
            SelectItem::new(kind.own_name())
                .checked(chosen.is_none())
                .on_click(move |_, _, cx| kind.choose(None, cx)),
        );
        for font in kind.offered(cx) {
            menu = menu.item(
                SelectItem::new(font)
                    .checked(chosen.as_deref() == Some(font))
                    .on_click(move |_, _, cx| kind.choose(Some(font), cx)),
            );
        }
        menu
    })
}

/// `#RRGGBB` of a colour.
fn hex_of(v: u32) -> String {
    format!("#{v:06X}")
}

fn parse_hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches('#'), 16)
        .ok()
        .filter(|_| s.len() == 7)
}

/// Keeps the theme choices in the `theme` store (the web's `state.theme`),
/// so they come back after a restart. `mode`: "dark", "light" or "system"
/// when the Mode row changed (else kept, or set from `dark`).
pub fn save_theme(s: &crate::theme::ThemeSettings, mode: Option<&str>) {
    crate::logic::stores().lock().update("theme", |st| {
        let th = &mut st.theme;
        th.appearance_preset = s.preset.clone();
        match mode {
            Some(m) => th.mode = m.to_owned(),
            None if th.mode != "system" => {
                th.mode = if s.dark { "dark" } else { "light" }.to_owned()
            }
            None => {}
        }
        th.m3_accent = hex_of(s.accent.unwrap_or(ACCENTS[0]));
        th.radius = s.radius as f64;
        th.density = s.density.key().to_owned();
    });
}

/// The saved theme, applied at startup before the first window: the
/// preset (its surfaces and icon accent), then the person's own accent,
/// mode, rounding and density.
pub fn load_saved_theme(cx: &mut gpui::App) {
    let th = crate::logic::stores().lock().theme.clone();
    // nothing chosen yet: the app's own palette stays as it is
    let untouched = th.appearance_preset == "signature-dark"
        && th.mode == "dark"
        && th.m3_accent.eq_ignore_ascii_case(&hex_of(ACCENTS[0]))
        && (th.radius - 10.).abs() < 0.01
        && th.density == "comfortable";
    if untouched {
        return;
    }
    let mut s = crate::theme::ThemeSettings::default();
    if let Some(pr) = crate::theme::library::appearance_preset(&th.appearance_preset) {
        s.apply_preset(&pr);
    }
    s.dark = match th.mode.as_str() {
        "light" => false,
        "system" => !matches!(
            cx.window_appearance(),
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
        ),
        _ => true,
    };
    if let Some(a) = parse_hex(&th.m3_accent) {
        s.accent = Some(a);
    }
    s.radius = th.radius as f32;
    if let Some(d) = crate::theme::Density::from_key(&th.density) {
        s.density = d;
    }
    crate::ui::kit::set_theme(s, cx);
}
