//! Intent lifecycle and an in-memory frontier queue with claim semantics.
//!
//! See README.md "Intent lifecycle" and "Concurrency model". This module
//! defines the lifecycle and claim contract every intent store must
//! satisfy; [`IntentQueue`] is the in-memory implementation used for
//! single-process development and tests. The Postgres-backed store that
//! replaces it for multi-worker/multi-node use (`SELECT ... FOR UPDATE
//! SKIP LOCKED`, `seth-storage`) is out of scope here (roadmap M2) - this
//! type exists so the engine and agents layers have something real to
//! build against today, not a stub to be thrown away: the claim contract
//! (`claim_next` only ever hands one intent to one caller) is the same
//! contract the Postgres store must uphold.

use std::collections::HashMap;

use thiserror::Error;
use tokio::sync::Mutex;
use uuid::Uuid;

/// README.md "Intent lifecycle": created -> queued -> claimed -> executing
/// -> {completed, failed, cancelled, blocked by policy}. Named to match
/// the terminal states a worker actually settles to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntentState {
    Open,
    Running,
    Done,
    Blocked,
    Exhausted,
    Stopped,
    Paused,
}

impl IntentState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            IntentState::Done | IntentState::Blocked | IntentState::Exhausted | IntentState::Stopped
        )
    }
}

#[derive(Debug, Clone)]
pub struct Intent {
    pub id: Uuid,
    pub task_id: String,
    pub goal_id: String,
    pub title: String,
    pub description: String,
    pub state: IntentState,
    pub owner: String,
    pub priority: i32,
    pub attempt_count: u32,
    pub max_attempts: u32,
    pub result: Option<String>,
    pub error: String,
    /// Insertion order, used as the tiebreaker after priority (stands in
    /// for `created_at` without pulling a time dependency into this
    /// crate - see the module doc for why this type is a placeholder for
    /// a Postgres-backed store, not the final word on ordering).
    sequence: u64,
}

impl Intent {
    pub fn new(task_id: impl Into<String>, goal_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            task_id: task_id.into(),
            goal_id: goal_id.into(),
            title: title.into(),
            description: String::new(),
            state: IntentState::Open,
            owner: String::new(),
            priority: 0,
            attempt_count: 0,
            max_attempts: 3,
            result: None,
            error: String::new(),
            sequence: 0,
        }
    }

    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum IntentQueueError {
    #[error("intent {0} already exists")]
    AlreadyExists(Uuid),
    #[error("intent {0} not found")]
    NotFound(Uuid),
    #[error("intent {0} is not running, cannot settle")]
    NotRunning(Uuid),
}

#[derive(Default)]
struct State {
    intents: HashMap<Uuid, Intent>,
    next_sequence: u64,
}

/// An in-memory intent frontier with claim semantics: `claim_next` hands
/// the highest-priority open intent to exactly one caller and flips it to
/// `Running` atomically (both steps happen while holding the same lock,
/// so two concurrent callers can never claim the same intent - this is
/// the same guarantee `SELECT ... FOR UPDATE SKIP LOCKED` gives across
/// processes, just enforced by a single-process mutex instead of a
/// database row lock).
pub struct IntentQueue {
    state: Mutex<State>,
}

impl Default for IntentQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl IntentQueue {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
        }
    }

    pub async fn create(&self, mut intent: Intent) -> Result<Uuid, IntentQueueError> {
        let mut state = self.state.lock().await;
        if state.intents.contains_key(&intent.id) {
            return Err(IntentQueueError::AlreadyExists(intent.id));
        }
        intent.sequence = state.next_sequence;
        state.next_sequence += 1;
        let id = intent.id;
        state.intents.insert(id, intent);
        Ok(id)
    }

    /// Claims the highest-priority open intent (ties broken by creation
    /// order), marking it `Running` and owned by `worker`. Returns `None`
    /// when there is nothing open to claim - never blocks.
    pub async fn claim_next(&self, worker: &str, task_id: Option<&str>) -> Option<Intent> {
        let mut state = self.state.lock().await;
        let next_id = state
            .intents
            .values()
            .filter(|i| i.state == IntentState::Open)
            .filter(|i| task_id.is_none_or(|t| i.task_id == t))
            .max_by_key(|i| (i.priority, std::cmp::Reverse(i.sequence)))
            .map(|i| i.id)?;

        let intent = state.intents.get_mut(&next_id)?;
        intent.state = IntentState::Running;
        intent.owner = worker.to_string();
        Some(intent.clone())
    }

    /// Settles a claimed intent to a terminal state, persisting the
    /// caller's final `attempt_count` (a worker increments this in
    /// memory on each failed attempt and must pass it back here, or the
    /// count is lost on every claim - see Pandora's `IntentStore.settle`,
    /// where exactly this gap made `max_attempts` unreachable).
    pub async fn settle(
        &self,
        id: Uuid,
        state_after: IntentState,
        result: Option<String>,
        error: String,
        attempt_count: u32,
    ) -> Result<(), IntentQueueError> {
        let mut state = self.state.lock().await;
        let intent = state
            .intents
            .get_mut(&id)
            .ok_or(IntentQueueError::NotFound(id))?;
        if intent.state != IntentState::Running {
            return Err(IntentQueueError::NotRunning(id));
        }
        intent.state = state_after;
        intent.result = result;
        intent.error = error;
        intent.attempt_count = attempt_count;
        Ok(())
    }

    pub async fn get(&self, id: Uuid) -> Option<Intent> {
        self.state.lock().await.intents.get(&id).cloned()
    }

    pub async fn frontier(&self, task_id: Option<&str>) -> Vec<Intent> {
        let state = self.state.lock().await;
        let mut open: Vec<Intent> = state
            .intents
            .values()
            .filter(|i| i.state == IntentState::Open)
            .filter(|i| task_id.is_none_or(|t| i.task_id == t))
            .cloned()
            .collect();
        open.sort_by_key(|i| (std::cmp::Reverse(i.priority), i.sequence));
        open
    }

    pub async fn running_for_task(&self, task_id: &str) -> Vec<Intent> {
        self.state
            .lock()
            .await
            .intents
            .values()
            .filter(|i| i.task_id == task_id && i.state == IntentState::Running)
            .cloned()
            .collect()
    }

    pub async fn count_for_task(&self, task_id: &str) -> usize {
        self.state
            .lock()
            .await
            .intents
            .values()
            .filter(|i| i.task_id == task_id)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn claim_next_hands_each_intent_to_exactly_one_caller() {
        let queue = IntentQueue::new();
        let id = queue
            .create(Intent::new("t1", "g1", "scan"))
            .await
            .expect("create");

        let claimed = queue.claim_next("w1", None).await.expect("claimed");
        assert_eq!(claimed.id, id);
        assert_eq!(claimed.state, IntentState::Running);
        assert_eq!(claimed.owner, "w1");

        // Already claimed: a second worker gets nothing.
        assert!(queue.claim_next("w2", None).await.is_none());
    }

    #[tokio::test]
    async fn claim_next_prefers_higher_priority_then_creation_order() {
        let queue = IntentQueue::new();
        let low = queue
            .create(Intent::new("t1", "g1", "low").with_priority(0))
            .await
            .unwrap();
        let high = queue
            .create(Intent::new("t1", "g1", "high").with_priority(10))
            .await
            .unwrap();

        let first = queue.claim_next("w1", None).await.unwrap();
        assert_eq!(first.id, high);
        let second = queue.claim_next("w1", None).await.unwrap();
        assert_eq!(second.id, low);
    }

    #[tokio::test]
    async fn settle_persists_attempt_count() {
        let queue = IntentQueue::new();
        let id = queue.create(Intent::new("t1", "g1", "scan")).await.unwrap();
        queue.claim_next("w1", None).await.unwrap();

        queue
            .settle(id, IntentState::Exhausted, None, "boom".to_string(), 1)
            .await
            .expect("settle");

        let after = queue.get(id).await.unwrap();
        assert_eq!(after.state, IntentState::Exhausted);
        assert_eq!(after.attempt_count, 1);
    }

    #[tokio::test]
    async fn settling_a_non_running_intent_is_rejected() {
        let queue = IntentQueue::new();
        let id = queue.create(Intent::new("t1", "g1", "scan")).await.unwrap();
        // never claimed - still Open
        let err = queue
            .settle(id, IntentState::Done, None, String::new(), 0)
            .await
            .expect_err("not running");
        assert_eq!(err, IntentQueueError::NotRunning(id));
    }

    #[tokio::test]
    async fn frontier_only_lists_open_intents_for_the_requested_task() {
        let queue = IntentQueue::new();
        let a_id = queue.create(Intent::new("t1", "g1", "a")).await.unwrap();
        let b_id = queue.create(Intent::new("t1", "g1", "b")).await.unwrap();
        queue.create(Intent::new("t2", "g2", "c")).await.unwrap();

        // Equal priority: claim_next is FIFO (lowest sequence / oldest
        // first), matching Pandora's `ORDER BY priority DESC, created_at
        // ASC`. "a" was created first, so it is claimed, not "b".
        let claimed = queue
            .claim_next("w1", Some("t1"))
            .await
            .expect("an open intent for t1");
        assert_eq!(claimed.id, a_id);

        let frontier = queue.frontier(Some("t1")).await;
        assert_eq!(frontier.len(), 1);
        assert_eq!(frontier[0].id, b_id);
        assert_ne!(frontier[0].id, claimed.id);

        // t2's intent is untouched and not part of t1's frontier.
        assert!(queue.frontier(Some("t1")).await.iter().all(|i| i.task_id == "t1"));
    }
}