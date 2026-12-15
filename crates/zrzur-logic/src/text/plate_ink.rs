//! Port of `src/interface/channels/text/plateInk.ts`: the words of a member
//! row that sits on a nameplate take the theme's own ink with a halo of the
//! opposite tone. A name that carries a colour keeps it, with everything
//! inside it: the person's own chosen colour (`data-own-colour`), or a
//! server role colour (`data-role-colour`, when they chose none).
//!
//! The web says it with CSS selectors (kept below for reference); the app
//! asks [`plate_word`] for each run of text in a plated row.

/// `PLATE_INK`
pub const PLATE_INK: &str = "&[data-plated] > :not([data-nameplate]) *:not([data-own-colour], [data-own-colour] *, [data-role-colour], [data-role-colour] *)";
/// `PLATE_NAME_COLOUR`
pub const PLATE_NAME_COLOUR: &str = "&[data-plated] :is([data-own-colour], [data-role-colour])";
/// `PLATE_OWN_COLOUR`
pub const PLATE_OWN_COLOUR: &str = "&[data-plated] [data-own-colour]";

/// How a run of text in a member row draws
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlateWord {
    /// No plate: the row's usual colours
    Plain,
    /// The plate's ink (`--z-plate-ink`) and its halo
    Ink,
    /// The name's own chosen colour, no halo (its effect draws its own)
    OwnColour,
    /// The role colour, with the plate's halo so it reads on the art
    RoleColour,
}

impl PlateWord {
    /// Whether the plate's halo is drawn behind it
    pub fn halo(self) -> bool {
        matches!(self, Self::Ink | Self::RoleColour)
    }
}

/// The look of a run of text in a row: `plated` (the row has a nameplate),
/// and whether the text is in (or inside) a name with its own colour or a
/// role colour
pub fn plate_word(plated: bool, in_own_colour: bool, in_role_colour: bool) -> PlateWord {
    if !plated {
        PlateWord::Plain
    } else if in_own_colour {
        PlateWord::OwnColour
    } else if in_role_colour {
        PlateWord::RoleColour
    } else {
        PlateWord::Ink
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_and_status_take_the_ink() {
        assert_eq!(plate_word(true, false, false), PlateWord::Ink);
    }

    #[test]
    fn own_colour_kept_with_everything_inside() {
        assert_eq!(plate_word(true, true, false), PlateWord::OwnColour);
        assert!(!PlateWord::OwnColour.halo());
    }

    #[test]
    fn role_colour_kept_with_the_halo() {
        assert_eq!(plate_word(true, false, true), PlateWord::RoleColour);
        assert!(PlateWord::RoleColour.halo());
        assert_eq!(plate_word(false, false, true), PlateWord::Plain);
    }

    #[test]
    fn the_rule_the_member_list_draws_with() {
        // the web checks memberRowLook.ts spells these out
        assert!(PLATE_INK.contains(
            ":not([data-own-colour], [data-own-colour] *, [data-role-colour], [data-role-colour] *)"
        ));
        assert!(PLATE_NAME_COLOUR.contains("[data-role-colour]"));
        assert!(PLATE_OWN_COLOUR.ends_with("[data-own-colour]"));
    }
}
