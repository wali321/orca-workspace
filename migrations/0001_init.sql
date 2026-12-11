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

CREATE TABLE IF NOT EXISTS tabs (
    id                           TEXT PRIMARY KEY,
    worktree_id                  TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
    kind                         TEXT NOT NULL CHECK (kind IN ('acp_agy', 'acp_copilot', 'pty_shell')),
    title                        TEXT NOT NULL,
    state                        TEXT NOT NULL CHECK (state IN ('Spawning', 'Running', 'Detached', 'Exited', 'Tombstoned')),
    incarnation_pid              INTEGER,
    incarnation_start_time_100ns INTEGER,
    exit_code                    INTEGER,
    tombstoned_at                TEXT,
    created_at                   TEXT NOT NULL,
    updated_at                   TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tabs_worktree_live
    ON tabs(worktree_id, state) WHERE tombstoned_at IS NULL;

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
