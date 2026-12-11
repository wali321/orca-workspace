import { create } from 'zustand';
import type {
  AcpSessionDto,
  AcpStreamEvent,
  CopilotQuotaStatusDto,
  EffortPresetDto,
  PermissionDecision,
} from '../ipc/contracts';

export interface TranscriptEntry {
  id: string;
  role: 'user' | 'assistant' | 'thought' | 'tool' | 'system';
  text: string;
}

const MAX_TRANSCRIPT_ENTRIES = 250;

function trimTranscript(entries: TranscriptEntry[]): TranscriptEntry[] {
  return entries.length > MAX_TRANSCRIPT_ENTRIES
    ? entries.slice(entries.length - MAX_TRANSCRIPT_ENTRIES)
    : entries;
}

export interface PendingPermission {
  tabId: string;
  requestId: string;
  summary: string;
  options: PermissionDecision[];
}

export interface UiAcpSession extends AcpSessionDto {
  booting?: boolean;
}

interface AgentState {
  presets: EffortPresetDto[];
  sessionsByTab: Record<string, UiAcpSession>;
  activeAgentTabId: string | null;
  transcriptsByTab: Record<string, TranscriptEntry[]>;
  pendingPermissions: PendingPermission[];
  quotaStatus: CopilotQuotaStatusDto | null;
  lastFailedCopilotPrompt: string | null;
  busyTabId: string | null;

  setPresets: (presets: EffortPresetDto[]) => void;
  upsertSession: (session: UiAcpSession) => void;
  replacePendingSession: (pendingId: string, realSession: AcpSessionDto) => boolean;
  removeSession: (tabId: string) => void;
  setActiveAgentTab: (tabId: string | null) => void;
  appendUserMessage: (tabId: string, text: string) => void;
  applyStreamEvent: (event: AcpStreamEvent) => void;
  clearPermission: (requestId: string) => void;
  setQuotaStatus: (status: CopilotQuotaStatusDto) => void;
  setLastFailedCopilotPrompt: (prompt: string | null) => void;
  setBusyTabId: (tabId: string | null) => void;
}

export const useAgentStore = create<AgentState>((set) => ({
  presets: [],
  sessionsByTab: {},
  activeAgentTabId: null,
  transcriptsByTab: {},
  pendingPermissions: [],
  quotaStatus: null,
  lastFailedCopilotPrompt: null,
  busyTabId: null,

  setPresets: (presets) => set({ presets }),

  upsertSession: (session) =>
    set((s) => ({
      sessionsByTab: { ...s.sessionsByTab, [session.tabId]: session },
      activeAgentTabId: session.tabId,
    })),

  replacePendingSession: (pendingId, realSession) => {
    let existed = false;
    set((s) => {
      if (!s.sessionsByTab[pendingId]) {
        existed = false;
        return s;
      }
      existed = true;
      const nextSessions = { ...s.sessionsByTab };
      delete nextSessions[pendingId];
      nextSessions[realSession.tabId] = realSession;
      return {
        sessionsByTab: nextSessions,
        activeAgentTabId:
          s.activeAgentTabId === pendingId ? realSession.tabId : s.activeAgentTabId,
      };
    });
    return existed;
  },

  removeSession: (tabId) =>
    set((s) => {
      const nextSessions = { ...s.sessionsByTab };
      delete nextSessions[tabId];
      const nextTranscripts = { ...s.transcriptsByTab };
      delete nextTranscripts[tabId];
      const remainingIds = Object.keys(nextSessions);
      return {
        sessionsByTab: nextSessions,
        transcriptsByTab: nextTranscripts,
        pendingPermissions: s.pendingPermissions.filter((p) => p.tabId !== tabId),
        activeAgentTabId:
          s.activeAgentTabId === tabId ? (remainingIds[remainingIds.length - 1] ?? null) : s.activeAgentTabId,
        busyTabId: s.busyTabId === tabId ? null : s.busyTabId,
      };
    }),

  setActiveAgentTab: (activeAgentTabId) => set({ activeAgentTabId }),

  appendUserMessage: (tabId, text) =>
    set((s) => {
      const existing = s.transcriptsByTab[tabId] ?? [];
      return {
        transcriptsByTab: {
          ...s.transcriptsByTab,
          [tabId]: trimTranscript([
            ...existing,
            { id: `u-${Date.now()}-${existing.length}`, role: 'user', text },
          ]),
        },
      };
    }),

  applyStreamEvent: (event) =>
    set((s) => {
      const tabId = event.tabId;
      const existing = [...(s.transcriptsByTab[tabId] ?? [])];

      switch (event.type) {
        case 'text_delta': {
          const last = existing[existing.length - 1];
          if (last && last.role === 'assistant') {
            existing[existing.length - 1] = { ...last, text: last.text + event.text };
          } else {
            existing.push({ id: `a-${Date.now()}-${existing.length}`, role: 'assistant', text: event.text });
          }
          return { transcriptsByTab: { ...s.transcriptsByTab, [tabId]: trimTranscript(existing) } };
        }
        case 'thought_delta': {
          const last = existing[existing.length - 1];
          if (last && last.role === 'thought') {
            existing[existing.length - 1] = { ...last, text: last.text + event.text };
          } else {
            existing.push({ id: `t-${Date.now()}-${existing.length}`, role: 'thought', text: event.text });
          }
          return { transcriptsByTab: { ...s.transcriptsByTab, [tabId]: trimTranscript(existing) } };
        }
        case 'tool_call': {
          existing.push({
            id: `tool-${event.callId}-${existing.length}`,
            role: 'tool',
            text: `[${event.status}] ${event.title}`,
          });
          return { transcriptsByTab: { ...s.transcriptsByTab, [tabId]: trimTranscript(existing) } };
        }
        case 'permission_request': {
          return {
            pendingPermissions: [
              ...s.pendingPermissions,
              {
                tabId,
                requestId: event.requestId,
                summary: event.summary,
                options: event.options,
              },
            ],
          };
        }
        case 'config_options_updated': {
          const session = s.sessionsByTab[tabId];
          if (!session) return {};
          return {
            sessionsByTab: {
              ...s.sessionsByTab,
              [tabId]: { ...session, configOptions: event.options },
            },
          };
        }
        case 'spilled_prompt': {
          existing.push({
            id: `spill-${Date.now()}`,
            role: 'system',
            text: `Prompt (${event.originalBytes} B > 185 KB) spilled to ${event.tempFilePath}`,
          });
          return { transcriptsByTab: { ...s.transcriptsByTab, [tabId]: trimTranscript(existing) } };
        }
        case 'rate_limited': {
          existing.push({
            id: `rl-${Date.now()}`,
            role: 'system',
            text: `Copilot rate-limited (429). Cooldown: ${event.retryAfterSecs}s. Use "Reroute Task to agy" above.`,
          });
          return {
            busyTabId: null,
            transcriptsByTab: { ...s.transcriptsByTab, [tabId]: existing },
          };
        }
        case 'turn_complete': {
          return { busyTabId: s.busyTabId === tabId ? null : s.busyTabId };
        }
        case 'error': {
          existing.push({
            id: `err-${Date.now()}`,
            role: 'system',
            text: `Error [${event.code}]: ${event.message}`,
          });
          return {
            busyTabId: null,
            transcriptsByTab: { ...s.transcriptsByTab, [tabId]: existing },
          };
        }
      }
    }),

  clearPermission: (requestId) =>
    set((s) => ({
      pendingPermissions: s.pendingPermissions.filter((p) => p.requestId !== requestId),
    })),

  setQuotaStatus: (quotaStatus) => set({ quotaStatus }),
  setLastFailedCopilotPrompt: (lastFailedCopilotPrompt) => set({ lastFailedCopilotPrompt }),
  setBusyTabId: (busyTabId) => set({ busyTabId }),
}));
