//! `components/state/stores/Settings.ts` (store "settings"), with the
//! streamer mode helpers of `components/state/streamer.ts` and
//! `components/rtc/streamerShare.ts` (`followScreenShare`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;

/// `NotificationPermissionState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationPermissionState {
    #[default]
    Default,
    Denied,
    Allowed,
    Unsupported,
}

impl NotificationPermissionState {
    /// `NotificationPermissionStates`, in the web's order.
    pub const ALL: [Self; 4] = [
        Self::Default,
        Self::Denied,
        Self::Allowed,
        Self::Unsupported,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Denied => "denied",
            Self::Allowed => "allowed",
            Self::Unsupported => "unsupported",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// `UNICODE_EMOJI_PACKS` (`@revolt/markdown/emoji/emojiPacks`).
pub const UNICODE_EMOJI_PACKS: &[&str] = &["system", "twemoji"];
/// `DEFAULT_EMOJI_PACK`.
pub const DEFAULT_EMOJI_PACK: &str = "system";

/// `BY_SHARE`: streamer mode was turned on by a screen share.
pub const BY_SHARE: &str = "privacy:streamer_by_share";
/// `HIDDEN` (streamer.ts): what a hidden detail shows instead.
pub const HIDDEN: &str = "••••••••";

/// The boolean keys (`EXPECTED_TYPES` with "boolean"), in the web's order.
pub const BOOLEAN_KEYS: &[&str] = &[
    "appearance:show_send_button",
    "appearance:compact_mode",
    "appearance:profile_effects",
    "appearance:name_styles",
    "advanced:copy_id",
    "advanced:admin_panel",
    "advanced:tabs",
    "advanced:video_tab",
    "advanced:own_window",
    "advanced:browser",
    "privacy:streamer_mode",
    "privacy:streamer_on_share",
    "privacy:streamer_by_share",
];

/// `TypeSettings`. Every key is optional on the web (`Partial`); the keys
/// `default()` fills are plain fields here, the three `privacy:*` keys (no
/// default) are `Option` and left out of the JSON when unset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(rename = "notifications:desktop")]
    pub notifications_desktop: NotificationPermissionState,
    #[serde(rename = "notifications:push")]
    pub notifications_push: NotificationPermissionState,
    #[serde(rename = "appearance:unicode_emoji")]
    pub unicode_emoji: String,
    #[serde(rename = "appearance:show_send_button")]
    pub show_send_button: bool,
    #[serde(rename = "appearance:compact_mode")]
    pub compact_mode: bool,
    #[serde(rename = "appearance:profile_effects")]
    pub profile_effects: bool,
    #[serde(rename = "appearance:name_styles")]
    pub name_styles: bool,
    /// As [`Self::name_styles_chosen`], for frames, nameplates and effects
    #[serde(
        rename = "appearance:profile_effects_chosen",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub profile_effects_chosen: bool,
    /// The switch was used by hand. Before 27.2 "off" was the default and was
    /// saved with any other setting, so an "off" without this was never chosen
    #[serde(
        rename = "appearance:name_styles_chosen",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub name_styles_chosen: bool,
    #[serde(rename = "advanced:copy_id")]
    pub copy_id: bool,
    #[serde(rename = "advanced:admin_panel")]
    pub admin_panel: bool,
    #[serde(rename = "advanced:tabs")]
    pub tabs: bool,
    #[serde(rename = "advanced:video_tab")]
    pub video_tab: bool,
    #[serde(rename = "advanced:own_window")]
    pub own_window: bool,
    #[serde(rename = "advanced:browser")]
    pub browser: bool,
    /// Save data on this device (the web keeps it in `zrzur:save-data`,
    /// `saveData.ts`); left out of the JSON while off (lane chatfx)
    #[serde(
        rename = "data:save_data",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub save_data: bool,
    #[serde(
        rename = "privacy:streamer_mode",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub streamer_mode_value: Option<bool>,
    #[serde(
        rename = "privacy:streamer_on_share",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub streamer_on_share: Option<bool>,
    #[serde(
        rename = "privacy:streamer_by_share",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub streamer_by_share: Option<bool>,
}

impl StoreKind for Settings {
    const KEY: &'static str = "settings";

    fn default_value() -> Self {
        Self {
            notifications_desktop: NotificationPermissionState::Default,
            notifications_push: NotificationPermissionState::Default,
            unicode_emoji: DEFAULT_EMOJI_PACK.to_owned(),
            show_send_button: true,
            compact_mode: false,
            // on, as on the web (Maher 2027-01-01 and 02)
            profile_effects: true,
            profile_effects_chosen: false,
            name_styles: true,
            name_styles_chosen: false,
            copy_id: false,
            admin_panel: false,
            tabs: false,
            video_tab: false,
            own_window: false,
            browser: false,
            save_data: false,
            streamer_mode_value: None,
            streamer_on_share: None,
            streamer_by_share: None,
        }
    }

    /// Each known key is taken when valid; the retired emoji styles (Fluent,
    /// Noto) and unknown keys fall back to the default.
    fn clean(input: &Value) -> Self {
        let mut s = Self::default_value();
        let Some(map) = input.as_object() else {
            return s;
        };
        for (key, value) in map {
            match key.as_str() {
                "appearance:unicode_emoji" => {
                    if let Some(v) = value.as_str().filter(|v| UNICODE_EMOJI_PACKS.contains(v)) {
                        s.unicode_emoji = v.to_owned();
                    }
                }
                "notifications:desktop" => {
                    if let Some(v) = value.as_str().and_then(NotificationPermissionState::parse) {
                        s.notifications_desktop = v;
                    }
                }
                "notifications:push" => {
                    if let Some(v) = value.as_str().and_then(NotificationPermissionState::parse) {
                        s.notifications_push = v;
                    }
                }
                "appearance:name_styles_chosen" | "appearance:profile_effects_chosen" => {}
                k => {
                    if let Some(v) = value.as_bool() {
                        s.set_bool(k, v);
                    }
                }
            }
        }
        let chosen = |key: &str| map.get(key).and_then(Value::as_bool) == Some(true);
        s.name_styles_chosen = chosen("appearance:name_styles_chosen");
        s.name_styles |= !s.name_styles_chosen;
        s.profile_effects_chosen = chosen("appearance:profile_effects_chosen");
        s.profile_effects |= !s.profile_effects_chosen;
        s
    }
}

impl Settings {
    /// `hydrate()`: a mode the last screen share turned on does not outlive
    /// the page. Returns whether the value changed.
    pub fn hydrate(&mut self) -> bool {
        if self.streamer_by_share == Some(true) {
            let before = self.clone();
            self.set_streamer_mode(false);
            return *self != before;
        }
        false
    }

    /// `getValue(key)` for a boolean key (`None`: unset or unknown key).
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        Some(match key {
            "appearance:show_send_button" => self.show_send_button,
            "appearance:compact_mode" => self.compact_mode,
            "appearance:profile_effects" => self.profile_effects,
            "appearance:name_styles" => self.name_styles,
            "advanced:copy_id" => self.copy_id,
            "advanced:admin_panel" => self.admin_panel,
            "advanced:tabs" => self.tabs,
            "advanced:video_tab" => self.video_tab,
            "advanced:own_window" => self.own_window,
            "advanced:browser" => self.browser,
            "data:save_data" => self.save_data,
            "privacy:streamer_mode" => return self.streamer_mode_value,
            "privacy:streamer_on_share" => return self.streamer_on_share,
            "privacy:streamer_by_share" => return self.streamer_by_share,
            _ => return None,
        })
    }

    /// `setValue(key, value)` for a boolean key. Returns whether it changed
    /// (false for an unknown key).
    pub fn set_bool(&mut self, key: &str, value: bool) -> bool {
        match key {
            "appearance:name_styles" => self.name_styles_chosen = true,
            "appearance:profile_effects" => self.profile_effects_chosen = true,
            _ => {}
        }
        let slot: &mut bool = match key {
            "appearance:show_send_button" => &mut self.show_send_button,
            "appearance:compact_mode" => &mut self.compact_mode,
            "appearance:profile_effects" => &mut self.profile_effects,
            "appearance:name_styles" => &mut self.name_styles,
            "advanced:copy_id" => &mut self.copy_id,
            "advanced:admin_panel" => &mut self.admin_panel,
            "advanced:tabs" => &mut self.tabs,
            "advanced:video_tab" => &mut self.video_tab,
            "advanced:own_window" => &mut self.own_window,
            "advanced:browser" => &mut self.browser,
            "data:save_data" => &mut self.save_data,
            "privacy:streamer_mode" | "privacy:streamer_on_share" | "privacy:streamer_by_share" => {
                let opt = match key {
                    "privacy:streamer_mode" => &mut self.streamer_mode_value,
                    "privacy:streamer_on_share" => &mut self.streamer_on_share,
                    _ => &mut self.streamer_by_share,
                };
                let changed = *opt != Some(value);
                *opt = Some(value);
                return changed;
            }
            _ => return false,
        };
        let changed = *slot != value;
        *slot = value;
        changed
    }

    /// `get streamerMode`: whether streamer mode hides personal details now.
    pub fn streamer_mode(&self) -> bool {
        self.streamer_mode_value == Some(true)
    }

    /// `set streamerMode`: turned on or off by hand (switch, shortcut,
    /// sign); a share that ends later leaves it.
    pub fn set_streamer_mode(&mut self, on: bool) {
        self.streamer_by_share = Some(false);
        self.streamer_mode_value = Some(on);
    }

    /// `streamerShare.ts` `followScreenShare`: a screen share starts (before
    /// the capture), or ended or the page loaded.
    pub fn follow_screen_share(&mut self, sharing: bool) {
        if sharing {
            if self.streamer_on_share == Some(true) && !self.streamer_mode() {
                self.set_streamer_mode(true);
                self.streamer_by_share = Some(true);
            }
        } else if self.streamer_by_share == Some(true) {
            self.set_streamer_mode(false);
        }
    }

    /// `get desktopNotificationsState`.
    pub fn desktop_notifications_state(&self) -> NotificationPermissionState {
        self.notifications_desktop
    }

    /// `get pushNotificationsState`.
    pub fn push_notifications_state(&self) -> NotificationPermissionState {
        self.notifications_push
    }

    /// `set desktopNotificationsState`: no-op once "unsupported".
    pub fn set_desktop_notifications_state(&mut self, state: NotificationPermissionState) {
        if self.notifications_desktop != NotificationPermissionState::Unsupported {
            self.notifications_desktop = state;
        }
    }

    /// `set pushNotificationsState`: "unsupported" is never stored.
    pub fn set_push_notifications_state(&mut self, state: NotificationPermissionState) {
        if state != NotificationPermissionState::Unsupported {
            self.notifications_push = state;
        }
    }

    /// `resetDesktopNotificationsState`: start over, also from "unsupported".
    pub fn reset_desktop_notifications_state(&mut self) {
        self.notifications_desktop = NotificationPermissionState::Default;
    }

    /// `resetNotificationsState(newState?)`: `new_state` is "default" (the
    /// default) or "denied".
    pub fn reset_notifications_state(&mut self, new_state: Option<NotificationPermissionState>) {
        let s = new_state.unwrap_or_default();
        self.notifications_desktop = s;
        self.set_push_notifications_state(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::store::to_value;
    use serde_json::json;

    #[test]
    fn default_json_shape() {
        let v = to_value(&Settings::default_value());
        assert_eq!(
            v,
            json!({
                "notifications:desktop": "default",
                "notifications:push": "default",
                "appearance:unicode_emoji": "system",
                "appearance:show_send_button": true,
                "appearance:compact_mode": false,
                "appearance:profile_effects": true,
                "appearance:name_styles": true,
                "advanced:copy_id": false,
                "advanced:admin_panel": false,
                "advanced:tabs": false,
                "advanced:video_tab": false,
                "advanced:own_window": false,
                "advanced:browser": false,
            })
        );
        assert_eq!(Settings::clean(&v), Settings::default_value());
    }

    #[test]
    fn name_styles_off_only_when_chosen() {
        // the old default, saved along with something else
        let old = Settings::clean(
            &json!({ "appearance:name_styles": false, "appearance:compact_mode": true }),
        );
        assert!(old.name_styles && !old.name_styles_chosen && old.compact_mode);
        // switched off by hand: it stays off after a restart
        let mut s = old;
        assert!(s.set_bool("appearance:name_styles", false));
        let again = Settings::clean(&to_value(&s));
        assert!(!again.name_styles);
        assert_eq!(again, s);
        // frames, nameplates and effects the same
        let old = Settings::clean(&json!({ "appearance:profile_effects": false }));
        assert!(old.profile_effects);
        let mut s = old;
        assert!(s.set_bool("appearance:profile_effects", false));
        assert_eq!(Settings::clean(&to_value(&s)), s);
        assert!(!s.profile_effects);
    }

    #[test]
    fn clean_checks_each_key() {
        let s = Settings::clean(&json!({
            "appearance:unicode_emoji": "fluent-3d",
            "notifications:desktop": "allowed",
            "notifications:push": "bogus",
            "appearance:compact_mode": true,
            "advanced:tabs": "yes",
            "privacy:streamer_on_share": true,
            "unknown": true,
        }));
        assert_eq!(s.unicode_emoji, "system");
        assert_eq!(
            s.notifications_desktop,
            NotificationPermissionState::Allowed
        );
        assert_eq!(s.notifications_push, NotificationPermissionState::Default);
        assert!(s.compact_mode);
        assert!(!s.tabs);
        assert_eq!(s.streamer_on_share, Some(true));
        assert_eq!(s.streamer_mode_value, None);
        assert_eq!(
            Settings::clean(&json!({"appearance:unicode_emoji": "twemoji"})).unicode_emoji,
            "twemoji"
        );
        assert_eq!(Settings::clean(&json!(null)), Settings::default_value());
    }

    #[test]
    fn notification_state_rules() {
        let mut s = Settings::default_value();
        s.set_push_notifications_state(NotificationPermissionState::Unsupported);
        assert_eq!(
            s.push_notifications_state(),
            NotificationPermissionState::Default
        );
        s.set_desktop_notifications_state(NotificationPermissionState::Unsupported);
        s.set_desktop_notifications_state(NotificationPermissionState::Allowed);
        assert_eq!(
            s.desktop_notifications_state(),
            NotificationPermissionState::Unsupported
        );
        s.reset_notifications_state(Some(NotificationPermissionState::Denied));
        assert_eq!(
            s.desktop_notifications_state(),
            NotificationPermissionState::Denied
        );
        assert_eq!(
            s.push_notifications_state(),
            NotificationPermissionState::Denied
        );
        s.reset_desktop_notifications_state();
        assert_eq!(
            s.desktop_notifications_state(),
            NotificationPermissionState::Default
        );
    }

    fn with_on_share(on: bool) -> Settings {
        let mut s = Settings::default_value();
        s.streamer_on_share = Some(on);
        s
    }

    // streamer.dom.test.tsx
    #[test]
    fn share_stays_off_when_option_off() {
        let mut s = with_on_share(false);
        s.follow_screen_share(true);
        assert!(!s.streamer_mode());
    }

    #[test]
    fn share_turns_on_and_off() {
        let mut s = with_on_share(true);
        s.follow_screen_share(true);
        assert!(s.streamer_mode());
        s.follow_screen_share(false);
        assert!(!s.streamer_mode());
    }

    #[test]
    fn share_leaves_manual_mode_alone() {
        let mut s = with_on_share(true);
        s.set_streamer_mode(true);
        s.follow_screen_share(true);
        s.follow_screen_share(false);
        assert!(s.streamer_mode());
    }

    #[test]
    fn share_keeps_choice_made_during_it() {
        let mut s = with_on_share(true);
        s.follow_screen_share(true);
        s.set_streamer_mode(false);
        s.set_streamer_mode(true);
        s.follow_screen_share(false);
        assert!(s.streamer_mode());
    }

    #[test]
    fn hydrate_drops_share_mode() {
        let mut s = with_on_share(true);
        s.follow_screen_share(true);
        assert!(s.hydrate());
        assert!(!s.streamer_mode());
        assert!(!s.hydrate());
    }
}
