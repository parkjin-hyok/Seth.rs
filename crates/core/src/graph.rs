//! Dual-graph invariants: the pure data types and containment/dedup rules
//! shared by the asset graph and the exploration graph.
//!
//! See DESIGN.md §1 and README.md "State Model: The Dual Graphs". No
//! database I/O lives here (that's `seth-storage`, against the schema in
//! `crates/storage/migrations/0001_dual_graph.sql`) - this module is the
//! invariants every layer on top of that schema must uphold.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Asset-graph node kinds, in containment order (root_domain -> subdomain
/// -> ip -> service -> app -> endpoint). Mirrors the `asset_kind` Postgres
/// enum in `0001_dual_graph.sql`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    RootDomain,
    Subdomain,
    Ip,
    Service,
    App,
    Endpoint,
}

impl AssetKind {
    /// This kind's position in the containment chain. A parent asset must
    /// have a strictly lower rank than its child (README.md "Containment").
    fn rank(self) -> u8 {
        match self {
            AssetKind::RootDomain => 0,
            AssetKind::Subdomain => 1,
            AssetKind::Ip => 2,
            AssetKind::Service => 3,
            AssetKind::App => 4,
            AssetKind::Endpoint => 5,
        }
    }

    /// Whether `self` may be the direct child of `parent` in the
    /// containment chain. A root domain has no parent.
    pub fn may_be_child_of(self, parent: AssetKind) -> bool {
        parent.rank() < self.rank()
    }
}

/// Exploration-graph node kinds (README.md "Node kinds").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExplorationKind {
    Goal,
    Intent,
    Fact,
    Finding,
    Hint,
}

/// Exploration-graph edge kinds (README.md "Edge kinds").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Spawns,
    DerivedFrom,
    Yields,
    Proves,
}

impl EdgeKind {
    /// The exploration-kind invariants each edge kind is expected to
    /// connect, read as (source, destination). Not exhaustive by Postgres
    /// constraint (the schema stores kinds and edges as separate enums
    /// with no cross-check), so callers that need this enforced call
    /// [`EdgeKind::is_valid_between`] explicitly rather than relying on
    /// the database to reject a mismatched edge.
    fn valid_endpoints(self) -> &'static [(ExplorationKind, ExplorationKind)] {
        use ExplorationKind::*;
        match self {
            // A goal spawns intents; an intent can spawn a follow-up intent.
            EdgeKind::Spawns => &[(Goal, Intent), (Intent, Intent)],
            // A fact or finding is derived from the intent that produced it.
            EdgeKind::DerivedFrom => &[(Fact, Intent), (Finding, Intent), (Hint, Intent)],
            // An intent yields facts, findings, or hints.
            EdgeKind::Yields => &[(Intent, Fact), (Intent, Finding), (Intent, Hint)],
            // A finding proves a goal.
            EdgeKind::Proves => &[(Finding, Goal)],
        }
    }

    pub fn is_valid_between(self, src: ExplorationKind, dst: ExplorationKind) -> bool {
        self.valid_endpoints().contains(&(src, dst))
    }
}

/// One asset-graph node, as the invariants in this module see it (no
/// database row id/timestamps - those belong to `seth-storage`'s own
/// row type, which wraps this).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub id: Uuid,
    pub company_id: Uuid,
    pub kind: AssetKind,
    pub value: String,
    pub dedup_key: String,
    pub parent_id: Option<Uuid>,
}

/// An error returned when an asset or edge would violate a dual-graph
/// invariant - never silently dropped or coerced, per the same
/// fail-closed spirit as scope and policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphInvariantError {
    #[error("asset {child_kind:?} cannot be a child of {parent_kind:?}")]
    InvalidContainment {
        child_kind: AssetKind,
        parent_kind: AssetKind,
    },
    #[error("edge {edge_kind:?} cannot connect {src_kind:?} to {dst_kind:?}")]
    InvalidEdge {
        edge_kind: EdgeKind,
        src_kind: ExplorationKind,
        dst_kind: ExplorationKind,
    },
    #[error("dedup_key must not be empty")]
    EmptyDedupKey,
}

/// Validates an asset against the containment and dedup invariants
/// (README.md "Deduplication", "Containment") before it is written.
/// `parent_kind` is `None` only for a root domain's own asset.
pub fn validate_asset(asset: &Asset, parent_kind: Option<AssetKind>) -> Result<(), GraphInvariantError> {
    if asset.dedup_key.trim().is_empty() {
        return Err(GraphInvariantError::EmptyDedupKey);
    }
    if let Some(parent_kind) = parent_kind {
        if !asset.kind.may_be_child_of(parent_kind) {
            return Err(GraphInvariantError::InvalidContainment {
                child_kind: asset.kind,
                parent_kind,
            });
        }
    }
    Ok(())
}

/// Validates one exploration edge against the kind pairings in
/// [`EdgeKind::is_valid_between`] before it is written.
pub fn validate_edge(
    edge_kind: EdgeKind,
    src_kind: ExplorationKind,
    dst_kind: ExplorationKind,
) -> Result<(), GraphInvariantError> {
    if edge_kind.is_valid_between(src_kind, dst_kind) {
        Ok(())
    } else {
        Err(GraphInvariantError::InvalidEdge {
            edge_kind,
            src_kind,
            dst_kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(kind: AssetKind) -> Asset {
        Asset {
            id: Uuid::new_v4(),
            company_id: Uuid::new_v4(),
            kind,
            value: "example".to_string(),
            dedup_key: "example-key".to_string(),
            parent_id: None,
        }
    }

    #[test]
    fn ip_may_be_a_child_of_subdomain_but_not_the_reverse() {
        assert!(AssetKind::Ip.may_be_child_of(AssetKind::Subdomain));
        assert!(!AssetKind::Subdomain.may_be_child_of(AssetKind::Ip));
    }

    #[test]
    fn invalid_containment_is_rejected() {
        let child = asset(AssetKind::RootDomain);
        let err = validate_asset(&child, Some(AssetKind::Ip)).expect_err("root under ip");
        assert_eq!(
            err,
            GraphInvariantError::InvalidContainment {
                child_kind: AssetKind::RootDomain,
                parent_kind: AssetKind::Ip,
            }
        );
    }

    #[test]
    fn empty_dedup_key_is_rejected() {
        let mut child = asset(AssetKind::Subdomain);
        child.dedup_key = "  ".to_string();
        assert_eq!(
            validate_asset(&child, Some(AssetKind::RootDomain)),
            Err(GraphInvariantError::EmptyDedupKey)
        );
    }

    #[test]
    fn finding_proves_goal_is_valid_but_not_the_reverse() {
        assert!(EdgeKind::Proves.is_valid_between(ExplorationKind::Finding, ExplorationKind::Goal));
        assert!(!EdgeKind::Proves.is_valid_between(ExplorationKind::Goal, ExplorationKind::Finding));
    }
}