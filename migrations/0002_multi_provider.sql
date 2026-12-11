-- migrations/0002_multi_provider.sql
-- Expand tabs.kind and acp_sessions.provider CHECK constraints to support
-- Claude Code, Cursor Agent, OpenAI Codex, and Gemini CLI alongside agy & copilot.

PRAGMA foreign_keys = OFF;

CREATE TABLE tabs_new (
    id                           TEXT PRIMARY KEY,
    worktree_id                  TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
    kind                         TEXT NOT NULL CHECK (kind IN (
                                     'acp_agy', 'acp_copilot', 'acp_claude',
                                     'acp_cursor', 'acp_codex', 'acp_gemini', 'pty_shell'
                                 )),
    title                        TEXT NOT NULL,
    state                        TEXT NOT NULL CHECK (state IN ('Spawning', 'Running', 'Detached', 'Exited', 'Tombstoned')),
    incarnation_pid              INTEGER,
    incarnation_start_time_100ns INTEGER,
    exit_code                    INTEGER,
    tombstoned_at                TEXT,
    created_at                   TEXT NOT NULL,
    updated_at                   TEXT NOT NULL
);

INSERT INTO tabs_new
SELECT id, worktree_id, kind, title, state, incarnation_pid, incarnation_start_time_100ns, exit_code, tombstoned_at, created_at, updated_at
FROM tabs;

DROP TABLE tabs;
ALTER TABLE tabs_new RENAME TO tabs;

CREATE INDEX IF NOT EXISTS idx_tabs_worktree_live
    ON tabs(worktree_id, state) WHERE tombstoned_at IS NULL;

CREATE TABLE acp_sessions_new (
    id                  TEXT PRIMARY KEY,
    tab_id              TEXT NOT NULL UNIQUE REFERENCES tabs(id) ON DELETE CASCADE,
    worktree_id         TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
    provider            TEXT NOT NULL CHECK (provider IN ('agy', 'copilot', 'claude', 'cursor', 'codex', 'gemini')),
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

INSERT INTO acp_sessions_new
SELECT id, tab_id, worktree_id, provider, remote_session_id, model_id, thought_level, effort_preset_id, overlay_path, config_options_json, last_turn_at, created_at, updated_at
FROM acp_sessions;

DROP TABLE acp_sessions;
ALTER TABLE acp_sessions_new RENAME TO acp_sessions;

PRAGMA foreign_keys = ON;
