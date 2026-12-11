use std::path::{Path, PathBuf};

use crate::acp::protocol::AgentProvider;

/// Resolved runtime paths for binaries, SQLite DB, overlays, and temp spill files.
#[derive(Debug, Clone)]
pub struct WorkspacePaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub overlays_dir: PathBuf,
    pub spill_tmp_dir: PathBuf,
    pub agy_settings_path: PathBuf,
    pub git_bin: PathBuf,
    pub agy_bin: Option<PathBuf>,
    pub copilot_bin: Option<PathBuf>,
    pub claude_bin: Option<PathBuf>,
    pub cursor_bin: Option<PathBuf>,
    pub codex_bin: Option<PathBuf>,
    pub gemini_bin: Option<PathBuf>,
}

impl WorkspacePaths {
    /// Discover standard Windows paths passively via filesystem stat (never executes CLIs).
    pub fn discover() -> Self {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let app_data = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let user_profile = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let npm_global = app_data.join("npm");

        let data_dir = local_app_data.join("orca-workspace");
        let db_path = data_dir.join("workspace.db");
        let overlays_dir = data_dir.join("overlays");
        let spill_tmp_dir = data_dir.join("tmp");
        let agy_settings_path = user_profile
            .join(".gemini")
            .join("antigravity-cli")
            .join("settings.json");

        let git_bin = resolve_git_bin();
        let agy_bin = resolve_agy_bin(&local_app_data);
        let copilot_bin = resolve_copilot_bin(&local_app_data);
        let claude_bin = resolve_cli_candidates(
            &[
                local_app_data.join("AnthropicClaude").join("claude.exe"),
                user_profile.join(".claude").join("local").join("claude.exe"),
                npm_global.join("claude.cmd"),
            ],
            &["claude.exe", "claude.cmd"],
        );
        let cursor_bin = resolve_cli_candidates(
            &[
                local_app_data.join("Cursor").join("resources").join("app").join("bin").join("cursor-agent.cmd"),
                local_app_data.join("Programs").join("cursor").join("resources").join("app").join("bin").join("cursor-agent.cmd"),
                npm_global.join("cursor-agent.cmd"),
            ],
            &["cursor-agent.exe", "cursor-agent.cmd"],
        );
        let codex_bin = resolve_cli_candidates(
            &[npm_global.join("codex.cmd")],
            &["codex.exe", "codex.cmd"],
        );
        let gemini_bin = resolve_cli_candidates(
            &[npm_global.join("gemini.cmd")],
            &["gemini.exe", "gemini.cmd"],
        );

        Self {
            data_dir,
            db_path,
            overlays_dir,
            spill_tmp_dir,
            agy_settings_path,
            git_bin,
            agy_bin,
            copilot_bin,
            claude_bin,
            cursor_bin,
            codex_bin,
            gemini_bin,
        }
    }

    pub fn provider_bin(&self, provider: AgentProvider) -> Option<&PathBuf> {
        match provider {
            AgentProvider::Agy => self.agy_bin.as_ref(),
            AgentProvider::Copilot => self.copilot_bin.as_ref(),
            AgentProvider::Claude => self.claude_bin.as_ref(),
            AgentProvider::Cursor => self.cursor_bin.as_ref(),
            AgentProvider::Codex => self.codex_bin.as_ref(),
            AgentProvider::Gemini => self.gemini_bin.as_ref(),
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.overlays_dir)?;
        std::fs::create_dir_all(&self.spill_tmp_dir)?;
        Ok(())
    }
}

fn resolve_git_bin() -> PathBuf {
    if let Some(found) = find_in_path("git.exe") {
        return found;
    }
    PathBuf::from("git.exe")
}

fn resolve_agy_bin(local_app_data: &Path) -> Option<PathBuf> {
    let direct = local_app_data.join("agy").join("bin").join("agy.exe");
    if direct.is_file() {
        return Some(direct);
    }
    find_in_path("agy.exe")
}

/// Prefer the direct native GitHubCopilotCLI binary over VS Code's copilot-shim
/// to avoid shim indirection under Win32 Job Object process-tree supervision.
fn resolve_copilot_bin(local_app_data: &Path) -> Option<PathBuf> {
    let native = local_app_data.join("GitHubCopilotCLI").join("copilot.exe");
    if native.is_file() {
        return Some(native);
    }
    let all = find_all_in_path("copilot.exe");
    if let Some(non_shim) = all.iter().find(|p| {
        !p.to_string_lossy()
            .to_ascii_lowercase()
            .contains("copilot-shim")
    }) {
        return Some(non_shim.clone());
    }
    all.into_iter().next()
}

fn resolve_cli_candidates(direct_paths: &[PathBuf], path_names: &[&str]) -> Option<PathBuf> {
    for p in direct_paths {
        if p.is_file() {
            return Some(p.clone());
        }
    }
    for name in path_names {
        if let Some(found) = find_in_path(name) {
            return Some(found);
        }
    }
    None
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    find_all_in_path(exe_name).into_iter().next()
}

fn find_all_in_path(exe_name: &str) -> Vec<PathBuf> {
    let mut results = Vec::new();
    let Some(path_var) = std::env::var_os("PATH") else {
        return results;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            results.push(candidate);
        }
    }
    results
}
