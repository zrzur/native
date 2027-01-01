//! Whose name style a member's name wears in a server (proposal 0052,
//! role name styles). One rule for every place a member's name is drawn
//! (message headers, the member list, the role editor's preview):
//!
//! 1. Role name styles on (the server's default): the highest role of the
//!    member that has a name style (lowest `rank`) gives the font, the
//!    effect and the colours. A style without colours takes the member's
//!    role colour (their highest coloured role). The member's own name
//!    style does not show in that server at all.
//! 2. No such role, or the server switched role name styles off: the
//!    member's own font and effect; their own colours only when no role of
//!    theirs has a colour (a role colour wins, as on the web since
//!    2026-11-26).
//! 3. Outside a server: the member's own style, whole.
//!
//! No drawing here: the desktop turns [`Resolved`] into its `NameLook`.

use serde_json::Value;

/// Most colours in a name (`NAME_MAX_COLOURS`)
pub const MAX_COLOURS: usize = 5;

/// The name part of a style: a person's (`UserStyle`) or a role's
/// (`RoleNameStyle`); the same fields and values
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameParts {
    pub font: Option<String>,
    /// `#rrggbb`, at most five
    pub colours: Vec<String>,
    pub effect: Option<String>,
}

fn hex6(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

impl NameParts {
    /// From `{ name_font, name_colour, name_effect }` JSON; unknown or
    /// broken values are left out (the server checks them on save)
    pub fn from_json(v: &Value) -> Self {
        let text = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        NameParts {
            font: text("name_font").filter(|f| f != "default"),
            colours: v
                .get("name_colour")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|c| hex6(c))
                        .take(MAX_COLOURS)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            effect: text("name_effect"),
        }
    }

    /// Back to the JSON the server takes (`RoleNameStyle`); empty fields
    /// are left out, so an empty style is `{}`
    pub fn to_json(&self) -> Value {
        let mut o = serde_json::Map::new();
        if let Some(f) = &self.font {
            o.insert("name_font".into(), f.clone().into());
        }
        if !self.colours.is_empty() {
            o.insert("name_colour".into(), self.colours.clone().into());
        }
        if let Some(e) = &self.effect {
            o.insert("name_effect".into(), e.clone().into());
        }
        Value::Object(o)
    }

    /// Nothing chosen (the default font alone is nothing)
    pub fn is_empty(&self) -> bool {
        self.font.is_none() && self.colours.is_empty() && self.effect.is_none()
    }
}

/// One role of the member, as the rule needs it
#[derive(Clone, Copy, Debug)]
pub struct RoleEntry<'a> {
    /// lower is higher in the list
    pub rank: i64,
    /// the role colour (CSS, maybe a gradient)
    pub colour: Option<&'a str>,
    pub style: Option<&'a NameParts>,
}

/// Where the look came from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// a role's name style
    Role,
    /// the member's own
    Own,
    /// nothing chosen
    Plain,
}

/// How a member's name is drawn
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub font: Option<String>,
    pub effect: Option<String>,
    /// the name's own colours (a role style's or the member's), `#rrggbb`;
    /// empty: the name is drawn in `role_colour`, or the text colour
    pub colours: Vec<String>,
    /// the member's role colour: their highest coloured role's (CSS)
    pub role_colour: Option<String>,
    pub source: Source,
}

/// The highest of `roles` that has a style (lowest rank; on a tie the
/// first given), unless the server switched role name styles off
pub fn style_role<'a>(roles: &[RoleEntry<'a>], off: bool) -> Option<&'a NameParts> {
    if off {
        return None;
    }
    roles
        .iter()
        .filter(|r| r.style.is_some_and(|s| !s.is_empty()))
        .min_by_key(|r| r.rank)
        .and_then(|r| r.style)
}

/// The member's role colour: their highest role that has one
pub fn role_colour<'a>(roles: &[RoleEntry<'a>]) -> Option<&'a str> {
    roles
        .iter()
        .filter(|r| r.colour.is_some_and(|c| !c.is_empty()))
        .min_by_key(|r| r.rank)
        .and_then(|r| r.colour)
}

/// The rule (see the module docs). `roles` are the member's roles in this
/// server (empty outside one); `off` is the server's
/// `role_name_styles_disabled`.
pub fn resolve(own: Option<&NameParts>, roles: &[RoleEntry<'_>], off: bool) -> Resolved {
    let role_colour = role_colour(roles).map(str::to_owned);
    if let Some(style) = style_role(roles, off) {
        return Resolved {
            font: style.font.clone(),
            effect: style.effect.clone(),
            colours: style.colours.clone(),
            role_colour,
            source: Source::Role,
        };
    }
    match own.filter(|o| !o.is_empty()) {
        Some(own) => Resolved {
            font: own.font.clone(),
            effect: own.effect.clone(),
            colours: if role_colour.is_some() {
                vec![]
            } else {
                own.colours.clone()
            },
            role_colour,
            source: Source::Own,
        },
        None => Resolved {
            font: None,
            effect: None,
            colours: vec![],
            role_colour,
            source: Source::Plain,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parts(font: &str, colours: &[&str], effect: Option<&str>) -> NameParts {
        NameParts {
            font: Some(font.into()),
            colours: colours.iter().map(|c| c.to_string()).collect(),
            effect: effect.map(str::to_owned),
        }
    }

    #[test]
    fn reads_and_writes_the_server_json() {
        let v = json!({ "name_font": "kufi", "name_colour": ["#ff7a45", "red", "#FFD166"], "name_effect": "halo" });
        let p = NameParts::from_json(&v);
        assert_eq!(p, parts("kufi", &["#ff7a45", "#FFD166"], Some("halo")));
        assert_eq!(
            p.to_json(),
            json!({ "name_font": "kufi", "name_colour": ["#ff7a45", "#FFD166"], "name_effect": "halo" })
        );
        assert!(NameParts::from_json(&json!({ "name_font": "default" })).is_empty());
        assert_eq!(NameParts::default().to_json(), json!({}));
        let many = NameParts::from_json(
            &json!({ "name_colour": ["#000000", "#000001", "#000002", "#000003", "#000004", "#000005"] }),
        );
        assert_eq!(many.colours.len(), MAX_COLOURS);
    }

    #[test]
    fn the_highest_role_with_a_style_replaces_the_own_style() {
        let own = parts("script", &["#00ff00"], Some("sheen"));
        let mods = parts("kufi", &["#ff0000", "#0000ff"], Some("halo"));
        let vip = parts("mono", &[], None);
        let roles = [
            RoleEntry {
                rank: 5,
                colour: Some("#123456"),
                style: Some(&vip),
            },
            RoleEntry {
                rank: 1,
                colour: None,
                style: Some(&mods),
            },
            RoleEntry {
                rank: 3,
                colour: Some("#abcdef"),
                style: None,
            },
        ];
        let r = resolve(Some(&own), &roles, false);
        assert_eq!(r.source, Source::Role);
        assert_eq!(r.font.as_deref(), Some("kufi"));
        assert_eq!(r.effect.as_deref(), Some("halo"));
        assert_eq!(r.colours, vec!["#ff0000", "#0000ff"]);
        // the role colour is still the highest coloured role's
        assert_eq!(r.role_colour.as_deref(), Some("#abcdef"));
    }

    #[test]
    fn a_role_style_without_colours_takes_the_role_colour() {
        let own = parts("script", &["#00ff00"], Some("sheen"));
        let plain = parts("mono", &[], None);
        let roles = [RoleEntry {
            rank: 2,
            colour: Some("linear-gradient(90deg, #ff0000, #0000ff)"),
            style: Some(&plain),
        }];
        let r = resolve(Some(&own), &roles, false);
        assert_eq!(r.source, Source::Role);
        assert!(r.colours.is_empty(), "never the member's own colours");
        assert_eq!(r.effect, None, "never the member's own effect");
        assert_eq!(
            r.role_colour.as_deref(),
            Some("linear-gradient(90deg, #ff0000, #0000ff)")
        );
    }

    #[test]
    fn switched_off_or_no_styled_role_keeps_the_own_style() {
        let own = parts("script", &["#00ff00"], Some("sheen"));
        let mods = parts("kufi", &["#ff0000"], None);
        let styled = [RoleEntry {
            rank: 1,
            colour: None,
            style: Some(&mods),
        }];
        let r = resolve(Some(&own), &styled, true);
        assert_eq!(r.source, Source::Own);
        assert_eq!(r.colours, vec!["#00ff00"]);

        // a role colour wins over the own colour; font and effect stay
        let coloured = [RoleEntry {
            rank: 1,
            colour: Some("#abcdef"),
            style: None,
        }];
        let r = resolve(Some(&own), &coloured, false);
        assert_eq!(
            (r.source, r.font.as_deref(), r.effect.as_deref()),
            (Source::Own, Some("script"), Some("sheen"))
        );
        assert!(r.colours.is_empty());
        assert_eq!(r.role_colour.as_deref(), Some("#abcdef"));

        // outside a server: the own style whole
        let r = resolve(Some(&own), &[], false);
        assert_eq!(r.colours, vec!["#00ff00"]);
        assert_eq!(resolve(None, &[], false).source, Source::Plain);
    }

    #[test]
    fn an_empty_role_style_counts_as_none() {
        let empty = NameParts::default();
        let lower = parts("mono", &[], None);
        let roles = [
            RoleEntry {
                rank: 0,
                colour: None,
                style: Some(&empty),
            },
            RoleEntry {
                rank: 4,
                colour: None,
                style: Some(&lower),
            },
        ];
        assert_eq!(style_role(&roles, false), Some(&lower));
    }
}
