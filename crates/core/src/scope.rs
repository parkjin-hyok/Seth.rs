//! Scope evaluation: deterministic, fail-closed target matching.
//!
//! See DESIGN.md §3 and README.md "Scope Evaluation". A target is allowed
//! only when it is covered by an allow rule and not covered by a more
//! specific block rule; anything unparseable or ambiguous is a deny, never
//! an implicit allow (README.md "Fail-closed behavior").

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::config::ValidationError;

/// The raw, YAML-shaped scope section of an engagement file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScopeConfig {
    #[serde(default)]
    pub allowed_targets: Vec<String>,
    #[serde(default)]
    pub blocked_targets: Vec<String>,
    #[serde(default)]
    pub allowed_agents: Vec<String>,
    #[serde(default)]
    pub forbidden_actions: Vec<String>,
    #[serde(default)]
    pub high_risk_actions: Vec<String>,
}

/// One compiled rule: a target string from the config, classified so it
/// can be matched without re-parsing on every check.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    Ip(IpAddr),
    Cidr { network: u128, prefix_len: u8, is_v6: bool },
    HostnameExact(String),
    WildcardDomain(String),
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rule::Ip(ip) => write!(f, "{ip}"),
            Rule::Cidr { .. } => write!(f, "<cidr>"),
            Rule::HostnameExact(h) => write!(f, "{h}"),
            Rule::WildcardDomain(h) => write!(f, "*.{h}"),
        }
    }
}

fn strip_scheme(raw: &str) -> &str {
    raw.split_once("://").map(|(_, rest)| rest).unwrap_or(raw)
}

/// Strips a trailing `:port` and any path/query, leaving a bare host or IP.
fn host_only(raw: &str) -> &str {
    let without_scheme = strip_scheme(raw);
    let without_path = without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme);
    // IPv6 literals are bracketed, e.g. "[::1]:8080" - leave those alone,
    // a config using bare IPv6 CIDR notation goes through parse_cidr instead.
    if without_path.starts_with('[') {
        return without_path;
    }
    match without_path.rsplit_once(':') {
        // Only strip ":port" when what's left still looks like a
        // hostname/IPv4, not an unbracketed IPv6 address (which contains
        // multiple colons).
        Some((host, port)) if !host.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => {
            host
        }
        _ => without_path,
    }
}

fn ipv4_to_u128(ip: std::net::Ipv4Addr) -> u128 {
    u32::from(ip) as u128
}

fn ipv6_to_u128(ip: std::net::Ipv6Addr) -> u128 {
    u128::from(ip)
}

fn parse_cidr(raw: &str) -> Result<Rule, String> {
    let (addr_part, prefix_part) = raw
        .split_once('/')
        .ok_or_else(|| format!("{raw:?} is not a CIDR range"))?;
    let prefix_len: u8 = prefix_part
        .parse()
        .map_err(|_| format!("{raw:?}: invalid CIDR prefix length"))?;
    let addr: IpAddr = addr_part
        .parse()
        .map_err(|_| format!("{raw:?}: invalid CIDR network address"))?;
    let (network, is_v6, max_len) = match addr {
        IpAddr::V4(ip) => (ipv4_to_u128(ip), false, 32u8),
        IpAddr::V6(ip) => (ipv6_to_u128(ip), true, 128u8),
    };
    if prefix_len > max_len {
        return Err(format!(
            "{raw:?}: prefix length {prefix_len} exceeds {max_len} for this address family"
        ));
    }
    Ok(Rule::Cidr {
        network,
        prefix_len,
        is_v6,
    })
}

fn is_valid_hostname_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

fn is_valid_hostname(host: &str) -> bool {
    !host.is_empty() && host.split('.').all(is_valid_hostname_label)
}

impl Rule {
    fn compile(raw: &str) -> Result<Rule, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("empty rule".to_string());
        }

        if trimmed.contains('/') && !trimmed.contains("://") {
            return parse_cidr(trimmed);
        }

        let host = host_only(trimmed);

        if let Ok(ip) = host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
            return Ok(Rule::Ip(ip));
        }

        if let Some(suffix) = host.strip_prefix("*.") {
            if !is_valid_hostname(suffix) {
                return Err(format!("{raw:?}: invalid wildcard domain"));
            }
            return Ok(Rule::WildcardDomain(suffix.to_ascii_lowercase()));
        }

        if !is_valid_hostname(host) {
            return Err(format!("{raw:?}: not a valid IP, CIDR, or hostname"));
        }

        Ok(Rule::HostnameExact(host.to_ascii_lowercase()))
    }

    /// Does this rule cover `target`? `target` is itself first reduced to
    /// a bare host/IP the same way a rule is.
    fn matches(&self, target_host: &str, target_ip: Option<IpAddr>) -> bool {
        match self {
            Rule::Ip(rule_ip) => target_ip == Some(*rule_ip),
            Rule::Cidr {
                network,
                prefix_len,
                is_v6,
            } => match target_ip {
                Some(IpAddr::V4(ip)) if !is_v6 => {
                    cidr_contains(ipv4_to_u128(ip), *network, *prefix_len, 32)
                }
                Some(IpAddr::V6(ip)) if *is_v6 => {
                    cidr_contains(ipv6_to_u128(ip), *network, *prefix_len, 128)
                }
                _ => false,
            },
            // An exact hostname rule matches only that hostname: "example.com"
            // must not match "notexample.com" (README.md "Hostname matching").
            Rule::HostnameExact(rule_host) => target_host.eq_ignore_ascii_case(rule_host),
            // A wildcard rule matches subdomains, never the apex itself
            // (README.md "Wildcard domains").
            Rule::WildcardDomain(suffix) => {
                let target_lower = target_host.to_ascii_lowercase();
                target_lower != *suffix
                    && target_lower
                        .strip_suffix(suffix.as_str())
                        .map(|rest| rest.ends_with('.'))
                        .unwrap_or(false)
            }
        }
    }
}

fn cidr_contains(addr: u128, network: u128, prefix_len: u8, max_len: u8) -> bool {
    if prefix_len == 0 {
        return true;
    }
    let shift = max_len - prefix_len;
    (addr >> shift) == (network >> shift)
}

/// The compiled, ready-to-evaluate form of [`ScopeConfig`]. Built once by
/// [`ScopeConfig::compile`] and reused for every target check.
#[derive(Debug, Clone)]
pub struct CompiledScope {
    allowed: Vec<Rule>,
    blocked: Vec<Rule>,
}

/// Why a target was allowed or denied. Kept distinct from a bare `bool` so
/// callers (and the audit log) can record a reason, per the fail-closed
/// requirement that a denial is always explainable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeDecision {
    Allowed,
    DeniedNotInScope,
    DeniedExplicitlyBlocked,
    DeniedUnparseable,
}

impl ScopeDecision {
    pub fn is_allowed(&self) -> bool {
        matches!(self, ScopeDecision::Allowed)
    }
}

impl ScopeConfig {
    /// Parses every configured rule. Fails closed: an engagement whose
    /// scope contains an unparseable or ambiguous rule does not partially
    /// start, it is a validation error (README.md "Fail-closed behavior").
    pub fn compile(&self) -> Result<CompiledScope, Vec<ValidationError>> {
        let mut errors = Vec::new();
        let compile_list = |raws: &[String], errors: &mut Vec<ValidationError>| -> Vec<Rule> {
            raws.iter()
                .filter_map(|raw| match Rule::compile(raw) {
                    Ok(rule) => Some(rule),
                    Err(message) => {
                        errors.push(ValidationError(format!("scope: {message}")));
                        None
                    }
                })
                .collect()
        };

        let allowed = compile_list(&self.allowed_targets, &mut errors);
        let blocked = compile_list(&self.blocked_targets, &mut errors);

        if self.allowed_targets.is_empty() {
            errors.push(ValidationError(
                "scope.allowed_targets: must not be empty (fail-closed: no implicit allow)".into(),
            ));
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(CompiledScope { allowed, blocked })
    }
}

impl CompiledScope {
    /// Evaluates one target. Blocked rules take precedence over broader
    /// allowed rules (README.md "Blocked targets").
    pub fn evaluate(&self, target: &str) -> ScopeDecision {
        let host = host_only(target.trim());
        if host.is_empty() {
            return ScopeDecision::DeniedUnparseable;
        }
        let bracket_stripped = host.trim_start_matches('[').trim_end_matches(']');
        let ip = bracket_stripped.parse::<IpAddr>().ok();
        let host_lower = bracket_stripped.to_ascii_lowercase();

        if self
            .blocked
            .iter()
            .any(|rule| rule.matches(&host_lower, ip))
        {
            return ScopeDecision::DeniedExplicitlyBlocked;
        }

        if self.allowed.iter().any(|rule| rule.matches(&host_lower, ip)) {
            return ScopeDecision::Allowed;
        }

        ScopeDecision::DeniedNotInScope
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(allowed: &[&str], blocked: &[&str]) -> CompiledScope {
        ScopeConfig {
            allowed_targets: allowed.iter().map(|s| s.to_string()).collect(),
            blocked_targets: blocked.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
        .compile()
        .expect("valid scope in test")
    }

    #[test]
    fn blocked_host_inside_allowed_cidr_is_denied() {
        let s = scope(&["192.168.1.0/24"], &["192.168.1.50"]);
        assert_eq!(s.evaluate("192.168.1.10"), ScopeDecision::Allowed);
        assert_eq!(
            s.evaluate("192.168.1.50"),
            ScopeDecision::DeniedExplicitlyBlocked
        );
    }

    #[test]
    fn exact_hostname_does_not_match_a_similar_suffix() {
        let s = scope(&["example.com"], &[]);
        assert_eq!(s.evaluate("example.com"), ScopeDecision::Allowed);
        assert_eq!(
            s.evaluate("notexample.com"),
            ScopeDecision::DeniedNotInScope
        );
    }

    #[test]
    fn wildcard_domain_matches_subdomains_not_the_apex() {
        let s = scope(&["*.example.com"], &[]);
        assert_eq!(s.evaluate("api.example.com"), ScopeDecision::Allowed);
        assert_eq!(
            s.evaluate("example.com"),
            ScopeDecision::DeniedNotInScope
        );
    }

    #[test]
    fn url_and_port_are_reduced_to_a_bare_host() {
        let s = scope(&["localhost"], &[]);
        assert_eq!(s.evaluate("http://localhost"), ScopeDecision::Allowed);
        assert_eq!(s.evaluate("localhost:8080"), ScopeDecision::Allowed);
    }

    #[test]
    fn empty_allowed_targets_fails_closed_at_compile_time() {
        let errors = ScopeConfig::default().compile().expect_err("empty scope");
        assert!(errors.iter().any(|e| e.0.contains("allowed_targets")));
    }

    #[test]
    fn malformed_cidr_fails_closed_at_compile_time() {
        let errors = ScopeConfig {
            allowed_targets: vec!["10.0.0.0/999".to_string()],
            ..Default::default()
        }
        .compile()
        .expect_err("invalid prefix length");
        assert!(!errors.is_empty());
    }
}