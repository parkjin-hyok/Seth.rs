//! Debounced planner wake scheduling.
//!
//! See README.md "Execution Model" and "Concurrency model": a graph
//! mutation broadcasts a change event, a debounce window coalesces a
//! burst of mutations into a single planner wake, and the planner reads
//! current state from scratch on each wake rather than being told what
//! changed. This module is the wake side only - what the planner does
//! once woken is the scheduler/agents layer above it.

use std::time::Duration;

use tokio::sync::watch;

/// The producer side: call [`WakeNotifier::notify_change`] whenever a
/// graph mutation happens (an asset write, a new fact/finding). Cheap to
/// call from many places - internally this is just a version counter, no
/// event payload, because the planner always re-reads current state
/// rather than being handed a diff (README.md: "reads current graph
/// state" on each wake, not "processes this specific change").
#[derive(Clone)]
pub struct WakeNotifier {
    tx: watch::Sender<u64>,
}

impl WakeNotifier {
    pub fn notify_change(&self) {
        // send_modify never fails even with no receivers left, unlike
        // send(), which matters here: a notifier can outlive a planner
        // that is mid-restart.
        self.tx.send_modify(|version| *version = version.wrapping_add(1));
    }
}

/// The consumer side, held by the planner loop.
pub struct WakeReceiver {
    rx: watch::Receiver<u64>,
    debounce: Duration,
}

/// Builds a notifier/receiver pair with the given debounce window.
pub fn wake_channel(debounce: Duration) -> (WakeNotifier, WakeReceiver) {
    let (tx, rx) = watch::channel(0u64);
    (WakeNotifier { tx }, WakeReceiver { rx, debounce })
}

#[derive(Debug, thiserror::Error)]
#[error("wake channel closed: no notifier remains")]
pub struct ChannelClosed;

impl WakeReceiver {
    /// Waits for at least one change, then waits out the debounce window;
    /// if another change lands inside that window, the window restarts
    /// from there. Returns once a full debounce period has passed with no
    /// further change - one wake per burst, not one per mutation.
    pub async fn wake(&mut self) -> Result<(), ChannelClosed> {
        self.rx.changed().await.map_err(|_| ChannelClosed)?;
        loop {
            // `borrow_and_update` (not `borrow`) is required here: it is
            // the only thing that advances the receiver's internal "seen"
            // marker, the same marker `changed()` checks against. If we
            // used plain `borrow()`, this loop would drain later version
            // bumps from the *payload* while leaving `changed()` still
            // believing only the very first bump had been observed - so
            // the *next* call to `wake()` would see those already-handled
            // versions as new and return immediately instead of blocking.
            let seen = *self.rx.borrow_and_update();
            tokio::time::sleep(self.debounce).await;
            if *self.rx.borrow_and_update() == seen {
                return Ok(());
            }
            // A later change landed during the debounce window: wait it
            // out again from here instead of waking immediately.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_single_change_wakes_after_the_debounce_window() {
        let (notifier, mut receiver) = wake_channel(Duration::from_millis(50));
        notifier.notify_change();

        let wake = tokio::spawn(async move {
            receiver.wake().await.unwrap();
        });

        tokio::time::advance(Duration::from_millis(49)).await;
        assert!(!wake.is_finished());
        tokio::time::advance(Duration::from_millis(2)).await;
        wake.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_of_changes_produces_one_wake_not_several() {
        let (notifier, mut receiver) = wake_channel(Duration::from_millis(50));

        let wake = tokio::spawn(async move {
            receiver.wake().await.unwrap();
            // If wake() fired once per change instead of once per burst,
            // a second immediate wake() call here would return instantly
            // because `changed()` would already be satisfied by a queued
            // version bump. It should instead block.
            tokio::time::timeout(Duration::from_millis(200), receiver.wake())
                .await
                .is_err()
        });

        notifier.notify_change();
        tokio::time::advance(Duration::from_millis(20)).await;
        notifier.notify_change(); // lands inside the debounce window
        tokio::time::advance(Duration::from_millis(20)).await;
        notifier.notify_change(); // lands inside the restarted window
        tokio::time::advance(Duration::from_millis(60)).await;

        let second_wake_timed_out = wake.await.unwrap();
        assert!(second_wake_timed_out, "expected no further wake to be pending");
    }

    #[tokio::test]
    async fn dropping_the_notifier_closes_the_channel() {
        let (notifier, mut receiver) = wake_channel(Duration::from_millis(1));
        drop(notifier);
        assert!(receiver.wake().await.is_err());
    }
}