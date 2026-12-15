//! `components/design/Dialog.tsx`: the modal frame is already a full port
//! in `ui/modals/frame.rs` (sizes sm 380 · md 440 · lg 520 · xl 680, the
//! scrim, the dialog sheet at `--z-shape-dialog`, title, body, actions,
//! open / close); the kit re-exports it so screens use one name.

pub use crate::ui::modals::frame::{
    Action as DialogAction, ActionVariant as DialogActionVariant, Frame as Dialog,
    Size as DialogSize, Tone as DialogTone, close, open,
};
