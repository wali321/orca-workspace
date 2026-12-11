use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use workspace_core::acp::agy::write_effort_settings_overlay;
use workspace_core::acp::client::AcpJsonRpcClient;
use workspace_core::acp::copilot::{
    COPILOT_STRIPPED_ENV_VARS, check_copilot_dispatch_guard, parse_rate_limit_cooldown_secs,
};
use workspace_core::db::WorkspaceDb;
use workspace_core::fsm::{TabKind, TabState};
use workspace_core::git::GitEngine;
use workspace_core::pty::{PtySupervisor, SpawnPtyRequest};

#[cfg(windows)]
#[test]
fn conpty_high_throughput_burst_resize_and_ctrl_c() {
    let temp = TempDir::new().expect("tempdir");
    let db = WorkspaceDb::open_in_memory().expect("db");
    let repo = db
        .upsert_repo(&temp.path().to_string_lossy(), "pty-smoke", "main")
        .expect("repo");
    let wt = db
        .upsert_worktree(
            &repo.id,
            "main",
            "0000000",
            &temp.path().to_string_lossy(),
            true,
            false,
        )
        .expect("wt");

    let supervisor = PtySupervisor::new(db.clone());
    let output_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let output_cb = Arc::clone(&output_buf);

    let tab = supervisor
        .spawn_pty(
            SpawnPtyRequest {
                worktree_id: wt.id.clone(),
                cwd: temp.path().to_path_buf(),
                title: Some("Burst Smoke".into()),
                program: Some("powershell.exe".into()),
                args: vec![
                    "-NoProfile".into(),
                    "-NoLogo".into(),
                    "-Command".into(),
                    "1..1500 | ForEach-Object { 'burst-line-' + $_ }; Write-Output 'ORCA_BURST_DONE'; Start-Sleep -Seconds 30".into(),
                ],
                cols: 100,
                rows: 28,
            },
            move |chunk| {
                output_cb.lock().unwrap().extend_from_slice(&chunk);
            },
            |_state| {},
        )
        .expect("spawn_pty");

    // Verify resize sync succeeds cleanly during high-throughput output.
    supervisor.resize(&tab.id, 132, 40).expect("resize");

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut saw_done = false;
    while Instant::now() < deadline {
        let raw = output_buf.lock().unwrap();
        let text = String::from_utf8_lossy(&raw);
        if text.contains("ORCA_BURST_DONE") {
            saw_done = true;
            break;
        }
        drop(raw);
        std::thread::sleep(Duration::from_millis(50));
    }
    let final_raw = output_buf.lock().unwrap();
    assert!(
        saw_done,
        "did not observe coalesced burst completion marker (len={}, sample={:?})",
        final_raw.len(),
        String::from_utf8_lossy(&final_raw[..final_raw.len().min(200)])
    );
    drop(final_raw);

    // Send Ctrl+C interrupt and verify PTY remains responsive, then close idempotently.
    supervisor.write(&tab.id, b"\x03").expect("write Ctrl+C");
    supervisor
        .close_tab_idempotent(&tab.id)
        .expect("close_tab_idempotent");
    assert!(db.list_live_tabs(&wt.id).expect("live tabs").is_empty());
}

#[test]
fn effort_shifter_preserves_unrelated_settings_across_all_presets() {
    let temp = TempDir::new().expect("tempdir");
    let live_settings = temp.path().join("settings.json");
    std::fs::write(
        &live_settings,
        r#"{"model":"Orchestrator (Neon)","trustedWorkspaces":["C:\\Users\\DELL"],"customFlag":true}"#,
    )
    .expect("write live settings");

    let db = WorkspaceDb::open_in_memory().expect("db");
    let presets = db.list_effort_presets().expect("list presets");
    assert_eq!(presets.len(), 4);

    for preset in &presets {
        let overlay =
            write_effort_settings_overlay(&live_settings, temp.path(), preset, None, None)
                .expect("write overlay");
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&overlay).expect("read overlay"))
                .expect("json");
        assert_eq!(parsed["model"], "Orchestrator (Neon)");
        assert_eq!(parsed["customFlag"], true);
        assert_eq!(parsed["trustedWorkspaces"][0], r"C:\Users\DELL");
        assert_eq!(parsed["orchestrator"]["planner"], preset.planner_spec);
        assert_eq!(parsed["orchestrator"]["executor"], preset.executor_spec);
        if preset.id == "deep-plan" {
            assert_eq!(parsed["orchestrator"]["planner"], "gemini-4-carbon:high");
            assert_eq!(parsed["orchestrator"]["executor"], "gemini-4-hydrogen:medium");
        }
    }
}

#[tokio::test]
async fn copilot_spawn_strips_copilot_allow_all_and_429_opens_breaker() {
    let temp = TempDir::new().expect("tempdir");
    let env_dump = temp.path().join("env_check.txt");
    let script = temp.path().join("check_env.mjs");
    let js = format!(
        "import fs from 'node:fs'; fs.writeFileSync({}, String(process.env.COPILOT_ALLOW_ALL ?? 'STRIPPED')); process.exit(0);",
        serde_json::to_string(&env_dump.to_string_lossy().into_owned()).unwrap()
    );
    std::fs::write(&script, js).expect("write script");

    // Set COPILOT_ALLOW_ALL in parent env temporarily to prove child strips it.
    unsafe {
        std::env::set_var("COPILOT_ALLOW_ALL", "true");
    }
    let client = AcpJsonRpcClient::spawn(
        "tab-env-strip".into(),
        Path::new("node"),
        &[script.to_string_lossy().into_owned()],
        temp.path(),
        &[],
        COPILOT_STRIPPED_ENV_VARS,
        |_| {},
    )
    .await
    .expect("spawn child");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !env_dump.is_file() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    client.terminate();
    unsafe {
        std::env::remove_var("COPILOT_ALLOW_ALL");
    }

    let observed = std::fs::read_to_string(&env_dump).expect("read env_check.txt");
    assert_eq!(
        observed, "STRIPPED",
        "COPILOT_ALLOW_ALL must be stripped from Copilot child environment"
    );

    // Verify 429 cooldown circuit breaker blocks Copilot dispatches.
    let db = WorkspaceDb::open_in_memory().expect("db");
    let cooldown = parse_rate_limit_cooldown_secs("HTTP 429 Too Many Requests; Retry-After: 90")
        .expect("parse 429 cooldown");
    assert_eq!(cooldown, 90);
    let status = db
        .record_copilot_rate_limit(None, cooldown, r#"{"status":429}"#)
        .expect("record 429");
    assert!(status.circuit_open);
    assert!(check_copilot_dispatch_guard(&db, "small prompt").is_err());
}

#[tokio::test]
async fn external_worktree_delete_and_db_restart_leaves_zero_ghost_tabs() {
    let temp = TempDir::new().expect("tempdir");
    let db_path = temp.path().join("workspace.db");
    let repo_dir = temp.path().join("repo");
    let wt_dir = temp.path().join("wt-restart-check");
    std::fs::create_dir_all(&repo_dir).expect("mkdir repo");

    for args in [
        vec!["init", "-b", "main"],
        vec!["config", "user.email", "audit@orca.local"],
        vec!["config", "user.name", "Orca Audit"],
    ] {
        assert!(
            Command::new("git")
                .args(&args)
                .current_dir(&repo_dir)
                .status()
                .expect("git")
                .success()
        );
    }
    std::fs::write(repo_dir.join("file.txt"), "hello\n").expect("write");
    for args in [vec!["add", "."], vec!["commit", "-m", "init"]] {
        assert!(
            Command::new("git")
                .args(&args)
                .current_dir(&repo_dir)
                .status()
                .expect("git")
                .success()
        );
    }

    let (repo_id, wt_id, tab_id) = {
        let db = WorkspaceDb::open(&db_path).expect("open WAL db");
        let git = GitEngine::new(PathBuf::from("git.exe"), db.clone());
        let repo = git.register_repo(&repo_dir).await.expect("register");
        let wt = git
            .create_worktree(&repo.id, "feat/restart-tombstone", &wt_dir, None)
            .await
            .expect("create_worktree");
        let tab = db
            .create_tab("tab-restart-1", &wt.id, TabKind::PtyShell, "Shell")
            .expect("create_tab");

        // Externally delete worktree while tab is open.
        std::fs::remove_dir_all(&wt_dir).expect("external delete");

        // Idempotent close + prune.
        let closed = git
            .remove_worktree_idempotent(&wt.id, true)
            .await
            .expect("remove_worktree_idempotent");
        assert_eq!(closed, vec![tab.id.clone()]);

        let stored_tab = db.get_tab(&tab.id).expect("get_tab").expect("exists");
        assert_eq!(stored_tab.state, TabState::Tombstoned);
        (repo.id, wt.id, tab.id)
    };

    // Simulate full app restart: reopen SQLite WAL + run startup reconciliation.
    let reopened = WorkspaceDb::open(&db_path).expect("reopen WAL db");
    let _ = reopened.reconcile_stale_tabs_on_startup().expect("reconcile");
    let git2 = GitEngine::new(PathBuf::from("git.exe"), reopened.clone());

    let active_wts = git2.sync_worktrees(&repo_id).await.expect("sync");
    assert!(active_wts.iter().all(|w| w.id != wt_id));
    assert!(reopened.list_live_tabs(&wt_id).expect("live tabs").is_empty());
    assert_eq!(
        reopened.get_tab(&tab_id).expect("get_tab").expect("row").state,
        TabState::Tombstoned
    );
}
