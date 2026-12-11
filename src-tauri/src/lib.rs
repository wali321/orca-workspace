pub mod commands;

use std::sync::Arc;

use workspace_core::WorkspaceCore;
use workspace_core::config::WorkspacePaths;

pub struct AppState {
    pub core: Arc<WorkspaceCore>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = WorkspacePaths::discover();
    let core = WorkspaceCore::init(paths).expect("failed to initialize WorkspaceCore");

    tauri::Builder::default()
        .manage(AppState { core })
        .invoke_handler(tauri::generate_handler![
            commands::git::pick_repo_folder,
            commands::git::repo_register,
            commands::git::repo_list,
            commands::git::worktree_list,
            commands::git::worktree_create,
            commands::git::worktree_remove,
            commands::git::worktree_prune,
            commands::git::git_status,
            commands::git::git_diff,
            commands::pty::tab_list,
            commands::pty::tab_spawn_pty,
            commands::pty::tab_write_pty,
            commands::pty::tab_resize_pty,
            commands::pty::tab_close,
            commands::pty::runtime_info,
            commands::acp::acp_start_session,
            commands::acp::acp_resume_session,
            commands::acp::acp_send_prompt,
            commands::acp::acp_cancel_turn,
            commands::acp::acp_respond_permission,
            commands::acp::acp_set_config_option,
            commands::acp::acp_apply_effort_preset,
            commands::acp::acp_list_providers,
            commands::acp::acp_list_presets,
            commands::acp::acp_list_models,
            commands::acp::copilot_get_quota_status,
            commands::acp::copilot_reroute_to_agy,
            commands::review::annotation_list,
            commands::review::annotation_upsert,
            commands::review::annotation_delete,
            commands::review::annotation_compile_and_send,
            commands::watcher::watcher_subscribe,
            commands::town::agent_town_snapshot,
            commands::town::agent_town_subscribe,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Orca Workspace Tauri application");
}
