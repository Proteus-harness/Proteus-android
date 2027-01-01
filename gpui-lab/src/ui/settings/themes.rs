//! The three Desktop theme choices live on the appearance page. Editing an
//! inactive palette must not switch the current light/dark mode.
use super::*;
use crate::palette;

impl Chat {
    pub(in crate::ui) fn set_palette(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.look.resolve_theme(dark);
        if self.look.theme != theme().name {
            palette::select(&self.look.theme);
            self.os.bar_icons(!dark);
            cx.refresh_windows();
        }
        self.persist();
        cx.notify();
    }
}
