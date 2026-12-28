//! Approval rules and the argv-prefix "simple command" matcher.
//!
//! See README.md "Approval and Command Gating". An argv-prefix rule
//! matches only a single simple command: no pipes, lists, redirections,
//! subshells, background jobs, wrapper programs, or substitutions.

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Who decided an approval. A model's decision is never authoritative over
/// scope/forbidden-action policy (README.md "Approval decisions").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decider {
    Human,
    Rule,
    Model,
    System,
}

/// The raw, YAML-shaped form of one approval rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalRule {
    /// Matches an action name exactly.
    Action { name: String },
    /// Matches an action or command string against a regex.
    Regex { pattern: String },
    /// Matches a single simple command whose parsed argv prefix equals
    /// this list exactly (1 to 8 tokens).
    ArgvPrefix { prefix: Vec<String> },
}

impl ApprovalRule {
    /// Validates this rule so a bad regex or an empty/oversized argv
    /// prefix is a configuration error, not a silent no-op at match time.
    pub(crate) fn compiled(&self) -> Result<CompiledRule, String> {
        match self {
            ApprovalRule::Action { name } => {
                if name.trim().is_empty() {
                    return Err("action rule: name must not be empty".to_string());
                }
                Ok(CompiledRule::Action(name.clone()))
            }
            ApprovalRule::Regex { pattern } => Regex::new(pattern)
                .map(CompiledRule::Regex)
                .map_err(|e| format!("invalid regex {pattern:?}: {e}")),
            ApprovalRule::ArgvPrefix { prefix } => {
                if prefix.is_empty() || prefix.len() > 8 {
                    return Err(format!(
                        "argv_prefix: must have 1 to 8 tokens, got {}",
                        prefix.len()
                    ));
                }
                Ok(CompiledRule::ArgvPrefix(prefix.clone()))
            }
        }
    }
}

/// A validated, ready-to-match rule.
#[derive(Debug, Clone)]
pub(crate) enum CompiledRule {
    Action(String),
    Regex(Regex),
    ArgvPrefix(Vec<String>),
}

impl CompiledRule {
    pub(crate) fn matches_action(&self, action: &str) -> bool {
        match self {
            CompiledRule::Action(name) => name == action,
            CompiledRule::Regex(re) => re.is_match(action),
            CompiledRule::ArgvPrefix(_) => false,
        }
    }

    pub(crate) fn matches_command(&self, command: &str) -> bool {
        match self {
            CompiledRule::Action(_) => false,
            CompiledRule::Regex(re) => re.is_match(command),
            CompiledRule::ArgvPrefix(prefix) => match simple_command_argv(command) {
                Some(argv) => argv.len() >= prefix.len() && argv[..prefix.len()] == prefix[..],
                None => false,
            },
        }
    }
}

/// Characters/sequences that take a string out of "simple command" shape
/// (README.md "Simple-command semantics"): pipes, command lists,
/// redirections, subshells, background jobs, and substitutions. Checked
/// outside quotes only - a literal `|` inside a quoted argument is just
/// data.
const SHELL_METACHARACTERS: &[&str] = &["|", ";", "&", "<", ">", "(", ")", "`", "$("];

/// Tokenizes `command` and returns its argv only if it is a single simple
/// command: no shell metacharacters outside quotes, and no leading
/// `VAR=value` environment-assignment prefix. Returns `None` for anything
/// else (and for unbalanced quotes), so the caller fails closed rather
/// than guessing at intent.
fn simple_command_argv(command: &str) -> Option<Vec<String>> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut has_token = false;
    let mut chars = trimmed.chars().peekable();

    while let Some(c) = chars.next() {
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                current.push(c);
            }
            continue;
        }
        if in_double {
            match c {
                '"' => in_double = false,
                '\\' if matches!(chars.peek(), Some('"') | Some('\\')) => {
                    current.push(chars.next().unwrap());
                }
                _ => current.push(c),
            }
            continue;
        }
        match c {
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            '\\' => {
                // A backslash outside quotes escapes the next character;
                // without a next character this is a malformed command.
                let escaped = chars.next()?;
                current.push(escaped);
                has_token = true;
            }
            _ => {
                // Any shell metacharacter outside quotes takes this out of
                // "simple command" shape entirely.
                if SHELL_METACHARACTERS.iter().any(|m| {
                    let mut mc = m.chars();
                    mc.next() == Some(c) && mc.as_str().is_empty()
                }) {
                    return None;
                }
                current.push(c);
                has_token = true;
            }
        }
    }

    if in_single || in_double {
        return None; // unbalanced quote: unparseable, fail closed
    }
    if has_token {
        tokens.push(current);
    }
    if tokens.is_empty() {
        return None;
    }

    // Reject `$(...)` / backtick substitutions and leading VAR=value
    // environment-assignment prefixes (README.md lists both as taking a
    // command out of simple-command shape).
    if tokens
        .iter()
        .any(|t| t.contains("$(") || t.contains('`'))
    {
        return None;
    }
    let assignment = Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*=").expect("static regex is valid");
    if let Some(first) = tokens.first() {
        if assignment.is_match(first) {
            return None;
        }
    }

    Some(tokens)
}

/// The raw, YAML-shaped `approvals:` section of an engagement file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalConfig {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub operator_name: Option<String>,
    #[serde(default)]
    pub prompt_timeout_seconds: Option<u64>,
    #[serde(default)]
    pub rules: Vec<ApprovalRule>,
}

fn default_mode() -> String {
    "interactive".to_string()
}

impl Default for ApprovalConfig {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            operator_name: None,
            prompt_timeout_seconds: None,
            rules: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix(tokens: &[&str]) -> CompiledRule {
        ApprovalRule::ArgvPrefix {
            prefix: tokens.iter().map(|s| s.to_string()).collect(),
        }
        .compiled()
        .expect("valid rule")
    }

    #[test]
    fn argv_prefix_matches_extra_flags_after_the_prefix() {
        let rule = prefix(&["git", "push"]);
        assert!(rule.matches_command("git push --force"));
    }

    #[test]
    fn argv_prefix_does_not_match_a_different_prefix() {
        let rule = prefix(&["git", "push"]);
        assert!(!rule.matches_command("git -C /repo push"));
    }

    #[test]
    fn argv_prefix_rejects_pipes_and_lists() {
        let rule = prefix(&["git", "push"]);
        assert!(!rule.matches_command("git push | tee log"));
        assert!(!rule.matches_command("git push; rm -rf /"));
        assert!(!rule.matches_command("git push && echo done"));
    }

    #[test]
    fn argv_prefix_rejects_substitution_and_env_assignment() {
        let rule = prefix(&["git", "push"]);
        assert!(!rule.matches_command("FOO=bar git push"));
        assert!(!rule.matches_command("git push $(whoami)"));
    }

    #[test]
    fn argv_prefix_respects_quoted_metacharacters_as_data() {
        let rule = ApprovalRule::ArgvPrefix {
            prefix: vec!["echo".to_string(), "a|b".to_string()],
        }
        .compiled()
        .expect("valid rule");
        assert!(rule.matches_command("echo 'a|b'"));
    }

    #[test]
    fn empty_argv_prefix_is_rejected_at_compile_time() {
        let err = ApprovalRule::ArgvPrefix { prefix: vec![] }
            .compiled()
            .expect_err("empty prefix");
        assert!(err.contains("1 to 8 tokens"));
    }
}