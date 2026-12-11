use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::{WorkspaceDb, now_rfc3339};
use crate::error::{Result, WorkspaceError};
use crate::fsm::WorktreeStatus;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoRecord {
    pub id: String,
    pub canonical_path: String,
    pub display_name: String,
    pub default_branch: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRecord {
    pub id: String,
    pub repo_id: String,
    pub branch: String,
    pub head_sha: String,
    pub canonical_path: String,
    pub is_main: bool,
    pub is_locked: bool,
    pub status: WorktreeStatus,
    pub tombstoned_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl WorkspaceDb {
    pub fn upsert_repo(
        &self,
        canonical_path: &str,
        display_name: &str,
        default_branch: &str,
    ) -> Result<RepoRecord> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        if let Some(existing) = conn
            .query_row(
                "SELECT id, canonical_path, display_name, default_branch, created_at, updated_at
                 FROM repositories WHERE canonical_path = ?1",
                [canonical_path],
                map_repo_row,
            )
            .optional()?
        {
            conn.execute(
                "UPDATE repositories SET display_name = ?1, default_branch = ?2, updated_at = ?3 WHERE id = ?4",
                params![display_name, default_branch, now, existing.id],
            )?;
            return Ok(RepoRecord {
                display_name: display_name.to_string(),
                default_branch: default_branch.to_string(),
                updated_at: now,
                ..existing
            });
        }

        let id = Uuid::now_v7().to_string();
        conn.execute(
            "INSERT INTO repositories (id, canonical_path, display_name, default_branch, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, canonical_path, display_name, default_branch, now, now],
        )?;

        Ok(RepoRecord {
            id,
            canonical_path: canonical_path.to_string(),
            display_name: display_name.to_string(),
            default_branch: default_branch.to_string(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn list_repos(&self) -> Result<Vec<RepoRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, canonical_path, display_name, default_branch, created_at, updated_at
             FROM repositories ORDER BY display_name ASC",
        )?;
        let rows = stmt.query_map([], map_repo_row)?;
        let mut repos = Vec::new();
        for row in rows {
            repos.push(row?);
        }
        Ok(repos)
    }

    pub fn get_repo(&self, repo_id: &str) -> Result<RepoRecord> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, canonical_path, display_name, default_branch, created_at, updated_at
             FROM repositories WHERE id = ?1",
            [repo_id],
            map_repo_row,
        )
        .optional()?
        .ok_or_else(|| WorkspaceError::NotFound(format!("repository {repo_id}")))
    }

    pub fn upsert_worktree(
        &self,
        repo_id: &str,
        branch: &str,
        head_sha: &str,
        canonical_path: &str,
        is_main: bool,
        is_locked: bool,
    ) -> Result<WorktreeRecord> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        if let Some(existing) = conn
            .query_row(
                "SELECT id, repo_id, branch, head_sha, canonical_path, is_main, is_locked, status, tombstoned_at, created_at, updated_at
                 FROM worktrees WHERE canonical_path = ?1",
                [canonical_path],
                map_worktree_row,
            )
            .optional()?
        {
            // Never resurrect a tombstoned worktree automatically on passive sync
            if existing.tombstoned_at.is_some() || existing.status == WorktreeStatus::Tombstoned {
                return Ok(existing);
            }
            conn.execute(
                "UPDATE worktrees
                 SET branch = ?1, head_sha = ?2, is_main = ?3, is_locked = ?4, status = 'Active', updated_at = ?5
                 WHERE id = ?6",
                params![branch, head_sha, is_main as i32, is_locked as i32, now, existing.id],
            )?;
            return Ok(WorktreeRecord {
                branch: branch.to_string(),
                head_sha: head_sha.to_string(),
                is_main,
                is_locked,
                status: WorktreeStatus::Active,
                updated_at: now,
                ..existing
            });
        }

        let id = Uuid::now_v7().to_string();
        conn.execute(
            "INSERT INTO worktrees (id, repo_id, branch, head_sha, canonical_path, is_main, is_locked, status, tombstoned_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'Active', NULL, ?8, ?9)",
            params![
                id,
                repo_id,
                branch,
                head_sha,
                canonical_path,
                is_main as i32,
                is_locked as i32,
                now,
                now
            ],
        )?;

        Ok(WorktreeRecord {
            id,
            repo_id: repo_id.to_string(),
            branch: branch.to_string(),
            head_sha: head_sha.to_string(),
            canonical_path: canonical_path.to_string(),
            is_main,
            is_locked,
            status: WorktreeStatus::Active,
            tombstoned_at: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists only live (non-tombstoned) worktrees for a repository.
    pub fn list_active_worktrees(&self, repo_id: &str) -> Result<Vec<WorktreeRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, repo_id, branch, head_sha, canonical_path, is_main, is_locked, status, tombstoned_at, created_at, updated_at
             FROM worktrees
             WHERE repo_id = ?1 AND tombstoned_at IS NULL AND status != 'Tombstoned'
             ORDER BY is_main DESC, branch ASC",
        )?;
        let rows = stmt.query_map([repo_id], map_worktree_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_worktree(&self, worktree_id: &str) -> Result<Option<WorktreeRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, repo_id, branch, head_sha, canonical_path, is_main, is_locked, status, tombstoned_at, created_at, updated_at
             FROM worktrees WHERE id = ?1",
            [worktree_id],
            map_worktree_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Idempotently tombstones a worktree and ALL of its child tabs in one WAL transaction.
    /// Returns the IDs of any tabs that were tombstoned so callers can terminate their Job Objects.
    /// Succeeds with `Ok(vec)` even if the worktree does not exist or was already tombstoned.
    pub fn tombstone_worktree_idempotent(&self, worktree_id: &str) -> Result<Vec<String>> {
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let now = now_rfc3339();

        let mut tab_ids = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT id FROM tabs WHERE worktree_id = ?1 AND tombstoned_at IS NULL",
            )?;
            let rows = stmt.query_map([worktree_id], |r| r.get::<_, String>(0))?;
            for row in rows {
                tab_ids.push(row?);
            }
        }

        tx.execute(
            "UPDATE tabs
             SET state = 'Tombstoned',
                 tombstoned_at = COALESCE(tombstoned_at, ?1),
                 updated_at = ?1
             WHERE worktree_id = ?2",
            params![now, worktree_id],
        )?;

        tx.execute(
            "UPDATE worktrees
             SET status = 'Tombstoned',
                 tombstoned_at = COALESCE(tombstoned_at, ?1),
                 updated_at = ?1
             WHERE id = ?2",
            params![now, worktree_id],
        )?;

        tx.commit()?;
        Ok(tab_ids)
    }
}

fn map_repo_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RepoRecord> {
    Ok(RepoRecord {
        id: row.get(0)?,
        canonical_path: row.get(1)?,
        display_name: row.get(2)?,
        default_branch: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

fn map_worktree_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorktreeRecord> {
    let status_str: String = row.get(7)?;
    let status = WorktreeStatus::from_db(&status_str).unwrap_or(WorktreeStatus::Active);
    Ok(WorktreeRecord {
        id: row.get(0)?,
        repo_id: row.get(1)?,
        branch: row.get(2)?,
        head_sha: row.get(3)?,
        canonical_path: row.get(4)?,
        is_main: row.get::<_, i32>(5)? != 0,
        is_locked: row.get::<_, i32>(6)? != 0,
        status,
        tombstoned_at: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}
