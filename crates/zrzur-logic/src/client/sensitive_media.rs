//! Port of `components/client/sensitiveMedia.ts`, `sensitiveMediaInput.ts` and the rules of
//! `sensitiveMediaWorker.ts` (workspace proposal 0026).
//!
//! Sensitive-media filter: pictures that a check on this device flags as sexual are blurred or
//! hidden, as the person chose for each kind of conversation. The check runs on the device;
//! nothing is sent anywhere, and the server only keeps the choice (`UserPrivacy.media_filter`).
//! It works the same in end-to-end encrypted conversations, because it looks at the picture
//! after it was decrypted.
//!
//! The server turns it on (`features.media_safety`) and says where the model is
//! (`features.media_safety.url`). Without a model nothing is flagged.
//!
//! The model (web): open_nsfw (Yahoo, BSD-2 weights, as exported by OpenNSFW2, MIT) as ONNX, run
//! with onnxruntime-web (wasm, one thread) in a worker. Input `[1, 224, 224, 3]` float32 (see
//! [`model_input`]), output `[safe, sexual]` probabilities. A native port needs an ONNX runtime
//! (e.g. the `ort` crate) plus an image decoder/resizer; this module keeps only the rules.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What the app does with a flagged picture (`MediaFilterAction`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaFilterAction {
    Show,
    Blur,
    Hide,
}

impl MediaFilterAction {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "Show" => Some(Self::Show),
            "Blur" => Some(Self::Blur),
            "Hide" => Some(Self::Hide),
            _ => None,
        }
    }
}

/// The choice for each kind of conversation (`MediaFilter`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFilter {
    /// Direct messages and groups with friends
    pub friends: MediaFilterAction,
    /// Direct messages and groups with everyone else
    pub others: MediaFilterAction,
    /// Server channels
    pub servers: MediaFilterAction,
}

/// What the server uses until the person chooses
pub const DEFAULT_MEDIA_FILTER: MediaFilter = MediaFilter {
    friends: MediaFilterAction::Show,
    others: MediaFilterAction::Blur,
    servers: MediaFilterAction::Blur,
};

/// The filter under 18 (or without a stated age), as the server keeps it: nothing shown
/// unblurred; pictures from people who aren't friends hidden unless blurring was chosen
pub fn filter_for_young(filter: MediaFilter) -> MediaFilter {
    use MediaFilterAction::*;
    MediaFilter {
        friends: if filter.friends == Show {
            Blur
        } else {
            filter.friends
        },
        others: if filter.others == Show {
            Hide
        } else {
            filter.others
        },
        servers: if filter.servers == Show {
            Blur
        } else {
            filter.servers
        },
    }
}

/// Where the on-device model is, when the server turns the filter on.
/// `features` is the server configuration's `features` object (or `Null` without a client).
pub fn media_safety_model(features: &Value) -> Option<String> {
    let feature = features.get("media_safety")?;
    let enabled = feature
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let url = feature.get("url").and_then(Value::as_str).unwrap_or("");
    if enabled && !url.is_empty() {
        Some(url.to_string())
    } else {
        None
    }
}

/// Whether this server knows the filter at all (for the settings page)
pub fn media_safety_on(features: &Value) -> bool {
    features
        .get("media_safety")
        .and_then(|f| f.get("enabled"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// The web's module-level state (`savedFilter`, `loading`): the signed-in person's filter as the
/// server last answered it. Keep one per signed-in session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaFilterMemory {
    saved: Option<MediaFilter>,
    loading: bool,
}

impl MediaFilterMemory {
    /// `myMediaFilter`: the saved filter (defaults until then); the young filter when
    /// `under_18` (`shield.isUnder18()`)
    pub fn my_media_filter(&self, under_18: bool) -> MediaFilter {
        let filter = self.saved.unwrap_or(DEFAULT_MEDIA_FILTER);
        if under_18 {
            filter_for_young(filter)
        } else {
            filter
        }
    }

    /// `rememberMediaFilter`: keep the filter the server answered (a partial `media_filter`
    /// object; missing or unknown fields take the defaults). `None` does nothing.
    pub fn remember_media_filter(&mut self, filter: Option<&Value>) {
        let Some(filter) = filter else { return };
        if filter.is_null() {
            return;
        }
        let pick = |key: &str, default: MediaFilterAction| {
            filter
                .get(key)
                .and_then(MediaFilterAction::parse)
                .unwrap_or(default)
        };
        self.saved = Some(MediaFilter {
            friends: pick("friends", DEFAULT_MEDIA_FILTER.friends),
            others: pick("others", DEFAULT_MEDIA_FILTER.others),
            servers: pick("servers", DEFAULT_MEDIA_FILTER.servers),
        });
    }

    /// `loadMediaFilter`, first half: whether to fetch the privacy settings now
    /// (`GET /users/@me/privacy`, the SDK's `client.users.fetchPrivacy()`). Marks it loading.
    pub fn begin_load(&mut self, signed_in: bool) -> bool {
        if self.loading || self.saved.is_some() || !signed_in {
            return false;
        }
        self.loading = true;
        true
    }

    /// `loadMediaFilter`, second half: the privacy response (`Ok`) or a failure (`Err`, which
    /// lets the next picture try again).
    pub fn finish_load(&mut self, privacy: Result<&Value, ()>) {
        match privacy {
            Ok(privacy) => self.remember_media_filter(privacy.get("media_filter")),
            Err(()) => self.loading = false,
        }
    }
}

/// What the app does with a flagged picture (`"blur" | "block"`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensitiveCover {
    Blur,
    Block,
}

/// Options of `sensitiveMediaAction`
#[derive(Clone, Copy, Debug)]
pub struct SensitiveMediaOptions<'a> {
    pub filter: MediaFilter,
    /// Type of the channel it was sent in
    pub channel_type: Option<&'a str>,
    /// Sent by the signed-in person: never covered
    pub from_self: bool,
    /// Sent by a friend
    pub from_friend: bool,
    /// The server blurs flagged pictures for every member
    pub server_filter: bool,
}

/// What to do with a flagged picture, from where it was sent and who sent it
pub fn sensitive_media_action(options: SensitiveMediaOptions) -> Option<SensitiveCover> {
    if options.from_self {
        return None;
    }
    let direct = matches!(options.channel_type, Some("DirectMessage") | Some("Group"));
    let mut action = if direct {
        if options.from_friend {
            options.filter.friends
        } else {
            options.filter.others
        }
    } else {
        options.filter.servers
    };
    // a server's own filter only tightens
    if !direct && options.server_filter && action == MediaFilterAction::Show {
        action = MediaFilterAction::Blur;
    }
    match action {
        MediaFilterAction::Blur => Some(SensitiveCover::Blur),
        MediaFilterAction::Hide => Some(SensitiveCover::Block),
        MediaFilterAction::Show => None,
    }
}

/// `sensitiveMediaFor(message)`: from the message's channel type, author (`self`,
/// `relationship`) and the channel's server `mediaFilter` flag.
pub fn sensitive_media_for(
    memory: &MediaFilterMemory,
    under_18: bool,
    channel_type: Option<&str>,
    author_is_self: bool,
    author_relationship: Option<&str>,
    server_media_filter: bool,
) -> Option<SensitiveCover> {
    sensitive_media_action(SensitiveMediaOptions {
        filter: memory.my_media_filter(under_18),
        channel_type,
        from_self: author_is_self,
        from_friend: author_relationship == Some("Friend"),
        server_filter: server_media_filter,
    })
}

/// Score at or above which a picture counts as flagged
pub const FLAG_SCORE: f64 = 0.8;

/// A picture the model can't answer for in this time counts as not flagged (ms)
pub const CHECK_TIMEOUT_MS: u64 = 20_000;

/// Whether a check's answer counts as flagged; a failed check counts as not flagged (the cover
/// is a help, not a guarantee, and a broken model must not hide every picture)
pub fn score_flagged<E>(score: Result<f64, E>) -> bool {
    matches!(score, Ok(s) if s >= FLAG_SCORE)
}

/// One answer per picture for this visit (`answers` in the web)
#[derive(Clone, Debug, Default)]
pub struct FlagAnswers {
    answers: HashMap<String, bool>,
}

impl FlagAnswers {
    /// The kept answer, if this picture was checked already
    pub fn known(&self, picture_url: &str) -> Option<bool> {
        self.answers.get(picture_url).copied()
    }

    /// `isFlagged`: the kept answer, or run `check` once and keep its answer
    pub fn is_flagged<E>(
        &mut self,
        picture_url: &str,
        check: impl FnOnce(&str) -> Result<f64, E>,
    ) -> bool {
        if let Some(known) = self.known(picture_url) {
            return known;
        }
        let flagged = score_flagged(check(picture_url));
        self.answers.insert(picture_url.to_string(), flagged);
        flagged
    }

    /// Keep an answer computed elsewhere (e.g. on a worker thread)
    pub fn remember(&mut self, picture_url: &str, score: Result<f64, ()>) -> bool {
        let flagged = score_flagged(score);
        self.answers.insert(picture_url.to_string(), flagged);
        flagged
    }

    /// `setPictureCheck` clears the answers
    pub fn clear(&mut self) {
        self.answers.clear();
    }
}

// ---- sensitiveMediaInput.ts / sensitiveMediaWorker.ts ----

/// open_nsfw's mean, in BGR order
pub const MEAN_BGR: [f32; 3] = [104.0, 117.0, 123.0];
/// The picture is first drawn (stretched) to this square size
pub const RESIZE_TO: u32 = 256;
/// Then the centre `MODEL_SIZE` square is read, from this offset
pub const CROP_OFFSET: u32 = 16;
/// The model's picture size
pub const MODEL_SIZE: u32 = 224;
/// The model's input tensor shape (channels last)
pub const INPUT_SHAPE: [usize; 4] = [1, 224, 224, 3];

/// The model's input from a 224 x 224 RGBA picture: open_nsfw's own preparation (BGR order,
/// mean subtracted, one row after the other, channels last)
pub fn model_input(rgba: &[u8]) -> Vec<f32> {
    let pixels = rgba.len() / 4;
    let mut out = vec![0.0f32; pixels * 3];
    for i in 0..pixels {
        let r = rgba[i * 4] as f32;
        let g = rgba[i * 4 + 1] as f32;
        let b = rgba[i * 4 + 2] as f32;
        out[i * 3] = b - MEAN_BGR[0];
        out[i * 3 + 1] = g - MEAN_BGR[1];
        out[i * 3 + 2] = r - MEAN_BGR[2];
    }
    out
}

/// `getImageData(16, 16, 224, 224)` of a 256 x 256 RGBA picture
pub fn center_crop(rgba_256: &[u8]) -> Vec<u8> {
    let side = RESIZE_TO as usize;
    let off = CROP_OFFSET as usize;
    let size = MODEL_SIZE as usize;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in off..off + size {
        let start = (y * side + off) * 4;
        match rgba_256.get(start..start + size * 4) {
            Some(row) => out.extend_from_slice(row),
            None => out.extend(std::iter::repeat_n(0u8, size * 4)),
        }
    }
    out
}

/// The score from the model's output `[safe, sexual]`; 0 when there is no second value
pub fn score_from_output(probabilities: &[f32]) -> f64 {
    if probabilities.len() > 1 {
        probabilities[1] as f64
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::MediaFilterAction::*;
    use super::*;
    use serde_json::json;

    fn opts(filter: MediaFilter, channel_type: &str) -> SensitiveMediaOptions<'_> {
        SensitiveMediaOptions {
            filter,
            channel_type: Some(channel_type),
            from_self: false,
            from_friend: false,
            server_filter: false,
        }
    }

    #[test]
    fn follows_the_choice_for_each_kind_of_conversation() {
        let filter = MediaFilter {
            friends: Show,
            others: Hide,
            servers: Blur,
        };
        assert_eq!(
            sensitive_media_action(SensitiveMediaOptions {
                from_friend: true,
                ..opts(filter, "DirectMessage")
            }),
            None
        );
        assert_eq!(
            sensitive_media_action(opts(filter, "Group")),
            Some(SensitiveCover::Block)
        );
        assert_eq!(
            sensitive_media_action(opts(filter, "TextChannel")),
            Some(SensitiveCover::Blur)
        );
    }

    #[test]
    fn never_covers_your_own_pictures() {
        let filter = MediaFilter {
            friends: Hide,
            others: Hide,
            servers: Hide,
        };
        assert_eq!(
            sensitive_media_action(SensitiveMediaOptions {
                from_self: true,
                ..opts(filter, "TextChannel")
            }),
            None
        );
    }

    #[test]
    fn server_filter_tightens_but_never_loosens() {
        let show = MediaFilter {
            friends: Show,
            others: Show,
            servers: Show,
        };
        assert_eq!(
            sensitive_media_action(SensitiveMediaOptions {
                server_filter: true,
                ..opts(show, "TextChannel")
            }),
            Some(SensitiveCover::Blur)
        );
        let hide = MediaFilter {
            servers: Hide,
            ..show
        };
        assert_eq!(
            sensitive_media_action(SensitiveMediaOptions {
                server_filter: true,
                ..opts(hide, "TextChannel")
            }),
            Some(SensitiveCover::Block)
        );
        assert_eq!(
            sensitive_media_action(SensitiveMediaOptions {
                server_filter: true,
                ..opts(show, "DirectMessage")
            }),
            None
        );
    }

    #[test]
    fn under_18_nothing_unblurred() {
        assert_eq!(
            filter_for_young(MediaFilter {
                friends: Show,
                others: Show,
                servers: Show
            }),
            MediaFilter {
                friends: Blur,
                others: Hide,
                servers: Blur
            }
        );
        assert_eq!(
            filter_for_young(MediaFilter {
                friends: Hide,
                others: Blur,
                servers: Hide
            }),
            MediaFilter {
                friends: Hide,
                others: Blur,
                servers: Hide
            }
        );
    }

    #[test]
    fn has_the_servers_defaults() {
        assert_eq!(
            serde_json::to_value(DEFAULT_MEDIA_FILTER).unwrap(),
            json!({ "friends": "Show", "others": "Blur", "servers": "Blur" })
        );
    }

    #[test]
    fn off_without_a_model() {
        assert_eq!(media_safety_model(&Value::Null), None);
        assert_eq!(
            media_safety_model(&json!({ "media_safety": { "enabled": true, "url": "" } })),
            None
        );
        assert_eq!(
            media_safety_model(
                &json!({ "media_safety": { "enabled": false, "url": "https://cdn/m.onnx" } })
            ),
            None
        );
        assert_eq!(
            media_safety_model(
                &json!({ "media_safety": { "enabled": true, "url": "https://cdn/m.onnx" } })
            ),
            Some("https://cdn/m.onnx".into())
        );
        assert!(media_safety_on(
            &json!({ "media_safety": { "enabled": true } })
        ));
        assert!(!media_safety_on(&json!({})));
    }

    #[test]
    fn flags_at_threshold_asks_once_failure_not_flagged() {
        let mut answers = FlagAnswers::default();
        let mut asked: Vec<String> = Vec::new();
        let mut run = |answers: &mut FlagAnswers, url: &str| {
            answers.is_flagged(url, |u| {
                asked.push(u.to_string());
                match u {
                    "broken" => Err(()),
                    "flagged" => Ok(0.93),
                    _ => Ok(0.2),
                }
            })
        };
        assert!(run(&mut answers, "flagged"));
        assert!(run(&mut answers, "flagged"));
        assert!(!run(&mut answers, "plain"));
        assert!(!run(&mut answers, "broken"));
        assert_eq!(asked, vec!["flagged", "plain", "broken"]);
        assert!(score_flagged::<()>(Ok(FLAG_SCORE)));
    }

    #[test]
    fn prepares_a_picture_as_open_nsfw_expects() {
        assert_eq!(
            model_input(&[200, 150, 100, 255]),
            vec![100.0 - 104.0, 150.0 - 117.0, 200.0 - 123.0]
        );
    }

    #[test]
    fn remembers_partial_filter_and_loads_once() {
        let mut memory = MediaFilterMemory::default();
        assert_eq!(memory.my_media_filter(false), DEFAULT_MEDIA_FILTER);
        assert_eq!(
            memory.my_media_filter(true),
            filter_for_young(DEFAULT_MEDIA_FILTER)
        );
        assert!(!memory.begin_load(false));
        assert!(memory.begin_load(true));
        assert!(!memory.begin_load(true));
        memory.finish_load(Err(()));
        assert!(memory.begin_load(true));
        memory.finish_load(Ok(&json!({ "media_filter": { "servers": "Hide" } })));
        assert_eq!(
            memory.my_media_filter(false),
            MediaFilter {
                servers: Hide,
                ..DEFAULT_MEDIA_FILTER
            }
        );
        assert!(!memory.begin_load(true));
        assert_eq!(
            sensitive_media_for(&memory, false, Some("Group"), false, Some("Friend"), false),
            None
        );
    }

    #[test]
    fn crops_the_centre_and_reads_the_score() {
        let mut big = vec![0u8; 256 * 256 * 4];
        big[(16 * 256 + 16) * 4] = 7;
        let crop = center_crop(&big);
        assert_eq!(crop.len(), 224 * 224 * 4);
        assert_eq!(crop[0], 7);
        assert_eq!(score_from_output(&[0.1, 0.9]) as f32, 0.9);
        assert_eq!(score_from_output(&[0.1]), 0.0);
    }
}
