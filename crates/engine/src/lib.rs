//! Event-driven planner/worker loop.
//!
//! See DESIGN.md §2 (execution loop).

pub mod scheduler;
pub mod intent_queue;
pub mod worker;