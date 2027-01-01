//! Applying the server's partial updates (`data` + `clear`) to objects.
//!
//! The backend sends `Partial*` objects (every field optional) and a list of
//! fields to clear. Like the web SDK's hydration, the partial's set fields are
//! merged in and the cleared ones removed. Merging goes through JSON so every
//! field the server adds later is merged too, without new client code.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// What clearing one field means for the stored object.
#[derive(Clone, Copy, Debug)]
pub enum Clear {
    /// Remove a key; the path may go one level deep (`"status.text"`).
    Remove(&'static str),
    /// Set a key to a value (fields whose "empty" is not absence).
    Set(&'static str, fn() -> Value),
}

/// Merges `partial` into `target`, then applies `clears`. Fields that are
/// `null` in the partial are left alone (absence means "unchanged").
/// On any failure the target is left unchanged.
pub fn apply<T, P>(target: &mut T, partial: &P, clears: &[Clear]) -> bool
where
    T: Serialize + DeserializeOwned,
    P: Serialize,
{
    let Ok(mut current) = serde_json::to_value(&*target) else {
        return false;
    };
    let Ok(changes) = serde_json::to_value(partial) else {
        return false;
    };
    merge(&mut current, &changes);
    for clear in clears {
        match clear {
            Clear::Remove(path) => remove_path(&mut current, path),
            Clear::Set(path, value) => set_path(&mut current, path, value()),
        }
    }
    match serde_json::from_value(current) {
        Ok(next) => {
            *target = next;
            true
        }
        Err(e) => {
            log::warn!("could not apply update: {e}");
            false
        }
    }
}

/// Shallow merge per object level, the way the server's `apply_options` works:
/// nested objects that the partial carries replace the stored ones, except
/// for plain maps of objects which merge key by key.
fn merge(target: &mut Value, changes: &Value) {
    let (Value::Object(t), Value::Object(c)) = (target, changes) else {
        return;
    };
    for (k, v) in c {
        if v.is_null() {
            continue;
        }
        t.insert(k.clone(), v.clone());
    }
}

fn remove_path(v: &mut Value, path: &str) {
    let mut parts = path.split('.');
    let first = parts.next().unwrap_or_default();
    match parts.next() {
        None => {
            if let Value::Object(m) = v {
                m.remove(first);
            }
        }
        Some(rest) => {
            if let Some(inner) = v.get_mut(first) {
                remove_path(inner, rest);
            }
        }
    }
}

fn set_path(v: &mut Value, path: &str, value: Value) {
    let mut parts = path.split('.');
    let first = parts.next().unwrap_or_default();
    match parts.next() {
        None => {
            if let Value::Object(m) = v {
                m.insert(first.into(), value);
            }
        }
        Some(rest) => {
            if let Some(inner) = v.get_mut(first) {
                set_path(inner, rest, value);
            }
        }
    }
}

/// Clear rules per field, matching the backend's `remove_field`
/// (`crates/core/database/src/models/*/model.rs`).
pub mod fields {
    use super::Clear::{self, Remove, Set};
    use serde_json::{Value, json};
    use zrzur_types::models::{
        FieldsChannel, FieldsMember, FieldsMessage, FieldsRole, FieldsServer, FieldsUser,
    };

    fn yes() -> Value {
        Value::Bool(true)
    }
    fn no() -> Value {
        Value::Bool(false)
    }
    fn empty_list() -> Value {
        json!([])
    }

    pub fn user(f: &FieldsUser) -> &'static [Clear] {
        match f {
            FieldsUser::Avatar => &[Remove("avatar")],
            FieldsUser::StatusText => &[
                Remove("status.text"),
                Remove("status.emoji"),
                Remove("status.expires_at"),
            ],
            FieldsUser::StatusPresence => &[Remove("status.presence")],
            FieldsUser::ProfileContent => &[Remove("profile.content")],
            FieldsUser::ProfileBackground => &[Remove("profile.background")],
            FieldsUser::DisplayName => &[Remove("display_name")],
            FieldsUser::Pronouns => &[Remove("pronouns")],
            FieldsUser::Style => &[Remove("style")],
            FieldsUser::ServerTag => &[Remove("server_tag")],
            #[allow(unreachable_patterns)]
            _ => &[],
        }
    }

    pub fn server(f: &FieldsServer) -> &'static [Clear] {
        match f {
            FieldsServer::Description => &[Remove("description")],
            FieldsServer::Categories => &[Remove("categories")],
            FieldsServer::SystemMessages => &[Remove("system_messages")],
            FieldsServer::Icon => &[Remove("icon")],
            FieldsServer::Banner => &[Remove("banner")],
            FieldsServer::RulesChannel => &[Remove("rules_channel")],
            FieldsServer::RulesScreening => &[Remove("rules_screening_since")],
            FieldsServer::Stats => &[Remove("stats")],
            FieldsServer::Lobby => &[Remove("lobby")],
            FieldsServer::VanityInvite => &[Remove("vanity_invite")],
            FieldsServer::Tickets => &[Remove("tickets")],
            FieldsServer::Tag => &[Remove("tag")],
            #[allow(unreachable_patterns)]
            _ => &[],
        }
    }

    pub fn channel(f: &FieldsChannel) -> &'static [Clear] {
        match f {
            FieldsChannel::Description => &[Remove("description")],
            FieldsChannel::Icon => &[Remove("icon")],
            FieldsChannel::DefaultPermissions => &[Remove("default_permissions")],
            FieldsChannel::Voice => &[Remove("voice")],
            FieldsChannel::Slowmode => &[Remove("slowmode")],
            FieldsChannel::RequestFor => &[Remove("request_for")],
            FieldsChannel::RequestSpam => &[Set("request_spam", no)],
            #[allow(unreachable_patterns)]
            _ => &[],
        }
    }

    pub fn member(f: &FieldsMember) -> &'static [Clear] {
        match f {
            FieldsMember::Nickname => &[Remove("nickname")],
            FieldsMember::Pronouns => &[Remove("pronouns")],
            FieldsMember::Avatar => &[Remove("avatar")],
            FieldsMember::Roles => &[Set("roles", empty_list)],
            FieldsMember::Timeout => &[Remove("timeout")],
            FieldsMember::CanReceive => &[Set("can_receive", yes)],
            FieldsMember::CanPublish => &[Set("can_publish", yes)],
            #[allow(unreachable_patterns)]
            _ => &[],
        }
    }

    pub fn role(f: &FieldsRole) -> &'static [Clear] {
        match f {
            FieldsRole::Colour => &[Remove("colour")],
            FieldsRole::Icon => &[Remove("icon")],
            // NameStyle, once the models know it
            #[allow(unreachable_patterns)]
            _ => &[Remove("name_style")],
        }
    }

    pub fn message(f: &FieldsMessage) -> &'static [Clear] {
        match f {
            FieldsMessage::Pinned => &[Remove("pinned")],
        }
    }

    /// Flattens a list of cleared fields into clear rules.
    pub fn all<F>(list: &[F], rule: fn(&F) -> &'static [Clear]) -> Vec<Clear> {
        list.iter().flat_map(|f| rule(f).iter().copied()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Status {
        #[serde(skip_serializing_if = "Option::is_none", default)]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        presence: Option<String>,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Obj {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        avatar: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        status: Option<Status>,
        #[serde(default)]
        flag: bool,
    }

    #[derive(Serialize)]
    struct Partial {
        name: Option<String>,
        avatar: Option<String>,
    }

    #[test]
    fn merges_set_fields_and_keeps_others() {
        let mut o = Obj {
            name: "a".into(),
            avatar: Some("x".into()),
            status: None,
            flag: false,
        };
        assert!(apply(
            &mut o,
            &Partial {
                name: Some("b".into()),
                avatar: None
            },
            &[]
        ));
        assert_eq!(o.name, "b");
        assert_eq!(o.avatar.as_deref(), Some("x"));
    }

    #[test]
    fn clears_nested_and_sets() {
        let mut o = Obj {
            name: "a".into(),
            avatar: Some("x".into()),
            status: Some(Status {
                text: Some("hi".into()),
                presence: Some("Online".into()),
            }),
            flag: false,
        };
        fn t() -> Value {
            Value::Bool(true)
        }
        let clears = [
            Clear::Remove("avatar"),
            Clear::Remove("status.text"),
            Clear::Set("flag", t),
        ];
        assert!(apply(
            &mut o,
            &Partial {
                name: None,
                avatar: None
            },
            &clears
        ));
        assert_eq!(o.avatar, None);
        assert_eq!(o.status.as_ref().unwrap().text, None);
        assert_eq!(
            o.status.as_ref().unwrap().presence.as_deref(),
            Some("Online")
        );
        assert!(o.flag);
    }

    #[test]
    fn real_user_update() {
        use zrzur_types::models::{FieldsUser, PartialUser, User};
        let mut user: User = serde_json::from_value(serde_json::json!({
            "_id": "01USER", "username": "maher", "discriminator": "0001",
            "avatar": { "_id": "f", "tag": "avatars", "filename": "a.png", "metadata": {"type":"Image","width":1,"height":1}, "content_type": "image/png", "size": 1 },
            "relationship": "None", "online": true
        }))
        .unwrap();
        let partial: PartialUser =
            serde_json::from_value(serde_json::json!({ "display_name": "Maher" })).unwrap();
        let clears = fields::all(&[FieldsUser::Avatar], fields::user);
        assert!(apply(&mut user, &partial, &clears));
        assert_eq!(user.display_name.as_deref(), Some("Maher"));
        assert!(user.avatar.is_none());
        assert_eq!(user.username, "maher");
    }
}
