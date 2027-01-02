//! One active connection per device, one cancellable watch per selected chat. Ignore
//! replies from a previous visit even if the user reopens the same chat.
use super::*;
use crate::completion::Completion;
use super::peers::Change;
use crate::remote::peers::{LastChats, Store};
use crate::platform::{Pick, PICK_FILE, PICK_IMAGES};
use crate::session_catalog::{prepare_catalog, refresh_session_cards, start_chat};
use crate::remote::{Action, Failure, Frames, Identity, Link, Query, Reply, Ticket};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HistoryLoad {
    Auto,
    Tap,
}

pub(super) struct Watch(
    Arc<proteus_phone::Stream>,
    pub(super) crate::watch::Inbox,
    Arc<AtomicBool>,
);
impl Drop for Watch {
    fn drop(&mut self) {
        // A cancelled reader may still be decoding bytes from its last read.
        self.2.store(false, Ordering::Release);
        self.0.cancel()
    }
}
impl Drop for Chat {
    fn drop(&mut self) {
        if let Some(link) = &self.link {
            self.os.desktop_lost(self.visit);
            link.cancel()
        }
    }
}

impl Chat {
    pub(super) fn selected_title(&self) -> &str {
        self.thread.selected_title(self.active.as_deref(), self.ready, &self.sessions)
    }

    pub(super) fn replace_session_catalog(&mut self, chats: Vec<crate::wire::Chat>, folders: bool, summaries: bool) {
        self.watch_summaries = summaries;
        self.session_summary_hint.clear();
        // The catalog owns membership and placement. For the selected, ready
        // chat the watch already owns the live title and activity badges.
        let watch = (self.ready && self.active.as_deref() == Some(self.thread.tail.chat.as_str()))
            .then_some(&self.thread.tail);
        let (projects_changed, labels_changed) = if self.sessions.len() == chats.len() {
            refresh_session_cards(&mut self.sessions, chats, watch)
        } else {
            // Release the obsolete backing after shrink/growth instead of
            // keeping capacity for a potentially much larger old catalog.
            let mut cards = prepare_catalog(chats);
            if let Some(state) = watch {
                self.session_summary_hint.apply(&mut cards, state, None);
            }
            self.sessions = cards;
            (true, true)
        };
        // Groups own positions by project. Search owns only match bits for
        // the current labels at those positions, not IDs or activity flags.
        if projects_changed {
            self.session_groups.take();
        }
        if projects_changed || labels_changed {
            // Same-length replacements can swap IDs within one project.
            // Reconcile pins as well as folds, even when group runs survive.
            let saved = self.peers.hosts.drawer_key(self.demo)
                .filter(|_| !self.sessions.is_empty())
                .map(|key| self.os.sidebar_state(&key)).unwrap_or_default();
            self.session_search.get_mut().restore_folds(
                &saved, &self.sessions, &mut self.session_collapsed,
            );
            self.session_menu = None;
        } else {
            // A fresh catalog can change running badges without moving rows
            // or altering labels. It also supersedes any older watch memo.
            self.session_search.get_mut().invalidate_activity();
        }
        self.folders_supported = folders;
    }

    pub(super) fn pick(&mut self, kind: i32, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking || self.pending || self.connecting {
            return;
        }
        if matches!(kind, PICK_FILE | PICK_IMAGES) {
            if self.panel != Some(Panel::Attach) { return; }
            if self.attachment.0.len() >= crate::remote::MAX_ATTACHMENTS {
                self.show_action("До 4 вложений, суммарно до 5 МиБ", cx);
                return;
            }
        }
        self.dismiss(w, cx);
        let Ok(rx) = self.os.pick(kind) else {
            self.show_action("Не удалось открыть приложение Android", cx);
            return;
        };
        self.picking = true;
        let visit = self.visit;
        cx.spawn_in(w, async move |this, cx| {
            let item = rx.recv().await;
            let _ = this.update_in(cx, |chat, w, cx| {
                // A canceled picker from the previous visit can finish
                // after a new picker already owns the current visit.
                if visit != chat.visit {
                    return;
                }
                chat.picking = false;
                match item {
                    Ok(Pick::Code(s)) => chat.pair(s, w, cx),
                    Ok(Pick::Files(files)) => {
                        if let Err(error) = chat.attachment.append(files) {
                            chat.show_action(if error == Failure::TooLarge {
                                "До 4 непустых вложений, суммарно до 5 МиБ"
                            } else { "Недопустимое имя или формат вложения" }, cx);
                        }
                    }
                    Ok(Pick::Error(Failure::TooLarge)) => {
                        chat.show_action("До 4 непустых вложений, суммарно до 5 МиБ", cx)
                    }
                    Ok(Pick::Cancel) => {}
                    _ => {
                        chat.show_action(if kind == PICK_IMAGES {
                            "Не удалось добавить изображения. Выберите PNG, JPEG, GIF или WebP"
                        } else if kind == PICK_FILE {
                            "Не удалось прочитать файл"
                        } else {
                            "Не удалось прочитать QR-код. Можно вставить ссылку."
                        }, cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn pair(&mut self, s: Zeroizing<String>, w: &mut Window, cx: &mut Context<Self>) {
        match Ticket::parse(&s) {
            Ok(ticket) => self.connect(Some(ticket), w, cx),
            Err(e) => {
                self.show_action(e.label(), cx);
                cx.notify();
            }
        }
    }
    pub(super) fn connect(
        &mut self,
        ticket: Option<Ticket>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(t) = ticket {
            self.change_host(Change::Pair(t), w, cx);
        } else if self.link.is_none() && !self.connecting {
            self.change_host(Change::Resume, w, cx);
        }
    }

    pub(super) fn change_host(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        if self.peers.writing || self.pending || self.picking || self.demo { return; }
        let hosts = self.peers.hosts;
        if let Change::Pair(t) = &change {
            if !hosts.can_add() || hosts.ids.contains(&Some(t.identity.peer_id())) {
                self.show_action("Этот ПК уже добавлен или оба места заняты", cx);
                return;
            }
        }
        let restore = matches!(change, Change::Resume);
        let forget = matches!(change, Change::Forget);
        if !restore {
            self.remember_place();
            self.dismiss(w, cx);
            self.stop_link();
            self.stop_retry();
        }
        self.connecting = true;
        self.peers.writing = !restore;
        self.notice = None;
        let os = self.os.clone();
        let generation = self.visit;
        cx.spawn_in(w, async move |this, cx| {
            let result: crate::remote::Result<_> = cx.background_executor().spawn(async move {
                let mut store = match os.identity(None).and_then(|data| Store::decode(&data)) {
                    Ok(store) => store,
                    // Recovery from an unreadable pairing file is explicit, never an
                    // implicit side effect of retrying or adding a second peer.
                    Err(_) if forget && hosts.active().is_none() => {
                        os.identity(Some(&[]))?;
                        return Ok((Default::default(), None, None, None));
                    }
                    Err(e) => return Err(e),
                };
                if !restore && store.hosts() != hosts { return Err(Failure::Stale); }
                let mut connected = None;
                match change {
                    Change::Resume => (),
                    Change::Switch(peer) => store.select(peer)?,
                    Change::Forget => store.remove(hosts.active().ok_or(Failure::Stale)?)?,
                    Change::Pair(t) => {
                        let link = Arc::new(Link::connect(&t.identity, Some(&t.code), 0)?);
                        store.add(t.identity)?;
                        connected = Some(link);
                    }
                }
                if !restore && os.identity(Some(&store.encode())).is_err() {
                    if let Some(link) = connected {
                        let _ = link.query("", &Query::Do(Action::Forget));
                    }
                    return Err(Failure::Storage);
                }
                let roster = store.hosts();
                let last_chats = (restore && hosts.active().is_none())
                    .then(|| LastChats::load(roster, |peer| os.sidebar_state(peer)));
                Ok((roster, store.take(), connected, last_chats))
            }).await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if chat.visit != generation { return; }
                chat.peers.writing = false;
                match result {
                    Ok((roster, identity, link, last_chats)) => {
                        if let Some(last_chats) = last_chats {
                            chat.peers.last_chats = last_chats;
                        }
                        if forget {
                            if let Some(key) = hosts.drawer_key(false) {
                                chat.os.set_sidebar_state(&key, "");
                            }
                            chat.peers.last_chats.forget(hosts, |peer, id| chat.os.set_sidebar_state(peer, id));
                        }
                        chat.adopt_hosts(roster,w,cx);
                        if let Some(identity) = identity {
                            chat.dial(identity, link, restore, w, cx);
                        } else {
                            if forget { chat.os.set_background(false); }
                            chat.connecting = false;
                            chat.stop_retry();
                        }
                    }
                    Err(error) => {
                        chat.connecting = false;
                        if restore || error == Failure::Storage { chat.paired = true; }
                        chat.report_link_failure(error,w,cx);
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn dial(&mut self, identity: Identity, link: Option<Arc<Link>>, restoring: bool,
        w: &mut Window, cx: &mut Context<Self>) {
        let generation = self.visit;

        // A live visit already has a Desktop-issued address. Let the server
        // validate it in watch() instead of blocking on another full catalog.
        // Stale handles still take the ordinary watch_failed → List path.
        let rewatch = restoring && self.paired && self.active.as_ref().is_some_and(|id| {
            self.thread.tail.chat == *id && self.sessions.iter().any(|s| s.id.as_str() == id.as_str())
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let link = match link {
                        Some(link) => link,
                        None => Arc::new(Link::connect(&identity, None, 0)?),
                    };
                    let list = (!rewatch).then(|| link.query("", &Query::List));
                    Ok((link, list))
                })
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if chat.visit != generation {
                    return;
                }
                chat.connecting = false;
                match result {
                    Ok((link, list)) => {
                        chat.paired = true;
                        if let Some(list) = list {
                            match list {
                                Ok(Reply::Chats { chats, folders, summaries }) => chat.replace_session_catalog(chats, folders, summaries),
                                Ok(_) => unreachable!("checked list response"),
                                Err(e) => {
                                    chat.lost(e, w, cx);
                                    return;
                                }
                            }
                        }
                        if let Err(e) = chat.observe_disconnect(&link, w, cx) {
                            chat.lost(e, w, cx);
                            return;
                        }
                        chat.link = Some(link);
                        chat.stop_retry();
                        let target = chat.peers.last_chats.start(chat.peers.hosts, chat.active.as_deref());
                        if let Some(id) = start_chat(&chat.sessions, target) {
                            chat.select(id, w, cx);
                        } else {
                            chat.open(Panel::Sessions, w, cx);
                        }
                    }
                    Err(e) => {
                        chat.report_link_failure(e, w, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    // The catalog can stay open without a watch. Observe the actual QUIC
    // connection without polling or keeping the client alive after unpair.
    fn observe_disconnect(
        &mut self, link: &Arc<Link>, w: &mut Window, cx: &mut Context<Self>,
    ) -> std::result::Result<(), Failure> {
        self.providers = None;
        self.picker_supported = false;
        self.visit += 1;
        let owner = self.visit;
        let os = self.os.clone();
        let (closed, rx) = async_channel::bounded(1);
        os.desktop_connected(owner);
        if let Err(error) = link.on_disconnect(move || {
            os.desktop_lost(owner);
            let _ = closed.try_send(());
        }) {
            self.os.desktop_lost(owner);
            return Err(error);
        }
        let current = Arc::downgrade(link);
        cx.spawn_in(w, async move |this, cx| {
            if rx.recv().await.is_err() { return; }
            let _ = this.update_in(cx, |chat, w, cx| {
                // Never preempt a reader's final frame, receipt or Denied.
                if chat.watch.is_none() && !chat.pending && !chat.loading
                    && let Some(link) = current.upgrade()
                    && chat.link.as_ref().is_some_and(|l| Arc::ptr_eq(l, &link))
                {
                    chat.lost(Failure::Link, w, cx);
                }
            });
        }).detach();
        Ok(())
    }

    pub(super) fn may_retry(&self, window_active: bool) -> bool {
        self.may_retry_at(window_active, Instant::now())
    }

    fn may_retry_at(&self, window_active: bool, now: Instant) -> bool {
        window_active && self.paired && !self.connecting && self.link.is_none() && self.retry > 0
            && self.retry_deadline.is_some_and(|deadline| now >= deadline)
    }

    fn advance_retry_after(&mut self, now: Instant) -> Duration {
        self.retry = (self.retry + 1).min(5);
        let delay = Duration::from_secs(1u64 << self.retry);
        self.retry_deadline = Some(now + delay);
        delay
    }

    fn stop_retry(&mut self) {
        self.retry = 0;
        self.retry_deadline = None;
        self.reconnecting = None;
    }

    fn report_link_failure(&mut self, error: Failure, w: &mut Window, cx: &mut Context<Self>) {
        self.notice = Some(error.label());
        if error == Failure::Link && self.paired {
            self.schedule_retry(w, cx);
        } else {
            // A previous transport failure cannot schedule retries for a
            // terminal response. Manual reconnect remains available.
            self.stop_retry();
        }
    }

    fn schedule_retry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let visit = self.visit;
        let delay = self.advance_retry_after(Instant::now());
        self.reconnecting = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(delay)
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if chat.visit == visit && chat.may_retry(w.is_window_active()) {
                    chat.connect(None, w, cx);
                }
            });
        }));
    }
    pub(super) fn forget_local(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.change_host(Change::Forget, w, cx);
    }
    pub(super) fn prefetch_history(&self) {
        let Some(link) = &self.link else { return };
        if self.ready && self.child.is_none() && !self.pager.stale
            && let Some(cursor) = self.thread.prefetch_cursor()
            && self.pager.failed != Some(cursor)
        {
            link.prefetch(&self.thread.tail.chat, Some(cursor), self.thread.older);
        } else {
            // A foreground hit may already have credited the next pages.
            // Retire the whole speculative window, not the reader's Thread.
            link.stop_prefetch();
        }
    }

    fn stop_visit(&mut self) {
        self.receipts.reset();
        if let Some(link) = &self.link {
            link.stop_prefetch();
        }
        self.child = None;
        self.watch = None;
        self.providers = None;
        self.picker_supported = false;
        self.visit += 1;
        if self.submissions.interrupted(&mut self.editor, &mut self.attachment) {
            self.unconfirmed = true;
        }
        self.pending = false;
        self.ready = false;
        self.thinking = None;
        self.loading = false;
        self.pager = Pager::default();
        self.thread.deferred = None;
        self.thread.cancel_tool_detail();
        self.disclosures.sync_tool_details(&self.thread);
        self.watching = None;
        self.picking = false;
        self.retry_deadline = None;
        self.reconnecting = None;
        self.queued_catalog = None;
    }
    fn stop_link(&mut self) {
        let owner = self.visit;
        self.stop_visit();
        if let Some(link) = self.link.take() {
            self.os.desktop_lost(owner);
            link.cancel();
        }
    }

    fn watch_failed(&mut self, error: Failure, w: &mut Window, cx: &mut Context<Self>) {
        if error.keeps_link() {
            // A refused subscription or a restarted Core is not a failed
            // Desktop link. Retire this watch, not the device connection.
            self.stop_visit();
            self.os.desktop_watching(self.visit);
            self.open(Panel::Sessions, w, cx);
            self.query(Query::List, w, cx);
            self.notice = Some(error.label());
        } else {
            self.lost(error, w, cx);
        }
    }

    fn lost(&mut self, error: Failure, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_link();
        self.dismiss(w, cx);
        self.report_link_failure(error, w, cx);
    }
    pub(super) fn select(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        if self.pending || self.picking {
            return;
        }
        if self.active.as_ref() == Some(&id) && self.ready {
            self.dismiss(w, cx);
            return;
        }
        self.dismiss(w, cx);
        // A reconnect is a new watch, but not a new document. Leave the
        // old read-only transcript painted until we have an authenticated
        // replacement. The new watch UUID invalidates old paging handles.
        let resume = self.active.as_ref() == Some(&id) && self.thread.tail.chat == id;
        if !resume {
            self.remember_place();
        }
        self.copying = None;
        self.held_pan = None;
        let reopening = resume.then(|| self.thread.take_reopening_input()).flatten();
        self.save_editor();
        (self.editor, self.attachment, self.unconfirmed, self.submissions) =
            self.saved.remove(&id).unwrap_or_default();
        self.notice = None;
        self.active = Some(id.clone());
        self.ready = false;
        self.providers = None;
        self.picker_supported = false;
        self.visit += 1;
        self.os.desktop_watching(self.visit);
        if !resume {
            self.reset_transcript();
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.thread.cancel_tool_detail();
            self.disclosures.sync_tool_details(&self.thread);
            self.thread.tail.requests.clear();
            self.thread.tail.run_id = None;
        }
        if !self.thread.reopen_input(reopening) {
            self.request_draft = Draft::default();
            self.question = 0;
        } else {
            self.request_draft.marked = None;
        }
        self.watch = None;
        self.loading = false;
        self.pager = Pager::default();
        self.copied = None;
        let stream = match link.watch_stream() {
            Ok(stream) => stream,
            Err(e) => {
                self.watch_failed(e, w, cx);
                return;
            }
        };
        let (inbox, rx) = crate::watch::Inbox::new();
        let current_root = Arc::new(AtomicBool::new(!self.demo && self.document.is_none()));
        self.watch = Some(Watch(stream.clone(), inbox.clone(), current_root.clone()));
        let os = self.os.clone();
        let visit = self.visit;
        let summaries = self.watch_summaries;
        let progress = crate::platform::RunWatch::attach(&id, &link, &current_root);
        // Blocking Iroh calls are cancellable and never occupy the GPUI executor
        // for the lifetime of a watch. A bounded mailbox limits slow renders.
        std::thread::spawn(move || {
            let run = || -> std::result::Result<(), Failure> {
                Link::start_watch(&stream, &id, summaries)?;
                let mut frames = Frames::default();
                let mut completion = Completion::default();
                let mut chunk = vec![0; proteus_phone::READ_BUFFER_BYTES];
                loop {
                    let count = stream.read_into(&mut chunk).map_err(|_| Failure::Link)?;
                    frames.feed(&chunk[..count], &id, |state| {
                        // Frames validates the selected chat. Observe every edge
                        // before the paused window's single inbox slot coalesces it.
                        if current_root.load(Ordering::Acquire) {
                            progress.observe(&state, &os, visit);
                        }
                        let notify = completion.observe(&state, !crate::host::is_resumed());
                        inbox.publish(Ok(state))?;
                        if notify && current_root.load(Ordering::Acquire) {
                            os.notify_completion();
                        }
                        Ok(())
                    })?;
                }
            };
            let result = run();
            drop(progress);
            if let Err(e) = result {
                // GPUI can be suspended until the next activation. Retire the
                // notification now; Android ignores owners of cancelled watches.
                if e.keeps_link() {
                    os.desktop_progress(visit, Default::default());
                } else {
                    os.desktop_lost(visit);
                }
                let _ = inbox.publish(Err(e));
            }
        });
        self.watching = Some(cx.spawn_in(w, async move |this, cx| {
            while rx.recv().await.is_ok() {
                if !this
                    .update_in(cx, |chat, w, cx| {
                        if visit != chat.visit {
                            return false;
                        }
                        let Some(watch) = &chat.watch else { return false; };
                        if !w.is_window_active() {
                            // Activation re-signals this inbox. Keep draining the
                            // network without allocating/rendering virtual rows.
                            return true;
                        }
                        let (state, failure, retry_now) = watch.1.take();
                        if let Some(mut state) = state {
                            // A blank legacy frame must not erase its own catalog fallback.
                            if state.title.trim().is_empty() && chat.active.as_deref() == Some(state.chat.as_str()) {
                                state.title = chat.selected_title().to_owned();
                            }
                            let previous = chat.ready.then_some(&chat.thread.tail);
                            let summary = chat.session_summary_hint.apply(&mut chat.sessions, &state, previous);
                            if summary.title_changed {
                                chat.session_search.get_mut().invalidate();
                            } else if summary.running_changed {
                                chat.session_search.get_mut().invalidate_activity();
                            }
                            // Only the first authenticated snapshot of this visit commits
                            // the selection. A tap or a refused watch is not a visit.
                            if !chat.ready && chat.active.as_deref() == Some(state.chat.as_str()) {
                                chat.peers.last_chats.watched(chat.peers.hosts, &state.chat,
                                    |peer, id| chat.os.set_sidebar_state(peer, id));
                            }
                            let first = !chat.ready && !resume;
                            chat.replace(state, first, w, cx);
                            if first {
                                chat.returning = crate::session_catalog::take_bookmark(
                                    &mut chat.bookmarks, chat.active.as_deref(), &chat.thread.tail.chat,
                                );
                            }
                            chat.ready = true;
                            chat.retry = 0;
                            if failure.is_none() {
                                chat.continue_read(w, cx);
                                chat.prefetch_history();
                                chat.apply_deferred(w, cx);
                                chat.apply_tool_detail(w, cx);
                            }
                        }
                        if let Some(error) = failure {
                            if retry_now && chat.paired {
                                // Recover drafts exactly as on normal link loss;
                                // only reauthenticate, never replay the action.
                                chat.stop_link();
                                chat.dismiss(w, cx);
                                chat.connect(None, w, cx);
                            } else {
                                chat.watch_failed(error, w, cx);
                            }
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
        self.query(Query::Options, w, cx);
    }
    pub(super) fn browse_folder(
        &mut self,
        parent: Option<uuid::Uuid>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel != Some(Panel::New) || !self.folders_supported {
            return;
        }
        self.folder_revision = self.folder_revision.wrapping_add(1);
        self.folders = None;
        self.folder_parent = parent;
        self.queued_folder = true;
        self.apply_folder_navigation(w, cx);
        cx.notify();
    }

    pub(super) fn browse_rendered_folder(
        &mut self,
        revision: u64,
        parent: Option<uuid::Uuid>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if revision != self.folder_revision
            || !self.folders.as_ref().is_some_and(|page| match parent {
                Some(id) => page.folders.iter().any(|folder| folder.id == id),
                None => page.current.is_some(),
            })
        {
            return;
        }
        self.browse_folder(parent, w, cx);
    }

    pub(super) fn recover_folder_navigation(
        &mut self,
        revision: u64,
        parent: Option<uuid::Uuid>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel == Some(Panel::New)
            && revision == self.folder_revision
            && self.folders.is_none()
            && !self.queued_folder
            && !self.loading
            && !self.pending
        {
            self.browse_folder(parent, w, cx);
        }
    }

    fn apply_folder_navigation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Some(Panel::New)
            && !self.loading
            && !self.pending
            && self.queued_folder
        {
            self.queued_folder = false;
            self.query(Query::Folders(self.folder_parent), w, cx);
        }
    }

    pub(super) fn create_in_folder(
        &mut self,
        id: uuid::Uuid,
        revision: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel == Some(Panel::New)
            && self.folder_revision == revision
            && self
                .folders
                .as_ref()
                .and_then(|page| page.current.as_ref())
                .is_some_and(|folder| folder.id == id)
        {
            self.query(Query::Do(Action::New(Some(id))), w, cx);
        }
    }

    pub(super) fn apply_deferred(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ready
            && self.thread.idle()
            && !self.pending
            && !self.loading
            && let Some((id, value)) = self.thread.deferred.take()
        {
            self.query(Query::Do(Action::Set(id, value)), w, cx);
        }
        self.apply_catalog_refresh(w, cx, true);
    }

    pub(super) fn apply_catalog_refresh(
        &mut self, w: &mut Window, cx: &mut Context<Self>, preserve_notice: bool,
    ) {
        let Some(refresh) = self.queued_catalog else {
            return;
        };
        let request = match (refresh, self.panel) {
            (CatalogRefresh::Sessions, Some(Panel::Sessions)) => Query::List,
            (CatalogRefresh::Providers, Some(Panel::Appearance))
                if self.providers_open() && self.picker_supported && !self.demo && self.active.is_some() => Query::Providers,
            (CatalogRefresh::Models, Some(Panel::Models | Panel::ModelList))
                if !self.demo && self.active.is_some() => Query::Options,
            _ => {
                self.queued_catalog = None;
                return;
            }
        };
        if self.loading || self.pending || self.link.is_none() {
            return;
        }
        self.queued_catalog = None;
        let notice = self.notice;
        self.query(request, w, cx);
        if preserve_notice {
            // A queued read must not erase the preceding operation's error.
            self.notice = notice;
        }
    }
    fn note_manual_history_intent(&mut self) {
        self.thread.begin_reading();
        self.pager.scrolled();
        self.scroll_revision.set(self.scroll_revision.get().wrapping_add(1));
        self.list.pause_following_tail();
    }

    pub(super) fn load_earlier(
        &mut self,
        cursor: wire::HistoryCursor,
        origin: HistoryLoad,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.document.is_some() {
            if self.pager.stale {
                if origin == HistoryLoad::Tap {
                    self.read_document(None, w, cx);
                }
            } else if origin == HistoryLoad::Tap || self.show_jump || !self.list.is_following_tail() {
                // A short latest page must keep polling until the user goes
                // back in history, not silently enter reading mode on mount.
                self.read_document(Some(cursor), w, cx);
            }
            return;
        }
        if !self.ready
            || self.link.is_none()
            || self.thread.previous() != Some(cursor)
        {
            return;
        }
        if self.pager.loading.is_some() {
            if origin == HistoryLoad::Tap && self.pager.queue_manual_after_retired(cursor) {
                self.note_manual_history_intent();
                cx.notify();
            }
            return;
        }
        if self.pager.failed == Some(cursor) && self.pager.stale {
            // Replaying the same stale cursor can never work. Renew just this
            // watch on an explicit tap, preserving the editor and its upload.
            if origin == HistoryLoad::Tap
                && !self.pending
                && !self.picking
                && let Some(id) = self.active.clone()
            {
                self.ready = false;
                self.select(id, w, cx);
            }
        } else {
            if origin == HistoryLoad::Tap {
                self.returning = None;
                // An explicit reading action must beat an outstanding send's
                // default scroll, even before the history result arrives.
                self.note_manual_history_intent();
            }
            self.query(Query::History(cursor), w, cx);
            if origin == HistoryLoad::Tap {
                self.pager.note_manual_read(cursor);
            }
        }
    }
    pub(super) fn request_tool_detail(
        &mut self,
        watch: uuid::Uuid,
        row: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ready {
            self.thread.queue_tool_detail(watch, row);
            self.apply_tool_detail(w, cx);
        }
    }

    fn apply_tool_detail(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.disclosures.sync_tool_details(&self.thread);
        // Claim a read only when the shared unary slot can actually run it.
        if self.ready && self.link.is_some() && !self.pending && !self.loading
            && let Some((watch, row)) = self.thread.next_tool_detail()
        {
            self.query(Query::Detail(watch, row), w, cx);
        }
    }

    pub(super) fn submit_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        if self.pending || !self.ready || self.model_blocked() {
            return;
        }
        if !self.demo && self.document.is_none() && self.watch.is_some() {
            self.os.request_completion_permission();
        }
        // Check the exact same write conditions before taking the draft.
        let (text, attachment) = self.submissions.begin(&mut self.editor, &mut self.attachment);
        self.query_with_link(Query::Do(Action::Send(text, attachment.into_body())), link, w, cx);
    }

    pub(super) fn query(&mut self, q: Query, w: &mut Window, cx: &mut Context<Self>) {
        debug_assert!(!matches!(q, Query::Do(Action::Send(..))), "use submit_editor for a send");
        let Some(link) = self.link.clone() else {
            return;
        };
        self.query_with_link(q, link, w, cx);
    }

    fn query_with_link(&mut self, q: Query, link: Arc<Link>, w: &mut Window, cx: &mut Context<Self>) {
        let input_revision = if let Query::Do(Action::Answer(request, _)) = &q {
            let Some(revision) = self.thread.pending_input_revision(request) else {
                return;
            };
            Some(revision)
        } else {
            None
        };
        let write = matches!(q, Query::Do(_));
        // Foreground paging owns a single independent read slot. It must
        // never swallow a tap on the model picker or clear a send error.
        let history = if let Query::History(cursor) = &q {
            Some(*cursor)
        } else {
            None
        };
        if let Some(cursor) = history {
            if self.pager.loading.is_some() || !self.ready || self.thread.previous() != Some(cursor)
            {
                return;
            }
            self.pager.begin(cursor);
        } else if write {
            // Created must be able to select its new chat; a picker still
            // owns this visit until Android finishes importing or cancels.
            if self.pending
                || (self.picking && matches!(q, Query::Do(Action::New(_))))
                || (!self.ready && !matches!(q, Query::Do(Action::New(_) | Action::Forget)))
            {
                return;
            }
            if let Query::Do(Action::Queue(id, command)) = &q {
                use crate::wire::QueueOp;
                if self.picking || self.panel.is_some() || self.child.is_some()
                    || self.active.as_deref() != Some(self.thread.tail.chat.as_str()) { return; }
                // Revalidate the UUID in this visit. Prepending history may
                // have changed the row ordinal since the tap target was drawn.
                let Some(text) = self.thread.queue_command(*id, *command) else { return; };
                if matches!(command, QueueOp::Edit { .. }) {
                    self.submissions.begin_edit(text);
                }
            }
            self.pending = true;
            if matches!(q, Query::Do(Action::Send(..))) {
                w.notify_text_input_changed(&self.focus);
            }
        } else {
            if self.loading || self.pending {
                return;
            }
            self.loading = true;
        }
        let folder_revision = matches!(q, Query::Folders(..)).then_some(self.folder_revision);
        let id = self.active.clone().unwrap_or_default();
        let scroll_revision = self.scroll_revision.get();
        let visit = self.visit;
        if history.is_none() && !matches!(q, Query::Detail(..)) {
            self.notice = None;
        }
        let shell_expanded = match &q {
            Query::Detail(_, row) => self.thread.live_detail_owner(row)
                .filter(|m| matches!(m.tool_name.as_deref(), Some("exec_command" | "shell")))
                .map(|_| self.thread.open.contains(&format!("subject:{row}"))),
            _ => None,
        };
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let (q, result, prepared) = cx
                .background_executor()
                .spawn(async move {
                    let mut r = link.query(&id, &q);
                    let prepared = if let Ok(Reply::ToolDetail { detail, .. }) = &mut r {
                        Some(crate::session::DisplayToolDetail::prepare(
                            std::mem::take(detail), shell_expanded,
                        ))
                    } else {
                        None
                    };
                    (q, r, prepared)
                })
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if visit != chat.visit {
                    return;
                }
                let stale_detail_error = result.is_err() && matches!(&q, Query::Detail(watch, row)
                    if !chat.thread.finish_tool_detail(*watch, row, None));
                let manual_history = history.is_some_and(|cursor| chat.pager.is_manual_read(cursor));
                if let Some(cursor) = history {
                    let current = chat.thread.previous();
                    if !chat.pager.finish(cursor, current) {
                        chat.held_pan = None;
                        chat.returning = None;
                        chat.copying = None;
                        if let Some(next) = chat.pager.take_manual_after_retired(current) {
                            chat.load_earlier(next, HistoryLoad::Tap, w, cx);
                        }
                        cx.notify();
                        return;
                    }
                } else if write {
                    chat.pending = false;
                } else {
                    chat.loading = false;
                }
                let folder_current = folder_revision.is_none_or(|revision| {
                    chat.panel == Some(Panel::New) && revision == chat.folder_revision
                });
                match result {
                    Ok(Reply::Chats { chats, folders, summaries }) => {
                        // A second open during this read is satisfied by the same
                        // current-host reply. Never consume a different catalog.
                        if chat.queued_catalog == Some(CatalogRefresh::Sessions) {
                            chat.queued_catalog = None;
                        }
                        chat.replace_session_catalog(chats, folders, summaries);
                    }
                    Ok(Reply::Folders(page)) => {
                        if folder_current {
                            chat.folders = Some(page);
                        }
                    }
                    Ok(Reply::Providers { catalog, settings, blocked, .. }) => {
                        chat.blocked = blocked;
                        chat.thread.options(settings);
                        chat.picker_supported = true;
                        if chat.providers_open() {
                            chat.providers = Some(catalog);
                            chat.queued_catalog = None;
                        }
                    }
                    Ok(Reply::Options { settings, blocked, picker_supported, .. }) => {
                        chat.blocked = blocked;
                        chat.picker_supported = picker_supported;
                        chat.thread.options(settings);
                        if picker_supported && chat.providers_open() {
                            chat.queued_catalog = Some(CatalogRefresh::Providers);
                        }
                        // A successful read or setting write has already
                        // supplied this chat's catalog. Do not fetch it twice.
                        if chat.queued_catalog == Some(CatalogRefresh::Models) {
                            chat.queued_catalog = None;
                        }
                    }
                    Ok(Reply::History { cursor, page, .. }) => {
                        let added = page.messages.len();
                        let anchor = (added != 0).then(|| chat.anchor_after_prepend(added)).flatten();
                        if chat.thread.prepend(cursor, page) {
                            if added == 0 {
                                chat.refresh_empty_history_page(manual_history);
                            } else {
                                let following = !manual_history && chat.list.is_following_tail();
                                chat.refresh_prepended_rows(anchor, added);
                                if following {
                                    chat.jump_latest();
                                }
                            }
                        } else {
                            chat.pager.failed = Some(cursor);
                            chat.pager.stale = true;
                        }
                    }
                    Ok(Reply::ToolDetail { row, watch, .. }) => {
                        if chat.thread.finish_prepared_tool_detail(watch, &row, prepared) {
                            chat.remeasure_tool_detail(&row, cx);
                        }
                    }
                    Ok(Reply::Created { chat: id }) => {
                        chat.select(id, w, cx);
                    }
                    Ok(Reply::Ok) => match q {
                        Query::Do(Action::Forget) => chat.forget_local(w, cx),
                        Query::Do(Action::Queue(_, wire::QueueOp::Edit { .. })) => {
                            let show = chat.panel.is_none() && chat.child.is_none() && !chat.picking;
                            chat.submissions.finish_edit(show, &mut chat.editor, &mut chat.attachment);
                            if show {
                                chat.editor_epoch = chat.editor_epoch.wrapping_add(1);
                                chat.focus.focus(w, cx);
                                chat.changed(w, cx);
                            }
                        }
                        Query::Do(Action::Queue(_, wire::QueueOp::Resend)) => {
                            if chat.scroll_revision.get() == scroll_revision { chat.return_to_live(); }
                        }
                        Query::Do(Action::Answer(..)) => {
                            if let Some(revision) = input_revision {
                                chat.thread.acknowledge_input_answer(revision);
                            }
                        }
                        Query::Do(Action::Send(..)) => {
                            chat.submissions.acknowledge();
                            // A newer reading gesture wins over the send's default jump.
                            if chat.pager.should_follow_send(
                                scroll_revision,
                                chat.scroll_revision.get(),
                                chat.list.is_following_tail(),
                                chat.selected.is_some(),
                            ) {
                                chat.return_to_live();
                            }
                        }
                        _ => {}
                    },
                    Err(e) if !folder_current && !matches!(e, Failure::Link | Failure::Denied) => {}
                    // A retired or closed preview no longer owns an error
                    // notice. Link and access failures still go to lost().
                    Err(e) if stale_detail_error && !matches!(e, Failure::Link | Failure::Denied) => {}
                    Err(e) => {
                        if matches!(q, Query::Do(Action::Queue(_, wire::QueueOp::Edit { .. }))) {
                            if e.send_delivery_uncertain() || e == Failure::Denied {
                                chat.unconfirmed |= chat.submissions.interrupted(&mut chat.editor, &mut chat.attachment);
                            } else {
                                chat.submissions.reject_edit();
                            }
                        }
                        let sending = matches!(q, Query::Do(Action::Send(..)));
                        let stale_picker = e == Failure::Stale && matches!(q, Query::Do(
                            Action::Send(..) | Action::Set(..) | Action::SetPicker(..) | Action::Queue(_,wire::QueueOp::Resend)
                        ));
                        let tool_detail = matches!(q, Query::Detail(..));
                        // The request is finished. Release its text handle
                        // before recovering the draft, so it can move back.
                        drop(q);
                        if sending {
                            chat.submissions.interrupted(&mut chat.editor, &mut chat.attachment);
                            chat.unconfirmed = e.send_delivery_uncertain();
                            w.notify_text_input_changed(&chat.focus);
                        }
                        if matches!(e, Failure::Link | Failure::Denied) {
                            chat.lost(e, w, cx);
                            return;
                        }
                        if stale_picker {
                            // A window or its picker changed between rendering and
                            // the tap. Retire the old indices and never replay a write.
                            chat.thread.deferred = None;
                            if chat.providers_open() {
                                chat.load_providers(w, cx);
                            } else {
                                chat.query(Query::Options, w, cx);
                            }
                        }
                        if let Some(cursor) = history {
                            chat.pager.failed = Some(cursor);
                            chat.pager.stale = e == Failure::Stale;
                        } else if write {
                            // An uncertain delivery owns a persistent acknowledgement
                            // instead of a second temporary send error.
                            if !chat.unconfirmed {
                                chat.show_action(e.label(), cx);
                            }
                        } else if !tool_detail || chat.notice.is_none() {
                            chat.notice = Some(e.label());
                        }
                    }
                    _ => unreachable!(),
                }
                if let Some(cursor) = history {
                    if let Some(pan) = chat.held_pan.take().and_then(|held| held.resume(cursor, chat.scroll_revision.get()))
                        && chat.pager.failed.is_none() && chat.panel.is_none() && chat.selected.is_none()
                        && !chat.list.is_following_tail() && chat.child.is_none() && w.is_window_active()
                    {
                        chat.pan.set(pan);
                    }
                    chat.continue_read(w, cx);
                    chat.prefetch_history();
                }
                chat.apply_deferred(w, cx);
                chat.apply_tool_detail(w, cx);
                cx.notify();
                chat.apply_folder_navigation(w, cx);
            });
        })
        .detach();
    }
}
