//! The part of a page's wishes that needs the app (`bridge::Wish`): its
//! boxes for a picture and for sharing, a profile, and what the person's own
//! profile shows while they play. And what the page may be told of the
//! people and the place ([`tell`]). Three calls from `mod.rs`: [`tell`] about
//! once a second, [`fulfil`] for a wish, [`over`] when it ends.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, Entity, ImageFormat, IntoElement, ObjectFit, ParentElement as _,
    PathPromptOptions, Render, Styled as _, StyledImage as _, Subscription, Window, div, img, px,
};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_core::models::Channel;
use zrzur_core::room_activity::RoomActivityKind as Kind;
use zrzur_i18n::t;

use super::bridge::{Box_, Wish};
use super::known::{Account, Came, Facts, Voice};
use super::{Reply, ended, host, later, ui};
use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Hold, Size};

/// A picture the page gets or shows: read up to this, never larger drawn
const READ: u64 = 16 << 20;
const SIDE: u32 = 8192;
/// What goes to a page or into a chat
const GIVEN: usize = 2 << 20;
const WAIT: Duration = Duration::from_secs(10);

// ----------------------------------------------------------- what is known

fn facts(state: &Entity<AppState>, cx: &App) -> Option<Facts> {
    let s = state.read(cx);
    let me = s.store.me.as_deref()?;
    ui(|u| {
        let session = u.session.as_ref().filter(|s| s.kind == Kind::App)?;
        let room = &session.channel;
        let running = super::mine(u)?;
        // nothing of a call elsewhere for the page of a chat
        let call = crate::voice::get(cx).filter(|_| !session.chat);
        let known = &running.app.as_ref()?.known_as;
        // of a private chat the page learns nothing: neither name nor topic
        let (server, topic) = match s.store.channels.get(room)? {
            Channel::TextChannel {
                server,
                description,
                ..
            } => (Some(server.as_str()), description.clone()),
            _ => (None, None),
        };
        let account = s.store.user(me);
        let states = s.store.voice.get(room).filter(|_| !session.chat);
        let voice: BTreeMap<String, Voice> = known
            .iter()
            .filter(|(id, p)| !session.chat && (p.voice || *id == me))
            .filter_map(|(id, p)| {
                let own = call.as_ref().filter(|_| id == me).map(|c| c.read(cx));
                let v = match own {
                    Some(c) => Voice {
                        muted: c.muted(),
                        deaf: c.deafened(),
                    },
                    None => states?.iter().find(|v| &v.id == id).map(|v| Voice {
                        muted: !v.is_publishing,
                        deaf: !v.is_receiving,
                    })?,
                };
                Some((p.id.clone(), v))
            })
            .collect();
        let of = |keep: &dyn Fn(&str) -> bool| {
            known
                .iter()
                .filter(|(id, _)| keep(id))
                .map(|(_, p)| p.id.clone())
                .collect()
        };
        Some(Facts {
            nick: server
                .and_then(|server| s.store.member(server, me))
                .and_then(|m| m.nickname.clone()),
            colour: server
                .and_then(|server| crate::ui::panels::role_colour(s, server, me))
                .map(|c| {
                    let c = gpui::Rgba::from(c);
                    let n = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
                    format!("#{:02x}{:02x}{:02x}", n(c.r), n(c.g), n(c.b))
                }),
            account: account.map(|a| Account {
                username: a.username.clone(),
                name: a.display_name.clone(),
                avatar: a.avatar.as_ref().map(|f| f.id.clone()),
            }),
            rights: super::known::rights(zrzur_core::permissions::channel_permissions(
                &s.store, room,
            )),
            server_name: server
                .and_then(|server| s.store.servers.get(server))
                .map(|s| s.name.clone())
                .unwrap_or_default(),
            topic,
            voice,
            faces: of(&|id| s.store.user(id).is_some_and(|u| u.avatar.is_some())),
        })
    })
}

/// The page hears what changed since the last time. Nothing changed: nothing
/// is done.
pub fn tell(state: &Entity<AppState>, cx: &mut App) {
    let Some(now) = facts(state, cx) else { return };
    let (news, friends) = ui(|u| {
        let b = u.session.as_mut()?.bridge.as_mut()?;
        Some((b.set_facts(now), b.friends_due()))
    })
    .unwrap_or_default();
    if friends {
        ask_friends(state, cx, |b, all| b.friends_news(all));
    }
    if !news.is_empty() {
        later(cx, move || news.iter().for_each(host::post));
    }
}

/// The service names the friends who play it too and allowed it; `then` says
/// what the page hears of it.
fn ask_friends(
    state: &Entity<AppState>,
    cx: &mut App,
    then: impl FnOnce(&mut super::bridge::Bridge, Option<Vec<super::bridge::Person>>) -> Vec<Value>
    + 'static,
) {
    let here = ui(|u| {
        u.session
            .as_ref()
            .map(|s| (u.turn, s.channel.clone(), s.id.clone()))
    });
    let (Some(api), Some((turn, room, session)), Some((app, _))) =
        (state.read(cx).api.clone(), here, running())
    else {
        return;
    };
    cx.spawn(async move |cx| {
        let got =
            crate::runtime::run(async move { api.room_app_friends(&room, &app, &session).await })
                .await;
        let all = got.ok().and_then(Result::ok).map(|l| {
            l.friends
                .into_iter()
                .map(|f| super::bridge::Person {
                    id: f.id,
                    name: f.name,
                })
                .collect()
        });
        let news = ui(|u| {
            Some(then(
                u.session
                    .as_mut()
                    .filter(|_| u.turn == turn)?
                    .bridge
                    .as_mut()?,
                all,
            ))
        })
        .unwrap_or_default();
        let _ = cx.update(|cx| later(cx, move || news.iter().for_each(host::post)));
    })
    .detach();
}

/// The activity ended here: the profile shows nothing of it any more.
pub fn over(cx: &mut App) {
    show(None, cx);
}

fn show(value: Option<Value>, cx: &mut App) {
    if let Some(a) = crate::overlay::activity::get(cx) {
        a.update(cx, |a, cx| a.set_room_app(value, cx));
    }
}

// ------------------------------------------------------------- the wishes

/// Does it, and answers the page whatever comes of it.
pub fn fulfil(state: &Entity<AppState>, turn: u64, nonce: String, wish: Wish, cx: &mut App) {
    let cmd = wish.cmd();
    match wish {
        Wish::Show(playing) => {
            let Some((app, name)) = running() else { return };
            let said = playing.as_ref().map(|p| p.answer(&app, &name));
            // whether it is shown at all is the person's own setting, and
            // not told
            show(playing.map(|p| p.shown(&app, &name)), cx);
            answer(turn, cmd, &nonce, Ok(said.unwrap_or(Value::Null)), cx);
        }
        Wish::Profile { person } => {
            let user = ui(|u| {
                let known = &super::mine(u)?.app.as_ref()?.known_as;
                known
                    .iter()
                    .find(|(_, p)| p.id == person)
                    .map(|(id, _)| id.clone())
            });
            let opened = user.is_some();
            if let (Some(user), Some(main)) = (user, crate::parity::popout::window_of_call(cx)) {
                let room =
                    ui(|u| u.session.as_ref().map(|s| s.channel.clone())).unwrap_or_default();
                let server = super::view::server_of(state.read(cx), &room);
                let st = state.clone();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, window, cx| {
                        crate::ui::profile::open(window, cx, &st, &user, server)
                    });
                });
            }
            // nobody says no to a profile: every one counts
            ui(|u| {
                let kept = u.session.as_mut().and_then(|s| {
                    s.bridge.as_mut().map(|b| {
                        (s.id.clone(), {
                            b.closed(Box_::Profile, true);
                            b.refused
                        })
                    })
                });
                u.refused = kept.or(u.refused.take());
            });
            answer(turn, cmd, &nonce, Ok(json!({"opened": opened})), cx);
        }
        Wish::Picture => {
            let (mut reply, chosen) = Reply::new();
            if let Some(main) = crate::parity::popout::window_of_call(cx) {
                let _ = main.update(cx, |_, window, cx| {
                    reply.shown();
                    let view = cx.new(|cx| Choose {
                        reply,
                        hold: Hold::default(),
                        busy: false,
                        failed: false,
                        _over: super::close_when_over(window, cx),
                    });
                    frame::open(window, cx, Size::Md, false, view);
                });
            }
            cx.spawn(async move |cx| {
                let Some(picture) = ended(turn, Box_::Picture, chosen).await else {
                    return;
                };
                let said = match picture {
                    Some(p) => Ok(json!({"image_url": p.url()})),
                    None => Err("No picture was chosen"),
                };
                let _ = cx.update(|cx| answer(turn, cmd, &nonce, said, cx));
            })
            .detach();
        }
        Wish::Moment { url } => {
            let state = state.clone();
            cx.spawn(async move |cx| {
                let picture = picture_of(&url, cx).await;
                let (reply, sent) = Reply::new();
                let there = picture.is_some();
                // the page may have gone, or be out of sight, meanwhile
                if let Some(p) = picture.filter(|_| ui(|u| u.turn == turn) && host::may_ask()) {
                    let _ = cx.update(|cx| share(&state, t("Share this picture").into_owned(), None, Ok(p), reply, cx));
                } else {
                    drop(reply);
                }
                let Some(sent) = ended(turn, Box_::Share, sent).await else { return };
                let said = match (there, sent) {
                    (false, _) => Err("This picture can't be shared: use a path of your own address (PNG, JPEG, WebP or GIF, up to 16 MB)"),
                    (_, None) => Err("The person didn't share it"),
                    (_, Some(())) => Ok(Value::Null),
                };
                let _ = cx.update(|cx| answer(turn, cmd, &nonce, said, cx));
            })
            .detach();
        }
        Wish::Friends => ask_friends(state, cx, move |b, all| {
            b.friends_told(&nonce, all).into_iter().collect()
        }),
        Wish::Share { words, came, link } => {
            let (reply, sent) = Reply::new();
            share(
                state,
                t("Invite to the activity").into_owned(),
                words,
                Err((came, link)),
                reply,
                cx,
            );
            cx.spawn(async move |cx| {
                let Some(sent) = ended(turn, Box_::Share, sent).await else {
                    return;
                };
                let did = sent.is_some();
                let _ = cx.update(|cx| {
                    answer(
                        turn,
                        cmd,
                        &nonce,
                        Ok(json!({"success": did, "didCopyLink": false, "didSendMessage": did})),
                        cx,
                    )
                });
            })
            .detach();
        }
    }
}

fn answer(turn: u64, cmd: &'static str, nonce: &str, said: Result<Value, &str>, cx: &mut App) {
    let v = ui(|u| {
        u.session
            .as_mut()
            .filter(|_| u.turn == turn)?
            .bridge
            .as_mut()?
            .answer(cmd, nonce, said)
    });
    if let Some(v) = v {
        later(cx, move || host::post(&v));
    }
}

/// The bot of the activity and its name
fn running() -> Option<(String, String)> {
    ui(|u| {
        let app = super::mine(u)?.app.as_ref()?;
        Some((app.app_id.clone(), app.name.clone()))
    })
}

/// The box where the person chooses who gets it: the picture with its words,
/// or the activity's own link after them.
fn share(
    state: &Entity<AppState>,
    title: String,
    words: Option<String>,
    what: Result<Picture, (Came, Option<String>)>,
    reply: Reply<()>,
    cx: &mut App,
) {
    // `anywhere`: it opens where the person who gets it is, not in this room
    let (picture, link, anywhere) = match what {
        Ok(p) => (Some(p), None, false),
        Err((came, made)) => {
            let here = made
                .is_none()
                .then(|| super::invite::link_here(cx, state, &came))
                .flatten();
            let anywhere = here.is_none();
            match here.or_else(|| super::invite::link_anywhere(&came, made)) {
                Some(link) => (None, Some(link), anywhere),
                None => return,
            }
        }
    };
    if let Some(main) = crate::parity::popout::window_of_call(cx) {
        let state = state.clone();
        let more = crate::ui::modals::message::SendMore {
            title,
            words,
            by: running().map(|r| r.1),
            link,
            anywhere,
            picture: picture.map(|p| (p.bytes, p.kind)),
        };
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                crate::ui::modals::message::open_send_more(window, cx, &state, more, reply)
            });
        });
    }
}

// ----------------------------------------------------------------- pictures

/// A picture as it leaves the app: made anew, so nothing hidden in the file
/// (where it was taken, by what) goes with it
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub bytes: Arc<Vec<u8>>,
    pub kind: ImageFormat,
}

impl Picture {
    fn url(&self) -> String {
        let kind = if self.kind == ImageFormat::Png {
            "png"
        } else {
            "jpeg"
        };
        format!(
            "data:image/{kind};base64,{}",
            crate::overlay::ws::base64(&self.bytes)
        )
    }
}

/// Reads PNG, JPEG, WebP and GIF (its first picture) by what is in them, not
/// by their name; none: not one of them, too large or broken.
fn made_anew(bytes: &[u8]) -> Option<Picture> {
    use image::ImageDecoder as _;
    let kind = image::guess_format(bytes).ok()?;
    if !matches!(
        kind,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Gif
    ) {
        return None;
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), kind);
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(SIDE), Some(SIDE));
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    let clear = picture.color().has_alpha();
    for side in [1920, 1280, 800] {
        if picture.width().max(picture.height()) > side {
            picture = picture.resize(side, side, image::imageops::FilterType::Triangle);
        }
        let mut out = Cursor::new(vec![]);
        let kind = if clear {
            picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
            ImageFormat::Png
        } else {
            image::DynamicImage::from(picture.to_rgb8())
                .write_to(&mut out, image::ImageFormat::Jpeg)
                .ok()?;
            ImageFormat::Jpeg
        };
        if out.get_ref().len() <= GIVEN {
            return Some(Picture {
                bytes: Arc::new(out.into_inner()),
                kind,
            });
        }
    }
    None
}

/// The address of a picture the page names, if it is in its own place: never
/// another site, never one of the service's own paths.
fn own_address(url: &str, base: &str) -> Option<url::Url> {
    let base = url::Url::parse(base).ok()?.join("/").ok()?;
    let to = base.join(url).ok()?;
    // "%2ezrzur" and the like are read as the service would
    let path = to
        .path()
        .to_ascii_lowercase()
        .replace("%2e", ".")
        .replace("%2f", "/")
        .replace("%7a", "z")
        .replace("%5a", "z");
    let inside =
        to.origin() == base.origin() && to.username().is_empty() && to.password().is_none();
    (inside && !path.contains("/.zrzur")).then_some(to)
}

fn from_data(url: &str) -> Option<Vec<u8>> {
    let (head, text) = url.strip_prefix("data:image/")?.split_once(',')?;
    if !head.ends_with(";base64") {
        return None;
    }
    let (mut out, mut bits, mut n) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, n) = (bits << 6 | u32::from(six), n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// The picture a page wants to share: small in the message itself, or from
/// its own address, asked for with the person's seat in the activity.
async fn picture_of(url: &str, cx: &mut gpui::AsyncApp) -> Option<Picture> {
    let bytes = if url.starts_with("data:") {
        from_data(url)?
    } else {
        let (base, seat) = seat().await?;
        let to = own_address(url, &base)?;
        crate::runtime::run(async move {
            tokio::time::timeout(WAIT, crate::runtime::activity_picture(to, seat, WAIT, READ))
                .await
                .ok()?
        })
        .await
        .ok()??
    };
    cx.background_executor()
        .spawn(async move { made_anew(&bytes) })
        .await
}

/// Where the page is, and its cookies there, both as the engine says
async fn seat() -> Option<(String, String)> {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{GetCookiesCompletedHandler, take_pwstr};
    use windows_core::{HSTRING, Interface as _, PWSTR};
    let (tell, got) = futures::channel::oneshot::channel();
    let base = {
        let core = host::core()?;
        let mut at = PWSTR::null();
        unsafe { core.Source(&mut at) }.ok()?;
        let base = take_pwstr(at);
        let list = GetCookiesCompletedHandler::create(Box::new(move |_, list| {
            let mut out = vec![];
            if let Some(list) = list {
                let mut n = 0;
                unsafe { list.Count(&mut n) }?;
                for i in 0..n.min(50) {
                    let cookie = unsafe { list.GetValueAtIndex(i) }?;
                    let (mut name, mut value) = (PWSTR::null(), PWSTR::null());
                    unsafe { cookie.Name(&mut name) }?;
                    unsafe { cookie.Value(&mut value) }?;
                    out.push(format!("{}={}", take_pwstr(name), take_pwstr(value)));
                }
            }
            let _ = tell.send(out.join("; "));
            Ok(())
        }));
        unsafe {
            core.cast::<ICoreWebView2_2>()
                .ok()?
                .CookieManager()
                .ok()?
                .GetCookies(&HSTRING::from(base.as_str()), &list)
        }
        .ok()?;
        base
    };
    Some((base, got.await.ok()?))
}

/// "Choose a picture for the activity"
struct Choose {
    reply: Reply<Picture>,
    hold: Hold,
    busy: bool,
    failed: bool,
    _over: Option<Subscription>,
}

impl Choose {
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.failed = false;
        cx.notify();
        let files = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = files
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|p| p.into_iter().next());
            let none = path.is_none();
            let picture = match path {
                Some(path) => {
                    cx.background_executor()
                        .spawn(async move {
                            use std::io::Read as _;
                            let mut bytes = vec![];
                            std::fs::File::open(path)
                                .ok()?
                                .take(READ + 1)
                                .read_to_end(&mut bytes)
                                .ok()?;
                            if bytes.len() as u64 > READ {
                                None
                            } else {
                                made_anew(&bytes)
                            }
                        })
                        .await
                }
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match picture {
                    Some(p) => {
                        this.reply.yes(p);
                        frame::close(window, cx);
                    }
                    None => this.failed = !none,
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Choose {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.weak_entity();
        let name = running().map(|r| r.1).unwrap_or_default();
        let mut body = v_flex().gap(px(12.)).child(crate::ui::dir_text::says(t(
            "The activity and everybody in it can see this picture.",
        )));
        if self.failed {
            body = body.child(div().text_size(px(14.)).text_color(tok::danger()).child(
                t("This file doesn't work. Use a PNG, JPEG, WebP or GIF up to 16 MB.").into_owned(),
            ));
        }
        Frame::new("activity-picture")
            .held(Some(&self.hold))
            .title(zrzur_i18n::t_args(
                "Choose a picture for {0}?",
                &[("0", name.into())],
            ))
            .disabled(self.busy)
            .action(Action::cancel())
            .action(
                Action::new(t("Choose a picture").into_owned())
                    .variant(ActionVariant::Primary)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.choose(window, cx));
                    }),
            )
            .child(body)
    }
}

/// The picture as the box shows it before it is sent
pub fn preview(
    bytes: &Arc<Vec<u8>>,
    kind: ImageFormat,
) -> (Arc<gpui::Image>, fn(Arc<gpui::Image>) -> gpui::AnyElement) {
    (
        Arc::new(gpui::Image::from_bytes(kind, bytes.to_vec())),
        |i| {
            img(i)
                .w_full()
                .h(px(200.))
                .rounded(px(10.))
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, clear: bool) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        let p = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([x as u8, y as u8, 90, if clear { 90 } else { 255 }])
        });
        let p = image::DynamicImage::from(p);
        let p = if clear {
            p
        } else {
            image::DynamicImage::from(p.to_rgb8())
        };
        p.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_is_made_anew_and_never_large() {
        let mut file = png(64, 32, false);
        file.extend_from_slice(b"<script>hidden words</script>");
        let p = made_anew(&file).unwrap();
        assert_eq!(p.kind, ImageFormat::Jpeg);
        assert!(!p.bytes.windows(6).any(|w| w == b"hidden"));
        assert!(p.url().starts_with("data:image/jpeg;base64,/9j/"));
        // what it gives is a picture again, from the page's side too
        assert_eq!(from_data(&p.url()).unwrap(), *p.bytes);
        assert_eq!(
            made_anew(&png(3000, 10, true))
                .map(|p| (p.kind, image::load_from_memory(&p.bytes).unwrap().width())),
            Some((ImageFormat::Png, 1920))
        );
        for bad in [
            &b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..],
            b"",
            b"BM",
            b"\x89PNG\r\n\x1a\nxx",
            b"%PDF-1.7",
        ] {
            assert!(made_anew(bad).is_none());
        }
        assert!(
            made_anew(&png(SIDE + 1, 1, false)).is_none(),
            "larger than a screen ever is"
        );
    }

    #[test]
    fn a_moment_comes_from_the_page_itself() {
        let base = "https://01k.play.example/.zrzur/start?t=1";
        let at = |u: &str| own_address(u, base).map(|u| u.to_string());
        assert_eq!(
            at("/shots/1.png?x=2").as_deref(),
            Some("https://01k.play.example/shots/1.png?x=2")
        );
        assert_eq!(
            at("shots/1.png").as_deref(),
            Some("https://01k.play.example/shots/1.png")
        );
        assert_eq!(
            at("https://01k.play.example/a.png").as_deref(),
            Some("https://01k.play.example/a.png")
        );
        for bad in [
            "https://evil.example/a.png",
            "//evil.example/a.png",
            "http://01k.play.example/a.png",
            "https://01k.play.example:8443/a.png",
            "https://a:b@01k.play.example/a.png",
            "file:///c:/a.png",
            "/.zrzur/start",
            "/a/../.zrzur/jwks",
            "/%2ezrzur/start",
            "/.%7Arzur/start",
            "javascript:alert(1)",
            "http://127.0.0.1/a.png",
            "/x/%2e%2e/.ZRZUR/x",
        ] {
            assert!(at(bad).is_none(), "{bad}");
        }
        for bad in [
            "data:image/png,xx",
            "data:text/html;base64,PGI+",
            "data:image/png;base64,a b",
            "data:",
        ] {
            assert!(from_data(bad).is_none(), "{bad}");
        }
    }
}
