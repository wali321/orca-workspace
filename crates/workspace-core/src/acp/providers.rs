use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::acp::agy::{build_agy_acp_args, require_agy_bin};
use crate::acp::copilot::{
    COPILOT_STRIPPED_ENV_VARS, build_copilot_acp_args, require_copilot_bin,
};
use crate::acp::protocol::AgentProvider;
use crate::config::WorkspacePaths;
use crate::error::{Result, WorkspaceError};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: AgentProvider,
    pub label: String,
    pub short_label: String,
    pub detected: bool,
    pub binary_path: Option<String>,
    pub install_hint: String,
}

#[derive(Debug, Clone)]
pub struct ProviderLaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env_set: Vec<(&'static str, &'static str)>,
    pub env_remove: Vec<&'static str>,
}

/// Lists all supported ACP providers with passive binary detection status and install hints.
pub fn list_provider_statuses(paths: &WorkspacePaths) -> Vec<ProviderStatus> {
    AgentProvider::all()
        .iter()
        .copied()
        .map(|provider| {
            let bin = paths.provider_bin(provider);
            ProviderStatus {
                id: provider,
                label: provider.display_name().to_string(),
                short_label: provider.as_str().to_string(),
                detected: bin.is_some(),
                binary_path: bin.map(|p| p.to_string_lossy().into_owned()),
                install_hint: provider.install_hint().to_string(),
            }
        })
        .collect()
}

/// Resolves the exact spawn command, arguments, and environment policy for any supported provider.
/// On Windows, npm-installed `.cmd` shims (e.g., `claude.cmd`, `codex.cmd`, `gemini.cmd`) are
/// wrapped cleanly via `cmd.exe /C` so `tokio::process::Command` spawns them reliably under Job Objects.
pub fn resolve_provider_launch(
    paths: &WorkspacePaths,
    provider: AgentProvider,
    overlay_path: Option<&Path>,
) -> Result<ProviderLaunchSpec> {
    match provider {
        AgentProvider::Agy => {
            let bin = require_agy_bin(&paths.agy_bin)?;
            Ok(wrap_if_cmd_shim(
                bin,
                build_agy_acp_args(overlay_path),
                vec![("AGY_CLI_DISABLE_AUTO_UPDATE", "true")],
                vec![],
            ))
        }
        AgentProvider::Copilot => {
            let bin = require_copilot_bin(&paths.copilot_bin)?;
            Ok(wrap_if_cmd_shim(
                bin,
                build_copilot_acp_args(),
                vec![],
                COPILOT_STRIPPED_ENV_VARS.to_vec(),
            ))
        }
        AgentProvider::Claude => {
            let bin = paths.claude_bin.clone().ok_or_else(|| {
                WorkspaceError::NotFound(format!(
                    "Claude Code CLI not found on PATH. Install: {}",
                    provider.install_hint()
                ))
            })?;
            Ok(wrap_if_cmd_shim(
                bin,
                vec!["--acp".to_string()],
                vec![("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")],
                vec![],
            ))
        }
        AgentProvider::Cursor => {
            let bin = paths.cursor_bin.clone().ok_or_else(|| {
                WorkspaceError::NotFound(format!(
                    "Cursor Agent CLI not found on PATH. Install: {}",
                    provider.install_hint()
                ))
            })?;
            Ok(wrap_if_cmd_shim(
                bin,
                vec!["acp".to_string()],
                vec![],
                vec![],
            ))
        }
        AgentProvider::Codex => {
            let bin = paths.codex_bin.clone().ok_or_else(|| {
                WorkspaceError::NotFound(format!(
                    "OpenAI Codex CLI not found on PATH. Install: {}",
                    provider.install_hint()
                ))
            })?;
            Ok(wrap_if_cmd_shim(
                bin,
                vec!["--acp".to_string()],
                vec![],
                vec![],
            ))
        }
        AgentProvider::Gemini => {
            let bin = paths.gemini_bin.clone().ok_or_else(|| {
                WorkspaceError::NotFound(format!(
                    "Google Gemini CLI not found on PATH. Install: {}",
                    provider.install_hint()
                ))
            })?;
            Ok(wrap_if_cmd_shim(
                bin,
                vec!["--experimental-acp".to_string()],
                vec![],
                vec![],
            ))
        }
    }
}

fn wrap_if_cmd_shim(
    bin: PathBuf,
    args: Vec<String>,
    env_set: Vec<(&'static str, &'static str)>,
    env_remove: Vec<&'static str>,
) -> ProviderLaunchSpec {
    let is_cmd = bin
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        .unwrap_or(false);

    if cfg!(windows) && is_cmd {
        let mut wrapped = vec!["/C".to_string(), bin.to_string_lossy().into_owned()];
        wrapped.extend(args);
        ProviderLaunchSpec {
            program: PathBuf::from("cmd.exe"),
            args: wrapped,
            env_set,
            env_remove,
        }
    } else {
        ProviderLaunchSpec {
            program: bin,
            args,
            env_set,
            env_remove,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_windows_cmd_shims_cleanly() {
        let spec = wrap_if_cmd_shim(
            PathBuf::from(r"C:\Users\DELL\AppData\Roaming\npm\claude.cmd"),
            vec!["--acp".into()],
            vec![],
            vec![],
        );
        if cfg!(windows) {
            assert_eq!(spec.program, PathBuf::from("cmd.exe"));
            assert_eq!(spec.args[0], "/C");
            assert!(spec.args[1].ends_with("claude.cmd"));
            assert_eq!(spec.args[2], "--acp");
        }
    }
}
