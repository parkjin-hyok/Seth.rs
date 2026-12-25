//! Skill registry and the single policy-gated execution path.
//!
//! A skill declares its name, action, risk and approval requirement. Skills never
//! call the policy engine themselves: `registry::Gate::run` is the only way to
//! execute one. Tool wrappers (nmap and others) are not implemented yet (roadmap M3).

pub mod registry;