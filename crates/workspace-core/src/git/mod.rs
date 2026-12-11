pub mod parser;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::Mutex as AsyncMutex;

use crate::db::WorkspaceDb;
use crate::db::repos::{RepoRecord, WorktreeRecord};
use crate::error::{Result, WorkspaceError};
use crate::git::parser::{
    GitStatusSummary, PorcelainWorktree, parse_status_porcelain_v2, parse_worktree_list_porcelain,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffPayload {
    pub worktree_id: String,
    pub base_sha: String,
    pub patch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneReport {
    pub repo_id: String,
    pub stdout: String,
}

/// Serialized Git engine driving installed `git.exe` with `CREATE_NO_WINDOW`
/// and `-c core.longpaths=true`. Every repository has a dedicated `tokio::sync::Mutex`
/// queue to eliminate `.git/index.lock` races across concurrent agent worktrees.
#[derive(Clone)]
pub struct GitEngine {
    git_bin: PathBuf,
    db: WorkspaceDb,
    repo_locks: Arc<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
}

impl GitEngine {
    pub fn new(git_bin: PathBuf, db: WorkspaceDb) -> Self {
        Self {
            git_bin,
            db,
            repo_locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn repo_lock(&self, repo_key: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.repo_locks.lock().expect("repo_locks poisoned");
        map.entry(repo_key.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    async fn run_git(&self, cwd: &Path, args: &[&str]) -> Result<String> {
        let mut cmd = Command::new(&self.git_bin);
        cmd.arg("-c")
            .arg("core.longpaths=true")
            .args(args)
            .current_dir(cwd)
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = cmd.output().await.map_err(|e| {
            WorkspaceError::Git(format!(
                "failed to spawn git ({}): {e}",
                self.git_bin.display()
            ))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Err(WorkspaceError::Git(format!(
                "git {:?} failed (exit {:?}): {}{}",
                args,
                output.status.code(),
                stderr,
                if stdout.is_empty() {
                    String::new()
                } else {
                    format!(" | {stdout}")
                }
            )));
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Registers a Git repository and syncs its existing worktrees into SQLite.
    pub async fn register_repo(&self, raw_path: &Path) -> Result<RepoRecord> {
        let canonical = canonicalize_display(raw_path)?;
        let root_out = self
            .run_git(Path::new(&canonical), &["rev-parse", "--show-toplevel"])
            .await?;
        let repo_root = canonicalize_display(Path::new(root_out.trim()))?;
        let display_name = Path::new(&repo_root)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| repo_root.clone());

        let default_branch = self
            .run_git(
                Path::new(&repo_root),
                &["rev-parse", "--abbrev-ref", "HEAD"],
            )
            .await
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "main".to_string());

        let repo = self
            .db
            .upsert_repo(&repo_root, &display_name, &default_branch)?;
        let _ = self.sync_worktrees(&repo.id).await?;
        Ok(repo)
    }

    /// Lists and synchronizes worktrees via `git worktree list --porcelain`.
    pub async fn sync_worktrees(&self, repo_id: &str) -> Result<Vec<WorktreeRecord>> {
        let repo = self.db.get_repo(repo_id)?;
        let out = self
            .run_git(
                Path::new(&repo.canonical_path),
                &["worktree", "list", "--porcelain"],
            )
            .await?;
        let parsed: Vec<PorcelainWorktree> = parse_worktree_list_porcelain(&out);

        for (idx, wt) in parsed.iter().enumerate() {
            if wt.is_bare {
                continue;
            }
            let wt_path = canonicalize_display(Path::new(&wt.path))
                .unwrap_or_else(|_| wt.path.clone());
            let is_main = idx == 0 || wt_path.eq_ignore_ascii_case(&repo.canonical_path);
            self.db.upsert_worktree(
                repo_id,
                &wt.branch,
                &wt.head_sha,
                &wt_path,
                is_main,
                wt.is_locked,
            )?;
        }

        self.db.list_active_worktrees(repo_id)
    }

    /// Serialized `git worktree add --lock` under the per-repo Tokio Mutex.
    pub async fn create_worktree(
        &self,
        repo_id: &str,
        branch: &str,
        target_path: &Path,
        base_ref: Option<&str>,
    ) -> Result<WorktreeRecord> {
        let repo = self.db.get_repo(repo_id)?;
        let lock = self.repo_lock(&repo.canonical_path);
        let _guard = lock.lock().await;

        let target_str = target_path.to_string_lossy().into_owned();
        let mut args = vec![
            "worktree",
            "add",
            "--lock",
            "--reason",
            "orca-workspace-managed",
            "-b",
            branch,
            &target_str,
        ];
        if let Some(base) = base_ref {
            if !base.trim().is_empty() {
                args.push(base);
            }
        }

        self.run_git(Path::new(&repo.canonical_path), &args).await?;

        let target_owned = target_path.to_path_buf();
        let canonical_wt = tokio::task::spawn_blocking(move || canonicalize_display(&target_owned))
            .await
            .map_err(|e| WorkspaceError::Git(format!("canonicalize task failed: {e}")))??;
        let head_sha = self
            .run_git(Path::new(&canonical_wt), &["rev-parse", "HEAD"])
            .await
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        self.db
            .upsert_worktree(repo_id, branch, &head_sha, &canonical_wt, false, true)
    }

    /// Idempotent worktree removal:
    /// 1. Tombstones the worktree and its tabs in SQLite first (returning tab IDs to kill).
    /// 2. Acquires the per-repo Mutex and attempts `git worktree unlock` + `git worktree remove`.
    /// 3. If the worktree directory was already deleted externally on disk, runs `git worktree prune`
    ///    and still returns `Ok(tombstoned_tab_ids)`.
    pub async fn remove_worktree_idempotent(
        &self,
        worktree_id: &str,
        force: bool,
    ) -> Result<Vec<String>> {
        let wt_opt = self.db.get_worktree(worktree_id)?;
        let tombstoned_tabs = self.db.tombstone_worktree_idempotent(worktree_id)?;

        let Some(wt) = wt_opt else {
            return Ok(tombstoned_tabs);
        };
        if wt.is_main {
            // Never delete the main working tree on disk; DB tombstone is sufficient if requested.
            return Ok(tombstoned_tabs);
        }

        let Ok(repo) = self.db.get_repo(&wt.repo_id) else {
            return Ok(tombstoned_tabs);
        };

        let lock = self.repo_lock(&repo.canonical_path);
        let _guard = lock.lock().await;

        let repo_path = Path::new(&repo.canonical_path);
        if !repo_path.exists() {
            return Ok(tombstoned_tabs);
        }

        // Best-effort unlock before removal (ignore error if not locked or already missing).
        let _ = self
            .run_git(repo_path, &["worktree", "unlock", &wt.canonical_path])
            .await;

        let wt_exists = tokio::fs::try_exists(&wt.canonical_path)
            .await
            .unwrap_or(false);
        if wt_exists {
            let mut remove_args = vec!["worktree", "remove"];
            if force {
                remove_args.push("--force");
            }
            remove_args.push(&wt.canonical_path);

            if self.run_git(repo_path, &remove_args).await.is_err() && force {
                // Force fallback: offload directory removal off Tokio worker and prune metadata.
                let _ = tokio::fs::remove_dir_all(&wt.canonical_path).await;
                let _ = self.run_git(repo_path, &["worktree", "prune"]).await;
            }
        } else {
            // Worktree was already externally deleted on disk — prune cleanly and succeed idempotently.
            let _ = self.run_git(repo_path, &["worktree", "prune"]).await;
        }

        Ok(tombstoned_tabs)
    }

    pub async fn prune_worktrees(&self, repo_id: &str) -> Result<PruneReport> {
        let repo = self.db.get_repo(repo_id)?;
        let lock = self.repo_lock(&repo.canonical_path);
        let _guard = lock.lock().await;

        let stdout = self
            .run_git(Path::new(&repo.canonical_path), &["worktree", "prune", "-v"])
            .await?;

        Ok(PruneReport {
            repo_id: repo_id.to_string(),
            stdout,
        })
    }

    pub async fn status(&self, worktree_id: &str) -> Result<GitStatusSummary> {
        let wt = self
            .db
            .get_worktree(worktree_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("worktree {worktree_id}")))?;
        let out = self
            .run_git(
                Path::new(&wt.canonical_path),
                &["status", "--porcelain=v2", "--branch"],
            )
            .await?;
        Ok(parse_status_porcelain_v2(&out))
    }

    pub async fn diff(
        &self,
        worktree_id: &str,
        file_path: Option<&str>,
        staged: bool,
    ) -> Result<GitDiffPayload> {
        let wt = self
            .db
            .get_worktree(worktree_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("worktree {worktree_id}")))?;
        let wt_path = Path::new(&wt.canonical_path);

        let base_sha = self
            .run_git(wt_path, &["rev-parse", "--short", "HEAD"])
            .await
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| wt.head_sha.clone());

        let mut args = vec!["diff", "--no-color", "--unified=3"];
        if staged {
            args.push("--cached");
        }
        if let Some(fp) = file_path {
            args.push("--");
            args.push(fp);
        }

        let patch = self.run_git(wt_path, &args).await?;
        Ok(GitDiffPayload {
            worktree_id: worktree_id.to_string(),
            base_sha,
            patch,
        })
    }
}

/// Canonicalizes a path and strips the Windows `\\?\` extended prefix for clean Git/ACP interop.
pub fn canonicalize_display(path: &Path) -> Result<String> {
    let canon = std::fs::canonicalize(path)?;
    let s = canon.to_string_lossy();
    Ok(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
}
