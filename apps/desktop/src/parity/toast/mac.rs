//! macOS: the Notification Centre (`UNUserNotificationCenter`), with the
//! sender's picture, a reply field, and Answer and Decline for a ringing
//! call. The system takes it from an app bundle only and after the person
//! allows it (asked at the first notification); else [`show`] says so and
//! the plain one comes instead. Type-checked only: not yet run on a Mac.

use std::sync::Mutex;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{
    NSArray, NSBundle, NSError, NSObject, NSObjectProtocol, NSSet, NSString, NSURL,
};
use objc2_user_notifications::*;
use zrzur_i18n::t as tr;

use super::{Toast, deliver, parse_arguments, picture};

const MESSAGE: &str = "message";
const MESSAGE_NO_REPLY: &str = "message-no-reply";
const CALL: &str = "call";

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "ZrzurNotifications"]
    struct Answers;

    unsafe impl NSObjectProtocol for Answers {}

    unsafe impl UNUserNotificationCenterDelegate for Answers {
        /// Zrzur is in front: `logic::notifications` decided already that
        /// this one shows
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _centre: &UNUserNotificationCenter,
            _n: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,
            ));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn answered(
            &self,
            _centre: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let channel = response
                .notification()
                .request()
                .content()
                .threadIdentifier()
                .to_string();
            let action = response.actionIdentifier().to_string();
            let typed = response
                .downcast_ref::<UNTextInputNotificationResponse>()
                .map(|r| r.userText().to_string());
            let kind = match action.as_str() {
                "reply" | "answer" | "decline" => action.as_str(),
                a if a == unsafe { UNNotificationDefaultActionIdentifier }.to_string() => "open",
                _ => "",
            };
            if let Some(action) = parse_arguments(&format!("{kind}|{channel}"), typed) {
                deliver(action);
            }
            done.call(());
        }
    }
);

/// The Notification Centre, for an app bundle (asking it from a bare
/// program ends the program)
fn centre() -> Option<Retained<UNUserNotificationCenter>> {
    let bundle = NSBundle::mainBundle();
    let app = bundle.bundlePath().to_string().ends_with(".app");
    (app && bundle.bundleIdentifier().is_some())
        .then(UNUserNotificationCenter::currentNotificationCenter)
}

/// At start, on the main thread: answers come here, also the one that
/// started Zrzur
pub(super) fn start() {
    let Some(centre) = centre() else { return };
    let answers: Retained<Answers> = unsafe { msg_send![Answers::alloc(), init] };
    centre.setDelegate(Some(ProtocolObject::from_ref(&*answers)));
    // the centre keeps no hold on it, and it lives as long as Zrzur
    std::mem::forget(answers);
}

/// The buttons, in the language of now
fn set_buttons(centre: &UNUserNotificationCenter) {
    let s = |text: &str| NSString::from_str(text);
    let none = UNNotificationActionOptions::empty();
    let button = |id: &str, title: &str, options| {
        UNNotificationAction::actionWithIdentifier_title_options(&s(id), &s(title), options)
    };
    let reply = UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
        &s("reply"),
        &s(&tr("Reply")),
        none,
        &s(&tr("Send")),
        &s(""),
    );
    let reply: &UNNotificationAction = &reply;
    let answer = button(
        "answer",
        &tr("Accept"),
        UNNotificationActionOptions::Foreground,
    );
    let decline = button(
        "decline",
        &tr("Decline"),
        UNNotificationActionOptions::Destructive,
    );
    let kind = |id: &str, actions: &[&UNNotificationAction]| {
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &s(id),
            &NSArray::from_slice(actions),
            &NSArray::new(),
            UNNotificationCategoryOptions::empty(),
        )
    };
    let kinds = [
        kind(MESSAGE, &[reply]),
        kind(MESSAGE_NO_REPLY, &[]),
        kind(CALL, &[&*answer, &*decline]),
    ];
    centre.setNotificationCategories(&NSSet::from_retained_slice(&kinds));
}

/// Did the person allow notifications? Asks the first time, and waits
fn allowed(centre: &UNUserNotificationCenter) -> bool {
    let (tx, rx) = sync_channel::<bool>(1);
    let answer = RcBlock::new(move |yes: Bool, _: *mut NSError| {
        let _ = tx.try_send(yes.as_bool());
    });
    centre.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge,
        &answer,
    );
    rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
}

/// The sender's picture, as a copy: the centre takes the file away
fn attachment(url: &str) -> Option<Retained<UNNotificationAttachment>> {
    let from = picture(url)?;
    let name = format!(
        "zrzur-{}-{}",
        std::process::id(),
        from.file_name()?.to_string_lossy()
    );
    let to = std::env::temp_dir().join(name);
    std::fs::copy(&from, &to).ok()?;
    let file = NSURL::fileURLWithPath(&NSString::from_str(&to.to_string_lossy()));
    unsafe {
        UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
            &NSString::from_str("sender"),
            &file,
            None,
        )
    }
    .map_err(|e| log::debug!("notification picture: {}", e.localizedDescription()))
    .ok()
}

/// Shows it (off the UI thread). `Err`: not possible here.
fn put(t: &Toast, id: &str, kind: &str) -> Result<(), String> {
    let centre = centre().ok_or("not an app bundle")?;
    if !allowed(&centre) {
        return Err("not allowed in System Settings".into());
    }
    set_buttons(&centre);
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&t.title));
    content.setBody(&NSString::from_str(&t.body));
    // one group per conversation, and where a click goes
    content.setThreadIdentifier(&NSString::from_str(&t.channel));
    content.setCategoryIdentifier(&NSString::from_str(kind));
    if let Some(a) = t.avatar.as_deref().and_then(attachment) {
        content.setAttachments(&NSArray::from_retained_slice(&[a]));
    }
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(id),
        &content,
        None,
    );
    let (tx, rx) = sync_channel::<Option<String>>(1);
    let shown = RcBlock::new(move |e: *mut NSError| {
        let _ = tx.try_send(unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string()));
    });
    centre.addNotificationRequest_withCompletionHandler(&request, Some(&shown));
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Some(why)) => Err(why),
        _ => Ok(()),
    }
}

pub(super) fn show(t: &Toast) -> Result<(), String> {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("message-{}-{n}", std::process::id());
    put(t, &id, if t.reply { MESSAGE } else { MESSAGE_NO_REPLY })
}

/// The channels whose call notification is up
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(super) fn show_call(t: &Toast) -> Result<(), String> {
    CALLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(t.channel.clone());
    put(t, &format!("call-{}", t.channel), CALL)
}

pub(super) fn keep_calls(ringing: &[String]) {
    let gone: Vec<Retained<NSString>> = {
        let mut calls = CALLS.lock().unwrap_or_else(|e| e.into_inner());
        let gone = calls
            .iter()
            .filter(|c| !ringing.contains(c))
            .map(|c| NSString::from_str(&format!("call-{c}")))
            .collect();
        calls.retain(|c| ringing.contains(c));
        gone
    };
    if gone.is_empty() {
        return;
    }
    if let Some(centre) = centre() {
        centre.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&gone));
    }
}
