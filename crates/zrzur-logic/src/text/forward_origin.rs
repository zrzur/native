//! Port of `components/app/interface/channels/text/forwardOrigin.ts`: where
//! "Forwarded" links back to.

/// `KnownChannel`: the parts of a channel the link reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownChannel {
    /// the app path of the channel, e.g. `/server/S1/channel/C1`
    pub path: String,
    /// the channel type, e.g. "TextChannel"
    pub kind: String,
    pub display_name: Option<String>,
    pub server_name: Option<String>,
}

/// The link: the path to open and the place it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginLink {
    pub path: String,
    pub place: String,
}

/// `originLink`: the original message, if this reader can open its channel
/// (`channel` looks up a channel the app knows). No lookup without a channel.
pub fn origin_link(
    origin_channel: Option<&str>,
    origin_message: &str,
    channel: impl Fn(&str) -> Option<KnownChannel>,
) -> Option<OriginLink> {
    let id = origin_channel.filter(|c| !c.is_empty())?;
    let source = channel(id)?;
    let name = source.display_name.clone().unwrap_or_default();
    let place = if source.kind == "TextChannel" {
        match &source.server_name {
            Some(server) => format!("#{name} · {server}"),
            None => format!("#{name}"),
        }
    } else {
        name
    };
    Some(OriginLink {
        path: format!("{}/{}", source.path, origin_message),
        place,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn links_when_known() {
        let link = origin_link(Some("C1"), "M1", |id| {
            (id == "C1").then(|| KnownChannel {
                path: "/server/S1/channel/C1".into(),
                kind: "TextChannel".into(),
                display_name: Some("general".into()),
                server_name: Some("Book Club".into()),
            })
        });
        assert_eq!(
            link,
            Some(OriginLink {
                path: "/server/S1/channel/C1/M1".into(),
                place: "#general · Book Club".into()
            })
        );
    }

    #[test]
    fn dm_or_group_by_name_only() {
        let link = origin_link(Some("C1"), "M1", |_| {
            Some(KnownChannel {
                path: "/channel/C1".into(),
                kind: "DirectMessage".into(),
                display_name: Some("layla".into()),
                server_name: None,
            })
        });
        assert_eq!(
            link,
            Some(OriginLink {
                path: "/channel/C1/M1".into(),
                place: "layla".into()
            })
        );
    }

    #[test]
    fn no_link_without_a_place() {
        let lookups = RefCell::new(Vec::<String>::new());
        let link = origin_link(None, "M1", |id| {
            lookups.borrow_mut().push(id.into());
            None
        });
        assert_eq!(link, None);
        assert!(lookups.borrow().is_empty());
    }

    #[test]
    fn no_link_when_unknown() {
        assert_eq!(origin_link(Some("C1"), "M1", |_| None), None);
    }
}
