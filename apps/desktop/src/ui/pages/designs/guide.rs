//! (lane pages) `designs/FrameGuide.tsx`: how to design a profile frame.
//! Every number is the upload check's (`communityFrame.ts`). The drawings
//! (template diagram, scale demo, light and dark check, do and don't art)
//! are not drawn here yet; the words and numbers are all here.

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{Arg, t, t_args};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self, Variant};
use super::guide_art::{self, Kind};
use crate::state::AppState;

/// `FRAME_TEMPLATE` at its density (2): rectangles in file pixels.
const FILE: (u32, u32) = (800, 1020);
const CARD: (u32, u32, u32, u32) = (60, 140, 740, 940);
const SAFE: (u32, u32, u32, u32) = (80, 160, 720, 920);
const CREST: (u32, u32, u32, u32) = (240, 160, 560, 220);
/// room round the card: top, side, bottom, band inside the card's edge
const ROOM: (u32, u32, u32, u32) = (140, 60, 80, 20);
/// rows shown as drawn: top and foot
const FIXED: (u32, u32) = (220, 100);
const BLOCK: u32 = 8;
const MAX_MB: &str = "2.5";
const MAX_FRAMES: u32 = 240;
const CREATOR_TERMS_URL: &str = "https://zrzur.com/legal/creator-terms";

/// `FRAME_KIT_FILES`
const KIT: [(&str, &str); 4] = [
    ("kit", "zrzur-frame-kit.zip"),
    ("svg", "template.svg"),
    ("png", "template.png"),
    ("example", "example-frame.png"),
];

fn span(r: (u32, u32, u32, u32)) -> String {
    format!("{}, {} – {}, {}", r.0, r.1, r.2, r.3)
}

fn n(v: u32) -> Arg<'static> {
    Arg::from(v as i64)
}

/// `downloadFrameKit`: the kit is served by the web app under
/// `frame-kit/`; the system browser saves it.
fn download(state: &Entity<AppState>, file: &str, cx: &mut App) {
    let base = state
        .read(cx)
        .config
        .as_ref()
        .map(|c| c.app.trim_end_matches('/').to_owned())
        .unwrap_or_default();
    if base.starts_with("https://") || base.starts_with("http://") {
        cx.open_url(&format!("{base}/frame-kit/{file}"));
    }
}

fn para(text: impl Into<String>) -> gpui::Div {
    // `says`: a wrapped Arabic sentence with numbers keeps its order
    let text: String = text.into();
    kit::start(div())
        .w_full()
        .text_size(px(15.))
        .line_height(px(24.))
        .text_color(tok::fg_secondary())
        .child(crate::ui::dir_text::says(text))
}

fn section(title: String, body: Vec<AnyElement>) -> AnyElement {
    section_art(title, body, None)
}

/// `Section` with its picture: beside the words from 900 px (`minmax(0, 1fr)
/// minmax(0, 360px)`), under them below
fn section_art(title: String, body: Vec<AnyElement>, art: Option<AnyElement>) -> AnyElement {
    let Some(art) = art else {
        return section_box(title, body, None);
    };
    section_box(
        title,
        body,
        Some(
            div()
                .flex()
                .items_center()
                .justify_center()
                .min_w_0()
                .child(art)
                .into_any_element(),
        ),
    )
}

fn section_box(title: String, body: Vec<AnyElement>, figure: Option<AnyElement>) -> AnyElement {
    let words = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(12.))
        .child(
            kit::start(div())
                .text_size(px(18.))
                .line_height(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::fg_primary())
                .child(title),
        )
        .children(body);
    let phone = crate::ui::screens::phone();
    let wide = crate::ui::screens::width() >= 900.;
    let inner: AnyElement = match figure {
        Some(f) if wide => hrow()
            .w_full()
            .items_start()
            .gap(px(24.))
            .child(words)
            .child(
                div()
                    .w(px(360.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(f),
            )
            .into_any_element(),
        Some(f) => v_flex()
            .w_full()
            .gap(px(if phone { 16. } else { 24. }))
            .child(words)
            .child(f)
            .into_any_element(),
        None => words.into_any_element(),
    };
    v_flex()
        .w_full()
        .gap(px(12.))
        .p(px(if crate::ui::screens::phone() {
            16.
        } else {
            24.
        }))
        .rounded(px(14.))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::border_subtle())
        .child(inner)
        .into_any_element()
}

/// `Facts`: a grid of small cards (`minmax(200px, 1fr)`), the label over the value.
fn facts(rows: Vec<(String, String)>) -> AnyElement {
    let phone = crate::ui::screens::phone();
    let mut list = div()
        .w_full()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(8.));
    for (label, value) in rows {
        list = list.child(
            v_flex()
                .when(!phone, |d| {
                    d.flex_grow(1.).flex_basis(px(200.)).min_w(px(200.))
                })
                .when(phone, |d| d.w_full())
                .gap(px(4.))
                .p(px(12.))
                .rounded(px(10.))
                .bg(tok::bg_raised())
                .child(
                    kit::start(div())
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(tok::fg_muted())
                        .child(label),
                )
                .child(
                    kit::start(div())
                        .text_size(px(15.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(value),
                ),
        );
    }
    list.into_any_element()
}

fn bullets(items: Vec<String>, numbered: bool, good: Option<&[bool]>) -> AnyElement {
    let mut list = v_flex().w_full().gap(px(8.));
    for (i, text) in items.into_iter().enumerate() {
        let mark: AnyElement = match good {
            Some(g) => div()
                .mt(px(9.))
                .size(px(6.))
                .rounded_full()
                .bg(if g[i] { tok::success() } else { tok::danger() })
                .into_any_element(),
            None if numbered => div()
                .w(px(20.))
                .text_color(tok::fg_muted())
                .child(format!("{}.", i + 1))
                .into_any_element(),
            None => div()
                .mt(px(9.))
                .size(px(5.))
                .rounded_full()
                .bg(tok::fg_muted())
                .into_any_element(),
        };
        list = list.child(
            hrow()
                .gap(px(10.))
                .items_start()
                .child(div().flex_none().child(mark))
                .child(para(text).flex_1().min_w_0()),
        );
    }
    list.into_any_element()
}

/// The guide, in a column at most 880 wide.
pub fn render(
    state: &Entity<AppState>,
    upload: Option<Box<dyn Fn(&mut gpui::Window, &mut App)>>,
    back: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let p = crate::ui::colors(cx);
    let back = std::rc::Rc::new(back);
    let crumbs = hrow()
        .gap(px(8.))
        .items_center()
        .text_size(px(14.))
        .text_color(tok::fg_secondary())
        .child(
            div()
                .id("guide-back")
                .min_h(px(if crate::ui::screens::phone() {
                    44.
                } else {
                    32.
                }))
                .px(px(4.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(tok::accent_text())
                .hover(|d| d.underline())
                .on_click({
                    let back = back.clone();
                    move |_, _, cx| back(cx)
                })
                .child(t("Designs").into_owned()),
        )
        .child("/")
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(t("Frame guide").into_owned()),
        );

    let st = state.clone();
    let mut actions = hrow().gap(px(12.)).mt(px(4.)).flex_wrap().child(
        parts::icon_button(
            &p,
            "frame-guide-kit",
            L::Download,
            t("Download the frame kit").into_owned(),
            Variant::Filled,
        )
        .on_click(move |_, _, cx| download(&st, KIT[0].1, cx)),
    );
    if let Some(up) = upload {
        actions = actions.child(
            parts::icon_button(
                &p,
                "frame-guide-upload",
                L::Upload,
                t("Upload a frame").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, window, cx| up(window, cx)),
        );
    }
    let phone = crate::ui::screens::phone();
    let head = v_flex()
        .max_w(px(720.))
        // at the reading start in Arabic too (GPUI does not mirror `align-self`)
        .when(crate::ui::is_rtl(), |d| d.self_end())
        .gap(px(12.))
        .child(
            kit::start(div())
                .text_size(px(if phone { 22. } else { 28. }))
                .line_height(px(if phone { 30. } else { 36. }))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::fg_primary())
                .child(t("How to design a profile frame").into_owned()),
        )
        .child(para(t("A frame is a picture laid round your profile card, still or moving. Draw it on our template, keep the card clear, and upload it in Creator Studio.")))
        .child(actions);

    let mut sections: Vec<AnyElement> = vec![];
    sections.push(section_art(
        t("The canvas").into_owned(),
        vec![
            para(crate::ui::tf("Draw on a canvas of exactly {0} × {1} px. The card sits inside it; everything round the card is room for your art.", &[n(FILE.0), n(FILE.1)])).into_any_element(),
            facts(vec![
                (t("Canvas").into_owned(), format!("{} × {} px", FILE.0, FILE.1)),
                (t("Card").into_owned(), format!("{} × {} px", CARD.2 - CARD.0, CARD.3 - CARD.1)),
                (t("Card position").into_owned(), span(CARD)),
            ]),
            guide_art::legend(),
        ],
        Some(guide_art::template_diagram()),
    ));
    sections.push(section(
        t("Keep the card clear").into_owned(),
        vec![
            para(t("The frame lies over the card as it is. The avatar, the name and the text area must stay fully transparent in every frame of an animation, or the upload is refused.")).into_any_element(),
            facts(vec![
                (t("Safe zone").into_owned(), span(SAFE)),
                (t("Crest window").into_owned(), span(CREST)),
                (t("Counts as clear").into_owned(), t("Alpha 16 of 255 or less").into_owned()),
            ]),
            para(crate::ui::tf("The safe zone is the card less {0} px on every side. Only the crest window over the middle of the banner may be drawn on.", &[n(ROOM.3)])).into_any_element(),
        ],
    ));
    sections.push(section(
        t("Where the art may reach").into_owned(),
        vec![
            guide_art::reach(&[
                ("caret-up", t("Above the card").into_owned(), ROOM.0),
                ("arrows-out", t("On each side").into_owned(), ROOM.1),
                ("caret-down", t("Below the card").into_owned(), ROOM.2),
                ("square", t("Inside the card's edge").into_owned(), ROOM.3),
            ]),
            para(crate::ui::tf("The top {0} px and the bottom {1} px are shown as you drew them. The sides between them stretch with the card's height, so keep them plain: put stars and details in the corners, on top and at the foot.", &[n(FIXED.0), n(FIXED.1)])).into_any_element(),
        ],
    ));
    sections.push(section_art(
        t("Pixel grid").into_owned(),
        vec![
            para(t_args(
                "Draw in blocks of {BLOCK} × {BLOCK} file pixels, counted from the card's top-left corner ({0}, {1}). One block shows as 4 px on a 340 px card. Single pixels blur when the frame is scaled.",
                &[("BLOCK", n(BLOCK)), ("0", n(CARD.0)), ("1", n(CARD.1))],
            ))
            .into_any_element(),
            facts(vec![
                (t("Profile card, 360 px").into_owned(), t("About 4 px a block").into_owned()),
                (t("Full profile, 460 px").into_owned(), t("About 5 px a block").into_owned()),
                (t("Narrow phone card").into_owned(), t("About 3 px a block").into_owned()),
            ]),
        ],
        Some(guide_art::scale_demo()),
    ));
    sections.push(section(
        t("The file").into_owned(),
        vec![
            facts(vec![
                (t("Format").into_owned(), t("PNG, animated PNG, WebP or GIF").into_owned()),
                (t("Size").into_owned(), crate::ui::tf("Exactly {0} × {1} px", &[n(FILE.0), n(FILE.1)])),
                (t("File size").into_owned(), t_args("Up to {MAX_MB} MB", &[("MAX_MB", Arg::from(MAX_MB.to_owned()))])),
                (t("Background").into_owned(), t("Transparent").into_owned()),
                (
                    t("Animation").into_owned(),
                    t_args("Allowed, any length, up to {FRAME_MAX_FRAMES} frames. People who turn motion off see it as a still picture.", &[("FRAME_MAX_FRAMES", n(MAX_FRAMES))]),
                ),
                (t("File name").into_owned(), t("Lowercase words with hyphens, such as desert-night.png").into_owned()),
            ]),
            para(t("Creator Studio names the design after the file; you can change the name there. Hide the template's guide layers before you export.")).into_any_element(),
        ],
    ));
    sections.push(section_art(
        t("Light and dark").into_owned(),
        vec![para(t("People see your frame on dark and on light screens. Give the art a dark outline and a lighter edge so it reads on both, and check both in Creator Studio's preview before you publish.")).into_any_element()],
        Some(guide_art::theme_check()),
    ));
    sections.push(section(
        t("Do and don't").into_owned(),
        vec![guide_art::examples(vec![
            (
                Kind::Corners,
                true,
                t("Details in the corners and on top").into_owned(),
            ),
            (
                Kind::Outline,
                true,
                t("A clear outline, whole 4 px blocks").into_owned(),
            ),
            (
                Kind::Plain,
                true,
                t("Plain sides that can stretch").into_owned(),
            ),
            (
                Kind::Over,
                false,
                t("Art over the name or the text").into_owned(),
            ),
            (
                Kind::Letters,
                false,
                t("Words, letters or logos").into_owned(),
            ),
            (
                Kind::Specks,
                false,
                t("Single-pixel details: they blur").into_owned(),
            ),
        ])],
    ));
    let terms = kit::plain(&t(
        "Reviewers take down a frame that breaks these rules. The <0>Creator Terms</0> apply to every design.",
    ));
    sections.push(section(
        t("Review rules").into_owned(),
        vec![
            bullets(
                vec![
                    t("Your own work, or work you hold a clear licence to share.").into_owned(),
                    t("No copied art, including frames and stickers from other apps and games.")
                        .into_owned(),
                    t("No logos, brand marks or watermarks.").into_owned(),
                    t("No text or letters in any language.").into_owned(),
                    t("No hate: no slurs, hateful symbols or attacks on anyone.").into_owned(),
                    t("No real person without their consent.").into_owned(),
                ],
                false,
                None,
            ),
            para(terms)
                .id("frame-guide-terms")
                .cursor_pointer()
                .hover(|d| d.text_color(tok::fg_primary()))
                .on_click(|_, _, cx| cx.open_url(CREATOR_TERMS_URL))
                .into_any_element(),
        ],
    ));
    sections.push(section(
        t("How to submit").into_owned(),
        vec![
            bullets(
                vec![
                    t("Download the frame kit and open template.svg or template.png.").into_owned(),
                    t("Draw on a layer of your own, inside the room round the card.").into_owned(),
                    t("Hide the guide layers and export the whole canvas as a PNG with a transparent background.").into_owned(),
                    t("In Creator Studio, choose New design, then Profile frame, and upload the file.").into_owned(),
                    t("Turn on Show guides, check dark and light, answer the rights questions and publish.").into_owned(),
                ],
                true,
                None,
            ),
            para(t("Creator Studio is open to people Zrzur has made creators.")).into_any_element(),
        ],
    ));
    let kit_texts = [
        t("Everything below, with a README in three languages").into_owned(),
        t("The template with named guide layers").into_owned(),
        t("The same template at the exact size").into_owned(),
        t("A finished frame that passes every check").into_owned(),
    ];
    let mut files = v_flex().gap(px(8.));
    for (i, (_, name)) in KIT.iter().enumerate() {
        let st = state.clone();
        files = files.child(
            // `Files`: raised rows, the name 15/600 over a 13/20 line, a small tonal button
            hrow()
                .gap(px(16.))
                .items_center()
                .p(px(12.))
                .rounded(px(10.))
                .bg(tok::bg_raised())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            kit::start(div())
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_primary())
                                .child(*name),
                        )
                        .child(
                            kit::start(div())
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(tok::fg_secondary())
                                .child(crate::ui::dir_text::says(kit_texts[i].clone())),
                        ),
                )
                .child(
                    crate::ui::kit::button::Button::new(SharedString::from(format!(
                        "frame-kit-{i}"
                    )))
                    .icon_sized("download-simple", 16.)
                    .label(t("Download").into_owned())
                    .size(crate::ui::kit::button::ButtonSize::Sm)
                    .variant(crate::ui::kit::button::ButtonVariant::Tonal)
                    .on_click(move |_, _, cx| download(&st, name, cx)),
                ),
        );
    }
    sections.push(section(
        t("What is in the kit").into_owned(),
        vec![files.into_any_element()],
    ));

    v_flex()
        .w_full()
        .max_w(px(1200.))
        .mx_auto()
        .pt(px(8.))
        .pb(px(72.))
        .gap(px(24.))
        .child(crumbs)
        .child(head)
        .children(sections)
        .when(false, |d| d)
        .into_any_element()
}
