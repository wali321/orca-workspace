use std::time::Duration;

use tauri::State;
use tauri::ipc::Channel;
use workspace_core::town::AgentTownEntity;

use crate::AppState;
use crate::commands::IpcError;

#[tauri::command]
pub async fn agent_town_snapshot(
    state: State<'_, AppState>,
) -> Result<Vec<AgentTownEntity>, IpcError> {
    let town = state.core.town.clone();
    tokio::task::spawn_blocking(move || town.snapshot())
        .await
        .map_err(|e| IpcError {
            code: "JOIN_ERROR",
            message: e.to_string(),
        })
}

/// Throttled (max 5 Hz / 200 ms) telemetry stream running SQLite reads off the main
/// Tokio thread via `spawn_blocking`, pushing diffs ONLY when an entity's state changes.
#[tauri::command]
pub async fn agent_town_subscribe(
    state: State<'_, AppState>,
    on_snapshot: Channel<Vec<AgentTownEntity>>,
) -> Result<(), IpcError> {
    let town = state.core.town.clone();
    let initial_town = town.clone();
    let initial = tokio::task::spawn_blocking(move || initial_town.snapshot())
        .await
        .unwrap_or_default();
    let _ = on_snapshot.send(initial.clone());

    tokio::spawn(async move {
        let mut last_snapshot = initial;
        let mut interval = tokio::time::interval(Duration::from_millis(200)); // max 5 Hz
        loop {
            interval.tick().await;
            let t = town.clone();
            let Ok(next) = tokio::task::spawn_blocking(move || t.snapshot()).await else {
                break;
            };
            if next != last_snapshot {
                if on_snapshot.send(next.clone()).is_err() {
                    break;
                }
                last_snapshot = next;
            }
        }
    });

    Ok(())
}
