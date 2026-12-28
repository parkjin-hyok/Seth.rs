//! Engagement configuration: the YAML-shaped data the CLI loads, and
//! validation (`to_policy`) that turns it into a runtime [`crate::policy::PolicyEngine`].
//!
//! Field names and the example engagement in README.md "Configuration" are
//! the same thing; keep them in sync.

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::approval::ApprovalConfig;
use crate::policy::PolicyEngine;
use crate::scope::ScopeConfig;

/// A single validation failure. `to_policy` collects every one it finds
/// rather than stopping at the first, so `seth validate` can report them
/// all in one pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError(pub String);

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ValidationError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub workspace: String,
    pub log_dir: String,
    #[serde(default)]
    pub verbose: bool,
    pub state_backend: String,
    #[serde(default)]
    pub sqlite_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoiseConfig {
    #[serde(default = "default_noise_profile")]
    pub profile: String,
}

fn default_noise_profile() -> String {
    "balanced".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BudgetConfig {
    #[serde(default)]
    pub task_tokens: u64,
    #[serde(default)]
    pub task_turns: u64,
    #[serde(default)]
    pub intent_tokens: u64,
    #[serde(default)]
    pub intent_turns: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginConfig {
    pub module: String,
    pub class: String,
    #[serde(default)]
    pub settings: HashMap<String, serde_json::Value>,
}

/// The full engagement file. Mirrors README.md's example engagement
/// configuration field for field.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngagementConfig {
    pub engagement: String,
    pub scope: ScopeConfig,
    pub runtime: RuntimeConfig,
    #[serde(default)]
    pub noise: NoiseConfig,
    #[serde(default)]
    pub budgets: BudgetConfig,
    #[serde(default)]
    pub approvals: ApprovalConfig,
    #[serde(default)]
    pub plugins: Vec<PluginConfig>,
}

impl Default for NoiseConfig {
    fn default() -> Self {
        Self {
            profile: default_noise_profile(),
        }
    }
}

impl EngagementConfig {
    /// Validates the engagement and, only if it is fully valid, builds the
    /// [`PolicyEngine`] that enforces it. Fail-closed: every ambiguity or
    /// unparseable rule is a validation error, never a silent default-allow
    /// (README.md "Fail-closed behavior").
    pub fn to_policy(&self) -> Result<PolicyEngine, Vec<ValidationError>> {
        let mut errors = Vec::new();

        if self.engagement.trim().is_empty() {
            errors.push(ValidationError("engagement: must not be empty".into()));
        }

        let compiled_scope = match self.scope.compile() {
            Ok(scope) => Some(scope),
            Err(scope_errors) => {
                errors.extend(scope_errors);
                None
            }
        };

        let mut compiled_rules = Vec::with_capacity(self.approvals.rules.len());
        for (index, rule) in self.approvals.rules.iter().enumerate() {
            match rule.compiled() {
                Ok(compiled) => compiled_rules.push(compiled),
                Err(message) => {
                    errors.push(ValidationError(format!(
                        "approvals.rules[{index}]: {message}"
                    )));
                }
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(PolicyEngine::new(
            compiled_scope.expect("scope compiled when there are no errors"),
            self.scope.allowed_agents.clone(),
            self.scope.forbidden_actions.clone(),
            self.scope.high_risk_actions.clone(),
            self.approvals.clone(),
            compiled_rules,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
engagement: "seth-assessment"

scope:
  allowed_targets:
    - "127.0.0.1"
    - "localhost"
    - "http://localhost"
  blocked_targets:
    - "192.168.0.0/16"
  allowed_agents:
    - "planner"
    - "worker"
  forbidden_actions:
    - "exploit"
  high_risk_actions:
    - "scan_target"

runtime:
  workspace: "workspace"
  log_dir: "logs"
  verbose: true
  state_backend: "postgres"

noise:
  profile: "balanced"

budgets:
  task_tokens: 2000000
  task_turns: 200
  intent_tokens: 100000
  intent_turns: 20

approvals:
  mode: "interactive"
  operator_name: null
  prompt_timeout_seconds: null

plugins: []
"#;

    #[test]
    fn parses_the_readme_example() {
        let config: EngagementConfig = serde_yaml::from_str(EXAMPLE).expect("valid yaml");
        assert_eq!(config.engagement, "seth-assessment");
        assert_eq!(config.scope.allowed_targets.len(), 3);
        assert_eq!(config.budgets.task_tokens, 2_000_000);
    }

    #[test]
    fn readme_example_builds_a_policy_engine() {
        let config: EngagementConfig = serde_yaml::from_str(EXAMPLE).expect("valid yaml");
        let policy = config.to_policy().expect("example config is valid");
        assert!(policy.is_agent_allowed("planner"));
        assert!(!policy.is_agent_allowed("retester"));
    }

    #[test]
    fn empty_engagement_name_is_rejected() {
        let mut config: EngagementConfig = serde_yaml::from_str(EXAMPLE).expect("valid yaml");
        config.engagement = "  ".to_string();
        let errors = config.to_policy().expect_err("blank engagement name");
        assert!(errors.iter().any(|e| e.0.contains("engagement")));
    }
}