//! Core domain types: dual-graph models, policy, approvals, audit.
//!
//! See DESIGN.md §1 (state model) and §3 (policy control plane).

pub mod graph;
pub mod policy;
pub mod approval;
pub mod audit;
pub mod scope;