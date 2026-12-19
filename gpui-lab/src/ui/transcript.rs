//! Virtualize at message/chain granularity, preserve the visible row by its
//! opaque ID across historical inserts and streaming tail replacements.
use super::*;
use crate::{
    draft::words,
    markup::{self, Block},
};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;
use wire::{Message, Role};
fn key(id: &str, block: usize) -> usize {
    let mut h = DefaultHasher::new();
    (id, block).hash(&mut h);
    h.finish() as usize
}
include!("../../../branding/caption_runs.rs");

// Only the caption is invalidated on a timer; never rebuild the chat or
// reparse its Markdown on every frame of the highlight.
pub(super) struct Activity {
    since: Instant,
    tick: Option<Task<()>>,
}
impl Render for Activity {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let elapsed = self.since.elapsed();
        let moving = motion::moves(cx) && w.is_window_active();
        if self.tick.is_none() {
            let wait = if moving {
                Duration::from_secs_f32(1. / 24.)
            } else {
                Duration::from_secs(elapsed.as_secs() + 1) - elapsed
            };
            self.tick = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.tick = None;
                    cx.notify();
                });
            }));
        }
        let phase = moving.then(|| (elapsed.as_millis() % 1200) as f32 / 1200.);
        let runs = caption_runs(
            "Думаю",
            &w.text_style(),
            rgb(DIM).into(),
            rgb(INK).into(),
            phase,
        );
        row()
            .gap(px(8.))
            .child(
                small()
                    .text_size(px(14.))
                    .child(StyledText::new("Думаю").with_runs(runs)),
            )
            .child(small().child(format!("{} с", elapsed.as_secs())))
    }
}

type Anchor = Option<(String, Pixels)>;
impl Chat {
    pub(super) fn preload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ready || self.panel.is_some() || self.selected.is_some() {
            return;
        }
        let Some(cursor) = self.thread.previous().filter(|c| self.pager.automatic(*c)) else {
            return;
        };
        let at = self.list.logical_scroll_top();
        // A single row can be a 96 KiB response. Don't traverse earlier
        // fragments just because its row index is small.
        if at.item_ix <= 3 && at.offset_in_item < px(220.) {
            self.load_earlier(cursor, w, cx);
        }
    }
    pub(super) fn jump_latest(&self) {
        if self.look.autoscroll {
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.list.set_follow_mode(FollowMode::Normal);
            self.list.scroll_to_end();
        }
    }
    pub(super) fn anchor(&self) -> Anchor {
        let at = self.list.logical_scroll_top();
        let item = self.items.get(at.item_ix)?;
        // Anchor content, not the movable load-more control. A page may be
        // several screens high, or it may contain no displayable rows.
        let (item, offset) = if matches!(item, Row::Earlier) {
            (self.items.get(at.item_ix + 1)?, px(0.))
        } else {
            (item, at.offset_in_item)
        };
        Some((item.key(&self.thread).to_owned(), offset))
    }
    pub(super) fn replace(&mut self, state: wire::State, reset: bool, cx: &mut Context<Self>) {
        let anchor = (!reset && !self.list.is_following_tail())
            .then(|| self.anchor())
            .flatten();
        let new_run = reset || self.thread.tail.run_id != state.run_id;
        if reset {
            self.show_jump = false;
            self.disclosures = Default::default();
        }
        self.thread.replace(state);
        if !self.thread.thinking() {
            self.thinking = None;
        } else if new_run || self.thinking.is_none() {
            self.thinking = Some(cx.new(|_| Activity {
                since: Instant::now(),
                tick: None,
            }));
        }
        self.refresh_rows(anchor, false);
        if reset {
            self.jump_latest();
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
        self.list.remeasure_items(0..size);
        if prepend {
            self.list.pause_following_tail();
        }
        if let Some((id, offset)) = anchor
            && let Some(n) = self.thread.find_row(&self.items, &id)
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
        let transcript = list(
            self.list.clone(),
            cx.processor(|chat, i, w, cx| {
                // The leading overdraw also mounts Earlier on a short initial
                // viewport and after a page of hidden/collapsed rows. No
                // gesture is required when the list cannot yet scroll.
                if i == 0
                    && chat.ready
                    && chat.panel.is_none()
                    && chat.selected.is_none()
                    && let Some(cursor) =
                        chat.thread.previous().filter(|c| chat.pager.automatic(*c))
                {
                    let view = cx.weak_entity();
                    w.defer(cx, move |w, cx| {
                        let _ = view.update(cx, |chat, cx| {
                            if chat.thread.previous() == Some(cursor) {
                                chat.preload(w, cx);
                            }
                        });
                    });
                }
                chat.render_row(i, cx)
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        // Observe the actual last row after layout (also on IME resize and
        // disclosure frames). The scrollbar only knows measured row heights.
        let list = self.list.clone();
        let view = cx.weak_entity();
        let shown = self.show_jump;
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(transcript)
            .on_children_prepainted(move |_, w, cx| {
                let viewport = list.viewport_bounds();
                let below = viewport.size.height > px(0.)
                    && list.item_count().checked_sub(1).is_some_and(|last| {
                        list.bounds_for_item(last)
                            .is_none_or(|b| b.bottom() > viewport.bottom() + px(1.))
                    });
                if below != shown {
                    let view = view.clone();
                    w.defer(cx, move |_, cx| {
                        let _ = view.update(cx, |chat, cx| {
                            chat.show_jump = below;
                            cx.notify();
                        });
                    });
                }
            })
            .when(shown && self.selected.is_none(), |body| {
                let jump = button("jump-latest", "К последним сообщениям")
                    .child(
                        row()
                            .size(px(32.))
                            .rounded_full()
                            .bg(rgb(FIELD))
                            .justify_center()
                            .child(icon("arrow-down", 16., INK)),
                    )
                    .on_click(cx.listener(|chat, _, _, cx| {
                        chat.jump_latest();
                        cx.notify();
                    }));
                body.child(
                    row()
                        .absolute()
                        .bottom(px(4.))
                        .w_full()
                        .justify_center()
                        .child(motion::enter("jump-enter", jump, 5., cx)),
                )
            })
            .into_any_element()
    }
    fn render_row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let item = &self.items[i];
        let mut body = col()
            .text_size(px(self.look.text_size as f32))
            .line_height(px(self.look.text_size as f32 * 1.5))
            .w_full()
            .px(px(15.))
            .pt(px(if i == 0 { 25. } else { 12. }))
            .pb(px(10.));
        let end =
            match item {
                Row::Earlier => {
                    let mut top = col().items_center();
                    if let Some(cursor) = self.thread.previous() {
                        let label = if self.pager.loading.is_some() {
                            "Загрузка…"
                        } else if self.pager.failed == Some(cursor) {
                            if self.pager.stale {
                                "История изменилась · Обновить"
                            } else {
                                "Повторить загрузку"
                            }
                        } else if cursor.text_end.is_some() {
                            "Загрузить начало сообщения"
                        } else {
                            "Загрузить предыдущие сообщения"
                        };
                        top = top.child(
                            action("older", label)
                                .bg(rgb(SURFACE))
                                .rounded(self.corners() * 0.5)
                                .text_size(px(14.))
                                .on_click(cx.listener(move |chat, _, w, cx| {
                                    chat.pager.scrolled();
                                    chat.load_earlier(cursor, w, cx);
                                })),
                        );
                    }
                    if self.thread.clipped {
                        top = top.child(small().child("Часть истории доступна только на ПК"));
                    }
                    return body.child(top).into_any_element();
                }
                Row::Activity => {
                    return body.children(self.thinking.clone()).into_any_element();
                }
                Row::Tools(r) => {
                    body = body.child(self.tools(i, r.clone(), cx));
                    r.end - 1
                }
                Row::Message(n) => {
                    let m = &self.thread.rows[*n];
                    let k = key(&m.id, 0);
                    body =
                        match m.role {
                            Role::User => {
                                body.pb(px(20.)).child(
                                    row().justify_end().child(
                                        shared::user_surface(
                                            ("bubble", k).into(),
                                            rgb(FIELD).into(),
                                            rgb(INK).into(),
                                            self.corners(),
                                        )
                                        .child(self.selectable(k, &m.text, vec![], cx)),
                                    ),
                                )
                            }
                            Role::Assistant => body.child(self.answer(m, cx)),
                            _ => body.child(small().child(self.selectable(k, &m.text, vec![], cx))),
                        };
                    *n
                }
            };
        let message = &self.thread.rows[end];
        if let Some(t) = &message.turn {
            let caption = self.look.caption(message.timestamp_ms, t);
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
                    .child(small().flex_1().min_w_0().child(caption)),
            );
        }
        body.into_any_element()
    }
    fn toggle_tool(&mut self, id: &str, index: usize, cx: &mut Context<Self>) -> bool {
        let open = !self.thread.open.remove(id);
        if open {
            self.thread.open.insert(id.to_owned());
        }
        self.list.pause_following_tail();
        if motion::moves(cx) {
            self.disclosures.toggle(id, open, Instant::now());
        }
        // Reflow only this virtual row. Preserve the reader's absolute offset
        // instead of shifting the whole list proportionally with its height.
        if index < self.list.item_count() {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
        open
    }
    fn tools(&self, index: usize, r: Range<usize>, cx: &Context<Self>) -> Div {
        let first = &self.thread.rows[r.start];
        let chain = first
            .tool_layout
            .as_ref()
            .and_then(|l| l.chain.as_deref())
            .unwrap_or(&first.id);
        let id = format!("chain:{chain}");
        let open = self.thread.open.contains(&id);
        let now = Instant::now();
        let group = key(&id, 0);
        let progress = self.disclosures.progress(&id, open, now);
        let rows = &self.thread.rows[r.clone()];
        let (glyph, color) = status(rows);
        let header = line(("chain", group), "Вызовы инструментов")
            .ml(px(-9.))
            .child(icon(glyph, 14., color))
            .child(
                small()
                    .text_size(px(14.))
                    .child(shared::tool_count(r.len(), 0)),
            )
            .child(motion::chevron("group-chevron", open, 14., cx))
            .on_click(cx.listener(move |chat, _, _, cx| {
                chat.toggle_tool(&id, index, cx);
            }));
        let chain = col().when(self.look.compact_tools, |d| d.child(header));
        if self.look.compact_tools && !open && progress.is_none() {
            return chain;
        }
        let mut contents = col().w_full().min_w_0();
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
                .child(motion::chevron("tool-chevron", expanded, 13., cx))
                .on_click(cx.listener(move |chat, _, w, cx| {
                    if chat.toggle_tool(&id, index, cx)
                        && let Some(watch) = watch
                    {
                        chat.query(Query::Detail(watch, id.clone()), w, cx);
                    }
                }));
            tool = tool.child(heading);
            let progress = self.disclosures.progress(&m.id, expanded, now);
            if expanded || progress.is_some() {
                let mut details = col().min_w_0().w_full();
                if let Some((_, detail)) = self.thread.detail.as_ref().filter(|(id, _)| id == &m.id)
                {
                    for (n, text) in [&detail.subject, &detail.output].into_iter().enumerate() {
                        if !text.is_empty() {
                            details = details.child(self.code(key(&m.id, n), "", text, cx));
                        }
                    }
                    if detail.truncated {
                        details = details.child(small().child("Вывод сокращён"));
                    }
                } else {
                    details = details.child(self.code(k, "", &m.text, cx));
                }
                tool = tool.child(motion::reveal(("details", k), progress, details));
            }
            contents = contents.child(tool);
        }
        if self.look.compact_tools {
            return chain.child(motion::reveal(("reveal-chain", group), progress, contents));
        }
        contents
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
