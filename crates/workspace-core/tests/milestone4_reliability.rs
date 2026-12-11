use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tempfile::TempDir;
use workspace_core::acp::agy::{AGY_PROMPT_SPILL_LIMIT_BYTES, prepare_agy_prompt};
use workspace_core::acp::client::AcpJsonRpcClient;
use workspace_core::acp::copilot::{
    COPILOT_COMPACT_PROMPT_LIMIT_BYTES, check_copilot_dispatch_guard,
};
use workspace_core::acp::protocol::AcpStreamEvent;
use workspace_core::db::WorkspaceDb;
use workspace_core::error::WorkspaceError;

#[test]
fn agy_200kb_prompt_spills_automatically_and_copilot_rejects_over_16kb() {
    // 1. agy 200 KB prompt spill
    let temp = TempDir::new().expect("tempdir");
    let payload_200kb = "X".repeat(200 * 1024);
    assert!(payload_200kb.len() > AGY_PROMPT_SPILL_LIMIT_BYTES);

    let prepared = prepare_agy_prompt(&payload_200kb, temp.path()).expect("prepare_agy_prompt");
    assert_eq!(prepared.original_bytes, 200 * 1024);
    let spill_file = prepared
        .spilled_file
        .expect("200 KB prompt must spill to temp file");
    assert!(spill_file.is_file(), "spill file must exist on disk");
    assert_eq!(
        std::fs::read_to_string(&spill_file)
            .expect("read spill")
            .len(),
        200 * 1024
    );
    assert!(
        prepared.text.len() < 1024,
        "inline ACP reference prompt must stay compact"
    );

    // 2. copilot >16 KB compact-prompt guard
    let db = WorkspaceDb::open_in_memory().expect("db");
    let at_ceiling = "C".repeat(COPILOT_COMPACT_PROMPT_LIMIT_BYTES);
    assert!(check_copilot_dispatch_guard(&db, &at_ceiling).is_ok());

    let over_ceiling = "C".repeat(COPILOT_COMPACT_PROMPT_LIMIT_BYTES + 1);
    let err = check_copilot_dispatch_guard(&db, &over_ceiling)
        .expect_err("copilot must reject >16 KB prompt");
    assert!(matches!(err, WorkspaceError::Quota(_)));
}

#[tokio::test]
async fn acp_cancel_turn_cancels_pending_permissions_before_session_cancel() {
    let temp = TempDir::new().expect("tempdir");
    let log_file = temp.path().join("acp_order.log");
    let script_file = temp.path().join("mock_acp.mjs");

    // Minimal Node.js mock ACP agent over stdio:
    // 1. Emits a `session/request_permission` (id: 99) immediately upon boot.
    // 2. Logs every received JSON-RPC line in order to `acp_order.log`.
    let mock_js = format!(
        r#"
import fs from 'node:fs';
import readline from 'node:readline';
const logPath = {};
process.stdout.write(JSON.stringify({{
  jsonrpc: "2.0",
  id: 99,
  method: "session/request_permission",
  params: {{ toolCall: {{ title: "Run cargo test" }} }}
}}) + "\n");
const rl = readline.createInterface({{ input: process.stdin }});
rl.on('line', (line) => {{
  fs.appendFileSync(logPath, line + "\n");
  if (line.includes('"session/cancel"')) {{
    setTimeout(() => process.exit(0), 50);
  }}
}});
"#,
        serde_json::to_string(&log_file.to_string_lossy().into_owned()).unwrap()
    );
    std::fs::write(&script_file, mock_js).expect("write mock_acp.mjs");

    let saw_perm = Arc::new(Mutex::new(false));
    let saw_perm_cb = Arc::clone(&saw_perm);

    let client = AcpJsonRpcClient::spawn(
        "tab-cancel-order".into(),
        Path::new("node"),
        &[script_file.to_string_lossy().into_owned()],
        temp.path(),
        &[],
        &[],
        move |ev| {
            if matches!(ev, AcpStreamEvent::PermissionRequest { .. }) {
                *saw_perm_cb.lock().unwrap() = true;
            }
        },
    )
    .await
    .expect("spawn mock ACP node process");

    // Wait up to 3s for the permission request to arrive.
    for _ in 0..60 {
        if *saw_perm.lock().unwrap() && client.pending_permission_count().await == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(client.pending_permission_count().await, 1);

    // Call cancel_turn -> MUST cancel pending permission id 99 BEFORE sending session/cancel.
    client
        .cancel_turn("sess-123")
        .await
        .expect("cancel_turn");
    assert_eq!(client.pending_permission_count().await, 0);

    // Wait briefly for mock script to flush log file.
    for _ in 0..40 {
        if let Ok(text) = std::fs::read_to_string(&log_file) {
            if text.lines().count() >= 2 {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let lines: Vec<String> = std::fs::read_to_string(&log_file)
        .expect("read acp_order.log")
        .lines()
        .map(|s| s.to_string())
        .collect();
    assert!(lines.len() >= 2, "expected >=2 JSON-RPC messages, got {lines:?}");
    assert!(
        lines[0].contains("\"id\":99") && lines[0].contains("\"cancelled\""),
        "first message must cancel pending permission 99, got: {}",
        lines[0]
    );
    assert!(
        lines[1].contains("\"method\":\"session/cancel\""),
        "second message must be session/cancel, got: {}",
        lines[1]
    );

    client.terminate();
}
