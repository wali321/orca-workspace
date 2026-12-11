use std::path::PathBuf;

use tauri::State;
use tauri::ipc::Channel;
use workspace_core::error::WorkspaceError;
use workspace_core::watcher::WorktreeInvalidationEvent;

use crate::AppState;
use crate::commands::IpcError;

#[tauri::command]
pub async fn watcher_subscribe(
    state: State<'_, AppState>,
    worktree_id: String,
    on_change: Channel<WorktreeInvalidationEvent>,
) -> Result<(), IpcError> {
    let wt = state
        .core
        .db
        .get_worktree(&worktree_id)?
        .ok_or_else(|| WorkspaceError::NotFound(format!("worktree {worktree_id}")))?;

    state
        .core
        .watcher
        .watch(
            worktree_id,
            PathBuf::from(wt.canonical_path),
            move |event| {
                let _ = on_change.send(event);
            },
        )
        .map_err(Into::into)
}
