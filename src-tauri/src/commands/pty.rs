use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};
use workspace_core::db::tabs::TabRecord;
use workspace_core::pty::{PtySupervisor, SpawnPtyRequest, TabStateUpdate};
use workspace_core::town::AgentTownTracker;

use crate::AppState;
use crate::commands::IpcError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnPtyReq {
    pub worktree_id: String,
    pub cwd: String,
    pub title: Option<String>,
    pub program: Option<String>,
    pub args: Option<Vec<String>>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfoDto {
    pub windows_build: u32,
    pub conpty_passthrough_enabled: bool,
    pub agy_bin: Option<String>,
    pub copilot_bin: Option<String>,
}

#[tauri::command]
pub async fn runtime_info(state: State<'_, AppState>) -> Result<RuntimeInfoDto, IpcError> {
    let (windows_build, conpty_passthrough_enabled) = PtySupervisor::conpty_capabilities();
    Ok(RuntimeInfoDto {
        windows_build,
        conpty_passthrough_enabled,
        agy_bin: state
            .core
            .paths
            .agy_bin
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
        copilot_bin: state
            .core
            .paths
            .copilot_bin
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    })
}

#[tauri::command]
pub async fn tab_list(
    state: State<'_, AppState>,
    worktree_id: String,
) -> Result<Vec<TabRecord>, IpcError> {
    state.core.db.list_live_tabs(&worktree_id).map_err(Into::into)
}

/// Spawns a ConPTY process bound to a Windows Job Object and streams stdout
/// as raw binary `InvokeResponseBody::Raw` (`Uint8Array` on JS) over a Tauri `Channel`.
#[tauri::command]
pub async fn tab_spawn_pty(
    state: State<'_, AppState>,
    req: SpawnPtyReq,
    on_output: Channel<InvokeResponseBody>,
    on_state: Channel<TabStateUpdate>,
) -> Result<TabRecord, IpcError> {
    let core_req = SpawnPtyRequest {
        worktree_id: req.worktree_id,
        cwd: PathBuf::from(req.cwd),
        title: req.title,
        program: req.program,
        args: req.args.unwrap_or_default(),
        cols: req.cols,
        rows: req.rows,
    };

    let town_out = state.core.town.clone();
    let tab_id_holder = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let tab_id_out = std::sync::Arc::clone(&tab_id_holder);

    let tab = state
        .core
        .pty
        .spawn_pty(
            core_req,
            move |bytes| {
                if let Some(tid) = tab_id_out.lock().ok().and_then(|g| g.clone()) {
                    town_out.report_pty_output_burst(&tid);
                }
                let _ = on_output.send(InvokeResponseBody::Raw(bytes));
            },
            move |update| {
                let _ = on_state.send(update);
            },
        )?;
    if let Ok(mut guard) = tab_id_holder.lock() {
        *guard = Some(tab.id.clone());
    }
    Ok(tab)
}

#[tauri::command]
pub async fn tab_write_pty(
    state: State<'_, AppState>,
    tab_id: String,
    data: Vec<u8>,
) -> Result<(), IpcError> {
    let _tracker: &AgentTownTracker = &state.core.town;
    _tracker.report_pty_input(&tab_id, &data);
    state.core.pty.write(&tab_id, &data).map_err(Into::into)
}

#[tauri::command]
pub async fn tab_resize_pty(
    state: State<'_, AppState>,
    tab_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), IpcError> {
    state
        .core
        .pty
        .resize(&tab_id, cols, rows)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn tab_close(state: State<'_, AppState>, tab_id: String) -> Result<(), IpcError> {
    state.core.town.clear_override(&tab_id);
    let _ = state.core.acp.close_session_idempotent(&tab_id).await;
    state
        .core
        .pty
        .close_tab_idempotent(&tab_id)
        .map_err(Into::into)
}
