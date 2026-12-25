//! Skill registry and tool wrappers (nmap, nuclei, sqlmap, ...).
//!
//! A skill declares its name, risk level, approval requirement, and
//! scope-relevant action name. Enforcement is central (see
//! `seth_core::policy`); a skill never calls the policy layer itself.

pub mod registry;
pub mod nmap;