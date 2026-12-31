//! (lane accounts) The desktop half of `components/client/accountSwitch.ts`:
//! what the app keeps in memory for the open account and must forget when
//! another one opens (the web reloads the page for this), and where an
//! account that is not open keeps its synced settings and drafts: in its
//! own encrypted local cache (`zrzur_cache`, key in the credential store),
//! never in a plain file.

use gpui_component::WindowExt as _;
use zrzur_core::accounts::Account;

/// The cache value holding `{settings, drafts}` of an account that is not
/// open (`Stores::take_account`).
pub const KEPT: &str = "account-kept";

/// Everything held in memory outside `AppState` that belongs to the account
/// being left: recent places, back/forward, tabs, team chats, the saved
/// list, ticket subjects, the account menu's state, bots' commands, the
/// open design studio, "view as" roles.
pub fn forget_ui() {
    crate::ui::modals::switcher::forget_recent_places();
    crate::parity::history::clear();
    crate::ui::tabs::forget_account();
    crate::ui::avatar::forget_team_chats();
    crate::ui::menus::message::forget_saved();
    crate::ui::settings::support::forget_subjects();
    crate::ui::menus::account::forget_local();
    crate::ui::pages::developers::commands::forget_cache();
    crate::ui::pages::designs::studio::forget_studio();
    crate::ui::settings::server::layout::clear_view_as();
    crate::ui::screen_parts::widgets::forget_coming();
    crate::ui::profile::warm::forget();
}

/// The open menu and every open dialog (in every window) belong to the
/// account being left: closed, after the current update.
pub fn close_open_parts(cx: &mut gpui::App) {
    crate::ui::menus::close(cx);
    cx.defer(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, cx| window.close_all_dialogs(cx));
        }
    });
}

/// Takes out (reads and removes) what an account kept when it was left.
/// `user_id` is its `Account::key` (server and user, security L1), as every
/// caller passes it; the cache and its key are named by that.
/// from its own encrypted cache. `None` when nothing was kept or the cache
/// cannot be opened.
pub fn take_kept(user_id: &str) -> Option<serde_json::Value> {
    let dir = crate::session::data_dir().join("cache");
    let (key, fresh) = crate::session::cache_key(user_id)?;
    if fresh {
        // an older cache (plain, or under a lost key) cannot be read: drop it
        let _ = zrzur_cache::Cache::wipe_account(&dir, user_id);
        return None;
    }
    let cipher = Box::new(zrzur_cache::XChaCha::new(&key));
    let mut cache = zrzur_cache::Cache::open_with(&dir, user_id, zrzur_cache::Options::default(), cipher).ok()?;
    let kept = cache.get_value::<serde_json::Value>(KEPT).ok()??;
    let _ = cache.remove_value(KEPT);
    Some(kept)
}

/// Debug builds: an account remembered from a lane's development token
/// (`ZRZUR_DEV_REMEMBER`). Its token is shared with the other test lanes,
/// so signing it out here never ends that session on the server.
pub fn is_dev(account: &Account) -> bool {
    cfg!(debug_assertions) && account.session_id == "dev"
}
