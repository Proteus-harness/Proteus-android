//! Drag uses the last painted strips, including empty destinations. The strips
//! stay outside their own scroll masks; a badge never steals a neighbouring
//! control's long press, even when some of its text has scrolled out of view.
use super::*;
use crate::layout::Layout;
use crate::layout::reorder::{Gap, Preview};
use surfaces::widgets as paint;

type Rect = Bounds<Pixels>;
type Slot = Rc<Cell<Option<Rect>>>;

#[derive(Default)]
pub(in crate::ui) struct Geometry {
    strips: [Slot; Strip::ALL.len()],
    badges: [Slot; Layout::COUNT],
    pub(super) popup_revision: u64,
}

fn measure(target: Slot, clip: bool) -> impl IntoElement {
    canvas(
        move |bounds, w, _| {
            let bounds = if clip {
                bounds.intersect(&w.content_mask().bounds)
            } else {
                bounds
            };
            target.set((!bounds.is_empty()).then_some(bounds));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

impl Geometry {
    pub(in crate::ui) fn clear(&self) {
        for slot in self.badges.iter().chain(&self.strips) {
            slot.set(None);
        }
    }

    fn visible(&self, p: Placement) -> Option<Rect> {
        let strip = self.strips[Strip(p.lane, p.end).index()].get()?;
        let rect = self.badges[p.widget as usize].get()?.intersect(&strip);
        (!rect.is_empty()).then_some(rect)
    }

    fn start(&self, at: Point<Pixels>, layout: &Layout) -> Option<Drag> {
        let source = layout
            .0
            .iter()
            .find(|&&p| self.visible(p).is_some_and(|b| b.contains(&at)))?;
        let shown = |id: Widget| self.badges[id as usize].get().is_some();
        let preview = Preview::start(layout, source.widget, shown)?;
        let width = self.badges[source.widget as usize].get()?.size.width;
        Some(Drag { preview, width, at })
    }

    fn follow(&self, drag: &mut Drag, at: Point<Pixels>, layout: &Layout) {
        if drag.at == at {
            return;
        }
        drag.at = at;
        let strip = Strip::nearest(|strip| {
            let b = self.strips[strip.index()].get()?;
            let x = (at.x - b.right()).max(b.left() - at.x).max(px(0.));
            let y = (at.y - b.bottom()).max(b.top() - at.y).max(px(0.));
            Some((x.into(), y.into()))
        });
        // Use the full centres for ordering, even across a clipped edge.
        drag.preview.hover(layout, strip, at.x.into(), |id| {
            self.badges[id as usize].get().map(|b| b.center().x.into())
        });
    }
}

pub(in crate::ui) struct Drag {
    preview: Preview,
    width: Pixels,
    at: Point<Pixels>,
}

impl Chat {
    pub(in crate::ui) fn advance_widgets(&mut self, w: &Window, cx: &App) {
        if let Some(drag) = &mut self.dragging
            && drag.preview.advance(Instant::now(), motion::moves(cx))
        {
            w.request_animation_frame();
        }
    }

    fn widget_gap(
        &self,
        drag: &Drag,
        gap: Gap,
        turn: Option<&wire::TurnInfo>,
    ) -> Option<AnyElement> {
        let (share, open) = drag.preview.gap(gap);
        if share <= 0. {
            return None;
        }
        let face = open.then(|| {
            self.widget_slot(gap.strip)
                .child(self.badge_surface(drag.preview.widget, gap.strip, turn, false))
                .opacity(metrics::SOURCE_OPACITY)
        });
        Some(
            paint::gap(drag.width, share)
                .h(px(self.bar_metrics().badge))
                .children(face)
                .into_any_element(),
        )
    }

    pub(in crate::ui) fn badge_strip(
        &self,
        lane: Lane,
        end: bool,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let strip = Strip(lane, end);
        let drag = self.dragging.as_deref();
        let mut items = Vec::new();
        let mut empty = true;
        for p in self.look.widgets.0 {
            if !strip.contains(&p) || !self.visible(&p, turn) {
                continue;
            }
            if let Some(drag) = drag {
                if p.widget == drag.preview.widget {
                    continue;
                }
                items.extend(self.widget_gap(
                    drag,
                    Gap {
                        strip,
                        before: Some(p.widget),
                    },
                    turn,
                ));
            }
            empty = false;
            items.push(self.badge_item(p, strip, turn, cx).into_any_element());
        }
        if let Some(drag) = drag {
            items.extend(self.widget_gap(
                drag,
                Gap {
                    strip,
                    before: None,
                },
                turn,
            ));
        } else if empty {
            return None;
        }
        let slot = px(self.bar_metrics().badge_slot_height);
        let height = if lane == Lane::Header {
            slot.max(px(34.))
        } else {
            slot
        };
        let viewport = row()
            .id(("badge-strip", strip.index()))
            .min_w_0()
            .max_w_full()
            .h(height)
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .children(items);
        Some(
            row()
                .relative()
                .min_w_0()
                .max_w_full()
                .h(height)
                .when(lane == Lane::Header, |d| d.max_w(px(148.)))
                .when_some(drag, |d, drag| {
                    d.when(empty, |d| d.min_w(slot)).child(paint::drop_zone(
                        false,
                        drag.preview.hovered(strip),
                        rgb(theme().marked).into(),
                        rgb(theme().marked).into(),
                        self.control_radius(),
                    ))
                })
                .child(measure(self.geometry.strips[strip.index()].clone(), true))
                .child(viewport),
        )
    }

    fn badge_item(
        &self,
        p: Placement,
        strip: Strip,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = p.widget;
        let visit = self.visit;
        let active = match self.panel {
            Some(Panel::Models | Panel::ModelList) => id == Widget::Model,
            Some(Panel::Metrics) => self.popup_widget == id,
            _ => false,
        };
        let face = self
            .badge_surface(id, strip, turn, false)
            .id("widget-face")
            .when(active, |d| d.bg(choice_fill()))
            .when(!active, |d| {
                d.group_active("widget", |d| d.bg(rgb(theme().hover)))
            });
        // Read the painted face, not the larger touch slot. In Large rows
        // 8px of vertical hit slop used to double the 8px menu separation.
        let face_bounds = Rc::new(Cell::new(None));
        let measured = face_bounds.clone();
        let popup = active.then(|| self.popup_anchor.clone());
        self.widget_slot(strip)
            .relative()
            .on_children_prepainted(move |bounds, w, _| {
                measured.set(bounds.last().copied());
                if let Some(popup) = &popup && let Some(face) = measured.get() {
                    popup.measure(Some(strip.0), face, w);
                }
            })
            .id(("badge", id as usize))
            .group("widget")
            .role(Role::Button)
            .aria_label(id.title())
            .aria_expanded(active)
            .on_mouse_down(MouseButton::Left, preserve_editor)
            .h_full()
            .child(measure(self.geometry.badges[id as usize].clone(), false))
            .child(face)
            .on_click(cx.listener(move |chat, _, w, cx| {
                if chat.visit != visit || chat.look.widgets.entry(id) != p
                    || !chat.visible(&p, chat.badge_turn())
                {
                    return;
                }
                if let Some(slot) = chat.geometry.visible(p)
                    && let Some(anchor) = face_bounds.get().map(|b| b.intersect(&slot))
                    && !anchor.is_empty()
                {
                    chat.open_widget(id, anchor, Some(p.lane), w, cx);
                }
            }))
    }

    pub(in crate::ui) fn widget_gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let entity = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, win, _| {
                win.on_mouse_event(move |event: &LongPressEvent, phase, w, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let claimed = entity.update(cx, |chat, cx| {
                        if event.phase == TouchPhase::Started {
                            if chat.panel.is_some() || chat.selected.is_some() || chat.child.is_some() {
                                return false;
                            }
                            let Some(drag) = chat
                                .geometry
                                .start(event.start_position, &chat.look.widgets)
                            else {
                                return false;
                            };
                            w.capture_long_press(&cx.entity());
                            chat.dragging = Some(Box::new(drag));
                        }
                        let Some(mut drag) = chat.dragging.take() else {
                            return false;
                        };
                        if event.phase != TouchPhase::Cancelled {
                            chat.geometry
                                .follow(&mut drag, event.position, &chat.look.widgets);
                            if event.phase == TouchPhase::Ended {
                                // Persist the preview, not a rank recomputed after the gap moved.
                                let turn = chat.badge_turn();
                                let mut layout = chat.look.widgets;
                                if drag.preview.commit(&mut layout, |id| {
                                    chat.visible(&chat.look.widgets.entry(id), turn)
                                }) {
                                    chat.look.widgets = layout;
                                    chat.persist();
                                }
                            } else {
                                chat.dragging = Some(drag);
                            }
                        }
                        cx.notify();
                        true
                    });
                    if claimed {
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(in crate::ui) fn widget_overlay(
        &self,
        drag: &Drag,
        w: &Window,
        turn: Option<&wire::TurnInfo>,
    ) -> Div {
        let id = drag.preview.widget;
        let source = self.look.widgets.entry(id);
        let size = w.viewport_size();
        let safe = safe_area(w);
        let width = drag.width.min(size.width - safe.left - safe.right);
        let left = (drag.at.x - width * 0.5)
            .min(size.width - safe.right - width)
            .max(safe.left);
        let height = px(self.bar_metrics().badge);
        let top = if drag.at.y < safe.top + height + px(24.) {
            drag.at.y + px(24.)
        } else {
            drag.at.y - height - px(24.)
        };
        paint::lifted(
            self.badge_surface(id, Strip(source.lane, source.end), turn, false),
            rgb(theme().popover).into(),
            rgb(theme().ink).into(),
            self.control_radius(),
        )
        .absolute()
        .left(left)
        .top(top)
        .max_w(width)
    }
}
