//! Port of `components/client/resources.ts`.
//!
//! The web makes three TanStack queries (cached by key, errors thrown to the page). What is left
//! without the query library: each resource's cache key and the request it makes. The app keeps
//! the answers by [`Resource::key`] and drops them when the key changes (another account).

use serde_json::Value;

use super::wire::{ApiRequest, Method, enc};

/// One of the web's resources
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resource {
    /// `createMfaResource`: the current account's MFA configuration
    /// (`client.account.mfa()`, `GET /auth/mfa/`)
    Mfa { me: String },
    /// `createProfileResource` / `createOwnProfileResource`: a user's full profile
    /// (`fetchFullProfile`, `GET /users/:id/profile`; a 403 is a closed profile, not an error)
    Profile { user: String },
    /// `createOwnBotsResource`: the bots you own (`client.bots.fetchOwned()`, `GET /bots/@me`,
    /// answer `{ bots, users }`)
    OwnBots { me: String },
}

impl Resource {
    /// The query key (`["mfa", me]`, `["profile", user]`, `["bots", me]`)
    pub fn key(&self) -> [&str; 2] {
        match self {
            Self::Mfa { me } => ["mfa", me],
            Self::Profile { user } => ["profile", user],
            Self::OwnBots { me } => ["bots", me],
        }
    }

    /// The request it makes
    pub fn request(&self) -> ApiRequest {
        match self {
            Self::Mfa { .. } => ApiRequest::new(Method::Get, "/auth/mfa/", None),
            Self::Profile { user } => {
                ApiRequest::new(Method::Get, format!("/users/{}/profile", enc(user)), None)
            }
            Self::OwnBots { .. } => ApiRequest::new(Method::Get, "/bots/@me", None),
        }
    }
}

/// A full profile as `fetchFullProfile` reads it
#[derive(Clone, Debug, PartialEq)]
pub struct FullProfile {
    /// The profile fields as sent (`content`, `background`, …); empty when closed
    pub data: Value,
    /// `games`, when sent
    pub games: Option<Value>,
    /// `connections`, when sent
    pub connections: Option<Value>,
    /// `private === true`
    pub private: bool,
    /// The profile is not open to you (the server said 403)
    pub closed: bool,
}

/// `fetchFullProfile`'s reading: `Ok(answer)` or the HTTP status of the failure. `None`: a
/// real failure (the web throws it to the page).
pub fn read_full_profile(answer: Result<&Value, u16>) -> Option<FullProfile> {
    match answer {
        Ok(data) => Some(FullProfile {
            data: data.clone(),
            games: data.get("games").filter(|v| !v.is_null()).cloned(),
            connections: data.get("connections").filter(|v| !v.is_null()).cloned(),
            private: data.get("private").and_then(Value::as_bool) == Some(true),
            closed: false,
        }),
        Err(403) => Some(FullProfile {
            data: Value::Object(Default::default()),
            games: None,
            connections: None,
            private: false,
            closed: true,
        }),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_and_routes() {
        let me = "ME".to_string();
        assert_eq!(Resource::Mfa { me: me.clone() }.key(), ["mfa", "ME"]);
        assert_eq!(Resource::OwnBots { me }.request().path, "/bots/@me");
        assert_eq!(
            Resource::Profile { user: "U".into() }.request().path,
            "/users/U/profile"
        );
    }

    #[test]
    fn closed_profile_is_not_an_error() {
        assert!(read_full_profile(Err(403)).unwrap().closed);
        assert!(read_full_profile(Err(500)).is_none());
        let full = read_full_profile(Ok(
            &json!({ "content": "hi", "private": true, "games": [] }),
        ))
        .unwrap();
        assert!(full.private && !full.closed);
        assert_eq!(full.games, Some(json!([])));
    }
}
