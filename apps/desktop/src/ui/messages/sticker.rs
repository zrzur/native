//! `stickers/MessageStickerView.tsx`: a sticker in a message, at most
//! 160 px, with a "Save" button on hover that keeps it among your own
//! (`PUT /users/@me/stickers/from/:message`). A moving sticker shows as a
//! still while motion is turned down (a click plays it); a sticker the
//! server removed shows its name instead (the picture's fallback).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::menus::icons;
use crate::ui::{arg, is_rtl, tf};

/// `stickerUrl(mediaUrl, id, size)`: `{files}/stickers/:id`, the still one
/// with `?size=small`.
pub fn sticker_url(state: &AppState, id: &str, still: bool) -> Option<String> {
    let base = state.config.as_ref().and_then(|c| c.files_url())?;
    let base = format!(
        "{}/stickers/{}",
        base.trim_end_matches('/'),
        zrzur_core::api::seg(id)
    );
    Some(if still {
        format!("{base}?size=small")
    } else {
        base
    })
}

#[derive(Clone, PartialEq)]
enum Saving {
    Idle,
    Busy,
    Saved,
    Failed(String),
}

#[derive(Default)]
struct Ui {
    saving: HashMap<String, Saving>,
    played: HashSet<String>,
}
impl gpui::Global for Ui {}

fn ui(cx: &mut App) -> &mut Ui {
    if !cx.has_global::<Ui>() {
        cx.set_global(Ui::default());
    }
    cx.global_mut::<Ui>()
}

fn saving(cx: &App, message: &str) -> Saving {
    cx.try_global::<Ui>()
        .and_then(|u| u.saving.get(message).cloned())
        .unwrap_or(Saving::Idle)
}

fn set_saving(cx: &mut App, message: &str, s: Saving) {
    ui(cx).saving.insert(message.to_owned(), s);
    cx.refresh_windows();
}

/// `save()`: keep it among your own; "Saved" (or the reason) for 2.5 s.
fn save(state: &Entity<AppState>, message: &str, cx: &mut App) {
    if saving(cx, message) == Saving::Busy {
        return;
    }
    set_saving(cx, message, Saving::Busy);
    let id = message.to_owned();
    let from = message.to_owned();
    super::call(
        state,
        cx,
        // the error arrives as words, so tell "every place is taken" apart here
        move |api| async move {
            match api.save_sticker_from(&from).await {
                Ok(_) => Ok(true),
                Err(e) if e.kind().as_deref() == Some("TooManyStickers") => Ok(false),
                Err(e) => Err(e),
            }
        },
        move |r, cx| {
            let next = match r {
                Ok(true) => Saving::Saved,
                Ok(false) => Saving::Failed(t("All your sticker places are used.").into_owned()),
                Err(_) => Saving::Failed(t("Couldn't save this sticker.").into_owned()),
            };
            set_saving(cx, &id, next);
            let id2 = id.clone();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                cx.update(|cx| set_saving(cx, &id2, Saving::Idle));
            })
            .detach();
        },
    );
}

/// The sticker of message `message`, or nothing when it has none.
pub fn view(
    state: &Entity<AppState>,
    message: &str,
    sticker: Option<&v0::MessageSticker>,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let sticker = sticker?;
    let s = state.read(cx);
    let reduce = crate::ui::kit::motion::reduced(cx);
    let played = cx
        .try_global::<Ui>()
        .is_some_and(|u| u.played.contains(message));
    let still = sticker.animated && reduce && !played;
    let url = sticker_url(s, &sticker.id, still)?;
    let name = sticker.name.clone();
    let label = tf("Sticker: {0}", &[arg(name.clone())]);
    let rtl = is_rtl();
    let removed_bg = p.boxed;
    let removed_fg = p.fg_muted;
    let fallback_label = label.clone();
    let picture = img(SharedString::from(crate::image_cache::fit_shown(
        &url, 160., 160.,
    )))
    .size(px(160.))
    .object_fit(ObjectFit::Contain)
    .with_fallback(move || {
        // `Removed`: the name in a small grey box
        div()
            .w(px(160.))
            .child(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(removed_bg)
                    .text_color(removed_fg)
                    .text_size(px(13.))
                    .italic()
                    .child(fallback_label.clone()),
            )
            .into_any_element()
    });
    let state_now = saving(cx, message);
    let (icon, word) = match state_now {
        Saving::Saved => ("check", t("Saved").into_owned()),
        _ => ("bookmark-simple", t("Save").into_owned()),
    };
    let tip = match &state_now {
        Saving::Saved => t("Saved to your stickers").into_owned(),
        Saving::Failed(why) => why.clone(),
        _ => t("Save sticker").into_owned(),
    };
    let fg = match state_now {
        Saving::Saved => p.success,
        Saving::Failed(_) => p.danger,
        _ => p.fg_primary,
    };
    let pinned = matches!(state_now, Saving::Saved | Saving::Failed(_));
    let group = SharedString::from(format!("sticker:{message}"));
    let (st, mid) = (state.clone(), message.to_owned());
    let accent = p.accent;
    let save_button = crate::ui::kit::hrow()
        .id(SharedString::from(format!("sticker-save:{message}")))
        .absolute()
        .bottom(px(6.))
        .when(!rtl, |d| d.right(px(6.)))
        .when(rtl, |d| d.left(px(6.)))
        .h(px(30.))
        .gap(px(6.))
        .pl(px(10.))
        .pr(px(12.))
        .rounded_full()
        .border_1()
        .border_color(tokens::border_subtle())
        .bg(p.boxed)
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .when(!pinned, |d| {
            d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
        })
        .when(!pinned, |d| {
            d.hover(move |s| s.bg(accent).border_color(accent).text_color(gpui::white()))
        })
        .child(icons::icon(icon, 16., fg))
        .child(word)
        .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            save(&st, &mid, cx);
        });
    let mid2 = message.to_owned();
    Some(
        div()
            .id(SharedString::from(format!("sticker-frame:{message}")))
            .group(group)
            .relative()
            .w(px(160.))
            .my(px(4.))
            // at the start of the message, as files are, in Arabic too
            .when(rtl, |d| d.self_end())
            .when(still, |d| d.cursor_pointer())
            .on_click(move |_, _, cx| {
                if still {
                    ui(cx).played.insert(mid2.clone());
                    cx.refresh_windows();
                }
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(name.clone()))
            .child(picture)
            .child(save_button)
            .into_any_element(),
    )
}
