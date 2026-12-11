import { memo, useEffect, useRef, useState } from 'react';
import { useAgentStore } from '../../store/agentStore';
import { useWorkspaceStore } from '../../store/workspaceStore';
import {
  acpCancelTurn,
  acpListPresets,
  acpListProviders,
  acpSendPrompt,
  acpStartSession,
  copilotGetQuotaStatus,
  formatIpcError,
  isTauriRuntime,
  tabClose,
} from '../../ipc/client';
import type { AgentProvider, ProviderStatusDto, WorktreeDto } from '../../ipc/contracts';
import { EffortShifterBar } from './EffortShifterBar';
import { CopilotQuotaBanner } from './CopilotQuotaBanner';
import { PermissionPromptCard } from './PermissionPromptCard';

interface AgentChatPaneProps {
  worktree: WorktreeDto | null;
  className?: string;
}

export const AgentChatPane = memo(function AgentChatPane({ worktree, className = '' }: AgentChatPaneProps) {
  const {
    sessionsByTab,
    activeAgentTabId,
    transcriptsByTab,
    pendingPermissions,
    busyTabId,
    setPresets,
    upsertSession,
    replacePendingSession,
    removeSession,
    setActiveAgentTab,
    appendUserMessage,
    applyStreamEvent,
    setQuotaStatus,
    setLastFailedCopilotPrompt,
    setBusyTabId,
  } = useAgentStore();
  const { setErrorBanner } = useWorkspaceStore();

  const [promptInput, setPromptInput] = useState('');
  const queuedPromptsRef = useRef<Map<string, string>>(new Map());
  const [providers, setProviders] = useState<ProviderStatusDto[]>([
    { id: 'agy', label: 'Antigravity (agy)', shortLabel: 'agy', detected: true, binaryPath: null, installHint: '' },
    { id: 'copilot', label: 'GitHub Copilot', shortLabel: 'copilot', detected: true, binaryPath: null, installHint: '' },
    { id: 'claude', label: 'Claude Code', shortLabel: 'claude', detected: false, binaryPath: null, installHint: 'npm install -g @anthropic-ai/claude-code' },
    { id: 'cursor', label: 'Cursor Agent', shortLabel: 'cursor', detected: false, binaryPath: null, installHint: 'Install Cursor Agent CLI (cursor-agent)' },
    { id: 'codex', label: 'OpenAI Codex', shortLabel: 'codex', detected: false, binaryPath: null, installHint: 'npm install -g @openai/codex' },
    { id: 'gemini', label: 'Gemini CLI', shortLabel: 'gemini', detected: false, binaryPath: null, installHint: 'npm install -g @google/gemini-cli' },
  ]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    void (async () => {
      try {
        const [presets, quota, detectedProviders] = await Promise.all([
          acpListPresets(),
          copilotGetQuotaStatus(),
          acpListProviders(),
        ]);
        setPresets(presets);
        setQuotaStatus(quota);
        setProviders(detectedProviders);
      } catch {
        // Ignore on initial boot if unavailable.
      }
    })();
  }, [setPresets, setQuotaStatus]);

  const worktreeSessions = Object.values(sessionsByTab).filter(
    (s) => worktree && s.worktreeId === worktree.id,
  );
  const activeSession = activeAgentTabId ? sessionsByTab[activeAgentTabId] ?? null : null;
  const transcript = activeSession ? transcriptsByTab[activeSession.tabId] ?? [] : [];
  const activePerms = activeSession
    ? pendingPermissions.filter((p) => p.tabId === activeSession.tabId)
    : [];

  async function handleLaunchAgent(provider: AgentProvider) {
    if (!worktree || !isTauriRuntime()) return;
    setErrorBanner(null);

    // Instant 0ms optimistic tab so the UI responds immediately while the CLI boots
    const pendingId = `pending-${provider}-${Date.now()}`;
    upsertSession({
      id: pendingId,
      tabId: pendingId,
      worktreeId: worktree.id,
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
          worktreeId: worktree.id,
          cwd: worktree.canonicalPath,
          provider,
          effortPresetId: provider === 'agy' ? 'deep-plan' : undefined,
        },
        applyStreamEvent,
      );
      const stillOpen = replacePendingSession(pendingId, session);
      if (!stillOpen) {
        queuedPromptsRef.current.delete(pendingId);
        // User closed the pending tab before CLI finished booting -> kill & tombstone cleanly
        void tabClose(session.tabId);
        return;
      }
      // If the user already typed & sent a prompt while the CLI was booting, dispatch it now!
      const queued = queuedPromptsRef.current.get(pendingId);
      if (queued) {
        queuedPromptsRef.current.delete(pendingId);
        void dispatchPromptToSession(session.tabId, session.provider, queued);
      }
    } catch (err) {
      queuedPromptsRef.current.delete(pendingId);
      removeSession(pendingId);
      setErrorBanner(formatIpcError(err));
    }
  }

  async function dispatchPromptToSession(
    tabId: string,
    provider: AgentProvider,
    text: string,
  ) {
    appendUserMessage(tabId, text);
    setBusyTabId(tabId);
    setErrorBanner(null);

    try {
      await acpSendPrompt(tabId, text);
      if (provider === 'copilot') {
        const quota = await copilotGetQuotaStatus();
        setQuotaStatus(quota);
      }
    } catch (err) {
      const msg = formatIpcError(err);
      setErrorBanner(msg);
      if (provider === 'copilot') {
        setLastFailedCopilotPrompt(text);
        const quota = await copilotGetQuotaStatus().catch(() => null);
        if (quota) setQuotaStatus(quota);
      }
    } finally {
      setBusyTabId(null);
    }
  }

  async function handleCloseAgentTab(tabId: string) {
    removeSession(tabId);
    if (!tabId.startsWith('pending-') && isTauriRuntime()) {
      try {
        await tabClose(tabId);
      } catch (err) {
        setErrorBanner(formatIpcError(err));
      }
    }
  }

  async function handleSend(e: React.FormEvent) {
    e.preventDefault();
    if (!activeSession || !promptInput.trim() || !isTauriRuntime()) return;
    const text = promptInput.trim();
    setPromptInput('');

    // If CLI is still booting, queue the prompt so it auto-dispatches the moment handshake completes!
    if (activeSession.booting) {
      queuedPromptsRef.current.set(activeSession.tabId, text);
      appendUserMessage(activeSession.tabId, `[Queued while booting...] ${text}`);
      return;
    }

    await dispatchPromptToSession(activeSession.tabId, activeSession.provider, text);
  }

  async function handleCancel() {
    if (!activeSession || !isTauriRuntime()) return;
    try {
      await acpCancelTurn(activeSession.tabId);
      setBusyTabId(null);
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }

  return (
    <section
      className={`flex min-h-0 flex-col ${className}`}
      style={{ backgroundColor: 'var(--bg-surface)' }}
    >
      <div
        className="flex h-7 shrink-0 items-center justify-between gap-2 px-2 hairline-b overflow-hidden select-none"
        style={{ backgroundColor: 'var(--bg-elevated)' }}
      >
        <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto overflow-y-hidden">
          {worktreeSessions.map((s, idx) => {
            const active = activeSession?.tabId === s.tabId;
            return (
              <div
                key={s.tabId}
                onAuxClick={(e) => {
                  if (e.button === 1) {
                    e.preventDefault();
                    void handleCloseAgentTab(s.tabId);
                  }
                }}
                className="flex h-5 shrink-0 items-center gap-1 px-1.5 text-[11px] leading-none whitespace-nowrap hairline-all"
                style={{
                  backgroundColor: active ? 'var(--bg-surface)' : 'transparent',
                  borderColor: active ? 'var(--accent-primary)' : 'var(--border-hairline)',
                  fontWeight: active ? 600 : 400,
                }}
              >
                <button
                  type="button"
                  onClick={() => setActiveAgentTab(s.tabId)}
                  className="flex items-center gap-1 whitespace-nowrap cursor-pointer"
                >
                  <span
                    style={{
                      color: s.booting
                        ? 'var(--status-amber)'
                        : s.provider === 'agy'
                          ? 'var(--status-blue)'
                          : 'var(--status-green)',
                    }}
                  >
                    {s.booting ? '◌' : '▸'}
                  </span>
                  <span>
                    {idx + 1}: {s.provider}
                    {s.booting ? ' (booting...)' : s.effortPresetId ? `:${s.effortPresetId}` : ''}
                  </span>
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleCloseAgentTab(s.tabId);
                  }}
                  title="Close & terminate agent session (or middle-click)"
                  className="ml-0.5 px-0.5 text-[11px] leading-none cursor-pointer"
                  style={{ color: 'var(--danger-ink)' }}
                >
                  ×
                </button>
              </div>
            );
          })}
          {worktreeSessions.length === 0 && (
            <span className="text-[11px] whitespace-nowrap" style={{ color: 'var(--ink-muted)' }}>
              ACP HARNESS · IDLE
            </span>
          )}
        </div>

        <div className="flex items-center gap-1 shrink-0">
          {providers.map((p) => (
            <button
              key={p.id}
              type="button"
              disabled={!worktree}
              onClick={() => void handleLaunchAgent(p.id)}
              title={
                p.detected
                  ? `Launch ${p.label}${p.binaryPath ? ` (${p.binaryPath})` : ''}`
                  : `${p.label} not found on PATH — ${p.installHint}`
              }
              className="h-5 px-1.5 text-[10px] leading-none font-semibold whitespace-nowrap hairline-all cursor-pointer disabled:opacity-40"
              style={{
                backgroundColor:
                  p.id === 'agy' ? 'var(--accent-primary)' : 'var(--bg-surface)',
                color:
                  p.id === 'agy'
                    ? 'var(--accent-ink)'
                    : p.detected
                      ? 'var(--ink-primary)'
                      : 'var(--ink-muted)',
                opacity: p.detected ? 1 : 0.65,
              }}
            >
              +{p.shortLabel}
            </button>
          ))}
        </div>
      </div>

      <CopilotQuotaBanner worktree={worktree} />

      {activeSession?.provider === 'agy' && <EffortShifterBar session={activeSession} />}

      <div className="flex-1 overflow-y-auto p-3 space-y-2.5">
        {transcript.length === 0 ? (
          <div className="flex h-full items-center justify-center">
            <div
              className="w-full max-w-md p-3 hairline-all space-y-1.5 text-[11px]"
              style={{ backgroundColor: 'var(--bg-canvas)', color: 'var(--ink-secondary)' }}
            >
              <div className="font-bold tracking-wider uppercase" style={{ color: 'var(--ink-primary)' }}>
                ORCA CMUX HARNESS · KEYBINDINGS
              </div>
              <div className="grid grid-cols-2 gap-x-4 gap-y-1 pt-1">
                <span><kbd style={{ color: 'var(--status-blue)' }}>Ctrl+K</kbd> Command Palette</span>
                <span><kbd style={{ color: 'var(--status-green)' }}>Ctrl+T</kbd> New ConPTY Shell</span>
                <span><kbd style={{ color: 'var(--status-blue)' }}>Ctrl+Shift+A</kbd> Launch agy</span>
                <span><kbd style={{ color: 'var(--status-amber)' }}>Ctrl+Shift+T</kbd> Agent Town</span>
                <span><kbd style={{ color: 'var(--ink-primary)' }}>Ctrl+B</kbd> Toggle Sidebar</span>
                <span><kbd style={{ color: 'var(--ink-primary)' }}>Ctrl+D</kbd> Toggle Diff Pane</span>
              </div>
            </div>
          </div>
        ) : (
          transcript.map((entry) => (
            <div
              key={entry.id}
              className="p-2.5 text-xs hairline-all whitespace-pre-wrap break-words"
              style={{
                backgroundColor:
                  entry.role === 'user'
                    ? 'var(--bg-rail)'
                    : entry.role === 'thought'
                      ? 'var(--bg-surface)'
                      : 'var(--bg-elevated)',
                color: entry.role === 'thought' ? 'var(--ink-muted)' : 'var(--ink-primary)',
              }}
            >
              <div
                className="text-[10px] font-semibold uppercase tracking-wider mb-1"
                style={{ color: 'var(--ink-muted)' }}
              >
                {entry.role}
              </div>
              <div className={entry.role === 'tool' ? 'font-mono-code text-[11px]' : ''}>
                {entry.text}
              </div>
            </div>
          ))
        )}

        {activePerms.map((perm) => (
          <PermissionPromptCard key={perm.requestId} permission={perm} />
        ))}
      </div>

      <form onSubmit={handleSend} className="flex items-center gap-2 p-2.5 hairline-t">
        <input
          type="text"
          value={promptInput}
          disabled={!activeSession}
          onChange={(e) => setPromptInput(e.target.value)}
          placeholder={
            activeSession?.booting
              ? `Booting ${activeSession.provider} CLI... type now and press Enter to queue`
              : activeSession?.provider === 'copilot'
                ? 'Compact Copilot prompt (<= 16 KB ceiling)...'
                : 'Prompt active agent session (agy >185 KB auto-spills to temp file)...'
          }
          className="min-w-0 flex-1 px-2.5 py-1.5 text-xs hairline-all outline-none"
          style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--ink-primary)' }}
        />
        {busyTabId && activeSession?.tabId === busyTabId ? (
          <button
            type="button"
            onClick={() => void handleCancel()}
            className="px-3 py-1.5 text-xs font-medium cursor-pointer"
            style={{ backgroundColor: 'var(--danger-bg)', color: 'var(--danger-ink)' }}
          >
            Cancel
          </button>
        ) : (
          <button
            type="submit"
            disabled={!activeSession || !promptInput.trim()}
            className="px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-40"
            style={{ backgroundColor: 'var(--accent-primary)', color: 'var(--accent-ink)' }}
          >
            Send
          </button>
        )}
      </form>
    </section>
  );
});
