export type TabKind =
  | 'acp_agy'
  | 'acp_copilot'
  | 'acp_claude'
  | 'acp_cursor'
  | 'acp_codex'
  | 'acp_gemini'
  | 'pty_shell';
export type TabState = 'Spawning' | 'Running' | 'Detached' | 'Exited' | 'Tombstoned';
export type WorktreeStatus = 'Active' | 'MissingOnDisk' | 'Tombstoned';
export type AgentProvider = 'agy' | 'copilot' | 'claude' | 'cursor' | 'codex' | 'gemini';
export type DiffSide = 'old' | 'new';

export interface ProviderStatusDto {
  id: AgentProvider;
  label: string;
  shortLabel: string;
  detected: boolean;
  binaryPath: string | null;
  installHint: string;
}

export interface IncarnationHandle {
  sessionId: string;
  pid: number;
  startTime100ns: number;
}

export interface RepoDto {
  id: string;
  canonicalPath: string;
  displayName: string;
  defaultBranch: string;
  createdAt: string;
  updatedAt: string;
}

export interface WorktreeDto {
  id: string;
  repoId: string;
  branch: string;
  headSha: string;
  canonicalPath: string;
  isMain: boolean;
  isLocked: boolean;
  status: WorktreeStatus;
  tombstonedAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface TabDto {
  id: string;
  worktreeId: string;
  kind: TabKind;
  title: string;
  state: TabState;
  incarnation: IncarnationHandle | null;
  exitCode: number | null;
  tombstonedAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface TabStateEvent {
  tabId: string;
  state: TabState;
  exitCode: number | null;
}

export interface GitStatusEntryDto {
  path: string;
  origPath: string | null;
  indexStatus: string;
  worktreeStatus: string;
  untracked: boolean;
}

export interface GitStatusDto {
  headOid: string | null;
  branch: string | null;
  ahead: number;
  behind: number;
  entries: GitStatusEntryDto[];
}

export interface GitDiffDto {
  worktreeId: string;
  baseSha: string;
  patch: string;
}

export interface RuntimeInfoDto {
  windowsBuild: number;
  conptyPassthroughEnabled: boolean;
  agyBin: string | null;
  copilotBin: string | null;
}

export interface SpawnPtyReq {
  worktreeId: string;
  cwd: string;
  title?: string;
  program?: string;
  args?: string[];
  cols: number;
  rows: number;
}

export interface CreateWorktreeReq {
  repoId: string;
  branch: string;
  targetPath: string;
  baseRef?: string;
}

export type PermissionDecision = 'allow_once' | 'reject_once';

export interface AcpConfigOptionValue {
  value: string;
  label: string | null;
}

export interface AcpConfigOptionDto {
  id: string;
  category: string | null;
  name: string | null;
  currentValue: string | null;
  options: AcpConfigOptionValue[];
}

export interface AcpSessionDto {
  id: string;
  tabId: string;
  worktreeId: string;
  provider: AgentProvider;
  remoteSessionId: string | null;
  modelId: string | null;
  thoughtLevel: string | null;
  effortPresetId: string | null;
  overlayPath: string | null;
  configOptions: AcpConfigOptionDto[];
}

export interface EffortPresetDto {
  id: string;
  label: string;
  plannerSpec: string;
  executorSpec: string;
  liveModel: string | null;
  liveThoughtLevel: string | null;
  settingsOverlayJson: string;
  isBuiltin: boolean;
  sortOrder: number;
}

export interface CopilotQuotaStatusDto {
  windowRequests: number;
  quotaLimit: number;
  usagePct: number;
  warningActive: boolean;
  circuitOpen: boolean;
  cooldownUntil: string | null;
  remainingCooldownSecs: number;
}

export interface DispatchReceiptDto {
  tabId: string;
  provider: AgentProvider;
  originalBytes: number;
  spilledToFile: string | null;
}

export type AcpStreamEvent =
  | { type: 'text_delta'; tabId: string; text: string }
  | { type: 'thought_delta'; tabId: string; text: string }
  | { type: 'tool_call'; tabId: string; callId: string; title: string; status: string }
  | {
      type: 'permission_request';
      tabId: string;
      requestId: string;
      summary: string;
      options: PermissionDecision[];
    }
  | { type: 'config_options_updated'; tabId: string; options: AcpConfigOptionDto[] }
  | { type: 'turn_complete'; tabId: string; stopReason: string }
  | {
      type: 'rate_limited';
      tabId: string;
      provider: AgentProvider;
      retryAfterSecs: number;
      cooldownUntil: string;
    }
  | { type: 'spilled_prompt'; tabId: string; tempFilePath: string; originalBytes: number }
  | { type: 'error'; tabId: string; code: string; message: string };

export interface ReviewAnnotationDto {
  id: string;
  worktreeId: string;
  filePath: string;
  side: DiffSide;
  startLine: number;
  endLine: number;
  baseSha: string;
  draftText: string;
  resolved: boolean;
  dispatchedSessionId: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface UpsertAnnotationReq {
  id?: string;
  worktreeId: string;
  filePath: string;
  side: DiffSide;
  startLine: number;
  endLine: number;
  baseSha: string;
  draftText: string;
}

export interface WorktreeInvalidationEvent {
  worktreeId: string;
  reason: string;
}

export type AgentTownProvider =
  | 'agy'
  | 'copilot'
  | 'claude'
  | 'cursor'
  | 'codex'
  | 'gemini'
  | 'pty';

export type AgentTownActivity =
  | 'planning'
  | 'coding'
  | 'terminal'
  | 'git_worktree'
  | 'testing'
  | 'reviewing'
  | 'waiting_permission'
  | 'cooldown_429'
  | 'idle'
  | 'detached'
  | 'tombstoned';

export interface AgentTownEntity {
  id: string;
  worktreeId: string;
  label: string;
  provider: AgentTownProvider;
  activity: AgentTownActivity;
  detail: string;
}
