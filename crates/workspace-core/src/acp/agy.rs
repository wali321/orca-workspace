use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::acp::protocol::AcpConfigOption;
use crate::db::quota::EffortPresetRecord;
use crate::error::{Result, WorkspaceError};

/// Antigravity (`agy`) prompt size guard ceiling: 185 KB.
/// Prompts exceeding this threshold automatically spill into a restricted temp file
/// under `%LOCALAPPDATA%\orca-workspace\tmp\` and dispatch a compact file reference.
pub const AGY_PROMPT_SPILL_LIMIT_BYTES: usize = 185 * 1024;

#[derive(Debug, Clone)]
pub struct PreparedPrompt {
    pub text: String,
    pub original_bytes: usize,
    pub spilled_file: Option<PathBuf>,
}

/// Enforces the 185 KB `agy` prompt size guard.
/// Oversized prompts/diffs are written to a restricted temp file and replaced with
/// a concise file reference pointing `agy` to read the payload directly.
pub fn prepare_agy_prompt(prompt: &str, spill_dir: &Path) -> Result<PreparedPrompt> {
    let original_bytes = prompt.len();
    if original_bytes <= AGY_PROMPT_SPILL_LIMIT_BYTES {
        return Ok(PreparedPrompt {
            text: prompt.to_string(),
            original_bytes,
            spilled_file: None,
        });
    }

    std::fs::create_dir_all(spill_dir)?;
    let file_name = format!("agy-prompt-{}.md", Uuid::now_v7());
    let spill_path = spill_dir.join(file_name);
    std::fs::write(&spill_path, prompt)?;

    let reference = format!(
        "The full prompt/diff payload ({original_bytes} bytes, exceeding the 185 KB ACP inline guard) \
         has been written to `{}`. Please read that file completely and execute the instructions inside it.",
        spill_path.display()
    );

    Ok(PreparedPrompt {
        text: reference,
        original_bytes,
        spilled_file: Some(spill_path),
    })
}

/// Normalizes a requested thought level (including Gemini's `xhigh` vs Claude's `max`)
/// against the live options advertised by `session/new` / `session/resume`.
pub fn resolve_live_thought_level(
    requested: &str,
    config_options: &[AcpConfigOption],
) -> Option<(String, String)> {
    let opt = config_options
        .iter()
        .find(|o| o.category.as_deref() == Some("thought_level") || o.id == "thought_level")?;

    let req_lower = requested.to_ascii_lowercase();
    let candidates: Vec<&str> = match req_lower.as_str() {
        "max" => vec!["max", "xhigh", "high"],
        "xhigh" => vec!["xhigh", "max", "high"],
        "high" => vec!["high", "xhigh", "medium"],
        "medium" => vec!["medium", "low"],
        "low" => vec!["low", "minimal"],
        other => vec![other],
    };

    for cand in candidates {
        if let Some(matched) = opt
            .options
            .iter()
            .find(|v| v.value.eq_ignore_ascii_case(cand))
        {
            return Some((opt.id.clone(), matched.value.clone()));
        }
    }

    None
}

/// Tier 2 Effort Shifter: reads the user's real `~/.gemini/antigravity-cli/settings.json`,
/// preserves all existing keys (especially `trustedWorkspaces` and any live `orchestrator` schema),
/// merges the preset's planner/executor configuration, and writes an isolated per-preset
/// overlay file under `%LOCALAPPDATA%\orca-workspace\overlays\<preset_id>.json`.
pub fn write_effort_settings_overlay(
    user_settings_path: &Path,
    overlays_dir: &Path,
    preset: &EffortPresetRecord,
    manual_planner: Option<&str>,
    manual_executor: Option<&str>,
) -> Result<PathBuf> {
    std::fs::create_dir_all(overlays_dir)?;

    let mut root: Map<String, Value> = if user_settings_path.is_file() {
        let raw = std::fs::read_to_string(user_settings_path)?;
        serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        Map::new()
    };

    let planner = manual_planner.unwrap_or(&preset.planner_spec);
    let executor = manual_executor.unwrap_or(&preset.executor_spec);

    // Deep-merge onto existing `orchestrator` object if present, otherwise create structured block
    // while keeping top-level `model` and `trustedWorkspaces` intact.
    let mut orch = root
        .get("orchestrator")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    orch.insert("planner".to_string(), json!(planner));
    orch.insert("executor".to_string(), json!(executor));

    // Apply any explicit custom JSON overrides stored on the preset.
    if let Ok(Value::Object(extra)) = serde_json::from_str::<Value>(&preset.settings_overlay_json) {
        for (k, v) in extra {
            orch.insert(k, v);
        }
    }

    root.insert("orchestrator".to_string(), Value::Object(orch));

    let safe_id: String = preset
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let overlay_path = overlays_dir.join(format!("agy-preset-{safe_id}.json"));
    let serialized = serde_json::to_string_pretty(&Value::Object(root))?;
    std::fs::write(&overlay_path, serialized)?;
    Ok(overlay_path)
}

/// Builds the unmodified CLI arguments for spawning `agy acp --process-per-session --stdio`.
/// Note: `agy.exe acp` (v1.5.25+) does not accept `--settings`; preset configs are persisted
/// to `%LOCALAPPDATA%\orca-workspace\overlays\` and applied live via Tier 1 ACP `session/set_config_option`.
pub fn build_agy_acp_args(_overlay_path: Option<&Path>) -> Vec<String> {
    vec![
        "acp".to_string(),
        "--process-per-session".to_string(),
        "--stdio".to_string(),
    ]
}

/// Validates that an `agy` binary path is configured before spawn.
pub fn require_agy_bin(bin: &Option<PathBuf>) -> Result<PathBuf> {
    bin.clone().ok_or_else(|| {
        WorkspaceError::NotFound(
            "agy.exe not found on PATH or %LOCALAPPDATA%\\agy\\bin\\agy.exe".into(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn spills_prompt_over_185kb_to_temp_file() {
        let temp = TempDir::new().unwrap();
        let big = "A".repeat(200 * 1024);
        let prepared = prepare_agy_prompt(&big, temp.path()).unwrap();
        assert_eq!(prepared.original_bytes, 200 * 1024);
        let spill_path = prepared.spilled_file.expect("must spill >185KB prompt");
        assert!(spill_path.is_file());
        assert_eq!(std::fs::read_to_string(&spill_path).unwrap().len(), 200 * 1024);
        assert!(prepared.text.len() < 1024);
    }

    #[test]
    fn preserves_live_settings_keys_in_overlay() {
        let temp = TempDir::new().unwrap();
        let live_settings = temp.path().join("settings.json");
        std::fs::write(
            &live_settings,
            r#"{"model":"Orchestrator (Neon)","trustedWorkspaces":["C:\\Users\\DELL"]}"#,
        )
        .unwrap();

        let preset = EffortPresetRecord {
            id: "deep-plan".into(),
            label: "Deep Plan / Fast Exec".into(),
            planner_spec: "gemini-4-carbon:high".into(),
            executor_spec: "gemini-4-hydrogen:medium".into(),
            live_model: None,
            live_thought_level: Some("high".into()),
            settings_overlay_json: "{}".into(),
            is_builtin: true,
            sort_order: 2,
        };

        let overlay = write_effort_settings_overlay(&live_settings, temp.path(), &preset, None, None).unwrap();
        let parsed: Value = serde_json::from_str(&std::fs::read_to_string(overlay).unwrap()).unwrap();
        assert_eq!(parsed["model"], "Orchestrator (Neon)");
        assert_eq!(parsed["trustedWorkspaces"][0], r"C:\Users\DELL");
        assert_eq!(parsed["orchestrator"]["planner"], "gemini-4-carbon:high");
        assert_eq!(parsed["orchestrator"]["executor"], "gemini-4-hydrogen:medium");
    }
}
