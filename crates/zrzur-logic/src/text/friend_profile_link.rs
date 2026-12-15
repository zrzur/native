//! Port of `src/interface/friendProfileLink.ts`: the link a friend-request
//! notification opens, `/friends?profile=<userId>`. The Friends page reads
//! it, opens that person's profile and takes the parameter off again.

use url::form_urlencoded;

use crate::common::js::{encode_uri_component, is_ulid, js_trim};

/// The search parameter that names the profile to open
pub const PROFILE_PARAM: &str = "profile";

/// `new URLSearchParams(search)`: the pairs, a leading `?` dropped
fn search_pairs(search: &str) -> Vec<(String, String)> {
    let query = search.strip_prefix('?').unwrap_or(search);
    form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

/// `profileLinkId`: the value of `?profile=`, trimmed; `None` when missing
/// or empty. Not checked here: a value that is not an id still deserves a
/// notice.
pub fn profile_link_id(search: &str) -> Option<String> {
    let pairs = search_pairs(search);
    let value = pairs
        .iter()
        .find(|(k, _)| k == PROFILE_PARAM)
        .map(|(_, v)| js_trim(v))?;
    (!value.is_empty()).then(|| value.to_string())
}

/// `isUserId`: a value with the shape of a user id
pub fn is_user_id(value: &str) -> bool {
    is_ulid(value, false)
}

/// `withoutProfileParam`: the search without `profile`, with its `?` when
/// anything is left, or ""
pub fn without_profile_param(search: &str) -> String {
    let pairs = search_pairs(search);
    if !pairs.iter().any(|(k, _)| k == PROFILE_PARAM) {
        return search.to_string();
    }
    let rest = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().filter(|(k, _)| k != PROFILE_PARAM))
        .finish();
    if rest.is_empty() {
        String::new()
    } else {
        format!("?{rest}")
    }
}

/// `friendProfilePath`: the relative link that opens a person's profile on
/// the Friends page
pub fn friend_profile_path(user_id: &str) -> String {
    format!("/friends?{PROFILE_PARAM}={}", encode_uri_component(user_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01HZX5Q2N7V3K8M4P6R9T0W1YA";

    #[test]
    fn reads_the_id() {
        assert_eq!(
            profile_link_id(&format!("?profile={ID}")).as_deref(),
            Some(ID)
        );
        assert_eq!(
            profile_link_id(&format!("?tab=pending&profile={ID}&x=1")).as_deref(),
            Some(ID)
        );
        assert_eq!(
            profile_link_id(&format!("profile={ID}")).as_deref(),
            Some(ID)
        );
        assert_eq!(
            profile_link_id(&format!("?profile=%20{ID}%20")).as_deref(),
            Some(ID)
        );
    }

    #[test]
    fn missing_or_empty() {
        assert_eq!(profile_link_id(""), None);
        assert_eq!(profile_link_id("?tab=pending"), None);
        assert_eq!(profile_link_id("?profile="), None);
        assert_eq!(profile_link_id("?profile=%20"), None);
        assert_eq!(
            profile_link_id("?profile=nobody").as_deref(),
            Some("nobody")
        );
    }

    #[test]
    fn user_ids() {
        assert!(is_user_id(ID));
        assert!(!is_user_id("nobody"));
        assert!(!is_user_id(&ID.to_lowercase()));
        assert!(!is_user_id(&format!("{ID}A")));
        assert!(!is_user_id("../../users/@me"));
        assert!(!is_user_id("01HZX5Q2N7V3K8M4P6R9T0W1YI"));
    }

    #[test]
    fn drops_the_param() {
        assert_eq!(without_profile_param(&format!("?profile={ID}")), "");
        assert_eq!(
            without_profile_param(&format!("?tab=pending&profile={ID}&x=1")),
            "?tab=pending&x=1"
        );
        assert_eq!(without_profile_param("?tab=pending"), "?tab=pending");
        assert_eq!(without_profile_param(""), "");
    }

    #[test]
    fn path() {
        let path = friend_profile_path(ID);
        assert_eq!(path, format!("/friends?profile={ID}"));
        assert_eq!(
            profile_link_id(&path[path.find('?').unwrap()..]).as_deref(),
            Some(ID)
        );
    }
}
