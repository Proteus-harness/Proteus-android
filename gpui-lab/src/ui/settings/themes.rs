//! Desktop-resolved colors. Preview and commit the same palette by stable name.
use super::*;
use crate::palette::{self, Palette};

fn swatch(colors: &Palette) -> Div {
    row()
        .flex_none()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(theme().edge))
        .bg(rgb(colors.bg))
        .gap(px(3.))
        .p(px(4.))
        .children(
            [colors.ink, colors.link, colors.success]
                .map(|color| div().size(px(8.)).rounded_full().bg(rgb(color))),
        )
}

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

    pub(super) fn theme_link(&self, narrow: bool, cx: &Context<Self>) -> Stateful<Div> {
        form_line(self.form_height())
            .id("choose-theme")
            .role(Role::Button)
            .aria_label("Цветовая тема")
            .aria_description(theme().label)
            .rounded(self.control_radius())
            .active(|d| d.bg(rgb(theme().hover)))
            .when(narrow, |d| d.flex_col().items_start().gap_1().py_1())
            .child(shared::setting_title().flex_none().child("Тема"))
            .child(
                row()
                    .when_else(narrow, |d| d.w_full().justify_between(), |d| d.flex_1().justify_end())
                    .min_w_0()
                    .gap_2()
                    .when(!narrow, |d| d.child(swatch(theme())))
                    .child(
                        div()
                            .min_w_0()
                            .text_color(rgb(theme().quiet))
                            .child(theme().label),
                    )
                    .child(icon("chevron-right", 14., theme().dim)),
            )
            .on_click(cx.listener(|chat, _, _, cx| {
                if chat.settings_idle(Page::Tab(Tab::Appearance)) {
                    chat.settings_page(Page::Theme, cx);
                }
            }))
    }

    pub(super) fn theme_options(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let mut modes = self.card();
        for (index, (system, dark, title)) in [
            (true, false, "Как в системе"), (false, true, "Тёмная"), (false, false, "Светлая"),
        ].into_iter().enumerate() {
            let active = system == self.look.system_theme && (system || dark == theme().dark);
            let option = form_line(self.form_height()).id(("theme-mode", index))
                .role(Role::Button).aria_label(title).aria_selected(active)
                .rounded(self.control_radius()).active(|d| d.bg(rgb(theme().hover)))
                .child(div().flex_1().child(title))
                .when(active, |r| r.child(icon("check", 16., theme().ink)))
                .on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.settings_idle(Page::Theme) {
                        chat.look.system_theme = system;
                        chat.set_palette(if system { chat.os.dark_mode() } else { dark }, cx);
                    }
                }));
            modes = modes.child(cell(option, index != 0));
        }
        let mut page = col().gap_5().child(section("Тема").child(modes));
        for (dark, name) in [(true, "Тёмная палитра"), (false, "Светлая палитра")] {
            let mut card = self.card();
            for (i, colors) in palette::THEMES
                .iter()
                .filter(|c| c.dark == dark)
                .enumerate()
            {
                let current = colors.name == if dark { &self.look.dark_palette } else { &self.look.light_palette };
                let line = form_line(self.form_height())
                    .id(colors.name)
                    .role(Role::Button)
                    .aria_label(colors.label)
                    .rounded(self.control_radius())
                    .when(current, |r| r.bg(choice_fill()).aria_description("Выбрана"))
                    .active(|s| s.bg(rgb(theme().hover)))
                    .when(!narrow, |r| r.child(swatch(colors)))
                    .child(div().min_w_0().flex_1().child(colors.label))
                    .when(current, |r| r.child(icon("check", 16., theme().ink)))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        if !chat.settings_idle(Page::Theme) {
                            return;
                        }
                        chat.look.prefer_palette(colors.name);
                        chat.set_palette(if chat.look.system_theme { chat.os.dark_mode() } else { dark }, cx);
                    }));
                card = card.child(cell(line, i > 0));
            }
            page = page.child(section(name).child(card));
        }
        page
    }
}
