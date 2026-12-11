import { memo, useEffect, useState } from 'react';
import { useWorkspaceStore } from '../store/workspaceStore';
import { useAgentStore } from '../store/agentStore';
import { terminalWebGLPool } from './center/TerminalWebGLPool';

interface CmuxStatusBarProps {
  viewMode: 'workspace' | 'town';
  onCycleEffort: () => void;
  onOpenPalette: () => void;
}

export const CmuxStatusBar = memo(function CmuxStatusBar({
  viewMode,
  onCycleEffort,
  onOpenPalette,
}: CmuxStatusBarProps) {
  const repos = useWorkspaceStore((s) => s.repos);
  const selectedRepoId = useWorkspaceStore((s) => s.selectedRepoId);
  const worktreesByRepo = useWorkspaceStore((s) => s.worktreesByRepo);
  const selectedWorktreeId = useWorkspaceStore((s) => s.selectedWorktreeId);
  const tabsByWorktree = useWorkspaceStore((s) => s.tabsByWorktree);
  const runtimeInfo = useWorkspaceStore((s) => s.runtimeInfo);

  const sessionsByTab = useAgentStore((s) => s.sessionsByTab);
  const activeAgentTabId = useAgentStore((s) => s.activeAgentTabId);
  const quotaStatus = useAgentStore((s) => s.quotaStatus);

  const [webglCount, setWebglCount] = useState(0);

  useEffect(() => {
    const update = () => setWebglCount(terminalWebGLPool.getStats().attachedWebglCount);
    update();
    const timer = window.setInterval(update, 1500);
    return () => window.clearInterval(timer);
  }, []);

  const repo = repos.find((r) => r.id === selectedRepoId) ?? null;
  const worktrees = selectedRepoId ? worktreesByRepo[selectedRepoId] ?? [] : [];
  const activeWorktree = worktrees.find((w) => w.id === selectedWorktreeId) ?? null;
  const ptyCount = Object.values(tabsByWorktree).reduce(
    (sum, list) => sum + list.filter((t) => t.kind === 'pty_shell').length,
    0,
  );
  const activeSession = activeAgentTabId ? sessionsByTab[activeAgentTabId] ?? null : null;
  const effortLabel = activeSession?.effortPresetId ?? 'deep-plan';
  const copilotCooldown = quotaStatus?.circuitOpen ?? false;

  return (
    <footer
      className="flex h-6 shrink-0 items-center justify-between px-2 text-[11px] hairline-t select-none"
      style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--ink-muted)' }}
    >
      <div className="flex items-center gap-2 min-w-0">
        <span
          className="px-1.5 py-0 font-bold tracking-wider"
          style={{
            backgroundColor: viewMode === 'town' ? 'var(--status-green)' : 'var(--accent-primary)',
            color: 'var(--accent-ink)',
          }}
        >
          {viewMode === 'town' ? 'TOWN' : 'ORCA'}
        </span>
        <span className="truncate" style={{ color: 'var(--ink-primary)' }}>
          {repo && activeWorktree ? `${repo.displayName}@${activeWorktree.branch}` : 'no-repo'}
        </span>
        {activeWorktree?.isLocked && (
          <span style={{ color: 'var(--status-amber)' }}>[LOCKED]</span>
        )}
      </div>

      <div className="flex items-center gap-3 shrink-0">
        <button
          type="button"
          onClick={onCycleEffort}
          title="Cycle agy Effort Shifter preset"
          className="px-1.5 cursor-pointer hairline-all"
          style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--status-blue)' }}
        >
          effort:{effortLabel}
        </button>

        <span
          style={{
            color: copilotCooldown
              ? 'var(--status-amber)'
              : quotaStatus?.warningActive
                ? 'var(--status-amber)'
                : 'var(--status-green)',
          }}
        >
          {copilotCooldown
            ? `COPILOT: 429 (${quotaStatus?.remainingCooldownSecs ?? 0}s)`
            : 'COPILOT: OK'}
        </span>
      </div>

      <div className="flex items-center gap-3 shrink-0">
        <span>PTY:{ptyCount}</span>
        <span>WebGL:{webglCount}/1</span>
        <span>Win:{runtimeInfo ? runtimeInfo.windowsBuild : 'web'}</span>
        <button
          type="button"
          onClick={onOpenPalette}
          className="px-1.5 cursor-pointer hairline-all"
          style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
        >
          Ctrl+K: Palette
        </button>
      </div>
    </footer>
  );
});
