//! (lane pages) What the Designs pages know without drawing: the community
//! API (`communityApi.ts`), design addresses (`designSlug.ts`), the gallery's
//! weave and paging (`gallery.ts`), the built-in looks, colours and name
//! fonts (`Looks.tsx`, `userStyleExtras.ts`, `nameStyles.ts`, `userStyle.ts`)
//! and their translated names (`styleLabels.tsx`, `Looks.tsx`).

use serde_json::{Map, Value, json};
use zrzur_i18n::{t, t_ctx};

// ------------------------------------------------------------ the views

/// `WallFilter`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    /// whole sets: a decoration, nameplate, effect and frame of one name
    Sets,
    Looks,
    Decorations,
    Nameplates,
    Effects,
    Frames,
    Colours,
    Name,
    Community,
}

impl Filter {
    pub fn path(self) -> &'static str {
        match self {
            Filter::All => "",
            Filter::Sets => "sets",
            Filter::Looks => "looks",
            Filter::Decorations => "decorations",
            Filter::Nameplates => "nameplates",
            Filter::Effects => "effects",
            Filter::Frames => "frames",
            Filter::Colours => "colours",
            Filter::Name => "name",
            Filter::Community => "community",
        }
    }

    /// The kinds the wall offers, as `DesignsHome` lists them.
    pub fn tabs() -> [(Filter, std::borrow::Cow<'static, str>); 8] {
        [
            (Filter::All, t("Everything")),
            (Filter::Sets, t("Sets")),
            (Filter::Decorations, t("Decorations")),
            (Filter::Nameplates, t("Nameplates")),
            (Filter::Effects, t("Effects")),
            (Filter::Frames, t("Frames")),
            (Filter::Colours, t("Colours")),
            (Filter::Name, t("Name")),
        ]
    }

    /// `CREATORS_ONLY`: the walls only creators fill.
    pub fn creators_only(self) -> bool {
        matches!(
            self,
            Filter::Decorations
                | Filter::Nameplates
                | Filter::Effects
                | Filter::Frames
                | Filter::Community
        )
    }
}

/// `View` of `Designs.tsx`: what the address after `/designs` shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum View {
    Home,
    Wall(Filter),
    Studio(Vec<String>),
    Favourites,
    Guide,
    Design(String),
}

pub fn view_of(path: &[String]) -> View {
    let first = path.first().map(String::as_str).unwrap_or("");
    if !first.is_empty() && parse_slug(first).is_some() {
        return View::Design(first.to_owned());
    }
    match first {
        "sets" => View::Wall(Filter::Sets),
        "decorations" => View::Wall(Filter::Decorations),
        "nameplates" => View::Wall(Filter::Nameplates),
        "effects" => View::Wall(Filter::Effects),
        "frames" => View::Wall(Filter::Frames),
        "colours" => View::Wall(Filter::Colours),
        "name" => View::Wall(Filter::Name),
        "favourites" => View::Favourites,
        "studio" => View::Studio(path[1..].to_vec()),
        "frame-guide" => View::Guide,
        _ => View::Home,
    }
}

// ------------------------------------------------------------- addresses

/// `DesignRef`
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Ref {
    Look(String),
    Decoration(String),
    Nameplate(String),
    Colours(String),
    Community(String),
}

fn is_community_id(s: &str) -> bool {
    s.len() == 26
        && s.bytes().all(|b| {
            b.is_ascii_digit()
                || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'L' | b'O' | b'U'))
        })
}

/// `parseDesignSlug`
pub fn parse_slug(slug: &str) -> Option<Ref> {
    if is_community_id(slug) {
        return Some(Ref::Community(slug.to_owned()));
    }
    let dash = slug.find('-')?;
    if dash < 1 {
        return None;
    }
    let (kind, id) = (&slug[..dash], &slug[dash + 1..]);
    if id.is_empty()
        || id.len() > 40
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let id = id.to_owned();
    match kind {
        "look" => Some(Ref::Look(id)),
        "decoration" => Some(Ref::Decoration(id)),
        "nameplate" => Some(Ref::Nameplate(id)),
        "colours" => Some(Ref::Colours(id)),
        _ => None,
    }
}

/// `designSlug`
pub fn slug_of(r: &Ref) -> String {
    match r {
        Ref::Community(id) => id.clone(),
        Ref::Look(id) => format!("look-{id}"),
        Ref::Decoration(id) => format!("decoration-{id}"),
        Ref::Nameplate(id) => format!("nameplate-{id}"),
        Ref::Colours(id) => format!("colours-{id}"),
    }
}

// ---------------------------------------------------------- built-in data

/// `LOOKS`: id, profile colours, name font, name colours.
pub const LOOKS: &[(&str, [u32; 2], &str, &[u32])] = &[
    (
        "night-glow",
        [0x3d1e6d, 0x035aa6],
        "bold",
        &[0x8e2de2, 0xe100ff],
    ),
    (
        "golden-hour",
        [0xff6b4a, 0xffb347],
        "serif",
        &[0xff9a44, 0xffcc33],
    ),
    (
        "deep-sea",
        [0x1e9bb8, 0x6fd3e8],
        "rounded",
        &[0x2193b0, 0x6dd5ed],
    ),
    ("fresh-mint", [0x11998e, 0x38ef7d], "rounded", &[0x38d39f]),
    ("blossom", [0xff9a9e, 0xfecfef], "script", &[0xff5c8a]),
    ("ember", [0xeb3349, 0xf45c43], "wide", &[0xff6b4a, 0xa66bff]),
    ("arcade", [0x0f2027, 0x2c5364], "pixel", &[0x3ec6e0]),
    ("storm", [0x00c6ff, 0x0072ff], "bold", &[0xffffff]),
    ("cosmos", [0x8b2be2, 0xe0218a], "wide", &[0xa66bff]),
    ("studio", [0x0f2027, 0x2c5364], "mono", &[0xffffff]),
    ("victory", [0xf7971e, 0xffd200], "serif", &[0xffd200]),
    ("winter", [0x2193b0, 0x6dd5ed], "rounded", &[0xffffff]),
];

/// `VIBES` (moods of looks), without "all".
pub const VIBES: &[(&str, &[&str])] = &[
    ("calm", &["deep-sea", "fresh-mint", "winter", "blossom"]),
    ("bold", &["ember", "arcade", "storm", "cosmos"]),
    ("warm", &["golden-hour", "ember", "victory", "blossom"]),
    ("night", &["night-glow", "cosmos", "studio", "arcade"]),
];

/// `THEME_PRESETS`
pub const THEME_PRESETS: &[(&str, [u32; 2])] = &[
    ("Sunset", [0xff6b4a, 0xffb347]),
    ("Ocean", [0x1e9bb8, 0x6fd3e8]),
    ("Grape", [0x8b2be2, 0xe0218a]),
    ("Mint", [0x11998e, 0x38ef7d]),
    ("Midnight", [0x0f2027, 0x2c5364]),
    ("Cherry", [0xeb3349, 0xf45c43]),
    ("Gold", [0xf7971e, 0xffd200]),
    ("Aurora", [0x00c6ff, 0x0072ff]),
    ("Rose", [0xff9a9e, 0xfecfef]),
    ("Forest", [0x134e5e, 0x71b280]),
    ("Neon", [0x00f260, 0x0575e6]),
    ("Candy", [0xff758c, 0xff7eb3]),
];

/// `NAME_FONTS` ids, without "default"; the weight each is drawn in.
pub const NAME_FONTS: &[(&str, u16)] = &[
    ("bubble", 700),
    ("hero", 700),
    ("castle", 700),
    ("rocker", 700),
    ("spooky", 700),
    ("orbit", 700),
    ("journal", 700),
    ("block", 700),
    ("royal", 700),
    ("jolly", 700),
    ("bold", 800),
    ("serif", 700),
    ("mono", 700),
    ("script", 700),
    ("pixel", 700),
    ("wide", 800),
    ("rounded", 800),
    ("geo", 700),
    ("modern", 700),
    ("elegant", 600),
    ("strong", 800),
    ("clear", 600),
    ("soft", 700),
    ("slab", 700),
    ("classic", 700),
    ("comic", 700),
    ("typewriter", 600),
    ("code", 600),
    ("kufi", 700),
];

/// The first colours of `NAME_SOLIDS` and `NAME_GRADIENTS` the wall shows
/// (the "all" wall takes four inks; the "name" wall all of these).
pub const NAME_SOLIDS: &[u32] = &[
    0xffffff, 0xd7dbea, 0xff8a80, 0xff6b4a, 0xff9a44, 0xffb347, 0xffd200, 0xf4e285, 0xc5e86c,
    0x7ee081, 0x38d39f, 0x5de0c8, 0x6dd5ed, 0x3ec6e0, 0x7fb8ff, 0xa5b4ff, 0xb794ff, 0xae78ff,
    0xd58bff, 0xf08cf0, 0xff8ac4, 0xff5c8a, 0xffb3c7, 0xe8c39e,
];
pub const NAME_GRADIENTS: &[[u32; 2]] = &[
    [0xff9a44, 0xffcc33],
    [0xff6b4a, 0xffb347],
    [0xff7a59, 0xffd166],
    [0xff8a80, 0xffd180],
    [0xffb199, 0xff6f91],
    [0xff5c8a, 0xffb347],
    [0xffd200, 0xff9a44],
    [0xfff27a, 0xff9e6d],
    [0xffe29f, 0xff8fa3],
    [0xf7c59f, 0xef8a62],
    [0xff6a88, 0xff99ac],
    [0xff758c, 0xff7eb3],
    [0xff5c8a, 0xff99dd],
    [0xff8ac4, 0xffc2e0],
    [0xf093fb, 0xf5576c],
    [0xff7eb3, 0xae78ff],
    [0xff6b4a, 0xae78ff],
    [0xff9ecb, 0xffd9a0],
    [0xffb3c7, 0xc6a6ff],
    [0xff8fb1, 0x7fb8ff],
    [0xb794ff, 0xff8ac4],
];

pub fn hex(c: u32) -> String {
    format!("#{c:06x}")
}

pub fn look(id: &str) -> Option<&'static (&'static str, [u32; 2], &'static str, &'static [u32])> {
    LOOKS.iter().find(|l| l.0 == id)
}

/// A look as the style it puts on you.
pub fn look_style(id: &str) -> Option<Value> {
    let l = look(id)?;
    Some(json!({
        "theme": [hex(l.1[0]), hex(l.1[1])],
        "name_font": l.2,
        "name_colour": l.3.iter().map(|c| hex(*c)).collect::<Vec<_>>(),
    }))
}

pub fn theme_style(id: &str) -> Option<Value> {
    let p = THEME_PRESETS.iter().find(|p| p.0 == id)?;
    Some(json!({ "theme": [hex(p.1[0]), hex(p.1[1])] }))
}

// ------------------------------------------------------------ the names

/// `useLookText`: name and line of a look.
pub fn look_text(id: &str) -> (String, String) {
    let (a, b) = match id {
        "night-glow" => (t("Night glow"), t("Violet light for late talks.")),
        "golden-hour" => (
            t("Golden hour"),
            t("Warm sunset colours and a golden name."),
        ),
        "deep-sea" => (t("Deep sea"), t("Cool blues with a touch of ice.")),
        "fresh-mint" => (t("Fresh mint"), t("Light, green and full of sparkle.")),
        "blossom" => (t("Blossom"), t("Soft pink and a handwritten name.")),
        "ember" => (t("Ember"), t("Bold reds and a wide name.")),
        "arcade" => (t("Arcade"), t("A pixel name on deep teal.")),
        "storm" => (t("Storm"), t("Bright blue and a bold white name.")),
        "cosmos" => (t("Cosmos"), t("Violet and pink, wide and bright.")),
        "studio" => (t("Studio"), t("A clean mono name on night blue.")),
        "victory" => (t("Victory"), t("Gold on gold for winners.")),
        "winter" => (t("Winter"), t("Calm blue and a soft white name.")),
        _ => return (id.to_owned(), String::new()),
    };
    (a.into_owned(), b.into_owned())
}

/// `useVibeText` and `useVibeLine`
pub fn vibe_text(id: &str) -> (String, String) {
    let (a, b) = match id {
        "calm" => (t("Calm"), t("Soft colours for long evenings.")),
        "bold" => (t("Bold"), t("Loud, bright and hard to miss.")),
        "warm" => (t("Warm"), t("Sunset tones and a little gold.")),
        "night" => (t("Night"), t("Made for the late shift.")),
        _ => (t("All"), std::borrow::Cow::Borrowed("")),
    };
    (a.into_owned(), b.into_owned())
}

/// `useStyleLabels().theme`
pub fn theme_label(id: &str) -> String {
    match id {
        "Sunset" => t("Sunset"),
        "Ocean" => t("Ocean"),
        "Grape" => t("Grape"),
        "Mint" => t("Mint"),
        "Midnight" => t("Midnight"),
        "Cherry" => t("Cherry"),
        "Gold" => t("Gold"),
        "Aurora" => t("Aurora"),
        "Rose" => t("Rose"),
        "Forest" => t("Forest"),
        "Neon" => t("Neon"),
        "Candy" => t("Candy"),
        _ => return id.to_owned(),
    }
    .into_owned()
}

/// `useNameFontLabel`
pub fn font_label(id: &str) -> String {
    match id {
        "default" => t("Default"),
        "bubble" => t_ctx("font", "Bubble"),
        "hero" => t_ctx("font", "Hero"),
        "castle" => t_ctx("font", "Castle"),
        "rocker" => t_ctx("font", "Rocker"),
        "spooky" => t_ctx("font", "Spooky"),
        "orbit" => t_ctx("font", "Orbit"),
        "journal" => t_ctx("font", "Journal"),
        "block" => t_ctx("font", "Block"),
        "royal" => t_ctx("font", "Royal"),
        "jolly" => t_ctx("font", "Jolly"),
        "bold" => t("Bold"),
        "serif" => t("Serif"),
        "mono" => t("Mono"),
        "script" => t("Script"),
        "pixel" => t("Pixel"),
        "wide" => t("Wide"),
        "rounded" => t("Rounded"),
        "geo" => t("Geometric"),
        "modern" => t("Modern"),
        "elegant" => t("Elegant"),
        "strong" => t("Strong"),
        "clear" => t_ctx("font", "Clear"),
        "soft" => t("Soft"),
        "slab" => t("Slab"),
        "classic" => t("Classic"),
        "comic" => t("Comic"),
        "typewriter" => t("Typewriter"),
        "code" => t_ctx("font", "Code"),
        "kufi" => t("Arabic sans"),
        _ => return id.to_owned(),
    }
    .into_owned()
}

/// The kind of a community design, in words (`DesignPage`).
pub fn kind_label(kind: &str) -> String {
    match kind {
        "Decoration" => t("Avatar decoration"),
        "Effect" => t("Profile effect"),
        "Frame" => t("Profile frame"),
        _ => t("Nameplate"),
    }
    .into_owned()
}

// ------------------------------------------------------- community items

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The style field a design fills (`useWearDesign`'s `kind`).
pub fn field_of(kind: &str) -> &'static str {
    match kind {
        "Nameplate" => "nameplate",
        "Effect" => "effect",
        "Frame" => "profile_frame",
        _ => "decoration",
    }
}

/// `wearOf`: what a community design puts on you.
pub fn wear_of(item: &Value) -> Value {
    let field = field_of(s(item, "kind"));
    let file = item
        .get("file")
        .and_then(|f| f.get("_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut m = Map::new();
    m.insert(field.into(), json!(format!("c:{}", s(item, "_id"))));
    m.insert(format!("{field}_file"), json!(file));
    Value::Object(m)
}

/// What a whole set puts on you: every design in it.
pub fn wear_of_set(set: &Value) -> Value {
    let mut all = Map::new();
    for design in designs_of(set) {
        if let Value::Object(one) = wear_of(design) {
            all.extend(one);
        }
    }
    Value::Object(all)
}

pub fn designs_of(set: &Value) -> impl Iterator<Item = &Value> {
    set.get("designs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The colours sets are found by, as the server names them, each with the
/// colour of its dot.
pub const TONES: &[(&str, u32)] = &[
    ("pink", 0xf472b6),
    ("red", 0xe5484d),
    ("gold", 0xe0a030),
    ("green", 0x3fae6a),
    ("blue", 0x4a8df0),
    ("purple", 0x9466e8),
    ("light", 0xe6e6ec),
    ("dark", 0x44444f),
];

pub fn tone_label(tone: &str) -> std::borrow::Cow<'static, str> {
    let key = match tone {
        "pink" => "Pink",
        "red" => "Red",
        "gold" => "Gold",
        "green" => "Green",
        "blue" => "Blue",
        "purple" => "Purple",
        "light" => "Light",
        _ => "Dark",
    };
    t_ctx("design colour", key)
}

/// `creatorName`
pub fn creator_name(c: Option<&Value>) -> String {
    let Some(c) = c else { return String::new() };
    let d = s(c, "display_name");
    if d.is_empty() {
        s(c, "username").to_owned()
    } else {
        d.to_owned()
    }
}

/// `communityFramesOpen`
pub fn frames_open(state: &crate::state::AppState) -> bool {
    state
        .config
        .as_ref()
        .is_some_and(|c| c.feature("community_frames"))
}

/// `PAGE`: community designs asked for at once, per kind.
pub const PAGE: usize = 48;
/// Whole sets asked for at once.
pub const SET_PAGE: usize = 24;
/// `PAGE_TILES`: tiles one "Show more" adds.
pub const PAGE_TILES: usize = 24;

/// `steady`: the same small number for the same design.
pub fn steady(id: &str, size: usize) -> usize {
    let mut hash: i32 = 0;
    for c in id.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(c as i32);
    }
    (hash.unsigned_abs() as usize) % size.max(1)
}

// --------------------------------------------------------------- styles

/// `sendableStyle`: the style as it is saved (the server replaces it whole).
pub fn sendable(style: &Value) -> Value {
    const CHOICES: [&str; 8] = [
        "theme",
        "name_font",
        "name_colour",
        "name_effect",
        "decoration",
        "nameplate",
        "effect",
        "profile_frame",
    ];
    const DESIGNS: [&str; 4] = ["decoration", "nameplate", "effect", "profile_frame"];
    let mut out = Map::new();
    for key in CHOICES {
        let Some(v) = style.get(key) else { continue };
        let empty = match v {
            Value::Array(a) => a.is_empty(),
            Value::String(s) => s.is_empty(),
            Value::Null => true,
            _ => false,
        };
        if empty || (DESIGNS.contains(&key) && !v.as_str().is_some_and(|s| s.starts_with("c:"))) {
            continue;
        }
        out.insert(key.into(), v.clone());
    }
    // a creator's effect keeps its file so it plays at once
    if style
        .get("effect")
        .and_then(Value::as_str)
        .is_some_and(|e| e.starts_with("c:"))
        && let Some(f) = style
            .get("effect_file")
            .filter(|f| f.as_str().is_some_and(|s| !s.is_empty()))
    {
        out.insert("effect_file".into(), f.clone());
    }
    Value::Object(out)
}

/// `isOn`: whether every piece of `wear` is on `style` (`_file` ignored).
pub fn is_on(style: &Value, wear: &Value) -> bool {
    let Some(w) = wear.as_object() else {
        return false;
    };
    w.iter()
        .filter(|(k, _)| !k.ends_with("_file"))
        .all(|(k, v)| style.get(k) == Some(v))
}

/// The style with `wear` put on, or taken off when it is on already
/// (a second tap on a tile).
pub fn toggled(style: &Value, wear: &Value) -> Value {
    let mut next = style.as_object().cloned().unwrap_or_default();
    let on = is_on(style, wear);
    if let Some(w) = wear.as_object() {
        for (k, v) in w {
            if on {
                next.remove(k);
            } else {
                next.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(parse_slug("look-ember"), Some(Ref::Look("ember".into())));
        assert_eq!(
            parse_slug("01HZZZZZZZZZZZZZZZZZZZZZZZ"),
            Some(Ref::Community("01HZZZZZZZZZZZZZZZZZZZZZZZ".into()))
        );
        assert_eq!(parse_slug("studio"), None);
        assert_eq!(parse_slug("frames"), None);
        assert_eq!(view_of(&["frames".into()]), View::Wall(Filter::Frames));
        assert_eq!(view_of(&["sets".into()]), View::Wall(Filter::Sets));
        assert_eq!(slug_of(&Ref::Colours("Ocean".into())), "colours-Ocean");
    }

    #[test]
    fn a_set_is_worn_and_taken_off_whole() {
        let set = json!({ "designs": [
            { "_id": "A", "kind": "Decoration", "file": { "_id": "a" } },
            { "_id": "B", "kind": "Effect", "file": { "_id": "b" } },
            { "_id": "C", "kind": "Frame", "file": { "_id": "c" } },
        ]});
        let wear = wear_of_set(&set);
        let mine = json!({ "nameplate": "c:N", "decoration": "c:old" });
        let on = toggled(&mine, &wear);
        assert!(is_on(&on, &wear));
        assert_eq!(on["nameplate"], "c:N");
        assert_eq!(on["profile_frame"], "c:C");
        assert_eq!(on["effect_file"], "b");
        let off = toggled(&on, &wear);
        assert_eq!(off, json!({ "nameplate": "c:N" }));
    }

    #[test]
    fn wearing() {
        let style = json!({"decoration": "c:A", "theme": ["#000000", "#111111"]});
        let wear = json!({"decoration": "c:A", "decoration_file": "f"});
        assert!(is_on(&style, &wear));
        let off = toggled(&style, &wear);
        assert!(off.get("decoration").is_none());
        let sent = sendable(&json!({"decoration": "x", "nameplate": "c:B", "theme": []}));
        assert_eq!(sent, json!({"nameplate": "c:B"}));
    }
}
