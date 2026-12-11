use std::path::PathBuf;

use serde::Deserialize;
use tauri::State;
use tauri::ipc::Channel;
use workspace_core::acp::protocol::{
    AcpSessionRecord, AcpStreamEvent, AgentProvider, DispatchReceipt, ModelInfo, PermissionDecision,
};
use workspace_core::acp::providers::{ProviderStatus, list_provider_statuses};
use workspace_core::acp::{ApplyEffortPresetRequest, StartAcpSessionRequest};
use workspace_core::db::quota::{CopilotQuotaStatus, EffortPresetRecord};
use workspace_core::town::AgentTownActivity;

use crate::AppState;
use crate::commands::IpcError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartAcpSessionReq {
    pub worktree_id: String,
    pub cwd: String,
    pub provider: AgentProvider,
    pub title: Option<String>,
    pub effort_preset_id: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendPromptReq {
    pub tab_id: String,
    pub prompt: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionResponseReq {
    pub tab_id: String,
    pub request_id: String,
    pub decision: PermissionDecision,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RerouteTaskReq {
    pub worktree_id: String,
    pub cwd: String,
    pub prompt: String,
    pub effort_preset_id: Option<String>,
}

#[tauri::command]
pub async fn acp_start_session(
    state: State<'_, AppState>,
    req: StartAcpSessionReq,
    on_event: Channel<AcpStreamEvent>,
) -> Result<AcpSessionRecord, IpcError> {
    let town = state.core.town.clone();
    let provider = req.provider;
    state
        .core
        .acp
        .start_session(
            StartAcpSessionRequest {
                worktree_id: req.worktree_id,
                cwd: PathBuf::from(req.cwd),
                provider: req.provider,
                title: req.title,
                effort_preset_id: req.effort_preset_id,
                model_id: req.model_id,
            },
            move |ev| {
                mirror_acp_event_to_town(&town, provider, &ev);
                let _ = on_event.send(ev);
            },
        )
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn acp_resume_session(
    state: State<'_, AppState>,
    tab_id: String,
    on_event: Channel<AcpStreamEvent>,
) -> Result<AcpSessionRecord, IpcError> {
    state
        .core
        .acp
        .resume_session(&tab_id, move |ev| {
            let _ = on_event.send(ev);
        })
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn acp_send_prompt(
    state: State<'_, AppState>,
    req: SendPromptReq,
) -> Result<DispatchReceipt, IpcError> {
    let provider = state
        .core
        .db
        .get_acp_session_by_tab(&req.tab_id)
        .ok()
        .flatten()
        .map(|s| s.provider)
        .unwrap_or(AgentProvider::Agy);
    let (act, detail) = match provider {
        AgentProvider::Agy => (AgentTownActivity::Planning, "Planning task"),
        AgentProvider::Copilot => (AgentTownActivity::Coding, "Copilot coding"),
        AgentProvider::Claude => (AgentTownActivity::Coding, "Claude Code"),
        AgentProvider::Cursor => (AgentTownActivity::Coding, "Cursor Agent"),
        AgentProvider::Codex => (AgentTownActivity::Coding, "Codex coding"),
        AgentProvider::Gemini => (AgentTownActivity::Planning, "Gemini CLI"),
    };
    state.core.town.report_activity(&req.tab_id, act, detail, true);
    let res = state
        .core
        .acp
        .send_prompt(&req.tab_id, &req.prompt)
        .await
        .map_err(Into::into);
    if res.is_err() {
        state.core.town.clear_override(&req.tab_id);
    }
    res
}

#[tauri::command]
pub async fn acp_cancel_turn(state: State<'_, AppState>, tab_id: String) -> Result<(), IpcError> {
    state.core.town.clear_override(&tab_id);
    state
        .core
        .acp
        .cancel_turn(&tab_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn acp_respond_permission(
    state: State<'_, AppState>,
    req: PermissionResponseReq,
) -> Result<(), IpcError> {
    state
        .core
        .town
        .report_activity(&req.tab_id, AgentTownActivity::Coding, "Resuming turn", false);
    state
        .core
        .acp
        .respond_permission(&req.tab_id, &req.request_id, req.decision)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn acp_set_config_option(
    state: State<'_, AppState>,
    tab_id: String,
    option_id: String,
    value: String,
) -> Result<AcpSessionRecord, IpcError> {
    state
        .core
        .acp
        .set_config_option(&tab_id, &option_id, &value)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn acp_apply_effort_preset(
    state: State<'_, AppState>,
    req: ApplyEffortPresetRequest,
    on_event: Channel<AcpStreamEvent>,
) -> Result<AcpSessionRecord, IpcError> {
    state
        .core
        .acp
        .apply_effort_preset(req, move |ev| {
            let _ = on_event.send(ev);
        })
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn acp_list_providers(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderStatus>, IpcError> {
    Ok(list_provider_statuses(&state.core.paths))
}

#[tauri::command]
pub async fn acp_list_presets(
    state: State<'_, AppState>,
) -> Result<Vec<EffortPresetRecord>, IpcError> {
    state.core.db.list_effort_presets().map_err(Into::into)
}

#[tauri::command]
pub async fn acp_list_models(
    state: State<'_, AppState>,
    provider: AgentProvider,
) -> Result<Vec<ModelInfo>, IpcError> {
    state
        .core
        .acp
        .list_models(provider)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn copilot_get_quota_status(
    state: State<'_, AppState>,
) -> Result<CopilotQuotaStatus, IpcError> {
    state
        .core
        .db
        .get_copilot_quota_status()
        .map_err(Into::into)
}

/// One-click "Reroute Task to `agy`" when Copilot hits its 16 KB ceiling or 429 Circuit Breaker.
#[tauri::command]
pub async fn copilot_reroute_to_agy(
    state: State<'_, AppState>,
    req: RerouteTaskReq,
    on_event: Channel<AcpStreamEvent>,
) -> Result<AcpSessionRecord, IpcError> {
    let session = state
        .core
        .acp
        .start_session(
            StartAcpSessionRequest {
                worktree_id: req.worktree_id,
                cwd: PathBuf::from(req.cwd),
                provider: AgentProvider::Agy,
                title: Some("Antigravity (Rerouted)".into()),
                effort_preset_id: req.effort_preset_id.or_else(|| Some("deep-plan".into())),
                model_id: None,
            },
            move |ev| {
                let _ = on_event.send(ev);
            },
        )
        .await?;

    let _ = state.core.acp.send_prompt(&session.tab_id, &req.prompt).await?;
    Ok(session)
}

fn mirror_acp_event_to_town(
    town: &workspace_core::town::AgentTownTracker,
    provider: AgentProvider,
    ev: &AcpStreamEvent,
) {
    match ev {
        AcpStreamEvent::ThoughtDelta { tab_id, .. } => {
            town.report_activity(tab_id, AgentTownActivity::Planning, "Planning solution", true);
        }
        AcpStreamEvent::TextDelta { tab_id, .. } => {
            let detail = match provider {
                AgentProvider::Agy => "Writing code",
                AgentProvider::Copilot => "Copilot codegen",
                AgentProvider::Claude => "Claude editing",
                AgentProvider::Cursor => "Cursor editing",
                AgentProvider::Codex => "Codex editing",
                AgentProvider::Gemini => "Gemini editing",
            };
            town.report_activity(tab_id, AgentTownActivity::Coding, detail, true);
        }
        AcpStreamEvent::ToolCall { tab_id, title, .. } => {
            let lower = title.to_ascii_lowercase();
            let act = if lower.contains("test") {
                AgentTownActivity::Testing
            } else if lower.contains("git") {
                AgentTownActivity::GitWorktree
            } else {
                AgentTownActivity::Coding
            };
            town.report_activity(tab_id, act, title.chars().take(24).collect::<String>(), true);
        }
        AcpStreamEvent::PermissionRequest { tab_id, .. } => {
            town.report_activity(tab_id, AgentTownActivity::WaitingPermission, "Needs permission", true);
        }
        AcpStreamEvent::RateLimited { tab_id, .. } => {
            town.report_activity(tab_id, AgentTownActivity::Cooldown429, "429 cooldown", false);
        }
        AcpStreamEvent::TurnComplete { tab_id, .. } | AcpStreamEvent::Error { tab_id, .. } => {
            town.clear_override(tab_id);
        }
        _ => {}
    }
}
