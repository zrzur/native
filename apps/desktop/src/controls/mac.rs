//! On a Mac: the call's buttons in the Touch Bar (the MacBook Pro's strip
//! above the keyboard) while Zrzur is in front, and a menu in the menu bar
//! that is there from every program, both only during a call.
//! Type-checked only: not yet run on a Mac.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSButton, NSColor, NSCustomTouchBarItem, NSImage, NSMenu, NSMenuItem,
    NSStatusBar, NSStatusItem, NSTouchBar, NSTouchBarItem,
};
use objc2_foundation::{
    NSArray, NSData, NSInteger, NSObject, NSObjectProtocol, NSSet, NSSize, NSString,
};
use zrzur_i18n::t;

use super::picture::{ORDER, look, png};
use super::{Action, Now, Presses, To};

/// `NSVariableStatusItemLength`
const AS_WIDE_AS_NEEDED: f64 = -1.0;
/// The menu's last line
const SHOW: NSInteger = 99;

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZrzurCallButtons"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        /// From a button or a line of the menu: its tag says which
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: Option<&AnyObject>) {
            let Some(sender) = sender else { return };
            let tag: NSInteger = unsafe { msg_send![sender, tag] };
            let action = match tag {
                SHOW => Some(Action::Show),
                _ => usize::try_from(tag).ok().and_then(|i| ORDER.get(i).copied()),
            };
            let Some(action) = action else { return };
            BAR.with(|b| {
                if let Ok(b) = b.try_borrow()
                    && let Some(bar) = b.as_ref()
                {
                    let _ = bar.presses.unbounded_send((action, To::Toggle));
                }
            });
        }
    }
);

struct Bar {
    presses: Presses,
    target: Retained<Target>,
    /// The Touch Bar with its buttons, made with the first call
    touch: Option<(Retained<NSTouchBar>, Vec<Retained<NSButton>>)>,
    status: Option<Retained<NSStatusItem>>,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

pub fn start(presses: Presses) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    BAR.with(|b| {
        *b.borrow_mut() = Some(Bar {
            presses,
            target,
            touch: None,
            status: None,
        })
    });
}

pub fn show(now: Now) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    BAR.with(|b| {
        if let Ok(mut b) = b.try_borrow_mut()
            && let Some(bar) = b.as_mut()
        {
            bar.touch_bar(now, mtm);
            bar.menu_bar(now, mtm);
        }
    });
}

/// Black on clear: the system gives it the colour of the place it is in
fn image(name: &str) -> Option<Retained<NSImage>> {
    let data = NSData::with_bytes(&png(name, "#000000", 40)?);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    image.setSize(NSSize::new(20., 20.));
    image.setTemplate(true);
    Some(image)
}

impl Bar {
    fn target(&self) -> &AnyObject {
        &self.target
    }

    fn touch_bar(&mut self, now: Now, mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        if !now.in_call {
            app.setTouchBar(None);
            return;
        }
        if self.touch.is_none() {
            self.touch = self.new_touch_bar(mtm);
        }
        let Some((bar, buttons)) = &self.touch else {
            return;
        };
        for (action, button) in ORDER.iter().zip(buttons) {
            let l = look(*action, now);
            button.setImage(image(l.icon).as_deref());
            button.setBezelColor(l.red.then(NSColor::systemRedColor).as_deref());
            let _: () = unsafe {
                msg_send![&**button, setAccessibilityLabel: &*NSString::from_str(&l.text)]
            };
        }
        app.setTouchBar(Some(bar));
    }

    fn new_touch_bar(
        &self,
        mtm: MainThreadMarker,
    ) -> Option<(Retained<NSTouchBar>, Vec<Retained<NSButton>>)> {
        let press: Option<Sel> = Some(sel!(pressed:));
        let (mut ids, mut items, mut buttons) = (Vec::new(), Vec::new(), Vec::new());
        for (i, action) in ORDER.iter().enumerate() {
            let picture = image(look(*action, Now::default()).icon)?;
            let button = unsafe {
                NSButton::buttonWithImage_target_action(&picture, Some(self.target()), press, mtm)
            };
            button.setTag(i as NSInteger);
            let id = NSString::from_str(&format!("com.zrzur.call.{}", action.name()));
            let item =
                NSCustomTouchBarItem::initWithIdentifier(NSCustomTouchBarItem::alloc(mtm), &id);
            item.setView(&button);
            ids.push(id);
            items.push(Retained::into_super(item));
            buttons.push(button);
        }
        let bar = NSTouchBar::new(mtm);
        let items: Vec<&NSTouchBarItem> = items.iter().map(|i| &**i).collect();
        bar.setTemplateItems(&NSSet::from_slice(&items));
        let ids: Vec<&NSString> = ids.iter().map(|i| &**i).collect();
        bar.setDefaultItemIdentifiers(&NSArray::from_slice(&ids));
        Some((bar, buttons))
    }

    fn menu_bar(&mut self, now: Now, mtm: MainThreadMarker) {
        let bar = NSStatusBar::systemStatusBar();
        if !now.in_call {
            if let Some(item) = self.status.take() {
                bar.removeStatusItem(&item);
            }
            return;
        }
        let item = self
            .status
            .get_or_insert_with(|| bar.statusItemWithLength(AS_WIDE_AS_NEEDED))
            .clone();
        if let Some(button) = item.button(mtm) {
            let l = look(
                if now.deafened {
                    Action::Deafen
                } else {
                    Action::Mute
                },
                now,
            );
            button.setImage(image(l.icon).as_deref());
        }
        let menu = NSMenu::new(mtm);
        let line = |text: &str, tag: NSInteger| {
            let line = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(text),
                    Some(sel!(pressed:)),
                    &NSString::new(),
                )
            };
            unsafe { line.setTarget(Some(self.target())) };
            line.setTag(tag);
            menu.addItem(&line);
        };
        for (i, action) in ORDER.iter().enumerate() {
            if *action == Action::Leave {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            line(&look(*action, now).text, i as NSInteger);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        line(&t("Open Zrzur"), SHOW);
        item.setMenu(Some(&menu));
    }
}
