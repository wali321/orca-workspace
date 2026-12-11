use serde::Deserialize;
use tauri::State;
use workspace_core::acp::protocol::DispatchReceipt;
use workspace_core::db::annotations::{ReviewAnnotation, UpsertAnnotationInput};
use workspace_core::error::WorkspaceError;
use workspace_core::review::{
    compile_review_markdown, extract_hunk_context, is_annotation_within_hunks, parse_unified_hunks,
};

use crate::AppState;
use crate::commands::IpcError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendReviewCommentsReq {
    pub worktree_id: String,
    pub tab_id: String,
}

#[tauri::command]
pub async fn annotation_list(
    state: State<'_, AppState>,
    worktree_id: String,
) -> Result<Vec<ReviewAnnotation>, IpcError> {
    state
        .core
        .db
        .list_annotations(&worktree_id)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn annotation_upsert(
    state: State<'_, AppState>,
    req: UpsertAnnotationInput,
) -> Result<ReviewAnnotation, IpcError> {
    state.core.db.upsert_annotation(req).map_err(Into::into)
}

#[tauri::command]
pub async fn annotation_delete(
    state: State<'_, AppState>,
    annotation_id: String,
) -> Result<(), IpcError> {
    state
        .core
        .db
        .delete_annotation(&annotation_id)
        .map_err(Into::into)
}

/// Compiles unresolved SQLite annotations (defensively validated against current hunk bounds)
/// plus 3 lines of surrounding hunk context into compact Markdown and dispatches to the active
/// `agy` or `copilot` ACP session.
#[tauri::command]
pub async fn annotation_compile_and_send(
    state: State<'_, AppState>,
    req: SendReviewCommentsReq,
) -> Result<DispatchReceipt, IpcError> {
    let wt = state
        .core
        .db
        .get_worktree(&req.worktree_id)?
        .ok_or_else(|| WorkspaceError::NotFound(format!("worktree {}", req.worktree_id)))?;

    let all_annotations = state.core.db.list_annotations(&req.worktree_id)?;
    let unresolved: Vec<ReviewAnnotation> = all_annotations
        .into_iter()
        .filter(|a| !a.resolved)
        .collect();

    if unresolved.is_empty() {
        return Err(WorkspaceError::InvalidArgument(
            "No unresolved review annotations to send.".into(),
        )
        .into());
    }

    let mut base_sha = wt.head_sha.clone();
    let mut compiled_items: Vec<(&ReviewAnnotation, String)> = Vec::new();
    let mut dispatched_ids: Vec<String> = Vec::new();

    for ann in &unresolved {
        let diff = state
            .core
            .git
            .diff(&req.worktree_id, Some(&ann.file_path), false)
            .await?;
        if !diff.base_sha.is_empty() {
            base_sha = diff.base_sha.clone();
        }
        let hunks = parse_unified_hunks(&diff.patch);
        let context = if is_annotation_within_hunks(ann, &hunks) {
            extract_hunk_context(&hunks, &ann.side, ann.start_line, ann.end_line)
        } else {
            String::new()
        };
        compiled_items.push((ann, context));
        dispatched_ids.push(ann.id.clone());
    }

    let markdown = compile_review_markdown(&wt.branch, &base_sha, &compiled_items);
    let receipt = state.core.acp.send_prompt(&req.tab_id, &markdown).await?;
    state
        .core
        .db
        .mark_annotations_dispatched(&dispatched_ids, &req.tab_id)?;

    Ok(receipt)
}
