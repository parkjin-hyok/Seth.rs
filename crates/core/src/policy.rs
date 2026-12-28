//! The central policy evaluator. See DESIGN.md §3 and README.md "Policy
//! Control Plane": every skill invocation passes through the same six
//! stages here, in order, and this is the only place that decision is
//! made (README.md "Central enforcement").

use crate::approval::{ApprovalConfig, CompiledRule};
use crate::scope::{CompiledScope, ScopeDecision};

/// A request to execute one action, as the policy evaluator sees it.
/// Deliberately minimal: the engine/skills layers build this from
/// whatever richer context they have.
#[derive(Debug, Clone)]
pub struct ActionRequest<'a> {
    pub agent: &'a str,
    pub action: &'a str,
    pub target: Option<&'a str>,
    /// The literal command, when `action` is gated by an `ArgvPrefix`
    /// rule rather than by name (README.md "Approval rule types").
    pub command: Option<&'a str>,
    /// Whether the skill itself declares this a high-risk action,
    /// independent of the engagement's `high_risk_actions` list
    /// (README.md "Risk declarations": "Skills describe what they can do").
    pub skill_requires_approval: bool,
}

/// The six-stage outcome (README.md "Policy evaluation"). Each variant
/// names the stage that produced it, so a rejection is always traceable
/// to a specific rule rather than a bare `false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    /// Stage 6: every earlier stage passed, nothing requires approval.
    Allowed,
    /// Stage 1: the requesting agent is not on the allowlist.
    AgentNotAllowed,
    /// Stage 2: the action matches a forbidden-action rule.
    Forbidden,
    /// Stage 3: the target is outside the authorized scope.
    OutOfScope(ScopeDecision),
    /// Stage 5: approval is required and has not (yet) been granted.
    ApprovalRequired,
}

impl PolicyDecision {
    pub fn is_allowed(&self) -> bool {
        matches!(self, PolicyDecision::Allowed)
    }
}

/// The outcome of asking "does this action require approval, and if a
/// standing rule already decides it, how?" - stage 4 and 5 together,
/// kept separate from [`PolicyDecision`] because approval has its own
/// three-way answer (not required / granted by rule / must ask).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalOutcome {
    NotRequired,
    GrantedByRule,
    MustAsk,
}

/// The compiled, ready-to-evaluate policy for one engagement. Built only
/// by [`crate::config::EngagementConfig::to_policy`], which is the only
/// place validation happens - by the time one of these exists, every
/// scope and approval rule in it has already been checked.
#[derive(Debug)]
pub struct PolicyEngine {
    scope: CompiledScope,
    allowed_agents: Vec<String>,
    forbidden_actions: Vec<String>,
    high_risk_actions: Vec<String>,
    approvals: ApprovalConfig,
    approval_rules: Vec<CompiledRule>,
}

impl PolicyEngine {
    pub(crate) fn new(
        scope: CompiledScope,
        allowed_agents: Vec<String>,
        forbidden_actions: Vec<String>,
        high_risk_actions: Vec<String>,
        approvals: ApprovalConfig,
        approval_rules: Vec<CompiledRule>,
    ) -> Self {
        Self {
            scope,
            allowed_agents,
            forbidden_actions,
            high_risk_actions,
            approvals,
            approval_rules,
        }
    }

    pub fn is_agent_allowed(&self, agent: &str) -> bool {
        self.allowed_agents.iter().any(|a| a == agent)
    }

    fn is_forbidden(&self, action: &str) -> bool {
        self.forbidden_actions.iter().any(|a| a == action)
    }

    fn is_high_risk(&self, request: &ActionRequest<'_>) -> bool {
        request.skill_requires_approval
            || self.high_risk_actions.iter().any(|a| a == request.action)
    }

    /// Stage 4/5: does a standing approval rule already grant this, or
    /// must an operator (or model, under constraints) be asked? A
    /// standing rule can only grant, never deny outright - denying a
    /// prohibited action or an out-of-scope target is stage 2/3's job,
    /// and approval never overrides those (README.md "Approval decisions").
    pub fn approval_outcome(&self, request: &ActionRequest<'_>) -> ApprovalOutcome {
        if !self.is_high_risk(request) {
            return ApprovalOutcome::NotRequired;
        }
        let rule_grants = self.approval_rules.iter().any(|rule| {
            rule.matches_action(request.action)
                || request
                    .command
                    .map(|cmd| rule.matches_command(cmd))
                    .unwrap_or(false)
        });
        if rule_grants {
            ApprovalOutcome::GrantedByRule
        } else {
            ApprovalOutcome::MustAsk
        }
    }

    /// Runs stages 1 through 5 (README.md "Policy evaluation"). Stage 6
    /// ("Execution decision") is just: `evaluate` returned `Allowed`.
    ///
    /// This does **not** block waiting for an operator: `ApprovalRequired`
    /// means the caller must drive an actual approval flow (an operator
    /// handoff, a standing rule already having matched) and is not itself
    /// a grant. A grant is represented by an external decision the caller
    /// re-checks via `approval_outcome`, never by calling `evaluate` again
    /// and hoping the answer changed.
    pub fn evaluate(&self, request: &ActionRequest<'_>) -> PolicyDecision {
        if !self.is_agent_allowed(request.agent) {
            return PolicyDecision::AgentNotAllowed;
        }

        if self.is_forbidden(request.action) {
            return PolicyDecision::Forbidden;
        }

        if let Some(target) = request.target {
            let scope_decision = self.scope.evaluate(target);
            if !scope_decision.is_allowed() {
                return PolicyDecision::OutOfScope(scope_decision);
            }
        }

        match self.approval_outcome(request) {
            ApprovalOutcome::NotRequired | ApprovalOutcome::GrantedByRule => {
                PolicyDecision::Allowed
            }
            ApprovalOutcome::MustAsk => PolicyDecision::ApprovalRequired,
        }
    }

    pub fn approvals_config(&self) -> &ApprovalConfig {
        &self.approvals
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approval::ApprovalRule;
    use crate::scope::ScopeConfig;

    fn engine() -> PolicyEngine {
        let scope = ScopeConfig {
            allowed_targets: vec!["127.0.0.1".to_string()],
            blocked_targets: vec![],
            allowed_agents: vec!["worker".to_string()],
            forbidden_actions: vec!["exploit".to_string()],
            high_risk_actions: vec!["scan_target".to_string()],
        }
        .compile()
        .expect("valid scope");

        let rule = ApprovalRule::Action {
            name: "scan_target".to_string(),
        }
        .compiled()
        .expect("valid rule");

        PolicyEngine::new(
            scope,
            vec!["worker".to_string()],
            vec!["exploit".to_string()],
            vec!["scan_target".to_string()],
            ApprovalConfig::default(),
            vec![rule],
        )
    }

    fn request<'a>(agent: &'a str, action: &'a str, target: Option<&'a str>) -> ActionRequest<'a> {
        ActionRequest {
            agent,
            action,
            target,
            command: None,
            skill_requires_approval: false,
        }
    }

    #[test]
    fn agent_not_on_allowlist_is_denied_before_anything_else() {
        let engine = engine();
        let req = request("retester", "scan_target", Some("127.0.0.1"));
        assert_eq!(engine.evaluate(&req), PolicyDecision::AgentNotAllowed);
    }

    #[test]
    fn forbidden_action_is_denied_even_for_an_allowed_agent_in_scope() {
        let engine = engine();
        let req = request("worker", "exploit", Some("127.0.0.1"));
        assert_eq!(engine.evaluate(&req), PolicyDecision::Forbidden);
    }

    #[test]
    fn out_of_scope_target_is_denied() {
        let engine = engine();
        let req = request("worker", "harmless", Some("10.0.0.1"));
        assert!(matches!(
            engine.evaluate(&req),
            PolicyDecision::OutOfScope(_)
        ));
    }

    #[test]
    fn high_risk_action_granted_by_standing_rule_is_allowed() {
        let engine = engine();
        let req = request("worker", "scan_target", Some("127.0.0.1"));
        assert_eq!(engine.evaluate(&req), PolicyDecision::Allowed);
    }

    #[test]
    fn high_risk_action_with_no_matching_rule_requires_approval() {
        let scope = ScopeConfig {
            allowed_targets: vec!["127.0.0.1".to_string()],
            allowed_agents: vec!["worker".to_string()],
            high_risk_actions: vec!["download_file".to_string()],
            ..Default::default()
        }
        .compile()
        .expect("valid scope");
        let engine = PolicyEngine::new(
            scope,
            vec!["worker".to_string()],
            vec![],
            vec!["download_file".to_string()],
            ApprovalConfig::default(),
            vec![],
        );
        let req = request("worker", "download_file", Some("127.0.0.1"));
        assert_eq!(engine.evaluate(&req), PolicyDecision::ApprovalRequired);
    }

    #[test]
    fn skill_declared_risk_requires_approval_even_if_not_in_high_risk_actions() {
        let scope = ScopeConfig {
            allowed_targets: vec!["127.0.0.1".to_string()],
            allowed_agents: vec!["worker".to_string()],
            ..Default::default()
        }
        .compile()
        .expect("valid scope");
        let engine = PolicyEngine::new(
            scope,
            vec!["worker".to_string()],
            vec![],
            vec![],
            ApprovalConfig::default(),
            vec![],
        );
        let req = ActionRequest {
            agent: "worker",
            action: "custom_skill",
            target: Some("127.0.0.1"),
            command: None,
            skill_requires_approval: true,
        };
        assert_eq!(engine.evaluate(&req), PolicyDecision::ApprovalRequired);
    }
}