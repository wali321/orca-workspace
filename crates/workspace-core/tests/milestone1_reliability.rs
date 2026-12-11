use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use workspace_core::db::WorkspaceDb;
use workspace_core::fsm::TabKind;
use workspace_core::git::GitEngine;
use workspace_core::pty::job_object::{is_incarnation_alive, query_pid_start_time};
use workspace_core::pty::{PtySupervisor, SpawnPtyRequest};

#[cfg(windows)]
#[test]
fn job_object_kills_descendant_processes_on_tab_close() {
    let temp = TempDir::new().expect("tempdir");
    let pid_file = temp.path().join("grandchild.pid");
    let db = WorkspaceDb::open_in_memory().expect("in-memory db");
    let repo = db
        .upsert_repo(&temp.path().to_string_lossy(), "test-repo", "main")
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
    let script = format!(
        "$p = Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60' -PassThru -WindowStyle Hidden; \
         Set-Content -Path '{}' -Value $p.Id; \
         Start-Sleep -Seconds 60",
        pid_file.to_string_lossy().replace('\'', "''")
    );

    let tab = supervisor
        .spawn_pty(
            SpawnPtyRequest {
                worktree_id: wt.id.clone(),
                cwd: temp.path().to_path_buf(),
                title: Some("Job Object Test".into()),
                program: Some("powershell.exe".into()),
                args: vec![
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-Command".into(),
                    script,
                ],
                cols: 80,
                rows: 24,
            },
            |_bytes| {},
            |_state| {},
        )
        .expect("spawn_pty");

    let parent_inc = tab.incarnation.clone().expect("parent incarnation");

    // Wait up to 8 seconds for the grandchild PID file to appear.
    let deadline = Instant::now() + Duration::from_secs(8);
    let grandchild_pid: u32 = loop {
        if let Ok(content) = std::fs::read_to_string(&pid_file) {
            if let Ok(parsed) = content.trim().parse::<u32>() {
                break parsed;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for grandchild PID file"
        );
        std::thread::sleep(Duration::from_millis(100));
    };

    let grandchild_start =
        query_pid_start_time(grandchild_pid).expect("grandchild process should be alive");
    assert!(
        is_incarnation_alive(grandchild_pid, grandchild_start),
        "grandchild must be alive before tab close"
    );

    // Close tab -> Job Object (KILL_ON_JOB_CLOSE) must atomically kill both parent and grandchild.
    supervisor
        .close_tab_idempotent(&tab.id)
        .expect("close_tab_idempotent");

    let kill_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < kill_deadline {
        let parent_alive = is_incarnation_alive(parent_inc.pid, parent_inc.start_time_100ns);
        let child_alive = is_incarnation_alive(grandchild_pid, grandchild_start);
        if !parent_alive && !child_alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(
        !is_incarnation_alive(parent_inc.pid, parent_inc.start_time_100ns),
        "parent process leaked after Job Object termination"
    );
    assert!(
        !is_incarnation_alive(grandchild_pid, grandchild_start),
        "grandchild process leaked after Job Object termination"
    );

    // Calling close again MUST remain idempotent.
    supervisor
        .close_tab_idempotent(&tab.id)
        .expect("second close_tab_idempotent must succeed");
    assert!(
        db.list_live_tabs(&wt.id).expect("list_live_tabs").is_empty(),
        "closed tab must not reappear as ghost tab"
    );
}

#[tokio::test]
async fn idempotent_close_of_externally_deleted_worktree_leaves_zero_ghost_tabs() {
    let temp = TempDir::new().expect("tempdir");
    let repo_dir = temp.path().join("repo");
    let wt_dir = temp.path().join("wt-feature");
    std::fs::create_dir_all(&repo_dir).expect("mkdir repo");

    // Initialize a real git repo with one commit.
    for args in [
        vec!["init", "-b", "main"],
        vec!["config", "user.email", "test@orca.local"],
        vec!["config", "user.name", "Orca Test"],
    ] {
        let status = Command::new("git")
            .args(&args)
            .current_dir(&repo_dir)
            .status()
            .expect("git init/config");
        assert!(status.success(), "git {args:?} failed");
    }
    std::fs::write(repo_dir.join("README.md"), "# test\n").expect("write readme");
    for args in [vec!["add", "."], vec!["commit", "-m", "initial"]] {
        let status = Command::new("git")
            .args(&args)
            .current_dir(&repo_dir)
            .status()
            .expect("git commit");
        assert!(status.success(), "git {args:?} failed");
    }

    let db = WorkspaceDb::open_in_memory().expect("in-memory db");
    let git = GitEngine::new(PathBuf::from("git.exe"), db.clone());
    let repo = git.register_repo(&repo_dir).await.expect("register_repo");
    let wt = git
        .create_worktree(&repo.id, "feat/ghost-test", &wt_dir, None)
        .await
        .expect("create_worktree");

    let tab = db
        .create_tab("tab-ghost-1", &wt.id, TabKind::PtyShell, "Shell")
        .expect("create_tab");
    assert_eq!(db.list_live_tabs(&wt.id).expect("live tabs").len(), 1);

    // Externally delete the worktree directory on disk behind the app's back!
    std::fs::remove_dir_all(&wt_dir).expect("external remove_dir_all");
    assert!(!wt_dir.exists());

    // First remove MUST succeed idempotently and return the tombstoned tab ID.
    let closed_tabs = git
        .remove_worktree_idempotent(&wt.id, true)
        .await
        .expect("first remove_worktree_idempotent");
    assert_eq!(closed_tabs, vec![tab.id.clone()]);

    // Second remove on the already-tombstoned worktree MUST also succeed idempotently.
    let closed_tabs_again = git
        .remove_worktree_idempotent(&wt.id, true)
        .await
        .expect("second remove_worktree_idempotent");
    assert!(closed_tabs_again.is_empty());

    // Zero ghost worktrees and zero ghost tabs after sync!
    let active_wts = git.sync_worktrees(&repo.id).await.expect("sync_worktrees");
    assert!(
        active_wts.iter().all(|w| w.id != wt.id),
        "tombstoned worktree resurrected as ghost"
    );
    assert!(
        db.list_live_tabs(&wt.id).expect("list_live_tabs").is_empty(),
        "tombstoned tab resurrected as ghost"
    );
}
