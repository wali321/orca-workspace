# Orca Workspace

A deterministic, Windows-native multi-agent desktop workspace built with **Rust**, **Tauri v2**, **React 19**, **ConPTY**, and **Agent Client Protocol (ACP)** — pairing **Google Antigravity (`agy` CLI)** with **GitHub Copilot CLI (`copilot`)**, isolated Git worktrees, a 3-Tier `agy` Orchestrator Effort Shifter, `@pierre/diffs` inline diff review, and a 16-bit 2D HTML5 Canvas **Agent Activity Town** visualizer.

---

## Screenshots

### `cmux` Terminal Harness (Matte Terminal Dark Default)
![Orca Workspace cmux Terminal Harness](docs/screenshots/orca-cmux-v02.png)

### 16-Bit Pixel-Art Agent Activity Town (`Ctrl+Shift+T`)
![Orca Workspace 16-Bit Agent Town](docs/screenshots/orca-agent-town-16bit-dark.png)

---

## Key Features

- **`cmux` / `tmux` Terminal Multiplexer Harness:**
  - Matte Terminal Dark default (`#0D0F12` canvas, `#13161B` surface, `#1A1E25` header/tabs, `#262B35` 1px hairlines) with Warm-Paper Light (`#FAF7F0`) toggle.
  - Draggable 4px split-pane dividers (Left Worktree rail, Center horizontal ACP Chat / ConPTY split, Right Diff Review pane), 28px tmux-style tab strip with middle-click tombstoning, fixed 24px bottom status bar, native Windows folder picker (`rfd`), and keyboard-driven Command Palette (`Ctrl+K`).
- **Windows ConPTY + Job Object Supervision (`crates/workspace-core`):**
  - Powered by `portable-pty-psmux` with runtime `ntdll!RtlGetVersion` gating for `PSEUDOCONSOLE_PASSTHROUGH_MODE` (Windows 11 build ≥ 22621).
  - Every spawned PTY and ACP child process is bound to a dedicated Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and tracked by composite incarnation handle `(session_id, pid, start_time_100ns)` — zero leaked descendant processes.
  - Raw binary `tauri::ipc::Channel<InvokeResponseBody>` (`Uint8Array`) PTY streaming with 6 ms micro-batching and DEC Mode 2026 (`\x1b[?2026h` / `\x1b[?2026l`) frame coalescing.
  - `TerminalWebGLPool` (`@xterm/xterm` v6) enforces **≤ 1 active WebGL context** at all times with a 2-in-30s `webglcontextlost` DOM fallback circuit breaker.
- **Multi-Provider ACP Engine (`agy`, `copilot`, `claude`, `cursor`, `codex`, `gemini`):**
  - Generic newline-delimited JSON-RPC 2.0 ACP client over stdio that cancels all pending `session/request_permission` request IDs **before** sending `session/cancel`, with automatic Windows `.cmd` shim wrapping (`cmd.exe /C`) under Win32 Job Objects.
  - **Antigravity (`agy`):** Spawns unmodified `agy acp --process-per-session` with `AGY_CLI_DISABLE_AUTO_UPDATE=true`, `mcpServers: []`, automatic **185 KB temp-file prompt spill**, `session/resume` restore, and the **3-Tier Orchestrator Effort Shifter** (`scout`, `deep-plan` defaulting to `gemini-4-carbon:high` + `gemini-4-hydrogen:medium`, `balanced`, `max-rigor`) preserving live `~/.gemini/antigravity-cli/settings.json` keys via deep-merge overlays.
  - **GitHub Copilot CLI (`copilot`):** Prefers native `GitHubCopilotCLI\copilot.exe`, strips `COPILOT_ALLOW_ALL`, enforces a **16 KB compact-prompt ceiling**, tracks quota in SQLite WAL, and opens a timed **HTTP 429 Circuit Breaker** with one-click **"Reroute Task to `agy`"**.
  - **Claude Code (`claude --acp`), Cursor Agent (`cursor-agent acp`), OpenAI Codex (`codex --acp`), & Gemini CLI (`gemini --experimental-acp`):** Auto-discovered on `PATH` / `%APPDATA%\npm` / `%LOCALAPPDATA%` with live detection badges, install hints, Command Palette launchers, and dedicated 16-bit Agent Town character sprites.
- **Serialized Git Worktrees & Inline Diff Review:**
  - Per-repo `tokio::sync::Mutex` queue driving `git.exe` (`CREATE_NO_WINDOW`, `-c core.longpaths=true`) for `worktree add --lock`, idempotent missing-worktree cleanup + `prune`, `status --porcelain=v2`, and unified `diff`.
  - Durable SQLite WAL tombstones (`Spawning → Running → Detached → Exited → Tombstoned`) guaranteeing idempotent close and zero ghost tabs across restarts.
  - Dedicated OS-thread `notify-debouncer-mini` watcher feeding `@pierre/diffs` v1.7.3 inline review annotations + **"Send Review Comments to Agent"**.
- **16-Bit 2D Agent Activity Town (`src/town/`):**
  - Pure HTML5 2D `<canvas>` (`imageSmoothingEnabled = false`, zero WebGL contexts, zero external image dependencies, lazy-loaded via `React.lazy()`).
  - Indexed pixel-art sprite atlas + dirty-cached static layer capped at 30 FPS with instant `cancelAnimationFrame` sleep when hidden or minimized (`0%` idle CPU).
  - Includes live backend telemetry (5 Hz diff-only) + 8-agent `Sim Demo` mode + click-to-focus interactivity.

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+K` | Open / Close Command Palette |
| `Ctrl+T` | Spawn new ConPTY shell tab |
| `Ctrl+Shift+A` | Launch Antigravity (`agy`) ACP session |
| `Ctrl+Shift+T` | Toggle 2D 16-Bit Agent Activity Town |
| `Ctrl+B` | Toggle Left Worktrees & Sessions sidebar |
| `Ctrl+D` | Toggle Right Changes & Diff Review pane |

---

## Architecture

```text
orca-workspace/
├── crates/workspace-core/   # Transport-agnostic Rust core (FSM, SQLite WAL, Git, ConPTY/JobObject, ACP, Watcher, Town)
├── src-tauri/               # Thin single-window Tauri v2 IPC wrapper + native folder picker
├── src/                     # React 19 + TypeScript (strict) + Tailwind CSS v4 + Zustand + xterm v6 + @pierre/diffs
│   └── town/                # Procedural 16-bit pixel-art atlas, pathfinder & 2D Canvas engine
├── migrations/              # SQLite WAL schema (0001_init.sql)
├── tests/                   # TerminalWebGLPool reliability tests
└── .github/workflows/       # Windows CI & NSIS release workflow
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for the full SQLite WAL schema, IPC contract, and Tab FSM specification.

---

## Local Development & Release Build (Windows x64)

### Prerequisites
- Windows 10/11 (x64)
- Rust toolchain (`rustc` ≥ 1.92)
- Node.js 22+ & `pnpm`
- Git for Windows (`git.exe`)
- Optional agent CLIs on disk: `agy.exe` (Google Antigravity CLI) and/or `copilot.exe` (GitHub Copilot CLI)

### Commands
```powershell
# Install frontend dependencies
pnpm install

# Run full verification suite
cargo check --workspace
cargo test -p workspace-core
node --test tests/webgl_pool_reliability.mjs
pnpm typecheck
pnpm build

# Launch live desktop app in dev mode
pnpm tauri dev

# Build optimized Windows release binary & NSIS installer
pnpm tauri build
```

---

## License

MIT
