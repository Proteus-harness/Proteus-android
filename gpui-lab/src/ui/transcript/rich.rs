//! Markdown runs keep the same UTF-8 offsets for painting, tapping and selection.
use super::*;

type Highlight = (Range<usize>, HighlightStyle);

pub(super) fn syntax(chat: &Chat, language: &str, text: &SharedString) -> Vec<Highlight> {
    let paint = |(range, color)| {
        (
            range,
            HighlightStyle {
                color: Some(rgb(color).into()),
                ..Default::default()
            },
        )
    };
    if ["bash", "sh", "shell"]
        .iter()
        .any(|s| language.eq_ignore_ascii_case(s))
    {
        if text.len() > 16 * 1024 {
            return Vec::new();
        }
        let mut markdown = chat.markdown.borrow_mut();
        let shells = &mut markdown.shells;
        if let Some((_, syntax)) = shells.iter().find(|(value, _)| value == text) {
            return syntax.spans(text, false).map(paint).collect();
        }
        let syntax = crate::shell_syntax::Cache::default();
        let spans = syntax.spans(text, false).map(paint).collect();
        if shells.len() >= 2 {
            shells.pop_front();
        }
        shells.push_back((text.clone(), syntax));
        return spans;
    }
    let palette = theme();
    markup::code::tokens(language, text)
        .into_iter()
        .filter_map(|(range, role)| {
            let id = crate::palette::syntax_id(role)?;
            Some(paint((range, palette.syntax[id as usize]?)))
        })
        .collect()
}

// GPUI highlights don't carry font families. Resolve the inherited font only
// at layout time, keeping even mixed code/link/strong runs in one shaped line.
#[derive(IntoElement)]
struct Mixed {
    styled: StyledText,
    len: usize,
    highlights: Vec<Highlight>,
    code: Vec<Range<usize>>,
    mono: SharedString,
}

impl RenderOnce for Mixed {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let base = window.text_style();
        let mut runs = Vec::with_capacity(self.highlights.len() + 2);
        let mut start = 0;
        let mut code = self.code.iter().peekable();
        for (range, style) in self.highlights {
            if start < range.start {
                runs.push(base.to_run(range.start - start));
            }
            while code.peek().is_some_and(|span| span.end <= range.start) {
                code.next();
            }
            let mut run = base.to_run(range.len());
            if code.peek().is_some_and(|span| span.contains(&range.start)) {
                run.font.family = self.mono.clone();
            }
            if let Some(weight) = style.font_weight {
                run.font.weight = weight;
            }
            if let Some(italic) = style.font_style {
                run.font.style = italic;
            }
            if let Some(color) = style.color {
                run.color = color;
            }
            run.background_color = style.background_color;
            run.strikethrough = style.strikethrough;
            runs.push(run);
            start = range.end;
        }
        if start < self.len {
            runs.push(base.to_run(self.len - start));
        }
        self.styled.with_runs(runs)
    }
}

impl Chat {
    fn inline_text(
        &self,
        k: usize,
        text: SharedString,
        spans: &[markup::Span],
        selected: Option<Range<usize>>,
        cx: &Context<Self>,
    ) -> (Div, TextLayout) {
        let mut links = Vec::new();
        let mut code = Vec::new();
        let highlights = spans.iter().map(|(r, style)| {
            if let Some(url) = style.target.as_ref().filter(|_| !style.reference) {
                links.push((r.clone(), url.clone()));
            }
            if style.code {
                code.push(r.clone());
            }
            (
                r.clone(),
                HighlightStyle {
                    color: style.link.then(|| rgb(theme().link).into()),
                    font_weight: style.bold.then_some(FontWeight::BOLD),
                    font_style: style.italic.then_some(FontStyle::Italic),
                    strikethrough: style.strike.then(|| StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                    ..Default::default()
                },
            )
        });
        let highlights = match selected.filter(|r| !r.is_empty()) {
            Some(range) => selection_highlights(highlights, range),
            None => highlights.collect(),
        };
        let len = text.len();
        let styled = StyledText::new(text);
        let hit = styled.layout().clone();
        let mut line = div().min_w_0();
        line = if let Some(mono) = self.mono.clone().filter(|_| !code.is_empty()) {
            line.child(Mixed {
                styled,
                len,
                highlights,
                code,
                mono,
            })
        } else {
            line.child(styled.with_highlights(highlights))
        };
        if !links.is_empty() && self.panel.is_none() {
            let layout = hit.clone();
            let visit = self.visit;
            line = div().child(line.id(("markdown-link", k)).on_click(cx.listener(
                move |chat, event: &ClickEvent, _, cx| {
                    if chat.visit != visit
                        || chat.panel.is_some()
                        || chat.selected.is_some()
                        || chat.child.is_some()
                        || event.click_count() != 1
                    {
                        return;
                    }
                    let Ok(index) = layout.index_for_position(event.position()) else {
                        return;
                    };
                    if let Some((_, url)) = links.iter().find(|(range, _)| range.contains(&index)) {
                        cx.stop_propagation();
                        chat.os.open_web_link(url);
                    }
                },
            )));
        }
        (line, hit)
    }

    pub(super) fn paragraph(
        &self,
        k: usize,
        text: SharedString,
        spans: &[markup::Span],
        cx: &Context<Self>,
    ) -> Div {
        if !spans.iter().any(|(_, s)| s.code || s.link) {
            let styles = spans.iter().map(|(r, s)| {
                (
                    r.clone(),
                    HighlightStyle {
                        font_weight: s.bold.then_some(FontWeight::BOLD),
                        font_style: s.italic.then_some(FontStyle::Italic),
                        strikethrough: s.strike.then(|| StrikethroughStyle {
                            thickness: px(1.),
                            color: None,
                        }),
                        ..Default::default()
                    },
                )
            });
            return self.selectable(k, text, styles, cx);
        }
        let selected = self
            .selected
            .as_ref()
            .filter(|s| s.target == k && s.text == text)
            .map(|s| s.range.clone());
        let (line, hit) = self.inline_text(k, text.clone(), spans, selected, cx);
        self.rich_selection(
            k,
            text,
            line,
            move |p| Some(hit.index_for_position(p).unwrap_or_else(|i| i)),
            cx,
        )
    }

    fn rich_selection(
        &self,
        k: usize,
        text: SharedString,
        body: Div,
        index: impl Fn(Point<Pixels>) -> Option<usize> + 'static,
        cx: &Context<Self>,
    ) -> Div {
        if self.panel.is_some() || text.is_empty() {
            return body;
        }
        let chat = cx.weak_entity();
        let visit = self.visit;
        body.relative().child(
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
                        let Some(start) = index(e.start_position) else {
                            return;
                        };
                        let Some(end) = index(e.position) else { return };
                        let range = words(&text, start, end);
                        if chat
                            .update(cx, |this, cx| {
                                this.set_text_selection(visit, k, &text, range, win, cx)
                            })
                            .unwrap_or(false)
                        {
                            win.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(super) fn answer_table<T>(
        &self,
        k: usize,
        rows: &markup::Table<T>,
        align: &[markup::AlignKind],
        cx: &Context<Self>,
    ) -> Div
    where
        for<'a> SharedString: From<&'a T>,
    {
        let font = self.chat_size() * 14. / 15.;
        let mut data = Vec::with_capacity(rows.iter().len());
        let mut hits = Vec::new();
        let mut flat = String::new();
        let selected = self.selected.as_ref().filter(|s| s.target == k);
        for (y, row) in rows.iter().enumerate() {
            if y > 0 {
                flat.push('\n');
            }
            let mut cells = Vec::with_capacity(row.len());
            for (x, cell) in row.iter().enumerate() {
                if x > 0 {
                    flat.push(' ');
                }
                let start = flat.len();
                let value = SharedString::from(cell);
                flat.push_str(&value);
                let range = selected
                    .map(|s| {
                        s.range.start.saturating_sub(start).min(value.len())
                            ..s.range.end.saturating_sub(start).min(value.len())
                    })
                    .filter(|r| !r.is_empty() && value.get(r.clone()).is_some());
                let spans = rows.spans(y, x);
                let (line, hit) = self.inline_text(k.wrapping_add(start), value.clone(), spans, range, cx);
                hits.push((start, hit));
                let line = match align.get(x) {
                    Some(markup::AlignKind::Center) => line.text_center(),
                    Some(markup::AlignKind::Right) => line.text_right(),
                    _ => line,
                };
                cells.push((value, line, spans.iter().any(|(_, s)| s.code)));
            }
            data.push(cells);
        }
        let grid = row().flex_none().child(Grid {
            data,
            columns: align.len(),
            font,
            mono: self.mono.clone(),
        });
        let body = self.rich_selection(
            k,
            flat.into(),
            grid,
            move |p| {
                hits.iter()
                    .find_map(|(start, hit)| hit.index_for_position(p).ok().map(|i| start + i))
            },
            cx,
        );
        div()
            .min_w_0()
            .rounded(self.corners() * 0.5)
            .border_1()
            .border_color(rgb(theme().edge))
            .child(
                row()
                    .id(("markdown-table", k))
                    .relative().overflow_x_scroll()
                    .child(self.horizontal_owner())
                    .min_w_0()
                    .child(body),
            )
    }
}

#[derive(IntoElement)]
struct Grid {
    data: Vec<Vec<(SharedString, Div, bool)>>,
    columns: usize,
    font: f32,
    mono: Option<SharedString>,
}

impl RenderOnce for Grid {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let pad = window.rem_size() * 0.75;
        let mut widths = vec![px(self.font * 3.) + pad * 2.; self.columns];
        // Bound extra shaping for large responses. Later/wider cells wrap.
        let base = window.text_style();
        let mut budget = 256;
        for (y, cells) in self.data.iter().enumerate() {
            for (x, (text, _, code)) in cells.iter().enumerate() {
                let max = px(self.font * 24.);
                if text.len() > 256 {
                    widths[x] = max;
                    continue;
                }
                if budget == 0 || text.is_empty() || widths[x] == max {
                    continue;
                }
                budget -= 1;
                let mut run = base.to_run(text.len());
                if y == 0 {
                    run.font.weight = FontWeight::SEMIBOLD;
                }
                if *code && let Some(mono) = &self.mono {
                    run.font.family = mono.clone();
                }
                let w = window
                    .text_system()
                    .shape_line(text.clone(), px(self.font), &[run], None)
                    .width()
                    .ceil();
                widths[x] = widths[x].max(w + pad * 2. + px(2.)).min(max);
            }
        }
        let width = widths.iter().copied().fold(px(0.), |total, w| total + w);
        col()
            .w(width)
            .flex_none()
            .text_size(px(self.font))
            .line_height(px(self.font * 1.5))
            .children(self.data.into_iter().enumerate().map(|(y, cells)| {
                div()
                    .flex()
                    .flex_row()
                    .w_full()
                    .when(y == 0, |d| {
                        d.bg(rgb(theme().surface)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(y > 0, |d| d.border_t_1().border_color(rgb(theme().edge)))
                    .children(cells.into_iter().enumerate().map(|(x, (_, line, _))| {
                        col()
                            .justify_center()
                            .flex_none()
                            .w(widths[x])
                            .px(pad)
                            .py(px(7.))
                            .when(x > 0, |d| d.border_l_1().border_color(rgb(theme().edge)))
                            .child(line)
                    }))
            }))
    }
}
