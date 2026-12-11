import { create } from 'zustand';
import type {
  GitDiffDto,
  GitStatusDto,
  RepoDto,
  RuntimeInfoDto,
  TabDto,
  TabState,
  WorktreeDto,
} from '../ipc/contracts';

export type ThemeMode = 'light' | 'dark';
export type CenterMode = 'split' | 'chat' | 'terminal';

interface WorkspaceState {
  theme: ThemeMode;
  centerMode: CenterMode;
  runtimeInfo: RuntimeInfoDto | null;
  repos: RepoDto[];
  selectedRepoId: string | null;
  worktreesByRepo: Record<string, WorktreeDto[]>;
  selectedWorktreeId: string | null;
  tabsByWorktree: Record<string, TabDto[]>;
  activeTabId: string | null;
  gitStatusByWorktree: Record<string, GitStatusDto>;
  selectedDiffFile: string | null;
  activeDiff: GitDiffDto | null;
  errorBanner: string | null;

  setTheme: (theme: ThemeMode) => void;
  toggleTheme: () => void;
  setCenterMode: (mode: CenterMode) => void;
  setRuntimeInfo: (info: RuntimeInfoDto) => void;
  setRepos: (repos: RepoDto[]) => void;
  selectRepo: (repoId: string | null) => void;
  setWorktrees: (repoId: string, worktrees: WorktreeDto[]) => void;
  selectWorktree: (worktreeId: string | null) => void;
  setTabs: (worktreeId: string, tabs: TabDto[]) => void;
  upsertTab: (tab: TabDto) => void;
  updateTabState: (tabId: string, state: TabState, exitCode: number | null) => void;
  removeTab: (tabId: string) => void;
  setActiveTab: (tabId: string | null) => void;
  setGitStatus: (worktreeId: string, status: GitStatusDto) => void;
  setSelectedDiffFile: (file: string | null) => void;
  setActiveDiff: (diff: GitDiffDto | null) => void;
  setErrorBanner: (msg: string | null) => void;
}

export const useWorkspaceStore = create<WorkspaceState>((set) => ({
  theme: 'dark',
  centerMode: 'split',
  runtimeInfo: null,
  repos: [],
  selectedRepoId: null,
  worktreesByRepo: {},
  selectedWorktreeId: null,
  tabsByWorktree: {},
  activeTabId: null,
  gitStatusByWorktree: {},
  selectedDiffFile: null,
  activeDiff: null,
  errorBanner: null,

  setTheme: (theme) => {
    document.documentElement.setAttribute('data-theme', theme);
    set({ theme });
  },

  toggleTheme: () =>
    set((s) => {
      const next: ThemeMode = s.theme === 'light' ? 'dark' : 'light';
      document.documentElement.setAttribute('data-theme', next);
      return { theme: next };
    }),

  setCenterMode: (centerMode) => set({ centerMode }),
  setRuntimeInfo: (runtimeInfo) => set({ runtimeInfo }),
  setRepos: (repos) => set({ repos }),
  selectRepo: (selectedRepoId) => set({ selectedRepoId }),

  setWorktrees: (repoId, worktrees) =>
    set((s) => ({
      worktreesByRepo: { ...s.worktreesByRepo, [repoId]: worktrees },
    })),

  selectWorktree: (selectedWorktreeId) =>
    set({ selectedWorktreeId, selectedDiffFile: null, activeDiff: null }),

  setTabs: (worktreeId, tabs) =>
    set((s) => ({
      tabsByWorktree: { ...s.tabsByWorktree, [worktreeId]: tabs },
    })),

  upsertTab: (tab) =>
    set((s) => {
      const existing = s.tabsByWorktree[tab.worktreeId] ?? [];
      const filtered = existing.filter((t) => t.id !== tab.id);
      return {
        tabsByWorktree: {
          ...s.tabsByWorktree,
          [tab.worktreeId]: [...filtered, tab],
        },
        activeTabId: tab.id,
      };
    }),

  updateTabState: (tabId, state, exitCode) =>
    set((s) => {
      const nextMap: Record<string, TabDto[]> = {};
      for (const [wtId, list] of Object.entries(s.tabsByWorktree)) {
        nextMap[wtId] = list.map((t) =>
          t.id === tabId ? { ...t, state, exitCode } : t,
        );
      }
      return { tabsByWorktree: nextMap };
    }),

  removeTab: (tabId) =>
    set((s) => {
      const nextMap: Record<string, TabDto[]> = {};
      let nextActive = s.activeTabId;
      for (const [wtId, list] of Object.entries(s.tabsByWorktree)) {
        const filtered = list.filter((t) => t.id !== tabId);
        nextMap[wtId] = filtered;
        if (nextActive === tabId) {
          nextActive = filtered[0]?.id ?? null;
        }
      }
      return { tabsByWorktree: nextMap, activeTabId: nextActive };
    }),

  setActiveTab: (activeTabId) => set({ activeTabId }),

  setGitStatus: (worktreeId, status) =>
    set((s) => ({
      gitStatusByWorktree: { ...s.gitStatusByWorktree, [worktreeId]: status },
    })),

  setSelectedDiffFile: (selectedDiffFile) => set({ selectedDiffFile }),
  setActiveDiff: (activeDiff) => set({ activeDiff }),
  setErrorBanner: (errorBanner) => set({ errorBanner }),
}));
