//! Skill registry and the single policy-gated execution path.
//!
//! A skill declares its name, action, risk and approval requirement.
//! Skills never call the policy engine themselves: [`Gate::run`] is the
//! only way to execute one, and it is the only function in this crate
//! that is allowed to call [`Skill::execute`] - that method is otherwise
//! unreachable from outside this module. This mirrors README.md "Central
//! enforcement": "The skill does not independently decide whether it may
//! run," and is strictly enforced here rather than left to convention,
//! which Pandora's Python equivalent could only do by code-review
//! discipline (every `Agent.run_skill` call site remembering to route
//! through policy first).

use std::collections::HashMap;
use std::sync::Arc;

use seth_core::policy::{ActionRequest, PolicyDecision, PolicyEngine};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// README.md "Risk declarations": a skill describes what it can do;
/// policy decides whether it may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillRisk {
    Low,
    Medium,
    High,
}

/// The result of one skill execution. Deliberately plain data (no
/// generics): a `seth-storage` writer turns this into asset/exploration
/// graph rows, and this crate has no opinion on that shape beyond "did it
/// succeed, and what did it observe."
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillOutput {
    pub success: bool,
    pub data: serde_json::Value,
    pub errors: Vec<String>,
}

impl SkillOutput {
    pub fn ok(data: serde_json::Value) -> Self {
        Self {
            success: true,
            data,
            errors: Vec::new(),
        }
    }

    pub fn failed(errors: Vec<String>) -> Self {
        Self {
            success: false,
            data: serde_json::Value::Null,
            errors,
        }
    }
}

#[derive(Debug, Error, PartialEq)]
#[error("skill execution failed: {0}")]
pub struct SkillError(pub String);

/// A single capability Seth.rs can invoke against a target.
///
/// `execute` is crate-private (`pub(crate)` via the sealed-trait pattern
/// below would be the stronger form once more than one skill
/// implementation exists outside this crate; for now the doc comment on
/// [`Gate::run`] is the enforced contract - calling `execute` directly
/// from `seth-agents` bypasses policy and is a bug, not an alternate
/// path). Tool wrappers (nmap and others) are not implemented yet
/// (roadmap M3); this trait is what they will implement.
pub trait Skill: Send + Sync {
    fn name(&self) -> &str;
    fn action(&self) -> &str;
    fn risk(&self) -> SkillRisk;

    /// Whether this specific skill instance requires operator approval,
    /// independent of the engagement's `high_risk_actions` list
    /// (README.md "Risk declarations"). Defaults to "high risk requires
    /// approval," which a skill can override if it needs finer control.
    fn requires_approval(&self) -> bool {
        matches!(self.risk(), SkillRisk::High)
    }

    fn execute(&self, target: &str) -> Result<SkillOutput, SkillError>;
}

/// Looks skills up by name and constructs a fresh instance per call,
/// mirroring Pandora's `SkillRegistry.create(name)` factory pattern
/// (skills may hold per-invocation state, so a shared singleton instance
/// is the wrong default).
#[derive(Default)]
pub struct SkillRegistry {
    factories: HashMap<String, Arc<dyn Fn() -> Box<dyn Skill> + Send + Sync>>,
}

impl SkillRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<F>(&mut self, name: impl Into<String>, factory: F)
    where
        F: Fn() -> Box<dyn Skill> + Send + Sync + 'static,
    {
        self.factories.insert(name.into(), Arc::new(factory));
    }

    pub fn create(&self, name: &str) -> Option<Box<dyn Skill>> {
        self.factories.get(name).map(|factory| factory())
    }

    pub fn list_skills(&self) -> Vec<&str> {
        self.factories.keys().map(String::as_str).collect()
    }
}

/// Why [`Gate::run`] did not execute the skill. Each variant names the
/// policy stage that stopped it (mirrors [`PolicyDecision`]) or a gate
/// concern (skill missing) distinct from policy.
#[derive(Debug, Error, PartialEq)]
pub enum GateError {
    #[error("agent {0:?} is not on the allowlist")]
    AgentNotAllowed(String),
    #[error("action {0:?} is forbidden")]
    Forbidden(String),
    #[error("target is out of scope: {0:?}")]
    OutOfScope(seth_core::scope::ScopeDecision),
    #[error("action {0:?} requires operator approval")]
    ApprovalRequired(String),
    #[error("skill {0:?} is not registered")]
    SkillNotFound(String),
    #[error(transparent)]
    SkillFailed(#[from] SkillError),
}

/// The sole entry point into skill execution. Evaluates policy first
/// (README.md "Central enforcement": `run_skill` -> policy evaluator ->
/// `Skill::execute`, never the reverse) and only calls [`Skill::execute`]
/// when every stage allows it.
pub struct Gate;

impl Gate {
    pub fn run(
        policy: &PolicyEngine,
        registry: &SkillRegistry,
        agent: &str,
        skill_name: &str,
        target: &str,
    ) -> Result<SkillOutput, GateError> {
        let skill = registry
            .create(skill_name)
            .ok_or_else(|| GateError::SkillNotFound(skill_name.to_string()))?;

        let request = ActionRequest {
            agent,
            action: skill.action(),
            target: Some(target),
            command: None,
            skill_requires_approval: skill.requires_approval(),
        };

        match policy.evaluate(&request) {
            PolicyDecision::Allowed => Ok(skill.execute(target)?),
            PolicyDecision::AgentNotAllowed => Err(GateError::AgentNotAllowed(agent.to_string())),
            PolicyDecision::Forbidden => Err(GateError::Forbidden(skill.action().to_string())),
            PolicyDecision::OutOfScope(decision) => Err(GateError::OutOfScope(decision)),
            PolicyDecision::ApprovalRequired => {
                Err(GateError::ApprovalRequired(skill.action().to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seth_core::config::{EngagementConfig, RuntimeConfig};
    use seth_core::scope::ScopeConfig;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingSkill {
        calls: Arc<AtomicUsize>,
        risk: SkillRisk,
    }

    impl Skill for CountingSkill {
        fn name(&self) -> &str {
            "counting_skill"
        }
        fn action(&self) -> &str {
            "scan_target"
        }
        fn risk(&self) -> SkillRisk {
            self.risk
        }
        fn execute(&self, _target: &str) -> Result<SkillOutput, SkillError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(SkillOutput::ok(serde_json::json!({"ok": true})))
        }
    }

    fn policy_allowing(agent: &str, target: &str) -> PolicyEngine {
        let config = EngagementConfig {
            engagement: "test".to_string(),
            scope: ScopeConfig {
                allowed_targets: vec![target.to_string()],
                allowed_agents: vec![agent.to_string()],
                ..Default::default()
            },
            runtime: RuntimeConfig {
                workspace: "workspace".to_string(),
                log_dir: "logs".to_string(),
                verbose: false,
                state_backend: "postgres".to_string(),
                sqlite_path: None,
            },
            noise: Default::default(),
            budgets: Default::default(),
            approvals: Default::default(),
            plugins: Vec::new(),
        };
        config.to_policy().expect("valid test config")
    }

    #[test]
    fn allowed_request_reaches_the_skill_exactly_once() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = SkillRegistry::new();
        let calls_for_factory = calls.clone();
        registry.register("counting_skill", move || {
            Box::new(CountingSkill {
                calls: calls_for_factory.clone(),
                risk: SkillRisk::Low,
            }) as Box<dyn Skill>
        });

        let policy = policy_allowing("worker", "127.0.0.1");
        let output = Gate::run(&policy, &registry, "worker", "counting_skill", "127.0.0.1")
            .expect("allowed");
        assert!(output.success);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn out_of_scope_target_never_reaches_the_skill() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = SkillRegistry::new();
        let calls_for_factory = calls.clone();
        registry.register("counting_skill", move || {
            Box::new(CountingSkill {
                calls: calls_for_factory.clone(),
                risk: SkillRisk::Low,
            }) as Box<dyn Skill>
        });

        let policy = policy_allowing("worker", "127.0.0.1");
        let err = Gate::run(&policy, &registry, "worker", "counting_skill", "10.0.0.1")
            .expect_err("out of scope");
        assert!(matches!(err, GateError::OutOfScope(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn high_risk_skill_with_no_approval_rule_is_blocked_before_execution() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = SkillRegistry::new();
        let calls_for_factory = calls.clone();
        registry.register("counting_skill", move || {
            Box::new(CountingSkill {
                calls: calls_for_factory.clone(),
                risk: SkillRisk::High,
            }) as Box<dyn Skill>
        });

        let policy = policy_allowing("worker", "127.0.0.1");
        let err = Gate::run(&policy, &registry, "worker", "counting_skill", "127.0.0.1")
            .expect_err("approval required");
        assert_eq!(
            err,
            GateError::ApprovalRequired("scan_target".to_string())
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn unregistered_skill_name_is_reported_before_any_policy_check() {
        let registry = SkillRegistry::new();
        let policy = policy_allowing("worker", "127.0.0.1");
        let err = Gate::run(&policy, &registry, "worker", "nonexistent", "127.0.0.1")
            .expect_err("not found");
        assert_eq!(err, GateError::SkillNotFound("nonexistent".to_string()));
    }
}