//! Virtualize at message/chain granularity, preserve the visible row by its
//! opaque ID across historical inserts and streaming tail replacements.
use super::{link::HistoryLoad, *};
use crate::{
    draft::words,
    markup::{self, Block},
    session::tool_chain,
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

fn replace_virtual_rows(
    thread: &Thread, items: &mut Vec<Row>, stable: usize, had_activity: bool,
) -> usize {
    if stable == 0 {
        // A reset may retire a long history. Keep the new, smaller buffer.
        *items = thread.display_rows();
        return 0;
    }

    let activity = thread.thinking();
    let earlier = thread.has_earlier_row();
    let (mut count, raw) = if !had_activity
        && !activity
        && matches!(items.first(), Some(Row::Earlier)) == earlier
    {
        // No synthetic Activity row interrupts the ordering by raw index.
        // Reproject the boundary row, even if it was wholly stable: a
        // replacement may extend its tool group into the new live suffix.
        let first = items.partition_point(|row| match row {
            Row::Earlier => true,
            Row::Message(index) => *index + 1 < stable,
            Row::Tools(range) => range.end < stable,
            Row::Activity => false,
        });
        match items.get(first) {
            Some(Row::Message(raw)) if *raw > 0 => (first, *raw),
            Some(Row::Tools(range)) if range.start > 0 => (first, range.start),
            _ => (0, 0),
        }
    } else {
        (0, 0)
    };
    let mut prefix = count;
    thread.for_each_display_row_from(raw, activity, |row| {
        if let Some(old) = items.get_mut(count) {
            if prefix == count
                && *old == row
                && match &row {
                    Row::Earlier => true,
                    Row::Message(index) => *index < stable,
                    Row::Tools(range) => range.end <= stable,
                    Row::Activity => false,
                }
            {
                prefix += 1;
            } else {
                *old = row;
            }
        } else {
            items.push(row);
        }
        count += 1;
    });
    items.truncate(count);
    // A same-view update can move its anchor backwards into retained history.
    // Do not hold a large projection after that suffix has been discarded.
    if items.capacity() > count.saturating_mul(2).max(256) {
        *items = std::mem::take(items).into_boxed_slice().into_vec();
    }
    prefix
}

type Anchor = Option<(usize, String, Pixels)>;

#[derive(Clone, Copy)]
enum ToolDisclosure<'a> {
    Group { key: &'a str, member: &'a str },
    Row(&'a str),
}

impl<'a> ToolDisclosure<'a> {
    fn key(self) -> &'a str {
        match self {
            Self::Group { key, .. } | Self::Row(key) => key,
        }
    }

    fn matches(self, row: &Row, thread: &Thread) -> bool {
        let Row::Tools(range) = row else { return false };
        let member = match self {
            Self::Group { key, member } => {
                if key.strip_prefix("chain:") != Some(tool_chain(&thread.rows[range.start])) {
                    return false;
                }
                member
            }
            Self::Row(id) => id,
        };
        range.clone().any(|i| thread.rows[i].id == member)
    }
}

impl Chat {
    pub(super) fn reset_transcript(&mut self) {
        self.thread = Thread::default();
        self.thinking = None;
        // This visit is gone. Do not keep the long list's backing allocation
        // while another chat is opening or the phone has been forgotten.
        self.items = Vec::new();
        self.list.reset(0);
    }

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
            self.load_earlier(cursor, HistoryLoad::Auto, w, cx);
        }
    }
    pub(super) fn return_to_live(&mut self) {
        self.pager.stay_live();
        if self.thread.release_reading() {
            self.refresh_rows(None, false);
        }
        self.jump_latest();
    }

    pub(super) fn jump_latest(&self) {
        if self.look.autoscroll {
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.list.set_follow_mode(FollowMode::Normal);
            self.list.scroll_to_end();
        }
    }
    fn visible_anchor(&self) -> Option<(ListOffset, &Row)> {
        let at = self.list.logical_scroll_top();
        let item = self.items.get(at.item_ix)?;
        // Anchor content, not the movable load-more control. A page may be
        // several screens high, or it may contain no displayable rows.
        if matches!(item, Row::Earlier) {
            let item_ix = at.item_ix + 1;
            let at = ListOffset { item_ix, offset_in_item: px(0.) };
            Some((at, self.items.get(item_ix)?))
        } else {
            Some((at, item))
        }
    }

    pub(super) fn anchor(&self) -> Anchor {
        let (at, item) = self.visible_anchor()?;
        Some((at.item_ix, item.key(&self.thread).to_owned(), at.offset_in_item))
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
        let before = self.thread.retained_history_rows();
        let had_activity = before > 0 && self.thread.thinking();
        self.thread.replace(state);
        // A sliding live window can retire previously live tool rows and
        // clear their watch. Only trust the prefix before both boundaries.
        let stable = before.min(self.thread.retained_history_rows());
        if !self.thread.thinking() {
            self.thinking = None;
        } else if new_run || self.thinking.is_none() {
            self.thinking = Some(cx.new(|_| Activity {
                since: Instant::now(),
                tick: None,
            }));
        }
        // During a disclosure animation even an unchanged older tool row
        // can be changing height. Keep the existing full reflow in that case.
        let stable = if reset || self.disclosures.active() { 0 } else { stable };
        self.refresh_rows_from(anchor, false, stable, had_activity);
        if reset {
            self.jump_latest();
        }
    }
    pub(super) fn replace_tool_detail(&mut self, row: String, detail: wire::ToolDetail) {
        let anchor = self.visible_anchor().map(|(at, _)| at);
        let old = self.thread.detail.as_ref().map(|(id, _)| id.as_str());
        let [previous, current] = self.thread.find_rows(&self.items, [old, Some(&row)]);
        self.thread.detail = Some((row, detail));

        // This changes content, not the transcript's rows. Replacing the
        // one stored detail can resize its old and new virtual groups.
        for index in [previous, current.filter(|&i| Some(i) != previous)]
            .into_iter()
            .flatten()
        {
            self.list.remeasure_items(index..index + 1);
        }
        if let Some(at) = anchor {
            self.list.scroll_to(at);
        }
    }

    pub(super) fn refresh_rows(&mut self, anchor: Anchor, prepend: bool) {
        self.refresh_rows_from(anchor, prepend, 0, false);
    }

    fn refresh_rows_from(
        &mut self, anchor: Anchor, prepend: bool, stable: usize, had_activity: bool,
    ) {
        let start = replace_virtual_rows(&self.thread, &mut self.items, stable, had_activity);
        let size = self.items.len();
        let old = self.list.item_count();
        if old != size {
            let at = size.min(old);
            self.list.splice(at..old, size - at);
        }
        if start > 0 && matches!(self.items.first(), Some(Row::Earlier)) {
            // Its loading/retry label is independent of the message rows.
            self.list.remeasure_items(0..1);
        }
        self.list.remeasure_items(start..size);
        if prepend {
            self.list.pause_following_tail();
        }
        if !self.restore_anchor(anchor, start) && prepend {
            self.list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
        }
    }

    fn restore_anchor(&self, anchor: Anchor, stable_prefix: usize) -> bool {
        // The verified virtual prefix still maps to the same messages.
        // Outside it, look up the ID to account for prepends and regrouping.
        if let Some((index, id, offset)) = anchor
            && let Some(n) = (index < stable_prefix)
                .then_some(index)
                .or_else(|| self.thread.find_row(&self.items, &id))
        {
            self.list.scroll_to(ListOffset {
                item_ix: n,
                offset_in_item: offset,
            });
            true
        } else {
            false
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
                        chat.return_to_live();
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
                        let loading = self.pager.loading.is_some();
                        let label = if loading {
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
                                .when(!loading, |d| {
                                    d.on_click(cx.listener(move |chat, _, w, cx| {
                                        chat.load_earlier(cursor, HistoryLoad::Tap, w, cx);
                                    }))
                                }),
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
                                        .child(self.selectable(k, m.text.clone(), vec![], cx)),
                                    ),
                                )
                            }
                            Role::Assistant => body.child(self.answer(m, cx)),
                            _ => body.child(small().child(self.selectable(k, m.text.clone(), vec![], cx))),
                        };
                    *n
                }
            };
        let message = &self.thread.rows[end];
        if let Some(t) = &message.turn {
            let caption = self.look.caption(message.timestamp_ms, t);
            let id = message.id.clone();
            let k = key(&id, usize::MAX);
            let visit = self.visit;
            body = body.child(
                row()
                    .ml(px(-10.))
                    .mt(px(1.))
                    .child(
                        button(("copy", k), "Скопировать текст ответа")
                            .child(if self.copied.is_some_and(|(id, _)| id == k) {
                                icon("check", 16., GREEN)
                            } else {
                                icon("copy", 16., DIM)
                            })
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                chat.copy_visible_answer(visit, end, &id, cx);
                            })),
                    )
                    .child(small().flex_1().min_w_0().child(if self.copied == Some((k, true)) {
                        "Скопирована часть ответа".to_owned()
                    } else {
                        caption
                    })),
            );
        }
        body.into_any_element()
    }
    fn toggle_tool(
        &mut self,
        target: ToolDisclosure<'_>,
        visit: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.visit != visit || self.panel.is_some() {
            return false;
        }
        // History can prepend or merge groups between paint and dispatch.
        // Remeasure the current matching row, never its old neighbor.
        let matches = |row: &Row| target.matches(row, &self.thread);
        let index = if self.items.get(index).is_some_and(&matches) {
            index
        } else if let Some(current) = self.items.iter().position(matches) {
            current
        } else {
            return false;
        };
        let id = target.key();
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
        let visit = self.visit;
        let now = Instant::now();
        let rows = self.thread.rows.range(r.clone());
        let compact = if self.look.compact_tools {
            let first = &self.thread.rows[r.start];
            let id = format!("chain:{}", tool_chain(first));
            let member = first.id.clone();
            let open = self.thread.open.contains(&id);
            let group = key(&id, 0);
            let progress = self.disclosures.progress(&id, open, now);
            let (glyph, color) = status(rows.clone());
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
                    chat.toggle_tool(
                        ToolDisclosure::Group { key: &id, member: &member },
                        visit,
                        index,
                        cx,
                    );
                }));
            let chain = col().child(header);
            if !open && progress.is_none() {
                return chain;
            }
            Some((chain, group, progress))
        } else {
            None
        };
        let mut contents = col().w_full().min_w_0();
        for m in rows {
            let (glyph, color) = status(std::iter::once(m));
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
                    if chat.toggle_tool(ToolDisclosure::Row(&id), visit, index, cx)
                        && let Some(watch) = watch
                    {
                        chat.request_tool_detail(watch, id.clone(), w, cx);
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
                            details = details.child(self.code(key(&m.id, n), "", text.clone(), cx));
                        }
                    }
                    if detail.truncated {
                        details = details.child(small().child("Вывод сокращён"));
                    }
                } else {
                    details = details.child(self.code(k, "", m.text.clone(), cx));
                }
                tool = tool.child(motion::reveal(("details", k), progress, details));
            }
            contents = contents.child(tool);
        }
        if let Some((chain, group, progress)) = compact {
            chain.child(motion::reveal(("reveal-chain", group), progress, contents))
        } else {
            contents
        }
    }
    fn copy_visible_answer(
        &mut self,
        visit: u64,
        index: usize,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if self.visit != visit {
            return;
        }
        let is_footer = |row: &Message| row.id == id && row.turn.is_some();
        let rows = &self.thread.rows;
        let Some(end) = rows
            .get(index)
            .filter(|row| is_footer(row))
            .map(|_| index)
            .or_else(|| rows.iter().rposition(is_footer))
        else {
            return;
        };

        const LOAD: &str = "Текст ответа ещё не загружен. Откройте предыдущие сообщения.";
        const UNAVAILABLE: &str = "Текст ответа недоступен в показанной истории.";
        const EMPTY: &str = "В этом ходе нет текста ответа.";

        let (text, partial) = self.thread.answer_with_coverage(end);
        if text.is_empty() {
            self.notice = Some(if !partial {
                EMPTY
            } else if self.thread.previous().is_some() {
                LOAD
            } else {
                UNAVAILABLE
            });
            cx.notify();
        } else {
            if matches!(self.notice, Some(LOAD | UNAVAILABLE | EMPTY)) {
                self.notice = None;
            }
            self.copy(text, key(id, usize::MAX), partial, cx);
        }
    }

    fn answer_shell(place: markup::Placement, was_item: bool) -> Div {
        row()
            .items_start()
            .min_w_0()
            .when(place.quote, |d| {
                d.border_l_2()
                    .border_color(rgb(DIM))
                    .pl(px(10.))
                    .text_color(rgb(QUIET))
            })
            .when(place.depth > 0, |d| {
                d.pl(px(5. + place.depth.saturating_sub(1).min(4) as f32 * 14.))
                    .when(was_item, |d| d.mt(px(-8.)))
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(17.))
                            .text_color(rgb(QUIET))
                            .child(place.prefix),
                    )
            })
    }

    fn answer(&self, m: &Message, cx: &Context<Self>) -> Div {
        let mut body = col().gap(px(14.)).min_w_0();
        let mut was_item = false;
        for (i, block) in markup::blocks(&m.text).into_iter().enumerate() {
            let k = key(&m.id, i);
            let (place, content) = match block {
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
                    let p = Self::answer_shell(
                        markup::Placement {
                            prefix,
                            quote,
                            depth,
                        },
                        was_item,
                    )
                    .when(heading > 0, |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(if heading == 1 { 21. } else { 18. }))
                    })
                    .child(self.selectable(k, text.value, spans, cx).min_w_0().flex_1());
                    was_item = depth > 0;
                    body = body.child(p);
                    continue;
                }
                Block::Code(language, text, place) => (place, self.code(k, &language, text, cx)),
                Block::Table(rows, place) => {
                    let width = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    (
                        place,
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
                    )
                }
                Block::Rule(place) => (place, div().h(px(1.)).bg(rgb(EDGE))),
            };
            let item = place.depth > 0;
            body = body.child(if item || place.quote {
                Self::answer_shell(place, was_item).child(content.min_w_0().flex_1())
            } else {
                content
            });
            was_item = item;
        }
        body
    }
    fn code(
        &self,
        k: usize,
        language: &str,
        text: String,
        cx: &Context<Self>,
    ) -> Div {
        let rendered = SharedString::from(text);
        // The copy button shares the rendered buffer until it is clicked.
        let clipboard = rendered.clone();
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
                            .child(if self.copied.is_some_and(|(id, _)| id == k) {
                                icon("check", 16., GREEN)
                            } else {
                                icon("copy", 15., DIM)
                            })
                            .on_click(
                                cx.listener(move |chat, _, _, cx| {
                                    chat.copy(clipboard.as_str().to_owned(), k, false, cx)
                                }),
                            ),
                    ),
            )
            .child(
                self.selectable(k, rendered, vec![], cx)
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .when_some(self.mono.clone(), |d, f| d.font_family(f)),
            )
    }
    fn selectable(
        &self,
        target: usize,
        text: impl Into<SharedString>,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
        cx: &Context<Self>,
    ) -> Div {
        let text = text.into();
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
fn status<'a>(mut rows: impl Iterator<Item = &'a Message> + Clone) -> (&'static str, u32) {
    if rows.clone().any(|m| {
        matches!(
            m.tool_status.as_deref(),
            Some("failed" | "denied" | "cancelled")
        )
    }) {
        ("x", RED)
    } else if rows.any(|m| m.streaming || matches!(m.tool_status.as_deref(), Some("running" | "pending")))
    {
        ("loader-circle", BLUE)
    } else {
        ("check", GREEN)
    }
}
