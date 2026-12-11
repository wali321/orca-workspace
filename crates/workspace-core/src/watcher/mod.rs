use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify_debouncer_mini::notify::RecursiveMode;
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, new_debouncer};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::{Result, WorkspaceError};

const IGNORED_SEGMENTS: &[&str] = &[".git\\objects", ".git/objects", "node_modules", "target", ".tmp"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInvalidationEvent {
    pub worktree_id: String,
    pub reason: String,
}

struct ActiveWatcher {
    stop_flag: Arc<AtomicBool>,
}

/// Runs `notify-debouncer-mini` (200 ms debounce) on a dedicated OS thread per watched worktree.
/// Ignores `.git/objects`, `node_modules`, `target`, and `.tmp`.
/// Treats any debounced batch or `Desync`/buffer-overflow error strictly as an invalidation
/// trigger for a coalesced `git status --porcelain=v2`.
#[derive(Clone, Default)]
pub struct WorktreeWatcherManager {
    watchers: Arc<Mutex<HashMap<String, ActiveWatcher>>>,
}

impl WorktreeWatcherManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn watch<F>(
        &self,
        worktree_id: String,
        worktree_path: PathBuf,
        on_invalidate: F,
    ) -> Result<()>
    where
        F: Fn(WorktreeInvalidationEvent) + Send + Sync + 'static,
    {
        self.unwatch(&worktree_id);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop_flag);
        let wt_id_thread = worktree_id.clone();

        std::thread::Builder::new()
            .name(format!("fs-watch-{}", &worktree_id[..worktree_id.len().min(8)]))
            .spawn(move || {
                let (tx, rx) = std::sync::mpsc::channel::<DebounceEventResult>();
                let Ok(mut debouncer) = new_debouncer(Duration::from_millis(200), tx) else {
                    warn!("failed to create notify debouncer for {}", wt_id_thread);
                    return;
                };

                if let Err(err) = debouncer
                    .watcher()
                    .watch(&worktree_path, RecursiveMode::Recursive)
                {
                    warn!("failed to watch {}: {err}", worktree_path.display());
                    return;
                }

                while !stop_thread.load(Ordering::Relaxed) {
                    match rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(Ok(DebouncedEventBatch::Events(events))) => {
                            let relevant = events.iter().any(|ev| !should_ignore_path(&ev.path));
                            if relevant {
                                on_invalidate(WorktreeInvalidationEvent {
                                    worktree_id: wt_id_thread.clone(),
                                    reason: "fs_change".into(),
                                });
                            }
                        }
                        Ok(Ok(DebouncedEventBatch::Rescan)) | Ok(Ok(_)) | Ok(Err(_)) => {
                            // Treat any Rescan / Desync / buffer overflow as a full invalidation trigger.
                            on_invalidate(WorktreeInvalidationEvent {
                                worktree_id: wt_id_thread.clone(),
                                reason: "desync_rescan".into(),
                            });
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| WorkspaceError::Io(e))?;

        let mut map = self.watchers.lock().expect("watchers mutex poisoned");
        map.insert(worktree_id, ActiveWatcher { stop_flag });
        Ok(())
    }

    pub fn unwatch(&self, worktree_id: &str) {
        let mut map = self.watchers.lock().expect("watchers mutex poisoned");
        if let Some(active) = map.remove(worktree_id) {
            active.stop_flag.store(true, Ordering::Relaxed);
        }
    }
}

pub fn should_ignore_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let normalized = s.replace('/', "\\").to_ascii_lowercase();
    for seg in IGNORED_SEGMENTS {
        let needle = seg.replace('/', "\\");
        if normalized.contains(&needle) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_noisy_directories() {
        assert!(should_ignore_path(Path::new(r"C:\repo\.git\objects\ab\cd123")));
        assert!(should_ignore_path(Path::new(r"C:\repo\node_modules\react\index.js")));
        assert!(should_ignore_path(Path::new(r"C:\repo\target\debug\app.exe")));
        assert!(should_ignore_path(Path::new(r"C:\repo\foo\.tmp\scratch")));
        assert!(!should_ignore_path(Path::new(r"C:\repo\crates\workspace-core\src\lib.rs")));
    }
}
