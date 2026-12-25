//! Core domain types: dual-graph invariants, scope, policy, approvals, audit.
//!
//! No database or network I/O lives here. The audit log is the one exception:
//! it is a local append-only file, required by the policy path itself.
//!
//! See DESIGN.md §1 (state model) and §3 (policy control plane).

pub mod approval;
pub mod audit;
pub mod config;
pub mod graph;
pub mod policy;
pub mod scope;