use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::acp::protocol::{AcpConfigOption, AcpSessionRecord, AgentProvider};
use crate::db::{WorkspaceDb, now_rfc3339};
use crate::error::Result;

impl WorkspaceDb {
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_acp_session(
        &self,
        tab_id: &str,
        worktree_id: &str,
        provider: AgentProvider,
        remote_session_id: Option<&str>,
        model_id: Option<&str>,
        thought_level: Option<&str>,
        effort_preset_id: Option<&str>,
        overlay_path: Option<&str>,
        config_options: &[AcpConfigOption],
    ) -> Result<AcpSessionRecord> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        let id = Uuid::now_v7().to_string();
        let config_json = serde_json::to_string(config_options)?;

        conn.execute(
            "INSERT INTO acp_sessions
             (id, tab_id, worktree_id, provider, remote_session_id, model_id, thought_level, effort_preset_id, overlay_path, config_options_json, last_turn_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, ?11)
             ON CONFLICT(tab_id) DO UPDATE SET
               remote_session_id = COALESCE(excluded.remote_session_id, acp_sessions.remote_session_id),
               model_id = COALESCE(excluded.model_id, acp_sessions.model_id),
               thought_level = COALESCE(excluded.thought_level, acp_sessions.thought_level),
               effort_preset_id = COALESCE(excluded.effort_preset_id, acp_sessions.effort_preset_id),
               overlay_path = COALESCE(excluded.overlay_path, acp_sessions.overlay_path),
               config_options_json = excluded.config_options_json,
               updated_at = excluded.updated_at",
            params![
                id,
                tab_id,
                worktree_id,
                provider.as_str(),
                remote_session_id,
                model_id,
                thought_level,
                effort_preset_id,
                overlay_path,
                config_json,
                now
            ],
        )?;

        drop(conn);
        Ok(self
            .get_acp_session_by_tab(tab_id)?
            .expect("upserted acp_session must exist"))
    }

    pub fn get_acp_session_by_tab(&self, tab_id: &str) -> Result<Option<AcpSessionRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, tab_id, worktree_id, provider, remote_session_id, model_id, thought_level, effort_preset_id, overlay_path, config_options_json
             FROM acp_sessions WHERE tab_id = ?1",
            [tab_id],
            |row| {
                let provider_str: String = row.get(3)?;
                let provider = if provider_str == "copilot" {
                    AgentProvider::Copilot
                } else {
                    AgentProvider::Agy
                };
                let config_json: String = row.get(9)?;
                let config_options: Vec<AcpConfigOption> =
                    serde_json::from_str(&config_json).unwrap_or_default();
                Ok(AcpSessionRecord {
                    id: row.get(0)?,
                    tab_id: row.get(1)?,
                    worktree_id: row.get(2)?,
                    provider,
                    remote_session_id: row.get(4)?,
                    model_id: row.get(5)?,
                    thought_level: row.get(6)?,
                    effort_preset_id: row.get(7)?,
                    overlay_path: row.get(8)?,
                    config_options,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }
}
