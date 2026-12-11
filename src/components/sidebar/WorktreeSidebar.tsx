import { memo, useState } from 'react';
import { useWorkspaceStore } from '../../store/workspaceStore';
import {
  formatIpcError,
  isTauriRuntime,
  pickRepoFolder,
  repoList,
  repoRegister,
  worktreeCreate,
  worktreeList,
  worktreeRemove,
} from '../../ipc/client';

interface WorktreeSidebarProps {
  width: number;
}

export const WorktreeSidebar = memo(function WorktreeSidebar({ width }: WorktreeSidebarProps) {
  const {
    repos,
    selectedRepoId,
    worktreesByRepo,
    selectedWorktreeId,
    theme,
    toggleTheme,
    setRepos,
    selectRepo,
    setWorktrees,
    selectWorktree,
    setErrorBanner,
  } = useWorkspaceStore();

  const [repoPathInput, setRepoPathInput] = useState('');
  const [newBranch, setNewBranch] = useState('');
  const [busy, setBusy] = useState(false);

  const selectedRepo = repos.find((r) => r.id === selectedRepoId) ?? null;
  const worktrees = selectedRepoId ? worktreesByRepo[selectedRepoId] ?? [] : [];

  async function registerPath(path: string) {
    if (!path.trim() || !isTauriRuntime()) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      const repo = await repoRegister(path.trim());
      const all = await repoList();
      setRepos(all);
      selectRepo(repo.id);
      const wts = await worktreeList(repo.id);
      setWorktrees(repo.id, wts);
      if (wts[0]) selectWorktree(wts[0].id);
      setRepoPathInput('');
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleBrowseFolder() {
    if (!isTauriRuntime()) return;
    try {
      const picked = await pickRepoFolder();
      if (picked) {
        await registerPath(picked);
      }
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }

  async function handleRegisterRepo(e: React.FormEvent) {
    e.preventDefault();
    await registerPath(repoPathInput);
  }

  async function handleCreateWorktree(e: React.FormEvent) {
    e.preventDefault();
    if (!selectedRepo || !newBranch.trim() || !isTauriRuntime()) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      const sanitized = newBranch.trim().replace(/[\\/:\s]+/g, '-');
      const targetPath = `${selectedRepo.canonicalPath}-${sanitized}`;
      const wt = await worktreeCreate({
        repoId: selectedRepo.id,
        branch: newBranch.trim(),
        targetPath,
      });
      const wts = await worktreeList(selectedRepo.id);
      setWorktrees(selectedRepo.id, wts);
      selectWorktree(wt.id);
      setNewBranch('');
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleRemoveWorktree(worktreeId: string) {
    if (!selectedRepo || !isTauriRuntime()) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      await worktreeRemove(worktreeId, true);
      const wts = await worktreeList(selectedRepo.id);
      setWorktrees(selectedRepo.id, wts);
      if (selectedWorktreeId === worktreeId) {
        selectWorktree(wts[0]?.id ?? null);
      }
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <aside
      className="flex h-full shrink-0 flex-col select-none"
      style={{ width, backgroundColor: 'var(--bg-rail)' }}
    >
      <div
        className="flex h-7 items-center justify-between px-2.5 hairline-b"
        style={{ backgroundColor: 'var(--bg-elevated)' }}
      >
        <span className="text-[11px] font-bold tracking-wider uppercase">
          WORKTREES
        </span>
        <button
          type="button"
          onClick={toggleTheme}
          title="Toggle Matte Terminal Dark / Warm Paper Light"
          className="px-1.5 py-0.5 text-[10px] uppercase hairline-all cursor-pointer"
          style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-secondary)' }}
        >
          {theme === 'dark' ? 'Light' : 'Dark'}
        </button>
      </div>

      <form onSubmit={handleRegisterRepo} className="p-2 hairline-b space-y-1">
        <div className="flex items-center justify-between">
          <label className="text-[10px] uppercase tracking-wider" style={{ color: 'var(--ink-muted)' }}>
            Open Repository
          </label>
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleBrowseFolder()}
            className="px-1.5 py-0.5 text-[10px] font-semibold uppercase hairline-all cursor-pointer"
            style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--status-blue)' }}
          >
            Browse...
          </button>
        </div>
        <div className="flex gap-1">
          <input
            type="text"
            value={repoPathInput}
            onChange={(e) => setRepoPathInput(e.target.value)}
            placeholder="C:\path\to\repo"
            className="min-w-0 flex-1 px-1.5 py-1 text-[11px] hairline-all outline-none"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
          />
          <button
            type="submit"
            disabled={busy}
            className="px-2 py-1 text-[11px] font-semibold cursor-pointer"
            style={{ backgroundColor: 'var(--accent-primary)', color: 'var(--accent-ink)' }}
          >
            +
          </button>
        </div>
      </form>

      <div className="flex-1 overflow-y-auto px-1.5 py-2 space-y-3">
        <div>
          <div className="px-1 pb-1 text-[10px] uppercase tracking-wider" style={{ color: 'var(--ink-muted)' }}>
            Repos ({repos.length})
          </div>
          {repos.length === 0 && (
            <div className="px-1 text-[11px]" style={{ color: 'var(--ink-muted)' }}>
              Click &quot;Browse...&quot; or press Ctrl+K.
            </div>
          )}
          <div className="space-y-0.5">
            {repos.map((repo) => {
              const active = repo.id === selectedRepoId;
              return (
                <button
                  key={repo.id}
                  type="button"
                  onClick={() => selectRepo(repo.id)}
                  className="flex w-full items-center gap-1.5 px-1.5 py-1 text-left text-[11px] truncate cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--bg-active)' : 'transparent',
                    color: active ? 'var(--ink-primary)' : 'var(--ink-secondary)',
                    fontWeight: active ? 600 : 400,
                  }}
                >
                  <span style={{ color: active ? 'var(--status-green)' : 'var(--ink-muted)' }}>
                    {active ? '▸' : '·'}
                  </span>
                  <span className="truncate">{repo.displayName}</span>
                </button>
              );
            })}
          </div>
        </div>

        {selectedRepo && (
          <div>
            <div className="px-1 pb-1 text-[10px] uppercase tracking-wider" style={{ color: 'var(--ink-muted)' }}>
              Worktrees ({worktrees.length})
            </div>
            <div className="space-y-1">
              {worktrees.map((wt) => {
                const active = wt.id === selectedWorktreeId;
                return (
                  <div
                    key={wt.id}
                    className="flex items-center justify-between px-1.5 py-1 text-[11px] hairline-all"
                    style={{
                      backgroundColor: active ? 'var(--bg-surface)' : 'transparent',
                      borderColor: active ? 'var(--accent-primary)' : 'var(--border-hairline)',
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => selectWorktree(wt.id)}
                      className="min-w-0 flex-1 text-left truncate cursor-pointer"
                    >
                      <div className="font-semibold truncate">{wt.branch}</div>
                      <div className="text-[10px]" style={{ color: 'var(--ink-muted)' }}>
                        {wt.isMain ? 'main' : wt.isLocked ? 'locked' : 'linked'}
                      </div>
                    </button>
                    {!wt.isMain && (
                      <button
                        type="button"
                        onClick={() => void handleRemoveWorktree(wt.id)}
                        title="Remove worktree idempotently"
                        className="ml-1 px-1 text-[10px] cursor-pointer"
                        style={{ color: 'var(--danger-ink)' }}
                      >
                        ×
                      </button>
                    )}
                  </div>
                );
              })}
            </div>

            <form onSubmit={handleCreateWorktree} className="mt-2 flex gap-1">
              <input
                type="text"
                value={newBranch}
                onChange={(e) => setNewBranch(e.target.value)}
                placeholder="feat/new-branch"
                className="min-w-0 flex-1 px-1.5 py-1 text-[11px] hairline-all outline-none"
                style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
              />
              <button
                type="submit"
                disabled={busy}
                className="px-1.5 py-1 text-[11px] hairline-all cursor-pointer"
                style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--status-green)' }}
              >
                +WT
              </button>
            </form>
          </div>
        )}
      </div>
    </aside>
  );
});
