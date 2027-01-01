//! What runs here over the whole screen (proposal 0073): the app makes it,
//! after a press of the person, never the page. A page that asks for it by the
//! usual words of the web asks the app ([`FIRST`]); the engine's own full
//! screen stays forbidden to it.
//!
//! The window goes over the screen and shows the page alone. A line of ours,
//! which the page cannot cover, says each time what is shown and how to leave;
//! at the screen's upper edge it comes again. Every box of ours leaves first
//! ([`leave_first`]), so nothing asked here can be mistaken for the page.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Styled as _, Window, div, px,
};
use gpui_component::WindowExt as _;
use zrzur_i18n::t;

use super::{host, later, refresh, ui, view};
use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::kit::hrow;

/// The line stays so long: two sentences to read
const SAYS: Duration = Duration::from_millis(6000);
/// A press in the page counts so long for its wish
const PRESSED: Duration = Duration::from_millis(1500);

struct Full {
    window: gpui::AnyWindowHandle,
    since: Instant,
    /// the line is there until then
    says: Instant,
    /// the window was over the whole screen before: it stays so
    was: bool,
    focus: FocusHandle,
}

thread_local! {
    static FULL: RefCell<Option<Full>> = const { RefCell::new(None) };
    /// left last: an older press in the page is no longer one for its wish
    static LEFT: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn on() -> bool {
    FULL.with(|f| f.borrow().is_some())
}

pub fn here(window: &Window) -> bool {
    FULL.with(|f| {
        f.borrow()
            .as_ref()
            .is_some_and(|f| f.window.window_id() == window.window_handle().window_id())
    })
}

/// The button, F11 (in the app or in the page)
pub fn toggle(cx: &mut App) {
    if on() { leave(cx) } else { enter(cx) }
}

pub fn enter(cx: &mut App) {
    if on() || !ui(|u| u.session.as_ref().is_some_and(|s| s.loaded)) {
        return;
    }
    let Some(handle) = crate::parity::popout::window_of_call(cx) else {
        return;
    };
    // after this event: the window may be busy with it
    cx.defer(move |cx| {
        let done = handle.update(cx, |_, window, cx| {
            if window.has_active_dialog(cx) || on() {
                return false;
            }
            let now = Instant::now();
            let was = window.is_fullscreen();
            let focus = cx.focus_handle();
            FULL.with(|f| {
                *f.borrow_mut() = Some(Full {
                    window: handle,
                    since: now,
                    says: now + SAYS,
                    was,
                    focus: focus.clone(),
                })
            });
            if !was {
                window.toggle_fullscreen();
            }
            window.focus(&focus, cx);
            window.refresh();
            true
        });
        if done.unwrap_or(false) {
            tell(true, false, cx);
            // the keys are the page's
            later(cx, host::focus_page);
            hide_line(cx);
        }
    });
}

/// Back to its place in the call; the page goes on as it was.
pub fn leave(cx: &mut App) {
    let Some(f) = FULL.with(|f| f.borrow_mut().take()) else {
        return;
    };
    LEFT.set(Some(Instant::now()));
    cx.defer(move |cx| {
        let _ = f.window.update(cx, |_, window, _| {
            if window.is_fullscreen() && !f.was {
                window.toggle_fullscreen();
            }
            window.refresh();
        });
        refresh(cx);
    });
    tell(false, false, cx);
}

/// The window it was in is gone
pub fn forget() {
    FULL.with(|f| f.borrow_mut().take());
    LEFT.set(Some(Instant::now()));
}

/// A box of ours that brings its own look: after the full screen, if there is
/// one in this window, else at once
pub fn then(window: &mut Window, cx: &mut App, open: impl FnOnce(&mut Window, &mut App) + 'static) {
    if here(window) {
        leave_first(window, cx, open)
    } else {
        open(window, cx)
    }
}

/// Before a box of ours in this window ([`here`]): it ends, and `then` runs
/// once the window stands as before.
pub fn leave_first(
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let handle = window.window_handle();
    let was = FULL.with(|f| f.borrow().as_ref().is_some_and(|f| f.was));
    leave(cx);
    cx.spawn(async move |cx| {
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            if was
                || !handle
                    .update(cx, |_, w, _| w.is_fullscreen())
                    .unwrap_or(false)
            {
                break;
            }
        }
        // drawn once in its usual size
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        let _ = handle.update(cx, |_, window, cx| then(window, cx));
    })
    .detach();
}

/// The pointer came to the upper edge, or a field of the page is being filled
/// in: the line again
pub fn edge(cx: &mut App) {
    let new = FULL.with(|f| {
        let mut f = f.borrow_mut();
        let f = f.as_mut()?;
        let now = Instant::now();
        let new = f.says <= now;
        f.says = now + SAYS;
        Some(new)
    });
    if new == Some(true) {
        redraw(cx);
        hide_line(cx);
    }
}

fn redraw(cx: &mut App) {
    if let Some(w) = FULL.with(|f| f.borrow().as_ref().map(|f| f.window)) {
        cx.defer(move |cx| {
            let _ = w.update(cx, |_, window, _| window.refresh());
        });
    }
}

/// Draws once more when the line's time is over, however often it was put off
fn hide_line(cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Some(rest) = FULL.with(|f| {
            f.borrow()
                .as_ref()
                .map(|f| f.says.saturating_duration_since(Instant::now()))
        }) {
            if rest.is_zero() {
                let _ = cx.update(redraw);
                break;
            }
            cx.background_executor()
                .timer(rest + Duration::from_millis(10))
                .await;
        }
    })
    .detach();
}

// ------------------------------------------------------- the page's wish

/// Runs in the page's own frame before it: the web's words for full screen
/// become a wish to the app, and its answer what the page sees. Keys held when
/// the page loses them are let go there, or a figure runs on by itself.
pub const FIRST: &str = "(()=>{if(window===top||parent!==top)return;const P=parent,D=Document.prototype,E=Element.prototype,send=P.postMessage.bind(P);let el=null,want=null,wait=[];\
const say=on=>send({zrzur:'full',on},'*'),get=(k,g)=>{try{Object.defineProperty(D,k,{get:g,configurable:true,enumerable:true})}catch(e){}};\
const sheet=new CSSStyleSheet();sheet.replaceSync('[data-zrzur-full]{position:fixed!important;inset:0!important;width:100%!important;height:100%!important;max-width:none!important;max-height:none!important;margin:0!important;box-sizing:border-box!important;object-fit:contain;z-index:2147483647!important}');\
const fire=(t,n)=>{const e=new Event(t,{bubbles:true,composed:true});(n&&n.isConnected?n:document).dispatchEvent(e)};\
const enter=function(){const me=this;return new Promise((y,n)=>{want=me;wait.push([y,n]);say(true)})},exit=function(){return new Promise((y,n)=>{if(!el){n(new TypeError('Not in full screen'));return}wait.push([y,n]);say(false)})};\
for(const k of ['fullscreenElement','webkitFullscreenElement','webkitCurrentFullScreenElement'])get(k,()=>el);for(const k of ['fullscreenEnabled','webkitFullscreenEnabled'])get(k,()=>true);get('fullscreen',()=>!!el);get('webkitIsFullScreen',()=>!!el);\
E.requestFullscreen=enter;for(const k of ['webkitRequestFullscreen','webkitRequestFullScreen'])E[k]=function(){R(enter,this,[]).catch(()=>{})};\
D.exitFullscreen=exit;for(const k of ['webkitExitFullscreen','webkitCancelFullScreen'])D[k]=function(){exit().catch(()=>{})};\
addEventListener('message',e=>{const d=e.data;if(e.source!==P||!d||d.zrzur!=='full')return;e.stopImmediatePropagation();fast=d.on===true;const was=el,q=wait,asked=want;wait=[];want=null;\
el=d.on?(asked||was):null;if(el!==was){if(was)was.removeAttribute('data-zrzur-full');if(el&&el!==document.documentElement&&el!==document.body){if(!document.adoptedStyleSheets.includes(sheet))document.adoptedStyleSheets=[...document.adoptedStyleSheets,sheet];el.setAttribute('data-zrzur-full','')}fire('fullscreenchange',el||was);fire('webkitfullscreenchange',el||was)}\
for(const [y,n] of q)d.refused?n(new TypeError('Full screen needs a press of the person')):y();if(d.refused&&q.length)fire('fullscreenerror',asked)},true);\
try{delete Keyboard.prototype.lock}catch(e){}\
let typed=0;const path=Event.prototype.composedPath,clock=Date.now,tag=got(E,'tagName'),edits=got(HTMLElement.prototype,'isContentEditable'),field=n=>{try{const t=R(tag,n,[]);return t==='INPUT'||t==='TEXTAREA'||R(edits,n,[])}catch(e){return false}};\
const types=e=>{const now=clock();if(fast&&now-typed>1000&&field(R(path,e,[])[0])){typed=now;send({zrzur:'types'},'*')}};addEventListener('focusin',types,true);addEventListener('input',types,true);\
const held=new Map();addEventListener('keydown',e=>{if(e.isTrusted)held.set(e.code,[e.key,e.keyCode,e.target])},true);addEventListener('keyup',e=>{if(e.isTrusted)held.delete(e.code)},true);\
addEventListener('blur',()=>{const a=[...held];held.clear();for(const [code,[key,keyCode,t]] of a)(t&&t.isConnected?t:document).dispatchEvent(new KeyboardEvent('keyup',{key,code,keyCode,which:keyCode,bubbles:true,cancelable:true,composed:true}))})})();\
(()=>{const s=DataTransfer.prototype.setData,L=String.prototype.toLowerCase;DataTransfer.prototype.setData=function(t,v){t=''+t;if(R(L,t,[])!=='downloadurl')return R(s,this,[t,v])};\
const a=DataTransferItemList.prototype.add;DataTransferItemList.prototype.add=function(x,t){if(arguments.length<2)return R(a,this,[x]);t=''+t;return R(L,t,[])==='downloadurl'?null:R(a,this,[x,t])}})();";

/// What the page hears when it is over
pub const ENDED: &str = r#"{"zrzur":"full","on":false,"refused":false}"#;

/// Is this letter of the page a wish for (or against) full screen?
pub fn wish(raw: &str) -> Option<bool> {
    if raw.len() > 64 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    (v.get("zrzur")? == "full")
        .then(|| v.get("on")?.as_bool())
        .flatten()
}

/// Something is being typed into a field of the page: who asks for it has to
/// stand there again
pub fn types(raw: &str) -> bool {
    raw.len() <= 64
        && serde_json::from_str::<serde_json::Value>(raw)
            .is_ok_and(|v| v.get("zrzur").is_some_and(|z| z == "types"))
}

/// The page may have it: the person is in it and pressed in it a moment ago,
/// and has not left since
fn granted(in_page: bool, pressed: Option<Instant>, left: Option<Instant>, now: Instant) -> bool {
    in_page
        && pressed.is_some_and(|p| {
            now.saturating_duration_since(p) < PRESSED && left.is_none_or(|l| p > l)
        })
}

pub fn wished(want: bool, cx: &mut App) {
    match (want, on()) {
        (true, true) | (false, false) => tell(want, false, cx),
        (false, true) => leave(cx),
        (true, false) if granted(host::may_ask(), host::pressed(), LEFT.get(), Instant::now()) => {
            enter(cx)
        }
        (true, false) => {
            log::info!("activity: full screen without a press, refused");
            tell(false, true, cx);
        }
    }
}

fn tell(on: bool, refused: bool, cx: &mut App) {
    later(cx, move || {
        host::post(&serde_json::json!({"zrzur": "full", "on": on, "refused": refused}))
    });
}

// ------------------------------------------------------------- drawn

/// F11 and Escape while the app has the keys
pub fn on_key(ev: &KeyDownEvent, cx: &mut App) -> bool {
    let m = &ev.keystroke.modifiers;
    if ev.is_held || m.control || m.alt || m.shift || m.platform {
        return false;
    }
    match ev.keystroke.key.as_str() {
        "f11" if on() || ui(|u| u.session.is_some()) => toggle(cx),
        "escape" if on() => leave(cx),
        _ => return false,
    }
    true
}

/// What stands before and after the name in the sentence, and whether a space
/// parts them
fn around(sentence: &str) -> [(String, bool); 2] {
    let (before, after) = sentence.split_once(NAME).unwrap_or(("", sentence));
    [
        (
            before.trim().to_owned(),
            before.ends_with(char::is_whitespace),
        ),
        (
            after.trim().to_owned(),
            after.starts_with(char::is_whitespace),
        ),
    ]
}

/// Stands for the name while the sentence is taken apart
const NAME: char = '\u{1}';

/// "… is in full screen. Press Escape to leave.": the way out is always whole,
/// a long name gives way
fn way_out(name: &str) -> impl IntoElement + use<> {
    let [(before, gap), (after, gap2)] = around(&zrzur_i18n::t_args(
        "{0} is in full screen. Press Escape to leave.",
        &[("0", NAME.to_string().into())],
    ));
    let part = |s: String| {
        div()
            .flex_none()
            .whitespace_nowrap()
            .child(crate::ui::dir_text::says_line(s))
    };
    let space = || div().flex_none().w(px(4.));
    hrow()
        .w_full()
        .overflow_hidden()
        .when(!before.is_empty(), |d| d.child(part(before)))
        .when(gap, |d| d.child(space()))
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(crate::ui::dir_text::name_one(name)),
        )
        .when(gap2, |d| d.child(space()))
        .when(!after.is_empty(), |d| d.child(part(after)))
}

/// All of the window while it is over the whole screen, instead of the app
pub fn layer(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (says, focus, gone) = FULL.with(|f| {
        let f = f.borrow();
        let f = f
            .as_ref()
            .filter(|f| f.window.window_id() == window.window_handle().window_id())?;
        // Windows took it back (a shortcut of its own)
        let gone = f.since.elapsed() > Duration::from_millis(1500) && !window.is_fullscreen();
        Some((f.says > Instant::now(), f.focus.clone(), gone))
    })?;
    let running = ui(|u| super::mine(u).cloned());
    let (Some(a), false) = (running, gone || window.has_active_dialog(cx)) else {
        cx.defer(leave);
        return None;
    };
    let st = state.clone();
    let line = says.then(|| {
        let name = super::shown::name(&a);
        div()
            .absolute()
            .top(px(16.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                hrow()
                    .id("activity-full-line")
                    .occlude()
                    .max_w(px(640.))
                    .min_h(px(48.))
                    .map(|d| {
                        if crate::ui::is_rtl() {
                            d.pr(px(16.)).pl(px(6.))
                        } else {
                            d.pl(px(16.)).pr(px(6.))
                        }
                    })
                    .gap(px(8.))
                    .rounded(px(12.))
                    .bg(tok::bg_raised())
                    .text_size(px(14.))
                    .text_color(tok::fg_primary())
                    .on_mouse_move(|_, _, cx| edge(cx))
                    .py(px(8.))
                    .child(
                        gpui_component::v_flex()
                            .min_w_0()
                            .child(way_out(&name))
                            // it could draw a box that looks like ours
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary())
                                    .child(crate::ui::dir_text::says_line(&t(
                                        "Zrzur never asks for your password in an activity.",
                                    ))),
                            ),
                    )
                    .child(view::small(
                        "activity-full-exit",
                        "arrows-in",
                        t("Exit full screen").into_owned(),
                        false,
                        |_, cx| leave(cx),
                    ))
                    .child(view::small(
                        "activity-full-leave",
                        "sign-out",
                        t("Leave the activity").into_owned(),
                        false,
                        move |_, cx| super::leave(&st, cx),
                    )),
            )
    });
    Some(
        div()
            .id("activity-full")
            .track_focus(&focus)
            .on_key_down(|ev, _, cx| {
                if on_key(ev, cx) {
                    cx.stop_propagation();
                }
            })
            .relative()
            .size_full()
            .bg(gpui::black())
            .child(view::surface(false, 0., gpui::black()))
            .when_some(line, |d, l| d.child(l))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_out_stands_apart_from_the_name() {
        assert_eq!(
            around("\u{1} is in full screen. Leave."),
            [
                (String::new(), false),
                ("is in full screen. Leave.".into(), true)
            ]
        );
        assert_eq!(
            around("«\u{1}» ist groß."),
            [("«".into(), false), ("» ist groß.".into(), false)]
        );
        assert_eq!(
            around("ملء الشاشة: \u{1}. اضغط"),
            [("ملء الشاشة:".into(), true), (". اضغط".into(), false)]
        );
        assert_eq!(
            around("no name"),
            [(String::new(), false), ("no name".into(), false)]
        );
    }

    #[test]
    fn a_wish_is_only_that() {
        assert_eq!(wish(r#"{"zrzur":"full","on":true}"#), Some(true));
        assert_eq!(wish(r#"{"zrzur":"full","on":false}"#), Some(false));
        for bad in [
            r#"{"zrzur":"full"}"#,
            r#"{"zrzur":"full","on":1}"#,
            r#"{"zrzur":"x","on":true}"#,
            r#"[1,{"zrzur":"full","on":true}]"#,
            "",
            "x",
        ] {
            assert_eq!(wish(bad), None, "{bad}");
        }
        assert_eq!(
            wish(&format!(
                "{{\"zrzur\":\"full\",\"on\":true,\"x\":\"{}\"}}",
                "a".repeat(90)
            )),
            None
        );
    }

    #[test]
    fn a_field_being_filled_in_is_no_wish() {
        assert!(types(r#"{"zrzur":"types"}"#) && wish(r#"{"zrzur":"types"}"#).is_none());
        // also when the person made it large, not the page
        assert!(FIRST.contains("if(fast&&now-typed>1000&&field("));
        for other in [
            r#"{"zrzur":"full","on":true}"#,
            r#"[1,{"zrzur":"types"}]"#,
            "",
            "types",
        ] {
            assert!(!types(other), "{other}");
        }
    }

    #[test]
    fn only_a_fresh_press_in_the_page() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        assert!(granted(true, Some(at(0)), None, at(300)));
        assert!(!granted(false, Some(at(0)), None, at(300)), "not in front");
        assert!(!granted(true, None, None, at(300)), "no press at all");
        assert!(!granted(true, Some(at(0)), None, at(1600)), "long ago");
        assert!(
            !granted(true, Some(at(0)), Some(at(100)), at(300)),
            "left since: a new press"
        );
        assert!(granted(true, Some(at(200)), Some(at(100)), at(300)));
    }
}
