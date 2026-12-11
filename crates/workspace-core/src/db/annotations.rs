use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::{WorkspaceDb, now_rfc3339};
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewAnnotation {
    pub id: String,
    pub worktree_id: String,
    pub file_path: String,
    pub side: String,
    pub start_line: u32,
    pub end_line: u32,
    pub base_sha: String,
    pub draft_text: String,
    pub resolved: bool,
    pub dispatched_session_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertAnnotationInput {
    pub id: Option<String>,
    pub worktree_id: String,
    pub file_path: String,
    pub side: String,
    pub start_line: u32,
    pub end_line: u32,
    pub base_sha: String,
    pub draft_text: String,
}

impl WorkspaceDb {
    pub fn upsert_annotation(&self, input: UpsertAnnotationInput) -> Result<ReviewAnnotation> {
        let conn = self.lock_conn();
        let now = now_rfc3339();
        let id = input.id.unwrap_or_else(|| Uuid::now_v7().to_string());
        conn.execute(
            "INSERT INTO review_annotations
             (id, worktree_id, file_path, side, start_line, end_line, base_sha, draft_text, resolved, dispatched_session_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, NULL, ?9, ?9)
             ON CONFLICT(id) DO UPDATE SET
               side = excluded.side,
               start_line = excluded.start_line,
               end_line = excluded.end_line,
               base_sha = excluded.base_sha,
               draft_text = excluded.draft_text,
               updated_at = excluded.updated_at",
            params![
                id,
                input.worktree_id,
                input.file_path,
                input.side,
                input.start_line,
                input.end_line,
                input.base_sha,
                input.draft_text,
                now
            ],
        )?;

        Ok(ReviewAnnotation {
            id,
            worktree_id: input.worktree_id,
            file_path: input.file_path,
            side: input.side,
            start_line: input.start_line,
            end_line: input.end_line,
            base_sha: input.base_sha,
            draft_text: input.draft_text,
            resolved: false,
            dispatched_session_id: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn list_annotations(&self, worktree_id: &str) -> Result<Vec<ReviewAnnotation>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, worktree_id, file_path, side, start_line, end_line, base_sha, draft_text, resolved, dispatched_session_id, created_at, updated_at
             FROM review_annotations
             WHERE worktree_id = ?1
             ORDER BY file_path ASC, start_line ASC",
        )?;
        let rows = stmt.query_map([worktree_id], |row| {
            Ok(ReviewAnnotation {
                id: row.get(0)?,
                worktree_id: row.get(1)?,
                file_path: row.get(2)?,
                side: row.get(3)?,
                start_line: row.get(4)?,
                end_line: row.get(5)?,
                base_sha: row.get(6)?,
                draft_text: row.get(7)?,
                resolved: row.get::<_, i32>(8)? != 0,
                dispatched_session_id: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_annotation(&self, annotation_id: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute("DELETE FROM review_annotations WHERE id = ?1", [annotation_id])?;
        Ok(())
    }

    pub fn mark_annotations_dispatched(&self, ids: &[String], session_id: &str) -> Result<()> {
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let now = now_rfc3339();
        for id in ids {
            tx.execute(
                "UPDATE review_annotations SET resolved = 1, dispatched_session_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![session_id, now, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
