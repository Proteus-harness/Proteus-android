//! A slot owns its own conversation state; desktop-issued chat and project
//! addresses are not globally unique. Never send a draft using a slot number.
use super::*;
use crate::remote::{
    Ticket,
    peers::{EndpointId, Hosts},
};
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub(super) struct Peers {
    pub hosts: Hosts,
    // At most one other host. No message history or credentials here.
    parked: Option<(EndpointId, Parked)>,
    pub writing: bool,
    pub menu: bool,
    pub layer: Layer<()>,
}
#[derive(Default)]
struct Parked {
    active: Option<String>,
    drafts: HashMap<String, Saved>,
    collapsed: HashSet<uuid::Uuid>,
    places: VecDeque<(String, transcript::SavedAnchor)>,
}

pub(super) enum Change {
    Resume,
    Switch(EndpointId),
    Pair(Ticket),
    Forget,
}

impl Chat {
    pub(super) fn save_editor(&mut self) {
        if let Some(old) = self.active.take()
            && (self.unconfirmed
                || !self.editor.text.is_empty()
                || !self.attachment.0.is_empty()
                || self.submissions.has_retained())
        {
            self.editor.marked = None;
            self.saved.insert(
                old,
                (
                    std::mem::take(&mut self.editor),
                    std::mem::take(&mut self.attachment),
                    self.unconfirmed,
                    std::mem::take(&mut self.submissions),
                ),
            );
        }
    }

    pub(super) fn adopt_hosts(&mut self, hosts: Hosts, w: &mut Window, cx: &mut Context<Self>) {
        let old = self.peers.hosts.active();
        self.peers.hosts = hosts;
        self.paired = hosts.active().is_some();
        if old == hosts.active() {
            return;
        }
        self.dismiss(w, cx);
        self.peers.layer = Layer::default();
        let active = self.active.clone();
        self.save_editor();
        let parked = self
            .peers
            .parked
            .take()
            .filter(|(k, _)| Some(*k) == hosts.active())
            .map(|(_, data)| data)
            .unwrap_or_default();
        if let Some(peer) = old.filter(|peer| hosts.ids.contains(&Some(*peer))) {
            self.peers.parked = Some((
                peer,
                Parked {
                    active,
                    drafts: std::mem::take(&mut self.saved),
                    places: std::mem::take(&mut self.bookmarks),
                    collapsed: std::mem::take(&mut self.session_collapsed),
                },
            ));
        }
        self.sessions = vec![];
        self.sessions_scroll.set_offset(Point::default());
        self.session_groups.take();
        self.session_summary_hint.clear();
        *self.session_search.get_mut() = Default::default();
        self.folders_supported = false;
        self.watch_summaries = false;
        self.receipts.reset();
        self.feedback = None;
        self.copied = None;
        self.reset_transcript();
        self.request_draft = Draft::default();
        self.question = 0;
        self.saved = parked.drafts;
        self.bookmarks = parked.places;
        self.session_collapsed = parked.collapsed;
        self.active = parked.active;
        (
            self.editor,
            self.attachment,
            self.unconfirmed,
            self.submissions,
        ) = self
            .active
            .as_ref()
            .and_then(|id| self.saved.remove(id))
            .unwrap_or_default();
    }
}

impl Chat {
    pub(super) fn pc_selector(&self, cx: &Context<Self>) -> Div {
        let hosts = self.peers.hosts;
        let current = if self.demo {
            "Пример".to_string()
        } else {
            hosts.label(hosts.current)
        };
        let visit = self.visit;
        let trigger = self
            .selector_trigger(
                "pc-selector",
                current.into(),
                "Компьютер",
                self.peers.menu,
                Default::default(),
                cx,
            )
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.visit != visit || chat.panel != Some(Panel::Sessions) || chat.peers.writing
                {
                    return;
                }
                if chat.pending || chat.picking {
                    chat.show_action("Дождитесь завершения действия", cx);
                    return;
                }
                chat.peers.menu = !chat.peers.menu;
                cx.notify();
            }));
        row().flex_1().min_w_0().child(trigger)
    }

    pub(super) fn pc_options(
        &self,
        frame: Frame<()>,
        top: Pixels,
        left: Pixels,
        available: Pixels,
        room: Pixels,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        use crate::control_metrics as m;
        let visit = self.visit;
        let hosts = self.peers.hosts;
        let choices = hosts
            .ids
            .into_iter()
            .enumerate()
            .filter(|(i, id)| id.is_some() || (self.demo && *i == 0))
            .map(|(i, id)| {
                (
                    i,
                    id,
                    if self.demo {
                        "Пример чата".to_owned()
                    } else {
                        hosts.label(i)
                    },
                )
            });
        let add = hosts
            .can_add()
            .then(|| (2, None, "Подключить ПК".to_string()));
        let options: Vec<_> = choices.chain(add).collect();
        let pad = w.pixel_snap(px(m::MENU_PAD + self.radii().menu_inset()));
        let content = options
            .iter()
            .map(|(_, _, label)| shared::menu_option_width(label.clone().into(), w))
            .max()
            .unwrap_or_default();
        let width = w.pixel_snap(content)
            + (pad + w.pixel_snap(px(m::OPTION_PAD_X)) + w.pixel_snap(px(1.))) * 2.;
        let items = col()
            .id("computers")
            .role(Role::Menu)
            .aria_label("Компьютер")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(m::OPTION_GAP))
            .children(options.into_iter().map(|(i, id, label)| {
                let selected = hosts.current == i;
                let content = shared::menu_option(
                    div().min_w_0().child(label.clone()),
                    selected.then(|| icon("check", m::CHECK, theme().ink)),
                    self.control_radius(),
                    rgb(theme().selected).into(),
                );
                row()
                    .id(("pc", i))
                    .role(if i == 2 {
                        Role::MenuItem
                    } else {
                        Role::MenuItemRadio
                    })
                    .aria_label(label)
                    .aria_selected(selected)
                    .px(px(m::OPTION_PAD_X))
                    .min_h(px(self.look.rows().option))
                    .rounded(self.control_radius())
                    .flex_none()
                    .active(|s| s.bg(rgb(theme().hover)))
                    .child(content)
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        cx.stop_propagation();
                        if chat.visit != visit
                            || chat.panel != Some(Panel::Sessions)
                            || !chat.peers.menu
                        {
                            return;
                        }
                        chat.peers.menu = false;
                        if !selected {
                            if let Some(peer) = id {
                                chat.change_host(Change::Switch(peer), w, cx);
                            } else if chat.demo {
                                chat.dismiss(w, cx);
                                chat.back(w, cx);
                            } else {
                                chat.open(Panel::Pair, w, cx);
                            }
                        } else if !chat.demo && chat.link.is_none() {
                            chat.connect(None, w, cx);
                        }
                        cx.notify();
                    }))
            }));
        let panel = shared::popup(
            col(),
            shared::PopupKind::Selector,
            rgb(theme().popover).into(),
            rgb(theme().ink).into(),
            self.corners(),
        )
        .occlude()
        .text_sm()
        .line_height(px(20.))
        .w(available.min(width))
        .max_h(room)
        .p(pad)
        .child(items);
        div()
            .absolute()
            .inset_0()
            .when(!frame.closing, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .id("pc-overlay")
                        .occlude()
                        .on_click(cx.listener(|chat, _, _, cx| {
                            chat.peers.menu = false;
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .child(motion::popup(panel, frame)),
            )
    }
}
