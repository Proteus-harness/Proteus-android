//! Placement is a preview until release. Key gaps by the following widget,
//! never by the index of a row that might wrap or scroll during the gesture.
use super::{Lane, Layout, Placement, Widget};
use crate::control_metrics::{DROP_REACH, WidgetBar};
use crate::primitives::motion::{BASE, SlideState};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Strip(pub Lane, pub bool);

impl Strip {
    pub const ALL: [Self; 6] = [
        Self(Lane::Header, false),
        Self(Lane::Header, true),
        Self(Lane::Dock, false),
        Self(Lane::Dock, true),
        Self(Lane::Controls, false),
        Self(Lane::Controls, true),
    ];

    pub fn index(self) -> usize {
        self.0 as usize * 2 + self.1 as usize
    }

    pub fn bar(self) -> WidgetBar {
        if self.0 == Lane::Header {
            WidgetBar::Header
        } else {
            WidgetBar::Composer
        }
    }

    pub fn contains(self, p: &Placement) -> bool {
        (p.lane, p.end) == (self.0, self.1)
    }

    /// Distance outside each measured strip, zero inside. Wrapped groups
    /// compete by proximity, not by an arbitrary split of the entire bar.
    pub fn nearest(distance: impl Fn(Self) -> Option<(f32, f32)>) -> Option<Self> {
        Self::ALL
            .into_iter()
            .filter_map(|strip| {
                let (x, y) = distance(strip)?;
                (x <= DROP_REACH.0 && y <= DROP_REACH.1).then_some((strip, x * x + y * y))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(strip, _)| strip)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gap {
    pub strip: Strip,
    pub before: Option<Widget>,
}

impl Gap {
    fn index(self) -> usize {
        self.before
            .map_or(Layout::COUNT + self.strip.index(), |id| id as usize)
    }
}

const GAPS: usize = Layout::COUNT + Strip::ALL.len();

pub(crate) struct Preview {
    pub widget: Widget,
    home: Gap,
    target: Option<Gap>,
    motion: [SlideState; GAPS],
    shares: [f32; GAPS],
}

impl Preview {
    pub fn start(layout: &Layout, widget: Widget, shown: impl Fn(Widget) -> bool) -> Option<Self> {
        let source = layout.entry(widget);
        if source.pinned || !source.visible || !shown(widget) {
            return None;
        }
        let strip = Strip(source.lane, source.end);
        let before = layout
            .0
            .iter()
            .skip_while(|p| p.widget != widget)
            .skip(1)
            .find(|p| strip.contains(p) && p.visible && shown(p.widget))
            .map(|p| p.widget);
        let home = Gap { strip, before };
        let mut shares = [0.; GAPS];
        shares[home.index()] = 1.;
        Some(Self {
            widget,
            home,
            target: Some(home),
            motion: shares.map(SlideState::new),
            shares,
        })
    }

    pub fn hover(
        &mut self,
        layout: &Layout,
        strip: Option<Strip>,
        x: f32,
        center: impl Fn(Widget) -> Option<f32>,
    ) {
        self.target = strip.map(|strip| Gap {
            strip,
            before: layout
                .0
                .iter()
                .find(|p| {
                    strip.contains(p)
                        && p.widget != self.widget
                        && p.visible
                        && center(p.widget).is_some_and(|mid| x <= mid)
                })
                .map(|p| p.widget),
        });
    }

    pub fn hovered(&self, strip: Strip) -> bool {
        self.target.is_some_and(|g| g.strip == strip)
    }

    pub fn advance(&mut self, now: Instant, animate: bool) -> bool {
        let open = self.target.unwrap_or(self.home).index();
        let mut moving = false;
        for (i, state) in self.motion.iter_mut().enumerate() {
            let (share, running) =
                state.sample(if i == open { 1. } else { 0. }, BASE, now, animate);
            self.shares[i] = share;
            moving |= running;
        }
        moving
    }

    pub fn gap(&self, gap: Gap) -> (f32, bool) {
        (
            self.shares[gap.index()],
            self.target.unwrap_or(self.home) == gap,
        )
    }

    pub fn commit(&self, layout: &mut Layout, shown: impl Fn(Widget) -> bool) -> bool {
        let Some(target) = self.target else {
            return false;
        };
        let source = layout.entry(self.widget);
        if target == self.home
            || source.pinned
            || !source.visible
            || !shown(self.widget)
            || !self.home.strip.contains(&source)
            || target.before.is_some_and(|id| {
                let p = layout.entry(id);
                !p.visible || !shown(id) || !target.strip.contains(&p)
            })
        {
            return false;
        }
        layout.place(self.widget, target.strip.0, target.strip.1, target.before);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Lane::*, Widget::*, *};

    #[test]
    fn actual_strip_bounds_win_even_on_wrapped_or_asymmetric_rows() {
        let nearest = |x, y| {
            Strip::nearest(|s| match s {
                Strip(Dock, false) => Some((x, y)),
                Strip(Dock, true) => Some((0., 15. - y)),
                _ => None,
            })
        };
        assert_eq!(nearest(0., 6.), Some(Strip(Dock, false)));
        assert_eq!(nearest(0., 8.), Some(Strip(Dock, true)));
        assert_eq!(nearest(15., 6.), Some(Strip(Dock, true)));
        assert_eq!(nearest(21., 0.), None);
        assert_eq!(Strip::nearest(|_| Some((0., 15.))), None);
        for (i, strip) in Strip::ALL.iter().enumerate() {
            assert_eq!(strip.index(), i);
        }
    }

    #[test]
    fn reverses_order_around_the_sibling_midpoint_and_reaches_both_empty_sides() {
        let mut layout = Layout::default();
        let strip = Strip(Dock, false);
        // Previously saved layouts can still have quota on the opposite side.
        layout.entry_mut(Quota).end = true;
        let mut drag = Preview::start(&layout, Usage, |_| true).unwrap();
        let before = Gap {
            strip,
            before: Some(Model),
        };
        drag.hover(&layout, Some(strip), 31., |_| Some(30.));
        assert!(!drag.commit(&mut layout, |_| true));
        drag.hover(&layout, Some(strip), 30., |_| Some(30.));
        assert!(drag.gap(before).1);
        assert!(drag.commit(&mut layout, |_| true));
        assert_eq!(layout.0[0].widget, Usage);
        for target in [
            Strip(Header, true),
            Strip(Controls, false),
            Strip(Controls, true),
        ] {
            let mut drag = Preview::start(&layout, Usage, |_| true).unwrap();
            drag.hover(&layout, Some(target), 50., |_| None);
            assert!(drag.commit(&mut layout, |_| true));
            let p = layout.entry(Usage);
            assert!(target.contains(&p) && !p.location().is_empty() && layout.valid());
        }
    }

    #[test]
    fn preview_returns_home_and_cannot_commit_outside_or_move_across_hidden_neighbours() {
        let mut layout = Layout::default();
        let before = layout;
        let visible = |id| !matches!(id, Usage | Quota);
        let mut drag = Preview::start(&layout, Model, visible).unwrap();
        let now = Instant::now();
        let target = Gap {
            strip: Strip(Header, true),
            before: None,
        };
        drag.hover(&layout, Some(target.strip), 100., |_| None);
        assert!(drag.advance(now, true));
        assert!(drag.advance(now + BASE / 2, true));
        assert_eq!(drag.gap(target), (0.5, true));
        drag.hover(&layout, None, 100., |_| None);
        drag.advance(now + BASE / 2, true);
        assert_eq!(drag.gap(target), (0.5, false));
        assert!(!drag.advance(now + BASE, true));
        assert_eq!(drag.gap(drag.home), (1., true));
        assert!(!drag.commit(&mut layout, visible));
        drag.hover(&layout, Some(Strip(Dock, false)), 40., |_| None);
        assert!(!drag.commit(&mut layout, visible));
        assert_eq!(layout, before);
    }

    #[test]
    fn release_uses_preview_identity_and_rejects_missing_or_pinned_items() {
        let mut layout = Layout::default();
        let mut drag = Preview::start(&layout, Quota, |_| true).unwrap();
        let strip = Strip(Dock, false);
        drag.hover(&layout, Some(strip), 60., |w| match w {
            Model => Some(30.),
            Usage => Some(80.),
            _ => None,
        });
        assert!(!drag.advance(Instant::now(), false));
        assert_eq!(
            drag.gap(Gap {
                strip,
                before: Some(Usage)
            }),
            (1., true)
        );
        assert!(drag.hovered(strip));
        assert!(!drag.commit(&mut layout, |w| w != Usage));
        layout.entry_mut(Quota).pinned = true;
        assert!(!drag.commit(&mut layout, |_| true));
        assert!(Preview::start(&layout, Quota, |_| true).is_none());
        layout.entry_mut(Quota).pinned = false;
        assert!(drag.commit(&mut layout, |_| true));
        assert_eq!(
            layout.0.map(|p| p.widget),
            [Model, Quota, Usage, Speed, Context]
        );
        assert_eq!(strip.bar(), WidgetBar::Composer);
    }
}
