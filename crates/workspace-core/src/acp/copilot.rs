use std::path::PathBuf;

use serde_json::{Value, json};

use crate::db::WorkspaceDb;
use crate::error::{Result, WorkspaceError};

/// GitHub Copilot Free-tier compact-prompt ceiling: 16 KB.
pub const COPILOT_COMPACT_PROMPT_LIMIT_BYTES: usize = 16 * 1024;

/// Unmodified Copilot CLI ACP launch arguments.
pub fn build_copilot_acp_args() -> Vec<String> {
    vec!["--no-auto-update".to_string(), "--acp".to_string()]
}

/// Environment variables that MUST be stripped from Copilot child processes.
pub const COPILOT_STRIPPED_ENV_VARS: &[&str] = &["COPILOT_ALLOW_ALL"];

/// Returns the non-interactive capability metadata required for Copilot CLI probes
/// (`list_models`, `list_sessions`).
pub fn copilot_non_interactive_meta() -> Value {
    json!({
        "github.com/copilot": {
            "interactive": false
        }
    })
}

/// Validates both the 16 KB compact-prompt ceiling and the timed 429 Circuit Breaker
/// before dispatching a prompt to GitHub Copilot CLI.
pub fn check_copilot_dispatch_guard(db: &WorkspaceDb, prompt: &str) -> Result<()> {
    let bytes = prompt.len();
    if bytes > COPILOT_COMPACT_PROMPT_LIMIT_BYTES {
        return Err(WorkspaceError::Quota(format!(
            "Prompt size ({bytes} bytes) exceeds Copilot Free-tier 16 KB compact ceiling ({COPILOT_COMPACT_PROMPT_LIMIT_BYTES} bytes). Reroute to agy."
        )));
    }

    let status = db.get_copilot_quota_status()?;
    if status.circuit_open {
        return Err(WorkspaceError::Quota(format!(
            "Copilot Quota Circuit Breaker is open for {}s more. Reroute to agy.",
            status.remaining_cooldown_secs
        )));
    }

    Ok(())
}

/// Parses an HTTP 429 / rate-limit error string to extract the cooldown duration in seconds.
/// Falls back to 60 seconds if no explicit duration is present.
pub fn parse_rate_limit_cooldown_secs(error_message: &str) -> Option<i64> {
    let lower = error_message.to_ascii_lowercase();
    let is_rate_limited = lower.contains("429")
        || lower.contains("rate limit")
        || lower.contains("rate_limit")
        || lower.contains("too many requests")
        || lower.contains("quota");

    if !is_rate_limited {
        return None;
    }

    // Look for "retry-after: N", "retry after N", "in N seconds", or "in N minutes"
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|s| !s.is_empty())
        .collect();

    for window in tokens.windows(2) {
        if let Ok(num) = window[0].parse::<i64>() {
            if window[1].starts_with("sec") || window[1] == "s" {
                return Some(num.max(1));
            }
            if window[1].starts_with("min") || window[1] == "m" {
                return Some((num * 60).max(1));
            }
        }
        if (window[0] == "retry-after" || window[0] == "after") && window[1].parse::<i64>().is_ok()
        {
            return Some(window[1].parse::<i64>().unwrap_or(60).max(1));
        }
    }

    Some(60)
}

/// Checks if a JSON-RPC error indicates `-32602` (Invalid Params), e.g., when `"auto"`
/// is rejected by `session/set_model`.
pub fn is_invalid_params_error(err: &WorkspaceError) -> bool {
    let msg = err.to_string();
    msg.contains("-32602") || msg.to_ascii_lowercase().contains("invalid params")
}

pub fn require_copilot_bin(bin: &Option<PathBuf>) -> Result<PathBuf> {
    bin.clone().ok_or_else(|| {
        WorkspaceError::NotFound(
            "copilot.exe not found at %LOCALAPPDATA%\\GitHubCopilotCLI\\copilot.exe or PATH".into(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_16kb_compact_prompt_ceiling() {
        let db = WorkspaceDb::open_in_memory().unwrap();
        let ok_prompt = "x".repeat(16 * 1024);
        assert!(check_copilot_dispatch_guard(&db, &ok_prompt).is_ok());

        let too_big = "x".repeat(16 * 1024 + 1);
        let err = check_copilot_dispatch_guard(&db, &too_big).unwrap_err();
        assert!(matches!(err, WorkspaceError::Quota(_)));
    }

    #[test]
    fn opens_circuit_breaker_on_429_and_parses_cooldown() {
        assert_eq!(
            parse_rate_limit_cooldown_secs("HTTP 429 Too Many Requests: Retry-After: 45"),
            Some(45)
        );
        assert_eq!(
            parse_rate_limit_cooldown_secs("Rate limit exceeded, try again in 3 minutes"),
            Some(180)
        );

        let db = WorkspaceDb::open_in_memory().unwrap();
        let status = db
            .record_copilot_rate_limit(None, 120, r#"{"code":429}"#)
            .unwrap();
        assert!(status.circuit_open);
        assert!(status.remaining_cooldown_secs > 0);
        assert!(check_copilot_dispatch_guard(&db, "short prompt").is_err());
    }
}
