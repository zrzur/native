//! A minimal Zrzur app: one window, the channels on the left, the messages
//! of the chosen channel on the right, updated live. Only `zrzur-core` and
//! plain GPUI: copy it (`scripts/new-project.*`) and grow it.
//!
//! Run: `ZRZUR_TOKEN=<token> cargo run -p zrzur-app-template`
//! (`ZRZUR_API` defaults to the local stack; `ZRZUR_BOT=1` for a bot token).

use gpui::{
    App, AppContext, Bounds, ClickEvent, Context, SharedString, Task, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rgb, size,
};
use zrzur_core::prelude::*;

/// One row of the channel list.
struct ChannelRow {
    id: String,
    label: SharedString,
}

/// One line of the chat.
struct Line {
    author: SharedString,
    text: SharedString,
}

/// The whole app's state: the client, what is shown, and the task that
/// reads the client's events (dropped with the view).
struct Main {
    client: Option<Client>,
    status: SharedString,
    channels: Vec<ChannelRow>,
    selected: Option<String>,
    lines: Vec<Line>,
    _events: Option<Task<()>>,
}

impl Main {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            client: None,
            status: "Signing in…".into(),
            channels: vec![],
            selected: None,
            lines: vec![],
            _events: None,
        };
        match Client::from_env() {
            Ok(client) => {
                this.client = Some(client.clone());
                this._events = Some(cx.spawn(async move |view, cx| {
                    // network work runs on the core's runtime; the UI awaits the result
                    let connected = zrzur_core::runtime::run({
                        let client = client.clone();
                        async move { client.connect().await }
                    })
                    .await;
                    let mut events = match connected {
                        Ok(Ok(events)) => events,
                        Ok(Err(e)) => {
                            return set_status(&view, cx, format!("Could not sign in: {e}"));
                        }
                        Err(e) => return set_status(&view, cx, format!("Could not sign in: {e}")),
                    };
                    let _ = view.update(cx, |this, cx| this.load_channels(cx));
                    // tokio channels can be awaited on GPUI's executor
                    while let Some(event) = events.next().await {
                        let Some(message) = event.message().cloned() else {
                            continue;
                        };
                        if view
                            .update(cx, |this, cx| this.on_message(message, cx))
                            .is_err()
                        {
                            break; // the window is gone
                        }
                    }
                }));
            }
            Err(e) => this.status = format!("{e}. Set ZRZUR_TOKEN (and ZRZUR_API).").into(),
        }
        this
    }

    fn load_channels(&mut self, cx: &mut Context<Self>) {
        let Some(client) = &self.client else { return };
        self.channels = client
            .servers()
            .iter()
            .flat_map(|server| {
                client
                    .channels_of(&server.id)
                    .into_iter()
                    .filter_map(move |c| match c {
                        v0::Channel::TextChannel { id, name, .. } => Some(ChannelRow {
                            id,
                            label: format!("{} / #{name}", server.name).into(),
                        }),
                        _ => None,
                    })
            })
            .collect();
        self.status = format!("{} channels", self.channels.len()).into();
        cx.notify();
        // ZRZUR_CHANNEL=<id> opens a channel at start (demos, screenshots)
        if let Ok(channel) = std::env::var("ZRZUR_CHANNEL") {
            self.open(channel, cx);
        }
    }

    fn open(&mut self, channel: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        self.selected = Some(channel.clone());
        self.lines.clear();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let page = zrzur_core::runtime::run({
                let (client, channel) = (client.clone(), channel.clone());
                async move { client.messages(&channel, 50).await }
            })
            .await;
            let _ = view.update(cx, |this, cx| {
                match page {
                    Ok(Ok(list)) if this.selected.as_deref() == Some(channel.as_str()) => {
                        this.lines = list.iter().map(|m| line_of(&client, m)).collect();
                    }
                    Ok(Err(e)) => this.status = format!("{e}").into(),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on_message(&mut self, message: v0::Message, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(message.channel.as_str()) {
            return;
        }
        if let Some(client) = &self.client {
            self.lines.push(line_of(client, &message));
            cx.notify();
        }
    }
}

fn line_of(client: &Client, m: &v0::Message) -> Line {
    Line {
        author: client.display_name(&m.author, None).into(),
        text: m
            .content
            .clone()
            .unwrap_or_else(|| "(attachment)".into())
            .into(),
    }
}

fn set_status(view: &gpui::WeakEntity<Main>, cx: &mut gpui::AsyncApp, text: String) {
    let _ = view.update(cx, |this, cx| {
        this.status = text.into();
        cx.notify();
    });
}

impl Render for Main {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let channels = div()
            .id("channels")
            .w(px(260.))
            .h_full()
            .overflow_y_scroll()
            .p_2()
            .bg(rgb(0x2b2d31))
            .children(self.channels.iter().enumerate().map(|(ix, row)| {
                let id = row.id.clone();
                let active = self.selected.as_deref() == Some(row.id.as_str());
                div()
                    .id(("channel", ix))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(active, |d| d.bg(rgb(0x404249)))
                    .hover(|s| s.bg(rgb(0x35373c)))
                    .child(row.label.clone())
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.open(id.clone(), cx)),
                    )
            }));

        let messages = div()
            .id("messages")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .children(self.lines.iter().map(|l| {
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_color(rgb(0xf0a030)).child(l.author.clone()))
                    .child(div().child(l.text.clone()))
            }));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x313338))
            .text_color(rgb(0xdbdee1))
            .text_size(px(14.))
            .child(
                div()
                    .px_3()
                    .py_1()
                    .bg(rgb(0x1e1f22))
                    .child(self.status.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .child(channels)
                    .child(messages),
            )
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| cx.new(Main::new))
            .detach_and_log_err(cx);
        cx.activate(true);
    });
}
