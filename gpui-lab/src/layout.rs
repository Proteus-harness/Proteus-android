//! The phone has three horizontal widget hosts and no vertical rail. Position,
//! visibility and pinning are independent: a missing metric never edits layout.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Model,
    Usage,
    Speed,
    Context,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Header,
    Dock,
    Controls,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub widget: Widget,
    pub lane: Lane,
    pub end: bool,
    pub visible: bool,
    pub pinned: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout(pub [Placement; 4]);
impl Default for Layout {
    fn default() -> Self {
        Self(
            [Widget::Model, Widget::Usage, Widget::Speed, Widget::Context].map(|widget| {
                Placement {
                    widget,
                    lane: Lane::Dock,
                    end: matches!(widget, Widget::Speed | Widget::Context),
                    visible: true,
                    pinned: false,
                }
            }),
        )
    }
}
impl Layout {
    pub fn valid(&self) -> bool {
        Self::default()
            .0
            .iter()
            .all(|entry| self.0.iter().any(|p| entry.widget == p.widget))
    }
    pub fn entry(&self, widget: Widget) -> Placement {
        *self
            .0
            .iter()
            .find(|p| p.widget == widget)
            .expect("validated widget layout")
    }
    pub fn entry_mut(&mut self, widget: Widget) -> &mut Placement {
        self.0
            .iter_mut()
            .find(|p| p.widget == widget)
            .expect("validated widget layout")
    }

    /// Pinning blocks accidental drags, not an explicit placement choice in
    /// Settings. Selecting the current position must not reorder its siblings.
    pub fn set_position(&mut self, widget: Widget, lane: Lane, end: bool) {
        let p = self.entry_mut(widget);
        p.lane = lane;
        p.end = end;
    }

    pub fn place(&mut self, widget: Widget, lane: Lane, end: bool, before: Option<Widget>) {
        let from = self.0.iter().position(|p| p.widget == widget).unwrap();
        if self.0[from].pinned || before == Some(widget) {
            return;
        }
        let in_destination = |p: &Placement| p.lane == lane && p.end == end;
        let before =
            before.filter(|&next| self.0.iter().any(|p| p.widget == next && in_destination(p)));
        let following = self.0[from + 1..]
            .iter()
            .find(|p| in_destination(p))
            .map(|p| p.widget);
        if in_destination(&self.0[from]) && before == following {
            // Crossing entries for another lane is not a placement change.
            return;
        }
        self.0[from].lane = lane;
        self.0[from].end = end;
        // Use identities, not indices among currently visible widgets.
        self.0[from..].rotate_left(1);
        if let Some(index) = self
            .0
            .iter()
            .position(|p| Some(p.widget) == before && in_destination(p))
        {
            self.0[index..].rotate_right(1);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Lane::*, Widget::*, *};
    #[test]
    fn choosing_a_position_does_not_toggle_pin_visibility_or_order() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, Some(Model));
        layout.entry_mut(Usage).pinned = true;
        layout.entry_mut(Usage).visible = false;
        let before = layout;
        layout.set_position(Usage, Dock, false);
        assert_eq!(layout, before);
        layout.set_position(Usage, Header, true);
        layout.place(Usage, Controls, false, None);
        assert_eq!(
            layout.entry(Usage),
            Placement {
                lane: Header,
                end: true,
                ..before.entry(Usage)
            }
        );
        assert_eq!(layout.0.map(|p| p.widget), before.0.map(|p| p.widget));
    }

    #[test]
    fn releasing_at_the_same_lane_position_keeps_the_serialized_layout() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, None);
        assert_eq!(layout, Layout::default());

        layout.place(Model, Dock, false, Some(Usage));
        assert_eq!(layout, Layout::default());
        layout.place(Usage, Dock, false, Some(Model));
        assert_eq!(layout.0.map(|p| p.widget), [Usage, Model, Speed, Context]);
    }

    #[test]
    fn reorders_across_hosts_without_losing_hidden_or_pinned_widgets() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, Some(Model));
        assert_eq!(layout.0.map(|p| p.widget), [Usage, Model, Speed, Context]);
        layout.0[0].visible = false;
        layout.place(Model, Controls, true, None);
        layout.place(Speed, Controls, true, Some(Model));
        assert_eq!(layout.0.map(|p| p.widget), [Usage, Context, Speed, Model]);
        assert!(!layout.entry(Usage).visible);
        layout.entry_mut(Speed).pinned = true;
        layout.place(Speed, Header, false, None);
        assert_eq!(layout.entry(Speed).lane, Controls);
        assert!(layout.valid());
    }
}
