//! Server errors as the web words them (`components/i18n/errors.tsx`): the
//! English msgid for each error type, shared by every app. Translate the
//! key with `zrzur_i18n::t` (desktop `errors.rs`; the ffi's `translate`).
//! Moved from the desktop app (lane core).

use crate::ApiError;

/// The msgid for a server error type (`ApiError::kind`), if the web has one
pub fn kind_key(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "AlreadyFriends" => "Already friends with this user.",
        "AlreadyInGroup" => "You're already part of this group.",
        "AlreadyInServer" => "You're already part of this server.",
        "AlreadyOnboarded" => {
            "Your user has already been created? Try logging in again or refreshing the app."
        }
        "AlreadyPinned" => "This message is already pinned.",
        "AlreadySentRequest" => "You've already sent a request to this user.",
        "Blocked" => "You have this user blocked.",
        "BlockedByOther" => "This user has blocked you.",
        "BotIsPrivate" => "This bot is private and can only be added by the creator.",
        "CaptchaFailed" => "The security check didn't work. Please try again.",
        "CannotEditMessage" => "Cannot edit this message.",
        "E2eeConflict" => {
            "Someone changed this encrypted chat at the same moment. Please try again."
        }
        "E2eeRequired" => {
            "This chat is end-to-end encrypted. Unlock encryption on this device to send here."
        }
        "CannotGiveMissingPermissions" => "You cannot give yourself missing permissions.",
        "CannotJoinCall" => "You cannot join this call.",
        "CannotRemoveYourself" => "You cannot remove yourself.",
        "CannotReportYourself" => "You cannot report yourself.",
        "CannotTimeoutYourself" => "You cannot timeout yourself.",
        "DatabaseError" => "Something went wrong on our side. Try again in a moment.",
        "DiscriminatorChangeRatelimited" => {
            "You changed your username twice today. Try again tomorrow."
        }
        "DuplicateNonce" => "This has already been sent.",
        "EmptyMessage" => "This message is empty and has not been sent.",
        "FileTypeNotAllowed" => "This file type is not allowed.",
        "ImageProcessingFailed" => "Failed to process the image you provided.",
        "InternalError" => "Something went wrong on our side. Try again in a moment.",
        "InvalidCredentials" => "Provided email or password is wrong.",
        "InvalidSession" => "Please log in again.",
        "InvalidUsername" => {
            "This username is not allowed. Use Latin letters (a-z), numbers, underscores (_) or dots (.)."
        }
        "MissingUserPermission" => "You do not have permission to do this.",
        "NoEffect" => "That action had no effect.",
        "NotElevated" => "Your role ranking is too low to take this action.",
        "NotFound" => "Could not find what you requested.",
        "ReachedMaximumBots" => {
            "You can't have more bots of your own. Delete one you no longer need, then create this one."
        }
        "UsernameTaken" => "This username is already taken.",
        "SoundAlreadyAdded" => "This sound is on the soundboard already.",
        "GameNotFound" => "This game isn't in the game list.",
        "GameCatalogueUnavailable" => "The game list isn't available right now. Try again later.",
        "SoundLibraryUnavailable" => "The sound library isn't ready yet. Try again in a minute.",
        "ServerEventFull" => "All seats are taken and there is no waiting list.",
        "ServerEventReasonRequired" => {
            "This event is private. Write why you need its list of people; your access is noted in the audit log."
        }
        "ServerEventInvalid" => {
            "This event can't be saved like this. Check the fields and try again."
        }
        "ThreadsDisabled" => "Threads are off in this server. Existing ones can only be read.",
        "ForumsDisabled" => "Forums are off in this server. Existing posts can only be read.",
        "PluginsDisabled" => "Plugins aren't available on Zrzur right now.",
        "ForumThreadRequired" => {
            "Webhooks in a forum post into a thread, so name one when sending."
        }
        "PayloadTooLarge" => {
            "Your message is too long, please remove some characters and try again."
        }
        "ShortPassword" => "The password is too short.",
        "LockedOut" => {
            "You have been locked out for entering a wrong password multiple times. Please wait a couple minutes and try again."
        }
        "CompromisedPassword" => {
            "This password has previously appeared in security leaks, please use another password."
        }
        "UnverifiedAccount" => {
            "This account is not activated! Please check your account's inbox and try again."
        }
        "TotpAlreadyEnabled" => "Multi-factor authentication is already enabled for this account.",
        "MissingPermission" => "You do not have permission to do this.",
        "Banned" => "You are banned from this server.",
        "FeatureDisabled" => "This feature is currently disabled.",
        "FailedValidation" | "InvalidProperty" | "InvalidFlagValue" | "IncorrectData" => {
            "Something you entered isn't valid. Check it and try again."
        }
        "InvalidOperation" => "This can't be done right now. Check what you entered and try again.",
        "OperationFailed" => "That didn't work. Try again in a moment.",
        "NotOwner" => "Only the owner can do this.",
        "OfficialAccount" => "You can't do this with an official account. To reply, open a ticket.",
        "UnknownApplication" => "This app doesn't exist any more.",
        "UnknownCommand" => "This command doesn't exist any more.",
        "CommandAlreadyExists" => "A command with this name already exists.",
        "SignedDeliveryRejected" => "That address didn't pass the test. Check it and try again.",
        "MissingIntent" => "This bot isn't allowed to do this.",
        "BotNeedsVerification" => "This bot needs to be verified before it can join more servers.",
        "BotNotVerified" => "Only a verified bot can have an official server.",
        "BotNotInServer" => "Add the bot to this server first, then try again.",
        "OfficialServerTaken" => "This server is already the official server of another bot.",
        _ => return None,
    })
}

/// The msgid for a failed outbox entry's error type
pub fn outbox_key(kind: &str) -> &'static str {
    kind_key(kind).unwrap_or("Failed to send")
}

/// The msgid for an API error, as the web shows it
pub fn error_key(e: &ApiError) -> &'static str {
    match e.kind() {
        Some(kind) => kind_key(&kind).unwrap_or("Something went wrong"),
        None if e.is_network() => "Reconnecting…",
        None => "Something went wrong",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(kind_key("InvalidSession"), Some("Please log in again."));
        assert_eq!(kind_key("Nope"), None);
        // the developer panel's refusals say what is wrong
        for kind in [
            "FailedValidation",
            "InvalidOperation",
            "NotOwner",
            "BotNotInServer",
            "BotNotVerified",
            "OfficialServerTaken",
            "CommandAlreadyExists",
        ] {
            assert!(kind_key(kind).is_some(), "{kind}");
        }
        assert_eq!(outbox_key("Nope"), "Failed to send");
        assert_eq!(error_key(&ApiError::Network("x".into())), "Reconnecting…");
    }
}
