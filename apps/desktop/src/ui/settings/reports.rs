//! (lane setx) Feedback & reports → Reports & standing (`reports`), ported
//! from the web's `settings/user/safety/ReportsAndStanding.tsx`
//! (`ReportsAndStanding`, `Statement`, `StandingRow`, `ReportRow`) with the
//! labels of `safety/labels.ts` and the look of `safety/styles.ts`:
//! the account standing meter and the actions taken, with the DSA statement
//! and an appeal; the reports you sent, with the reviewer's questions.
//! `GET /safety/standing`, `GET /safety/reports`,
//! `POST /safety/standing/:id/appeal`, `POST /safety/reports/:id/info`.

use std::collections::HashMap;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, rgb,
};
use gpui_component::{Icon, input::TextareaState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{border_subtle, card_border, hrow, text};
use super::setx_kit::{self as kit, Load, start, tn, tx};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;

const LEVELS: [&str; 5] = ["Good", "Limited", "VeryLimited", "AtRisk", "Suspended"];
const REPORTS_SHOWN: usize = 5;
const CONTACT_EMAIL: &str = "support@zrzur.com";

fn category(c: &str) -> String {
    match c {
        "Harassment" => t("Harassment or bullying"),
        "HateOrThreats" => t("Hate or threats"),
        "Spam" => t("Spam"),
        "ScamFraud" => t("Scam or fraud"),
        "Impersonation" => t("Impersonation"),
        "MaliciousLinks" => t("Malicious links"),
        "Malware" => t("Malware"),
        "PrivacyViolation" => t("Privacy violation"),
        "PersonalInformation" => t("Sharing personal information"),
        "SexualContent" => t("Sexual or exploitative content"),
        "SelfHarm" => t("Self-harm or suicide"),
        "IllegalContent" => t("Illegal content"),
        "BotAbuse" => t("Bot abuse"),
        "MisleadingApplication" => t("Misleading application"),
        "UnauthorisedContent" => t("Unauthorised content"),
        "IntellectualProperty" => t("Copyright or trademark"),
        "Underage" => t("Under minimum age"),
        _ => t("Something else"),
    }
    .into_owned()
}

fn target_kind(k: &str) -> String {
    match k {
        "User" => t("User"),
        "Message" => t("Message"),
        "Server" => t("Server"),
        "Channel" => t("Channel"),
        "Bot" => t("Bot"),
        "Application" => t("Application"),
        "CommunityItem" => t("Community design"),
        "Attachment" => t("Attachment"),
        "Invite" => t("Invite link"),
        "Webhook" => t("Webhook"),
        "DiscoverServer" => t("Discover server listing"),
        "DiscoverBot" => t("Discover bot listing"),
        other => return other.to_owned(),
    }
    .into_owned()
}

fn receipt(s: &str) -> String {
    match s {
        "Submitted" => t("Received"),
        "InReview" => t("In review"),
        "NeedsInfo" => t("We need more information"),
        "ActionTaken" => t("Action taken"),
        "NoViolation" => t("No violation found"),
        _ => t("Closed"),
    }
    .into_owned()
}

fn action(a: &str) -> String {
    match a {
        "Warning" => t("Warning"),
        "RemoveMessage" => t("Message removed"),
        "SuspendAccount" => t("Account suspended"),
        "BanAccount" => t("Account banned"),
        "DisableBot" => t("Bot disabled"),
        "RemoveDiscoverListing" => t("Removed from Discover"),
        "SuspendCommunityItem" => t("Design suspended"),
        "SuspendCreator" => t("Creator access paused"),
        "ClearActivity" => t("Activity removed"),
        "BlockActivityApp" => t("App blocked from activities"),
        "BlockActivityPicture" => t("Picture blocked from activities"),
        "LimitContact" => t("New requests paused"),
        other => return other.to_owned(),
    }
    .into_owned()
}

fn appeal_status(a: &str) -> String {
    match a {
        "Pending" => t("Appeal pending"),
        "Upheld" => t("Appeal declined"),
        _ => t("Appeal accepted"),
    }
    .into_owned()
}

fn standing(level: &str) -> (String, String) {
    let (n, d) = match level {
        "Good" => ("All good", "Thanks for following the Zrzur guidelines."),
        "Limited" => (
            "Limited",
            "You have a recent violation. Keep to the guidelines and it will expire.",
        ),
        "VeryLimited" => ("Very limited", "You have several recent violations."),
        "AtRisk" => ("At risk", "Further violations may lead to a suspension."),
        _ => ("Suspended", "Your account is suspended."),
    };
    (t(n).into_owned(), t(d).into_owned())
}

/// `formatDate`: medium date, short time.
fn date(ms: i64) -> String {
    crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::ShortDateTime)
        .trim()
        .to_owned()
}

/// `Pill` of `safety/styles.ts`: 22 high, 12/650, tones.
fn pill(p: &Palette, label: impl Into<SharedString>, tone: Option<&str>) -> AnyElement {
    let (fg, bg): (Hsla, Hsla) = match tone {
        Some("warn") => (rgb(0x1b1300).into(), rgb(0xf5b942).into()),
        Some("ok") => (rgb(0x04170c).into(), p.success),
        Some("accent") => (gpui::white(), p.accent),
        Some("danger") => (
            gpui::white(),
            crate::ui::frame::tok::current().danger_strong,
        ),
        _ => (p.fg_secondary, p.bg_input),
    };
    div()
        .flex_none()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(999.))
        .bg(bg)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(label.into())
        .into_any_element()
}

/// `Notice`: padding 10/12, box radius, 13/1.45 secondary on the box.
fn notice(p: &Palette, body: impl IntoElement) -> AnyElement {
    start(div())
        .px(px(12.))
        .py(px(10.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(card_border())
        .bg(p.card)
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(p.fg_secondary)
        .child(body)
        .into_any_element()
}

/// `Empty`: the line (and a retry) on the box.
fn empty(p: &Palette, icon: Option<L>, line: String, retry: Option<AnyElement>) -> AnyElement {
    hrow()
        .w_full()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(14.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(card_border())
        .bg(p.card)
        .text_size(px(13.))
        .text_color(p.fg_secondary)
        .when_some(icon, |d, i| {
            d.child(Icon::new(i).size(px(22.)).text_color(p.fg_muted))
        })
        .child(div().flex_1().child(line))
        .children(retry)
        .into_any_element()
}

/// `Buttons` button: 34 high, 14 padding, subtle border, 13/650; primary
/// in the accent.
fn small_button(
    p: &Palette,
    id: SharedString,
    label: String,
    primary: bool,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.hover;
    div()
        .id(id)
        .flex_none()
        .h(px(34.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(10.))
        .border_1()
        .border_color(if primary {
            gpui::transparent_black()
        } else {
            border_subtle()
        })
        // (lane kit, review item 4) the Filled look; dimmed and still when off
        .when(primary && !disabled, crate::ui::kit::button::filled_look)
        .when(primary && disabled, |d| {
            d.bg(crate::ui::frame::tok::current().accent_fill)
                .text_color(crate::ui::frame::tok::current().on_accent)
        })
        .when(!primary, |d| d.text_color(p.fg_primary))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .when(!primary, |d| d.hover(move |d| d.bg(hover)))
        })
        .child(label)
}

/// `List`: rows on one box, a hairline between them.
fn list(p: &Palette, rows: Vec<AnyElement>) -> AnyElement {
    let mut col = v_flex()
        .w_full()
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(card_border())
        .bg(p.card)
        .overflow_hidden();
    for (i, r) in rows.into_iter().enumerate() {
        col = col.child(
            div()
                .w_full()
                .when(i > 0, |d| d.border_t_1().border_color(border_subtle()))
                .child(r),
        );
    }
    col.into_any_element()
}

/// One `dt` / `dd` pair of `Facts`.
fn fact(p: &Palette, term: String, body: impl IntoElement) -> AnyElement {
    v_flex()
        .gap(px(2.))
        .child(start(text(
            term,
            12.,
            16.,
            FontWeight::BOLD,
            p.fg_secondary,
        )))
        .child(
            start(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.5))
                    .text_color(p.fg_primary),
            )
            .child(body),
        )
        .into_any_element()
}

pub struct ReportsPage {
    state: Entity<AppState>,
    standing: Load,
    reports: Load,
    show_all: bool,
    /// appeal / answer boxes by action or report id
    boxes: HashMap<String, Entity<TextareaState>>,
    busy: bool,
    errors: HashMap<String, String>,
}

impl ReportsPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            standing: Load::Loading,
            reports: Load::Loading,
            show_all: false,
            boxes: HashMap::new(),
            busy: false,
            errors: HashMap::new(),
        };
        this.load_standing(cx);
        this.load_reports(cx);
        this
    }

    fn load_standing(&mut self, cx: &mut Context<Self>) {
        self.standing = Load::Loading;
        kit::load(
            &self.state,
            cx,
            |api| async move { api.safety_standing().await },
            |this: &mut Self, l| this.standing = l,
        );
    }

    fn load_reports(&mut self, cx: &mut Context<Self>) {
        self.reports = Load::Loading;
        kit::load(
            &self.state,
            cx,
            |api| async move { api.my_reports().await },
            |this: &mut Self, l| this.reports = l,
        );
    }

    fn open_box(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.boxes.contains_key(id) {
            let b = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .spell_checker(crate::ui::spellcheck::checker())
                    .rows(4)
            });
            cx.observe(&b, |_, _, cx| cx.notify()).detach();
            self.boxes.insert(id.to_owned(), b);
        }
        cx.notify();
    }

    fn box_text(&self, id: &str, cx: &gpui::App) -> String {
        self.boxes
            .get(id)
            .map(|b| b.read(cx).value().trim().to_owned())
            .unwrap_or_default()
    }

    fn send(&mut self, id: String, appeal: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.box_text(&id, cx);
        self.busy = true;
        self.errors.remove(&id);
        let target = id.clone();
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move {
                if appeal {
                    api.appeal_standing(&target, &text).await
                } else {
                    api.report_add_info(&target, &text).await
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        this.boxes.remove(&id);
                        if appeal {
                            this.load_standing(cx)
                        } else {
                            this.load_reports(cx)
                        }
                    }
                    Err(e) => {
                        let msg = if appeal && e.contains("InvalidOperation") {
                            t("This action can't be appealed, or you already appealed it.")
                                .into_owned()
                        } else {
                            e
                        };
                        this.errors.insert(id, msg);
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    /// `Statement`: the decision's facts (DSA Article 17).
    fn statement(&self, p: &Palette, e: &Value, out_of_court: Option<&str>) -> AnyElement {
        let yes = t("yes").into_owned();
        let no = t("no").into_owned();
        let id = kit::s(e, "action_id");
        let tail: String = id
            .chars()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let reference = format!("ZR-{}", tail.to_uppercase());
        let ground = &e["ground"];
        let raw_rule = if kit::s(ground, "type") == "Terms" {
            kit::s(ground, "rule")
        } else {
            ""
        };
        let rule = match raw_rule.strip_prefix("rule:") {
            Some(c) => category(c),
            None if raw_rule == "Terms of Service" => t("Terms of Service").into_owned(),
            None => raw_rule.to_owned(),
        };
        let mut col = v_flex()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(card_border())
            .bg(p.card);
        let basis = kit::s(e, "basis");
        if !basis.is_empty() && basis != "Unknown" {
            let line = match basis {
                "Notice" => t("A notice of illegal content."),
                "OwnInitiative" => t("Our own review."),
                _ => t("A report from another person."),
            };
            col = col.child(fact(
                p,
                t("What this followed").into_owned(),
                line.into_owned(),
            ));
        }
        let facts = Some(kit::s(e, "facts"))
            .filter(|f| !f.is_empty())
            .unwrap_or(kit::s(e, "public_reason"))
            .to_owned();
        col = col.child(fact(p, t("What happened").into_owned(), facts));
        let ground_line = if kit::s(ground, "type") == "Law" {
            tn(
                "Illegal under {law}, {provision}",
                &[
                    ("law", kit::s(ground, "law")),
                    ("provision", kit::s(ground, "provision")),
                ],
            )
        } else {
            tn(
                "Breaks our rules: {rule}. This is not a finding that it is illegal.",
                &[("rule", &rule)],
            )
        };
        col = col.child(fact(p, t("Ground").into_owned(), ground_line));
        let det = if e["automated_detection"].as_bool() == Some(true) {
            &yes
        } else {
            &no
        };
        let dec = if e["automated_decision"].as_bool() == Some(true) {
            &yes
        } else {
            &no
        };
        col = col.child(fact(
            p,
            t("Automated tools").into_owned(),
            crate::ui::dir_text::says(format!(
                "{} {det} · {} {dec}",
                t("Used to find it:"),
                t("Used to decide:")
            )),
        ));
        let scope = kit::s(e, "territorial_scope");
        let scope = if scope.is_empty() || scope.eq_ignore_ascii_case("worldwide") {
            t("Worldwide").into_owned()
        } else {
            scope.to_owned()
        };
        col = col.child(fact(p, t("Where it applies").into_owned(), scope));
        if e["appealable"].as_bool() == Some(true) {
            col = col.child(fact(
                p,
                t("How to appeal").into_owned(),
                tn(
                    "Use Appeal below. You can appeal for at least 6 months after the decision. If you cannot sign in, write to {contact} and give the reference {reference}. A person reviews it.",
                    &[("contact", CONTACT_EMAIL), ("reference", &reference)],
                ),
            ));
        }
        let mut occ = format!(
            "{} {}",
            t(
                "You can also take this to a certified out-of-court dispute settlement body of your choice (Article 21 of the Digital Services Act). It does not affect your right to go to court."
            ),
            t("The European Commission publishes the list of certified bodies on its website.")
        );
        if let Some(body) = out_of_court.filter(|b| !b.is_empty()) {
            occ.push_str(&format!(" {} {body}", t("Zrzur also works with:")));
        }
        col = col.child(fact(p, t("Out-of-court settlement").into_owned(), occ));
        col = col.child(fact(
            p,
            t("Questions").into_owned(),
            CONTACT_EMAIL.to_owned(),
        ));
        col.into_any_element()
    }

    fn standing_row(
        &self,
        p: &Palette,
        e: &Value,
        out_of_court: Option<&str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = kit::s(e, "action_id").to_owned();
        let mut head = hrow().items_center().gap(px(12.)).flex_wrap();
        head = head
            .child(text(
                action(kit::s(e, "kind")),
                14.,
                20.,
                FontWeight::BOLD,
                p.fg_primary,
            ))
            .child(pill(p, category(kit::s(e, "category")), None));
        let revoked = e["revoked"].as_bool() == Some(true);
        if revoked {
            head = head.child(pill(p, t("Reversed"), Some("ok")));
        }
        if !revoked && e["active"].as_bool() == Some(true) {
            head = head.child(pill(p, t("Active"), Some("warn")));
        }
        if let Some(st) = e["appeal_status"].as_str() {
            head = head.child(pill(p, appeal_status(st), Some("accent")));
        }
        let mut when = date(kit::ms(&e["created_at"]).unwrap_or(0));
        if let Some(at) = kit::ms(&e["expires_at"]) {
            when.push_str(&format!(" · {} {}", t("Ends"), date(at)));
        }
        let mut col = v_flex()
            .gap(px(8.))
            .px(px(16.))
            .py(px(12.))
            .child(head)
            .child(
                start(div().text_size(px(14.)).text_color(p.fg_primary))
                    .child(kit::s(e, "public_reason").to_owned()),
            )
            .child(start(div().text_size(px(12.)).text_color(p.fg_muted)).child(when))
            .child(self.statement(p, e, out_of_court));
        if let Some(note) = e["appeal_note"].as_str().filter(|n| !n.is_empty()) {
            col = col.child(notice(
                p,
                crate::ui::dir_text::says(format!("{} {note}", t("Reviewer's answer:"))),
            ));
        }
        if e["appealable"].as_bool() == Some(true) {
            let view = cx.entity().downgrade();
            match self.boxes.get(&id) {
                None => {
                    let oid = id.clone();
                    col = col.child(
                        hrow().map(crate::ui::kit::justify_row_end).child(
                            small_button(
                                p,
                                SharedString::from(format!("appeal-{id}")),
                                t("Appeal").into_owned(),
                                false,
                                false,
                            )
                            .on_click(move |_, w, cx| {
                                let _ = view.update(cx, |this, cx| this.open_box(&oid, w, cx));
                            }),
                        ),
                    );
                }
                Some(b) => {
                    let len = b.read(cx).value().trim().chars().count();
                    let (v1, v2, cid, sid) = (view.clone(), view, id.clone(), id.clone());
                    col = col
                        .child(
                            v_flex()
                                .gap(px(5.))
                                .child(start(text(t("Why should we look at this again?"), 12., 16., FontWeight::BOLD, p.fg_secondary)))
                                .child(crate::ui::kit::text_field::textarea_field(("appeal", b.entity_id()), b, crate::ui::kit::text_field::FieldLook::default(), window, cx))
                                .child(start(div().text_size(px(12.)).text_color(p.fg_muted)).child(crate::ui::dir_text::says(t("Appealing doesn't lift anything by itself. A person looks at the decision again; where we can, it is someone other than the person who made it.")))),
                        )
                        .when_some(self.errors.get(&id), |d, err| d.child(start(div().text_size(px(13.)).text_color(p.danger)).child(err.clone())))
                        .child(
                            hrow()
                                .map(crate::ui::kit::justify_row_end)
                                .gap(px(8.))
                                .child(small_button(p, SharedString::from(format!("appeal-cancel-{id}")), t("Cancel").into_owned(), false, self.busy).on_click(move |_, _, cx| {
                                    let _ = v1.update(cx, |this, cx| {
                                        this.boxes.remove(&cid);
                                        cx.notify();
                                    });
                                }))
                                .child(small_button(p, SharedString::from(format!("appeal-send-{id}")), t("Send appeal").into_owned(), true, self.busy || len < 10).on_click(
                                    move |_, _, cx| {
                                        let sid = sid.clone();
                                        let _ = v2.update(cx, |this, cx| {
                                            if this.box_text(&sid, cx).chars().count() >= 10 {
                                                this.send(sid, true, cx)
                                            }
                                        });
                                    },
                                )),
                        );
                }
            }
        }
        col.into_any_element()
    }

    fn report_row(
        &self,
        p: &Palette,
        r: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = kit::s(r, "_id").to_owned();
        let status = kit::s(r, "status");
        let tone = match status {
            "InReview" => Some("accent"),
            "NeedsInfo" => Some("warn"),
            "ActionTaken" => Some("ok"),
            _ => None,
        };
        let meta = format!(
            "{} · {} · {}",
            target_kind(kit::s(r, "target_kind")),
            date(kit::ms(&r["created_at"]).unwrap_or(0)),
            kit::s(r, "reference")
        );
        let mut col = v_flex().gap(px(8.)).px(px(16.)).py(px(12.)).child(
            hrow()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    v_flex()
                        .min_w_0()
                        .child(start(text(
                            category(kit::s(r, "category")),
                            14.,
                            20.,
                            FontWeight::NORMAL,
                            p.fg_primary,
                        )))
                        .child(start(text(meta, 12., 16., FontWeight::NORMAL, p.fg_muted))),
                )
                .child(pill(p, receipt(status), tone)),
        );
        if let Some(note) = r["public_note"].as_str().filter(|n| !n.is_empty()) {
            col = col.child(notice(p, note.to_owned()));
        }
        if status == "NeedsInfo"
            && let Some(request) = r["info_request"].as_str().filter(|n| !n.is_empty())
        {
            if !self.boxes.contains_key(&id) {
                let b = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .spell_checker(crate::ui::spellcheck::checker())
                        .rows(3)
                });
                cx.observe(&b, |_, _, cx| cx.notify()).detach();
                // made while drawing: kept for the next frame
                let key = id.clone();
                cx.defer_in(window, move |this: &mut Self, _, cx| {
                    this.boxes.entry(key).or_insert(b);
                    cx.notify();
                });
            }
            col = col.child(notice(
                p,
                crate::ui::dir_text::says(format!("{} {request}", t("A reviewer asked:"))),
            ));
            if let Some(b) = self.boxes.get(&id) {
                let empty_text = b.read(cx).value().trim().is_empty();
                let view = cx.entity().downgrade();
                let sid = id.clone();
                col = col
                    .child(
                        v_flex()
                            .gap(px(5.))
                            .child(start(text(
                                t("Your answer"),
                                12.,
                                16.,
                                FontWeight::BOLD,
                                p.fg_secondary,
                            )))
                            .child(crate::ui::kit::text_field::textarea_field(
                                ("answer", b.entity_id()),
                                b,
                                crate::ui::kit::text_field::FieldLook::default(),
                                window,
                                cx,
                            )),
                    )
                    .when_some(self.errors.get(&id), |d, err| {
                        d.child(
                            start(div().text_size(px(13.)).text_color(p.danger)).child(err.clone()),
                        )
                    })
                    .child(
                        hrow().map(crate::ui::kit::justify_row_end).child(
                            small_button(
                                p,
                                SharedString::from(format!("reply-{id}")),
                                t("Send").into_owned(),
                                true,
                                self.busy || empty_text,
                            )
                            .on_click(move |_, _, cx| {
                                let sid = sid.clone();
                                let _ = view.update(cx, |this, cx| {
                                    if !this.box_text(&sid, cx).is_empty() {
                                        this.send(sid, false, cx)
                                    }
                                });
                            }),
                        ),
                    );
            }
        }
        col.into_any_element()
    }
}

impl Render for ReportsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let view = cx.entity().downgrade();
        // `Section h2`: 12/600 muted, 2px in
        let h2 = |s: std::borrow::Cow<'static, str>| {
            start(text(s, 12., 16., FontWeight::SEMIBOLD, p.fg_muted).px(px(2.)))
        };

        let mut standing_sec = v_flex().gap(px(10.)).child(h2(t("Account standing")));
        match self.standing.clone() {
            Load::Loading => {
                standing_sec = standing_sec.child(empty(&p, None, t("Loading…").into_owned(), None))
            }
            Load::Failed(_) => {
                let v = view.clone();
                standing_sec = standing_sec.child(empty(
                    &p,
                    None,
                    t("Your account standing couldn't be loaded.").into_owned(),
                    Some(
                        small_button(
                            &p,
                            "standing-retry".into(),
                            t("Try again").into_owned(),
                            false,
                            false,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = v.update(cx, |this, cx| this.load_standing(cx));
                        })
                        .into_any_element(),
                    ),
                ))
            }
            Load::Ready(cur) => {
                let level = kit::s(&cur, "level").to_owned();
                let mark: Hsla = match level.as_str() {
                    "Good" => p.success,
                    "Limited" => rgb(0xf5b942).into(),
                    "VeryLimited" => rgb(0xf08a42).into(),
                    _ => p.danger,
                };
                // a narrow window: the bars alone, the level's name is below
                let names = !crate::ui::screens::phone();
                let mut steps = hrow().w_full().items_start().gap(px(4.));
                for l in LEVELS {
                    let current = l == level;
                    steps = steps.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(div().h(px(6.)).rounded(px(999.)).bg(if current {
                                mark
                            } else {
                                border_subtle()
                            }))
                            .when(names, |d| {
                                d.child(
                                    div()
                                        .w_full()
                                        .text_center()
                                        .text_size(px(12.))
                                        .text_color(if current { p.fg_primary } else { p.fg_muted })
                                        .when(current, |d| d.font_weight(FontWeight::BOLD))
                                        .child(standing(l).0),
                                )
                            }),
                    );
                }
                let (name, about) = standing(&level);
                let meter = v_flex()
                    .gap(px(10.))
                    .p(px(14.))
                    .rounded(px(16.))
                    .bg(p.bg_input)
                    .child(steps)
                    .child(
                        start(div().text_size(px(14.)).text_color(p.fg_primary)).child(
                            hrow()
                                .flex_wrap()
                                .child(div().font_weight(FontWeight::BOLD).child(name))
                                .child(format!(" — {about}")),
                        ),
                    );
                let entries = cur["entries"].as_array().cloned().unwrap_or_default();
                let occ = cur["out_of_court_body"].as_str().map(str::to_owned);
                let mut stack = v_flex().gap(px(10.)).child(meter);
                if entries.is_empty() {
                    stack = stack.child(notice(
                        &p,
                        t("No actions have been taken on your account.").into_owned(),
                    ));
                } else {
                    let rows: Vec<AnyElement> = entries
                        .iter()
                        .map(|e| self.standing_row(&p, e, occ.as_deref(), window, cx))
                        .collect();
                    stack = stack.child(list(&p, rows));
                }
                standing_sec = standing_sec.child(stack);
            }
        }

        let mut reports_sec = v_flex()
            .gap(px(10.))
            .child(h2(t("Your reports")))
            .child(start(div().mx(px(2.)).text_size(px(13.)).line_height(px(18.)).text_color(p.fg_muted)).child(crate::ui::dir_text::says(t("Reports you sent to Zrzur Trust & Safety. The people you report never see your name."))));
        match self.reports.clone() {
            Load::Loading => {
                reports_sec = reports_sec.child(empty(&p, None, t("Loading…").into_owned(), None))
            }
            Load::Failed(_) => {
                let v = view.clone();
                reports_sec = reports_sec.child(empty(
                    &p,
                    None,
                    t("Your reports couldn't be loaded.").into_owned(),
                    Some(
                        small_button(
                            &p,
                            "reports-retry".into(),
                            t("Try again").into_owned(),
                            false,
                            false,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = v.update(cx, |this, cx| this.load_reports(cx));
                        })
                        .into_any_element(),
                    ),
                ))
            }
            Load::Ready(v) => {
                let all = v.as_array().cloned().unwrap_or_default();
                if all.is_empty() {
                    reports_sec = reports_sec.child(empty(
                        &p,
                        Some(L::ShieldCheck),
                        t("You haven't reported anything.").into_owned(),
                        None,
                    ));
                } else {
                    let shown = if self.show_all {
                        all.len()
                    } else {
                        all.len().min(REPORTS_SHOWN)
                    };
                    let mut rows: Vec<AnyElement> = all[..shown]
                        .iter()
                        .map(|r| self.report_row(&p, r, window, cx))
                        .collect();
                    if !self.show_all && all.len() > REPORTS_SHOWN {
                        let v = view.clone();
                        let hover = p.hover;
                        rows.push(
                            div()
                                .id("reports-more")
                                .w_full()
                                // (lane detailA) the list's bottom corners on its hover fill
                                .rounded_b(px(crate::ui::kit::shape::card() - 1.))
                                .px(px(16.))
                                .py(px(12.))
                                .text_center()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent)
                                .cursor_pointer()
                                .hover(move |d| d.bg(hover))
                                .on_click(move |_, _, cx| {
                                    let _ = v.update(cx, |this, cx| {
                                        this.show_all = true;
                                        cx.notify();
                                    });
                                })
                                .child(crate::ui::dir_text::says_line(tx(
                                    "Show all ({0})",
                                    &[&all.len().to_string()],
                                )))
                                .into_any_element(),
                        );
                    }
                    reports_sec = reports_sec.child(list(&p, rows));
                }
            }
        }
        v_flex()
            .w_full()
            .gap(px(32.))
            .text_color(p.fg_primary)
            .child(standing_sec)
            .child(reports_sec)
    }
}
