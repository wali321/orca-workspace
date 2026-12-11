import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useWorkspaceStore } from './store/workspaceStore';
import { useAgentStore } from './store/agentStore';
import { WorktreeSidebar } from './components/sidebar/WorktreeSidebar';
import { AgentChatPane } from './components/center/AgentChatPane';
import { TerminalPane } from './components/center/TerminalPane';
import { terminalWebGLPool } from './components/center/TerminalWebGLPool';
import { DiffReviewPane } from './components/review/DiffReviewPane';
import { CmuxStatusBar } from './components/CmuxStatusBar';
import { CommandPalette, type PaletteCommand } from './components/CommandPalette';
import type { AgentProvider, AgentTownEntity } from './ipc/contracts';
import type { BuildingDef } from './town/layout';
import {
  acpApplyEffortPreset,
  acpStartSession,
  formatIpcError,
  gitStatus,
  isTauriRuntime,
  pickRepoFolder,
  repoList,
  repoRegister,
  runtimeInfo,
  tabClose,
  tabList,
  tabSpawnPty,
  watcherSubscribe,
  worktreeList,
} from './ipc/client';

// Lazy-loaded so sprite atlas & pathfinding add zero bytes and zero ms to initial startup.
const LazyAgentTownView = lazy(() => import('./components/AgentTownView'));

const EFFORT_CYCLE = ['scout', 'balanced', 'deep-plan', 'max-rigor'] as const;

export function App() {
  const {
    theme,
    centerMode,
    selectedRepoId,
    worktreesByRepo,
    selectedWorktreeId,
    tabsByWorktree,
    activeTabId,
    errorBanner,
    toggleTheme,
    setCenterMode,
    setRuntimeInfo,
    setRepos,
    selectRepo,
    setWorktrees,
    selectWorktree,
    setTabs,
    upsertTab,
    updateTabState,
    removeTab,
    setActiveTab,
    setGitStatus,
    setErrorBanner,
  } = useWorkspaceStore();

  const {
    sessionsByTab,
    activeAgentTabId,
    upsertSession,
    replacePendingSession,
    removeSession,
    setActiveAgentTab,
    applyStreamEvent,
  } = useAgentStore();

  const [viewMode, setViewMode] = useState<'workspace' | 'town'>(() =>
    typeof window !== 'undefined' &&
    new URLSearchParams(window.location.search).get('view') === 'town'
      ? 'town'
      : 'workspace',
  );
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [diffOpen, setDiffOpen] = useState(true);
  const [sidebarWidth, setSidebarWidth] = useState(244);
  const [diffWidth, setDiffWidth] = useState(380);
  const [splitRatio, setSplitRatio] = useState(0.5);
  const [paletteOpen, setPaletteOpen] = useState(false);

  const centerColRef = useRef<HTMLDivElement | null>(null);

  const worktrees = selectedRepoId ? worktreesByRepo[selectedRepoId] ?? [] : [];
  const activeWorktree = worktrees.find((w) => w.id === selectedWorktreeId) ?? null;
  const tabs = selectedWorktreeId ? tabsByWorktree[selectedWorktreeId] ?? [] : [];
  const ptyTabs = tabs.filter((t) => t.kind === 'pty_shell');

  useEffect(() => {
    if (!isTauriRuntime()) return;
    void (async () => {
      try {
        const info = await runtimeInfo();
        setRuntimeInfo(info);
        const repos = await repoList();
        setRepos(repos);
        if (repos[0]) {
          selectRepo(repos[0].id);
          const wts = await worktreeList(repos[0].id);
          setWorktrees(repos[0].id, wts);
          if (wts[0]) selectWorktree(wts[0].id);
        }
      } catch (err) {
        setErrorBanner(formatIpcError(err));
      }
    })();
  }, [setRuntimeInfo, setRepos, selectRepo, setWorktrees, selectWorktree, setErrorBanner]);

  useEffect(() => {
    if (!selectedWorktreeId || !isTauriRuntime()) return;
    let cancelled = false;
    let statusInFlight = false;
    let statusQueued = false;

    const triggerCoalescedStatus = () => {
      if (cancelled) return;
      if (statusInFlight) {
        statusQueued = true;
        return;
      }
      statusInFlight = true;
      void gitStatus(selectedWorktreeId)
        .then((next) => {
          if (!cancelled) setGitStatus(selectedWorktreeId, next);
        })
        .catch(() => {})
        .finally(() => {
          statusInFlight = false;
          if (statusQueued && !cancelled) {
            statusQueued = false;
            triggerCoalescedStatus();
          }
        });
    };

    void (async () => {
      try {
        const [liveTabs, status] = await Promise.all([
          tabList(selectedWorktreeId),
          gitStatus(selectedWorktreeId),
        ]);
        if (cancelled) return;
        setTabs(selectedWorktreeId, liveTabs);
        setGitStatus(selectedWorktreeId, status);
        if (liveTabs[0]) setActiveTab(liveTabs[0].id);
        await watcherSubscribe(selectedWorktreeId, () => {
          triggerCoalescedStatus();
        });
      } catch (err) {
        if (!cancelled) setErrorBanner(formatIpcError(err));
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [selectedWorktreeId, setTabs, setGitStatus, setActiveTab, setErrorBanner]);

  const handleSpawnTerminal = useCallback(async () => {
    if (!activeWorktree || !isTauriRuntime()) return;
    setErrorBanner(null);
    let resolvedTabId: string | null = null;
    const earlyChunks: Uint8Array[] = [];
    const termTheme =
      theme === 'dark'
        ? { background: '#0D0F12', foreground: '#E6EDF3', cursor: '#3FB950' }
        : { background: '#FAF7F0', foreground: '#111811', cursor: '#1E4D3B' };

    try {
      const tab = await tabSpawnPty(
        {
          worktreeId: activeWorktree.id,
          cwd: activeWorktree.canonicalPath,
          title: `pwsh:${activeWorktree.branch}`,
          cols: 120,
          rows: 32,
        },
        (bytes) => {
          if (resolvedTabId) {
            terminalWebGLPool.writeBytes(resolvedTabId, bytes);
          } else {
            earlyChunks.push(bytes);
          }
        },
        (event) => {
          updateTabState(event.tabId, event.state, event.exitCode);
        },
      );
      resolvedTabId = tab.id;
      terminalWebGLPool.getOrCreate(tab.id, termTheme);
      for (const chunk of earlyChunks) {
        terminalWebGLPool.writeBytes(tab.id, chunk);
      }
      earlyChunks.length = 0;
      upsertTab(tab);
      setViewMode('workspace');
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }, [activeWorktree, theme, updateTabState, upsertTab, setErrorBanner]);

  const handleLaunchAcp = useCallback(
    async (provider: AgentProvider) => {
      if (!activeWorktree || !isTauriRuntime()) return;
      setErrorBanner(null);
      setViewMode('workspace');
      const pendingId = `pending-${provider}-${Date.now()}`;
      upsertSession({
        id: pendingId,
        tabId: pendingId,
        worktreeId: activeWorktree.id,
        provider,
        remoteSessionId: null,
        modelId: null,
        thoughtLevel: null,
        effortPresetId: provider === 'agy' ? 'deep-plan' : null,
        overlayPath: null,
        configOptions: [],
        booting: true,
      });
      try {
        const session = await acpStartSession(
          {
            worktreeId: activeWorktree.id,
            cwd: activeWorktree.canonicalPath,
            provider,
            effortPresetId: provider === 'agy' ? 'deep-plan' : undefined,
          },
          applyStreamEvent,
        );
        const stillOpen = replacePendingSession(pendingId, session);
        if (!stillOpen) {
          void tabClose(session.tabId);
        }
      } catch (err) {
        removeSession(pendingId);
        setErrorBanner(formatIpcError(err));
      }
    },
    [
      activeWorktree,
      applyStreamEvent,
      upsertSession,
      replacePendingSession,
      removeSession,
      setErrorBanner,
    ],
  );

  const handleCloseTab = useCallback(
    async (tabId: string) => {
      terminalWebGLPool.destroy(tabId);
      removeTab(tabId);
      if (isTauriRuntime()) {
        try {
          await tabClose(tabId);
        } catch (err) {
          setErrorBanner(formatIpcError(err));
        }
      }
    },
    [removeTab, setErrorBanner],
  );

  const handleCycleEffort = useCallback(() => {
    if (!activeAgentTabId || !isTauriRuntime()) return;
    const session = sessionsByTab[activeAgentTabId];
    if (!session || session.provider !== 'agy') return;
    const curIdx = EFFORT_CYCLE.indexOf(
      (session.effortPresetId ?? 'deep-plan') as (typeof EFFORT_CYCLE)[number],
    );
    const nextPreset = EFFORT_CYCLE[(curIdx + 1) % EFFORT_CYCLE.length]!;
    void acpApplyEffortPreset(
      { tabId: session.tabId, presetId: nextPreset },
      applyStreamEvent,
    )
      .then(upsertSession)
      .catch((err) => setErrorBanner(formatIpcError(err)));
  }, [activeAgentTabId, sessionsByTab, applyStreamEvent, upsertSession, setErrorBanner]);

  const handleBrowseRepo = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const picked = await pickRepoFolder();
      if (!picked) return;
      const repo = await repoRegister(picked);
      const all = await repoList();
      setRepos(all);
      selectRepo(repo.id);
      const wts = await worktreeList(repo.id);
      setWorktrees(repo.id, wts);
      if (wts[0]) selectWorktree(wts[0].id);
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }, [setRepos, selectRepo, setWorktrees, selectWorktree, setErrorBanner]);

  // Global cmux keybindings
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!e.ctrlKey) return;
      const key = e.key.toLowerCase();

      if (key === 'k') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (e.shiftKey && key === 't') {
        e.preventDefault();
        setViewMode((m) => (m === 'workspace' ? 'town' : 'workspace'));
      } else if (e.shiftKey && key === 'a') {
        e.preventDefault();
        void handleLaunchAcp('agy');
      } else if (!e.shiftKey && key === 't') {
        e.preventDefault();
        void handleSpawnTerminal();
      } else if (!e.shiftKey && key === 'b') {
        e.preventDefault();
        setSidebarOpen((v) => !v);
      } else if (!e.shiftKey && key === 'd') {
        e.preventDefault();
        setDiffOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleLaunchAcp, handleSpawnTerminal]);

  const handleFocusTownAgent = useCallback(
    (entity: AgentTownEntity) => {
      setViewMode('workspace');
      if (entity.id.startsWith('sim-')) {
        setCenterMode(entity.provider === 'pty' ? 'terminal' : 'split');
        return;
      }
      if (entity.worktreeId) {
        selectWorktree(entity.worktreeId);
      }
      if (entity.provider === 'pty') {
        setActiveTab(entity.id);
        setCenterMode('terminal');
      } else {
        setActiveAgentTab(entity.id);
        setCenterMode('split');
      }
    },
    [selectWorktree, setActiveAgentTab, setActiveTab, setCenterMode],
  );

  const handleFocusTownBuilding = useCallback(
    (building: BuildingDef) => {
      setViewMode('workspace');
      if (building.focusTarget === 'terminal') {
        setCenterMode('terminal');
      } else if (building.focusTarget === 'chat') {
        setCenterMode('split');
      } else if (building.focusTarget === 'diff') {
        setDiffOpen(true);
      } else if (building.focusTarget === 'sidebar') {
        setSidebarOpen(true);
      }
    },
    [setCenterMode],
  );

  // Draggable split divider handlers
  function startDragLeft(e: React.MouseEvent) {
    e.preventDefault();
    const startX = e.clientX;
    const startW = sidebarWidth;
    const onMove = (mv: MouseEvent) => {
      setSidebarWidth(Math.max(180, Math.min(420, startW + (mv.clientX - startX))));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  }

  function startDragRight(e: React.MouseEvent) {
    e.preventDefault();
    const startX = e.clientX;
    const startW = diffWidth;
    const onMove = (mv: MouseEvent) => {
      setDiffWidth(Math.max(260, Math.min(640, startW - (mv.clientX - startX))));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  }

  function startDragHorizontal(e: React.MouseEvent) {
    e.preventDefault();
    const container = centerColRef.current;
    if (!container) return;
    const rect = container.getBoundingClientRect();
    const onMove = (mv: MouseEvent) => {
      const ratio = (mv.clientY - rect.top) / Math.max(1, rect.height);
      setSplitRatio(Math.max(0.2, Math.min(0.8, ratio)));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  }

  const paletteCommands = useMemo<PaletteCommand[]>(() => {
    const cmds: PaletteCommand[] = [
      {
        id: 'open-repo',
        group: 'repo',
        label: 'Browse & Open Git Repository Folder...',
        run: () => void handleBrowseRepo(),
      },
      {
        id: 'new-pty',
        group: 'pty',
        label: 'Spawn New ConPTY Shell Tab',
        shortcut: 'Ctrl+T',
        run: () => void handleSpawnTerminal(),
      },
      {
        id: 'launch-agy',
        group: 'acp',
        label: 'Launch Antigravity (agy) ACP Session',
        shortcut: 'Ctrl+Shift+A',
        run: () => void handleLaunchAcp('agy'),
      },
      {
        id: 'launch-copilot',
        group: 'acp',
        label: 'Launch GitHub Copilot CLI (Compact <=16KB) Session',
        run: () => void handleLaunchAcp('copilot'),
      },
      {
        id: 'launch-claude',
        group: 'acp',
        label: 'Launch Claude Code (claude --acp) Session',
        run: () => void handleLaunchAcp('claude'),
      },
      {
        id: 'launch-cursor',
        group: 'acp',
        label: 'Launch Cursor Agent (cursor-agent acp) Session',
        run: () => void handleLaunchAcp('cursor'),
      },
      {
        id: 'launch-codex',
        group: 'acp',
        label: 'Launch OpenAI Codex (codex --acp) Session',
        run: () => void handleLaunchAcp('codex'),
      },
      {
        id: 'launch-gemini',
        group: 'acp',
        label: 'Launch Google Gemini CLI (gemini --experimental-acp) Session',
        run: () => void handleLaunchAcp('gemini'),
      },
      {
        id: 'toggle-town',
        group: 'view',
        label: 'Toggle 2D Animated Agent Activity Town',
        shortcut: 'Ctrl+Shift+T',
        run: () => setViewMode((m) => (m === 'workspace' ? 'town' : 'workspace')),
      },
      {
        id: 'toggle-sidebar',
        group: 'view',
        label: 'Toggle Worktrees & Sessions Sidebar',
        shortcut: 'Ctrl+B',
        run: () => setSidebarOpen((v) => !v),
      },
      {
        id: 'toggle-diff',
        group: 'view',
        label: 'Toggle Changes & Diff Review Pane',
        shortcut: 'Ctrl+D',
        run: () => setDiffOpen((v) => !v),
      },
      {
        id: 'mode-split',
        group: 'layout',
        label: 'Harness Layout: SPLIT (Chat + Terminal)',
        run: () => {
          setViewMode('workspace');
          setCenterMode('split');
        },
      },
      {
        id: 'mode-terminal',
        group: 'layout',
        label: 'Harness Layout: TERMINAL Only',
        run: () => {
          setViewMode('workspace');
          setCenterMode('terminal');
        },
      },
      {
        id: 'mode-chat',
        group: 'layout',
        label: 'Harness Layout: ACP CHAT Only',
        run: () => {
          setViewMode('workspace');
          setCenterMode('chat');
        },
      },
      {
        id: 'cycle-effort',
        group: 'agy',
        label: 'Cycle Effort Shifter Preset (scout/balanced/deep-plan/max-rigor)',
        run: handleCycleEffort,
      },
      {
        id: 'toggle-theme',
        group: 'theme',
        label: `Switch Theme (${theme === 'dark' ? 'Warm Paper Light' : 'Matte Terminal Dark'})`,
        run: toggleTheme,
      },
    ];

    for (const tab of ptyTabs) {
      cmds.push({
        id: `focus-tab-${tab.id}`,
        group: 'tab',
        label: `Focus Terminal: ${tab.title} (${tab.state})`,
        run: () => {
          setViewMode('workspace');
          setActiveTab(tab.id);
        },
      });
    }

    return cmds;
  }, [
    handleBrowseRepo,
    handleSpawnTerminal,
    handleLaunchAcp,
    handleCycleEffort,
    setCenterMode,
    setActiveTab,
    toggleTheme,
    theme,
    ptyTabs,
  ]);

  return (
    <div
      className="flex h-screen w-screen flex-col overflow-hidden"
      style={{ backgroundColor: 'var(--bg-canvas)' }}
    >
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {sidebarOpen && (
          <>
            <WorktreeSidebar width={sidebarWidth} />
            <div className="split-handle-v" onMouseDown={startDragLeft} />
          </>
        )}

        <main className="flex min-w-0 flex-1 flex-col">
          {/* Compact 28px cmux / tmux top harness header */}
          <header
            className="flex h-7 shrink-0 items-center justify-between px-2 hairline-b select-none"
            style={{ backgroundColor: 'var(--bg-elevated)' }}
          >
            <div className="flex items-center gap-1.5 min-w-0">
              {(['split', 'terminal', 'chat'] as const).map((mode) => {
                const active = viewMode === 'workspace' && centerMode === mode;
                return (
                  <button
                    key={mode}
                    type="button"
                    onClick={() => {
                      setViewMode('workspace');
                      setCenterMode(mode);
                    }}
                    className="px-2 py-0.5 text-[10px] font-bold uppercase tracking-wider hairline-all cursor-pointer"
                    style={{
                      backgroundColor: active ? 'var(--accent-primary)' : 'var(--bg-surface)',
                      color: active ? 'var(--accent-ink)' : 'var(--ink-secondary)',
                    }}
                  >
                    {mode}
                  </button>
                );
              })}
              <button
                type="button"
                onClick={() => setViewMode((m) => (m === 'town' ? 'workspace' : 'town'))}
                title="Toggle 2D Agent Activity Town (Ctrl+Shift+T)"
                className="px-2 py-0.5 text-[10px] font-bold uppercase tracking-wider hairline-all cursor-pointer"
                style={{
                  backgroundColor: viewMode === 'town' ? 'var(--status-green)' : 'var(--bg-surface)',
                  color: viewMode === 'town' ? 'var(--accent-ink)' : 'var(--ink-secondary)',
                }}
              >
                AGENT TOWN
              </button>
            </div>

            <div className="flex items-center gap-1 shrink-0">
              <button
                type="button"
                onClick={() => setSidebarOpen((v) => !v)}
                title="Toggle Sidebar (Ctrl+B)"
                className="px-1.5 py-0.5 text-[10px] hairline-all cursor-pointer"
                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-muted)' }}
              >
                [B]
              </button>
              <button
                type="button"
                onClick={() => setDiffOpen((v) => !v)}
                title="Toggle Diff Pane (Ctrl+D)"
                className="px-1.5 py-0.5 text-[10px] hairline-all cursor-pointer"
                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-muted)' }}
              >
                [D]
              </button>
              <button
                type="button"
                disabled={!activeWorktree}
                onClick={() => void handleSpawnTerminal()}
                title="New ConPTY Shell (Ctrl+T)"
                className="px-2 py-0.5 text-[10px] font-bold uppercase hairline-all cursor-pointer disabled:opacity-40"
                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--status-green)' }}
              >
                + PTY
              </button>
            </div>
          </header>

          {errorBanner && (
            <div
              className="flex items-center justify-between px-2.5 py-1 text-[11px] hairline-b"
              style={{ backgroundColor: 'var(--danger-bg)', color: 'var(--danger-ink)' }}
            >
              <span className="truncate">{errorBanner}</span>
              <button
                type="button"
                onClick={() => setErrorBanner(null)}
                className="ml-2 text-[10px] underline cursor-pointer"
              >
                Dismiss
              </button>
            </div>
          )}

          {viewMode === 'town' ? (
            <Suspense
              fallback={
                <div
                  className="flex flex-1 items-center justify-center text-xs"
                  style={{ color: 'var(--ink-muted)', backgroundColor: 'var(--bg-surface)' }}
                >
                  Loading 16-bit Agent Town...
                </div>
              }
            >
              <LazyAgentTownView
                visible={true}
                theme={theme}
                onFocusAgent={handleFocusTownAgent}
                onFocusBuilding={handleFocusTownBuilding}
              />
            </Suspense>
          ) : (
            <div ref={centerColRef} className="flex min-h-0 flex-1 flex-col">
              {(centerMode === 'split' || centerMode === 'chat') && (
                <div
                  className="flex min-h-0 flex-col"
                  style={{
                    height: centerMode === 'split' ? `${Math.round(splitRatio * 100)}%` : '100%',
                  }}
                >
                  <AgentChatPane worktree={activeWorktree} className="flex-1" />
                </div>
              )}

              {centerMode === 'split' && (
                <div className="split-handle-h" onMouseDown={startDragHorizontal} />
              )}

              {(centerMode === 'split' || centerMode === 'terminal') && (
                <section className="flex min-h-0 flex-1 flex-col">
                  {/* Compact 28px tmux-style tab strip */}
                  <div
                    className="flex h-7 shrink-0 items-center gap-1 px-1.5 hairline-b overflow-x-auto select-none"
                    style={{ backgroundColor: 'var(--bg-elevated)' }}
                  >
                    {ptyTabs.length === 0 ? (
                      <span className="px-1.5 text-[11px]" style={{ color: 'var(--ink-muted)' }}>
                        [0: no-pty]
                      </span>
                    ) : (
                      ptyTabs.map((tab, idx) => {
                        const active = tab.id === activeTabId;
                        const dotColor =
                          tab.state === 'Running'
                            ? 'var(--status-green)'
                            : tab.state === 'Spawning'
                              ? 'var(--status-amber)'
                              : 'var(--ink-muted)';
                        return (
                          <div
                            key={tab.id}
                            onAuxClick={(e) => {
                              if (e.button === 1) {
                                e.preventDefault();
                                void handleCloseTab(tab.id);
                              }
                            }}
                            className="flex items-center gap-1.5 px-2 py-0.5 text-[11px] hairline-all"
                            style={{
                              backgroundColor: active ? 'var(--bg-surface)' : 'transparent',
                              borderColor: active ? 'var(--accent-primary)' : 'var(--border-hairline)',
                            }}
                          >
                            <button
                              type="button"
                              onClick={() => setActiveTab(tab.id)}
                              className="flex items-center gap-1 cursor-pointer"
                            >
                              <span style={{ color: dotColor }}>●</span>
                              <span>
                                {idx + 1}: {tab.title}
                              </span>
                            </button>
                            <button
                              type="button"
                              onClick={() => void handleCloseTab(tab.id)}
                              title="Close & tombstone tab (or middle-click)"
                              className="text-[11px] cursor-pointer"
                              style={{ color: 'var(--danger-ink)' }}
                            >
                              ×
                            </button>
                          </div>
                        );
                      })
                    )}
                    <button
                      type="button"
                      disabled={!activeWorktree}
                      onClick={() => void handleSpawnTerminal()}
                      className="px-1.5 py-0.5 text-[11px] hairline-all cursor-pointer disabled:opacity-40"
                      style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--status-green)' }}
                    >
                      +
                    </button>
                  </div>

                  <div className="relative min-h-0 flex-1">
                    {activeTabId ? (
                      <TerminalPane tabId={activeTabId} visible={true} theme={theme} />
                    ) : (
                      <div
                        className="flex h-full items-center justify-center text-[11px]"
                        style={{ color: 'var(--ink-muted)', backgroundColor: 'var(--term-bg)' }}
                      >
                        Press <kbd className="mx-1 px-1 hairline-all" style={{ color: 'var(--status-green)' }}>Ctrl+T</kbd> to spawn a Win32 Job-Object ConPTY shell.
                      </div>
                    )}
                  </div>
                </section>
              )}
            </div>
          )}
        </main>

        {diffOpen && (
          <>
            <div className="split-handle-v" onMouseDown={startDragRight} />
            <DiffReviewPane width={diffWidth} />
          </>
        )}
      </div>

      <CmuxStatusBar
        viewMode={viewMode}
        onCycleEffort={handleCycleEffort}
        onOpenPalette={() => setPaletteOpen(true)}
      />

      <CommandPalette
        open={paletteOpen}
        commands={paletteCommands}
        onClose={() => setPaletteOpen(false)}
      />
    </div>
  );
}

export default App;
