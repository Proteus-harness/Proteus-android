use super::*;
use crate::{
    draft::words,
    session::{CODE, Status, TABLE, TASKS, TOOLS, Turn},
};
impl Chat {
    pub(super) fn transcript(&self, cx: &Context<Self>) -> AnyElement {
        col()
            .flex_1()
            .min_h_0()
            .id("history-list")
            .overflow_y_scroll()
            .track_scroll(&self.list)
            .px(px(16.))
            .py(px(12.))
            .gap(px(10.))
            .children(
                self.session
                    .turns
                    .iter()
                    .enumerate()
                    .map(|(i, turn)| self.turn(i, turn, cx)),
            )
            .into_any_element()
    }
    fn turn(&self, i: usize, turn: &Turn, cx: &Context<Self>) -> Div {
        let key = i * 2;
        let mut item = col().flex_none().gap(px(10.)).child(
            row().justify_end().child(
                div()
                    .max_w(relative(0.94))
                    .bg(rgb(FIELD))
                    .rounded(px(self.corners))
                    .py(px(6.))
                    .px(px(12.))
                    .child(self.selectable(key, &turn.question, cx)),
            ),
        );
        if turn.report {
            item = item.child(
                row()
                    .id("tools")
                    .h(px(34.))
                    .gap(px(7.))
                    .child(icon(CHECK, 15., GREEN))
                    .child(small().child("Инструменты · 5"))
                    .child(icon(
                        if self.tools { DOWN } else { "M9 6l6 6-6 6" },
                        13.,
                        DIM,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tools = !this.tools;
                        cx.notify();
                    })),
            );
            if self.tools {
                item = item.child(
                    col()
                        .pl(px(22.))
                        .gap(px(6.))
                        .children(TOOLS.into_iter().map(|t| {
                            row()
                                .gap(px(6.))
                                .child(icon(CHECK, 14., GREEN))
                                .child(small().child(t))
                        }))
                        .with_animation(
                            "show-tools",
                            Animation::new(Duration::from_millis(170)),
                            |d, t| d.opacity(t),
                        ),
                );
            }
        }
        if !turn.answer.is_empty() {
            item = item.child(
                div()
                    .when(turn.report, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(self.selectable(key + 1, &turn.answer, cx)),
            );
        }
        if turn.report {
            item = item.child(self.report(cx));
        }
        if turn.status == Status::Streaming {
            return item.child(
                small().child("Формирую демо-ответ…").with_animation(
                    "stream",
                    Animation::new(Duration::from_millis(1200))
                        .repeat()
                        .with_max_fps(24.),
                    |d, t| d.opacity(0.55 + (t * std::f32::consts::PI).sin() * 0.45),
                ),
            );
        }
        let mut label = if turn.status == Status::Stopped {
            "Остановлено".into()
        } else {
            turn.stamp.to_owned()
        };
        if self.show_tps && turn.status == Status::Complete {
            label.push_str("  ·  24,8 TPS");
        }
        label.push_str("  ·  ");
        label.push_str(MODELS[turn.choice.model]);
        item.child(
            row()
                .mt(px(-13.))
                .ml(px(-10.))
                .child(
                    button(("copy", i), "Скопировать ответ")
                        .child(if self.copied == Some(key + 1) {
                            icon(CHECK, 17., GREEN)
                        } else {
                            icon(COPY, 16., DIM)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy(this.session.turns[i].copy_text(), key + 1, cx)
                        })),
                )
                .child(small().flex_1().min_w_0().truncate().child(label)),
        )
    }
    fn report(&self, cx: &Context<Self>) -> Div {
        let tasks = col()
            .gap(px(4.))
            .children(TASKS.into_iter().map(|(text, checked)| {
                row()
                    .gap(px(8.))
                    .child(
                        row()
                            .size(px(16.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(if checked { BLUE } else { DIM }))
                            .when(checked, |d| d.bg(rgb(BLUE)).child(icon(CHECK, 14., BG))),
                    )
                    .child(text)
            }));
        let table = col()
            .w(px(210.))
            .max_w_full()
            .rounded(px(self.corners.min(7.)))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(EDGE))
            .overflow_hidden()
            .children(TABLE.into_iter().enumerate().map(|(i, (key, val))| {
                row()
                    .text_size(px(14.))
                    .when(i != 0, |r| r.border_t_1().border_color(rgb(EDGE)))
                    .when(i == 0, |r| r.font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .px(px(10.))
                            .py(px(6.))
                            .w(px(96.))
                            .border_r_1()
                            .border_color(rgb(EDGE))
                            .child(key),
                    )
                    .child(div().px(px(10.)).child(val))
            }));
        let code = col()
            .max_w_full()
            .w(px(224.))
            .rounded(px(self.corners))
            .bg(rgb(SURFACE))
            .px(px(12.))
            .pb(px(10.))
            .child(
                row().justify_between().child(small().child("sh")).child(
                    button("copy-code", "Скопировать команду")
                        .mr(px(-8.))
                        .child(if self.copied == Some(usize::MAX) {
                            icon(CHECK, 16., GREEN)
                        } else {
                            icon(COPY, 15., DIM)
                        })
                        .on_click(
                            cx.listener(|this, _, _, cx| this.copy(CODE.into(), usize::MAX, cx)),
                        ),
                ),
            )
            .child(
                row().gap(px(10.)).child(small().child("1")).child(
                    div()
                        .text_size(px(13.))
                        .when_some(self.mono.clone(), |d, font| d.font_family(font))
                        .child(CODE),
                ),
            );
        col()
            .gap(px(14.))
            .pt(px(2.))
            .child(tasks)
            .child(table)
            .child(code)
    }
    fn selectable(&self, target: usize, text: &str, cx: &Context<Self>) -> Div {
        let text = SharedString::from(text.to_owned());
        let range = self
            .selected
            .as_ref()
            .filter(|s| s.target == target)
            .map(|s| s.range.clone());
        let styled = StyledText::new(text.clone()).with_highlights(range.map(|r| {
            (
                r,
                HighlightStyle {
                    background_color: Some(rgb(0x435683).into()),
                    ..Default::default()
                },
            )
        }));
        let layout = styled.layout().clone();
        let chat = cx.weak_entity();
        div()
            .relative()
            .child(styled)
            .when(self.panel.is_none(), |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let clip = window.content_mask().bounds;
                            window.on_mouse_event(move |e: &LongPressEvent, phase, win, cx| {
                                if !phase.bubble()
                                    || !matches!(e.phase, TouchPhase::Started | TouchPhase::Moved)
                                    || !bounds.contains(&e.start_position)
                                    || !clip.contains(&e.start_position)
                                {
                                    return;
                                }
                                let index = |p| layout.index_for_position(p).unwrap_or_else(|i| i);
                                let range =
                                    words(&text, index(e.start_position), index(e.position));
                                let _ = chat.update(cx, |this, cx| {
                                    this.root.focus(win, cx);
                                    this.selected = Some(Selection {
                                        target,
                                        range,
                                        text: text.clone(),
                                    });
                                    cx.notify();
                                });
                                win.prevent_default();
                                cx.stop_propagation();
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}
