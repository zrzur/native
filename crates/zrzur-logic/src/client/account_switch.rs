//! Port of `components/client/accountSwitch.ts` (Switch accounts, Add an
//! account, Back to…, logging out of a saved account).
//!
//! The web does each as a sequence over the stores and the disk, then
//! reloads the page. Here: the disk keys and the ordered steps
//! ([`AccountStep`]) for the app to carry out with its own stores
//! (`state::auth`, `state::account_settings`, `state::draft` of the state
//! helpers). Native has no page reload: "reload" means drop the client and
//! all per-account caches and start again from the stores
//! (controller.rs `Transition::LoginCached`).

/// Where the drafts of an account that is not open wait on this device
pub fn account_drafts_key(user_id: &str) -> String {
    format!("account-drafts:{user_id}")
}

/// Where the synced settings of an account that is not open wait
pub fn account_settings_key(user_id: &str) -> String {
    format!("account-settings:{user_id}")
}

/// One step, in the web's order
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountStep {
    // leaveAccount(user)
    /// Unsent settings go to the server (`state.sync.save`, failure ignored)
    SyncSave,
    /// End this device's push subscription (none on desktop)
    KillPush,
    /// Keep the drafts store under [`account_drafts_key`]
    KeepDrafts(String),
    /// Forget creators, recent places, stored ephemeral answers, drafts
    ForgetCaches,
    /// Keep `exportAccount(state)` under [`account_settings_key`], then
    /// `resetForNextAccount`
    KeepSettings(String),
    /// Save every synced key and `sync` now
    SaveSynced,
    // openAccount(user)
    /// `state.auth.activate(user)`; stop when it returns false
    Activate(String),
    /// Read [`account_settings_key`]; if present `importAccount`, then clear it
    RestoreSettings(String),
    /// Read [`account_drafts_key`]; if present set `draft` = `clean(drafts)`, clear it
    RestoreDrafts(String),
    /// Save `auth`, `draft`, `sync` and every synced key now
    SaveAll,
    // addAccount
    /// `state.auth.deactivate()` then save `auth`
    Deactivate,
    // logoutSavedAccount(user)
    /// `POST /auth/session/logout` with that account's own token (failure ignored)
    LogoutOnServer(String),
    /// `state.auth.forgetAccount(user)`
    ForgetAccount(String),
    /// `forgetKept(user)`: both disk keys set to null
    ForgetKept(String),
    /// Remove what the account kept for offline reading
    ForgetOffline(String),
    /// Save `auth` now
    SaveAuth,
    /// Start again (the web reloads the page)
    Reload,
}

fn leave(user: &str) -> Vec<AccountStep> {
    use AccountStep::*;
    vec![
        SyncSave,
        KillPush,
        KeepDrafts(user.into()),
        ForgetCaches,
        KeepSettings(user.into()),
        SaveSynced,
    ]
}

/// `openAccount` (also "Back to…" from the sign-in page)
pub fn open_account(user: &str) -> Vec<AccountStep> {
    use AccountStep::*;
    vec![
        Activate(user.into()),
        RestoreSettings(user.into()),
        RestoreDrafts(user.into()),
        SaveAll,
        Reload,
    ]
}

/// `switchAccount`: nothing when no account is open or it is the same one
pub fn switch_account(from: Option<&str>, to: &str) -> Vec<AccountStep> {
    let Some(from) = from.filter(|f| !f.is_empty() && *f != to) else {
        return Vec::new();
    };
    let mut steps = leave(from);
    steps.extend(open_account(to));
    steps
}

/// `addAccount`: keep this account signed in and show the sign-in page.
/// Nothing when `can_add_account` is false (`state.auth.canAddAccount()`).
pub fn add_account(from: Option<&str>, can_add_account: bool) -> Vec<AccountStep> {
    if !can_add_account {
        return Vec::new();
    }
    let mut steps = from
        .filter(|f| !f.is_empty())
        .map(leave)
        .unwrap_or_default();
    steps.push(AccountStep::Deactivate);
    steps.push(AccountStep::Reload);
    steps
}

/// `logoutSavedAccount`: an account signed in here that is not the open one
/// (`is_saved`: it is in `state.auth.getAccounts()`). The open one logs out
/// with `Controller.logout` instead.
pub fn logout_saved_account(user: &str, is_saved: bool) -> Vec<AccountStep> {
    use AccountStep::*;
    if !is_saved {
        return Vec::new();
    }
    vec![
        LogoutOnServer(user.into()),
        ForgetAccount(user.into()),
        ForgetKept(user.into()),
        ForgetOffline(user.into()),
        SaveAuth,
    ]
}

#[cfg(test)]
mod tests {
    use super::AccountStep::*;
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(account_drafts_key("U"), "account-drafts:U");
        assert_eq!(account_settings_key("U"), "account-settings:U");
    }

    #[test]
    fn switch_leaves_then_opens() {
        assert!(switch_account(None, "B").is_empty());
        assert!(switch_account(Some("B"), "B").is_empty());
        let steps = switch_account(Some("A"), "B");
        assert_eq!(steps.first(), Some(&SyncSave));
        assert!(steps.contains(&KeepDrafts("A".into())));
        assert!(steps.contains(&Activate("B".into())));
        assert_eq!(steps.last(), Some(&Reload));
    }

    #[test]
    fn add_and_logout_saved() {
        assert!(add_account(Some("A"), false).is_empty());
        assert_eq!(add_account(None, true), vec![Deactivate, Reload]);
        assert!(logout_saved_account("X", false).is_empty());
        assert_eq!(
            logout_saved_account("X", true)[0],
            LogoutOnServer("X".into())
        );
    }
}
