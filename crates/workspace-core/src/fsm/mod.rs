use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{Result, WorkspaceError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabKind {
    AcpAgy,
    AcpCopilot,
    AcpClaude,
    AcpCursor,
    AcpCodex,
    AcpGemini,
    PtyShell,
}

impl TabKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TabKind::AcpAgy => "acp_agy",
            TabKind::AcpCopilot => "acp_copilot",
            TabKind::AcpClaude => "acp_claude",
            TabKind::AcpCursor => "acp_cursor",
            TabKind::AcpCodex => "acp_codex",
            TabKind::AcpGemini => "acp_gemini",
            TabKind::PtyShell => "pty_shell",
        }
    }

    pub fn from_db(s: &str) -> Result<Self> {
        match s {
            "acp_agy" => Ok(TabKind::AcpAgy),
            "acp_copilot" => Ok(TabKind::AcpCopilot),
            "acp_claude" => Ok(TabKind::AcpClaude),
            "acp_cursor" => Ok(TabKind::AcpCursor),
            "acp_codex" => Ok(TabKind::AcpCodex),
            "acp_gemini" => Ok(TabKind::AcpGemini),
            "pty_shell" => Ok(TabKind::PtyShell),
            other => Err(WorkspaceError::InvalidArgument(format!(
                "unknown tab kind: {other}"
            ))),
        }
    }
}

/// Explicit Tab/Worktree/PTY finite state machine.
/// `Tombstoned` is a strictly absorbing terminal state — no transition may leave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabState {
    Spawning,
    Running,
    Detached,
    Exited,
    Tombstoned,
}

impl TabState {
    pub fn as_str(&self) -> &'static str {
        match self {
            TabState::Spawning => "Spawning",
            TabState::Running => "Running",
            TabState::Detached => "Detached",
            TabState::Exited => "Exited",
            TabState::Tombstoned => "Tombstoned",
        }
    }

    pub fn from_db(s: &str) -> Result<Self> {
        match s {
            "Spawning" => Ok(TabState::Spawning),
            "Running" => Ok(TabState::Running),
            "Detached" => Ok(TabState::Detached),
            "Exited" => Ok(TabState::Exited),
            "Tombstoned" => Ok(TabState::Tombstoned),
            other => Err(WorkspaceError::InvalidArgument(format!(
                "unknown tab state: {other}"
            ))),
        }
    }

    /// Validate a state transition according to ARCHITECTURE.md §5.2.
    /// Closing to `Tombstoned` is valid and idempotent from EVERY state (including `Tombstoned`).
    pub fn can_transition_to(self, next: TabState) -> bool {
        match (self, next) {
            // Tombstoned is strictly absorbing; re-tombstoning is an idempotent no-op.
            (TabState::Tombstoned, TabState::Tombstoned) => true,
            (TabState::Tombstoned, _) => false,

            // Any live/exited state can close to Tombstoned.
            (_, TabState::Tombstoned) => true,

            // Normal lifecycle transitions.
            (TabState::Spawning, TabState::Running) => true,
            (TabState::Spawning, TabState::Exited) => true,
            (TabState::Running, TabState::Detached) => true,
            (TabState::Running, TabState::Exited) => true,
            (TabState::Detached, TabState::Running) => true,
            (TabState::Detached, TabState::Exited) => true,
            (TabState::Exited, TabState::Running) => true,
            (TabState::Exited, TabState::Spawning) => true,

            // Same-state no-ops
            (a, b) if a == b => true,
            _ => false,
        }
    }

    pub fn transition(self, next: TabState) -> Result<TabState> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(WorkspaceError::InvalidTransition {
                from: self.as_str().to_string(),
                to: next.as_str().to_string(),
                reason: if self == TabState::Tombstoned {
                    "Tombstoned is an absorbing terminal state".to_string()
                } else {
                    "transition not permitted by Tab FSM".to_string()
                },
            })
        }
    }
}

/// Composite incarnation handle protecting against Windows PID reuse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncarnationHandle {
    pub session_id: Uuid,
    pub pid: u32,
    pub start_time_100ns: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorktreeStatus {
    Active,
    MissingOnDisk,
    Tombstoned,
}

impl WorktreeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            WorktreeStatus::Active => "Active",
            WorktreeStatus::MissingOnDisk => "MissingOnDisk",
            WorktreeStatus::Tombstoned => "Tombstoned",
        }
    }

    pub fn from_db(s: &str) -> Result<Self> {
        match s {
            "Active" => Ok(WorktreeStatus::Active),
            "MissingOnDisk" => Ok(WorktreeStatus::MissingOnDisk),
            "Tombstoned" => Ok(WorktreeStatus::Tombstoned),
            other => Err(WorkspaceError::InvalidArgument(format!(
                "unknown worktree status: {other}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tombstoned_is_strictly_absorbing() {
        assert!(TabState::Tombstoned.can_transition_to(TabState::Tombstoned));
        assert!(!TabState::Tombstoned.can_transition_to(TabState::Spawning));
        assert!(!TabState::Tombstoned.can_transition_to(TabState::Running));
        assert!(!TabState::Tombstoned.can_transition_to(TabState::Detached));
        assert!(!TabState::Tombstoned.can_transition_to(TabState::Exited));
        assert!(TabState::Tombstoned.transition(TabState::Running).is_err());
    }

    #[test]
    fn every_state_can_close_idempotently() {
        for state in [
            TabState::Spawning,
            TabState::Running,
            TabState::Detached,
            TabState::Exited,
            TabState::Tombstoned,
        ] {
            assert_eq!(
                state.transition(TabState::Tombstoned).unwrap(),
                TabState::Tombstoned
            );
        }
    }
}
