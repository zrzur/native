//! Role name styles (proposal 0052): `name_style` on a role and
//! `role_name_styles_disabled` on a server. The pinned backend models do not
//! carry the two fields yet, so they are read here from the raw JSON (events
//! socket frames and REST answers) and kept by server and role, like
//! [`crate::embed_progress`]. A role's style is kept as the server sent it
//! (`{ name_font, name_colour, name_effect }`); the client's rule
//! (`zrzur_logic::text::role_name_style`) reads it. Additive: an old server
//! sends neither field and every name draws as before.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

#[derive(Default)]
struct ServerStyles {
    /// the server switched role name styles off
    off: bool,
    /// role id → its name style (only roles that have one)
    roles: HashMap<String, Value>,
}

static REGISTRY: LazyLock<Mutex<HashMap<String, ServerStyles>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn usable(style: Option<&Value>) -> Option<Value> {
    style
        .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
        .cloned()
}

/// A whole server object (`{ _id, owner, channels, roles, ... }`): its
/// roles' styles and its switch replace what was kept for it
fn note_server(o: &serde_json::Map<String, Value>) {
    let Some(id) = o.get("_id").and_then(Value::as_str) else {
        return;
    };
    let mut entry = ServerStyles {
        off: o
            .get("role_name_styles_disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        roles: HashMap::new(),
    };
    if let Some(Value::Object(roles)) = o.get("roles") {
        for (rid, role) in roles {
            if let Some(style) = usable(role.get("name_style")) {
                entry.roles.insert(rid.clone(), style);
            }
        }
    }
    if let Ok(mut r) = REGISTRY.lock() {
        r.insert(id.to_owned(), entry);
    }
}

fn is_server(o: &serde_json::Map<String, Value>) -> bool {
    o.get("_id").is_some_and(Value::is_string)
        && o.get("owner").is_some_and(Value::is_string)
        && o.get("channels").is_some_and(Value::is_array)
        && o.contains_key("default_permissions")
}

/// Looks through any JSON (an events frame, a REST answer) for servers and
/// for the events that change a role's style or the server's switch
pub fn note_value(v: &Value) {
    match v {
        Value::Object(o) => {
            if is_server(o) {
                note_server(o);
                return;
            }
            let id = o.get("id").and_then(Value::as_str);
            match (o.get("type").and_then(Value::as_str), id) {
                (Some("ServerRoleUpdate"), Some(server)) => {
                    let Some(role) = o.get("role_id").and_then(Value::as_str) else {
                        return;
                    };
                    let cleared = o
                        .get("clear")
                        .and_then(Value::as_array)
                        .is_some_and(|c| c.iter().any(|f| f.as_str() == Some("NameStyle")));
                    let style = o.get("data").and_then(|d| d.get("name_style"));
                    if let Ok(mut r) = REGISTRY.lock() {
                        let entry = r.entry(server.to_owned()).or_default();
                        if cleared {
                            entry.roles.remove(role);
                        }
                        match (style, usable(style)) {
                            (_, Some(style)) => {
                                entry.roles.insert(role.to_owned(), style);
                            }
                            // `name_style: {}` or null: none
                            (Some(_), None) => {
                                entry.roles.remove(role);
                            }
                            (None, None) => {}
                        }
                    }
                    return;
                }
                (Some("ServerRoleDelete"), Some(server)) => {
                    if let (Some(role), Ok(mut r)) =
                        (o.get("role_id").and_then(Value::as_str), REGISTRY.lock())
                        && let Some(entry) = r.get_mut(server)
                    {
                        entry.roles.remove(role);
                    }
                    return;
                }
                (Some("ServerUpdate"), Some(server)) => {
                    if let Some(off) = o
                        .get("data")
                        .and_then(|d| d.get("role_name_styles_disabled"))
                        .and_then(Value::as_bool)
                        && let Ok(mut r) = REGISTRY.lock()
                    {
                        r.entry(server.to_owned()).or_default().off = off;
                    }
                    return;
                }
                (Some("ServerDelete"), Some(server)) => {
                    if let Ok(mut r) = REGISTRY.lock() {
                        r.remove(server);
                    }
                    return;
                }
                _ => {}
            }
            for child in o.values() {
                if child.is_object() || child.is_array() {
                    note_value(child);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(note_value),
        _ => {}
    }
}

/// Frames that can carry a server or change a style: looked through
pub fn frame_matters(kind: &str) -> bool {
    matches!(
        kind,
        "Ready"
            | "ServerCreate"
            | "ServerUpdate"
            | "ServerRoleUpdate"
            | "ServerRoleDelete"
            | "ServerDelete"
    )
}

/// A REST answer's bytes: looked through only when they hold a field
pub fn note_bytes(bytes: &[u8]) {
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    if (has(b"\"name_style\"") || has(b"\"role_name_styles_disabled\""))
        && let Ok(v) = serde_json::from_slice::<Value>(bytes)
    {
        note_value(&v);
    }
}

/// The name style of a role, as the server sent it
pub fn role_style(server: &str, role: &str) -> Option<Value> {
    REGISTRY.lock().ok()?.get(server)?.roles.get(role).cloned()
}

/// The server switched role name styles off (members show their own)
pub fn switched_off(server: &str) -> bool {
    REGISTRY
        .lock()
        .ok()
        .and_then(|r| r.get(server).map(|e| e.off))
        .unwrap_or(false)
}

/// Sets a role's style directly (after the editor saved it; the desktop's
/// local preview command; tests). `None` or `{}` removes it.
pub fn set_role_style(server: &str, role: &str, style: Option<Value>) {
    let Ok(mut r) = REGISTRY.lock() else { return };
    let entry = r.entry(server.to_owned()).or_default();
    match usable(style.as_ref()) {
        Some(s) => {
            entry.roles.insert(role.to_owned(), s);
        }
        None => {
            entry.roles.remove(role);
        }
    }
}

/// Sets the server's switch directly (the settings page after a save; tests)
pub fn set_switched_off(server: &str, off: bool) {
    if let Ok(mut r) = REGISTRY.lock() {
        r.entry(server.to_owned()).or_default().off = off;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn server(id: &str, roles: Value, off: Option<bool>) -> Value {
        let mut s = json!({ "_id": id, "owner": "U", "name": "S", "channels": [], "default_permissions": 0, "roles": roles });
        if let Some(off) = off {
            s["role_name_styles_disabled"] = off.into();
        }
        s
    }

    #[test]
    fn ready_keeps_styles_and_the_switch() {
        let style = json!({ "name_font": "kufi", "name_colour": ["#ff7a45"] });
        note_value(&json!({ "type": "Ready", "servers": [
            server("S1", json!({ "R1": { "name": "Mods", "permissions": {"a":0,"d":0}, "name_style": style }, "R2": { "name": "All", "permissions": {"a":0,"d":0} } }), None),
            server("S2", json!({}), Some(true)),
        ] }));
        assert_eq!(role_style("S1", "R1"), Some(style));
        assert_eq!(role_style("S1", "R2"), None);
        assert!(!switched_off("S1"));
        assert!(switched_off("S2"));
        // a later copy of the server without the style replaces it
        note_value(&server(
            "S1",
            json!({ "R1": { "name": "Mods", "permissions": {"a":0,"d":0} } }),
            None,
        ));
        assert_eq!(role_style("S1", "R1"), None);
    }

    #[test]
    fn events_change_one_role_or_the_switch() {
        let style = json!({ "name_effect": "halo" });
        note_value(
            &json!({ "type": "ServerRoleUpdate", "id": "S3", "role_id": "R", "data": { "name_style": style }, "clear": [] }),
        );
        assert_eq!(role_style("S3", "R"), Some(style.clone()));
        // another field changes: the style stays
        note_value(
            &json!({ "type": "ServerRoleUpdate", "id": "S3", "role_id": "R", "data": { "name": "X" }, "clear": [] }),
        );
        assert_eq!(role_style("S3", "R"), Some(style.clone()));
        note_value(
            &json!({ "type": "ServerRoleUpdate", "id": "S3", "role_id": "R", "data": {}, "clear": ["NameStyle"] }),
        );
        assert_eq!(role_style("S3", "R"), None);
        set_role_style("S3", "R", Some(style.clone()));
        note_value(&json!({ "type": "ServerRoleDelete", "id": "S3", "role_id": "R" }));
        assert_eq!(role_style("S3", "R"), None);

        note_value(
            &json!({ "type": "ServerUpdate", "id": "S3", "data": { "role_name_styles_disabled": true }, "clear": [] }),
        );
        assert!(switched_off("S3"));
        note_value(
            &json!({ "type": "ServerUpdate", "id": "S3", "data": { "name": "Y" }, "clear": [] }),
        );
        assert!(switched_off("S3"));
        note_value(
            &json!({ "type": "ServerUpdate", "id": "S3", "data": { "role_name_styles_disabled": false }, "clear": [] }),
        );
        assert!(!switched_off("S3"));
        assert!(frame_matters("ServerRoleUpdate") && !frame_matters("Message"));
    }

    #[test]
    fn rest_bytes_are_read_only_with_a_field() {
        note_bytes(br#"{"_id":"S4","owner":"U","channels":[],"default_permissions":0,"roles":{"R":{"name_style":{"name_font":"mono"}}}}"#);
        assert_eq!(role_style("S4", "R"), Some(json!({ "name_font": "mono" })));
        set_role_style("S4", "R", Some(json!({})));
        assert_eq!(role_style("S4", "R"), None);
    }
}
