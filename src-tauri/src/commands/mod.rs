pub mod acp;
pub mod git;
pub mod pty;
pub mod review;
pub mod town;
pub mod watcher;

use serde::Serialize;
use workspace_core::error::WorkspaceError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    pub code: &'static str,
    pub message: String,
}

impl From<WorkspaceError> for IpcError {
    fn from(err: WorkspaceError) -> Self {
        let code = match &err {
            WorkspaceError::Db(_) => "DB_ERROR",
            WorkspaceError::Io(_) => "IO_ERROR",
            WorkspaceError::Json(_) => "JSON_ERROR",
            WorkspaceError::Git(_) => "GIT_ERROR",
            WorkspaceError::Pty(_) => "PTY_ERROR",
            WorkspaceError::Win32 { .. } => "WIN32_ERROR",
            WorkspaceError::Acp(_) => "ACP_ERROR",
            WorkspaceError::Quota(_) => "QUOTA_EXCEEDED",
            WorkspaceError::NotFound(_) => "NOT_FOUND",
            WorkspaceError::InvalidTransition { .. } => "INVALID_TRANSITION",
            WorkspaceError::InvalidArgument(_) => "INVALID_ARGUMENT",
        };
        Self {
            code,
            message: err.to_string(),
        }
    }
}
