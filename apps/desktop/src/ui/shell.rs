//! The signed-in layout: rail | sidebar | conversation | members, or the
//! friends page at home (the web's `ClientLayout`).

use gpui::{AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div, prelude::FluentBuilder};
use gpui_component::h_flex;

use super::{chat::ChatView, friends::FriendsView, members, rail, sidebar};
use crate::state::{AppState, Route};

pub struct Shell {
    state: Entity<AppState>,
    chat: Entity<ChatView>,
    friends: Entity<FriendsView>,
}

impl Shell {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let chat = cx.new(|cx| ChatView::new(state.clone(), window, cx));
        let friends = cx.new(|cx| FriendsView::new(state.clone(), window, cx));
        Self { state, chat, friends }
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = self.state.read(cx).route.clone();
        let main = match route {
            Route::Friends => self.friends.clone().into_any_element(),
            Route::Server(_) => div().size_full().bg(super::colors(cx).bg_chat).into_any_element(),
            _ => self.chat.clone().into_any_element(),
        };
        let members = members::render(&self.state, cx);
        h_flex()
            .size_full()
            .when(super::is_rtl(), |d| d.flex_row_reverse())
            .child(rail::render(&self.state, cx))
            .child(sidebar::render(&self.state, cx))
            .child(div().flex_1().min_w_0().h_full().child(main))
            .children(members)
    }
}
