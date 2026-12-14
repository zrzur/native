//! The web client's markdown tests, ported, with Arabic and mixed-direction
//! cases and the helpers' own tests.

use zrzur_markdown::*;

const ID: &str = "01FD58YK5W7QRV5H3D64KTQYX3";
const CMD: &str = "01HZX5Q8J9K2M3N4P5R6S7T8V9";

fn t(s: &str) -> Inline {
    Inline::Text(s.into())
}

/// The inline content of the only (or first) paragraph.
fn para(content: &str) -> Vec<Inline> {
    match parse(content).blocks.into_iter().next() {
        Some(Block::Paragraph { content, .. }) => content,
        other => panic!("not a paragraph: {other:?}"),
    }
}

// --- textMarks.test.ts -------------------------------------------------------

#[test]
fn underlines_double_underscores_and_keeps_stars_bold() {
    assert_eq!(
        para("__u__ **b**"),
        [
            Inline::Underline(vec![t("u")]),
            t(" "),
            Inline::Strong(vec![t("b")])
        ]
    );
    assert_eq!(
        para("__*ui*__"),
        [Inline::Underline(vec![Inline::Emphasis(vec![t("ui")])])]
    );
    assert_eq!(
        para("__**ub**__"),
        [Inline::Underline(vec![Inline::Strong(vec![t("ub")])])]
    );
    assert_eq!(
        para("___x___"),
        [Inline::Emphasis(vec![Inline::Underline(vec![t("x")])])]
    );
}

#[test]
fn makes_subtext_lines_small_and_only_those() {
    let doc = parse("normal\n-# small\n-# smaller\nnormal again");
    assert_eq!(
        doc.blocks,
        [
            Block::Paragraph {
                dir: Direction::Ltr,
                content: vec![t("normal")]
            },
            Block::Subtext {
                dir: Direction::Ltr,
                content: vec![t("small"), Inline::LineBreak, t("smaller")]
            },
            Block::Paragraph {
                dir: Direction::Ltr,
                content: vec![t("normal again")]
            },
        ]
    );
    let doc = parse("-# **bold** small");
    assert_eq!(
        doc.blocks,
        [Block::Subtext {
            dir: Direction::Ltr,
            content: vec![Inline::Strong(vec![t("bold")]), t(" small")]
        }]
    );
    // a mark in the middle of a line is only text
    assert_eq!(para("a -# b"), [t("a -# b")]);
    assert_eq!(para("-#nospace"), [t("-#nospace")]);
}

#[test]
fn quotes_the_rest_of_the_message_after_three_marks() {
    let doc = parse("before\n>>> one\ntwo\nthree");
    assert_eq!(
        doc.blocks[0],
        Block::Paragraph {
            dir: Direction::Ltr,
            content: vec![t("before")]
        }
    );
    let quotes: Vec<_> = doc
        .blocks
        .iter()
        .filter(|b| matches!(b, Block::Quote { .. }))
        .collect();
    assert_eq!(quotes.len(), 1);
    let Block::Quote { blocks, .. } = quotes[0] else {
        unreachable!()
    };
    assert_eq!(
        blocks[0],
        Block::Paragraph {
            dir: Direction::Ltr,
            content: vec![
                t("one"),
                Inline::LineBreak,
                t("two"),
                Inline::LineBreak,
                t("three")
            ]
        }
    );
    // a single > still quotes one line
    let doc = parse("> one\nafter");
    assert!(matches!(&doc.blocks[0], Block::Quote { blocks, .. } if blocks.len() == 1));
    assert!(matches!(&doc.blocks[1], Block::Paragraph { content, .. } if content == &[t("after")]));
    // inside code it is only text
    let doc = parse("```\n>>> not a quote\n```");
    assert!(doc.blocks.iter().all(|b| !matches!(b, Block::Quote { .. })));
}

#[test]
fn keeps_plus_lines_in_a_diff_block() {
    let doc = parse("```diff\n- red\n+ green\n```");
    assert_eq!(
        doc.blocks,
        [Block::CodeBlock {
            lang: Some("diff".into()),
            text: "- red\n+ green".into()
        }]
    );
    // outside code a + line is still not a list
    assert!(!matches!(parse("+ plus").blocks[0], Block::List { .. }));
}

#[test]
fn colours_ansi_code_blocks() {
    let doc = parse("```ansi\n\u{1b}[1;31mred\u{1b}[0m plain \u{1b}[4;44mblue\u{1b}[0m\n```");
    let Block::CodeBlock { lang, text } = &doc.blocks[0] else {
        panic!()
    };
    let CodeTone::Ansi(runs) = code_tone(lang.as_deref(), text) else {
        panic!()
    };
    assert_eq!(
        runs,
        [
            AnsiRun {
                text: "red".into(),
                fg: Some(31),
                bold: true,
                ..Default::default()
            },
            AnsiRun {
                text: " plain ".into(),
                ..Default::default()
            },
            AnsiRun {
                text: "blue".into(),
                bg: Some(44),
                underline: true,
                ..Default::default()
            },
        ]
    );
    assert!(runs.iter().all(|r| !r.text.contains('\u{1b}')));
}

#[test]
fn writes_fix_blocks_in_yellow() {
    let doc = parse("```fix\nyellow\n```");
    let Block::CodeBlock { lang, text } = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(code_tone(lang.as_deref(), text), CodeTone::Fix);
    assert_eq!(code_tone(Some("rust"), "x"), CodeTone::Plain);
}

#[test]
fn keeps_markdown_escapes_as_plain_marks() {
    assert_eq!(
        para("\\*\\*Text\\*\\* \\_\\_u\\_\\_ \\# no"),
        [t("**Text** __u__ # no")]
    );
}

#[test]
fn ansi_runs_read_codes_typed_as_text() {
    assert_eq!(
        ansi_runs("\\u001b[2;32mok\\u001b[0m"),
        [AnsiRun {
            text: "ok".into(),
            fg: Some(32),
            ..Default::default()
        }]
    );
}

#[test]
fn ansi_runs_reset_on_an_empty_code_and_ignore_others() {
    assert_eq!(
        ansi_runs("\u{1b}[31ma\u{1b}[mb\u{1b}[95mc"),
        [
            AnsiRun {
                text: "a".into(),
                fg: Some(31),
                ..Default::default()
            },
            AnsiRun {
                text: "b".into(),
                ..Default::default()
            },
            AnsiRun {
                text: "c".into(),
                ..Default::default()
            },
        ]
    );
    assert_eq!(ansi_colour(31), Some(0xdc322f));
    assert_eq!(ansi_colour(38), None);
}

// --- sanitise.test.ts --------------------------------------------------------

#[test]
fn a_message_starting_with_an_html_tag_stays_on_its_first_line() {
    let content = para("<b>not bold</b> after");
    assert!(!content.contains(&Inline::LineBreak));
    assert_eq!(content, [t("\u{200B}<b>not bold</b> after")]);
    assert_eq!(
        parse("<b>not bold</b> after").plain_text(),
        "<b>not bold</b> after"
    );
}

#[test]
fn still_renders_explicit_empty_lines() {
    let doc = parse("first\n\n\nsecond");
    let empty = Block::Paragraph {
        dir: Direction::Auto,
        content: vec![Inline::LineBreak],
    };
    assert_eq!(doc.blocks.len(), 4);
    assert!(matches!(&doc.blocks[0], Block::Paragraph { content, .. } if content == &[t("first")]));
    assert_eq!(doc.blocks[1], empty);
    assert_eq!(doc.blocks[2], empty);
    assert!(
        matches!(&doc.blocks[3], Block::Paragraph { content, .. } if content == &[t("second")])
    );
}

// --- massMentions.test.ts, mentions ---------------------------------------------

#[test]
fn here_is_the_mention_of_those_online() {
    assert_eq!(
        para("hi @here and @everyone"),
        [
            t("hi "),
            Inline::HereMention,
            t(" and "),
            Inline::EveryoneMention
        ]
    );
    assert_eq!(para("old @online"), [t("old "), Inline::HereMention]);
}

#[test]
fn reads_people_and_roles() {
    assert_eq!(
        para(&format!("<@{ID}> <%{ID}>")),
        [
            Inline::UserMention(ID.into()),
            t(" "),
            Inline::RoleMention(ID.into())
        ]
    );
    // not a ULID: only text
    assert_eq!(
        para(&format!("<@{}>", ID.to_lowercase())),
        [t(&format!("<@{}>", ID.to_lowercase()))]
    );
    // in code only text
    assert_eq!(
        para(&format!("`<@{ID}>`")),
        [Inline::Code(format!("<@{ID}>"))]
    );
}

#[test]
fn reads_channels() {
    assert_eq!(
        para(&format!("<#{ID}> is it")),
        [Inline::ChannelMention(ID.into()), t(" is it")]
    );
}

// --- commandMention.test.ts ------------------------------------------------------

fn command(name: &str) -> Inline {
    Inline::CommandMention {
        name: name.into(),
        id: CMD.into(),
    }
}

#[test]
fn matches_a_command_a_sub_command_and_a_group() {
    assert_eq!(
        para(&format!("try </ping:{CMD}> now")),
        [t("try "), command("ping"), t(" now")]
    );
    assert_eq!(para(&format!("</emoji add:{CMD}>")), [command("emoji add")]);
    assert_eq!(para(&format!("</a b c:{CMD}>")), [command("a b c")]);
}

#[test]
fn matches_localized_command_names() {
    assert_eq!(para(&format!("</مساعدة:{CMD}>")), [command("مساعدة")]);
}

#[test]
fn ignores_html_bad_ids_and_too_many_words() {
    assert_eq!(para("x </div>"), [t("x </div>")]);
    assert_eq!(para("</ping:notanid>"), [t("</ping:notanid>")]);
    assert_eq!(
        para(&format!("</a b c d:{CMD}>")),
        [t(&format!("</a b c d:{CMD}>"))]
    );
    assert_eq!(
        para(&format!("</Ping:{CMD}>")),
        [t(&format!("</Ping:{CMD}>"))]
    );
}

// --- timestampFormat.test.ts -------------------------------------------------------

#[test]
fn timestamps_with_every_letter_and_the_default() {
    assert_eq!(
        para("<t:1625923268>"),
        [Inline::Timestamp {
            unix: 1625923268,
            style: TimestampStyle::ShortDateTime
        }]
    );
    for (letter, style) in [
        ("t", TimestampStyle::ShortTime),
        ("T", TimestampStyle::LongTime),
        ("d", TimestampStyle::ShortDate),
        ("D", TimestampStyle::LongDate),
        ("f", TimestampStyle::ShortDateTime),
        ("F", TimestampStyle::LongDateTime),
        ("s", TimestampStyle::ShortDateShortTime),
        ("S", TimestampStyle::ShortDateLongTime),
        ("R", TimestampStyle::Relative),
    ] {
        assert_eq!(
            para(&format!("<t:1625923268:{letter}>")),
            [Inline::Timestamp {
                unix: 1625923268,
                style
            }]
        );
        assert_eq!(style.letter().to_string(), letter);
    }
    // an unknown letter is the default
    assert_eq!(
        TimestampStyle::from_letter(None),
        TimestampStyle::ShortDateTime
    );
    assert_eq!(
        TimestampStyle::from_letter(Some("x")),
        TimestampStyle::ShortDateTime
    );
    assert_eq!(
        para("<t:5:x>"),
        [Inline::Timestamp {
            unix: 5,
            style: TimestampStyle::ShortDateTime
        }]
    );
    assert!(TimestampStyle::Relative.is_relative());
}

#[test]
fn refuses_numbers_that_are_not_a_moment() {
    assert_eq!(timestamp_seconds("1625937668"), Some(1625937668));
    assert_eq!(timestamp_seconds("0"), Some(0));
    assert_eq!(timestamp_seconds("99999999999999999"), None);
    assert_eq!(timestamp_seconds("9000000000000"), None);
    assert_eq!(timestamp_seconds("12a"), None);
    // such a timestamp stays as the text written
    assert_eq!(para("<t:9000000000000:R>"), [t("<t:9000000000000:R>")]);
}

// --- remarkLinkify.test.ts, anchors ------------------------------------------------

#[test]
fn does_not_link_a_url_a_second_time_inside_a_link() {
    assert_eq!(
        para("https://zrzur.cc/Dm8w7T5p"),
        [Inline::Link {
            url: "https://zrzur.cc/Dm8w7T5p".into(),
            title: None,
            children: vec![t("https://zrzur.cc/Dm8w7T5p")]
        }]
    );
    assert_eq!(
        para("[https://example.com](https://zrzur.cc/b/01M70R4TN68KPSV0TYV7GV6K6E)"),
        [Inline::Link {
            url: "https://zrzur.cc/b/01M70R4TN68KPSV0TYV7GV6K6E".into(),
            title: None,
            children: vec![t("https://example.com")]
        }]
    );
}

#[test]
fn still_links_urls_in_plain_text() {
    let content = para("see https://example.com/a and more");
    assert!(matches!(&content[1], Inline::Link { url, .. } if url == "https://example.com/a"));
    let content = para("www.example.com");
    assert!(matches!(&content[0], Inline::Link { url, .. } if url == "http://www.example.com"));
    let content = para("mail me@example.com");
    assert!(matches!(&content[1], Inline::Link { url, .. } if url == "mailto:me@example.com"));
}

#[test]
fn only_web_mail_and_phone_links_are_links() {
    assert_eq!(para("[bad](javascript:alert(1))"), [t("bad")]);
    assert_eq!(para("[rel](/relative)"), [t("rel")]);
    assert!(matches!(&para("[tel](tel:+123)")[0], Inline::Link { .. }));
    assert!(matches!(
        &para("[mail](mailto:a@b.c)")[0],
        Inline::Link { .. }
    ));
    assert!(is_allowed_link("https://a.com"));
    assert!(!is_allowed_link("ftp://a.com"));
    assert!(!is_allowed_link("data:text/html,x"));
    assert!(!is_allowed_link(""));
}

#[test]
fn raw_html_is_only_text_and_images_are_not_drawn() {
    assert_eq!(
        para("text <span>html</span>"),
        [t("text <span>html</span>")]
    );
    assert_eq!(
        para("<script>alert(1)</script>"),
        [t("\u{200B}<script>alert(1)</script>")]
    );
    assert_eq!(
        parse("![img](https://a.com/x.png)").blocks,
        [Block::Paragraph {
            dir: Direction::Auto,
            content: vec![]
        }]
    );
}

#[test]
fn tells_a_masked_link_from_plain_text_and_the_same_site() {
    let yt = "https://www.youtube.com/watch?v=x";
    assert!(names_other_site("bank.example", yt));
    assert!(names_other_site("https://evil.example/watch", yt));
    assert!(!names_other_site("youtube.com/watch?v=x", yt));
    assert!(!names_other_site("https://WWW.YouTube.com/", yt));
    assert!(!names_other_site("watch this", yt));
    assert!(!names_other_site("Rick", yt));
}

// --- needsRich.test.ts, richPlugins.test.ts --------------------------------------

#[test]
fn rich_markdown_only_for_maths_and_code_with_a_language() {
    assert!(!needs_rich("hello **there** `inline` $5"));
    assert!(!needs_rich("```\nplain block\n```"));
    assert!(needs_rich("$$x^2$$"));
    assert!(needs_rich("```ts\nconst a = 1;\n```"));
    assert!(needs_rich("``` c++\nint a;\n```"));
}

#[test]
fn double_dollar_maths_and_single_dollars_as_text() {
    assert_eq!(
        para("a $$x^2$$ b"),
        [t("a "), Inline::Math("x^2".into()), t(" b")]
    );
    assert_eq!(para("costs $5 and $6"), [t("costs $5 and $6")]);
    assert_eq!(
        parse("$$\na+b\n$$").blocks,
        [Block::MathBlock { tex: "a+b".into() }]
    );
}

// --- flagAsset.test.ts -----------------------------------------------------------

#[test]
fn resolves_flags_and_pack_prefixed_flags() {
    assert_eq!(flag_asset_key("🇻🇳").as_deref(), Some("1f1fb-1f1f3"));
    assert_eq!(flag_asset_key("\u{200c}🇦"), None);
    assert_eq!(flag_asset_key("\u{E0E2}🇸🇾").as_deref(), Some("1f1f8-1f1fe"));
    assert_eq!(flag_asset_key("🇨🇶"), None);
    for text in ["VN", "A", "hello", "😀", "https://example.test", "🇻🇳🇸🇾"] {
        assert_eq!(flag_asset_key(text), None, "{text}");
    }
}

// --- spoilers ---------------------------------------------------------------------

#[test]
fn spoilers_hide_text_and_formatting() {
    assert_eq!(
        para("a ||b|| c"),
        [t("a "), Inline::Spoiler(vec![t("b")]), t(" c")]
    );
    assert_eq!(
        para("||a **b** c||"),
        [Inline::Spoiler(vec![
            t("a "),
            Inline::Strong(vec![t("b")]),
            t(" c")
        ])]
    );
    assert_eq!(
        para(&format!("||<@{ID}>||")),
        [Inline::Spoiler(vec![Inline::UserMention(ID.into())])]
    );
    // a link right before the end keeps the end
    let content = para("||https://example.com||");
    assert!(
        matches!(&content[0], Inline::Spoiler(inner) if matches!(&inner[0], Inline::Link { url, .. } if url == "https://example.com"))
    );
    // without its pair, `||` is text (the web drops it)
    assert_eq!(para("use a || b"), [t("use a || b")]);
}

// --- direction.dom.test.tsx --------------------------------------------------------

#[test]
fn each_paragraph_has_its_own_direction() {
    let doc = parse("السلام عليكم ورحمة الله\n\nWelcome to the Quran server!\n\nآية اليوم");
    let dirs: Vec<_> = doc
        .blocks
        .iter()
        .filter(
            |b| matches!(b, Block::Paragraph { content, .. } if content != &[Inline::LineBreak]),
        )
        .map(Block::direction)
        .collect();
    assert_eq!(dirs, [Direction::Rtl, Direction::Ltr, Direction::Rtl]);
}

#[test]
fn headings_list_items_quotes_and_cells_have_their_own() {
    let doc =
        parse("# عنوان\n\n- أول\n- second\n\n> اقتباس\n\n| اسم | name |\n| --- | --- |\n| أ | b |");
    let blocks: Vec<_> = doc
        .blocks
        .iter()
        .filter(|b| !matches!(b, Block::Paragraph { .. }))
        .collect();
    assert!(matches!(
        blocks[0],
        Block::Heading {
            dir: Direction::Rtl,
            level: 1,
            ..
        }
    ));
    let Block::List { items, .. } = blocks[1] else {
        panic!()
    };
    assert_eq!(
        items.iter().map(|i| i.dir).collect::<Vec<_>>(),
        [Direction::Rtl, Direction::Ltr]
    );
    assert!(matches!(
        blocks[2],
        Block::Quote {
            dir: Direction::Rtl,
            ..
        }
    ));
    let Block::Table { header, rows, .. } = blocks[3] else {
        panic!()
    };
    assert_eq!(
        header.iter().map(|c| c.dir).collect::<Vec<_>>(),
        [Direction::Rtl, Direction::Ltr]
    );
    assert_eq!(
        rows[0].iter().map(|c| c.dir).collect::<Vec<_>>(),
        [Direction::Rtl, Direction::Ltr]
    );
}

#[test]
fn lists_quotes_and_tables_read_in_the_direction_of_their_first_letter() {
    let doc = parse(
        [
            "- أول\n- second",
            "1. first\n2. ثاني",
            "> اقتباس",
            "| اسم | name |\n| --- | --- |\n| أ | b |",
        ]
        .join("\n\n")
        .as_str(),
    );
    let containers: Vec<_> = doc
        .blocks
        .iter()
        .filter(|b| !matches!(b, Block::Paragraph { .. }))
        .collect();
    assert!(matches!(
        containers[0],
        Block::List {
            dir: Direction::Rtl,
            ordered: false,
            ..
        }
    ));
    assert!(matches!(
        containers[1],
        Block::List {
            dir: Direction::Ltr,
            ordered: true,
            ..
        }
    ));
    assert!(matches!(
        containers[2],
        Block::Quote {
            dir: Direction::Rtl,
            ..
        }
    ));
    assert!(matches!(
        containers[3],
        Block::Table {
            dir: Direction::Rtl,
            ..
        }
    ));
}

#[test]
fn code_stays_left_to_right() {
    let doc = parse("```\nconst a = 1;\n```");
    assert_eq!(doc.blocks[0].direction(), Direction::Ltr);
    let doc = parse("```\nمرحبا\n```");
    assert_eq!(doc.blocks[0].direction(), Direction::Ltr);
}

// --- Arabic and mixed direction ----------------------------------------------------

fn dir_of(content: &str) -> Direction {
    parse(content).blocks[0].direction()
}

#[test]
fn mixed_direction_follows_the_first_letter() {
    assert_eq!(dir_of("Hello مرحبا"), Direction::Ltr);
    assert_eq!(dir_of("مرحبا hello"), Direction::Rtl);
    // numbers, emoji, mentions and code are not letters
    assert_eq!(dir_of("123 مرحبا"), Direction::Rtl);
    assert_eq!(dir_of("١٢٣ أرقام"), Direction::Rtl);
    assert_eq!(dir_of(&format!("<@{ID}> مرحبا")), Direction::Rtl);
    assert_eq!(dir_of("😀 مرحبا"), Direction::Rtl);
    assert_eq!(dir_of("`code` مرحبا"), Direction::Rtl);
    assert_eq!(dir_of("**مرحبا** world"), Direction::Rtl);
    assert_eq!(dir_of("[مرحبا](https://a.com) world"), Direction::Rtl);
    // nothing to read: the interface decides
    assert_eq!(dir_of("😀 123"), Direction::Auto);
    assert_eq!(dir_of(&format!("<@{ID}>")), Direction::Auto);
    // Hebrew and Persian are right to left too
    assert_eq!(dir_of("שלום"), Direction::Rtl);
    assert_eq!(dir_of("سلام دنیا"), Direction::Rtl);
}

#[test]
fn each_line_kind_keeps_its_direction() {
    let doc = parse("مرحبا بالعالم\n-# hello small");
    assert_eq!(doc.blocks[0].direction(), Direction::Rtl);
    assert!(matches!(
        doc.blocks[1],
        Block::Subtext {
            dir: Direction::Ltr,
            ..
        }
    ));
}

#[test]
fn arabic_formatting_and_tokens() {
    assert_eq!(
        para("**مرحبا** __عالم__ ||سر||"),
        [
            Inline::Strong(vec![t("مرحبا")]),
            t(" "),
            Inline::Underline(vec![t("عالم")]),
            t(" "),
            Inline::Spoiler(vec![t("سر")])
        ]
    );
    assert_eq!(
        para(&format!("مرحبا <@{ID}> كيف حالك؟")),
        [t("مرحبا "), Inline::UserMention(ID.into()), t(" كيف حالك؟")]
    );
}

#[test]
fn text_direction_skips_raw_tokens() {
    assert_eq!(
        text_direction(&format!("<@{ID}> مرحبا")),
        Some(Direction::Rtl)
    );
    assert_eq!(text_direction(":smile: hello"), Some(Direction::Ltr));
    assert_eq!(text_direction("123 !?"), None);
}

// --- big emoji, plain text, mentions ------------------------------------------------

#[test]
fn big_emoji_for_messages_of_only_emoji() {
    assert_eq!(parse("😀").emoji_size, Some(EmojiSize::Large));
    assert_eq!(parse("😀 🎉").emoji_size, Some(EmojiSize::Medium));
    assert_eq!(parse(&format!(":{ID}:")).emoji_size, Some(EmojiSize::Large));
    assert_eq!(parse("😀 hi").emoji_size, None);
    assert_eq!(
        parse_with("😀", Options { big_emoji: false }).emoji_size,
        None
    );
    assert_eq!(
        parse("😀").blocks,
        [Block::Paragraph {
            dir: Direction::Auto,
            content: vec![Inline::Emoji("😀".into())]
        }]
    );
    assert!(is_emoji_only("👍🏽👨‍👩‍👧🇺🇸"));
    assert!(!is_emoji_only("😀 a"));
}

#[test]
fn custom_and_unicode_emoji_tokens() {
    assert_eq!(
        para(&format!("a:{ID}:b 😀")),
        [
            t("a"),
            Inline::CustomEmoji(ID.into()),
            t("b "),
            Inline::Emoji("😀".into())
        ]
    );
    // the old emoji-pack mark is dropped
    assert_eq!(para("\u{E0E1}😀"), [Inline::Emoji("😀".into())]);
    assert_eq!(twemoji_key("👍🏽").as_deref(), Some("1f44d-1f3fd"));
}

struct Known;

impl Names for Known {
    fn user(&self, _: &str) -> Option<String> {
        Some("Maha".into())
    }
    fn channel(&self, _: &str) -> Option<String> {
        Some("general".into())
    }
    fn emoji(&self, _: &str) -> Option<String> {
        Some("party".into())
    }
}

#[test]
fn plain_text_for_notifications() {
    let doc = parse(&format!(
        "**hi** <@{ID}> in <#{ID}> :{ID}: ||secret||\n\n- one\n- two\n\n```\ncode\n```"
    ));
    assert_eq!(
        doc.plain_text_with(&Known),
        "hi @Maha in #general :party: ▒▒▒▒\n\none\ntwo\n\ncode"
    );
    assert_eq!(
        parse(&format!("hey <@{ID}>")).plain_text(),
        format!("hey <@{ID}>")
    );
    assert_eq!(parse("a\nb").plain_text(), "a\nb");
    assert_eq!(parse("first\n\n\nsecond").plain_text(), "first\n\n\nsecond");
    assert_eq!(parse("مرحبا __بالعالم__").plain_text(), "مرحبا بالعالم");
    assert_eq!(parse("").plain_text(), "");
}

#[test]
fn mentions_are_collected_once_and_not_from_code() {
    let doc = parse(&format!(
        "<@{ID}> <@{ID}> <%{ID}> @here <#{ID}> `@everyone`\n\n> <@01HZX5Q8J9K2M3N4P5R6S7T8V9>"
    ));
    let m = doc.mentions();
    assert_eq!(
        m.users,
        [ID.to_string(), "01HZX5Q8J9K2M3N4P5R6S7T8V9".to_string()]
    );
    assert_eq!(m.roles, [ID.to_string()]);
    assert_eq!(m.channels, [ID.to_string()]);
    assert!(m.here);
    assert!(!m.everyone);
    assert!(parse("nothing").mentions().is_empty());
}

#[test]
fn lists_tables_and_tasks() {
    let doc = parse("3. c\n4. d");
    assert!(
        matches!(&doc.blocks[0], Block::List { ordered: true, start: Some(3), tight: true, items, .. } if items.len() == 2)
    );
    let doc = parse("- [x] done\n- [ ] todo");
    let Block::List { items, .. } = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(items[0].checked, Some(true));
    assert_eq!(items[1].checked, Some(false));
    let doc = parse("| a | b |\n|:-|-:|\n| 1 | 2 |");
    let Block::Table {
        align,
        header,
        rows,
        ..
    } = &doc.blocks[0]
    else {
        panic!()
    };
    assert_eq!(align, &[Align::Left, Align::Right]);
    assert_eq!(header.len(), 2);
    assert_eq!(rows[0][1].content, [t("2")]);
}
