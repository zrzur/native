//! The players' keys and times, apart from any window (so they are tested):
//! Space/K play or pause, left/right 5 s, J/L 10 s, 0-9 a tenth of the
//! file, Home/End its ends, M mute, F full screen; up/down the volume, full
//! screen only (in the chat they scroll it).

/// What a key asks of a player
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Toggle,
    /// seconds from here
    By(f64),
    /// a share of the whole file, 0..1
    To(f64),
    /// a step of the volume, of 1
    Volume(f32),
    Mute,
    Full,
}

pub fn act(key: &str) -> Option<Act> {
    Some(match key {
        "space" | "k" => Act::Toggle,
        "left" => Act::By(-5.),
        "right" => Act::By(5.),
        "j" => Act::By(-10.),
        "l" => Act::By(10.),
        "home" => Act::To(0.),
        "end" => Act::To(1.),
        "up" => Act::Volume(0.05),
        "down" => Act::Volume(-0.05),
        "m" => Act::Mute,
        "f" => Act::Full,
        k if k.len() == 1 => Act::To(k.parse::<u8>().ok()? as f64 / 10.),
        _ => return None,
    })
}

/// Where a jump lands (seconds), or `None` while the length is not known
pub fn target(act: Act, position: f64, duration: f64) -> Option<f64> {
    if !(duration.is_finite() && duration > 0.) {
        return None;
    }
    match act {
        Act::By(s) => Some((position + s).clamp(0., duration)),
        Act::To(share) => Some(share * duration),
        _ => None,
    }
}

/// The volume after a step, in whole percents (no 0.30000001)
pub fn volume_after(volume: f32, step: f32) -> f32 {
    ((volume + step) * 100.).round().clamp(0., 100.) / 100.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_jump_inside_the_file() {
        assert_eq!(target(act("left").unwrap(), 3., 60.), Some(0.));
        assert_eq!(target(act("l").unwrap(), 55., 60.), Some(60.));
        assert_eq!(target(act("5").unwrap(), 0., 60.), Some(30.));
        assert_eq!(target(act("end").unwrap(), 1., 60.), Some(60.));
        // a length not known yet: nothing to jump in
        assert_eq!(target(Act::By(5.), 0., 0.), None);
        assert_eq!(target(Act::To(0.5), 0., f64::NAN), None);
    }

    #[test]
    fn other_keys_are_not_the_players() {
        for k in ["a", "tab", "enter", "escape", "\u{0665}"] {
            assert_eq!(act(k), None, "{k}");
        }
    }

    #[test]
    fn volume_stays_in_range() {
        assert_eq!(volume_after(0.98, 0.05), 1.);
        assert_eq!(volume_after(0.02, -0.05), 0.);
        assert_eq!(volume_after(0.3, 0.05), 0.35);
    }
}
