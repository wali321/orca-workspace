use chrono::{DateTime, Duration, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::{WorkspaceDb, now_rfc3339};
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotQuotaStatus {
    pub window_requests: u32,
    pub quota_limit: u32,
    pub usage_pct: f32,
    pub warning_active: bool,
    pub circuit_open: bool,
    pub cooldown_until: Option<String>,
    pub remaining_cooldown_secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffortPresetRecord {
    pub id: String,
    pub label: String,
    pub planner_spec: String,
    pub executor_spec: String,
    pub live_model: Option<String>,
    pub live_thought_level: Option<String>,
    pub settings_overlay_json: String,
    pub is_builtin: bool,
    pub sort_order: i32,
}

impl WorkspaceDb {
    pub fn list_effort_presets(&self) -> Result<Vec<EffortPresetRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, label, planner_spec, executor_spec, live_model, live_thought_level, settings_overlay_json, is_builtin, sort_order
             FROM effort_presets ORDER BY sort_order ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(EffortPresetRecord {
                id: row.get(0)?,
                label: row.get(1)?,
                planner_spec: row.get(2)?,
                executor_spec: row.get(3)?,
                live_model: row.get(4)?,
                live_thought_level: row.get(5)?,
                settings_overlay_json: row.get(6)?,
                is_builtin: row.get::<_, i32>(7)? != 0,
                sort_order: row.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_copilot_quota_status(&self) -> Result<CopilotQuotaStatus> {
        let conn = self.lock_conn();
        let (window_requests, quota_limit, warning_threshold_pct, cooldown_until): (
            u32,
            u32,
            u32,
            Option<String>,
        ) = conn.query_row(
            "SELECT window_requests, quota_limit, warning_threshold_pct, cooldown_until
             FROM copilot_quota_state WHERE singleton_id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;

        let usage_pct = if quota_limit == 0 {
            0.0
        } else {
            (window_requests as f32 / quota_limit as f32) * 100.0
        };

        let remaining_cooldown_secs = cooldown_until
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| (dt.with_timezone(&Utc) - Utc::now()).num_seconds().max(0))
            .unwrap_or(0);

        Ok(CopilotQuotaStatus {
            window_requests,
            quota_limit,
            usage_pct,
            warning_active: usage_pct >= warning_threshold_pct as f32,
            circuit_open: remaining_cooldown_secs > 0,
            cooldown_until,
            remaining_cooldown_secs,
        })
    }

    pub fn record_copilot_dispatch(
        &self,
        worktree_id: Option<&str>,
        prompt_bytes: usize,
        model_id: Option<&str>,
    ) -> Result<CopilotQuotaStatus> {
        {
            let mut conn = self.lock_conn();
            let tx = conn.transaction()?;
            let now = now_rfc3339();
            tx.execute(
                "INSERT INTO copilot_quota_events (id, event_type, worktree_id, prompt_bytes, model_id, created_at)
                 VALUES (?1, 'dispatch', ?2, ?3, ?4, ?5)",
                params![Uuid::now_v7().to_string(), worktree_id, prompt_bytes as i64, model_id, now],
            )?;
            tx.execute(
                "UPDATE copilot_quota_state
                 SET window_requests = window_requests + 1, updated_at = ?1
                 WHERE singleton_id = 1",
                [now],
            )?;
            tx.commit()?;
        }
        self.get_copilot_quota_status()
    }

    pub fn record_copilot_rate_limit(
        &self,
        worktree_id: Option<&str>,
        retry_after_secs: i64,
        detail_json: &str,
    ) -> Result<CopilotQuotaStatus> {
        {
            let mut conn = self.lock_conn();
            let tx = conn.transaction()?;
            let now = Utc::now();
            let cooldown_until = (now + Duration::seconds(retry_after_secs.max(1))).to_rfc3339();
            let now_str = now.to_rfc3339();
            tx.execute(
                "INSERT INTO copilot_quota_events (id, event_type, worktree_id, retry_after_secs, cooldown_until, detail_json, created_at)
                 VALUES (?1, 'rate_limit_429', ?2, ?3, ?4, ?5, ?6)",
                params![
                    Uuid::now_v7().to_string(),
                    worktree_id,
                    retry_after_secs,
                    cooldown_until,
                    detail_json,
                    now_str
                ],
            )?;
            tx.execute(
                "UPDATE copilot_quota_state
                 SET cooldown_until = ?1, updated_at = ?2
                 WHERE singleton_id = 1",
                params![cooldown_until, now_str],
            )?;
            tx.commit()?;
        }
        self.get_copilot_quota_status()
    }
}
