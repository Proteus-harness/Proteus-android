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
    pub(super) fn theme_link(&self, cx: &Context<Self>) -> Stateful<Div> {
        form_line(self.form_height().max(px(40.)))
            .id("choose-theme")
            .role(Role::Button)
            .aria_label("Цветовая тема")
            .aria_description(theme().label)
            .rounded(self.control_radius())
            .active(|d| d.bg(rgb(theme().hover)))
            .child(shared::setting_title().flex_none().child("Тема"))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .gap_2()
                    .child(swatch(theme()))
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

    pub(super) fn theme_options(&self, cx: &Context<Self>) -> Div {
        let mut page = col().gap_5();
        for (dark, name) in [(true, "Тёмные"), (false, "Светлые")] {
            let mut card = self.card();
            for (i, colors) in palette::THEMES
                .iter()
                .filter(|c| c.dark == dark)
                .enumerate()
            {
                let current = colors.name == self.look.theme;
                let line = form_line(self.form_height().max(px(44.)))
                    .id(colors.name)
                    .role(Role::Button)
                    .aria_label(colors.label)
                    .rounded(self.control_radius())
                    .when(current, |r| r.bg(choice_fill()).aria_description("Выбрана"))
                    .active(|s| s.bg(rgb(theme().hover)))
                    .child(swatch(colors))
                    .child(div().min_w_0().flex_1().child(colors.label))
                    .when(current, |r| r.child(icon("check", 16., theme().ink)))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        if !chat.settings_idle(Page::Theme) || chat.look.theme == colors.name {
                            return;
                        }
                        chat.look.theme = colors.name.to_owned();
                        palette::select(colors.name);
                        chat.os.bar_icons(!colors.dark);
                        chat.persist();
                        cx.refresh_windows();
                        cx.notify();
                    }));
                card = card.child(cell(line, i > 0));
            }
            page = page.child(section(name).child(card));
        }
        page
    }
}
