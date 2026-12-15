//! (lane pages) `designs/FrameGuide.tsx`: how to design a profile frame.
//! Every number is the upload check's (`communityFrame.ts`). The drawings
//! (template diagram, scale demo, light and dark check, do and don't art)
//! are not drawn here yet; the words and numbers are all here.

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{Arg, t, t_args};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self, Variant};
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
    let base = state.read(cx).config.as_ref().map(|c| c.app.trim_end_matches('/').to_owned()).unwrap_or_default();
    if base.starts_with("https://") || base.starts_with("http://") {
        cx.open_url(&format!("{base}/frame-kit/{file}"));
    }
}

fn para(text: impl Into<String>) -> gpui::Div {
    let text = text.into();
    kit::auto_dir(&text).text_size(px(15.)).line_height(px(24.)).text_color(tok::fg_secondary())
}

fn section(title: String, body: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(12.))
        .p(px(24.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .child(kit::start(div()).text_size(px(20.)).font_weight(FontWeight(650.)).text_color(tok::fg_primary()).child(title))
        .children(body)
        .into_any_element()
}

/// `Facts`: label and value rows.
fn facts(rows: Vec<(String, String)>) -> AnyElement {
    let mut list = v_flex().w_full().gap(px(8.));
    for (label, value) in rows {
        list = list.child(
            hrow()
                .w_full()
                .gap(px(16.))
                .items_start()
                .child(kit::start(div()).w(px(200.)).flex_none().text_size(px(14.)).text_color(tok::fg_muted()).child(label))
                .child(kit::start(div()).flex_1().min_w_0().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(value)),
        );
    }
    list.into_any_element()
}

fn bullets(items: Vec<String>, numbered: bool, good: Option<&[bool]>) -> AnyElement {
    let mut list = v_flex().w_full().gap(px(8.));
    for (i, text) in items.into_iter().enumerate() {
        let mark: AnyElement = match good {
            Some(g) => kit::icon(if g[i] { "check" } else { "x" }, 16., if g[i] { tok::success() } else { tok::danger() }).into_any_element(),
            None if numbered => div().w(px(20.)).text_color(tok::fg_muted()).child(format!("{}.", i + 1)).into_any_element(),
            None => div().mt(px(9.)).size(px(5.)).rounded_full().bg(tok::fg_muted()).into_any_element(),
        };
        list = list.child(hrow().gap(px(10.)).items_start().child(div().flex_none().child(mark)).child(para(text).flex_1().min_w_0()));
    }
    list.into_any_element()
}

/// The guide, in a column at most 880 wide.
pub fn render(state: &Entity<AppState>, upload: Option<Box<dyn Fn(&mut gpui::Window, &mut App)>>, back: impl Fn(&mut App) + 'static, cx: &App) -> AnyElement {
    let p = crate::ui::colors(cx);
    let back = std::rc::Rc::new(back);
    let crumbs = hrow()
        .gap(px(6.))
        .text_size(px(13.))
        .text_color(tok::fg_muted())
        .child(
            div()
                .id("guide-back")
                .cursor_pointer()
                .text_color(tok::fg_secondary())
                .hover(|d| d.text_color(tok::fg_primary()))
                .on_click({
                    let back = back.clone();
                    move |_, _, cx| back(cx)
                })
                .child(t("Designs").into_owned()),
        )
        .child("/")
        .child(div().font_weight(FontWeight::BOLD).text_color(tok::fg_primary()).child(t("Frame guide").into_owned()));

    let st = state.clone();
    let mut actions = hrow().gap(px(8.)).flex_wrap().child(
        parts::icon_button(&p, "frame-guide-kit", L::Download, t("Download the frame kit").into_owned(), Variant::Filled)
            .on_click(move |_, _, cx| download(&st, KIT[0].1, cx)),
    );
    if let Some(up) = upload {
        actions = actions.child(
            parts::icon_button(&p, "frame-guide-upload", L::Upload, t("Upload a frame").into_owned(), Variant::Tonal)
                .on_click(move |_, window, cx| up(window, cx)),
        );
    }
    let head = v_flex()
        .gap(px(12.))
        .child(kit::start(div()).text_size(px(32.)).line_height(px(40.)).font_weight(FontWeight(750.)).text_color(tok::header_primary()).child(t("How to design a profile frame").into_owned()))
        .child(para(t("A frame is a picture laid round your profile card, still or moving. Draw it on our template, keep the card clear, and upload it in Creator Studio.")))
        .child(actions);

    let mut sections: Vec<AnyElement> = vec![];
    sections.push(section(
        t("The canvas").into_owned(),
        vec![
            para(crate::ui::tf("Draw on a canvas of exactly {0} × {1} px. The card sits inside it; everything round the card is room for your art.", &[n(FILE.0), n(FILE.1)])).into_any_element(),
            facts(vec![
                (t("Canvas").into_owned(), format!("{} × {} px", FILE.0, FILE.1)),
                (t("Card").into_owned(), format!("{} × {} px", CARD.2 - CARD.0, CARD.3 - CARD.1)),
                (t("Card position").into_owned(), span(CARD)),
            ]),
        ],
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
            facts(vec![
                (t("Above the card").into_owned(), format!("{} px", ROOM.0)),
                (t("On each side").into_owned(), format!("{} px", ROOM.1)),
                (t("Below the card").into_owned(), format!("{} px", ROOM.2)),
                (t("Inside the card's edge").into_owned(), format!("{} px", ROOM.3)),
            ]),
            para(crate::ui::tf("The top {0} px and the bottom {1} px are shown as you drew them. The sides between them stretch with the card's height, so keep them plain: put stars and details in the corners, on top and at the foot.", &[n(FIXED.0), n(FIXED.1)])).into_any_element(),
        ],
    ));
    sections.push(section(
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
    sections.push(section(
        t("Light and dark").into_owned(),
        vec![para(t("People see your frame on dark and on light screens. Give the art a dark outline and a lighter edge so it reads on both, and check both in Creator Studio's preview before you publish.")).into_any_element()],
    ));
    sections.push(section(
        t("Do and don't").into_owned(),
        vec![bullets(
            vec![
                t("Details in the corners and on top").into_owned(),
                t("A clear outline, whole 4 px blocks").into_owned(),
                t("Plain sides that can stretch").into_owned(),
                t("Art over the name or the text").into_owned(),
                t("Words, letters or logos").into_owned(),
                t("Single-pixel details: they blur").into_owned(),
            ],
            false,
            Some(&[true, true, true, false, false, false]),
        )],
    ));
    let terms = kit::plain(&t("Reviewers take down a frame that breaks these rules. The <0>Creator Terms</0> apply to every design."));
    sections.push(section(
        t("Review rules").into_owned(),
        vec![
            bullets(
                vec![
                    t("Your own work, or work you hold a clear licence to share.").into_owned(),
                    t("No copied art, including frames and stickers from other apps and games.").into_owned(),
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
            hrow()
                .gap(px(12.))
                .items_center()
                .p(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(tok::card_border())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(*name))
                        .child(para(kit_texts[i].clone()).text_size(px(13.))),
                )
                .child(
                    parts::button(&p, SharedString::from(format!("frame-kit-{i}")), t("Download").into_owned(), Variant::Tonal)
                        .on_click(move |_, _, cx| download(&st, name, cx)),
                ),
        );
    }
    sections.push(section(t("What is in the kit").into_owned(), vec![files.into_any_element()]));

    v_flex()
        .w_full()
        .max_w(px(880.))
        .mx_auto()
        .gap(px(24.))
        .child(crumbs)
        .child(head)
        .children(sections)
        .when(false, |d| d)
        .into_any_element()
}
