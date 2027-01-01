//! Shared IME ownership for settings and the model widget. Opening a popup
//! does not summon the keyboard until the user taps its search field.
use super::*;

impl Chat {
    pub(in crate::ui) fn clear_picker_query(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
        self.search = Draft::default();
        if self.panel == Some(Panel::ModelList) {
            self.reset_model_page();
        }
        self.changed(w, cx);
    }

    pub(in crate::ui) fn picker_search_field(
        &self,
        panel: Panel,
        title: &'static str,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let event = self.widget_event();
        let editing = self.show_search && self.panel == Some(panel);
        let opening = self.motion_anchor.clone();
        let valid = move |chat: &Chat| {
            if panel == Panel::Appearance {
                chat.panel == Some(panel)
                    && chat.motion_menu.is_some()
                    && Rc::ptr_eq(&opening, &chat.motion_anchor)
                    && event == chat.widget_event()
            } else {
                chat.owns_widget(event, panel)
            }
        };
        let clearing = valid.clone();
        let hint = picker::hint(Some(title), "Поиск Model");
        // The whole input is present at rest. Only a tap transfers the IME
        // from the composer; opening the popup must not summon a keyboard.
        let field = row()
            .id("picker-search")
            .role(Role::SearchInput)
            .aria_label(hint)
            .w_full()
            .min_w_0()
            .h(px(metrics::FACE_HEIGHT))
            .relative()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(px(metrics::FACE_HEIGHT))
                    .rounded(self.control_radius())
                    .bg(rgb(theme().input)),
            )
            .child(
                div()
                    .pl_2()
                    .flex_none()
                    .child(icon("search", 14., theme().ink)),
            )
            .child(if editing {
                div().flex_1().min_w_0().child(self.field(w, cx))
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .text_sm()
                    .text_color(rgb(theme().quiet))
                    .child(faded(hint))
            })
            .when(editing && !self.search.text.is_empty(), |d| {
                d.child(
                    button("clear-picker-search", "Очистить поиск")
                        .size(px(metrics::FACE_HEIGHT))
                        .child(icon("x", 14., theme().quiet))
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            if clearing(chat) {
                                chat.clear_picker_query(w, cx);
                                chat.focus.focus(w, cx);
                            }
                            cx.stop_propagation();
                        })),
                )
            })
            .on_click(cx.listener(move |chat, _, w, cx| {
                if !valid(chat) {
                    return;
                }
                if !chat.show_search {
                    chat.input_mut().marked = None;
                    chat.show_search = true;
                    chat.editor_epoch = chat.editor_epoch.wrapping_add(1);
                    w.notify_text_input_changed(&chat.focus);
                }
                if !chat.focus.is_focused(w) {
                    chat.focus.focus(w, cx);
                } else if gpui_mobile::keyboard_height() == 0. {
                    gpui_mobile::show_keyboard();
                }
                cx.notify();
            }));
        picker::search_slot().child(field)
    }
}
