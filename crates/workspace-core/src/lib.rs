pub mod acp;
pub mod config;
pub mod db;
pub mod error;
pub mod fsm;
pub mod git;
pub mod pty;
pub mod review;
pub mod town;
pub mod watcher;

use std::sync::Arc;

use crate::acp::AcpManager;
use crate::config::WorkspacePaths;
use crate::db::WorkspaceDb;
use crate::error::Result;
use crate::git::GitEngine;
use crate::pty::PtySupervisor;
use crate::town::AgentTownTracker;
use crate::watcher::WorktreeWatcherManager;

/// Facade bundling all transport-agnostic core services so Tauri IPC
/// (or a future headless daemon) remains a thin wrapper.
#[derive(Clone)]
pub struct WorkspaceCore {
    pub paths: WorkspacePaths,
    pub db: WorkspaceDb,
    pub git: GitEngine,
    pub pty: PtySupervisor,
    pub acp: AcpManager,
    pub watcher: WorktreeWatcherManager,
    pub town: AgentTownTracker,
}

impl WorkspaceCore {
    pub fn init(paths: WorkspacePaths) -> Result<Arc<Self>> {
        paths.ensure_dirs()?;
        let db = WorkspaceDb::open(&paths.db_path)?;
        let _ = db.reconcile_stale_tabs_on_startup()?;
        let git = GitEngine::new(paths.git_bin.clone(), db.clone());
        let pty = PtySupervisor::new(db.clone());
        let acp = AcpManager::new(paths.clone(), db.clone());
        let watcher = WorktreeWatcherManager::new();
        let town = AgentTownTracker::new(db.clone());
        Ok(Arc::new(Self {
            paths,
            db,
            git,
            pty,
            acp,
            watcher,
            town,
        }))
    }
}
