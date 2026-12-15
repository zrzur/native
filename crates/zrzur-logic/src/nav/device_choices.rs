//! Port of `src/interface/navigation/channels/deviceChoices.ts`: the
//! microphone and speaker lists to pick from.

/// `DeviceChoice`: one device to pick; `detail` names what "default" is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceChoice {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
}

/// A device as the system lists it (`deviceId`, `label`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub device_id: String,
    pub label: String,
}

/// Strips a trailing ` (abcd:ef01)` (the USB ids Windows adds), the web's
/// `/\s*\([0-9a-f]{4}:[0-9a-f]{4}\)\s*$/i`.
fn strip_usb_ids(label: &str) -> &str {
    let trimmed = label.trim_end_matches(is_js_space);
    let bytes = trimmed.as_bytes();
    // "(xxxx:xxxx)" is 11 ASCII bytes
    if bytes.len() < 11 {
        return label;
    }
    let tail = &bytes[bytes.len() - 11..];
    let hex = |b: &u8| b.is_ascii_hexdigit();
    let ok = tail[0] == b'('
        && tail[1..5].iter().all(hex)
        && tail[5] == b':'
        && tail[6..10].iter().all(hex)
        && tail[10] == b')';
    if !ok {
        return label;
    }
    trimmed[..trimmed.len() - 11].trim_end_matches(is_js_space)
}

/// JavaScript's `\s` (and `trim`): Unicode white space plus U+FEFF.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `cleanDeviceName`: without the USB ids and, for the default entry, without
/// its "Default - " / "Standard - " prefix.
pub fn clean_device_name(label: &str, is_default: bool) -> String {
    let mut name = strip_usb_ids(label).trim_matches(is_js_space).to_string();
    if is_default {
        if let Some(dash) = name.find(" - ") {
            // the web counts UTF-16 units: `dash > 0 && dash < 24`
            let units = name[..dash].encode_utf16().count();
            if units > 0 && units < 24 {
                name = name[dash + 3..].trim_matches(is_js_space).to_string();
            }
        }
    }
    name
}

/// `audioDeviceChoices`: "default" first (with the device it stands for),
/// then the others; no "communications" entry, no row without an id, and not
/// the devices whose name after the last ":" is `hidden_name`.
pub fn audio_device_choices(
    devices: &[DeviceInfo],
    default_label: &str,
    hidden_name: Option<&str>,
) -> Vec<DeviceChoice> {
    let list: Vec<&DeviceInfo> = devices
        .iter()
        .filter(|d| match hidden_name {
            Some(h) if !h.is_empty() => d.label.rsplit(':').next() != Some(h),
            _ => true,
        })
        .collect();
    let current = list
        .iter()
        .find(|d| d.device_id == "default")
        .filter(|d| !d.label.is_empty())
        .map(|d| clean_device_name(&d.label, true))
        .unwrap_or_default();
    let mut choices = vec![DeviceChoice {
        id: "default".into(),
        label: default_label.into(),
        detail: (!current.is_empty()).then_some(current),
    }];
    for device in list {
        if !device.device_id.is_empty()
            && device.device_id != "default"
            && device.device_id != "communications"
        {
            choices.push(DeviceChoice {
                id: device.device_id.clone(),
                label: if device.label.is_empty() {
                    device.device_id.clone()
                } else {
                    clean_device_name(&device.label, false)
                },
                detail: None,
            });
        }
    }
    choices
}

/// `namesHidden`: the system hides names until access was allowed once.
pub fn names_hidden(choices: &[DeviceChoice]) -> bool {
    choices.len() > 1
        && choices
            .iter()
            .enumerate()
            .all(|(i, c)| i == 0 || c.label == c.id)
}

/// `canChooseSpeaker`: on the web, whether `setSinkId` exists. The native
/// app passes whether its audio backend can pick an output device.
pub fn can_choose_speaker(backend_can: bool) -> bool {
    backend_can
}

/// `withShortcut`: a label with its shortcut in brackets, if it has keys.
pub fn with_shortcut(label: &str, keys: Option<&str>) -> String {
    match keys {
        Some(k) if !k.is_empty() => format!("{label} ({k})"),
        _ => label.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, label: &str) -> DeviceInfo {
        DeviceInfo {
            device_id: id.into(),
            label: label.into(),
        }
    }
    fn ch(id: &str, label: &str, detail: Option<&str>) -> DeviceChoice {
        DeviceChoice {
            id: id.into(),
            label: label.into(),
            detail: detail.map(Into::into),
        }
    }

    #[test]
    fn default_first_named_by_system() {
        let list = audio_device_choices(
            &[
                dev("a", "USB mic"),
                dev("default", "Default - Built-in"),
                dev("b", ""),
            ],
            "Default",
            None,
        );
        assert_eq!(
            list,
            vec![
                ch("default", "Default", Some("Built-in")),
                ch("a", "USB mic", None),
                ch("b", "b", None)
            ]
        );
    }

    #[test]
    fn drops_usb_ids_and_communications() {
        let list = audio_device_choices(
            &[
                dev("default", "Standard - Microphone (PD100X) (352f:010c)"),
                dev(
                    "communications",
                    "Kommunikation - Microphone (PD100X) (352f:010c)",
                ),
                dev("a", "Microphone (PD100X) (352f:010c)"),
                dev("", ""),
            ],
            "Default",
            None,
        );
        assert_eq!(
            list,
            vec![
                ch("default", "Default", Some("Microphone (PD100X)")),
                ch("a", "Microphone (PD100X)", None)
            ]
        );
    }

    #[test]
    fn always_offers_default() {
        assert_eq!(
            audio_device_choices(&[], "Default", None),
            vec![ch("default", "Default", None)]
        );
    }

    #[test]
    fn leaves_out_virtual_mic() {
        let list = audio_device_choices(
            &[
                dev("a", "Mic"),
                dev("v", "Monitor of x:stoat-virtual-source"),
            ],
            "Default",
            Some("stoat-virtual-source"),
        );
        let ids: Vec<_> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["default", "a"]);
    }

    #[test]
    fn names_hidden_cases() {
        assert!(names_hidden(&[
            ch("default", "Default", None),
            ch("x", "x", None)
        ]));
        assert!(!names_hidden(&[
            ch("default", "Default", None),
            ch("x", "Mic", None)
        ]));
        assert!(!names_hidden(&[ch("default", "Default", None)]));
    }

    #[test]
    fn can_choose_speaker_follows_backend() {
        assert!(can_choose_speaker(true));
        assert!(!can_choose_speaker(false));
    }

    #[test]
    fn with_shortcut_cases() {
        assert_eq!(
            with_shortcut("Mute", Some("Ctrl+Shift+M")),
            "Mute (Ctrl+Shift+M)"
        );
        assert_eq!(with_shortcut("Mute", None), "Mute");
    }

    #[test]
    fn clean_name_edges() {
        assert_eq!(clean_device_name("Mic (ABCD:01ef)  ", false), "Mic");
        assert_eq!(
            clean_device_name("Mic (ABCD:01eg)", false),
            "Mic (ABCD:01eg)"
        );
        // a prefix of 24 or more is not a "Default - " prefix
        let long = "A much longer prefix text - Mic";
        assert_eq!(clean_device_name(long, true), long);
    }
}
