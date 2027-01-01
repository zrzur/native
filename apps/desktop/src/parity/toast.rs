//! Message notifications as Windows toasts the way Discord's desktop app
//! shows them: the sender's picture, a click opens the conversation, and a
//! reply box sends a message to it without opening the app. The rules for
//! *whether* to notify (muted channels and servers, Do not disturb, the
//! open conversation, streamer mode) stay in `logic::notifications`; this
//! only shows what it decided. The taskbar button flashes while the window
//! is in the background (taskbar.rs).
//!
//! A Mac's are in `toast/mac.rs`.
//!
//! Other systems, or when the toast cannot be shown, fall back to the plain
//! notification of `notify.rs`.

use std::sync::{Mutex, OnceLock};

use futures::StreamExt as _;
use gpui::{AnyWindowHandle, App, AsyncApp, Entity};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};

use crate::state::{AppState, Route};

#[cfg(target_os = "macos")]
mod mac;

/// What the person did with a toast (from Windows' thread to the app's)
#[derive(Clone, Debug, PartialEq)]
pub enum Activation {
    Open(String),
    Reply(String, String),
    /// (fixU) a ringing call's toast: Answer / Decline
    Answer(String),
    Decline(String),
}

static SENDER: OnceLock<futures::channel::mpsc::UnboundedSender<Activation>> = OnceLock::new();

/// Activations from before the window was up (a toast that started Zrzur),
/// and the last one handed on (both Windows paths may report one click)
static WAITING: Mutex<(Vec<Activation>, Option<(Activation, std::time::Instant)>)> =
    Mutex::new((Vec::new(), None));

/// Hands a toast's activation to the app: now, or once the window is up.
/// The same activation twice within 2 s is one click.
pub fn deliver(action: Activation) {
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if w.1.as_ref().is_some_and(|(last, at)| {
        *last == action && at.elapsed() < std::time::Duration::from_secs(2)
    }) {
        return;
    }
    w.1 = Some((action.clone(), std::time::Instant::now()));
    match SENDER.get() {
        Some(tx) => drop(tx.unbounded_send(action)),
        None => w.0.push(action),
    }
}

/// One toast to show
struct Toast {
    title: String,
    body: String,
    channel: String,
    avatar: Option<String>,
    reply: bool,
}

/// Reads the arguments a toast comes back with: `open|<channel>` (the toast
/// itself), `reply|<channel>` (the reply box's button), or a call toast's
/// `answer|<channel>` / `decline|<channel>`.
pub fn parse_arguments(arguments: &str, reply: Option<String>) -> Option<Activation> {
    let (kind, channel) = arguments.split_once('|')?;
    if channel.is_empty() || !channel.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    match kind {
        "open" => Some(Activation::Open(channel.to_owned())),
        "answer" => Some(Activation::Answer(channel.to_owned())),
        "decline" => Some(Activation::Decline(channel.to_owned())),
        "reply" => {
            let text = reply?.trim().to_owned();
            (!text.is_empty()).then(|| Activation::Reply(channel.to_owned(), text))
        }
        _ => None,
    }
}

/// After the window opened: carry out what the person does with a toast.
pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    #[cfg(target_os = "macos")]
    mac::start();
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Activation>();
    {
        let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        for action in w.0.drain(..) {
            let _ = tx.unbounded_send(action);
        }
        let _ = SENDER.set(tx);
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(action) = rx.next().await {
            cx.update(|cx| act(&state, window, action, cx));
        }
    })
    .detach();
}

fn act(state: &Entity<AppState>, window: AnyWindowHandle, action: Activation, cx: &mut App) {
    match action {
        Activation::Open(channel) => {
            crate::desktop::tray::show(window, cx);
            if !open(state, &channel, cx) {
                // a toast that started Zrzur: the conversation once the
                // account has loaded
                let state = state.clone();
                cx.spawn(async move |cx: &mut AsyncApp| {
                    for _ in 0..60 {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(500))
                            .await;
                        if cx.update(|cx| open(&state, &channel, cx)) {
                            break;
                        }
                    }
                })
                .detach();
            }
        }
        Activation::Reply(channel, text) => {
            let allowed = can(&state.read(cx).store, &channel, Permission::SendMessage);
            if allowed {
                state.update(cx, |s, cx| s.send_message(&channel, &text, Vec::new(), cx));
            }
        }
        // (fixU) only while it still rings here (a late click on an old
        // toast does nothing)
        Activation::Answer(channel) => {
            if crate::voice::get(cx)
                .is_some_and(|v| v.read(cx).rings.iter().any(|r| r.channel == channel))
            {
                crate::desktop::tray::show(window, cx);
                crate::voice::accept_ring(state, &channel, cx);
                state.update(cx, |s, cx| s.navigate(Route::Conversation(channel), cx));
            }
        }
        Activation::Decline(channel) => crate::voice::decline_ring(state, &channel, cx),
    }
}

/// (fixU) A ringing call's toast (`CallRinging`'s system notification):
/// who calls, with Answer and Decline; it stays until the ring ends
/// ([`keep_call_toasts`]). The app plays its own ringtone, so the toast is
/// silent.
pub fn show_call(channel: &str, title: String, body: String, avatar: Option<String>) {
    if crate::ui::hide_all::on() {
        return;
    }
    let toast = Toast {
        title,
        body,
        channel: channel.to_owned(),
        avatar,
        reply: false,
    };
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            match imp::show_call(&toast) {
                Ok(()) => return,
                Err(e) => log::warn!("call toast not shown ({e}); plain notification instead"),
            }
        }
        #[cfg(target_os = "macos")]
        match mac::show_call(&toast) {
            Ok(()) => return,
            Err(e) => log::warn!("call notification not shown ({e}); the plain one instead"),
        }
        #[cfg(target_os = "linux")]
        {
            linux::show(&toast);
            return;
        }
        #[allow(unreachable_code)]
        crate::notify::show(toast.title, toast.body);
    });
}

/// (fixU) Call toasts whose ring ended are taken away; `ringing` are the
/// channels still ringing
pub fn keep_call_toasts(ringing: &[String]) {
    #[cfg(windows)]
    imp::keep_calls(ringing);
    #[cfg(target_os = "macos")]
    mac::keep_calls(ringing);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = ringing;
}

/// (fixU) A call toast's XML: on screen until answered (`incomingCall`),
/// silent (the app rings), Decline and Accept as the in-app card
fn call_xml(t: &Toast, picture: Option<&std::path::Path>) -> String {
    use zrzur_i18n::t as tr;
    let image = picture
        .map(|p| {
            let src = format!("file:///{}", p.to_string_lossy().replace('\\', "/"));
            format!(
                r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#,
                xml_escape(&src)
            )
        })
        .unwrap_or_default();
    let ch = xml_escape(&t.channel);
    format!(
        r#"<toast launch="open|{ch}" activationType="foreground" scenario="incomingCall" useButtonStyle="true"><visual><binding template="ToastGeneric"><text hint-maxLines="1">{}</text><text>{}</text>{}</binding></visual><actions><action content="{}" arguments="decline|{ch}" activationType="foreground" hint-buttonStyle="Critical"/><action content="{}" arguments="answer|{ch}" activationType="foreground" hint-buttonStyle="Success"/></actions><audio silent="true"/></toast>"#,
        xml_escape(&t.title),
        xml_escape(&t.body),
        image,
        // the in-app card's words and order ("Answer" is a question's
        // answer in some languages); Windows marks the last one
        xml_escape(&tr("Decline")),
        xml_escape(&tr("Accept")),
    )
}

/// Opens the conversation; false while it is not known yet.
fn open(state: &Entity<AppState>, channel: &str, cx: &mut App) -> bool {
    let route = match state.read(cx).store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Route::Channel {
            server: server.clone(),
            channel: channel.to_owned(),
        },
        Some(_) => Route::Conversation(channel.to_owned()),
        None => return false,
    };
    state.update(cx, |s, cx| {
        if s.settings.is_some() {
            s.close_settings(cx);
        }
        s.navigate(route, cx)
    });
    true
}

/// Shows the notification for `message` (`title` and `body` from
/// `logic::notifications::for_message`), and flashes the taskbar button.
pub fn show(state: &AppState, title: String, body: String, message: &v0::Message) {
    if crate::ui::hide_all::on() {
        return;
    }
    super::taskbar::flash();
    let server = match state.store.channels.get(&message.channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let streamer = crate::ui::voice::streamer::on();
    // only pictures on the instance's own file server (a bot's masquerade
    // picture can be any address: fetching it would tell that site about you)
    let avatar = if streamer
        || message
            .masquerade
            .as_ref()
            .is_some_and(|m| m.avatar.is_some())
    {
        None
    } else {
        // a webhook's own picture (our file server) or its default face
        crate::ui::avatar::message_avatar(state, message, server.as_deref())
    };
    let toast = Toast {
        title,
        body,
        channel: message.channel.clone(),
        avatar,
        reply: can(&state.store, &message.channel, Permission::SendMessage),
    };
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            match imp::show(&toast) {
                Ok(()) => return,
                Err(e) => log::warn!("toast not shown ({e}); plain notification instead"),
            }
        }
        #[cfg(target_os = "macos")]
        match mac::show(&toast) {
            Ok(()) => return,
            Err(e) => log::warn!("notification not shown ({e}); the plain one instead"),
        }
        // (lane xplat) Linux: picture and click-to-open, no reply box
        #[cfg(target_os = "linux")]
        {
            linux::show(&toast);
            return;
        }
        #[allow(unreachable_code)]
        crate::notify::show(toast.title, toast.body);
    });
}

/// (dev command `toast-test <channel>`) a toast for that conversation
#[cfg(windows)]
pub fn show_test(channel: &str) {
    let toast = Toast {
        title: "Zrzur".into(),
        body: "Toast activation test".into(),
        channel: channel.to_owned(),
        avatar: None,
        reply: true,
    };
    if let Err(e) = imp::show(&toast) {
        log::warn!("toast-test: {e}");
    }
}

/// `&`, `<`, `>`, quotes: the text goes into the toast's XML
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // control characters are not allowed in XML 1.0
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The toast's XML
fn xml(t: &Toast, picture: Option<&std::path::Path>) -> String {
    use zrzur_i18n::t as tr;
    let image = picture
        .map(|p| {
            let src = format!("file:///{}", p.to_string_lossy().replace('\\', "/"));
            format!(
                r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#,
                xml_escape(&src)
            )
        })
        .unwrap_or_default();
    let actions = if t.reply {
        format!(
            r#"<actions><input id="reply" type="text" placeHolderContent="{}"/><action content="{}" arguments="reply|{}" hint-inputId="reply" activationType="foreground"/></actions>"#,
            xml_escape(&tr("Reply")),
            xml_escape(&tr("Send")),
            xml_escape(&t.channel),
        )
    } else {
        String::new()
    };
    format!(
        r#"<toast launch="open|{}" activationType="foreground"><visual><binding template="ToastGeneric"><text hint-maxLines="1">{}</text><text>{}</text>{}</binding></visual>{}</toast>"#,
        xml_escape(&t.channel),
        xml_escape(&t.title),
        xml_escape(&t.body),
        image,
        actions,
    )
}

/// The sender's picture as a small PNG on disk (toasts read files), kept
/// by its address so a second message does not fetch it again.
fn picture(url: &str) -> Option<std::path::PathBuf> {
    let dir = crate::session::data_dir().join("notification-pictures");
    // (secfix) named by SHA-256 of the address: another address cannot be
    // made to land on (and swap) a cached picture
    use sha2::Digest as _;
    let hash: String = sha2::Sha256::digest(url.as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect();
    let path = dir.join(format!("{hash}.png"));
    if path.exists() {
        return Some(path);
    }
    let bytes: Vec<u8> = if url.starts_with("https://") || url.starts_with("http://") {
        let small = crate::ui::avatar::at_display_size(url, 48.);
        // (secfix) the shared capped client: same-origin redirects, TLS,
        // a small picture only (4 MiB, also without a Content-Length)
        let fetch = async move {
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                zrzur_core::net_policy::get_capped(&small, 4 * 1024 * 1024),
            )
            .await
            .ok()?
            .ok()
        };
        crate::runtime::runtime().block_on(fetch)?
    } else {
        use gpui::AssetSource as _;
        crate::assets::Assets.load(url).ok().flatten()?.into_owned()
    };
    // (secfix) decoded within limits: a sender's picture, never a huge one
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let image = image.resize_to_fill(96, 96, image::imageops::FilterType::Triangle);
    std::fs::create_dir_all(&dir).ok()?;
    // keep the folder small: start over past a few hundred pictures
    if std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0) > 300 {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
    }
    image
        .save_with_format(&path, image::ImageFormat::Png)
        .ok()?;
    Some(path)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::{IReference, TypedEventHandler};
    use windows::UI::Notifications::{
        ToastActivatedEventArgs, ToastNotification, ToastNotificationManager,
    };
    use windows::core::{HSTRING, IInspectable, Interface as _};

    /// Toasts stay alive while they can still be clicked in the Action
    /// Center: their click handler lives with them
    static ALIVE: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

    fn reply_text(args: &ToastActivatedEventArgs) -> Option<String> {
        let input = args.UserInput().ok()?;
        let value = input.Lookup(&HSTRING::from("reply")).ok()?;
        let text = value.cast::<IReference<HSTRING>>().ok()?.Value().ok()?;
        Some(text.to_string_lossy())
    }

    pub(super) fn show(t: &Toast) -> windows::core::Result<()> {
        let picture = t.avatar.as_deref().and_then(picture);
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml(t, picture.as_deref())))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            |_, args| {
                if let Ok(args) = args.ok().and_then(|a| a.cast::<ToastActivatedEventArgs>()) {
                    let arguments = args
                        .Arguments()
                        .map(|a| a.to_string_lossy())
                        .unwrap_or_default();
                    if let Some(action) = parse_arguments(&arguments, reply_text(&args)) {
                        deliver(action);
                    }
                }
                Ok(())
            },
        ))?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
            crate::platform::identity::APP_ID,
        ))?;
        notifier.Show(&toast)?;
        if let Ok(mut alive) = ALIVE.lock() {
            alive.push(toast);
            let extra = alive.len().saturating_sub(20);
            alive.drain(..extra);
        }
        Ok(())
    }

    /// (fixU) The call toasts on screen, by channel
    static CALLS: Mutex<Vec<(String, ToastNotification)>> = Mutex::new(Vec::new());

    pub(super) fn show_call(t: &Toast) -> windows::core::Result<()> {
        let picture = t.avatar.as_deref().and_then(picture);
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(call_xml(t, picture.as_deref())))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        // one toast per call: a second ring replaces the first
        toast.SetTag(&HSTRING::from(format!("call-{}", t.channel)))?;
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            |_, args| {
                if let Ok(args) = args.ok().and_then(|a| a.cast::<ToastActivatedEventArgs>()) {
                    let arguments = args
                        .Arguments()
                        .map(|a| a.to_string_lossy())
                        .unwrap_or_default();
                    if let Some(action) = parse_arguments(&arguments, None) {
                        deliver(action);
                    }
                }
                Ok(())
            },
        ))?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
            crate::platform::identity::APP_ID,
        ))?;
        notifier.Show(&toast)?;
        if let Ok(mut calls) = CALLS.lock() {
            calls.retain(|(c, _)| *c != t.channel);
            calls.push((t.channel.clone(), toast));
        }
        Ok(())
    }

    pub(super) fn keep_calls(ringing: &[String]) {
        let gone: Vec<ToastNotification> = match CALLS.lock() {
            Ok(mut calls) if calls.iter().any(|(c, _)| !ringing.contains(c)) => {
                let (gone, keep): (Vec<_>, Vec<_>) =
                    calls.drain(..).partition(|(c, _)| !ringing.contains(c));
                *calls = keep;
                gone.into_iter().map(|(_, t)| t).collect()
            }
            _ => return,
        };
        let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
            crate::platform::identity::APP_ID,
        )) else {
            return;
        };
        for toast in gone {
            let _ = notifier.Hide(&toast);
        }
    }
}

/// (lane xplat) Linux: a freedesktop notification (notify-rust over
/// D-Bus) with the sender's picture; clicking it opens the conversation
/// (the server's "default" action). There is no standard reply box on
/// Linux, so there is none here. Blocks its own thread until the
/// notification is closed.
#[cfg(target_os = "linux")]
mod linux {
    use super::{Activation, SENDER, Toast, picture};

    pub(super) fn show(t: &Toast) {
        let mut n = notify_rust::Notification::new();
        // (secfix) servers that read body markup would draw a sender's
        // `<a>`/`<img>`: the text is escaped
        let body = t
            .body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        n.summary(&t.title)
            .body(&body)
            .appname("Zrzur")
            .hint(notify_rust::Hint::DesktopEntry(
                crate::platform::identity::APP_ID.into(),
            ))
            .action("default", "Open");
        if let Some(p) = t.avatar.as_deref().and_then(picture) {
            n.image_path(&p.to_string_lossy());
        }
        match n.show() {
            Ok(handle) => {
                let channel = t.channel.clone();
                handle.wait_for_action(|action| {
                    if action == "default" {
                        if let Some(tx) = SENDER.get() {
                            let _ = tx.unbounded_send(Activation::Open(channel));
                        }
                    }
                });
            }
            Err(e) => log::warn!("notification not shown: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        assert_eq!(
            parse_arguments("open|01ABC", None),
            Some(Activation::Open("01ABC".into()))
        );
        assert_eq!(
            parse_arguments("reply|01ABC", Some("  hi ".into())),
            Some(Activation::Reply("01ABC".into(), "hi".into()))
        );
        assert_eq!(parse_arguments("reply|01ABC", Some("   ".into())), None);
        assert_eq!(parse_arguments("open|../x", None), None);
        assert_eq!(parse_arguments("delete|01ABC", None), None);
        // (fixU) a call toast's buttons
        assert_eq!(
            parse_arguments("answer|01ABC", None),
            Some(Activation::Answer("01ABC".into()))
        );
        assert_eq!(
            parse_arguments("decline|01ABC", None),
            Some(Activation::Decline("01ABC".into()))
        );
        assert_eq!(parse_arguments("answer|01 AB", None), None);
    }

    /// (fixU) the call toast: Answer and Decline for its channel, silent,
    /// kept on screen, the names escaped
    #[test]
    fn call_toast_xml() {
        let t = Toast {
            title: "A & B".into(),
            body: "is calling you".into(),
            channel: "01ABC".into(),
            avatar: None,
            reply: false,
        };
        let x = call_xml(&t, None);
        assert!(x.contains(r#"arguments="answer|01ABC""#));
        assert!(x.contains(r#"arguments="decline|01ABC""#));
        assert!(x.contains(r#"scenario="incomingCall""#));
        assert!(x.contains(r#"<audio silent="true"/>"#));
        // Decline red, Accept green (`useButtonStyle` lets the hints apply)
        assert!(
            x.contains(r#"useButtonStyle="true""#) && x.contains(r#"hint-buttonStyle="Success""#)
        );
        assert!(x.contains("A &amp; B"));
    }

    #[test]
    fn escaping() {
        assert_eq!(
            xml_escape(r#"<b>"x" & 'y'"#),
            "&lt;b&gt;&quot;x&quot; &amp; &apos;y&apos;"
        );
    }
}
