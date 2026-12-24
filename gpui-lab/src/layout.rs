//! The phone has three horizontal widget hosts and no vertical rail. Position,
//! visibility and pinning are independent: a missing metric never edits layout.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Model,
    Usage,
    Speed,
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
pub struct Layout(pub [Placement; 3]);
impl Default for Layout {
    fn default() -> Self {
        Self(
            [Widget::Model, Widget::Usage, Widget::Speed].map(|widget| Placement {
                widget,
                lane: Lane::Dock,
                end: widget == Widget::Speed,
                visible: true,
                pinned: false,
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
    pub fn place(&mut self, widget: Widget, lane: Lane, end: bool, before: Option<Widget>) {
        let from = self.0.iter().position(|p| p.widget == widget).unwrap();
        if self.0[from].pinned || before == Some(widget) {
            return;
        }
        let in_destination = |p: &Placement| p.lane == lane && p.end == end;
        let before = before.filter(|&next| {
            self.0.iter().any(|p| p.widget == next && in_destination(p))
        });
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
    fn releasing_at_the_same_lane_position_keeps_the_serialized_layout() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, None);
        assert_eq!(layout, Layout::default());

        layout.place(Model, Dock, false, Some(Usage));
        assert_eq!(layout, Layout::default());
        layout.place(Usage, Dock, false, Some(Model));
        assert_eq!(layout.0.map(|p| p.widget), [Usage, Model, Speed]);
    }

    #[test]
    fn reorders_across_hosts_without_losing_hidden_or_pinned_widgets() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, Some(Model));
        assert_eq!(layout.0.map(|p| p.widget), [Usage, Model, Speed]);
        layout.0[0].visible = false;
        layout.place(Model, Controls, true, None);
        layout.place(Speed, Controls, true, Some(Model));
        assert_eq!(layout.0.map(|p| p.widget), [Usage, Speed, Model]);
        assert!(!layout.entry(Usage).visible);
        layout.0[1].pinned = true;
        layout.place(Speed, Header, false, None);
        assert_eq!(layout.entry(Speed).lane, Controls);
        assert!(layout.valid());
    }
}
