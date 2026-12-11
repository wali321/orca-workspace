pub mod agy;
pub mod client;
pub mod copilot;
pub mod protocol;
pub mod providers;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::acp::agy::{
    prepare_agy_prompt, resolve_live_thought_level, write_effort_settings_overlay,
};
use crate::acp::client::AcpJsonRpcClient;
use crate::acp::copilot::{
    COPILOT_STRIPPED_ENV_VARS, build_copilot_acp_args, check_copilot_dispatch_guard,
    copilot_non_interactive_meta, is_invalid_params_error, parse_rate_limit_cooldown_secs,
    require_copilot_bin,
};
use crate::acp::protocol::{
    AcpConfigOption, AcpSessionRecord, AcpStreamEvent, AgentProvider, DispatchReceipt, ModelInfo,
    PermissionDecision, parse_config_options,
};
use crate::acp::providers::resolve_provider_launch;
use crate::config::WorkspacePaths;
use crate::db::WorkspaceDb;
use crate::error::{Result, WorkspaceError};
use crate::fsm::{IncarnationHandle, TabKind};
use crate::git::canonicalize_display;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartAcpSessionRequest {
    pub worktree_id: String,
    pub cwd: PathBuf,
    pub provider: AgentProvider,
    pub title: Option<String>,
    pub effort_preset_id: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyEffortPresetRequest {
    pub tab_id: String,
    pub preset_id: String,
    pub manual_planner: Option<String>,
    pub manual_executor: Option<String>,
}

struct LiveAcpSession {
    provider: AgentProvider,
    worktree_id: String,
    _cwd: PathBuf,
    remote_session_id: String,
    client: Arc<AcpJsonRpcClient>,
    config_options: Vec<AcpConfigOption>,
    on_event: Arc<dyn Fn(AcpStreamEvent) + Send + Sync>,
}

/// Manages dual ACP sessions (`agy` + `copilot`), 3-Tier `agy` Effort Shifter hot-swaps,
/// 185 KB `agy` spill guard, and Copilot 16 KB + 429 Quota Circuit Breaker.
#[derive(Clone)]
pub struct AcpManager {
    paths: WorkspacePaths,
    db: WorkspaceDb,
    sessions: Arc<Mutex<HashMap<String, LiveAcpSession>>>,
}

impl AcpManager {
    pub fn new(paths: WorkspacePaths, db: WorkspaceDb) -> Self {
        Self {
            paths,
            db,
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn start_session<FEvent>(
        &self,
        req: StartAcpSessionRequest,
        on_event: FEvent,
    ) -> Result<AcpSessionRecord>
    where
        FEvent: Fn(AcpStreamEvent) + Send + Sync + 'static,
    {
        let session_uuid = Uuid::now_v7();
        let tab_id = session_uuid.to_string();
        let tab_kind = match req.provider {
            AgentProvider::Agy => TabKind::AcpAgy,
            AgentProvider::Copilot => TabKind::AcpCopilot,
            AgentProvider::Claude => TabKind::AcpClaude,
            AgentProvider::Cursor => TabKind::AcpCursor,
            AgentProvider::Codex => TabKind::AcpCodex,
            AgentProvider::Gemini => TabKind::AcpGemini,
        };
        let title = req
            .title
            .clone()
            .unwrap_or_else(|| req.provider.display_name().to_string());

        self.db
            .create_tab(&tab_id, &req.worktree_id, tab_kind, &title)?;

        let canonical_cwd = PathBuf::from(canonicalize_display(&req.cwd)?);
        let overlay_path = if req.provider == AgentProvider::Agy {
            if let Some(preset_id) = &req.effort_preset_id {
                let presets = self.db.list_effort_presets()?;
                if let Some(preset) = presets.iter().find(|p| p.id == *preset_id) {
                    Some(write_effort_settings_overlay(
                        &self.paths.agy_settings_path,
                        &self.paths.overlays_dir,
                        preset,
                        None,
                        None,
                    )?)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        let on_event_arc: Arc<dyn Fn(AcpStreamEvent) + Send + Sync> = Arc::new(on_event);
        let client = self
            .spawn_provider_client(
                &tab_id,
                req.provider,
                &canonical_cwd,
                overlay_path.as_deref(),
                Arc::clone(&on_event_arc),
            )
            .await?;

        let incarnation = IncarnationHandle {
            session_id: session_uuid,
            pid: client.pid,
            start_time_100ns: client.start_time_100ns,
        };
        self.db.bind_tab_incarnation(&tab_id, &incarnation)?;

        let _init_res = client.initialize(None).await?;

        // Always pass `mcpServers: []` so `agy` reads native `mcp_config.json` without storing secrets in SQLite.
        let new_res = client
            .send_request(
                "session/new",
                json!({
                    "cwd": canonical_cwd.to_string_lossy(),
                    "mcpServers": []
                }),
            )
            .await?;

        let remote_session_id = new_res
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| WorkspaceError::Acp("session/new missing sessionId".into()))?
            .to_string();

        let config_options = new_res
            .get("configOptions")
            .map(parse_config_options)
            .unwrap_or_default();

        // For Copilot, dynamically validate model before calling `session/set_model` (handle -32602 cleanly).
        if req.provider == AgentProvider::Copilot {
            if let Some(requested_model) = &req.model_id {
                let advertised = extract_model_ids(&new_res, &config_options);
                if advertised.is_empty() || advertised.iter().any(|m| m == requested_model) {
                    if let Err(err) = client
                        .send_request(
                            "session/set_model",
                            json!({
                                "sessionId": remote_session_id,
                                "modelId": requested_model
                            }),
                        )
                        .await
                    {
                        if !is_invalid_params_error(&err) {
                            return Err(err);
                        }
                    }
                }
            }
        }

        let record = self.db.upsert_acp_session(
            &tab_id,
            &req.worktree_id,
            req.provider,
            Some(&remote_session_id),
            req.model_id.as_deref(),
            None,
            req.effort_preset_id.as_deref(),
            overlay_path.as_deref().map(|p| p.to_string_lossy()).as_deref(),
            &config_options,
        )?;

        {
            let mut map = self.sessions.lock().await;
            map.insert(
                tab_id,
                LiveAcpSession {
                    provider: req.provider,
                    worktree_id: req.worktree_id,
                    _cwd: canonical_cwd,
                    remote_session_id,
                    client,
                    config_options,
                    on_event: on_event_arc,
                },
            );
        }

        Ok(record)
    }

    /// Prefers `session/resume` over `session/load` for instant non-replaying restore.
    pub async fn resume_session<FEvent>(
        &self,
        tab_id: &str,
        on_event: FEvent,
    ) -> Result<AcpSessionRecord>
    where
        FEvent: Fn(AcpStreamEvent) + Send + Sync + 'static,
    {
        let saved = self
            .db
            .get_acp_session_by_tab(tab_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("acp session for tab {tab_id}")))?;
        let wt = self
            .db
            .get_worktree(&saved.worktree_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("worktree {}", saved.worktree_id)))?;

        let canonical_cwd = PathBuf::from(canonicalize_display(PathBuf::from(&wt.canonical_path).as_path())?);
        let overlay = saved.overlay_path.as_deref().map(PathBuf::from);
        let on_event_arc: Arc<dyn Fn(AcpStreamEvent) + Send + Sync> = Arc::new(on_event);

        let client = self
            .spawn_provider_client(
                tab_id,
                saved.provider,
                &canonical_cwd,
                overlay.as_deref(),
                Arc::clone(&on_event_arc),
            )
            .await?;
        let _ = client.initialize(None).await?;

        let (remote_session_id, config_options) = if let Some(remote_id) = &saved.remote_session_id {
            match client
                .send_request(
                    "session/resume",
                    json!({
                        "sessionId": remote_id,
                        "cwd": canonical_cwd.to_string_lossy(),
                        "mcpServers": []
                    }),
                )
                .await
            {
                Ok(res) => {
                    let opts = res
                        .get("configOptions")
                        .map(parse_config_options)
                        .unwrap_or_default();
                    (remote_id.clone(), opts)
                }
                Err(_) => {
                    // Fallback to fresh session if remote checkpoint expired.
                    let res = client
                        .send_request(
                            "session/new",
                            json!({
                                "cwd": canonical_cwd.to_string_lossy(),
                                "mcpServers": []
                            }),
                        )
                        .await?;
                    let new_id = res
                        .get("sessionId")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| WorkspaceError::Acp("session/new missing sessionId".into()))?
                        .to_string();
                    let opts = res
                        .get("configOptions")
                        .map(parse_config_options)
                        .unwrap_or_default();
                    (new_id, opts)
                }
            }
        } else {
            let res = client
                .send_request(
                    "session/new",
                    json!({
                        "cwd": canonical_cwd.to_string_lossy(),
                        "mcpServers": []
                    }),
                )
                .await?;
            let new_id = res
                .get("sessionId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| WorkspaceError::Acp("session/new missing sessionId".into()))?
                .to_string();
            let opts = res
                .get("configOptions")
                .map(parse_config_options)
                .unwrap_or_default();
            (new_id, opts)
        };

        let record = self.db.upsert_acp_session(
            tab_id,
            &saved.worktree_id,
            saved.provider,
            Some(&remote_session_id),
            saved.model_id.as_deref(),
            saved.thought_level.as_deref(),
            saved.effort_preset_id.as_deref(),
            saved.overlay_path.as_deref(),
            &config_options,
        )?;

        {
            let mut map = self.sessions.lock().await;
            if let Some(old) = map.remove(tab_id) {
                old.client.terminate();
            }
            map.insert(
                tab_id.to_string(),
                LiveAcpSession {
                    provider: saved.provider,
                    worktree_id: saved.worktree_id,
                    _cwd: canonical_cwd,
                    remote_session_id,
                    client,
                    config_options,
                    on_event: on_event_arc,
                },
            );
        }

        Ok(record)
    }

    pub async fn send_prompt(&self, tab_id: &str, prompt: &str) -> Result<DispatchReceipt> {
        let (provider, worktree_id, remote_session_id, client, on_event) = {
            let map = self.sessions.lock().await;
            let s = map
                .get(tab_id)
                .ok_or_else(|| WorkspaceError::NotFound(format!("active ACP tab {tab_id}")))?;
            (
                s.provider,
                s.worktree_id.clone(),
                s.remote_session_id.clone(),
                Arc::clone(&s.client),
                Arc::clone(&s.on_event),
            )
        };

        let (dispatch_text, original_bytes, spilled_to_file) = match provider {
            AgentProvider::Agy => {
                let prepared = prepare_agy_prompt(prompt, &self.paths.spill_tmp_dir)?;
                let spilled = prepared
                    .spilled_file
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned());
                if let Some(ref path_str) = spilled {
                    (on_event)(AcpStreamEvent::SpilledPrompt {
                        tab_id: tab_id.to_string(),
                        temp_file_path: path_str.clone(),
                        original_bytes: prepared.original_bytes,
                    });
                }
                (prepared.text, prepared.original_bytes, spilled)
            }
            AgentProvider::Copilot => {
                check_copilot_dispatch_guard(&self.db, prompt)?;
                let _ = self
                    .db
                    .record_copilot_dispatch(Some(&worktree_id), prompt.len(), None)?;
                (prompt.to_string(), prompt.len(), None)
            }
            AgentProvider::Claude
            | AgentProvider::Cursor
            | AgentProvider::Codex
            | AgentProvider::Gemini => (prompt.to_string(), prompt.len(), None),
        };

        let res = client
            .send_request(
                "session/prompt",
                json!({
                    "sessionId": remote_session_id,
                    "prompt": [{ "type": "text", "text": dispatch_text }]
                }),
            )
            .await;

        match res {
            Ok(val) => {
                let stop_reason = val
                    .get("stopReason")
                    .and_then(|v| v.as_str())
                    .unwrap_or("end_turn")
                    .to_string();
                (on_event)(AcpStreamEvent::TurnComplete {
                    tab_id: tab_id.to_string(),
                    stop_reason,
                });
                Ok(DispatchReceipt {
                    tab_id: tab_id.to_string(),
                    provider,
                    original_bytes,
                    spilled_to_file,
                })
            }
            Err(err) => {
                if provider == AgentProvider::Copilot {
                    if let Some(cooldown_secs) = parse_rate_limit_cooldown_secs(&err.to_string()) {
                        let status = self.db.record_copilot_rate_limit(
                            Some(&worktree_id),
                            cooldown_secs,
                            &json!({ "error": err.to_string() }).to_string(),
                        )?;
                        (on_event)(AcpStreamEvent::RateLimited {
                            tab_id: tab_id.to_string(),
                            provider,
                            retry_after_secs: cooldown_secs,
                            cooldown_until: status.cooldown_until.unwrap_or_default(),
                        });
                    }
                }
                Err(err)
            }
        }
    }

    pub async fn cancel_turn(&self, tab_id: &str) -> Result<()> {
        let (remote_id, client) = {
            let map = self.sessions.lock().await;
            let s = map
                .get(tab_id)
                .ok_or_else(|| WorkspaceError::NotFound(format!("active ACP tab {tab_id}")))?;
            (s.remote_session_id.clone(), Arc::clone(&s.client))
        };
        client.cancel_turn(&remote_id).await
    }

    pub async fn respond_permission(
        &self,
        tab_id: &str,
        request_id: &str,
        decision: PermissionDecision,
    ) -> Result<()> {
        let client = {
            let map = self.sessions.lock().await;
            let s = map
                .get(tab_id)
                .ok_or_else(|| WorkspaceError::NotFound(format!("active ACP tab {tab_id}")))?;
            Arc::clone(&s.client)
        };
        client.respond_permission(request_id, decision).await
    }

    /// Tier 1 live ACP config option update (`thought_level` / `model`).
    pub async fn set_config_option(
        &self,
        tab_id: &str,
        option_id: &str,
        value: &str,
    ) -> Result<AcpSessionRecord> {
        let (remote_id, client) = {
            let map = self.sessions.lock().await;
            let s = map
                .get(tab_id)
                .ok_or_else(|| WorkspaceError::NotFound(format!("active ACP tab {tab_id}")))?;
            (s.remote_session_id.clone(), Arc::clone(&s.client))
        };

        let res = client
            .send_request(
                "session/set_config_option",
                json!({
                    "sessionId": remote_id,
                    "configId": option_id,
                    "value": value
                }),
            )
            .await?;

        let updated_opts = res
            .get("configOptions")
            .map(parse_config_options)
            .unwrap_or_default();

        let saved = self
            .db
            .get_acp_session_by_tab(tab_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("acp session {tab_id}")))?;

        let (model_id, thought_level) = if option_id == "model" {
            (Some(value), saved.thought_level.as_deref())
        } else if option_id == "thought_level" {
            (saved.model_id.as_deref(), Some(value))
        } else {
            (saved.model_id.as_deref(), saved.thought_level.as_deref())
        };

        let record = self.db.upsert_acp_session(
            tab_id,
            &saved.worktree_id,
            saved.provider,
            Some(&remote_id),
            model_id,
            thought_level,
            saved.effort_preset_id.as_deref(),
            saved.overlay_path.as_deref(),
            if updated_opts.is_empty() {
                &saved.config_options
            } else {
                &updated_opts
            },
        )?;

        if !updated_opts.is_empty() {
            let mut map = self.sessions.lock().await;
            if let Some(live) = map.get_mut(tab_id) {
                live.config_options = updated_opts;
            }
        }

        Ok(record)
    }

    /// Three-Tier `agy` Orchestrator Effort Shifter:
    /// - Tier 1: If the preset only changes live ACP `thought_level` / `model` and no manual
    ///   planner/executor overlay change is required, applies live via `session/set_config_option`.
    /// - Tier 2 + 3: Writes an isolated `--settings <overlay.json>` preserving live `settings.json`,
    ///   checkpoints `remote_session_id`, respawns `agy`, and restores via `session/resume`.
    pub async fn apply_effort_preset<FEvent>(
        &self,
        req: ApplyEffortPresetRequest,
        on_event: FEvent,
    ) -> Result<AcpSessionRecord>
    where
        FEvent: Fn(AcpStreamEvent) + Send + Sync + 'static,
    {
        let presets = self.db.list_effort_presets()?;
        let preset = presets
            .into_iter()
            .find(|p| p.id == req.preset_id)
            .ok_or_else(|| WorkspaceError::NotFound(format!("effort preset {}", req.preset_id)))?;

        let saved = self
            .db
            .get_acp_session_by_tab(&req.tab_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("acp session {}", req.tab_id)))?;

        // Write Tier 2 settings overlay preserving live `~/.gemini/antigravity-cli/settings.json`.
        let overlay_path = write_effort_settings_overlay(
            &self.paths.agy_settings_path,
            &self.paths.overlays_dir,
            &preset,
            req.manual_planner.as_deref(),
            req.manual_executor.as_deref(),
        )?;
        let overlay_str = overlay_path.to_string_lossy().into_owned();

        // Prefer Tier 1 live ACP `session/set_config_option` (<100 ms) whenever no manual
        // planner/executor override is requested and `thought_level` is advertised live.
        let live_opts = {
            let map = self.sessions.lock().await;
            map.get(&req.tab_id).map(|s| s.config_options.clone())
        };
        let explicit_manual = req.manual_planner.is_some() || req.manual_executor.is_some();

        // Persist the chosen preset + Tier 2 overlay immediately in SQLite so restarts/resumes use it.
        let saved = self.db.upsert_acp_session(
            &req.tab_id,
            &saved.worktree_id,
            AgentProvider::Agy,
            saved.remote_session_id.as_deref(),
            saved.model_id.as_deref(),
            preset.live_thought_level.as_deref(),
            Some(&preset.id),
            Some(&overlay_str),
            &saved.config_options,
        )?;

        if !explicit_manual {
            if let (Some(opts), Some(req_level)) = (&live_opts, preset.live_thought_level.as_deref())
            {
                if let Some((opt_id, normalized_val)) = resolve_live_thought_level(req_level, opts)
                {
                    return self
                        .set_config_option(&req.tab_id, &opt_id, &normalized_val)
                        .await;
                }
            }
            // If session is live without advertised `thought_level`, return updated preset without
            // blocking on a slow PyInstaller respawn unless the user explicitly clicks Hot-Swap.
            if live_opts.is_some() {
                return Ok(saved);
            }
        }

        // Tier 3 hot-swap: respawn `agy` with `--settings <overlay.json>` and restore via `session/resume`.
        let resumed = self.resume_session(&req.tab_id, on_event).await?;

        // Also apply Tier 1 live thought_level if advertised after resume.
        if let Some(req_level) = preset.live_thought_level.as_deref() {
            if let Some((opt_id, normalized_val)) =
                resolve_live_thought_level(req_level, &resumed.config_options)
            {
                return self
                    .set_config_option(&req.tab_id, &opt_id, &normalized_val)
                    .await;
            }
        }

        Ok(resumed)
    }

    /// Non-interactive model probe (`interactive: false` for Copilot).
    pub async fn list_models(&self, provider: AgentProvider) -> Result<Vec<ModelInfo>> {
        match provider {
            AgentProvider::Agy => Ok(vec![
                ModelInfo {
                    id: "gemini-4-neon".into(),
                    label: "Gemini 4 Neon".into(),
                    provider,
                },
                ModelInfo {
                    id: "gemini-4-carbon".into(),
                    label: "Gemini 4 Carbon".into(),
                    provider,
                },
                ModelInfo {
                    id: "gemini-4-hydrogen".into(),
                    label: "Gemini 4 Hydrogen".into(),
                    provider,
                },
                ModelInfo {
                    id: "claude-opus-5.5".into(),
                    label: "Claude Opus 5.5".into(),
                    provider,
                },
                ModelInfo {
                    id: "claude-sonnet-5.5".into(),
                    label: "Claude Sonnet 5.5".into(),
                    provider,
                },
            ]),
            AgentProvider::Copilot => {
                let bin = require_copilot_bin(&self.paths.copilot_bin)?;
                let args = build_copilot_acp_args();
                let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                let client = AcpJsonRpcClient::spawn(
                    "probe-copilot-models".into(),
                    &bin,
                    &args,
                    &cwd,
                    &[],
                    COPILOT_STRIPPED_ENV_VARS,
                    |_| {},
                )
                .await?;
                let init_val = client.initialize(Some(copilot_non_interactive_meta())).await;
                client.terminate();

                let mut models = Vec::new();
                if let Ok(val) = init_val {
                    for id in extract_model_ids(&val, &[]) {
                        models.push(ModelInfo {
                            label: id.clone(),
                            id,
                            provider,
                        });
                    }
                }
                Ok(models)
            }
            AgentProvider::Claude => Ok(vec![
                ModelInfo {
                    id: "claude-sonnet-4-5".into(),
                    label: "Claude Sonnet 4.5".into(),
                    provider,
                },
                ModelInfo {
                    id: "claude-opus-4-5".into(),
                    label: "Claude Opus 4.5".into(),
                    provider,
                },
            ]),
            AgentProvider::Cursor => Ok(vec![
                ModelInfo {
                    id: "cursor-auto".into(),
                    label: "Cursor Auto".into(),
                    provider,
                },
            ]),
            AgentProvider::Codex => Ok(vec![
                ModelInfo {
                    id: "codex-default".into(),
                    label: "Codex Default".into(),
                    provider,
                },
            ]),
            AgentProvider::Gemini => Ok(vec![
                ModelInfo {
                    id: "gemini-2.5-pro".into(),
                    label: "Gemini 2.5 Pro".into(),
                    provider,
                },
            ]),
        }
    }

    pub async fn close_session_idempotent(&self, tab_id: &str) -> Result<()> {
        self.db.tombstone_tab_idempotent(tab_id)?;
        let removed = {
            let mut map = self.sessions.lock().await;
            map.remove(tab_id)
        };
        if let Some(session) = removed {
            session.client.terminate();
        }
        Ok(())
    }

    async fn spawn_provider_client(
        &self,
        tab_id: &str,
        provider: AgentProvider,
        cwd: &PathBuf,
        overlay_path: Option<&std::path::Path>,
        on_event: Arc<dyn Fn(AcpStreamEvent) + Send + Sync>,
    ) -> Result<Arc<AcpJsonRpcClient>> {
        let spec = resolve_provider_launch(&self.paths, provider, overlay_path)?;
        AcpJsonRpcClient::spawn(
            tab_id.to_string(),
            &spec.program,
            &spec.args,
            cwd,
            &spec.env_set,
            &spec.env_remove,
            move |ev| (on_event)(ev),
        )
        .await
    }
}

fn extract_model_ids(val: &Value, config_options: &[AcpConfigOption]) -> Vec<String> {
    let mut ids = Vec::new();
    for opt in config_options {
        if opt.category.as_deref() == Some("model") || opt.id == "model" {
            for v in &opt.options {
                ids.push(v.value.clone());
            }
        }
    }
    if let Some(arr) = val
        .pointer("/models/availableModels")
        .or_else(|| val.get("models"))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            if let Some(id) = item
                .get("modelId")
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
            {
                if !ids.iter().any(|existing| existing == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}
