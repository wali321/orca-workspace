use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::db::WorkspaceDb;
use crate::fsm::{TabKind, TabState};

/// Provider classification for Agent Town visualization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTownProvider {
    Agy,
    Copilot,
    Claude,
    Cursor,
    Codex,
    Gemini,
    Pty,
}

/// Live activity state mapped directly from workspace-core FSM/ACP/PTY/Git/Review events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTownActivity {
    Planning,
    Coding,
    Terminal,
    GitWorktree,
    Testing,
    Reviewing,
    WaitingPermission,
    Cooldown429,
    Idle,
    Detached,
    Tombstoned,
}

/// Typed telemetry entity consumed by the 2D Agent Town Canvas visualizer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTownEntity {
    pub id: String,
    pub worktree_id: String,
    pub label: String,
    pub provider: AgentTownProvider,
    pub activity: AgentTownActivity,
    pub detail: String,
}

#[derive(Debug, Clone)]
struct LiveActivityOverride {
    activity: AgentTownActivity,
    detail: String,
    updated_at: Instant,
    sticky: bool,
}

const IDLE_DECAY_WINDOW: Duration = Duration::from_secs(5);

/// Lightweight, lock-minimal telemetry aggregator for the Agent Town visualizer.
/// Derives entity snapshots cleanly from SQLite tabs/worktrees/quota + short-lived
/// in-memory activity overrides (ACP turns, permissions, PTY bursts, Git ops).
#[derive(Clone)]
pub struct AgentTownTracker {
    db: WorkspaceDb,
    overrides: Arc<Mutex<HashMap<String, LiveActivityOverride>>>,
    version: Arc<std::sync::atomic::AtomicU64>,
}

impl AgentTownTracker {
    pub fn new(db: WorkspaceDb) -> Self {
        Self {
            db,
            overrides: Arc::new(Mutex::new(HashMap::new())),
            version: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        }
    }

    pub fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Records a transient activity (e.g. PTY burst, coding turn, git op) that decays
    /// to `Idle` after 5 seconds of inactivity unless marked `sticky` (e.g. `WaitingPermission`).
    pub fn report_activity(
        &self,
        tab_id: &str,
        activity: AgentTownActivity,
        detail: impl Into<String>,
        sticky: bool,
    ) {
        let mut map = self.overrides.lock().expect("town overrides poisoned");
        map.insert(
            tab_id.to_string(),
            LiveActivityOverride {
                activity,
                detail: detail.into(),
                updated_at: Instant::now(),
                sticky,
            },
        );
        self.version
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Detects test commands (`cargo test`, `pytest`, `node --test`, `pnpm test`) in PTY input.
    pub fn report_pty_input(&self, tab_id: &str, input: &[u8]) {
        let lower = String::from_utf8_lossy(input).to_ascii_lowercase();
        if lower.contains("cargo test")
            || lower.contains("pytest")
            || lower.contains("node --test")
            || lower.contains("pnpm test")
        {
            self.report_activity(tab_id, AgentTownActivity::Testing, "Running test suite", false);
        } else if !lower.trim().is_empty() {
            self.report_activity(tab_id, AgentTownActivity::Terminal, "Shell command", false);
        }
    }

    pub fn report_pty_output_burst(&self, tab_id: &str) {
        let mut map = self.overrides.lock().expect("town overrides poisoned");
        let now = Instant::now();
        // Preserve `Testing` label if recently started within 15s; otherwise mark `Terminal`.
        if let Some(existing) = map.get_mut(tab_id) {
            if existing.activity == AgentTownActivity::Testing
                && now.duration_since(existing.updated_at) < Duration::from_secs(15)
            {
                existing.updated_at = now;
                return;
            }
        }
        map.insert(
            tab_id.to_string(),
            LiveActivityOverride {
                activity: AgentTownActivity::Terminal,
                detail: "ConPTY output".into(),
                updated_at: now,
                sticky: false,
            },
        );
        self.version
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn clear_override(&self, tab_id: &str) {
        let mut map = self.overrides.lock().expect("town overrides poisoned");
        if map.remove(tab_id).is_some() {
            self.version
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Builds a consistent snapshot of all active/recent entities across all registered repos.
    pub fn snapshot(&self) -> Vec<AgentTownEntity> {
        let now = Instant::now();
        let quota_circuit_open = self
            .db
            .get_copilot_quota_status()
            .map(|q| q.circuit_open)
            .unwrap_or(false);

        let overrides = self
            .overrides
            .lock()
            .expect("town overrides poisoned")
            .clone();

        let mut entities = Vec::new();
        let Ok(repos) = self.db.list_repos() else {
            return entities;
        };

        for repo in repos {
            let Ok(worktrees) = self.db.list_active_worktrees(&repo.id) else {
                continue;
            };
            for wt in worktrees {
                let has_open_annotations = self
                    .db
                    .list_annotations(&wt.id)
                    .map(|anns| anns.iter().any(|a| !a.resolved))
                    .unwrap_or(false);

                let Ok(tabs) = self.db.list_live_tabs(&wt.id) else {
                    continue;
                };

                for tab in tabs {
                    let provider = match tab.kind {
                        TabKind::AcpAgy => AgentTownProvider::Agy,
                        TabKind::AcpCopilot => AgentTownProvider::Copilot,
                        TabKind::AcpClaude => AgentTownProvider::Claude,
                        TabKind::AcpCursor => AgentTownProvider::Cursor,
                        TabKind::AcpCodex => AgentTownProvider::Codex,
                        TabKind::AcpGemini => AgentTownProvider::Gemini,
                        TabKind::PtyShell => AgentTownProvider::Pty,
                    };

                    let (activity, detail) = match tab.state {
                        TabState::Tombstoned => {
                            (AgentTownActivity::Tombstoned, "Closing tab".to_string())
                        }
                        TabState::Detached | TabState::Exited => {
                            (AgentTownActivity::Detached, "Detached".to_string())
                        }
                        TabState::Spawning => {
                            let label = match provider {
                                AgentTownProvider::Agy => "Booting agy",
                                AgentTownProvider::Copilot => "Booting copilot",
                                AgentTownProvider::Claude => "Booting claude",
                                AgentTownProvider::Cursor => "Booting cursor",
                                AgentTownProvider::Codex => "Booting codex",
                                AgentTownProvider::Gemini => "Booting gemini",
                                AgentTownProvider::Pty => "Opening ConPTY",
                            };
                            (
                                match provider {
                                    AgentTownProvider::Pty => AgentTownActivity::Terminal,
                                    _ => AgentTownActivity::Planning,
                                },
                                label.to_string(),
                            )
                        }
                        TabState::Running => {
                            if provider == AgentTownProvider::Copilot && quota_circuit_open {
                                (
                                    AgentTownActivity::Cooldown429,
                                    "429 cooldown".to_string(),
                                )
                            } else if let Some(ov) = overrides.get(&tab.id) {
                                if ov.sticky || now.duration_since(ov.updated_at) <= IDLE_DECAY_WINDOW
                                {
                                    (ov.activity, ov.detail.clone())
                                } else if has_open_annotations {
                                    (AgentTownActivity::Reviewing, "Diff annotations".to_string())
                                } else {
                                    (AgentTownActivity::Idle, "Coffee break".to_string())
                                }
                            } else if has_open_annotations {
                                (AgentTownActivity::Reviewing, "Diff annotations".to_string())
                            } else {
                                (AgentTownActivity::Idle, "Coffee break".to_string())
                            }
                        }
                    };

                    entities.push(AgentTownEntity {
                        id: tab.id,
                        worktree_id: wt.id.clone(),
                        label: if wt.branch.is_empty() {
                            tab.title
                        } else {
                            wt.branch.clone()
                        },
                        provider,
                        activity,
                        detail,
                    });
                }
            }
        }

        entities
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_live_activities_and_429_cooldown_cleanly() {
        let db = WorkspaceDb::open_in_memory().unwrap();
        let repo = db.upsert_repo(r"C:\repo", "demo", "main").unwrap();
        let wt = db
            .upsert_worktree(&repo.id, "feat/town", "abc123", r"C:\repo-wt", false, true)
            .unwrap();
        let agy_tab = db
            .create_tab("tab-agy", &wt.id, TabKind::AcpAgy, "Antigravity")
            .unwrap();
        let cop_tab = db
            .create_tab("tab-cop", &wt.id, TabKind::AcpCopilot, "Copilot")
            .unwrap();
        db.transition_tab_state(&agy_tab.id, TabState::Running).unwrap();
        db.transition_tab_state(&cop_tab.id, TabState::Running).unwrap();

        let tracker = AgentTownTracker::new(db.clone());
        tracker.report_activity(&agy_tab.id, AgentTownActivity::WaitingPermission, "Needs permission", true);
        db.record_copilot_rate_limit(Some(&wt.id), 60, "{}").unwrap();

        let snap = tracker.snapshot();
        assert_eq!(snap.len(), 2);
        let agy = snap.iter().find(|e| e.id == "tab-agy").unwrap();
        let cop = snap.iter().find(|e| e.id == "tab-cop").unwrap();
        assert_eq!(agy.activity, AgentTownActivity::WaitingPermission);
        assert_eq!(cop.activity, AgentTownActivity::Cooldown429);
    }
}
