//! Interpolate a single splice in drawer order. Catalog indices aren't stable
//! across refreshes, so retain the outgoing tree only for this transition.
use super::{SessionDrawer, SessionLayout};
use crate::primitives::{
    geometry::RowReveal,
    motion::{Presence, destination},
};
use std::{rc::Rc, time::Instant};

pub(super) struct Transition {
    start: usize,
    count: usize,
    pin: Option<usize>,
    from: Rc<SessionLayout>,
    to: Rc<SessionLayout>,
    presence: Presence,
}

pub(crate) struct DrawerFrame {
    run: RowReveal,
    pin: Option<usize>,
    outgoing: Option<Rc<SessionLayout>>,
    pub slots: usize,
}

impl SessionDrawer {
    /// Folder and Archive precede their rows. More follows its rows, so on
    /// collapse it returns to the position of the first hidden session.
    pub fn animate_change(
        &mut self,
        old: &Rc<SessionLayout>,
        trigger: usize,
        more: bool,
        now: Instant,
    ) {
        let Some(new) = self.layout.as_ref() else {
            return;
        };
        let opening = new.len > old.len;
        let count = old.len.abs_diff(new.len);
        let mut start = if more {
            trigger.saturating_sub(if opening { 0 } else { count })
        } else {
            trigger + 1
        };
        // A compact preview may already include the active chat from the
        // tail. Give it one permanent slot; do not animate or duplicate it.
        let mut pin = None;
        if more && start > 0 {
            let compact = if opening { old } else { new };
            let row = compact.drawer_row(start, false);
            let pos = compact.sections.partition_point(|s| s.row < row);
            if let Some((_, rank)) = pos.checked_sub(1).and_then(|i| compact.sections[i].extra) {
                start -= 1;
                pin = Some(start + rank);
            }
        }
        if count == 0 || start > new.len.min(old.len) {
            self.transition = None;
            return;
        }
        if let Some(t) = self.transition.as_mut()
            && Rc::ptr_eq(&t.to, old)
            && t.start == start
            && t.count == count
            && t.presence.is_open() != opening
        {
            t.presence.target(opening, now);
            t.from = old.clone();
            t.to = new.clone();
        } else {
            self.transition = Some(Transition {
                start,
                count,
                pin,
                from: old.clone(),
                to: new.clone(),
                presence: Presence::transition(opening, now),
            });
        }
    }

    pub fn frame(&mut self, now: Instant, play: bool, limit: usize) -> Option<DrawerFrame> {
        let t = self.transition.as_ref()?;
        let open = t.presence.is_open();
        let p = t.presence.sample(now);
        if !play || !self.current(&t.to) || p == destination(open) {
            self.transition = None;
            return None;
        }
        // Like Desktop, cap travel (not catalog size) at one viewport plus
        // overdraw. A 10,000-chat project must not draw 10,000 hidden rows.
        let edge = p * t.count.min(limit) as f32;
        Some(DrawerFrame {
            slots: t.from.len.min(t.to.len) + edge.ceil() as usize,
            pin: t.pin,
            outgoing: (!open).then(|| t.from.clone()),
            run: RowReveal {
                rows: t.start..t.start + t.count,
                edge,
            },
        })
    }
}

impl DrawerFrame {
    pub fn height(&self) -> f32 {
        self.slots as f32 - (self.run.edge.ceil() - self.run.edge)
    }

    /// Index in the target (or outgoing) layout, visible fraction and optional
    /// paint-only source. Never resolve an outgoing tap against the new tree.
    pub fn row(&self, slot: usize) -> (usize, f32, Option<&Rc<SessionLayout>>) {
        let first = self.run.rows.start;
        let visible = self.run.edge.ceil() as usize;
        if let Some(pin) = self.pin
            && slot == pin.min(first + visible)
        {
            let active = if self.outgoing.is_some() { first } else { pin };
            return (active, 1., None);
        }
        let rank = slot - usize::from(self.pin.is_some_and(|pin| pin < slot));
        if slot < first {
            (slot, 1., None)
        } else if rank < first + visible {
            (slot, self.run.visible_part(rank), self.outgoing.as_ref())
        } else {
            let skip = if self.outgoing.is_none() {
                self.run.rows.len()
            } else {
                0
            };
            (slot - visible + skip, 1., None)
        }
    }

    pub fn top(&self, slot: usize) -> f32 {
        let edge = self.run.rows.start + self.run.edge.ceil() as usize;
        let past = slot >= edge + usize::from(self.pin.is_some_and(|pin| pin < edge));
        slot as f32
            - if past {
                self.run.edge.ceil() - self.run.edge
            } else {
                0.
            }
    }
}
