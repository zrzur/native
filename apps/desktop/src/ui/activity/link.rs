//! A page asks to open an address in the person's browser. The app always
//! asks first, in its own box with the whole address: nothing of the app is
//! ever done by such a link (no invite, sign-in, gift or bot), saved sites
//! count for nothing, and our own sites are not opened at all.

use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, px,
};
use gpui_component::v_flex;
use url::{Host, Url};
use zrzur_i18n::t;

use super::Reply;
use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Hold, Size};
use crate::ui::{chat::tokens, frame::tok};
use zrzur_logic::common::link_safety as safety;

/// What the box may show, or nothing. `ours`: the addresses this app uses.
fn allowed(url: &str, ours: &[String]) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || !safety::is_openable_url(url.as_str())
    {
        return None;
    }
    let Some(Host::Domain(host)) = url.host() else {
        return None;
    };
    let host = host.trim_end_matches('.').to_lowercase();
    let below =
        |site: &str| host == site || host.strip_suffix(site).is_some_and(|r| r.ends_with('.'));
    let own = ["zrzur.com", "zrzur.cc", "localhost"]
        .into_iter()
        .any(below)
        || ours
            .iter()
            .filter_map(|a| Url::parse(a).ok()?.host_str().map(str::to_lowercase))
            .any(|h| below(&h));
    (!own).then_some(url)
}

/// Asks the person; yes once they pressed "Continue".
pub fn ask(state: &Entity<AppState>, url: &str, mut reply: Reply<()>, cx: &mut App) {
    let config = state.read(cx).config.clone();
    let mut ours = vec![crate::ui::modals::app_origin()];
    ours.extend(
        config
            .as_ref()
            .and_then(|c| c.files_url())
            .map(|u| u.to_string()),
    );
    if let (Some(url), Some(main)) = (
        allowed(url, &ours),
        crate::parity::popout::window_of_call(cx),
    ) {
        // closed in any other way: the view goes, and `tell` with it
        let _ = main.update(cx, |_, window, cx| {
            reply.shown();
            let view = cx.new(|cx| Ask {
                url,
                reply,
                hold: Hold::default(),
                _over: super::close_when_over(window, cx),
            });
            frame::open(window, cx, Size::Md, false, view);
        });
    }
}

struct Ask {
    url: Url,
    reply: Reply<()>,
    hold: Hold,
    _over: Option<gpui::Subscription>,
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.weak_entity();
        let address = v_flex()
            .gap(px(2.))
            .py(px(12.))
            .px(px(14.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tokens::box_border())
            .bg(tokens::box_bg())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(self.url.host_str().unwrap_or_default().to_owned()),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(tok::fg_muted())
                    .child(self.url.to_string()),
            );
        Frame::new("activity-link")
            .held(Some(&self.hold))
            .title(t("Open this address in your browser?").into_owned())
            .action(Action::cancel())
            .action(
                Action::new(t("Continue").into_owned())
                    .variant(ActionVariant::Primary)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| {
                            cx.open_url(this.url.as_str());
                            this.reply.yes(());
                        });
                        frame::close(window, cx);
                    }),
            )
            .child(
                v_flex()
                    .gap(px(12.))
                    .child(address)
                    .child(crate::ui::dir_text::says(t(
                        "The activity asks for this, not Zrzur.",
                    ))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_strange_sites() {
        let ours = [
            "https://chat.example".to_owned(),
            "https://files.example/x".to_owned(),
        ];
        for good in [
            "https://a.example/b?c#d",
            "http://notzrzur.com/",
            "https://www.youtube.com/watch?v=1",
        ] {
            assert!(allowed(good, &ours).is_some(), "{good}");
        }
        for bad in [
            "https://zrzur.com/login/voice?code=1",
            "https://app.zrzur.com/invite/x",
            "https://zrzur.com./gift/x",
            "https://zrzur.cc/abc",
            "https://chat.example/bot/1",
            "https://sub.chat.example/",
            "https://files.example/",
            "http://localhost:3000/",
            "http://draw.localhost/",
            "http://127.0.0.1/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://2130706433/",
            "zrzur://invite/x",
            "javascript:alert(1)",
            "file:///c:/",
            "https://zrzur.com@evil.example/",
            "https://a:b@c.example/",
            "",
        ] {
            assert!(allowed(bad, &ours).is_none(), "{bad}");
        }
    }
}
