# Orca-Class Windows Multi-Agent Workspace — Architecture Specification

**Project Root:** `C:\Users\DELL\.gemini\antigravity\scratch\orca-workspace`  
**Target Platform:** Windows 10/11 (x64), single-window Tauri v2 desktop application  
**Primary Agents:** Google Antigravity (`agy` CLI, Google AI Pro) + GitHub Copilot CLI (`copilot`, Free tier)

---

## 1. Phase 0 Environment Inspection Findings

Passive local inspection completed without invoking `agy --version` (avoiding the ~1 GB PyInstaller unpack per launch).

| Component | Detected Value | Architectural Implication |
|---|---|---|
| **Rust / Cargo** | `rustc 1.100.0`, `cargo 1.100.0` | Exceeds Tauri v2.13 (`MSRV 1.92`) and `notify 9` (`MSRV 1.91`). |
| **Node / npm / Corepack** | `node v24.19.0`, `npm 11.17.0`, `corepack 0.35.0` | `pnpm` is **not currently on `PATH`**. Milestone 1 will activate `pnpm` via `corepack enable pnpm` (or `npm i -g pnpm` if elevation is required). |
| **Git** | `git version 2.56.0.windows.1` | Supports `worktree add --lock`, `worktree list --porcelain`, `status --porcelain=v2`, and `-c core.longpaths=true`. |
| **Windows OS Build** | Windows 10 Pro 22H2, Build `19045.6466` | `19045 < 22621`: `RtlGetVersion` gating **must** disable `PSEUDOCONSOLE_PASSTHROUGH_MODE` on this host to avoid `E_INVALIDARG`, while enabling it dynamically on Windows 11 22H2+ (`build >= 22621`). |
| **`agy` Binary** | `C:\Users\DELL\AppData\Local\agy\bin\agy.exe` (281 MB) | Verified on disk via `where.exe` + `stat`. Spawned unmodified as `agy acp --process-per-session` with `CREATE_NO_WINDOW` and `AGY_CLI_DISABLE_AUTO_UPDATE=true`. |
| **`copilot` Binary** | `C:\Users\DELL\AppData\Local\GitHubCopilotCLI\copilot.exe` (209 MB) | **Critical finding:** `PATH` lists VS Code's `copilot-shim\copilot.exe` (791 KB) *ahead* of the native binary. Our binary resolver will prefer `%LOCALAPPDATA%\GitHubCopilotCLI\copilot.exe` (with user override) to avoid shim indirection under Job Object supervision. |
| **`agy` `settings.json`** | `%USERPROFILE%\.gemini\antigravity-cli\settings.json` (180 B) | Live keys: `"model": "Orchestrator (Neon)"` and `"trustedWorkspaces": [...]`. **No `"orchestrator"` object exists yet.** Tier 2 overlays will preserve all existing keys (especially `"trustedWorkspaces"`) via deep-merge into `%LOCALAPPDATA%\orca-workspace\overlays\<preset>.json`, prefer Tier 1 live ACP `configOptions` first, and emit only schema-valid overlay keys. |

---

## 2. Cargo Workspace Tree & Exact Crate / Package Versions

### 2.1 Directory Layout

```text
orca-workspace/
├── ARCHITECTURE.md
├── Cargo.toml                         # Cargo workspace root (resolver = "2")
├── package.json                       # pnpm frontend workspace (React 19 + Vite + Tailwind v4)
├── pnpm-lock.yaml
├── tsconfig.json                      # strict: true, noUncheckedIndexedAccess: true
├── vite.config.ts
├── index.html
├── migrations/
│   └── 0001_init.sql                  # SQLite WAL schema & seed presets
├── crates/
│   └── workspace-core/                # Transport-agnostic Rust core (zero Tauri deps)
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── error.rs               # Typed WorkspaceError (thiserror)
│           ├── config.rs              # Binary discovery (agy/copilot/git), paths, settings overlay
│           ├── db/
│           │   ├── mod.rs             # SQLite WAL pool + migration runner
│           │   ├── repos.rs           # Repositories & worktrees CRUD + tombstones
│           │   ├── tabs.rs            # Tab FSM persistence + idempotent close
│           │   ├── annotations.rs     # Inline diff review annotations
│           │   └── quota.rs           # Copilot quota telemetry & circuit breaker state
│           ├── fsm/
│           │   └── mod.rs             # Explicit Tab/Worktree/PTY state machine + incarnation handles
│           ├── git/
│           │   ├── mod.rs             # Per-repo tokio::sync::Mutex serialized Git engine
│           │   └── parser.rs          # porcelain worktree list, status --porcelain=v2, diff hunks
│           ├── pty/
│           │   ├── mod.rs             # ConPTY supervisor (portable-pty-psmux + RtlGetVersion)
│           │   ├── job_object.rs      # Win32 Job Object (KILL_ON_JOB_CLOSE) + process start_time
│           │   └── coalescer.rs       # 4–8 ms micro-batching + DEC Mode 2026 frame coalescing
│           ├── acp/
│           │   ├── mod.rs             # Transport-agnostic JSON-RPC 2.0 over stdio
│           │   ├── protocol.rs        # ACP message types (initialize, session/*, permissions)
│           │   ├── client.rs          # Pending permission cancellation before session/cancel
│           │   ├── agy.rs             # agy adapter + 185 KB temp-file spill + 3-Tier Effort Shifter
│           │   └── copilot.rs         # copilot adapter + env stripping + 16 KB guard + 429 breaker
│           └── watcher/
│               └── mod.rs             # Dedicated OS-thread file watcher -> coalesced git status
├── src-tauri/                         # Thin Tauri v2 IPC wrapper (single WebviewWindow)
│   ├── Cargo.toml
│   ├── build.rs
│   ├── tauri.conf.json                # Single main window, CSP, capabilities
│   ├── capabilities/
│   │   └── default.json
│   └── src/
│       ├── main.rs
│       ├── lib.rs                     # AppState, Channel wiring, command registration
│       └── commands/
│           ├── mod.rs
│           ├── git.rs
│           ├── pty.rs
│           ├── acp.rs
│           ├── review.rs
│           └── watcher.rs
└── src/                               # React 19 + TypeScript (strict) + Tailwind CSS v4 + Zustand
    ├── main.tsx
    ├── App.tsx                        # 3-pane matte editorial shell
    ├── styles/
    │   └── theme.css                  # Warm-paper light (#FAF7F0/#111811) + matte charcoal dark
    ├── ipc/
    │   ├── contracts.ts               # Exact TypeScript mirror of Rust IPC commands & Channels
    │   └── client.ts                  # Typed invoke() & Channel wrappers
    ├── store/
    │   ├── workspaceStore.ts          # Repos, worktrees, tabs, layout, theme
    │   ├── agentStore.ts              # ACP transcripts, permissions, Effort Shifter, Copilot quota
    │   └── reviewStore.ts             # Git status, diffs, inline annotations
    └── components/
        ├── sidebar/
        │   └── WorktreeSidebar.tsx
        ├── center/
        │   ├── AgentChatPane.tsx
        │   ├── EffortShifterBar.tsx
        │   ├── CopilotQuotaBanner.tsx
        │   ├── PermissionPromptCard.tsx
        │   ├── TerminalPane.tsx
        │   └── TerminalWebGLPool.ts   # Visibility-gated WebglAddon + context-loss circuit breaker
        └── review/
            ├── DiffReviewPane.tsx     # @pierre/diffs v1.7.3 integration
            └── AnnotationComposer.tsx
```

### 2.2 Verified Rust Dependencies

#### `crates/workspace-core/Cargo.toml`
| Crate | Exact Version | Features / Purpose |
|---|---|---|
| `tokio` | `1.54.1` | `rt-multi-thread`, `macros`, `sync`, `process`, `io-util`, `time`, `fs` |
| `rusqlite` | `0.44.0` | `bundled` (zero-dependency SQLite WAL) |
| `portable-pty-psmux` | `0.9.8` | ConPTY with `PSEUDOCONSOLE_RESIZE_QUIRK`, `WIN32_INPUT_MODE`, `PASSTHROUGH_MODE` |
| `windows-sys` | `0.101.0` | `Win32_Foundation`, `Win32_System_JobObjects`, `Win32_System_Threading`, `Win32_System_SystemInformation`, `Win32_Security`, `Win32_Storage_FileSystem` |
| `notify-debouncer-mini` | `0.8.0` | 200 ms debounced filesystem watcher (re-exports `notify`) |
| `serde` | `1.0.230` | `derive` |
| `serde_json` | `1.0.157` | JSON-RPC 2.0 & settings overlay manipulation |
| `thiserror` | `2.0.21` | Structured domain errors |
| `uuid` | `1.29.3` | `v4`, `v7`, `serde` (time-ordered IDs) |
| `chrono` | `0.4` | `serde` (RFC 3339 timestamps & cooldown calculations) |
| `tracing` | `0.1` | Structured diagnostics |

#### `src-tauri/Cargo.toml`
| Crate | Exact Version | Features / Purpose |
|---|---|---|
| `workspace-core` | `{ path = "../crates/workspace-core" }` | Core library |
| `tauri` | `2.13.0` | Single-window desktop shell + raw binary `Channel` |
| `tauri-build` | `2.8.0` | Build-time schema & capability codegen |
| `serde` / `serde_json` / `tokio` | workspace | Shared workspace versions |

### 2.3 Verified Frontend Dependencies (`package.json`)

| Package | Exact Version | Purpose |
|---|---|---|
| `react` / `react-dom` | `19.3.1` | UI runtime |
| `@tauri-apps/api` | `2.13.0` | `invoke`, `Channel`, window APIs |
| `zustand` | `5.1.0` | Deterministic client state |
| `@xterm/xterm` | `6.0.0` | Raw ConPTY terminal escape hatch |
| `@xterm/addon-webgl` | `0.19.0` | Visibility-gated WebGL renderer |
| `@xterm/addon-fit` | `0.11.0` | Responsive terminal resize |
| `@xterm/addon-search` | `0.16.0` | Terminal buffer search |
| `@xterm/addon-web-links` | `0.12.0` | Clickable URLs |
| `@pierre/diffs` | `1.7.3` | Split/stacked diff viewer + hunk review |
| `tailwindcss` | `4.3.5` | Matte editorial styling |

---

## 3. SQLite WAL Schema (`migrations/0001_init.sql`)

Database location: `%LOCALAPPDATA%\orca-workspace\workspace.db`  
Connection pragmas executed on every open:
```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
```

```sql
-- migrations/0001_init.sql

CREATE TABLE IF NOT EXISTS schema_migrations (
    version     INTEGER PRIMARY KEY,
    applied_at  TEXT    NOT NULL
);

CREATE TABLE IF NOT EXISTS repositories (
    id              TEXT PRIMARY KEY,
    canonical_path  TEXT NOT NULL UNIQUE,
    display_name    TEXT NOT NULL,
    default_branch  TEXT NOT NULL DEFAULT 'main',
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS worktrees (
    id              TEXT PRIMARY KEY,
    repo_id         TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    branch          TEXT NOT NULL,
    head_sha        TEXT NOT NULL DEFAULT '',
    canonical_path  TEXT NOT NULL UNIQUE,
    is_main         INTEGER NOT NULL DEFAULT 0 CHECK (is_main IN (0, 1)),
    is_locked       INTEGER NOT NULL DEFAULT 0 CHECK (is_locked IN (0, 1)),
    status          TEXT NOT NULL DEFAULT 'Active' CHECK (status IN ('Active', 'MissingOnDisk', 'Tombstoned')),
    tombstoned_at   TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_worktrees_repo_active
    ON worktrees(repo_id, status) WHERE tombstoned_at IS NULL;

-- Durable tabs with explicit FSM state & composite incarnation handle
CREATE TABLE IF NOT EXISTS tabs (
    id                          TEXT PRIMARY KEY,
    worktree_id                 TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
    kind                        TEXT NOT NULL CHECK (kind IN ('acp_agy', 'acp_copilot', 'pty_shell')),
    title                       TEXT NOT NULL,
    state                       TEXT NOT NULL CHECK (state IN ('Spawning', 'Running', 'Detached', 'Exited', 'Tombstoned')),
    incarnation_pid             INTEGER,
    incarnation_start_time_100ns INTEGER,
    exit_code                   INTEGER,
    tombstoned_at               TEXT,
    created_at                  TEXT NOT NULL,
    updated_at                  TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tabs_worktree_live
    ON tabs(worktree_id, state) WHERE tombstoned_at IS NULL;

-- ACP session bindings (no secrets stored; mcpServers always [])
CREATE TABLE IF NOT EXISTS acp_sessions (
    id                  TEXT PRIMARY KEY,
    tab_id              TEXT NOT NULL UNIQUE REFERENCES tabs(id) ON DELETE CASCADE,
    worktree_id         TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
    provider            TEXT NOT NULL CHECK (provider IN ('agy', 'copilot')),
    remote_session_id   TEXT,
    model_id            TEXT,
    thought_level       TEXT,
    effort_preset_id    TEXT,
    overlay_path        TEXT,
    config_options_json TEXT NOT NULL DEFAULT '[]',
    last_turn_at        TEXT,
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL
);

-- Inline diff review annotations anchored to hunk bounds + baseSha
CREATE TABLE IF NOT EXISTS review_annotations (
    id                    TEXT PRIMARY KEY,
    worktree_id           TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
    file_path             TEXT NOT NULL,
    side                  TEXT NOT NULL CHECK (side IN ('old', 'new')),
    start_line            INTEGER NOT NULL CHECK (start_line >= 1),
    end_line              INTEGER NOT NULL CHECK (end_line >= start_line),
    base_sha              TEXT NOT NULL,
    draft_text            TEXT NOT NULL,
    resolved              INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0, 1)),
    dispatched_session_id TEXT,
    created_at            TEXT NOT NULL,
    updated_at            TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_annotations_worktree_open
    ON review_annotations(worktree_id, file_path) WHERE resolved = 0;

-- Three-Tier agy Orchestrator Effort Shifter presets
CREATE TABLE IF NOT EXISTS effort_presets (
    id                    TEXT PRIMARY KEY,
    label                 TEXT NOT NULL,
    planner_spec          TEXT NOT NULL,
    executor_spec         TEXT NOT NULL,
    live_model            TEXT,
    live_thought_level    TEXT,
    settings_overlay_json TEXT NOT NULL DEFAULT '{}',
    is_builtin            INTEGER NOT NULL DEFAULT 1 CHECK (is_builtin IN (0, 1)),
    sort_order            INTEGER NOT NULL DEFAULT 0
);

-- Copilot Free-tier Quota Circuit Breaker telemetry
CREATE TABLE IF NOT EXISTS copilot_quota_events (
    id                TEXT PRIMARY KEY,
    event_type        TEXT NOT NULL CHECK (event_type IN ('dispatch', 'usage_snapshot', 'rate_limit_429', 'reroute_to_agy')),
    worktree_id       TEXT,
    prompt_bytes      INTEGER NOT NULL DEFAULT 0,
    model_id          TEXT,
    remaining_quota   INTEGER,
    quota_limit       INTEGER,
    retry_after_secs  INTEGER,
    cooldown_until    TEXT,
    detail_json       TEXT NOT NULL DEFAULT '{}',
    created_at        TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS copilot_quota_state (
    singleton_id          INTEGER PRIMARY KEY CHECK (singleton_id = 1),
    window_requests       INTEGER NOT NULL DEFAULT 0,
    quota_limit           INTEGER NOT NULL DEFAULT 50,
    warning_threshold_pct INTEGER NOT NULL DEFAULT 80,
    cooldown_until        TEXT,
    last_usage_json       TEXT NOT NULL DEFAULT '{}',
    updated_at            TEXT NOT NULL
);

INSERT OR IGNORE INTO copilot_quota_state (singleton_id, window_requests, quota_limit, warning_threshold_pct, updated_at)
VALUES (1, 0, 50, 80, datetime('now'));

INSERT OR IGNORE INTO effort_presets (id, label, planner_spec, executor_spec, live_thought_level, sort_order) VALUES
    ('scout',     'Scout / Rapid Iterate', 'gemini-4-neon:low',     'gemini-4-hydrogen:low',    'low',    1),
    ('deep-plan', 'Deep Plan / Fast Exec', 'gemini-4-carbon:high',  'gemini-4-hydrogen:medium', 'high',   2),
    ('balanced',  'Balanced Standard',     'gemini-4-neon:high',    'gemini-4-hydrogen:high',   'high',   3),
    ('max-rigor', 'Maximum Rigor',         'claude-opus-5.5:max',   'claude-sonnet-5.5:high',   'max',    4);
```

---

## 4. Tauri v2 Command & Raw Binary `Channel` IPC Contract

All commands run in a **single `WebviewWindow` (`main`)**. High-throughput PTY output bypasses JSON serialization completely via `tauri::ipc::Channel<InvokeResponseBody>` sending `InvokeResponseBody::Raw(Vec<u8>)`, which arrives in TypeScript as a zero-copy `Uint8Array` (wrapped in `ArrayBuffer`).

### 4.1 Rust Command Signatures (`src-tauri/src/commands/`)

```rust
// --- Repositories & Serialized Git Worktrees ---
#[tauri::command] async fn repo_register(path: String) -> Result<RepoDto, IpcError>;
#[tauri::command] async fn repo_list() -> Result<Vec<RepoDto>, IpcError>;
#[tauri::command] async fn worktree_list(repo_id: String) -> Result<Vec<WorktreeDto>, IpcError>;
#[tauri::command] async fn worktree_create(req: CreateWorktreeReq) -> Result<WorktreeDto, IpcError>;
#[tauri::command] async fn worktree_remove(worktree_id: String, force: bool) -> Result<(), IpcError>;
#[tauri::command] async fn worktree_prune(repo_id: String) -> Result<PruneReportDto, IpcError>;
#[tauri::command] async fn git_status(worktree_id: String) -> Result<GitStatusDto, IpcError>;
#[tauri::command] async fn git_diff(worktree_id: String, file_path: Option<String>, staged: bool) -> Result<GitDiffDto, IpcError>;

// --- ConPTY & Tab Lifecycle (Raw Binary Channel) ---
#[tauri::command] async fn tab_list(worktree_id: String) -> Result<Vec<TabDto>, IpcError>;
#[tauri::command] async fn tab_spawn_pty(
    req: SpawnPtyReq,
    on_output: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>, // Raw(Vec<u8>) -> Uint8Array
    on_state: tauri::ipc::Channel<TabStateEvent>,
) -> Result<TabDto, IpcError>;
#[tauri::command] async fn tab_write_pty(tab_id: String, data: Vec<u8>) -> Result<(), IpcError>;
#[tauri::command] async fn tab_resize_pty(tab_id: String, cols: u16, rows: u16) -> Result<(), IpcError>;
#[tauri::command] async fn tab_close(tab_id: String) -> Result<(), IpcError>; // Strictly idempotent

// --- Dual ACP Engine (agy + copilot) ---
#[tauri::command] async fn acp_start_session(
    req: StartAcpSessionReq,
    on_event: tauri::ipc::Channel<AcpStreamEvent>,
) -> Result<AcpSessionDto, IpcError>;
#[tauri::command] async fn acp_resume_session(
    tab_id: String,
    on_event: tauri::ipc::Channel<AcpStreamEvent>,
) -> Result<AcpSessionDto, IpcError>;
#[tauri::command] async fn acp_send_prompt(req: SendPromptReq) -> Result<DispatchReceiptDto, IpcError>;
#[tauri::command] async fn acp_cancel_turn(tab_id: String) -> Result<(), IpcError>;
#[tauri::command] async fn acp_respond_permission(req: PermissionResponseReq) -> Result<(), IpcError>;
#[tauri::command] async fn acp_set_config_option(tab_id: String, option_id: String, value: String) -> Result<AcpSessionDto, IpcError>;
#[tauri::command] async fn acp_apply_effort_preset(req: ApplyEffortPresetReq, on_event: tauri::ipc::Channel<AcpStreamEvent>) -> Result<AcpSessionDto, IpcError>;
#[tauri::command] async fn acp_list_presets() -> Result<Vec<EffortPresetDto>, IpcError>;
#[tauri::command] async fn acp_list_models(provider: AgentProvider) -> Result<Vec<ModelInfoDto>, IpcError>;

// --- Copilot Quota Circuit Breaker ---
#[tauri::command] async fn copilot_get_quota_status() -> Result<CopilotQuotaStatusDto, IpcError>;
#[tauri::command] async fn copilot_reroute_to_agy(req: RerouteTaskReq, on_event: tauri::ipc::Channel<AcpStreamEvent>) -> Result<AcpSessionDto, IpcError>;

// --- Inline Diff Review & File Watcher ---
#[tauri::command] async fn annotation_list(worktree_id: String) -> Result<Vec<ReviewAnnotationDto>, IpcError>;
#[tauri::command] async fn annotation_upsert(req: UpsertAnnotationReq) -> Result<ReviewAnnotationDto, IpcError>;
#[tauri::command] async fn annotation_delete(annotation_id: String) -> Result<(), IpcError>;
#[tauri::command] async fn annotation_compile_and_send(req: SendReviewCommentsReq) -> Result<DispatchReceiptDto, IpcError>;
#[tauri::command] async fn watcher_subscribe(worktree_id: String, on_change: tauri::ipc::Channel<WorktreeInvalidationEvent>) -> Result<(), IpcError>;
```

### 4.2 TypeScript IPC Contract (`src/ipc/contracts.ts`)

```ts
export type TabKind = 'acp_agy' | 'acp_copilot' | 'pty_shell';
export type TabState = 'Spawning' | 'Running' | 'Detached' | 'Exited' | 'Tombstoned';
export type AgentProvider = 'agy' | 'copilot';
export type DiffSide = 'old' | 'new';
export type PermissionDecision = 'allow_once' | 'reject_once';

export interface IncarnationHandle {
  sessionId: string;
  pid: number;
  startTime100ns: number;
}

export interface TabDto {
  id: string;
  worktreeId: string;
  kind: TabKind;
  title: string;
  state: TabState;
  incarnation: IncarnationHandle | null;
  exitCode: number | null;
}

export interface TabStateEvent {
  tabId: string;
  state: TabState;
  exitCode: number | null;
}

export type AcpStreamEvent =
  | { type: 'text_delta'; tabId: string; text: string }
  | { type: 'thought_delta'; tabId: string; text: string }
  | { type: 'tool_call'; tabId: string; callId: string; title: string; status: string }
  | { type: 'permission_request'; tabId: string; requestId: string; summary: string; options: PermissionDecision[] }
  | { type: 'config_options_updated'; tabId: string; options: AcpConfigOptionDto[] }
  | { type: 'turn_complete'; tabId: string; stopReason: string }
  | { type: 'rate_limited'; tabId: string; provider: AgentProvider; retryAfterSecs: number; cooldownUntil: string }
  | { type: 'spilled_prompt'; tabId: string; tempFilePath: string; originalBytes: number }
  | { type: 'error'; tabId: string; code: string; message: string };

export interface CopilotQuotaStatusDto {
  windowRequests: number;
  quotaLimit: number;
  usagePct: number;
  warningActive: boolean;     // true when usagePct >= 80
  circuitOpen: boolean;       // true when now < cooldownUntil
  cooldownUntil: string | null;
  remainingCooldownSecs: number;
}
```

---

## 5. Tab / Worktree / PTY Finite State Machine

### 5.1 State Diagram

```mermaid
stateDiagram-v2
    [*] --> Spawning : tab_spawn_pty / acp_start_session
    Spawning --> Running : Child PID + Job Object bound + start_time captured
    Spawning --> Exited : Spawn failure (binary missing / ConPTY error)
    Spawning --> Tombstoned : tab_close / worktree_remove (pre-bind abort)

    Running --> Detached : UI pane hidden / WebGL disposed / app restart
    Running --> Exited : Child exits naturally (incarnation match verified)
    Running --> Tombstoned : tab_close / worktree_remove

    Detached --> Running : UI re-attaches / session/resume
    Detached --> Exited : Child exits while detached (incarnation match)
    Detached --> Tombstoned : tab_close / worktree_remove

    Exited --> Running : User restarts tab (new incarnation handle)
    Exited --> Tombstoned : tab_close / worktree_remove

    Tombstoned --> Tombstoned : tab_close (idempotent no-op, returns Ok(()))
```

### 5.2 Formal Transition Table & Incarnation Guard

Every live process is tracked by a composite **Incarnation Handle**:
```rust
pub struct IncarnationHandle {
    pub session_id: Uuid,
    pub pid: u32,
    pub start_time_100ns: u64, // Win32 GetProcessTimes() lpCreationTime
}
```
Windows aggressively reuses PIDs. Before any termination, signal, or exit-event mutation, the supervisor verifies `(session_id, pid, start_time_100ns)` against the live table.

| From | Event | Guard | To | Side Effects |
|---|---|---|---|---|
| *(none)* | `Spawn` | Worktree `status == 'Active'` | `Spawning` | Insert `tabs` row; create Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`). |
| `Spawning` | `ProcessBound` | Not yet `Tombstoned` | `Running` | Assign child to Job Object; record `(session_id, pid, start_time_100ns)` in DB; start reader/coalescer. |
| `Spawning` | `Close` | *(always)* | `Tombstoned` | Set `tombstoned_at = now()`; drop Job Object handle (kills process tree if spawned); return `Ok(())`. |
| `Running` | `Detach` | — | `Detached` | Frontend disposes `WebglAddon` (preserving xterm JS scrollback); backend keeps PTY/ACP alive. |
| `Running` / `Detached` | `ProcessExited(h)` | `h == active_incarnation` | `Exited` | Record `exit_code`; close Job Object; emit `TabStateEvent::Exited`. |
| `Running` / `Detached` | `Close` | *(always)* | `Tombstoned` | Write `state = 'Tombstoned', tombstoned_at = now()` inside SQLite transaction; close Job Object (OS atomically kills entire process tree); remove from in-memory map; return `Ok(())`. |
| `Exited` | `Close` | *(always)* | `Tombstoned` | Write `state = 'Tombstoned', tombstoned_at = now()`; return `Ok(())`. |
| `Tombstoned` | `Close` | *(always)* | `Tombstoned` | **Idempotent no-op:** returns `Ok(())` without error even if PTY/worktree is already gone. |
| `Tombstoned` | `ProcessExited(h)` | *(stale callback)* | `Tombstoned` | **Ignored:** `Tombstoned` is strictly absorbing; stale exit notifications cannot resurrect or mutate the row. |

### 5.3 Proof of Idempotent Close & Zero Ghost Tabs

1. **Idempotent Close:** `tab_close(tab_id)` and `worktree_remove(worktree_id)` execute a single SQLite WAL transaction that sets `state = 'Tombstoned'` and `tombstoned_at = COALESCE(tombstoned_at, datetime('now'))` before touching the OS process or filesystem. If the row is already `Tombstoned`, the PTY is already exited, or the worktree directory was deleted externally, the OS cleanup errors (`ERROR_FILE_NOT_FOUND`, `git worktree remove` missing path) are treated as satisfied post-conditions (followed by `git worktree prune`) and the command returns `Ok(())`.
2. **Zero Ghost Tabs:**
   - `Tombstoned` has **no outgoing transitions** to any non-tombstoned state.
   - All UI queries (`tab_list`, `worktree_list`, startup hydration) strictly filter `WHERE tombstoned_at IS NULL AND state != 'Tombstoned'`.
   - On startup, any pre-crash `Spawning` or `Running` rows whose `(pid, start_time_100ns)` is no longer alive are reconciled to `Exited` (never resurrected as fake `Running` tabs), while `Tombstoned` rows remain permanently excluded.

---

## 6. Key Subsystem Guarantees

- **Windows ConPTY & Frame Coalescing:** Uses `portable-pty-psmux` with runtime `RtlGetVersion` detection (`PSEUDOCONSOLE_PASSTHROUGH_MODE` enabled only on `build >= 22621`). PTY stdout is micro-batched over a 4–8 ms window and coalesced across DEC Mode 2026 (`\x1b[?2026h` … `\x1b[?2026l`) synchronized-output frames before pushing raw `Uint8Array` chunks over `tauri::ipc::Channel`.
- **Serialized Git Engine:** Every repo owns a `tokio::sync::Mutex<()>` queue. All mutating Git commands (`worktree add --lock`, `worktree remove`, `worktree prune`) acquire this lock and spawn `git.exe` with `CREATE_NO_WINDOW` (`0x0800_0000`) and `-c core.longpaths=true`, preventing `.git/index.lock` races.
- **Dual ACP Engine:**
  - Strict JSON-RPC 2.0 over newline-delimited stdio; `clientCapabilities = { fs: { readTextFile: false, writeTextFile: false }, terminal: false }`.
  - `session/cancel` **always** resolves/cancels all pending `session/request_permission` request IDs locally *before* transmitting `session/cancel`.
  - **`agy`:** `std::fs::canonicalize(cwd)`, `mcpServers: []`, `AGY_CLI_DISABLE_AUTO_UPDATE=true`, **185 KB prompt guard** (spills oversized prompts to a restricted `%LOCALAPPDATA%\orca-workspace\tmp\` file with a file reference), prefers `session/resume` over `session/load`, and implements the 3-Tier Orchestrator Effort Shifter (`deep-plan` defaults to `gemini-4-carbon:high` + `gemini-4-hydrogen:medium` to preserve the Claude Partner Pool for `max-rigor`, with Gemini's `low` / `medium` / `high` / `xhigh` thought-level naming normalized against live ACP `configOptions`).
  - **`copilot`:** Prefers native `GitHubCopilotCLI\copilot.exe`, strips `COPILOT_ALLOW_ALL`, sets `_meta["github.com/copilot"].interactive = false` on probes, dynamically validates advertised models (handling `-32602` cleanly), enforces a **16 KB compact-prompt ceiling**, tracks `/usage` + 80% warning banner, and opens a timed circuit breaker on HTTP 429 with one-click **"Reroute Task to `agy`"**.
- **File Watcher & `@pierre/diffs` Inline Review:** Dedicated OS thread (`std::thread::spawn`) running `notify-debouncer-mini` (200 ms), ignoring `.git/objects`, `node_modules`, `target`, `.tmp`. Any batch or buffer overflow triggers a single coalesced `git status --porcelain=v2`. Annotations validate line bounds against current hunks before mounting and compile unresolved items + 3 lines of hunk context into compact Markdown.
- **Frontend `TerminalWebGLPool` & Matte Editorial UI:** Warm-paper light (`#FAF7F0` surface, `#111811` primary ink, 1px hairline borders, zero golden gradients) + low-glare matte charcoal dark toggle. `WebglAddon` attaches only to visible terminal panes, disposes on hide/detach (preserving JS scrollback), falls back to DOM renderer if `webglcontextlost` fires twice within 30 seconds, and respects `pinnedToBottom`.
