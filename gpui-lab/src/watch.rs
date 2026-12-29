//! Desktop sends *complete* states. An inactive Android surface must not
//! throttle the transport or replay a backlog of intermediate snapshots.
use crate::{remote::Failure, wire::State};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Pending {
    state: Option<State>,
    failure: Option<Failure>,
    retry_now: bool,
}

#[derive(Clone)]
pub(crate) struct Inbox {
    pending: Arc<Mutex<Pending>>,
    wake: async_channel::Sender<()>,
}

impl Inbox {
    pub fn new() -> (Self, async_channel::Receiver<()>) {
        let (wake, receiver) = async_channel::bounded(1);
        (
            Self {
                pending: Arc::default(),
                wake,
            },
            receiver,
        )
    }

    pub fn publish(&self, event: Result<State, Failure>) -> Result<(), Failure> {
        let mut slot = self.pending.lock().unwrap();
        if slot.failure.is_some() {
            return Err(Failure::Link);
        }
        let notify = slot.state.is_none();
        let old = match event {
            Ok(state) => slot.state.replace(state),
            Err(error) => {
                slot.failure = Some(error);
                None
            }
        };
        drop(slot);
        drop(old);
        if notify {
            self.wake()?;
        }
        Ok(())
    }

    // Spend the activation only on a transport failure already in this inbox.
    // A healthy return must not accelerate a later failure or the next visit.
    pub fn resume(&self) -> Result<(), Failure> {
        let mut slot = self.pending.lock().unwrap();
        slot.retry_now = slot.failure == Some(Failure::Link);
        drop(slot);
        self.wake()
    }

    pub fn wake(&self) -> Result<(), Failure> {
        match self.wake.try_send(()) {
            Ok(()) | Err(async_channel::TrySendError::Full(())) => Ok(()),
            Err(async_channel::TrySendError::Closed(())) => Err(Failure::Link),
        }
    }

    pub fn take(&self) -> (Option<State>, Option<Failure>, bool) {
        let pending = std::mem::take(&mut *self.pending.lock().unwrap());
        (pending.state, pending.failure, pending.retry_now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_reader_wakes_once_and_resumes_at_the_latest_snapshot() {
        let (inbox, rx) = Inbox::new();
        inbox.publish(Ok(State::default())).unwrap();
        rx.try_recv().unwrap(); // Paused window: do not consume the state.
        for i in 1..=1_000 {
            inbox
                .publish(Ok(State {
                    title: i.to_string(),
                    ..Default::default()
                }))
                .unwrap();
        }
        assert!(rx.is_empty());
        inbox.wake().unwrap();
        rx.try_recv().unwrap();
        let (last, failure, _) = inbox.take();
        assert_eq!(last.unwrap().title, "1000");
        assert!(failure.is_none());
        inbox.publish(Ok(State::default())).unwrap();
        assert!(rx.try_recv().is_ok());
    }

    #[test]
    fn resume_retries_only_an_already_queued_transport_loss_once() {
        for error in [Failure::Link, Failure::Denied, Failure::Stale, Failure::Protocol] {
            let (inbox, rx) = Inbox::new();
            inbox.publish(Ok(State::default())).unwrap();
            rx.try_recv().unwrap();
            inbox.publish(Err(error)).unwrap();
            inbox.resume().unwrap();
            inbox.resume().unwrap();
            assert_eq!(rx.len(), 1);
            let (last, failure, retry) = inbox.take();
            assert!(last.is_some());
            assert_eq!(failure, Some(error));
            assert_eq!(retry, error == Failure::Link);
            assert!(!inbox.take().2);
        }
        let (inbox, _rx) = Inbox::new();
        inbox.resume().unwrap();
        inbox.publish(Err(Failure::Link)).unwrap();
        assert!(!inbox.take().2);
    }

    #[test]
    fn disconnect_and_last_frame_are_independent_and_retired_visits_are_isolated() {
        let (inbox, rx) = Inbox::new();
        inbox.publish(Ok(State::default())).unwrap();
        inbox.publish(Err(Failure::Denied)).unwrap();
        assert_eq!(rx.len(), 1);
        let (state, error, retry) = inbox.take();
        assert!(!retry);
        assert!(state.is_some());
        assert_eq!(error, Some(Failure::Denied));
        drop(rx);
        assert_eq!(inbox.publish(Ok(State::default())), Err(Failure::Link));
    }
}
