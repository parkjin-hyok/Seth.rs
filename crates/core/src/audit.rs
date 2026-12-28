//! Append-only, fsync'd audit log for policy and approval decisions.
//!
//! See README.md "Audit trail". This is deliberately synchronous: it is
//! the one piece of I/O that lives in `seth-core` (DESIGN.md §1), and the
//! engine layer is expected to own a single writer task/thread serializing
//! calls into it rather than this module managing its own concurrency.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::approval::Decider;

/// One durable audit record: the requested action, the policy context
/// that governed it, the approval challenge and decision (if any), and
/// the resulting execution outcome (README.md "Audit trail").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRecord {
    pub id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub engagement: String,
    pub agent: String,
    pub action: String,
    pub target: Option<String>,
    pub decision: AuditDecision,
    pub decider: Option<Decider>,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditDecision {
    Allowed,
    DeniedScope,
    DeniedForbidden,
    DeniedApproval,
    ApprovalGranted,
    ApprovalDenied,
}

impl AuditRecord {
    pub fn new(
        engagement: impl Into<String>,
        agent: impl Into<String>,
        action: impl Into<String>,
        decision: AuditDecision,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            engagement: engagement.into(),
            agent: agent.into(),
            action: action.into(),
            target: None,
            decision,
            decider: None,
            reason: reason.into(),
        }
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_decider(mut self, decider: Decider) -> Self {
        self.decider = Some(decider);
        self
    }
}

/// An append-only JSONL audit log. Every `record` call opens, appends,
/// and fsyncs in one go - this module makes no concurrency claims of its
/// own, so a caller driving it from multiple tasks must serialize calls
/// (a single writer task, or a mutex around one `AuditLog`).
pub struct AuditLog {
    path: std::path::PathBuf,
}

impl AuditLog {
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Appends one record as a single JSON line and fsyncs before
    /// returning, so a crash immediately after this call cannot lose the
    /// record (README.md: "append-only, fsync'd JSONL audit log").
    pub fn record(&self, record: &AuditRecord) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file: File = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut line = serde_json::to_string(record)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        line.push('\n');
        file.write_all(line.as_bytes())?;
        file.sync_all()?;
        Ok(())
    }

    /// Reads every record currently in the log, in append order. Intended
    /// for tests and offline inspection, not the hot path.
    pub fn read_all(&self) -> io::Result<Vec<AuditRecord>> {
        if !Path::new(&self.path).exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&self.path)?;
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                serde_json::from_str(line)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_in_append_order() {
        let dir = std::env::temp_dir().join(format!("seth-audit-test-{}", Uuid::new_v4()));
        let log = AuditLog::new(dir.join("audit.jsonl"));

        log.record(&AuditRecord::new(
            "eng-1",
            "worker",
            "scan_target",
            AuditDecision::Allowed,
            "in scope",
        ))
        .expect("first record");
        log.record(
            &AuditRecord::new(
                "eng-1",
                "worker",
                "scan_target",
                AuditDecision::ApprovalGranted,
                "operator approved",
            )
            .with_decider(Decider::Human),
        )
        .expect("second record");

        let records = log.read_all().expect("read back");
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].decision, AuditDecision::Allowed);
        assert_eq!(records[1].decider, Some(Decider::Human));

        std::fs::remove_dir_all(&dir).ok();
    }
}