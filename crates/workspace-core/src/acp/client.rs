use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};

use crate::acp::protocol::{AcpStreamEvent, PermissionDecision, parse_config_options};
use crate::error::{Result, WorkspaceError};
use crate::pty::job_object::WinJobObject;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Pending server-to-client JSON-RPC request (e.g. `session/request_permission`).
#[derive(Debug, Clone)]
pub struct PendingServerRequest {
    pub raw_id: Value,
    pub method: String,
}

/// Generic newline-delimited JSON-RPC 2.0 ACP client over stdio.
/// Bound to a Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and
/// tracks all pending permission requests so `cancel_turn` ALWAYS cancels them
/// BEFORE transmitting `session/cancel`.
pub struct AcpJsonRpcClient {
    tab_id: String,
    _job: WinJobObject,
    _child: Mutex<Child>,
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: AtomicU64,
    pending_outbound: Arc<Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, Value>>>>>,
    pending_permissions: Arc<Mutex<HashMap<String, PendingServerRequest>>>,
    pub pid: u32,
    pub start_time_100ns: u64,
}

impl AcpJsonRpcClient {
    pub async fn spawn<FEvent>(
        tab_id: String,
        program: &Path,
        args: &[String],
        cwd: &Path,
        env_set: &[(&str, &str)],
        env_remove: &[&str],
        on_event: FEvent,
    ) -> Result<Arc<Self>>
    where
        FEvent: Fn(AcpStreamEvent) + Send + Sync + 'static,
    {
        let job = WinJobObject::new()?;

        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        for key in env_remove {
            cmd.env_remove(key);
        }
        for (k, v) in env_set {
            cmd.env(k, v);
        }

        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|e| {
            WorkspaceError::Acp(format!("failed to spawn ACP binary {}: {e}", program.display()))
        })?;

        let pid = child
            .id()
            .ok_or_else(|| WorkspaceError::Acp("spawned ACP child has no PID".into()))?;
        let start_time_100ns = job.assign_pid(pid)?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| WorkspaceError::Acp("ACP child missing stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| WorkspaceError::Acp("ACP child missing stdout".into()))?;
        let stderr = child.stderr.take();
        let last_stderr = Arc::new(Mutex::new(String::new()));
        if let Some(err_stream) = stderr {
            let err_buf = Arc::clone(&last_stderr);
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let mut g = err_buf.lock().await;
                        *g = trimmed.chars().take(240).collect();
                    }
                }
            });
        }

        let stdin = Arc::new(Mutex::new(stdin));
        let pending_outbound: Arc<
            Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, Value>>>>,
        > = Arc::new(Mutex::new(HashMap::new()));
        let pending_permissions: Arc<Mutex<HashMap<String, PendingServerRequest>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let client = Arc::new(Self {
            tab_id: tab_id.clone(),
            _job: job,
            _child: Mutex::new(child),
            stdin: Arc::clone(&stdin),
            next_id: AtomicU64::new(1),
            pending_outbound: Arc::clone(&pending_outbound),
            pending_permissions: Arc::clone(&pending_permissions),
            pid,
            start_time_100ns,
        });

        let on_event = Arc::new(on_event);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };

                // 1. Response to an outbound client -> agent request.
                if msg.get("method").is_none() && msg.get("id").is_some() {
                    if let Some(id_num) = msg.get("id").and_then(|v| v.as_u64()) {
                        let tx = {
                            let mut map = pending_outbound.lock().await;
                            map.remove(&id_num)
                        };
                        if let Some(tx) = tx {
                            if let Some(err) = msg.get("error") {
                                let _ = tx.send(Err(err.clone()));
                            } else {
                                let _ = tx.send(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
                            }
                        }
                    }
                    continue;
                }

                let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
                let params = msg.get("params").cloned().unwrap_or(Value::Null);

                // 2. Server -> client request requiring a JSON-RPC response (e.g. permission).
                if let Some(raw_id) = msg.get("id").cloned() {
                    if method == "session/request_permission" {
                        let req_id_str = raw_id.to_string();
                        {
                            let mut perms = pending_permissions.lock().await;
                            perms.insert(
                                req_id_str.clone(),
                                PendingServerRequest {
                                    raw_id,
                                    method: method.to_string(),
                                },
                            );
                        }
                        let summary = params
                            .pointer("/toolCall/title")
                            .or_else(|| params.get("summary"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("Agent requested tool execution permission")
                            .to_string();
                        (on_event)(AcpStreamEvent::PermissionRequest {
                            tab_id: tab_id.clone(),
                            request_id: req_id_str,
                            summary,
                            // Default strictly to allow_once / reject_once (never allow_always).
                            options: vec![
                                PermissionDecision::AllowOnce,
                                PermissionDecision::RejectOnce,
                            ],
                        });
                    } else {
                        // Unsupported client capability request -> return JSON-RPC method-not-found.
                        let _ = write_json_line(
                            &stdin,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": raw_id,
                                "error": { "code": -32601, "message": format!("unsupported client method: {method}") }
                            }),
                        )
                        .await;
                    }
                    continue;
                }

                // 3. Server -> client notification (`session/update`).
                if method == "session/update" {
                    dispatch_session_update(&tab_id, &params, &*on_event);
                }
            }
        });

        Ok(client)
    }

    pub async fn send_request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending_outbound.lock().await;
            map.insert(id, tx);
        }

        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        write_json_line(&self.stdin, &payload).await?;

        let response = if method == "initialize" || method == "session/new" || method == "session/resume" {
            match tokio::time::timeout(std::time::Duration::from_secs(30), rx).await {
                Ok(Ok(res)) => res,
                Ok(Err(_)) => {
                    return Err(WorkspaceError::Acp(format!(
                        "ACP stream closed awaiting {method}"
                    )));
                }
                Err(_) => {
                    let mut map = self.pending_outbound.lock().await;
                    map.remove(&id);
                    return Err(WorkspaceError::Acp(format!(
                        "Timed out (30s) awaiting {method} handshake from CLI"
                    )));
                }
            }
        } else {
            rx.await
                .map_err(|_| WorkspaceError::Acp(format!("ACP stream closed awaiting {method}")))?
        };

        match response {
            Ok(result) => Ok(result),
            Err(err_val) => Err(WorkspaceError::Acp(format!(
                "JSON-RPC error on {method}: {err_val}"
            ))),
        }
    }

    pub async fn send_notification(&self, method: &str, params: Value) -> Result<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        write_json_line(&self.stdin, &payload).await
    }

    /// Standard ACP `initialize` handshake with strict zero-FS, zero-terminal client capabilities.
    pub async fn initialize(&self, extra_meta: Option<Value>) -> Result<Value> {
        let mut client_caps = json!({
            "fs": {
                "readTextFile": false,
                "writeTextFile": false
            },
            "terminal": false
        });
        if let Some(meta) = extra_meta {
            client_caps["_meta"] = meta;
        }
        self.send_request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": client_caps,
                "clientInfo": {
                    "name": "orca-workspace",
                    "version": "0.1.0"
                }
            }),
        )
        .await
    }

    pub async fn respond_permission(
        &self,
        request_id: &str,
        decision: PermissionDecision,
    ) -> Result<()> {
        let pending = {
            let mut map = self.pending_permissions.lock().await;
            map.remove(request_id)
        };
        let Some(req) = pending else {
            return Ok(());
        };
        let payload = json!({
            "jsonrpc": "2.0",
            "id": req.raw_id,
            "result": {
                "outcome": {
                    "outcome": "selected",
                    "optionId": decision.as_acp_option_id()
                }
            }
        });
        write_json_line(&self.stdin, &payload).await
    }

    /// Cancels an active turn.
    /// INVARIANT: Cancels ALL pending `session/request_permission` request IDs locally
    /// BEFORE transmitting `session/cancel` so the agent process cannot deadlock.
    pub async fn cancel_turn(&self, remote_session_id: &str) -> Result<()> {
        let drained: Vec<PendingServerRequest> = {
            let mut map = self.pending_permissions.lock().await;
            map.drain().map(|(_, v)| v).collect()
        };

        for pending in drained {
            let cancel_reply = json!({
                "jsonrpc": "2.0",
                "id": pending.raw_id,
                "result": {
                    "outcome": {
                        "outcome": "cancelled"
                    }
                }
            });
            let _ = write_json_line(&self.stdin, &cancel_reply).await;
        }

        self.send_notification(
            "session/cancel",
            json!({ "sessionId": remote_session_id }),
        )
        .await
    }

    pub async fn pending_permission_count(&self) -> usize {
        self.pending_permissions.lock().await.len()
    }

    pub fn tab_id(&self) -> &str {
        &self.tab_id
    }

    pub fn terminate(&self) {
        self._job.terminate();
    }
}

async fn write_json_line(stdin: &Arc<Mutex<ChildStdin>>, payload: &Value) -> Result<()> {
    let mut line = serde_json::to_string(payload)?;
    line.push('\n');
    let mut guard = stdin.lock().await;
    guard.write_all(line.as_bytes()).await?;
    guard.flush().await?;
    Ok(())
}

fn dispatch_session_update<F: Fn(AcpStreamEvent)>(tab_id: &str, params: &Value, on_event: &F) {
    let update = params.get("update").unwrap_or(params);
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match kind {
        "agent_message_chunk" => {
            if let Some(text) = update
                .pointer("/content/text")
                .or_else(|| update.get("text"))
                .and_then(|v| v.as_str())
            {
                on_event(AcpStreamEvent::TextDelta {
                    tab_id: tab_id.to_string(),
                    text: text.to_string(),
                });
            }
        }
        "agent_thought_chunk" => {
            if let Some(text) = update
                .pointer("/content/text")
                .or_else(|| update.get("text"))
                .and_then(|v| v.as_str())
            {
                on_event(AcpStreamEvent::ThoughtDelta {
                    tab_id: tab_id.to_string(),
                    text: text.to_string(),
                });
            }
        }
        "tool_call" | "tool_call_update" => {
            let call_id = update
                .get("toolCallId")
                .and_then(|v| v.as_str())
                .unwrap_or("call")
                .to_string();
            let title = update
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Tool call")
                .to_string();
            let status = update
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("running")
                .to_string();
            on_event(AcpStreamEvent::ToolCall {
                tab_id: tab_id.to_string(),
                call_id,
                title,
                status,
            });
        }
        "config_option_update" | "config_options_update" => {
            if let Some(opts) = update.get("configOptions") {
                on_event(AcpStreamEvent::ConfigOptionsUpdated {
                    tab_id: tab_id.to_string(),
                    options: parse_config_options(opts),
                });
            }
        }
        _ => {}
    }
}
