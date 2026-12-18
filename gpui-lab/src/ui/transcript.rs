//! Virtualize at message/chain granularity, preserve the visible row by its
//! opaque ID across historical inserts and streaming tail replacements.
use super::*;
use crate::{
    draft::words,
    markup::{self, Block},
};
use std::hash::{DefaultHasher, Hash, Hasher};
use wire::{Message, Role};
fn key(id: &str, block: usize) -> usize {
    let mut h = DefaultHasher::new();
    (id, block).hash(&mut h);
    h.finish() as usize
}
type Anchor = Option<(String, Pixels)>;
impl Chat {
    pub(super) fn anchor(&self) -> Anchor {
        let at = self.list.logical_scroll_top();
        let item = self.items.get(at.item_ix)?;
        if matches!(item, Row::Earlier) {
            return None;
        }
        Some((item.key(&self.thread).to_owned(), at.offset_in_item))
    }
    pub(super) fn replace(&mut self, state: wire::State, reset: bool) {
        let anchor = (!reset && !self.list.is_following_tail())
            .then(|| self.anchor())
            .flatten();
        self.thread.replace(state);
        self.refresh_rows(anchor, false);
        if reset {
            self.list.set_follow_mode(FollowMode::Tail);
        }
    }
    pub(super) fn refresh_rows(&mut self, anchor: Anchor, prepend: bool) {
        self.items = self.thread.display_rows();
        let size = self.items.len();
        let old = self.list.item_count();
        if old != size {
            let at = size.min(old);
            self.list.splice(at..old, size - at);
        }
        self.list.remeasure();
        if prepend {
            self.list.pause_following_tail();
        }
        if let Some((id, offset)) = anchor
            && let Some(n) = self.items.iter().position(|i| i.key(&self.thread) == id)
        {
            self.list.scroll_to(ListOffset {
                item_ix: n,
                offset_in_item: offset,
            });
        } else if prepend {
            self.list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
        }
    }
    pub(super) fn transcript(&self, cx: &Context<Self>) -> AnyElement {
        list(
            self.list.clone(),
            cx.processor(|chat, i, _, cx| chat.render_row(i, cx)),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    }
    fn render_row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let item = &self.items[i];
        let mut body = col()
            .w_full()
            .px(px(15.))
            .pt(px(if i == 0 { 25. } else { 12. }))
            .pb(px(10.));
        let end = match item {
            Row::Earlier => {
                let mut top = col().items_center();
                if let Some(cursor) = self.thread.older {
                    top = top.child(
                        action(
                            "older",
                            if self.loading {
                                "Загрузка…"
                            } else {
                                "Загрузить предыдущие сообщения"
                            },
                        )
                        .bg(rgb(SURFACE))
                        .text_size(px(14.))
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            if chat.thread.older == Some(cursor) {
                                chat.query(Query::History(cursor), w, cx);
                            }
                        })),
                    );
                }
                if self.thread.clipped {
                    top = top.child(small().child("Часть истории доступна только на ПК"));
                }
                return body.child(top).into_any_element();
            }
            Row::Activity => {
                return body
                    .child(
                        small().child("Думаю").with_animation(
                            "thinking",
                            Animation::new(Duration::from_millis(1200))
                                .repeat()
                                .with_max_fps(24.),
                            |d, t| d.opacity(0.55 + (t * std::f32::consts::PI).sin() * 0.45),
                        ),
                    )
                    .into_any_element();
            }
            Row::Tools(r) => {
                body = body.child(self.tools(r.clone(), cx));
                r.end - 1
            }
            Row::Message(n) => {
                let m = &self.thread.rows[*n];
                let k = key(&m.id, 0);
                body = match m.role {
                    Role::User => body.pb(px(20.)).child(
                        row().justify_end().child(
                            shared::user_surface(
                                ("bubble", k).into(),
                                rgb(FIELD).into(),
                                rgb(INK).into(),
                                self.corners(),
                            )
                            .child(self.selectable(
                                k,
                                &m.text,
                                vec![],
                                cx,
                            )),
                        ),
                    ),
                    Role::Assistant => body.child(self.answer(m, cx)),
                    _ => body.child(small().child(self.selectable(k, &m.text, vec![], cx))),
                };
                *n
            }
        };
        let message = &self.thread.rows[end];
        if let Some(t) = &message.turn {
            let stamp = message
                .timestamp_ms
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string());
            let mut labels = stamp.into_iter().collect::<Vec<_>>();
            if self.look.show_tps
                && let Some(rate) = t.tps
            {
                labels.push(shared::speed(rate));
            }
            if self.look.show_model && !t.model.is_empty() {
                labels.push(t.model.clone());
            }
            if self.look.show_tokens {
                if let Some(n) = t.input_tokens {
                    labels.push(format!("Вход {n}"));
                }
                if let Some(n) = t.output_tokens {
                    labels.push(format!("Выход {n}"));
                }
            }
            if self.look.show_cache
                && let Some(v) = t
                    .cached_input_tokens
                    .zip(t.input_tokens)
                    .and_then(|(h, n)| shared::cache_hit(h, n))
            {
                labels.push(v);
            }
            let id = message.id.clone();
            let k = key(&id, usize::MAX);
            body = body.child(
                row()
                    .ml(px(-10.))
                    .mt(px(1.))
                    .child(
                        button(("copy", k), "Скопировать ответ")
                            .child(if self.copied == Some(k) {
                                icon("check", 16., GREEN)
                            } else {
                                icon("copy", 16., DIM)
                            })
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                if let Some(n) = chat.thread.rows.iter().position(|m| m.id == id) {
                                    let text = chat.thread.answer(n);
                                    if !text.is_empty() {
                                        chat.copy(text, k, cx);
                                    }
                                }
                            })),
                    )
                    .child(small().flex_1().min_w_0().child(labels.join("  ·  "))),
            );
        }
        body.into_any_element()
    }
    fn tools(&self, r: Range<usize>, cx: &Context<Self>) -> Div {
        let first = &self.thread.rows[r.start];
        let chain = first
            .tool_layout
            .as_ref()
            .and_then(|l| l.chain.as_deref())
            .unwrap_or(&first.id);
        let id = format!("chain:{chain}");
        let open = self.thread.open.contains(&id);
        let rows = &self.thread.rows[r.clone()];
        let (glyph, color) = status(rows);
        let header = line(("chain", key(&id, 0)), "Вызовы инструментов")
            .ml(px(-9.))
            .child(icon(glyph, 14., color))
            .child(
                small()
                    .text_size(px(14.))
                    .child(shared::tool_count(r.len(), 0)),
            )
            .child(icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                14.,
                DIM,
            ))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if !chat.thread.open.remove(&id) {
                    chat.thread.open.insert(id.clone());
                }
                chat.list.remeasure();
                cx.notify();
            }));
        let mut chain = col().child(header);
        if !open {
            return chain;
        }
        for m in rows {
            let (glyph, color) = status(std::slice::from_ref(m));
            let layout = m.tool_layout.as_ref();
            let watch = layout.and_then(|l| l.watch);
            let id = m.id.clone();
            let k = key(&id, 0);
            let expanded = self.thread.open.contains(&id);
            let name = match m.tool_name.as_deref() {
                Some("exec_command") => "shell",
                Some(n) => n,
                None => m.text.split(" · ").next().unwrap_or("Tool"),
            };
            let mut tool = col().ml(px(if layout.is_some_and(|l| l.parent.is_some()) {
                29.
            } else {
                11.
            }));
            let heading = line(("tool", k), name)
                .child(icon(glyph, 14., color))
                .child(div().text_size(px(14.)).truncate().child(name.to_string()))
                .when_some(layout.and_then(|l| l.patch), |d, (a, b)| {
                    d.child(small().text_color(rgb(GREEN)).child(format!("+{a}")))
                        .child(small().text_color(rgb(RED)).child(format!("−{b}")))
                })
                .child(icon(
                    if expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    13.,
                    DIM,
                ))
                .on_click(cx.listener(move |chat, _, w, cx| {
                    if !chat.thread.open.remove(&id) {
                        chat.thread.open.insert(id.clone());
                        if let Some(watch) = watch {
                            chat.query(Query::Detail(watch, id.clone()), w, cx);
                        }
                    }
                    chat.list.remeasure();
                    cx.notify();
                }));
            tool = tool.child(heading);
            if expanded {
                if let Some((_, detail)) = self.thread.detail.as_ref().filter(|(id, _)| id == &m.id)
                {
                    for (n, text) in [&detail.subject, &detail.output].into_iter().enumerate() {
                        if !text.is_empty() {
                            tool = tool.child(self.code(key(&m.id, n), "", text, cx));
                        }
                    }
                    if detail.truncated {
                        tool = tool.child(small().child("Вывод сокращён"));
                    }
                } else {
                    tool = tool.child(self.code(k, "", &m.text, cx));
                }
            }
            chain = chain.child(tool);
        }
        chain
    }
    fn answer(&self, m: &Message, cx: &Context<Self>) -> Div {
        let mut body = col().gap(px(14.)).min_w_0();
        let mut was_item = false;
        for (i, block) in markup::blocks(&m.text).into_iter().enumerate() {
            let k = key(&m.id, i);
            match block {
                Block::Paragraph {
                    text,
                    prefix,
                    heading,
                    quote,
                    depth,
                } => {
                    let spans = text
                        .spans
                        .into_iter()
                        .map(|(r, s)| {
                            (
                                r,
                                HighlightStyle {
                                    color: s.link.then(|| rgb(BLUE).into()),
                                    font_weight: s.bold.then_some(FontWeight::SEMIBOLD),
                                    font_style: s.italic.then_some(FontStyle::Italic),
                                    strikethrough: s.strike.then(|| StrikethroughStyle {
                                        thickness: px(1.),
                                        color: None,
                                    }),
                                    background_color: s.code.then(|| rgb(EDGE).into()),
                                    ..Default::default()
                                },
                            )
                        })
                        .collect();
                    let p = row()
                        .items_start()
                        .min_w_0()
                        .when(heading > 0, |d| {
                            d.font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(if heading == 1 { 21. } else { 18. }))
                        })
                        .when(quote, |d| {
                            d.border_l_2()
                                .border_color(rgb(DIM))
                                .pl(px(10.))
                                .text_color(rgb(QUIET))
                        })
                        .when(depth > 0, |d| {
                            d.pl(px(5. + depth.saturating_sub(1).min(4) as f32 * 14.))
                                .when(was_item, |d| d.mt(px(-8.)))
                                .child(
                                    div()
                                        .flex_none()
                                        .min_w(px(17.))
                                        .text_color(rgb(QUIET))
                                        .child(prefix),
                                )
                        })
                        .child(
                            self.selectable(k, &text.value, spans, cx)
                                .min_w_0()
                                .flex_1(),
                        );
                    was_item = depth > 0;
                    body = body.child(p);
                    continue;
                }
                Block::Code(language, text) => {
                    body = body.child(self.code(k, &language, &text, cx))
                }
                Block::Table(rows) => {
                    let width = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    body = body.child(
                        col()
                            .overflow_hidden()
                            .rounded(self.corners() * 0.5)
                            .border_1()
                            .border_color(rgb(EDGE))
                            .children(rows.into_iter().enumerate().map(|(n, cells)| {
                                row()
                                    .items_start()
                                    .when(n == 0, |d| {
                                        d.bg(rgb(SURFACE)).font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(n > 0, |d| d.border_t_1().border_color(rgb(EDGE)))
                                    .children(cells.into_iter().map(|cell| {
                                        div()
                                            .w(relative(1. / width as f32))
                                            .p(px(6.))
                                            .text_size(px(14.))
                                            .child(cell)
                                    }))
                            })),
                    );
                }
                Block::Rule => body = body.child(div().h(px(1.)).bg(rgb(EDGE))),
            }
            was_item = false;
        }
        body
    }
    fn code(&self, k: usize, language: &str, text: &str, cx: &Context<Self>) -> Div {
        let content = text.to_owned();
        col()
            .bg(rgb(SURFACE))
            .px(px(12.))
            .pb(px(10.))
            .mb(px(6.))
            .rounded(self.corners())
            .child(
                row()
                    .justify_between()
                    .child(small().flex_1().truncate().child(language.to_owned()))
                    .child(
                        button(("copy-block", k), "Скопировать блок")
                            .child(if self.copied == Some(k) {
                                icon("check", 16., GREEN)
                            } else {
                                icon("copy", 15., DIM)
                            })
                            .on_click(
                                cx.listener(move |chat, _, _, cx| {
                                    chat.copy(content.clone(), k, cx)
                                }),
                            ),
                    ),
            )
            .child(
                self.selectable(k, text, vec![], cx)
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .when_some(self.mono.clone(), |d, f| d.font_family(f)),
            )
    }
    fn selectable(
        &self,
        target: usize,
        text: &str,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
        cx: &Context<Self>,
    ) -> Div {
        let text = SharedString::from(text.to_owned());
        let range = self
            .selected
            .as_ref()
            .filter(|s| s.target == target && s.text == text)
            .map(|s| s.range.clone());
        let styled = StyledText::new(text.clone()).with_highlights(if let Some(r) = range {
            vec![(
                r,
                HighlightStyle {
                    background_color: Some(rgb(0x435683).into()),
                    ..Default::default()
                },
            )]
        } else {
            highlights
        });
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
fn status(rows: &[Message]) -> (&'static str, u32) {
    if rows.iter().any(|m| {
        matches!(
            m.tool_status.as_deref(),
            Some("failed" | "denied" | "cancelled")
        )
    }) {
        ("x", RED)
    } else if rows
        .iter()
        .any(|m| m.streaming || matches!(m.tool_status.as_deref(), Some("running" | "pending")))
    {
        ("loader-circle", BLUE)
    } else {
        ("check", GREEN)
    }
}
