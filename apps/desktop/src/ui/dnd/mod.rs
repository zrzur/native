//! (lane dnd) Drag to reorder, ported from the web: the channel list
//! (`navigation/channels/sidebarDrag.ts`), with the FLIP glide shared by the
//! tab strip (`TabStrip.tsx` `slide`).

pub mod channels;
pub mod glide;
pub mod sortable;

/// Dev commands `dnd-…` (devtools.rs).
pub fn dev(
    state: &gpui::Entity<crate::state::AppState>,
    cmd: &str,
    rest: &str,
    cx: &mut gpui::App,
) {
    if cmd.starts_with("dnd-sort") {
        sortable::dev(cmd, rest, cx);
    } else if cmd.starts_with("dnd-tab") {
        crate::ui::tabs::strip::dev_drag(cmd, rest, cx);
    } else {
        channels::dev(state, cmd, rest, cx);
    }
}
