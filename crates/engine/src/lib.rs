//! Event-driven planner/worker loop primitives: intent frontier and wake scheduling.
//!
//! See DESIGN.md §2 (execution loop) and "Concurrency model".
//! Worker execution is not implemented yet (roadmap M3).

pub mod intent_queue;
pub mod scheduler;