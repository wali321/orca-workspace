import { Channel, invoke } from '@tauri-apps/api/core';
import type {
  AcpSessionDto,
  AcpStreamEvent,
  AgentProvider,
  AgentTownEntity,
  CopilotQuotaStatusDto,
  CreateWorktreeReq,
  DispatchReceiptDto,
  EffortPresetDto,
  GitDiffDto,
  GitStatusDto,
  PermissionDecision,
  ProviderStatusDto,
  RepoDto,
  ReviewAnnotationDto,
  RuntimeInfoDto,
  SpawnPtyReq,
  TabDto,
  TabStateEvent,
  UpsertAnnotationReq,
  WorktreeDto,
  WorktreeInvalidationEvent,
} from './contracts';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** Formats Rust `IpcError { code, message }` objects cleanly instead of `[object Object]`. */
export function formatIpcError(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object') {
    const rec = err as Record<string, unknown>;
    if (typeof rec.message === 'string') {
      return typeof rec.code === 'string' ? `[${rec.code}] ${rec.message}` : rec.message;
    }
    try {
      return JSON.stringify(err);
    } catch {
      return 'Unknown IPC error';
    }
  }
  return String(err);
}

export async function runtimeInfo(): Promise<RuntimeInfoDto> {
  return invoke<RuntimeInfoDto>('runtime_info');
}

export async function pickRepoFolder(): Promise<string | null> {
  return invoke<string | null>('pick_repo_folder');
}

export async function repoRegister(path: string): Promise<RepoDto> {
  return invoke<RepoDto>('repo_register', { path });
}

export async function repoList(): Promise<RepoDto[]> {
  return invoke<RepoDto[]>('repo_list');
}

export async function worktreeList(repoId: string): Promise<WorktreeDto[]> {
  return invoke<WorktreeDto[]>('worktree_list', { repoId });
}

export async function worktreeCreate(req: CreateWorktreeReq): Promise<WorktreeDto> {
  return invoke<WorktreeDto>('worktree_create', { req });
}

export async function worktreeRemove(worktreeId: string, force: boolean): Promise<void> {
  return invoke<void>('worktree_remove', { worktreeId, force });
}

export async function gitStatus(worktreeId: string): Promise<GitStatusDto> {
  return invoke<GitStatusDto>('git_status', { worktreeId });
}

export async function gitDiff(
  worktreeId: string,
  filePath?: string,
  staged = false,
): Promise<GitDiffDto> {
  return invoke<GitDiffDto>('git_diff', {
    worktreeId,
    filePath: filePath ?? null,
    staged,
  });
}

export async function tabList(worktreeId: string): Promise<TabDto[]> {
  return invoke<TabDto[]>('tab_list', { worktreeId });
}

export async function tabSpawnPty(
  req: SpawnPtyReq,
  onOutput: (chunk: Uint8Array) => void,
  onState: (event: TabStateEvent) => void,
): Promise<TabDto> {
  const outputChannel = new Channel<ArrayBuffer | Uint8Array | number[]>((payload) => {
    if (payload instanceof Uint8Array) {
      onOutput(payload);
    } else if (payload instanceof ArrayBuffer) {
      onOutput(new Uint8Array(payload));
    } else if (Array.isArray(payload)) {
      onOutput(new Uint8Array(payload));
    }
  });

  const stateChannel = new Channel<TabStateEvent>((event) => {
    onState(event);
  });

  return invoke<TabDto>('tab_spawn_pty', {
    req,
    onOutput: outputChannel,
    onState: stateChannel,
  });
}

export async function tabWritePty(tabId: string, text: string): Promise<void> {
  const bytes = Array.from(new TextEncoder().encode(text));
  return invoke<void>('tab_write_pty', { tabId, data: bytes });
}

export async function tabResizePty(tabId: string, cols: number, rows: number): Promise<void> {
  return invoke<void>('tab_resize_pty', { tabId, cols, rows });
}

export async function tabClose(tabId: string): Promise<void> {
  return invoke<void>('tab_close', { tabId });
}

export async function acpListProviders(): Promise<ProviderStatusDto[]> {
  return invoke<ProviderStatusDto[]>('acp_list_providers');
}

export async function acpListPresets(): Promise<EffortPresetDto[]> {
  return invoke<EffortPresetDto[]>('acp_list_presets');
}

export async function copilotGetQuotaStatus(): Promise<CopilotQuotaStatusDto> {
  return invoke<CopilotQuotaStatusDto>('copilot_get_quota_status');
}

export async function acpStartSession(
  req: {
    worktreeId: string;
    cwd: string;
    provider: AgentProvider;
    title?: string;
    effortPresetId?: string;
    modelId?: string;
  },
  onEvent: (event: AcpStreamEvent) => void,
): Promise<AcpSessionDto> {
  const channel = new Channel<AcpStreamEvent>(onEvent);
  return invoke<AcpSessionDto>('acp_start_session', { req, onEvent: channel });
}

export async function acpSendPrompt(tabId: string, prompt: string): Promise<DispatchReceiptDto> {
  return invoke<DispatchReceiptDto>('acp_send_prompt', { req: { tabId, prompt } });
}

export async function acpCancelTurn(tabId: string): Promise<void> {
  return invoke<void>('acp_cancel_turn', { tabId });
}

export async function acpRespondPermission(
  tabId: string,
  requestId: string,
  decision: PermissionDecision,
): Promise<void> {
  return invoke<void>('acp_respond_permission', {
    req: { tabId, requestId, decision },
  });
}

export async function acpApplyEffortPreset(
  req: {
    tabId: string;
    presetId: string;
    manualPlanner?: string;
    manualExecutor?: string;
  },
  onEvent: (event: AcpStreamEvent) => void,
): Promise<AcpSessionDto> {
  const channel = new Channel<AcpStreamEvent>(onEvent);
  return invoke<AcpSessionDto>('acp_apply_effort_preset', { req, onEvent: channel });
}

export async function copilotRerouteToAgy(
  req: {
    worktreeId: string;
    cwd: string;
    prompt: string;
    effortPresetId?: string;
  },
  onEvent: (event: AcpStreamEvent) => void,
): Promise<AcpSessionDto> {
  const channel = new Channel<AcpStreamEvent>(onEvent);
  return invoke<AcpSessionDto>('copilot_reroute_to_agy', { req, onEvent: channel });
}

export async function annotationList(worktreeId: string): Promise<ReviewAnnotationDto[]> {
  return invoke<ReviewAnnotationDto[]>('annotation_list', { worktreeId });
}

export async function annotationUpsert(req: UpsertAnnotationReq): Promise<ReviewAnnotationDto> {
  return invoke<ReviewAnnotationDto>('annotation_upsert', { req });
}

export async function annotationDelete(annotationId: string): Promise<void> {
  return invoke<void>('annotation_delete', { annotationId });
}

export async function annotationCompileAndSend(
  worktreeId: string,
  tabId: string,
): Promise<DispatchReceiptDto> {
  return invoke<DispatchReceiptDto>('annotation_compile_and_send', {
    req: { worktreeId, tabId },
  });
}

export async function watcherSubscribe(
  worktreeId: string,
  onChange: (event: WorktreeInvalidationEvent) => void,
): Promise<void> {
  const channel = new Channel<WorktreeInvalidationEvent>(onChange);
  return invoke<void>('watcher_subscribe', { worktreeId, onChange: channel });
}

export async function agentTownSnapshot(): Promise<AgentTownEntity[]> {
  return invoke<AgentTownEntity[]>('agent_town_snapshot');
}

export async function agentTownSubscribe(
  onSnapshot: (entities: AgentTownEntity[]) => void,
): Promise<void> {
  const channel = new Channel<AgentTownEntity[]>(onSnapshot);
  return invoke<void>('agent_town_subscribe', { onSnapshot: channel });
}
