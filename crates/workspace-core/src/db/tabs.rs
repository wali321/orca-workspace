use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::{WorkspaceDb, now_rfc3339};
use crate::error::Result;
use crate::fsm::{IncarnationHandle, TabKind, TabState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabRecord {
    pub id: String,
    pub worktree_id: String,
    pub kind: TabKind,
    pub title: String,
    pub state: TabState,
    pub incarnation: Option<IncarnationHandle>,
    pub exit_code: Option<i32>,
    pub tombstoned_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl WorkspaceDb {
    pub fn create_tab(
        &self,
        tab_id: &str,
        worktree_id: &str,
        kind: TabKind,
        title: &str,
    ) -> Result<TabRecord> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        conn.execute(
            "INSERT INTO tabs (id, worktree_id, kind, title, state, incarnation_pid, incarnation_start_time_100ns, exit_code, tombstoned_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'Spawning', NULL, NULL, NULL, NULL, ?5, ?6)",
            params![tab_id, worktree_id, kind.as_str(), title, now, now],
        )?;
        Ok(TabRecord {
            id: tab_id.to_string(),
            worktree_id: worktree_id.to_string(),
            kind,
            title: title.to_string(),
            state: TabState::Spawning,
            incarnation: None,
            exit_code: None,
            tombstoned_at: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn bind_tab_incarnation(
        &self,
        tab_id: &str,
        incarnation: &IncarnationHandle,
    ) -> Result<Option<TabRecord>> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        // Guard: NEVER transition a Tombstoned tab back to Running.
        let changed = conn.execute(
            "UPDATE tabs
             SET state = 'Running',
                 incarnation_pid = ?1,
                 incarnation_start_time_100ns = ?2,
                 exit_code = NULL,
                 updated_at = ?3
             WHERE id = ?4 AND state != 'Tombstoned' AND tombstoned_at IS NULL",
            params![
                incarnation.pid as i64,
                incarnation.start_time_100ns as i64,
                now,
                tab_id
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_tab(tab_id)
    }

    /// Record natural process exit only if the tab is not Tombstoned and matches incarnation.
    pub fn mark_tab_exited(
        &self,
        tab_id: &str,
        incarnation: Option<&IncarnationHandle>,
        exit_code: Option<i32>,
    ) -> Result<bool> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        let changed = match incarnation {
            Some(inc) => conn.execute(
                "UPDATE tabs
                 SET state = 'Exited', exit_code = ?1, updated_at = ?2
                 WHERE id = ?3
                   AND state != 'Tombstoned'
                   AND tombstoned_at IS NULL
                   AND (incarnation_pid IS NULL OR (incarnation_pid = ?4 AND incarnation_start_time_100ns = ?5))",
                params![
                    exit_code,
                    now,
                    tab_id,
                    inc.pid as i64,
                    inc.start_time_100ns as i64
                ],
            )?,
            None => conn.execute(
                "UPDATE tabs
                 SET state = 'Exited', exit_code = ?1, updated_at = ?2
                 WHERE id = ?3 AND state != 'Tombstoned' AND tombstoned_at IS NULL",
                params![exit_code, now, tab_id],
            )?,
        };
        Ok(changed > 0)
    }

    pub fn transition_tab_state(&self, tab_id: &str, next: TabState) -> Result<Option<TabRecord>> {
        let Some(current) = self.get_tab(tab_id)? else {
            return Ok(None);
        };
        let validated = current.state.transition(next)?;
        if validated == TabState::Tombstoned {
            self.tombstone_tab_idempotent(tab_id)?;
            return self.get_tab(tab_id);
        }
        let conn = self.lock_conn();
        let now = now_rfc3339();
        conn.execute(
            "UPDATE tabs SET state = ?1, updated_at = ?2
             WHERE id = ?3 AND state != 'Tombstoned' AND tombstoned_at IS NULL",
            params![validated.as_str(), now, tab_id],
        )?;
        drop(conn);
        self.get_tab(tab_id)
    }

    /// Strictly idempotent durable tombstone write.
    /// Always returns `Ok(())` even if the tab does not exist or is already Tombstoned.
    pub fn tombstone_tab_idempotent(&self, tab_id: &str) -> Result<()> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        conn.execute(
            "UPDATE tabs
             SET state = 'Tombstoned',
                 tombstoned_at = COALESCE(tombstoned_at, ?1),
                 updated_at = ?1
             WHERE id = ?2",
            params![now, tab_id],
        )?;
        Ok(())
    }

    /// Lists only live (non-tombstoned) tabs for a worktree — guarantees zero ghost tabs.
    pub fn list_live_tabs(&self, worktree_id: &str) -> Result<Vec<TabRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, worktree_id, kind, title, state, incarnation_pid, incarnation_start_time_100ns, exit_code, tombstoned_at, created_at, updated_at
             FROM tabs
             WHERE worktree_id = ?1 AND tombstoned_at IS NULL AND state != 'Tombstoned'
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([worktree_id], map_tab_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_tab(&self, tab_id: &str) -> Result<Option<TabRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, worktree_id, kind, title, state, incarnation_pid, incarnation_start_time_100ns, exit_code, tombstoned_at, created_at, updated_at
             FROM tabs WHERE id = ?1",
            [tab_id],
            map_tab_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// On startup, reconcile any pre-crash `Spawning` or `Running` tabs to `Exited`
    /// while leaving `Tombstoned` rows permanently excluded.
    pub fn reconcile_stale_tabs_on_startup(&self) -> Result<usize> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        let updated = conn.execute(
            "UPDATE tabs
             SET state = 'Exited', updated_at = ?1
             WHERE state IN ('Spawning', 'Running', 'Detached') AND tombstoned_at IS NULL",
            [now],
        )?;
        Ok(updated)
    }
}

fn map_tab_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TabRecord> {
    let id: String = row.get(0)?;
    let kind_str: String = row.get(2)?;
    let state_str: String = row.get(4)?;
    let pid: Option<i64> = row.get(5)?;
    let start_time: Option<i64> = row.get(6)?;

    let incarnation = match (pid, start_time, Uuid::parse_str(&id).ok()) {
        (Some(p), Some(st), Some(session_id)) => Some(IncarnationHandle {
            session_id,
            pid: p as u32,
            start_time_100ns: st as u64,
        }),
        _ => None,
    };

    Ok(TabRecord {
        id,
        worktree_id: row.get(1)?,
        kind: TabKind::from_db(&kind_str).unwrap_or(TabKind::PtyShell),
        title: row.get(3)?,
        state: TabState::from_db(&state_str).unwrap_or(TabState::Exited),
        incarnation,
        exit_code: row.get(7)?,
        tombstoned_at: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}
