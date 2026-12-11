use std::path::PathBuf;

use serde::Deserialize;
use tauri::State;
use workspace_core::db::repos::{RepoRecord, WorktreeRecord};
use workspace_core::git::parser::GitStatusSummary;
use workspace_core::git::{GitDiffPayload, PruneReport};

use crate::AppState;
use crate::commands::IpcError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorktreeReq {
    pub repo_id: String,
    pub branch: String,
    pub target_path: String,
    pub base_ref: Option<String>,
}

#[tauri::command]
pub async fn pick_repo_folder() -> Result<Option<String>, IpcError> {
    let picked = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Select Git Repository Folder")
            .pick_folder()
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| IpcError {
        code: "DIALOG_ERROR",
        message: e.to_string(),
    })?;
    Ok(picked)
}

#[tauri::command]
pub async fn repo_register(
    state: State<'_, AppState>,
    path: String,
) -> Result<RepoRecord, IpcError> {
    state
        .core
        .git
        .register_repo(&PathBuf::from(path))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn repo_list(state: State<'_, AppState>) -> Result<Vec<RepoRecord>, IpcError> {
    state.core.db.list_repos().map_err(Into::into)
}

#[tauri::command]
pub async fn worktree_list(
    state: State<'_, AppState>,
    repo_id: String,
) -> Result<Vec<WorktreeRecord>, IpcError> {
    state
        .core
        .git
        .sync_worktrees(&repo_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn worktree_create(
    state: State<'_, AppState>,
    req: CreateWorktreeReq,
) -> Result<WorktreeRecord, IpcError> {
    state
        .core
        .git
        .create_worktree(
            &req.repo_id,
            &req.branch,
            &PathBuf::from(&req.target_path),
            req.base_ref.as_deref(),
        )
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn worktree_remove(
    state: State<'_, AppState>,
    worktree_id: String,
    force: bool,
) -> Result<(), IpcError> {
    let tombstoned_tabs = state
        .core
        .git
        .remove_worktree_idempotent(&worktree_id, force)
        .await?;
    for tab_id in tombstoned_tabs {
        let _ = state.core.pty.close_tab_idempotent(&tab_id);
    }
    Ok(())
}

#[tauri::command]
pub async fn worktree_prune(
    state: State<'_, AppState>,
    repo_id: String,
) -> Result<PruneReport, IpcError> {
    state
        .core
        .git
        .prune_worktrees(&repo_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn git_status(
    state: State<'_, AppState>,
    worktree_id: String,
) -> Result<GitStatusSummary, IpcError> {
    state
        .core
        .git
        .status(&worktree_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn git_diff(
    state: State<'_, AppState>,
    worktree_id: String,
    file_path: Option<String>,
    staged: bool,
) -> Result<GitDiffPayload, IpcError> {
    state
        .core
        .git
        .diff(&worktree_id, file_path.as_deref(), staged)
        .await
        .map_err(Into::into)
}
