//! Visibility and pinning stay on the widget row. Hold and drag in chat to move it.
use super::*;
use crate::indicators::Preferences;
use crate::layout::{Layout, reorder::Strip};

impl Chat {
    pub(super) fn widget_options(&self, compact: bool, cx: &Context<Self>) -> Div {
        let height = self.form_height();
        let mut rows = self.card();
        // Dragging in chat changes placement, never the order of settings.
        for (widget, glyph) in [
            (Widget::Model, "cpu"),
            (Widget::Usage, "chart-column"),
            (Widget::Speed, "gauge"),
            (Widget::Context, "database"),
            (Widget::Quota, "gauge"),
        ] {
            let placement = self.look.widgets.entry(widget);
            let title = widget.title();
            // Widget scale belongs to the preview and the dock, not form labels.
            let location = div()
                .text_xs()
                .line_height(px(16.))
                .text_color(rgb(theme().quiet))
                .child(placement.location());
            let caption = shared::setting_title().flex_1().min_w_0().child(
                shared::package_heading(
                    shared::package_icon(icon(glyph, metrics::PACKAGE_ICON, theme().quiet))
                        .when(compact, |d| d.size(px(metrics::PACKAGE_ICON))),
                    div().min_w_0().line_height(px(18.)).child(title),
                    Some(location),
                )
                .when(compact, |d| d.gap_2()),
            );
            let caption = caption
                .id(("widget-settings", widget as usize))
                .role(Role::Button)
                .aria_label(title)
                .aria_description(placement.location())
                .rounded(self.control_radius())
                .active(|d| d.bg(rgb(theme().hover)))
                .child(icon("chevron-right", metrics::CARET, theme().dim))
                .on_click(cx.listener(move |chat, _, w, cx| {
                    if !chat.settings_idle(Page::Tab(Tab::Widgets)) {
                        return;
                    }
                    if widget == Widget::Model {
                        chat.settings_nav.from_widget = true;
                        chat.settings_page(Page::Tab(Tab::Providers), cx);
                        chat.load_providers(w, cx);
                    } else {
                        chat.settings_page(Page::Widget(widget, None), cx);
                    }
                }));
            let pin = self
                .setting_icon(
                    ("pin-widget", widget as usize),
                    &format!(
                        "{}: {title}",
                        if placement.pinned {
                            "Открепить"
                        } else {
                            "Закрепить"
                        }
                    ),
                    "pin",
                    placement.pinned,
                    metrics::FACE_HEIGHT,
                )
                .aria_toggled(placement.pinned.into())
                .on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.settings_idle(Page::Tab(Tab::Widgets)) {
                        let p = chat.look.widgets.entry_mut(widget);
                        p.pinned = !p.pinned;
                        chat.persist();
                        cx.notify();
                    }
                }));
            let switch = self
                .button(
                    ("visible", widget as usize),
                    &format!("Показывать: {title}"),
                )
                .role(Role::Switch)
                .aria_toggled(placement.visible.into())
                .size(height)
                .min_w(height.max(px(metrics::SWITCH_WIDTH)))
                .min_h(height)
                .justify_end()
                .child(toggle(placement.visible, self.radii(), cx))
                .on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.settings_idle(Page::Tab(Tab::Widgets)) {
                        let p = chat.look.widgets.entry_mut(widget);
                        p.visible = !p.visible;
                        chat.persist();
                        cx.notify();
                    }
                }));
            rows = rows.child(cell(
                shared::setting_line()
                    .min_h(height)
                    .child(caption)
                    .child(shared::item_controls().flex_none().child(pin).child(switch)),
                widget != Widget::Model,
            ));
        }
        let changed = self.look.widgets != Layout::default();
        let arrangement = shared::section()
            .flex_none()
            .child(
                row()
                    .min_h(height)
                    .justify_between()
                    .child(heading("Расположение").min_w_0())
                    .when(changed, |d| {
                        d.child(self.reset_mark(
                            "reset-layout",
                            "Расположение виджетов",
                            cx,
                            |chat, cx| {
                                chat.look.widgets = Layout::default();
                                chat.persist();
                                cx.notify();
                            },
                        ))
                    }),
            )
            .child(rows)
            .child(small().child(
                "Удерживайте виджет в чате, чтобы переместить его. Булавка фиксирует положение.",
            ));
        let scale = self
            .card()
            .children(self.widget_sample(None))
            .child(self.numeric("Масштаб", Control::Scale, cx));
        col().gap_5().child(scale).child(arrangement)
    }

    /// Preview the actual measurements and live scale, without registering
    /// chat hit boxes or popup anchors on the settings page.
    fn widget_sample(&self, only: Option<Widget>) -> Option<Div> {
        if !self.demo && self.active.is_none() {
            return None;
        }
        let turn = self
            .thread
            .tail
            .live_usage
            .as_ref()
            .or_else(|| self.thread.last_turn());
        let mut items = Vec::new();
        for strip in Strip::ALL {
            for p in self.look.widgets.0 {
                if strip.contains(&p)
                    && only.map_or_else(|| self.visible(&p, turn), |w| w == p.widget)
                {
                    items.push(
                        self.widget_slot(strip)
                            .child(self.badge_surface(p.widget, strip, turn, true)),
                    );
                }
            }
        }
        // The slider must not move vertically during a scrub or when the
        // last metric becomes temporarily unavailable.
        if items.is_empty() {
            items.push(small().child("В чате нет видимых виджетов"));
        }
        Some(
            row().min_w_0().px_3().h(px(48.)).justify_center().child(
                row()
                    .id(("widget-sample", only.map_or(Layout::COUNT, |w| w as usize)))
                    .min_w_0()
                    .max_w_full()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .children(items),
            ),
        )
    }

    // Keep variant-specific settings out of the scrollable list of widgets.
    // The preview reads the very same measurement and format as the dock.
    pub(super) fn widget_preferences(&self, widget: Widget, cx: &Context<Self>) -> Div {
        let page = col().gap_5().children(
            self.widget_sample(Some(widget))
                .map(|sample| self.card().child(sample)),
        );
        let mut controls = self.card();
        for (i, &field) in choices::for_widget(widget).iter().enumerate() {
            controls = controls.child(cell(self.selector(i, field, cx), i > 0));
        }
        if widget == Widget::Quota {
            let name = "Скрывать нулевой баланс кредитов";
            controls = controls.child(cell(
                self.switch_row(
                    switch_line(name, false, self.form_height()).id("zero-credits"),
                    name,
                    self.look.indicators.hide_zero_credits,
                    Preferences::default().hide_zero_credits,
                    cx,
                    |chat, value| chat.look.indicators.hide_zero_credits = value,
                ),
                true,
            ));
        }
        page.child(controls)
    }
}
