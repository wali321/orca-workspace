use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentProvider {
    Agy,
    Copilot,
    Claude,
    Cursor,
    Codex,
    Gemini,
}

impl AgentProvider {
    pub fn all() -> &'static [AgentProvider] {
        &[
            AgentProvider::Agy,
            AgentProvider::Copilot,
            AgentProvider::Claude,
            AgentProvider::Cursor,
            AgentProvider::Codex,
            AgentProvider::Gemini,
        ]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            AgentProvider::Agy => "agy",
            AgentProvider::Copilot => "copilot",
            AgentProvider::Claude => "claude",
            AgentProvider::Cursor => "cursor",
            AgentProvider::Codex => "codex",
            AgentProvider::Gemini => "gemini",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "copilot" => AgentProvider::Copilot,
            "claude" => AgentProvider::Claude,
            "cursor" => AgentProvider::Cursor,
            "codex" => AgentProvider::Codex,
            "gemini" => AgentProvider::Gemini,
            _ => AgentProvider::Agy,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AgentProvider::Agy => "Antigravity (agy)",
            AgentProvider::Copilot => "GitHub Copilot",
            AgentProvider::Claude => "Claude Code",
            AgentProvider::Cursor => "Cursor Agent",
            AgentProvider::Codex => "OpenAI Codex",
            AgentProvider::Gemini => "Gemini CLI",
        }
    }

    pub fn install_hint(&self) -> &'static str {
        match self {
            AgentProvider::Agy => "Install Google Antigravity CLI (agy.exe)",
            AgentProvider::Copilot => "Install GitHub Copilot CLI (copilot.exe)",
            AgentProvider::Claude => "npm install -g @anthropic-ai/claude-code",
            AgentProvider::Cursor => "Install Cursor Agent CLI (cursor-agent)",
            AgentProvider::Codex => "npm install -g @openai/codex",
            AgentProvider::Gemini => "npm install -g @google/gemini-cli",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    AllowOnce,
    RejectOnce,
}

impl PermissionDecision {
    pub fn as_acp_option_id(&self) -> &'static str {
        match self {
            PermissionDecision::AllowOnce => "allow_once",
            PermissionDecision::RejectOnce => "reject_once",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigOptionValue {
    pub value: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigOption {
    pub id: String,
    pub category: Option<String>,
    pub name: Option<String>,
    pub current_value: Option<String>,
    pub options: Vec<AcpConfigOptionValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub provider: AgentProvider,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionRecord {
    pub id: String,
    pub tab_id: String,
    pub worktree_id: String,
    pub provider: AgentProvider,
    pub remote_session_id: Option<String>,
    pub model_id: Option<String>,
    pub thought_level: Option<String>,
    pub effort_preset_id: Option<String>,
    pub overlay_path: Option<String>,
    pub config_options: Vec<AcpConfigOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchReceipt {
    pub tab_id: String,
    pub provider: AgentProvider,
    pub original_bytes: usize,
    pub spilled_to_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AcpStreamEvent {
    TextDelta {
        #[serde(rename = "tabId")]
        tab_id: String,
        text: String,
    },
    ThoughtDelta {
        #[serde(rename = "tabId")]
        tab_id: String,
        text: String,
    },
    ToolCall {
        #[serde(rename = "tabId")]
        tab_id: String,
        #[serde(rename = "callId")]
        call_id: String,
        title: String,
        status: String,
    },
    PermissionRequest {
        #[serde(rename = "tabId")]
        tab_id: String,
        #[serde(rename = "requestId")]
        request_id: String,
        summary: String,
        options: Vec<PermissionDecision>,
    },
    ConfigOptionsUpdated {
        #[serde(rename = "tabId")]
        tab_id: String,
        options: Vec<AcpConfigOption>,
    },
    TurnComplete {
        #[serde(rename = "tabId")]
        tab_id: String,
        #[serde(rename = "stopReason")]
        stop_reason: String,
    },
    RateLimited {
        #[serde(rename = "tabId")]
        tab_id: String,
        provider: AgentProvider,
        #[serde(rename = "retryAfterSecs")]
        retry_after_secs: i64,
        #[serde(rename = "cooldownUntil")]
        cooldown_until: String,
    },
    SpilledPrompt {
        #[serde(rename = "tabId")]
        tab_id: String,
        #[serde(rename = "tempFilePath")]
        temp_file_path: String,
        #[serde(rename = "originalBytes")]
        original_bytes: usize,
    },
    Error {
        #[serde(rename = "tabId")]
        tab_id: String,
        code: String,
        message: String,
    },
}

/// Parses `configOptions` array returned by ACP `session/new`, `session/resume`, or `session/update`.
pub fn parse_config_options(value: &Value) -> Vec<AcpConfigOption> {
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_string();
            let category = item
                .get("category")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let current_value = item
                .get("currentValue")
                .or_else(|| item.get("value"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let options = item
                .get("options")
                .and_then(|v| v.as_array())
                .map(|opts| {
                    opts.iter()
                        .filter_map(|o| {
                            if let Some(s) = o.as_str() {
                                Some(AcpConfigOptionValue {
                                    value: s.to_string(),
                                    label: Some(s.to_string()),
                                })
                            } else {
                                let val = o.get("value").or_else(|| o.get("id"))?.as_str()?;
                                let label = o
                                    .get("name")
                                    .or_else(|| o.get("label"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                Some(AcpConfigOptionValue {
                                    value: val.to_string(),
                                    label,
                                })
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();

            Some(AcpConfigOption {
                id,
                category,
                name,
                current_value,
                options,
            })
        })
        .collect()
}
