pub mod coalescer;
pub mod job_object;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use portable_pty::{CommandBuilder, MasterPty, NativePtySystem, PtySize, PtySystem};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::db::WorkspaceDb;
use crate::db::tabs::TabRecord;
use crate::error::{Result, WorkspaceError};
use crate::fsm::{IncarnationHandle, TabKind, TabState};
use crate::pty::coalescer::PtyOutputCoalescer;
use crate::pty::job_object::{WinJobObject, supports_conpty_passthrough, windows_build_number};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnPtyRequest {
    pub worktree_id: String,
    pub cwd: PathBuf,
    pub title: Option<String>,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabStateUpdate {
    pub tab_id: String,
    pub state: TabState,
    pub exit_code: Option<i32>,
}

struct ActivePtySession {
    _job: WinJobObject,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    incarnation: IncarnationHandle,
}

/// Manages Windows ConPTY sessions, Job Object process-tree isolation,
/// composite incarnation handles, and DEC Mode 2026 micro-batched output streams.
#[derive(Clone)]
pub struct PtySupervisor {
    db: WorkspaceDb,
    sessions: Arc<Mutex<HashMap<String, ActivePtySession>>>,
}

impl PtySupervisor {
    pub fn new(db: WorkspaceDb) -> Self {
        Self {
            db,
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn conpty_capabilities() -> (u32, bool) {
        (windows_build_number(), supports_conpty_passthrough())
    }

    /// Spawns a ConPTY child bound to a dedicated Win32 Job Object (`KILL_ON_JOB_CLOSE`).
    /// Output bytes are delivered via `on_output` after 6 ms micro-batching and DEC 2026 coalescing.
    pub fn spawn_pty<FOut, FState>(
        &self,
        req: SpawnPtyRequest,
        on_output: FOut,
        on_state: FState,
    ) -> Result<TabRecord>
    where
        FOut: Fn(Vec<u8>) + Send + Sync + 'static,
        FState: Fn(TabStateUpdate) + Send + Sync + 'static,
    {
        let session_uuid = Uuid::now_v7();
        let tab_id = session_uuid.to_string();
        let program = req
            .program
            .clone()
            .unwrap_or_else(|| "powershell.exe".to_string());
        let title = req
            .title
            .clone()
            .unwrap_or_else(|| format!("Terminal ({})", program));

        // 1. Insert Spawning row in SQLite WAL.
        let _spawning_tab = self
            .db
            .create_tab(&tab_id, &req.worktree_id, TabKind::PtyShell, &title)?;

        // 2. Create dedicated Win32 Job Object before spawning.
        let job = WinJobObject::new()?;

        // 3. Open ConPTY via portable-pty-psmux (runtime-gated passthrough on Win11 >= 22621).
        let pty_system = NativePtySystem::default();
        let pair = pty_system
            .openpty(PtySize {
                rows: req.rows.max(4),
                cols: req.cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| WorkspaceError::Pty(format!("openpty failed: {e}")))?;

        let mut cmd = CommandBuilder::new(&program);
        for arg in &req.args {
            cmd.arg(arg);
        }
        cmd.cwd(&req.cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        if supports_conpty_passthrough() {
            cmd.env("ORCA_CONPTY_PASSTHROUGH", "1");
        }

        let mut child = pair.slave.spawn_command(cmd).map_err(|e| {
            let _ = self.db.mark_tab_exited(&tab_id, None, Some(-1));
            WorkspaceError::Pty(format!("spawn_command({program}) failed: {e}"))
        })?;
        drop(pair.slave);

        let pid = child.process_id().ok_or_else(|| {
            let _ = self.db.mark_tab_exited(&tab_id, None, Some(-1));
            WorkspaceError::Pty("spawned PTY child has no PID".to_string())
        })?;

        // 4. Bind child to Job Object & capture kernel process start_time_100ns.
        let start_time_100ns = job.assign_pid(pid)?;
        let incarnation = IncarnationHandle {
            session_id: session_uuid,
            pid,
            start_time_100ns,
        };

        let Some(running_tab) = self.db.bind_tab_incarnation(&tab_id, &incarnation)? else {
            // Tab was already tombstoned during spawn -> Job Object drop kills the tree.
            drop(job);
            return Err(WorkspaceError::InvalidTransition {
                from: "Tombstoned".into(),
                to: "Running".into(),
                reason: "tab was closed while spawning".into(),
            });
        };

        let mut reader = pair.master.try_clone_reader().map_err(|e| {
            let _ = self.db.mark_tab_exited(&tab_id, Some(&incarnation), Some(-1));
            WorkspaceError::Pty(format!("clone reader failed: {e}"))
        })?;
        let writer = pair.master.take_writer().map_err(|e| {
            let _ = self.db.mark_tab_exited(&tab_id, Some(&incarnation), Some(-1));
            WorkspaceError::Pty(format!("take writer failed: {e}"))
        })?;

        {
            let mut map = self.sessions.lock().expect("pty sessions mutex poisoned");
            map.insert(
                tab_id.clone(),
                ActivePtySession {
                    _job: job,
                    master: pair.master,
                    writer,
                    incarnation: incarnation.clone(),
                },
            );
        }

        // 5. Raw reader thread -> bounded channel -> micro-batching DEC 2026 coalescer thread.
        let (raw_tx, mut raw_rx) = mpsc::channel::<Vec<u8>>(256);
        let on_output = Arc::new(on_output);
        let on_state = Arc::new(on_state);

        let on_output_coalesce = Arc::clone(&on_output);
        std::thread::Builder::new()
            .name(format!("pty-coalesce-{pid}"))
            .spawn(move || {
                let mut coalescer = PtyOutputCoalescer::new();
                let tick = coalescer.batch_window();
                let mut last_flush = Instant::now();
                loop {
                    match raw_rx.try_recv() {
                        Ok(chunk) => {
                            let now = Instant::now();
                            if let Some(flushed) = coalescer.push(&chunk, now) {
                                (on_output_coalesce)(flushed);
                                last_flush = now;
                            } else if now.duration_since(last_flush) >= tick {
                                // Prevent UI starvation under sustained stdout bursts.
                                if let Some(flushed) = coalescer.flush_on_tick(now) {
                                    (on_output_coalesce)(flushed);
                                    last_flush = now;
                                }
                            }
                            continue;
                        }
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            if let Some(flushed) = coalescer.flush_all() {
                                (on_output_coalesce)(flushed);
                            }
                            break;
                        }
                        Err(mpsc::error::TryRecvError::Empty) => {
                            let now = Instant::now();
                            if let Some(flushed) = coalescer.flush_on_tick(now) {
                                (on_output_coalesce)(flushed);
                                last_flush = now;
                            }
                            std::thread::sleep(tick);
                        }
                    }
                }
            })
            .map_err(|e| WorkspaceError::Pty(format!("spawn coalescer thread failed: {e}")))?;

        std::thread::Builder::new()
            .name(format!("pty-read-{pid}"))
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if raw_tx.blocking_send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| WorkspaceError::Pty(format!("spawn reader thread failed: {e}")))?;

        // 6. Child exit watcher thread — checks incarnation & respects Tombstoned absorption.
        let db_exit = self.db.clone();
        let sessions_exit = Arc::clone(&self.sessions);
        let tab_id_exit = tab_id.clone();
        let inc_exit = incarnation.clone();
        let on_state_exit = Arc::clone(&on_state);
        std::thread::Builder::new()
            .name(format!("pty-wait-{pid}"))
            .spawn(move || {
                let exit_code = child.wait().ok().map(|s| s.exit_code() as i32);
                {
                    let mut map = sessions_exit.lock().expect("pty sessions mutex poisoned");
                    if let Some(active) = map.get(&tab_id_exit) {
                        if active.incarnation == inc_exit {
                            map.remove(&tab_id_exit);
                        }
                    }
                }
                if let Ok(true) = db_exit.mark_tab_exited(&tab_id_exit, Some(&inc_exit), exit_code)
                {
                    (on_state_exit)(TabStateUpdate {
                        tab_id: tab_id_exit,
                        state: TabState::Exited,
                        exit_code,
                    });
                }
            })
            .map_err(|e| WorkspaceError::Pty(format!("spawn wait thread failed: {e}")))?;

        (on_state)(TabStateUpdate {
            tab_id,
            state: TabState::Running,
            exit_code: None,
        });

        Ok(running_tab)
    }

    pub fn write(&self, tab_id: &str, data: &[u8]) -> Result<()> {
        let mut map = self.sessions.lock().expect("pty sessions mutex poisoned");
        let session = map
            .get_mut(tab_id)
            .ok_or_else(|| WorkspaceError::NotFound(format!("active PTY tab {tab_id}")))?;
        session.writer.write_all(data)?;
        session.writer.flush()?;
        Ok(())
    }

    pub fn resize(&self, tab_id: &str, cols: u16, rows: u16) -> Result<()> {
        let map = self.sessions.lock().expect("pty sessions mutex poisoned");
        let session = map
            .get(tab_id)
            .ok_or_else(|| WorkspaceError::NotFound(format!("active PTY tab {tab_id}")))?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(4),
                cols: cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| WorkspaceError::Pty(format!("resize failed: {e}")))?;
        Ok(())
    }

    /// Idempotently tombstones the tab in SQLite and atomically terminates its
    /// Win32 Job Object process tree (if still live). Always returns `Ok(())`.
    pub fn close_tab_idempotent(&self, tab_id: &str) -> Result<()> {
        self.db.tombstone_tab_idempotent(tab_id)?;
        let removed = {
            let mut map = self.sessions.lock().expect("pty sessions mutex poisoned");
            map.remove(tab_id)
        };
        if let Some(session) = removed {
            // Explicit terminate + drop closes the Job Object handle (KILL_ON_JOB_CLOSE).
            session._job.terminate();
            drop(session);
        }
        Ok(())
    }
}
