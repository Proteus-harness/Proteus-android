//! Visibility and pinning stay on the widget row. Hold and drag in chat to move it.
use super::*;
use crate::indicators::Preferences;
use crate::layout::{Layout, reorder::Strip};

impl Chat {
    pub(super) fn widget_options(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let height = self.form_height();
        let compact = width < px(352.);
        let tight = width < px(270.);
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
            let package = shared::package_heading(
                shared::package_icon(icon(glyph, metrics::PACKAGE_ICON, theme().quiet))
                    .when(compact, |d| d.size(px(metrics::PACKAGE_ICON))),
                div().min_w_0().line_height(px(18.)).child(title),
                Some(location),
            )
            .when(compact, |d| d.gap_2())
            .when(tight, |d| d.gap_1());
            // Wrap the controls before the icon and chevron crowd out the name.
            let face = shared::setting_title().w_full()
                .when(tight, |d| d.gap_1())
                .child(package)
                .child(icon("chevron-right", metrics::CARET, theme().dim));
            let caption = self.line(("widget-settings", widget as usize), title, face)
                .flex_1()
                .flex_basis(px(140.))
                .aria_description(placement.location())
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
                    placement.visible && placement.pinned,
                    metrics::FACE_HEIGHT,
                )
                .aria_toggled((placement.visible && placement.pinned).into())
                .when(!placement.visible, |d| d.opacity(0.4))
                .when(placement.visible, |d| d.on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.settings_idle(Page::Tab(Tab::Widgets)) && chat.look.widgets.toggle_pin(widget) {
                        chat.persist();
                        cx.notify();
                    }
                })));
            let locked = placement.visible && placement.pinned;
            let switch = row().flex_none()
                .when(!locked, |d| d.group("switch-target"))
                .id(("visible", widget as usize))
                .aria_label(
                    format!("{}: {title}", if locked { "Сначала открепите виджет" }
                        else if placement.visible { "Скрыть виджет" } else { "Восстановить виджет" }),
                )
                .role(Role::Switch)
                .aria_toggled(placement.visible.into())
                .size(height)
                .min_w(height.max(px(metrics::SWITCH_WIDTH)))
                .min_h(height)
                .justify_end()
                .child(toggle(placement.visible, self.radii(), cx))
                .when(locked, |d| d.opacity(0.4))
                .when(!locked, |d| d.on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.settings_idle(Page::Tab(Tab::Widgets)) && chat.look.widgets.toggle_visibility(widget) {
                        chat.persist();
                        cx.notify();
                    }
                })));
            rows = rows.child(cell(
                // The heading has two lines (18 + 4 + 16). Keep a small
                // gutter without adding the form's padding to every button.
                form_line(height.max(px(38. + 2. * metrics::COMPACT_ROW_GAP)))
                    .when(tight, |d| d.px_2())
                    .flex_wrap()
                    .justify_end()
                    .child(caption)
                    .child(shared::item_controls().flex_none().max_w_full().child(pin).child(switch)),
                widget != Widget::Model,
            ));
        }
        let changed = self.look.widgets != Layout::default();
        let arrangement = shared::section()
            .flex_none()
            .child(
                row()
                    .min_h(height)
                    .flex_wrap()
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
                        ).ml_auto())
                    }),
            )
            .child(rows)
            .child(small().child(
                "Удерживайте виджет в чате, чтобы переместить его. Чтобы скрыть виджет, сначала открепите его.",
            ));
        let scale = self
            .card()
            .child(self.widget_sample(None))
            .child(self.numeric("Масштаб", Control::Scale, cx));
        col().gap_5().child(scale).child(arrangement)
    }

    /// Show the live strip when possible. A format page always has sample
    /// data, even when the actual widget is hidden or has no reading.
    fn widget_sample(&self, only: Option<Widget>) -> Div {
        let sample = only.is_some() || (!self.demo && self.active.is_none());
        let turn = if sample { None } else { self.badge_turn() };
        let mut items = Vec::new();
        for strip in Strip::ALL {
            for p in self.look.widgets.0 {
                if strip.contains(&p)
                    && only.map_or_else(|| if sample { p.visible } else { self.visible(&p, turn) }, |w| w == p.widget)
                {
                    items.push(
                        self.widget_slot(strip)
                            .child(self.badge_surface(p.widget, strip, &self.badge_content(p.widget, turn, sample))),
                    );
                }
            }
        }
        // The slider must not move vertically during a scrub or when the
        // last metric becomes temporarily unavailable.
        if items.is_empty() {
            items.push(small().child("В чате нет видимых виджетов"));
        }
        let strip = row()
            .id(("widget-sample", only.map_or(Layout::COUNT, |w| w as usize)))
            .min_w_0()
            .max_w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .children(items);
        col().min_w_0().px_3()
            .child(small().child("Предпросмотр"))
            .child(row().min_w_0().h(px(48.)).justify_center().child(strip))
    }

    pub(super) fn widget_preferences(&self, widget: Widget, cx: &Context<Self>) -> Div {
        let page = col().gap_5().child(self.card().child(self.widget_sample(Some(widget))));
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
